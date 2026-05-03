# vox-sandbox 全面考察报告

> 考察时间: 2026-05-02
> 考察路径: `E:\WorkSpaces\Html_WSpace\html\vox-sandbox`
> 目的: 评估可移植到 voxel-world Rust 版的功能

---

## 1. 地形生成

### 1.1 噪声函数
```typescript
function noise(x: number, z: number): number {
    return Math.sin(x * 0.05) * 20
         + Math.cos(z * 0.05) * 20
         + Math.sin(x * 0.01 + z * 0.01) * 50
         + Math.cos(x * 0.03 - z * 0.02) * 15
         + 80
}
```
- 基础高度约 80，范围约 0~185
- 多层正弦/余弦波叠加，简单高效

### 1.2 MC 风格分层
| 条件 | Block | ID | 颜色 |
|---|---|---|---|
| `y < h - 4` | STONE | 4 | #7F8C8D (灰) |
| `y < h` | SOIL | 3 | #8B4513 (棕) |
| `y == h` | PLANT | 9 | #2ECC71 (绿) |
| `y == 0` | BEDROCK | 13 | #333333 (黑) |

### 1.3 世界模式
- **nature**: 噪声高度地形
- **flat**: 固定 4 层（基岩 y=0, 石头 y=1, 泥土 y=2, 植物 y=3）

### 1.4 颜色系统
- 每种方块 2~4 个色号（`E_COLORS`）
- 按坐标 `hashSeed(x,y,z)` 随机选色号，同种方块有细微色差
- 当前 Rust 版只取了基础色，未做随机变化

---

## 2. 可配置参数

### 2.1 基础配置 `CONFIG`
| 参数 | 值 | 说明 |
|---|---|---|
| CHUNK_SIZE | 16 | 区块边长 |
| WORLD_CX | 8 | X 方向区块数 |
| WORLD_CZ | 8 | Z 方向区块数 |
| WORLD_HEIGHT | 256 | 世界高度 |
| BASE_SPEED | 0.45 | 基础移速 |
| SPRINT_MULT | 3.5 | 冲刺倍率 |
| FLY_SPEED | 0.45 | 飞行移速 |
| WALK_SPEED | 0.18 | 行走移速 |
| FALL_SPEED | 20 | 重力下落（格/秒）|
| MAX_DIST | 100 | 交互最大距离 |
| MIN_DIST | 3 | 交互最小距离 |
| SHOW_HUD | true | 右上角监视信息 |
| SHOW_CHUNK_BOUNDARY | true | 区块边界线 |
| CHUNK_BOUNDARY_OPACITY | 0.5 | 边界线透明度 |

### 2.2 性能配置 `PERF_CONFIG`
| 开关 | 默认 | 说明 |
|---|---|---|
| GREEDY_MESHING | false | 面合并 |
| ASYNC_REBUILD | false | 异步 Worker 重建 |
| FRUSTUM_CULLING | false | 视锥剔除 |
| USE_ATLAS_TEXTURE | false | Atlas 纹理 |
| ENABLE_LOD | false | LOD |
| ENABLE_FOG | false | 雾效 |
| ENABLE_FALLING | false | 坠落实体动画 |
| USE_FALLING_POOL | false | 坠落实体对象池 |
| DEBOUNCED_REBUILD | false | 延迟重建 |
| USE_MESH_POOL | false | Mesh 对象池 |
| CHUNKS_PER_FRAME | 1 | 每帧消费 Worker 结果上限 |
| MAX_RENDER_DIST | 200 | 最大渲染距离 |
| NEVER_CULL_DIST | 3 | 近处强制不剔除距离 |
| FOG_NEAR | 80 | 雾起始 |
| FOG_FAR | 400 | 雾结束 |
| LOD_DISTANCE_1 | 50 | LOD1 切换距离 |
| LOD_DISTANCE_2 | 150 | LOD2 切换距离 |

### 2.3 方块属性 `PROPS`
- `gravity`: 是否受重力下落
- `indestr`: 是否不可摧毁
- `manualOnly`: 是否仅手动可破
- `fluid`: 是否为流体
- `life`: 生命周期（ms）
- `fuse`: 引信时间（ms）
- `flammable`: 是否可燃

