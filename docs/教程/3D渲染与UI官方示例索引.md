# 3D 渲染与 UI 官方示例索引

> 只收录 **winit + wgpu + egui** 技术栈的示例，不收录游戏引擎（Bevy/Fyrox 等）。

---

## 一、wgpu 官方示例（gfx-rs/wgpu）

**地址**：https://github.com/gfx-rs/wgpu/tree/trunk/examples

wgpu 官方仓库自带示例，编译运行：

```bash
git clone https://github.com/gfx-rs/wgpu
cd wgpu

# 运行某个示例
cargo run --example hello
```

### 基础示例

| 示例名 | 说明 |
|--------|------|
| `hello` | 最简三角形，所有后端通用 |
| `hello_compute` | 计算管线入门 |
| `hello_windows` | 多窗口 |

### 渲染管线

| 示例名 | 说明 |
|--------|------|
| `bunnymark` | 大量 2D 精灵渲染（Sprite batch） |
| `cube` | 旋转立方体 +  uniform 变换 |
| `mipmap` | 纹理 Mipmap 生成与采样 |
| `shadow` | **方向光阴影贴图**（深度纹理 + 比较采样） |
| `skybox` | 立方体贴图天空盒 |
| `srgb_blend` | sRGB 颜色空间混合 |
| `texture_arrays` | 纹理数组 |
| `render_pass` | 多 Pass 渲染 |

### 计算管线

| 示例名 | 说明 |
|--------|------|
| `compute_pass` | 计算 + 图形管线结合 |
| `hello_compute` | 纯计算（矩阵乘法） |

### 特殊

| 示例名 | 说明 |
|--------|------|
| `timestamp_queries` | GPU 时间戳查询（性能分析） |
| `halmark` | HAL 层基准测试 |

**价值**：这是 wgpu 的 **官方 API 说明书**，每一个 API 怎么用都有对应示例。

---

## 二、wgpu + 光照/阴影 专项

### junglie85/wgpu-samples
**地址**：https://github.com/junglie85/wgpu-samples

基于 Learn OpenGL 的 wgpu Rust 实现， lighting 章节是核心：

```bash
cargo run --bin basic-lighting           # ambient + diffuse + specular
cargo run --bin materials                # 材质系统
cargo run --bin lighting-maps            # 漫反射/镜面反射贴图
cargo run --bin light-casters-directional # 方向光
cargo run --bin light-casters-point       # 点光源
cargo run --bin light-casters-spotlight   # 聚光灯
cargo run --bin multiple-lights           # 多光源场景
```

---

### samdauwe/webgpu-native-examples
**地址**：https://github.com/samdauwe/webgpu-native-examples

C 语言 WebGPU 示例，但 WGSL shader 直接可用：

| 示例 | 技术点 |
|------|--------|
| `shadow_mapping` | 方向光阴影贴图 |
| `cascaded_shadow_mapping` | CSM 级联阴影 |
| `point_light_shadows` | 点光源立方体阴影 |
| `bloom` | 泛光后处理 |
| `msaa` | 多重采样抗锯齿 |
| `normal_mapping` | 法线贴图 |
| `parallax_mapping` | 视差贴图 |
| `post_processing` | 后处理管线 |
| `blending` | 混合模式 |
| `screenshot` | 截屏（CopyTextureToBuffer） |
| `wireframe` | 线框渲染 |

**用法**：看 C 代码了解管线结构，复制 WGSL shader 到自己的 wgpu 项目。

---

## 三、egui 官方示例

### emilk/egui
**地址**：https://github.com/emilk/egui

```bash
# 运行完整 Demo（所有控件一览）
cargo run --release -p egui_demo_app

# Web Demo（在线）：https://egui.rs
```

---

### egui 官方 examples
**地址**：https://github.com/emilk/egui/tree/master/examples

