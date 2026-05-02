# 3D 渲染与 UI 官方示例索引

> 光影、管线、着色器、UI 控件、布局 —— 经我们踩坑验证后，这些仓库能直接参考。

---

## 一、3D 渲染（光影 / 管线 / 着色器）

### 🥇 wgpu 原生示例

#### 1. junglie85/wgpu-samples
**地址**：https://github.com/junglie85/wgpu-samples

基于 Learn OpenGL 的 wgpu Rust 实现，按章节组织：

```bash
cargo run --bin hello-triangle    # Hello triangle
cargo run --bin hello-rectangle   # 矩形 + EBO
cargo run --bin shaders           # 着色器（VBO）
cargo run --bin shaders-uniform   # 着色器（UBO  uniform）
cargo run --bin textures          # 纹理加载
cargo run --bin textures-mixed    # 混合纹理
cargo run --bin transformations   # 矩阵变换
cargo run --bin coordinate-systems # 坐标系
cargo run --bin more-cubes        # 多立方体实例
cargo run --bin camera            # 相机控制
```

**光照章节**（核心参考）：
```bash
cargo run --bin colors                   # 颜色基础
cargo run --bin basic-lighting           # 基础光照（ambient + diffuse + specular）
cargo run --bin materials                # 材质系统
cargo run --bin lighting-maps            # 光照贴图
cargo run --bin light-casters-directional # 方向光
cargo run --bin light-casters-point       # 点光源
cargo run --bin light-casters-spotlight   # 聚光灯
cargo run --bin multiple-lights           # 多光源场景
```

**价值**：从 0 到 1 学习 wgpu 渲染管线的最佳路径，每一章都有对应 OpenGL 概念的 wgpu 实现。

---

#### 2. samdauwe/webgpu-native-examples
**地址**：https://github.com/samdauwe/webgpu-native-examples

C 语言 WebGPU 示例集合，但概念完全适用于 wgpu：

| 示例 | 说明 |
|------|------|
| `shadow_mapping` | 方向光阴影贴图 |
| `cascaded_shadow_mapping` | CSM 级联阴影（大场景） |
| `point_light_shadows` | 点光源立方体阴影 |
| `bloom` | 泛光后处理 |
| `msaa` / `multisampling` | 多重采样抗锯齿 |
| `normal_mapping` | 法线贴图 |
| `parallax_mapping` | 视差贴图 |
| `post_processing` | 后处理管线 |
| `cpu_particle_system` | CPU 粒子系统 |
| `water_simulation` | 水面模拟 |
| `screenshot` | 截屏（CopyTextureToBuffer） |

**价值**：高级渲染技术的完整实现，直接看 WGSL shader 代码即可迁移到 wgpu。

---

### 🥈 Bevy 官方示例（看设计思路）

#### 3. bevyengine/bevy/examples
**地址**：https://github.com/bevyengine/bevy/tree/main/examples

```bash
# 3D 渲染
cargo run --example 3d_scene
cargo run --example lighting
cargo run --example pbr
cargo run --example shadow_biases
cargo run --example ssao
cargo run --example screen_space_reflections
cargo run --example bloom_3d
cargo run --example motion_blur
cargo run --example fog
cargo run --example volumetric_fog

# 着色器
cargo run --example shader_material
cargo run --example shader_instancing
cargo run --example shader_material_gltf
cargo run --example shader_material_screenspace_texture
cargo run --example post_processing
cargo run --example deferred_rendering

# 高级
cargo run --example render_to_texture
cargo run --example reflection_probes
cargo run --example lightmaps
cargo run --example irradiance_volumes
```

**价值**：Bevy 的 PBR 管线、阴影系统、后处理架构都是工业级实现，看设计思路比直接抄代码更有价值。

---

### 🥉 Vulkan 高级参考（看算法）

#### 4. Rust-GPU/VulkanShaderExamples
**地址**：https://github.com/Rust-GPU/VulkanShaderExamples

虽然是 Vulkan C++，但渲染算法通用：

| 类别 | 示例 |
|------|------|
| 阴影 | Shadow Mapping、Cascaded Shadow Mapping、Omnidirectional Shadow Mapping |
| HDR | High Dynamic Range（Bloom + Tone Mapping + Exposure） |
| Deferred | Deferred Shading、SSAO、Deferred + Shadow |
| Compute | GPU Particle System、N-body、Ray Tracing、Cloth Simulation |
| Ray Tracing | Hardware RT、RT Shadows、RT Reflections、RT glTF |

