# 体素开放世界游戏 — 完整架构方案

## 项目概述

基于 Fyrox 引擎开发的体素开放世界游戏，融合 Minecraft 生存元素与 Veloren 动作战斗系统，支持 PC + Android 双平台，性能优先设计。

---

## 1. 项目结构（Workspace）

```
voxel-world/
├── Cargo.toml                          # Workspace 根
├── .cargo/
│   └── config.toml                     # 编译配置（target 优化）
├── assets/
│   ├── blocks/                         # 方块纹理（按类型分类）
│   ├── models/                         # 实体模型（角色、生物、武器）
│   ├── animations/                     # 动画文件
│   ├── audio/                          # 音效与音乐
│   └── fonts/                          # 字体文件
├── crates/
│   ├── vw-core/                        # 核心数据结构与数学工具
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── block.rs                # BlockType 定义
│   │   │   ├── chunk.rs                # Chunk 数据结构（16³）
│   │   │   ├── voxel_math.rs           # 体素坐标转换、邻居查询
│   │   │   └── constants.rs            # 全局常量（CHUNK_SIZE 等）
│   │   └── Cargo.toml
│   │
│   ├── vw-mesh/                        # 网格生成算法（引擎无关）
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── greedy_mesh.rs          # Greedy Meshing 核心
│   │   │   ├── face_culling.rs         # 面剔除逻辑
│   │   │   ├── lod.rs                  # LOD 网格简化
│   │   │   └── mesh_data.rs            # Mesh 数据结构（vertices/indices/uvs）
│   │   └── Cargo.toml
│   │
│   ├── vw-world/                       # 世界生成与管理
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── generator.rs            # 地形生成（噪声函数）
│   │   │   ├── biome.rs                # Biome 系统
│   │   │   ├── chunk_manager.rs        # Chunk 加载/卸载/缓存
│   │   │   ├── chunk_streaming.rs      # 流式加载（环形缓冲区）
│   │   │   └── structure.rs            # 结构生成（洞穴、建筑、植被）
│   │   └── Cargo.toml
│   │
│   ├── vw-render/                      # 渲染抽象层（可替换）
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── backend_trait.rs        # 渲染后端 trait（关键抽象）
│   │   │   ├── fyrox_backend.rs        # Fyrox 实现
│   │   │   ├── mesh_renderer.rs        # Mesh 提交与绘制
│   │   │   ├── material.rs             # 材质系统
│   │   │   └── camera.rs               # 相机控制
│   │   └── Cargo.toml
│   │
│   ├── vw-physics/                     # 物理与碰撞
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── collision.rs            # AABB/OBB 碰撞检测
│   │   │   ├── voxel_collision.rs      # 体素级碰撞（逐方块）
│   │   │   └── raycast.rs              # 射线检测（挖掘/攻击）
│   │   └── Cargo.toml
│   │
│   ├── vw-net/                         # 网络同步
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── protocol.rs             # 消息协议（Protobuf/bincode）
│   │   │   ├── client.rs               # 客户端网络层
│   │   │   ├── server.rs               # 服务端网络层
│   │   │   └── sync.rs                 # 状态同步（delta compression）
│   │   └── Cargo.toml
│   │
│   ├── vw-gameplay/                    # 游戏玩法系统
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── survival.rs             # 饥饿/血量/耐力
│   │   │   ├── inventory.rs            # 背包系统
│   │   │   ├── crafting.rs             # 合成系统
│   │   │   ├── combat.rs               # 战斗系统（动作/连击/技能）
│   │   │   ├── entity.rs               # 实体管理（生物、NPC）
│   │   │   └── animation.rs            # 动画状态机
│   │   └── Cargo.toml
│   │
│   ├── vw-save/                        # 存档系统（跨平台统一）
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── backend_trait.rs        # SaveBackend trait
│   │   │   ├── file_backend.rs         # PC/Android 文件系统实现
│   │   │   ├── sqlite_backend.rs       # SQLite 实现（统一格式）
│   │   │   └── serializer.rs           # bincode 序列化
│   │   └── Cargo.toml
│   │
│   └── vw-input/                       # 输入抽象层
│       ├── src/
│       │   ├── lib.rs
│       │   ├── keyboard.rs             # 键盘映射
│       │   ├── mouse.rs                # 鼠标/触摸映射
│       │   ├── gamepad.rs              # 手柄支持
│       │   └── touch.rs                # 移动端触摸手势
│       └── Cargo.toml
│
├── bins/
│   ├── vw-client/                      # PC 客户端入口
│   │   ├── src/main.rs
│   │   └── Cargo.toml
│   └── vw-server/                      # 服务端入口（可选）
│       ├── src/main.rs
│       └── Cargo.toml
│
└── experiments/
    ├── chunk-meshing/                  # Greedy Meshing 性能验证
    ├── terrain-gen/                    # 地形生成算法验证
    ├── combat-proto/                   # 战斗手感原型
    └── fyrox-render/                   # Fyrox 渲染性能测试
```

