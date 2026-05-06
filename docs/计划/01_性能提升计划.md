# 性能终极重构计划 — 全提升、不留坑

## 现状诊断

**GPU 几乎空闲**（Draw Calls: 1, Triangles: 24），但 FPS 只有 21。
瓶颈 100% 在 CPU 端的 O(n) 线性扫描。

| 热点 | 每帧开销 | 根因 |
|------|---------|------|
| raycast_focus → get_block_world | ~500 万次比较 | `chunks.iter().find()` O(n) |
| upload_dirty_regions | ~8~20 万次迭代 | 每个 dirty region 遍历全部 chunk |
| consume_pending_chunks | ~10 万次比较 | `iter_mut().find()` O(n) |
| refresh_voxel_stats | 3400 万次比较/500ms | `count_non_air()` 遍历 4096 block |
| mark_chunk_dirty | O(n) 去重 | `dirty_chunks.iter().any()` |
| 后台 dual_track_generate | 独占一核 | greedy meshing + 慢轨邻居重算 |

## 阶段 1：Chunk 缓存 + dirty_chunks HashSet（小改动，中收益）

**目标**：消除 `count_non_air()` 和 `mark_chunk_dirty` 的重复扫描。

1. `Chunk` 新增 `non_air_count: usize`，生成时一次性计算并缓存。
2. `ChunkState` 新增 `non_air_count` 透传。
3. `GameState.dirty_chunks: Vec` → `HashSet<(i32,i32,i32)>`，`mark_chunk_dirty` O(n)→O(1)。
4. `PerfStats.refresh_voxel_stats` 改为读缓存，不再遍历 block 数据。

## 阶段 2：核心重构 — chunks Vec → HashMap（大改动，最大收益）

**目标**：消除所有 `chunks.iter().find()` O(n) 扫描。

1. `GameState.chunks: Vec<ChunkState>` → `HashMap<(i32,i32,i32), ChunkState>`。
2. `GameState` 新增 `region_index: HashMap<(i32,i32), Vec<(i32,i32,i32)>>`：
   - chunk 新增/替换时同步插入 region_index。
   - chunk 删除时同步从 region_index 移除。
3. 迁移所有访问点：
   - `get_block_world` / `set_block_world` → HashMap get O(1)。
   - `raycast_focus` → 传 `&HashMap` 或闭包。
   - `try_set_spawn_point` → HashMap get O(1)。
   - `break_focus_block` / `place_focus_block` → O(1)。
   - `build_neighbors_for_states` → 从 HashMap 取邻居。
   - `consume_pending_chunks` → O(1) 查找/替换，O(1) region_index 更新。
   - `upload_dirty_regions` → 通过 region_index 直接取 chunk 列表，O(1)。
   - `refresh_voxel_stats` → 遍历 HashMap values + 读缓存。
   - `init_async` 初始上传 → 从 HashMap 遍历分组。
   - `rebuild_dirty_chunk_meshes` → 从 HashMap 取。
4. `App.loaded_chunk_keys` 可以保留（与 HashMap key 集合冗余但无危害），
   或后续删掉（GameState 的 HashMap key 集合就是 loaded_chunk_keys）。

## 阶段 3：后台线程优化（小改动，减少 CPU 争抢）

1. `WorldGenConfig.worker_batch_columns` 从 4 → 32，减少 channel 通信频率。
2. `dual_track_generate` 慢轨邻居重算：避免对已完成慢轨的 chunk 重复重算，
   用 `HashSet<(i32,i32,i32)>` 记录已发送的坐标，只发送一次。

## 阶段 4：渲染层增量更新（中改动，消除每帧全量重建）

1. `upload_region_mesh` 改为增量：只替换变化的 chunk 的 mesh 数据，
   不重新合并整个 region 的所有 chunk。
2. 如果 region 内只有 1~2 个 chunk 变化，避免上传整个 region 的几何数据。

## 验收标准

- [ ] 极限模式（64×64 世界）FPS 从 21 提升到 50+。
- [ ] `cargo test --workspace --exclude vw-android --exclude vw-web` 全绿。
- [ ] 所有单元测试通过，包括 raycast 测试。
- [ ] 运行时无功能回归（放置/破坏方块、重力、切换世界类型等）。