**价值**：当你要实现某个高级效果时，先看这里了解算法原理。

---

## 二、UI 控件与布局

### 🥇 egui 官方

#### 5. emilk/egui
**地址**：https://github.com/emilk/egui

```bash
# 本地运行完整 Demo（所有控件一览）
cargo run --release -p egui_demo_app

# Web Demo（在线）：https://egui.rs
```

Demo 包含：
- **Widgets**：Button、Label、Slider、Checkbox、Radio、ComboBox、ColorPicker、Spinner、ProgressBar
- **Layout**：Horizontal、Vertical、Columns、Grid、Auto-wrap
- **Containers**：Window、Panel、CollapsingHeader、ScrollArea、Tabs
- **Input**：TextEdit（单行/多行）、DragValue
- **Painting**：Canvas、Shape、Custom 3D in egui
- **Styling**：Themes、Fonts、Spacing、Rounding

**价值**：egui 的 **官方教科书**，每个控件怎么用最权威的参考。

---

#### 6. egui 官方 examples
**地址**：https://github.com/emilk/egui/tree/master/examples

```bash
cargo run --example custom_3d_glow      # 在 egui 里嵌入 3D
cargo run --example custom_font          # 自定义字体
cargo run --example custom_window_frame  # 自定义窗口边框
cargo run --example file_dialog          # 文件对话框
cargo run --example image                # 图片显示
cargo run --example multiple_viewports   # 多窗口
cargo run --example user_managed_memory  # 内存管理
cargo run --example screenshot           # 截屏
```

---

### 🥈 egui 社区扩展控件

#### 7. egui_mobius_widgets
**地址**：https://github.com/saturn77/egui_mobius

社区维护的高级控件库：
- Reactive state management（`Dynamic<T>`、`Derived<T>`）
- Async operations with UI feedback
- Event logger component
- Retained-mode style composition

---

### 🥉 跨平台 UI 示例（看 Android 适配）

#### 8. fredrik-hammar/egui-android-demo
**地址**：https://github.com/fredrik-hammar/egui-android-demo

egui Demo 在 Android 上的运行效果，展示了：
- 触摸交互
- 高 DPI 适配
- 性能优化（AAB 仅 2.4M）

---

## 三、我们踩过的坑 vs 官方示例解法

| 我们踩的坑 | 官方示例怎么解决的 |
|---|---|
| 阴影贴图不知道怎么实现 | `wgpu-samples` 有完整的多光源阴影示例 |
| 法线贴图不会写 shader | `webgpu-native-examples/normal_mapping` 有完整 WGSL |
| egui 控件不知道有哪些 | `egui_demo_app` 点一下就知道 |
| Area/Window/Panel 分不清 | egui examples 里有 `multiple_viewports` |
| 自定义 3D 嵌入 egui | `custom_3d_glow` / `custom_3d_wgpu` 示例 |
| 后处理管线不知道怎么搭 | `webgpu-native-examples/post_processing` |
| MSAA 不知道怎么开 | `webgpu-native-examples/multisampling` |
| 材质系统不知道怎么设计 | Bevy `pbr.rs` + `shader_material.rs` |

---

## 四、建议的学习路径

### 如果你是渲染新手
1. `wgpu-samples` —— 从 triangle 开始，逐章学光照
2. `webgpu-native-examples/shadow_mapping` —— 看懂阴影算法
3. 回到自己的项目，逐步实现

### 如果你要做高级效果
1. `webgpu-native-examples` 找对应效果的 C 代码
2. 提取 WGSL shader 逻辑
3. 用自己的 wgpu 管线实现

### 如果你要做 UI
1. 运行 `egui_demo_app`，把所有控件点一遍
2. 看 `egui/examples` 里的具体用法
3. 参考 `egui-android-demo` 看移动端适配

### 如果你想看架构设计
1. `bevy/examples/3d` —— 看 PBR、阴影、后处理怎么组织
2. `bevy/crates/bevy_pbr/src` —— 看渲染管线的 Rust 实现