---

## 3. UI 侧拉板（左侧 Sidebar）

### 3.1 打开方式
- 菜单按钮、Tab 键、左侧滑动手势（移动端）
- **打开时自动退出 pointer lock，关闭时重新锁定鼠标**

### 3.2 Tab 页
| Tab | 内容 |
|---|---|
| **元素** | 9 种方块选择按钮 + 橡皮擦 |
| **世界** | 世界尺寸滑块 (CX/CZ)、Nature/Flat 切换、Clear 清空、画笔大小 |
| **性能** | Greedy / 异步 / 视锥剔除 / Atlas / 坠落动画 / 坠落池 / 雾效 / 延迟重建 / Mesh 池 |
| **调试** | 监视信息(HUD) 开关、区块边界开关 |

### 3.3 通用滑块
- 交互距离 (reachDist)
- 雾距离 (fogDist)
- 时间滑块 (0~24h，日夜循环)
- 渲染距离 (renderDist)

### 3.4 其他按钮
- 全屏按钮（长按 500ms 切换横屏锁定）

---

## 4. 右上调试 Monitor / HUD

### 4.1 默认 Hint 面板（右上角，每帧更新）
```
瞄准: 土壤 | 下落 @ [12,8,34]
玩家: [10,20,10] 东北 | 45°/-15°
体素: 18432 | FPS: 60
```
- 瞄准目标：方块名 + 属性 + 坐标
- 玩家：坐标 + 8方向指南针 + Yaw°/Pitch°
- 统计：体素总数 + FPS

### 4.2 性能监视面板（`SHOW_PERF_PANEL=true`）
每 6 帧更新，显示：
- FPS
- Draw Calls
- Triangles
- Voxels
- Chunks（实际渲染数）
- Rebuild Time (ms)

### 4.3 控制台日志捕获
- 捕获 `console.log/warn/error`
- 支持：复制到剪贴板、下载为 txt、清空

---

## 5. 相机与移动

### 5.1 初始位置
```typescript
const startX = 0, startZ = 0;
camera.position.set(startX, Math.floor(noise(startX, startZ)) + 20, startZ);
```
- 放在世界中心 `(0, h+20, 0)`
- 水平看向 +Z 方向

### 5.2 移动方式
- **WASD**：纯水平移动（移除 Y 分量的 forward/right）
- **Space/Ctrl**：垂直升降
- **Shift**：冲刺，速度 ×3.5
- 速度公式：`baseSpeed * (sprint ? 3.5 : 1)`

### 5.3 摇杆支持（移动端）
- 虚拟摇杆控制水平移动

---

## 6. 渲染与性能

### 6.1 Greedy Meshing
- 6 个方向分别做 2D greedy merge
- 垂直范围裁剪（`getYRange`）：只扫描有体素的 y 区间
- Atlas 纹理：合并后的 quad 颜色写入 DataTexture，Shader 采样

### 6.2 异步 Chunk 重建（Worker）
- Worker 线程池（默认 4 个）
- 主循环每帧批量消费 Worker 结果（Veloren 式）
- `CHUNKS_PER_FRAME=1` 限制每帧应用数量，避免掉帧

### 6.3 视锥剔除
- AABB + Frustum 相交测试
- `NEVER_CULL_DIST=3`：近处 chunk 强制不剔除，避免转身 pop-in
- `MAX_RENDER_DIST=200`：距离裁剪

### 6.4 LOD
- LOD 0: 完整细节
- LOD 1: 距离 ≥50，水平面合并（忽略侧面）
- LOD 2: 距离 ≥150，只保留顶面

### 6.5 对象池
- `USE_MESH_POOL`：复用 Mesh/InstancedMesh 的 geometry，减少 GC

---

## 7. 交互与物理

### 7.1 DDA 射线检测
- 从相机发射射线，检测命中方块
- 焦点方块白色线框高亮（1.02 倍大小）

