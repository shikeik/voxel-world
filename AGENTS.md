# AGENTS.md

> 本文档面向 AI 编程助手。若你第一次接触本项目，请优先阅读此文件。

---

## 项目概述

**Voxel World** 是一个基于 Rust 开发的体素开放世界游戏原型，采用自定义 wgpu 渲染管线。
项目核心目标是在保持跨平台一致性的前提下，验证体素引擎的地基技术：
Chunk 数据结构、贪婪网格合并（Greedy Meshing）、阴影渲染、跨平台输入抽象。

当前支持四端：
- **PC 桌面端** (`vw-desktop`)：原生 wgpu + winit
- **Web 端** (`vw-web`)：WebAssembly，通过 `wasm-pack` 编译
- **Android 端** (`vw-android`)：基于 `android-activity` + `cargo-apk`
- **CLI 端** (`vw-cli`)：纯逻辑命令行入口，零渲染依赖

项目内所有注释、文档、日志、UI 文案均使用**中文**。

---

## 技术栈

| 层级 | 技术/库 | 版本 | 说明 |
|------|---------|------|------|
| 语言 | Rust | Edition 2021 | 最低版本 `1.75` |
| 渲染 | wgpu | 24 | WebGPU 标准实现 |
| 窗口 | winit | 0.30 | 跨平台窗口与事件循环 |
| UI | egui + egui-wgpu + egui-winit | 0.31 | 即时模式 UI |
| 数学 | glam | 0.29 | 游戏用线性代数库 |
| Web | wasm-bindgen + web-sys | 0.2 / 0.3 | WASM FFI |
| Android | android-activity + jni | 0.6 / 0.21 | Native Activity 与 JNI |
| 日志 | log + env_logger / android_logger | 0.4 / 0.11 / 0.14 | 统一日志门面 |
| GPU Buffer | bytemuck | 1 | 零拷贝类型转换 |
| 打包 | wasm-pack / cargo-apk | — | Web / Android 构建 |

---

## 仓库结构

```
voxel-world/
├── Cargo.toml                  # Workspace 根配置
├── crates/                     # 库 crate
│   ├── vw-core/                # 核心：Chunk、BlockId、地形生成（引擎无关）
│   │   └── src/
│   │       ├── lib.rs          # BlockId, Chunk, Face, WorldType, 地形噪声
│   │       └── config.rs       # CHUNK_SIZE=16, CHUNK_VOLUME=4096
│   ├── vw-mesh/                # 网格：贪婪合并 + 面剔除
│   │   └── src/lib.rs          # Vertex, Mesh, greedy_mesh, greedy_mesh_with_neighbors
│   ├── vw-render-api/          # 渲染协议：纯数据结构，零引擎依赖
│   │   └── src/
│   │       ├── lib.rs          # ChunkHandle, mesh_to_data
│   │       └── backend_trait.rs # MeshData, Transform, Camera, AABB, RenderFrame
│   ├── vw-render-wgpu/         # wgpu 后端：管线、阴影、雾效、线框
│   │   └── src/
│   │       ├── lib.rs          # WgpuRenderer 主结构
│   │       ├── chunk_renderer.rs
│   │       ├── shadow_renderer.rs
│   │       ├── line_renderer.rs
│   │       ├── line_geometry.rs
│   │       ├── error.rs
│   │       └── shaders/
│   │           ├── main.wgsl   # 主渲染管线（Lambert + 阴影 + 雾）
│   │           └── shadow.wgsl # 阴影深度 pass
│   ├── vw-game/                # 游戏逻辑：相机、输入、世界生成、日夜循环
│   │   └── src/
│   │       ├── lib.rs          # GameConfig, GameState, InputState, KeyCode
│   │       ├── camera.rs       # CameraController, DDA 射线检测
│   │       ├── day_night.rs    # DayNightCycle
│   │       └── world_gen.rs    # WorldGenerator, 增量地形生成
├── bins/                       # 可执行入口
│   ├── vw-desktop/
│   │   └── src/main.rs         # desktop_main() 入口
│   ├── vw-web/
│   │   ├── src/lib.rs          # web_main() 入口（cdylib）
│   │   ├── index.html          # Web 页面，内嵌 eruda 调试
│   │   ├── main.js             # WASM 加载、Pointer Lock 管理
│   │   ├── pkg/                # wasm-pack 输出目录（生成产物，不提交）
│   │   └── deploy.sh           # 云端部署脚本
│   └── vw-android/
│       ├── src/lib.rs          # android_main() 入口（cdylib）
│       └── .cargo/config.toml  # Android linker 配置
│   └── vw-cli/
│       └── src/main.rs         # 纯逻辑 CLI 入口（世界生成、raycast、重力验证）
├── experiments/
│   └── chunk-meshing/          # Greedy Meshing 独立验证程序
├── scripts/
│   ├── build-web.ps1           # PowerShell：wasm-pack 编译 web
│   ├── build-web.sh            # Bash：wasm-pack 编译 web
│   ├── run-android.bat         # 一键编译+安装+启动 Android（硬编码 IP）
│   └── playwright-debug.mjs    # Playwright 浏览器自动化调试
├── data/
│   └── fonts/                  # 中文字体（通过 include_bytes! 编译进二进制）
│       ├── fusion-pixel-10px-proportional-zh_hans.ttf
│       └── HYSongYunLangHeiW-1.ttf
└── docs/                       # 中文文档
    ├── 教程/                   # 开发教程（三端工作流、Debug/Release 选择、示例索引）
    └── 需求/                   # 需求策划与架构设计文档
```

