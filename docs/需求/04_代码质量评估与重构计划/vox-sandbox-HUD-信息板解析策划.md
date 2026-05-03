# vox-sandbox HUD 信息板解析与移植策划

## 一、布局定位

vox-sandbox 采用**三栏式**信息布局：

| 区域 | 位置 | 内容 | 对应 DOM |
|------|------|------|----------|
| 左侧侧拉板 | `left:0; top:0` | 控制面板（世界类型、元素选择、性能开关等） | `#sidebar` |
| 右上游戏信息 | `top:56px; right:12px` | 瞄准信息 + 玩家状态 + 统计 | `#hint` |
| 右下性能监视 | `top:56px; right:12px`（排在 hint 下方） | FPS、DrawCalls、Triangles 等 | `#perfMonitor` |

两个信息板共用 `#hud` 容器（flex column，gap:6px），均位于**画面右侧**。

---

## 二、游戏信息板（#hint）

### 2.1 实际显示内容

```
瞄准: 沙子 | 下落 @ [12,5,3]
玩家: [10,20,8] 东南 | 135°/15°
体素: 4096 | FPS: 60
```

| 行 | 字段 | 说明 |
|----|------|------|
| 第1行 | 瞄准体素 | 名称（沙子/水/石头等）+ 属性标签（下落/流动/浮空/可燃等） |
| 第1行 | 瞄准坐标 | DDA 射线命中点的整数坐标 `[x,y,z]` |
| 第2行 | 玩家坐标 | 相机位置的整数坐标 `[px,py,pz]` |
| 第2行 | 朝向 | 8 方向文字（东南西北 + 斜向） |
| 第2行 | Yaw/Pitch | 角度值，格式 `yaw°/pitch°` |
| 第3行 | 体素总数 | 全世界体素累加值 |
| 第3行 | FPS | 500ms 平滑后的帧率 |

### 2.2 实现逻辑

```typescript
// 1. DDA 射线检测（每帧）
const hit = ddaRaycast(camera.position, dir, CONFIG.MAX_DIST);

// 2. 体素名称与属性映射（硬编码数组）
const names = ["空","沙子","水","土壤","石头","基岩","火焰","炸弹","木头","植物","蒸汽","灰烬","火花","基岩"];
const props = [""," | 下落"," | 流动"," | 下落"," | 浮空"," | 浮空·不可摧毁"," | 蔓延·燃烧"," | 爆炸"," | 可燃"," | 浮空·可燃",""," | 下落",""," | 浮空·手动可破"];

// 3. 8 方向计算（基于 yaw 角度）
const yawDeg = (yaw * 180 / Math.PI) % 360;
const dirs = ["南","西南","西","西北","北","东北","东","东南"];
const dirIdx = Math.round(((-yawDeg + 180 + 360) % 360) / 45) % 8;

// 4. 体素统计（每 30 帧缓存，避免每帧 O(n) 遍历）
if (frameCount % 30 === 0) {
    let total = 0;
    for (const chunk of chunks.values()) total += chunk.voxelCount || 0;
    statsCache.total = total;
}

// 5. FPS 500ms 平滑
const fa = { sumDt: 0, frames: 0, lastFps: 60, lastTime: performance.now() };
fa.sumDt += dt; fa.frames++;
if (now - fa.lastTime >= 500) {
    fa.lastFps = Math.round(fa.frames / fa.sumDt);
    fa.sumDt = 0; fa.frames = 0; fa.lastTime = now;
}

// 6. 拼接 HTML（innerHTML 直接写入）
hintEl.innerHTML = "瞄准: " + names[el] + (props[el] || "") + " @ [" + hit.x + "," + hit.y + "," + hit.z + "]<br>"
    + "玩家: [" + px + "," + py + "," + pz + "] " + dirs[dirIdx] + " | " + yawDeg.toFixed(0) + "°/" + pitchDeg.toFixed(0) + "°<br>"
    + "体素: " + sc.total + " | FPS: " + fa.lastFps;
```

**关键特点：**
- 每帧更新（射线检测和角度计算必须实时）
- 体素统计每 30 帧惰性刷新，降低开销
- FPS 采用 500ms 滑动窗口平滑，避免数字跳动
- 命中空体素时显示"瞄准: 空"，不显示坐标

---

## 三、性能信息板（#perfMonitor）

### 3.1 实际显示内容

```
性能监视
FPS          60
Draw Calls   12
Triangles    24,576
Voxels       4,096
Chunks       64
Rebuild      2.3ms
```

| 字段 | 来源 | 说明 |
|------|------|------|
| FPS | 同 hint 的 500ms 平滑值 | 复用同一数据源 |
| Draw Calls | `renderer.info.render.calls` | Three.js 内置统计 |
| Triangles | `renderer.info.render.triangles` | Three.js 内置统计，带千分位格式化 |
| Voxels | `statsCache.total` | 复用 hint 的体素统计 |
| Chunks | `perfStats.renderedChunks` | 视锥剔除后实际渲染的 chunk 数 |
| Rebuild | `perfStats.lastRebuildTime` | 最近一次 chunk mesh 重建耗时（ms） |

### 3.2 实现逻辑