---

## 2. 核心设计决策

### 2.1 体素核心 — Chunk 系统

```rust
// crates/vw-core/src/chunk.rs
pub const CHUNK_SIZE: usize = 16;
pub const CHUNK_VOLUME: usize = CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE;

pub struct Chunk {
    pub data: [BlockType; CHUNK_VOLUME],  // 固定大小数组，无堆分配
    pub position: ChunkPos,                // 世界坐标（以 chunk 为单位）
    pub mesh_bounds: (Vec3, Vec3),         // 实际 mesh 的 min/max bounds
    pub lod_level: u8,                     // 当前 LOD 级别
}

pub struct ChunkPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}
```

**关键设计：**
- Chunk 用固定大小数组 `[BlockType; 4096]`，避免 Vec 堆分配开销
- BlockType 用 u8 表示（支持 256 种方块），含 `is_opaque()`、`is_solid()` 方法
- `mesh_bounds` 记录实际有体素的 y 范围，解决 frustum culling 柱子消失问题
- LOD 级别动态调整：近处 chunk 用完整 mesh，远处用简化 mesh

### 2.2 渲染抽象层 — Backend Trait

```rust
// crates/vw-render/src/backend_trait.rs
pub trait RenderBackend {
    fn submit_mesh(&mut self, mesh: &MeshData, transform: &Transform);
    fn set_camera(&mut self, camera: &Camera);
    fn cull_frustum(&self, bounds: &AABB) -> bool;
    fn present(&mut self);
}

// Fyrox 实现
crates/vw-render/src/fyrox_backend.rs
// 未来可替换为 wgpu_backend.rs、bevy_backend.rs 等
```

**关键设计：**
- `vw-render` crate 不直接依赖 Fyrox，而是通过 trait 抽象
- Fyrox 实现封装在 `fyrox_backend.rs`，可独立替换
- MeshData 是引擎无关的纯数据结构（vertices/indices/normals/uvs）

### 2.3 跨平台存档 — SaveBackend Trait

```rust
// crates/vw-save/src/backend_trait.rs
pub trait SaveBackend {
    fn read(&self, path: &str) -> Result<Vec<u8>, SaveError>;
    fn write(&self, path: &str, data: &[u8]) -> Result<(), SaveError>;
    fn sync(&self) -> Result<(), SaveError>;
}

// PC/Android: 文件系统实现
// Web（未来）: IndexedDB + SQLite WASM 实现
```

---

## 3. 性能策略

### 3.1 渲染优化

| 层级 | 技术 | 目标 |
|------|------|------|
| Mesh 生成 | Greedy Meshing + 面剔除 | 每个 chunk 只生成暴露面 |
| Draw Call | Instanced Rendering | 同类型方块批量绘制 |
| Culling | Frustum + Occlusion Culling | 不渲染视野外/被遮挡的 chunk |
| LOD | Distance-based mesh simplification | 远处 chunk 降低顶点密度 |
| Streaming | Ring buffer + 异步加载 | 只保留视距内 chunk |