---

## 构建命令

### 桌面端（开发首选，编译最快）

```bash
# 编译
cargo build --package vw-desktop

# 运行
cargo run --package vw-desktop

# 极限性能测试模式（64×64 世界、无限制帧率、独占全屏）
cargo run --release -p vw-desktop -- --extreme

# 指定日志级别
cargo run --package vw-desktop --  # RUST_LOG=info 由 env_logger 默认启用
```

### Web 端

```bash
# PowerShell（项目根目录执行）
scripts\build-web.ps1

# 或手动
wasm-pack build --target web --out-dir pkg bins/vw-web

# 本地预览
python bins/vw-web/serve.py
```

> Web 产物位于 `bins/vw-web/pkg/`，包含 `.wasm`、`.js`、TypeScript 声明文件。

### Android 端

```bash
# 一键编译 + 安装 + 启动（需要先 adb 连接设备）
scripts\run-android.bat

# 或分步执行
cargo apk build --package vw-android
adb -s <device> install -r "target\debug\apk\vw-android.apk"
adb -s <device> shell am start -n "rust.vw_android/android.app.NativeActivity"
```

> `run-android.bat` 中硬编码了设备 IP `192.168.31.17`，使用前需确认 adb 已连接对应设备。

### CLI 端

```bash
# 编译
cargo build --package vw-cli

# 运行（示例）
cargo run --package vw-cli -- generate flat
cargo run --package vw-cli -- generate nature
cargo run --package vw-cli -- raycast 0 12 0 1 -0.5 1
cargo run --package vw-cli -- place 0 10 0 stone
cargo run --package vw-cli -- break 0 10 0
cargo run --package vw-cli -- gravity
```

### 通用测试

```bash
# 运行所有库级单元测试（排除 Android 与 Web 目标）
cargo test --workspace --exclude vw-android --exclude vw-web

# 单独测试某个 crate
cargo test --package vw-core
cargo test --package vw-mesh
cargo test --package vw-game
cargo test --package vw-app
cargo test --package vw-cli
```

---

## Crate 依赖关系

```
vw-core          ← 最底层，零外部依赖（仅标准库），含 Camera
  ↑
vw-mesh          ← 依赖 vw-core
  ↑
vw-render-api    ← 依赖 vw-mesh
  ↑
vw-render-wgpu   ← 依赖 vw-render-api, vw-core, vw-mesh
  ↑
vw-game          ← 纯逻辑层，依赖 vw-core, vw-mesh（零渲染依赖）
  ↑
vw-app           ← 依赖 vw-game, vw-render-wgpu, vw-render-api, vw-core
  ↑
vw-desktop / vw-web / vw-android / vw-cli  ← 仅依赖 vw-app（CLI 仅依赖 vw-game, vw-core）
```

> **原则**：上层 crate 禁止跳过抽象直接依赖下层实现。例如游戏逻辑在 `vw-game` 中，不直接引用 `wgpu` 或 `winit`。
>
> `vw-game` 已彻底脱离 `vw-render-api`，`Camera` 已下移至 `vw-core`，`ChunkState` 的渲染字段（`mesh_data`/`transform`/`render_handle`）已全部上移至 `vw-app` 独立管理。`vw-cli` 作为纯逻辑入口，仅依赖 `vw-core` + `vw-game`。

---

## 代码风格与约定

### 语言
- 所有**源代码注释**、**文档字符串**、**用户可见文本**、**日志输出**使用**简体中文**。
- 变量/函数/结构体命名遵循 Rust 蛇形命名法（snake_case），类型使用大驼峰（CamelCase）。

### 注释规范
- 模块级文档使用 `//!`。
- 公共 API 必须附带中文文档注释。
- TODO 格式：`// TODO: 具体描述`，统一放在被注释代码上方或行尾。

### 条件编译
- Android 特有代码用 `#[cfg(target_os = "android")]` 包裹。
- Web 特有代码用 `#[cfg(target_arch = "wasm32")]` 包裹。
- 桌面端与 Web 共用代码用 `#[cfg(not(target_arch = "wasm32"))]` 或 `#[cfg(not(target_os = "android"))]`。

### 输入与平台抽象
- `vw-app/src/input.rs` 是统一输入管理器，将 winit 事件转换为 `vw_game::InputState`。
- 键盘事件始终透传给游戏输入层，防止 egui 焦点残留导致 WASD 失效。
- Android 触摸事件在 UI 区域内被消费，不穿透到输入层（但 `Ended`/`Cancelled` 会通知清除）。