```typescript
// 1. 性能统计结构
const perfStats = {
    lastRebuildTime: 0,   // ms，重建计时
    renderedChunks: 0,    // 视锥剔除后渲染数
};

// 2. 重建计时（ rebuildChunk / applyWorkerResults 中埋点）
const t0 = performance.now();
// ... 重建逻辑 ...
perfStats.lastRebuildTime = performance.now() - t0;

// 3. 视锥剔除统计（applyFrustumCulling 中维护）
let rendered = 0;
for (const chunk of chunks.values()) {
    if (chunk.mesh && isInFrustum(chunk)) {
        chunk.mesh.visible = true;
        rendered++;
    } else if (chunk.mesh) {
        chunk.mesh.visible = false;
    }
}
perfStats.renderedChunks = rendered;

// 4. 面板更新（每 6 帧刷新，降低 DOM 操作频率）
if (PERF_CONFIG.SHOW_PERF_PANEL && frameCount % 6 === 0) {
    document.getElementById("perfFps").textContent = String(fa.lastFps);
    document.getElementById("perfDrawCalls").textContent = String(renderer.info.render.calls);
    document.getElementById("perfTriangles").textContent = renderer.info.render.triangles.toLocaleString();
    document.getElementById("perfVoxels").textContent = sc.total.toLocaleString();
    document.getElementById("perfChunks").textContent = String(perfStats.renderedChunks);
    document.getElementById("perfRebuild").textContent = perfStats.lastRebuildTime.toFixed(1) + "ms";
}
```

**关键特点：**
- 每 6 帧刷新一次（`frameCount % 6`），避免每帧更新 6 个 DOM 节点
- Draw Calls / Triangles 依赖 Three.js 内置统计器，零额外代码
- Rebuild 时间在 mesh 重建函数入口处埋点开始，出口处计算差值
- 视锥剔除与渲染计数在同一次遍历中完成，避免二次循环

---

## 四、我们项目移植需要的逻辑

### 4.1 已具备的能力

| 能力 | 当前状态 | 说明 |
|------|----------|------|
| FPS 显示 | ✅ 已有 | `real_fps_display` + `real_fps` |
| 玩家坐标 | ✅ 已有 | `game_state.camera().position` |
| Yaw/Pitch | ✅ 已有 | `game_state.yaw()` / `pitch()` |
| Chunk 总数 | ✅ 已有 | `game_state.chunks.len()` |
| DDA 射线检测 | ✅ 已有 | `camera.rs` 中有 `dda_raycast` |

### 4.2 需要新增的能力

#### 游戏信息板

| 字段 | 实现方案 | 工作量 |
|------|----------|--------|
| 瞄准体素名称 | 需要 `BlockId → 名称` 的映射表（类似 vox-sandbox 的 `names[]`） | 小 |
| 瞄准体素属性 | 需要 `BlockId → 属性标签` 的映射（浮空/下落/可燃等） | 小 |
| 瞄准坐标 | DDA 返回命中点坐标，取 `floor()` 后显示 | 极小 |
| 8 方向朝向文字 | 新增 `yaw_to_compass(yaw: f32) -> &'static str` 工具函数 | 极小 |
| 体素总数 | 遍历 `game_state.chunks`，累加每个 chunk 中非 AIR 体素数 | 中（需每 N 帧惰性缓存） |

#### 性能信息板

| 字段 | 实现方案 | 工作量 |
|------|----------|--------|
| Draw Calls | wgpu 无内置统计，需手动在 `render_world()` 中计数（每次 `draw_indexed` / `draw` 调用 +1） | 中 |
| Triangles | 手动累加每次 draw 的索引数 / 3，或在 mesh 构建时预计算 | 中 |
| 渲染 Chunk 数 | 若已实现视锥剔除，直接取通过剔除的 chunk 数；若未实现，可先用总 chunk 数占位 | 小~中 |
| Rebuild 耗时 | 在 `greedy_mesh` 或 chunk 重建入口处 `Instant::now()`，出口处计算差值，存入 `perf_stats.last_rebuild_ms` | 小 |

### 4.3 架构建议

```rust
// crates/vw-game/src/lib.rs 或新增 perf.rs
pub struct PerfStats {
    pub last_rebuild_ms: f32,      // 最近一次重建耗时
    pub rendered_chunks: usize,    // 视锥剔除后渲染数
    pub draw_calls: usize,         // 本帧 Draw Call 数
    pub triangles: usize,          // 本帧三角面数
}

impl PerfStats {
    pub fn reset_frame(&mut self) {
        self.draw_calls = 0;
        self.triangles = 0;
    }
}

// 在 WgpuRenderer::render_world() 中埋点
pub fn render_world(...) {
    // ...
    pass.set_index_buffer(...);
    pass.draw_indexed(0..index_count, 0, 0..1);
    perf_stats.draw_calls += 1;
    perf_stats.triangles += index_count as usize / 3;
    // ...
}
```

### 4.4 UI 渲染建议（egui）

```rust
// 右上 HUD 区域
egui::Area::new("hud_area".into())
    .anchor(egui::Align2::RIGHT_TOP, [-10.0, 10.0])
    .show(ctx, |ui| {
        egui::Frame::dark_canvas(ui.style())
            .fill(egui::Color32::from_rgba_premultiplied(0, 0, 0, 200))
            .corner_radius(4.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_min_width(180.0); // 固定最小宽度，避免文字换行
                ui.label("游戏信息...");
            });
    });
```

---

## 五、参考文件索引

| 文件 | 作用 |
|------|------|
| `pages/vox-sandbox.html:174-185` | HUD DOM 结构定义 |
| `src/apps/vox-sandbox/web/style.css:120-131` | HUD / hint / perfMonitor 样式 |
| `src/apps/vox-sandbox/web/ui.ts:348-395` | hint 内容拼接逻辑 |
| `src/apps/vox-sandbox/web/ui.ts:369-377` | perfMonitor 更新逻辑 |
| `src/apps/vox-sandbox/web/renderer.ts:179-182` | `perfStats` 结构定义 |
| `src/apps/vox-sandbox/web/renderer.ts:762,805` | `renderedChunks` 统计点 |
| `src/apps/vox-sandbox/web/renderer.ts:514,739,1046` | `lastRebuildTime` 埋点 |
