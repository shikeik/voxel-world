# Gizmos 渲染系统需求策划

> 状态：进行中  
> 依赖：vw-render-wgpu 的 view-space 深度缩放技术（已验证）

---

## 1. 背景与动机

### 1.1 现状问题

项目内已有的线框渲染（`line_renderer.rs` / `line_geometry.rs`）采用**屏幕空间 Billboard 线段**方案：

- 将线段在 Vertex Shader 中按屏幕像素宽度扩展为四边形  
- 使用 `clip_position = (a_ndc + ndc_offset) * a.w` 技巧固定 NDC 大小

**该方案被判定为错误**，原因：

1. **没有真实 3D 体积**：本质是贴屏幕的四边形纸片，不具备厚度
2. **深度测试不可靠**：线的 "前面" 与 "后面" 被压成同一平面，与场景穿插时产生错误遮挡
3. **丧失透视体积感**：转动相机时看不出线段的 3D 朝向变化，像 HUD 贴图悬浮在世界中

### 1.2 验证基础

已通过 `"固定大小立方体测试"` 验证了一套正确的替代方案：

- **GPU 固定世界朝向**（方案 2a）
- 在 **View Space** 中按深度 `dist` 对局部顶点做等比缩放
- 投影后 `dist` 被精确约掉，屏幕像素大小恒定
- 立方体保留真实世界旋转，深度测试、fog、遮挡完全正确

**本策划要求：所有 Gizmo 元素（包括线）全部基于此技术实现。**

---

## 2. 核心设计原则

| 原则 | 说明 |
|------|------|
| **真实 3D 体积** | 所有元素都是世界空间中的实体 mesh，有正面/背面/厚度 |
| **统一渲染方程** | 一条 WGSL shader、一个 Instance 结构覆盖全部形状 |
| **线 = 细长 Box（Tube）** | 绝不使用屏幕空间 Billboard 线；线的粗细通过 Tube 截面实现 |
| **语义清晰** | `size/length/radius` 永远是世界单位；`line_width` 永远是像素单位 |
| **零持久状态** | 每帧积累 → 统一提交 → 自动清空，不泄漏到下一帧 |
| **深度可配** | 支持 `TestAndWrite`（被遮挡）和 `Overlay`（总是最前）两种模式 |

---

## 3. 关键技术方案

### 3.1 通用 Shader：统一 Instance 结构

所有 Gizmo 形状共用同一个 `GizmoInstance`：

```wgsl
struct GizmoInstance {
    world_center: vec3<f32>,   // 世界空间中心
    color: vec3<f32>,          // RGB
    pixel_size: f32,           // 屏幕像素基准尺寸
    world_rotation: vec4<f32>, // 朝向四元数
    base_scale: vec3<f32>,     // 局部基础尺寸（世界单位）
    scale_mask: vec3<f32>,     // 0=世界固定, 1=屏幕固定
};
```

**核心缩放逻辑：**

```wgsl
let dist = -view_center.z;
let view_scale = pixel_size * dist / camera.proj[1][1];

// 关键：scale_mask 决定哪些轴随距离缩放
let final_scale = mix(base_scale, base_scale * view_scale, scale_mask);
```

**不同形状的实例配置：**

| 形状 | `base_scale` | `scale_mask` | 说明 |
|------|-------------|--------------|------|
| 屏幕固定立方体 | `(1,1,1)` | `(1,1,1)` | 整个立方体在屏幕上占固定像素 |
| 世界固定实心立方体 | `(sx,sy,sz)` | `(0,0,0)` | 普通世界尺寸物体 |
| 线段（Tube） | `(length, thickness, thickness)` | `(0,1,1)` | **长度世界固定，粗细屏幕固定** |
| 屏幕固定球/点 | `(1,1,1)` | `(1,1,1)` | 标记点，天然各向同性 |

### 3.2 Tube 线：线的正确做法

**为什么不用 Billboard 线？**  
Billboard 线在屏幕空间扩展，没有深度差异，遮挡关系错误。Unity `Gizmos.DrawLine`、项目原有 `line_geometry.rs` 均属此类。

**Tube 方案：**

1. 预生成一个 **单位 Tube mesh**：局部坐标 X 轴 `[-0.5, 0.5]`（轴向），Y/Z 轴 `[-0.5, 0.5]`（截面）
2. 通过 `world_rotation` 把 Tube 转向目标方向
3. 通过 `base_scale.x = 线段长度` 拉伸
4. 通过 `scale_mask = (0,1,1)` 让截面粗细随深度缩放（屏幕恒定），长度保持不变（世界恒定）

**Tube 的视角问题：**

- 视线与 Tube 近平行时，截面会变窄
- **Wireframe Box**：12 条边互相正交，不存在同时与所有边平行的视角，整体始终可读
- **坐标轴 XYZ**：三根轴正交，同理
- **独立线段**：加粗 `pixel_size`（默认 2~3px）即可保证极限视角下的可见性
- **Grid 网格**：大量平行线，近平行视角下可读性下降，需配合**角度 Fade-Out**

### 3.3 点标记的替代方案

**不用十字线**（十字从侧面看会塌成一条线）。

改用**屏幕固定大小的正八面体**：
- `base_scale=(1,1,1)`，`scale_mask=(1,1,1)`
- 天然各向同性，任何视角看都是菱形/圆形轮廓
- 有真实体积，深度测试正确

---

## 4. API 设计（用户层）

### 4.1 积累式调用