```bash
cargo run --example custom_3d_glow      # 在 egui 里嵌入 3D (glow backend)
cargo run --example custom_3d_wgpu      # 在 egui 里嵌入 3D (wgpu backend)
cargo run --example custom_font          # 自定义字体
cargo run --example custom_window_frame  # 自定义窗口边框
cargo run --example file_dialog          # 文件对话框
cargo run --example image                # 图片显示
cargo run --example multiple_viewports   # 多窗口
cargo run --example screenshot           # 截屏
cargo run --example user_managed_memory  # 内存管理
```

**重点看这两个**：
- `custom_3d_wgpu` —— 在 egui UI 里嵌入自己的 wgpu 3D 渲染（PaintCallback）
- `image` —— 图片加载和显示

---

## 四、egui + wgpu + winit 集成示例

### rust-mobile/rust-android-examples
**地址**：https://github.com/rust-mobile/rust-android-examples

| 示例 | 说明 |
|------|------|
| `agdk-egui` | **egui + winit + wgpu + Android 完整集成** |
| `agdk-mainloop` | winit Android 事件循环 |
| `na-mainloop` | NativeActivity 基础 |

**价值**：这是我们技术栈的**官方 Android 集成参考**，事件处理、生命周期、触摸输入直接抄这里。

---

### inferrna/hello_world_android_egui
**地址**：https://github.com/inferrna/hello_world_android_egui

最小可运行的 egui + winit + wgpu + Android 样板。

---

### matthewjberger/wgpu-example
**地址**：https://github.com/matthewjberger/wgpu-example

支持 Desktop / Web / Android / VR，看 `justfile` 和条件编译组织方式。

---

## 五、WGSL 着色器学习

### webgpu-native-examples（再次推荐）
上面提到的 `samdauwe/webgpu-native-examples` 里有大量 WGSL 着色器代码，涵盖：

- 基础光照（Phong / Blinn-Phong）
- 阴影映射（Shadow Mapping、PCF）
- 法线贴图（Normal Mapping、TBN 矩阵）
- 后处理（Bloom、Blur、Tone Mapping）
- 粒子系统

直接复制 WGSL shader 代码，替换 uniform buffer 定义即可用于 wgpu。

---

## 六、我们踩过的坑 vs 官方示例解法

| 我们踩的坑 | 官方示例怎么解决的 |
|---|---|
| 不知道怎么写阴影 | wgpu `shadow` 示例 + `webgpu-native-examples/shadow_mapping` |
| 法线贴图不会写 shader | `webgpu-native-examples/normal_mapping` 有完整 WGSL |
| egui 控件不知道有哪些 | 运行 `egui_demo_app`，点一遍 |
| Area/Window/Panel 分不清 | egui `multiple_viewports` 示例 |
| 自定义 3D 嵌入 egui UI | `custom_3d_wgpu` 示例（PaintCallback） |
| Android 触摸事件处理 | `agdk-egui` 直接有 Touch 事件处理 |
| Android 沉浸模式 | `agdk-egui` 有全屏/沉浸模式实现 |
| Mipmap 不知道怎么生成 | wgpu `mipmap` 示例 |
| 多 Pass 渲染不知道怎么搭 | wgpu `render_pass` 示例 |
| sRGB 颜色混合有问题 | wgpu `srgb_blend` 示例 |

---

## 七、建议的学习路径

### 渲染新手
1. `wgpu/examples/hello` → `cube` → `shadow`
2. `wgpu-samples/basic-lighting` → `materials` → `multiple-lights`
3. 回到项目，逐步实现

### 要做高级效果
1. `webgpu-native-examples` 找到对应效果
2. 提取 WGSL shader
3. 用自己的 wgpu 管线实现

### 要做 UI
1. 运行 `egui_demo_app`，把所有控件点一遍
2. 看 `egui/examples` 里的具体用法
3. 看 `custom_3d_wgpu` 学习如何把 3D 嵌入 egui

### 要支持 Android
1. `rust-android-examples/agdk-egui` —— 抄事件循环和生命周期
2. `inferrna/hello_world_android_egui` —— 最小样板
3. `wgpu-example` —— 看 justfile 和跨平台组织