### 3.2 内存优化

```
Chunk 加载策略：
- 视距内（r < 4 chunks）：完整 mesh + 物理碰撞体
- 中距离（4 ≤ r < 8）：LOD-1 mesh（8³ 简化），无碰撞体
- 远距离（8 ≤ r < 16）：LOD-2 mesh（4³ 简化），仅渲染
- 视距外（r ≥ 16）：卸载，只保留高度图用于远景
```

---

## 4. 平台适配策略

### PC 端
- 渲染：Fyrox OpenGL/Vulkan 后端
- 输入：键盘 + 鼠标 + 手柄
- 存档：本地文件系统（SQLite）

### Android 端
- 渲染：Fyrox OpenGL ES 后端
- 输入：虚拟摇杆 + 触摸手势
- 存档：App 私有目录（SQLite）
- 适配：DPI 缩放、触摸热区、性能降级（降低视距/LOD）

---

## 5. 开发路线图

### Phase 1: 地基验证（1-2 周）
- [x] Workspace 骨架搭建
- [ ] `chunk-meshing` 验证 crate：Greedy Meshing + bounds 计算
- [ ] `fyrox-render` 验证 crate：16×16 chunks 平地渲染 + FPS 测试
- [ ] 性能基准：确定 Fyrox 能否支撑万级 block 实例

### Phase 2: 核心系统（2-4 周）
- [ ] `vw-core`：Chunk、BlockType、坐标系统
- [ ] `vw-mesh`：Greedy Meshing + LOD
- [ ] `vw-world`：地形生成 + Chunk Manager + Streaming
- [ ] `vw-render`：Fyrox Backend + Mesh 提交

### Phase 3: 玩法原型（4-6 周）
- [ ] `vw-physics`：体素碰撞 + 射线检测
- [ ] `vw-gameplay`：生存系统 + 背包 + 合成
- [ ] `vw-input`：PC 键鼠 + Android 触摸
- [ ] 可玩原型：移动、挖掘、放置、跳跃

### Phase 4: 战斗与网络（6-8 周）
- [ ] `vw-gameplay`：动作战斗系统（轻/重攻击、连击、闪避）
- [ ] `vw-net`：客户端-服务端架构 + 状态同步
- [ ] 多人原型：局域网联机测试

### Phase 5: 内容填充（持续）
- [ ] Biome 系统（草原、森林、沙漠、雪地）
- [ ] 生物 AI（敌对、中立、可驯养）
- [ ] 地下城生成
- [ ] 装备/技能系统

---

## 6. 技术风险与备选方案

| 风险 | 影响 | 备选方案 |
|------|------|----------|
| Fyrox 性能不足 | 万级实例卡顿 | 切到 wgpu 自研渲染层，保留 vw-render trait |
| Fyrox Android UI 适配差 | 移动端体验差 | 自研轻量 UI 层（egui），替换 Fyrox UI |
| 内存占用过高 | 低端设备闪退 | 更激进的 LOD + chunk 卸载策略 |
| 网络同步延迟高 | 多人体验差 | 客户端预测 + 服务端回放（client-side prediction） |

---

## 7. 关键代码约定

1. **所有 crate 间通信通过 trait，禁止直接依赖具体实现**
2. **Chunk 数据用栈数组，禁止堆分配热点路径**
3. **Mesh 生成在独立线程/异步任务中执行，不阻塞主线程**
4. **资源加载异步化，用状态机管理加载生命周期**
5. **错误处理用 Result，禁止 unwrap/expect 在生产代码中**

---

*文档版本: v1.0*
*创建日期: 2026-05-02*
*项目: voxel-world (veloren-web 方向 3)*