### 7.2 画笔系统
- brushSize=1：单格放置/擦除
- brushSize>1：球体半径 `brushSize-1`
- 不可摧毁方块（BASALT/BEDROCK）无法擦除

### 7.3 坠落实体动画
- 下落过程中作为独立 Mesh，**不触发区块重建**
- 落地时写回 grid，再触发 chunk 重建
- 对象池限流：`FALLING_MAX_PER_FRAME=5`

### 7.4 交互追踪
- 每个挖掘/放置分配 Interaction ID
- 日志追踪完整链路：`START → send → Worker result → apply → DONE`

---

## 8. 其他机制

### 8.1 区块边界线（F3+G 风格）
- 玩家所在 chunk 的边界线框
- Y 轴方向黄线，X 方向蓝线居中，Z 方向红线居中
- 透明度 0.5

### 8.2 日夜循环
- 时间滑块 0~24h
- 太阳光方向和强度随时间变化
- `intensity = max(0, sin(sunAngle))`

### 8.3 雾效
- `THREE.Fog(0x87CEEB, near, far)`
- Shader 中 `fogFactor = smoothstep(fogNear, fogFar, vFogDepth)`

---

## 9. 与 voxel-world Rust 版的差异对照

| 功能 | vox-sandbox (TS) | voxel-world (Rust) | 移植难度 |
|---|---|---|---|
| 地形噪声 | ✅ 多层正弦 | ✅ 已移植 | 低 |
| MC 分层 | ✅ 石头/泥土/草地/基岩 | ✅ 已移植 | 低 |
| 颜色随机 | ✅ hashSeed 色差 | ❌ 固定单色 | 低 |
| 多层世界 | ✅ 256 高 | ✅ 128 高 (4×8×4) | — |
| Greedy Mesh | ✅ | ✅ | 低 |
| 阴影 | ❌ 无 | ✅ Shadow Map | 已超越 |
| HUD | ✅ 右上角 hint + perf | ✅ egui 左上角 | 中 |
| 侧拉板 | ✅ 4 Tab 完整 | ❌ 无 | 高 |
| 性能开关 | ✅ 10+ 开关实时切换 | ❌ 无 | 中 |
| 视锥剔除 | ✅ | ❌ 无 | 中 |
| 区块边界 | ✅ F3+G 线框 | ❌ 无 | 低 |
| 交互射线 | ✅ DDA + 线框高亮 | ❌ 无 | 中 |
| 画笔/编辑 | ✅ 9 种方块 + 大小 | ❌ 无 | 高 |
| 坠落实体 | ✅ 动画 + 对象池 | ❌ 无 | 高 |
| Worker 异步 | ✅ 4 线程池 | ❌ 同步 | 高 |
| LOD | ✅ 3 级 | ❌ 无 | 中 |
| 雾效 | ✅ | ❌ 无 | 低 |
| 日夜循环 | ✅ | ❌ 无 | 低 |
| 移动端支持 | ✅ 摇杆 + 横屏锁定 | ❌ PC only | 高 |

---

## 10. 待讨论：哪些移植到 voxel-world

### 10.1 建议立即做（低投入高回报）
1. **相机恢复**：`(0, h+20, 0)` 或 `(-2, 12, -2)` 看向世界内部
2. **颜色随机**：shader 中按坐标 hash 给同种方块细微色差
3. **区块边界线**：F3+G 风格线框（egui 或 wgpu line 绘制）

### 10.2 建议下一阶段做（中等投入）
4. **性能开关面板**：egui 侧栏加入 Greedy/视锥/雾效等实时开关
5. **视锥剔除**：减少远处 chunk 绘制
6. **Fog 雾效**：wgpu shader 中加入距离雾
7. **DDA 射线 + 焦点高亮**：鼠标指向方块显示线框

### 10.3 建议延后做（高投入）
8. **Worker 异步重建**：Rust 端 chunk mesh 多线程
9. **画笔/编辑系统**：9 种方块选择 + 放置/擦除
10. **坠落实体动画**：物理下落 + 对象池
11. **LOD**：远距离简化 mesh
12. **日夜循环**：动态光源方向