```rust
// 游戏逻辑层每帧调用
renderer.gizmos().draw_wire_cube(
    center: Vec3::new(0.0, 20.0, 0.0),
    rotation: Quat::IDENTITY,
    size: Vec3::splat(2.0),
    color: Color::RED,
    line_width: 2.0, // 像素粗细
);

renderer.gizmos().draw_line(
    start: Vec3::ZERO,
    end: Vec3::new(0.0, 10.0, 0.0),
    color: Color::GREEN,
    line_width: 2.0,
);

renderer.gizmos().draw_axes(
    center: player_pos,
    rotation: player_rot,
    size: 1.5,       // 轴线长度（世界单位）
    line_width: 2.0, // 像素粗细
);

// render_world 内部自动绘制并清空
```

### 4.2 深度模式控制

```rust
pub enum GizmoDepthMode {
    /// 正常深度测试+写入（被墙挡住）
    TestAndWrite,
    /// 总是显示在最前（选中框常用）
    Overlay,
}

renderer.gizmos().set_depth_mode(GizmoDepthMode::Overlay);
```

### 4.3 完整形状 API

| API | 几何体 | 深度模式 | 说明 |
|-----|--------|---------|------|
| `draw_cube` | 实心 Box | TestAndWrite | 世界固定尺寸 |
| `draw_wire_cube` | 12 × Tube | TestAndWrite / Overlay | 线框，边框粗细屏幕固定 |
| `draw_line` | Tube | TestAndWrite | 线段，粗细屏幕固定 |
| `draw_ray` | Tube + Cone | TestAndWrite | 射线，末端带箭头 |
| `draw_sphere` | 经纬 Tube | TestAndWrite | 线框球 |
| `draw_circle` | Tube 圆环 | TestAndWrite | 圆环 |
| `draw_axes` | 3×Tube + 3×Cone | Overlay | 坐标轴，红(X)绿(Y)蓝(Z) |
| `draw_rect` | 4×Tube | TestAndWrite | 矩形框 |
| `draw_grid` | N×Tube | TestAndWrite | 网格，近平行视角自动淡出 |
| `draw_point` | 正八面体 | Overlay | 点标记，屏幕固定大小 |

---

## 5. 内部架构

### 5.1 模块划分

```
vw-render-wgpu/src/
├── gizmos.rs                  # 核心模块：API + Buffer 管理 + Mesh 生成
├── gizmos/
│   ├── mod.rs                 # 对外 API
│   ├── meshgen.rs             # 几何生成（tube、八面体、cone）
│   └── renderer.rs            # 实际渲染逻辑
├── shaders/
│   └── gizmos.wgsl            # 统一 shader
```

### 5.2 渲染流程

1. **帧开始时**：清空上一帧的 Instance 列表
2. **游戏逻辑中**：调用 `draw_*` 积累本帧 Gizmo 数据到 CPU 侧的 `Vec<GizmoInstance>`
3. **Render Pass 中**：
   - `queue.write_buffer` 上传所有 Instance
   - 按 mesh 类型分批渲染：Tube / Cube / Octahedron / Cone
   - 每种 mesh 一个 `draw_indexed(..., instance_count)` 调用
4. **Render 后**：自动清空列表

### 5.3 与现有架构集成

- `WgpuRenderer` 持有 `Gizmos` 实例
- `render_world` 的 Main Pass 末尾调用 `gizmos.render(render_pass)`
- 暴露 `renderer.gizmos_mut()` 供上层（`vw-app` / `vw-game`）调用

---

## 6. 不采用 Billboard 的完整理由

| 对比项 | 3D Tube（本方案） | 屏幕空间 Billboard（项目原有） |
|--------|------------------|-------------------------------|
| 深度测试 | ✅ 正确，有真实前后遮挡 | ❌ 错误，整线压成同一深度 |
| 体积感 | ✅ 转动相机能看到截面变化 | ❌ 永远是一张纸片 |
| Fog 效果 | ✅ 正确参与 fog 计算 | ❌ 深度信息失真，fog 异常 |
| 阴影投射 | ✅ 可投射真实阴影 | ❌ 无法参与阴影 |
| 线宽语义 | `pixel_size` 恒定 | `pixel_size` 恒定 |
| 实现复杂度 | 需要生成 Tube mesh | Shader 内 NDC 偏移即可 |

**结论：** 实现复杂度增加是合理代价。Gizmo 的核心价值是**空间定位参考**，如果深度和体积都是错的，就失去了参考意义。

---

## 7. 附录：Tube 视角问题与对策

### 7.1 问题场景

视线与 Tube 近平行时，截面投影变窄。

### 7.2 对策矩阵

| 元素 | 风险等级 | 对策 |
|------|---------|------|
| Wireframe Box | 低 | 12 条边正交，不存在同时平行视角 |
| 坐标轴 Axes | 低 | 三根轴正交，同理 |
| 独立线段 | 中 | 默认 `pixel_size = 2.0~3.0`，保证极限视角可见 |
| Grid 网格 | 高 | **角度 Fade-Out**：视线与网格平面夹角 < 5° 时透明度渐隐至 0 |
| 点标记 | 高 | **不用十字线**，改用正八面体小球 |

### 7.3 后续可扩展（不做第一期）

- **圆柱体 Tube**：截面用 8 边形近似圆，比 Box 截面更各向同性
- **ScreenSpace 备用 API**：`draw_screen_space_line`，仅用于纯 2D 编辑器场景

---

## 8. 验收标准

- [ ] 一条 WGSL shader 覆盖全部 Gizmo 形状
- [ ] `draw_wire_cube` + `draw_line` + `draw_axes` 可用
- [ ] 线框粗细在世界任意距离、任意视角下保持恒定像素大小
- [ ] 线框被地形/方块正确遮挡（深度测试通过）
- [ ] 按 `2` 键可切换测试场景中的 Gizmo 显示（替换原有测试立方体）
- [ ] 不存在 Billboard 线或屏幕空间线的回退代码