### 渲染相关常量
- WGSL shader 中的常量（如 `SKY_COLOR`、`AMBIENT_INTENSITY`、`SHADOW_BIAS`）与 Rust 代码中的对应值**必须保持一致**。目前 shader 中部分值仍硬编码，未来应统一为单一来源。

---

## 测试策略

- **单元测试**：分布在各 crate 的 `#[cfg(test)]` 模块中。
  - `vw-core`：验证 Chunk 默认值、set/get、fill、平坦/自然地形生成、高度限制。
  - `vw-mesh`：验证空 Chunk 空网格、实心 Chunk 面数、邻居面剔除、空气邻居暴露面。
  - `vw-game`：验证键码切换光标锁定。
  - `vw-app`：输入管理器键盘映射、摇杆与键盘优先级、触摸死区、归一化输出。
- **集成测试**：暂无独立的 `tests/` 目录，主要依赖各 crate 的单元测试覆盖核心算法。
- **手动验证**：
  - `experiments/chunk-meshing` 可独立运行，用于验证 Greedy Meshing 算法。
  - 三端均通过实际运行验证（桌面端最频繁，Android 端通过 `adb logcat` 验证）。

---

## trace_log 逻辑流监控（调试工具）

项目内置通用逻辑流追踪与断言工具，位于 `crates/vw-core/src/trace_log.rs`。

**用途**：追踪复杂逻辑链（如摇杆→输入→移动）、验证跨模块条件、多线程/异步场景调试。

**最简示例（默认流）**：
```rust
vw_core::trace_log::flow_begin();
vw_core::flow_step!("move_vec={:?}", input.move_vec);
vw_core::flow_assert!("move_vec应非零", input.move_vec != Vec2::ZERO);
vw_core::trace_log::flow_end(); // END (1 PASS)
```

**跨线程示例（命名流）**：
```rust
let h = vw_core::trace_log::flow_begin_named("chunk_gen");
let handle = h;
std::thread::spawn(move || {
    vw_core::flow_step_with_handle!(handle, "子线程处理中");
    vw_core::trace_log::flow_end_with_handle(handle);
});
```

完整 API 手册、注意事项、FlowVar 存储用法见 `crates/vw-core/src/trace_log.rs` 顶部模块文档（`//!`）。

> ⚠️ 这是调试工具，定位完问题后应从业务代码中清理，不要长期保留在生产路径中。

---

## 安全与注意事项

- **Android 权限**：APK 不需要网络权限（当前无联网功能），但需要确保 `android-activity` 的 NativeActivity 配置正确。
- **JNI 安全**：`vw-app/src/platform.rs` 中的 JNI 调用都经过 `Ok/Err` 处理，失败时记录 warn 日志并优雅降级，不会 panic。
- **WASM 安全**：Web 端使用 `console_error_panic_hook` 将 Rust panic 捕获为浏览器 console 错误，避免整个页面崩溃。
- **资源路径**：字体通过 `include_bytes!("../../../data/fonts/...")` 在编译期嵌入二进制，**不依赖运行时文件系统**。修改字体文件后需重新编译。
- **Android 沉浸模式**：在 `android_on_create` 中通过 JNI 设置全屏+隐藏导航栏+刘海适配，失败时仅记录日志，不影响启动。
- **Pointer Lock**：Web 端通过 JavaScript 的 `requestPointerLock` 实现鼠标锁定，逗号键切换；桌面端通过 winit 的 `CursorGrabMode::Locked` / `Confined` 实现。

---

## 常见开发任务

### 添加新方块类型
1. 在 `crates/vw-core/src/lib.rs` 的 `BlockId` impl 中新增常量。
2. 在 `crates/vw-render-wgpu/src/shaders/main.wgsl` 的 `block_color()` switch 中添加颜色逻辑。
3. 如有需要，更新 `chunk.generate_terrain()` 中的分层逻辑。

### 修改地形生成参数
- 调整 `crates/vw-game/src/lib.rs` 中 `GameConfig::default()` 的 `world_cx`、`world_cz`、`world_height_blocks`、`max_terrain_height`。
- 这些参数在运行时的 Settings 面板（egui）中也可动态调整。

### 切换世界类型
- `WorldType::Flat`（平坦）与 `WorldType::Nature`（自然噪声）在 Settings 面板中可实时切换。
- 切换后触发**增量式重新生成**：地形数据立即生成，meshing 每帧处理 `BATCH_SIZE=16` 个 chunk，避免卡顿。

### Android 调试
```bash
# 查看应用日志
adb logcat -s "vw_android"

# 截图
adb shell screencap -p /sdcard/screenshot.png
adb pull /sdcard/screenshot.png ./target/screenshot.png

# 强制停止
adb shell am force-stop rust.vw_android

# 一键编译安装启动（默认 debug）
scripts\run-android.bat

# release 模式
scripts\run-android.bat release
```

---

## 外部链接与参考

- `docs/需求/voxel-world-architecture.md`：完整架构方案（含未来 Phase 2~5 的路线图）。
- `docs/教程/三端开发工作流.md`：日常开发循环、无线 adb 配置、常见问题排查。
- `TODO.md`：当前待办事项与已完成功能清单（中文）。


