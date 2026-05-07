//! vw-app — 共用应用逻辑（winit + wgpu + egui）。
//!
//! 被 vw-web（WebAssembly）、vw-client（桌面端）和 vw-android（Android）共用。
//! 平台特定代码（入口、canvas 挂载）由调用方处理。

use std::collections::VecDeque;
use std::sync::Arc;
use vw_core::WorldType;
use vw_game::{GameConfig, GameState, WindowMode};
use vw_render_wgpu::WgpuRenderer;
#[cfg(not(target_arch = "wasm32"))]
use winit::window::Fullscreen;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, StartCause, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};

mod font_config;
mod input;
#[cfg(target_os = "android")]
mod platform;
mod ui;
mod virtual_joystick;
use font_config::{apply_font_config, FontConfig, DEFAULT_HUD_FONT_SIZE};
use input::InputManager;
#[cfg(target_os = "android")]
pub use platform::android_main;
use ui::settings_contents;

#[cfg(target_arch = "wasm32")]
use winit::platform::web::EventLoopExtWebSys;

// ------------------------------------------------------------------
// 公共 API：平台入口
// ------------------------------------------------------------------

/// Web 入口：创建 event loop，挂载 canvas，启动 App。
pub fn web_main() {
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
        wasm_bindgen_futures::spawn_local(web_run());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic!("web_main() should only be called on wasm32 target");
    }
}

const DEFAULT_WINDOW_WIDTH: u32 = 1280;
const DEFAULT_WINDOW_HEIGHT: u32 = 720;

fn default_window_attrs() -> winit::window::WindowAttributes {
    Window::default_attributes()
        .with_title("Voxel World — wgpu")
        .with_inner_size(PhysicalSize::new(
            DEFAULT_WINDOW_WIDTH,
            DEFAULT_WINDOW_HEIGHT,
        ))
}

#[cfg(target_arch = "wasm32")]
async fn web_run() {
    let event_loop = EventLoop::new().unwrap();
    #[allow(deprecated)]
    let window = event_loop
        .create_window(default_window_attrs())
        .unwrap_or_else(|e| panic!("Failed to create window: {:?}", e));

    // 将 canvas 挂载到 DOM
    {
        use winit::platform::web::WindowExtWebSys;
        let canvas = window.canvas().unwrap();
        let document = web_sys::window().unwrap().document().unwrap();
        let body = document.body().unwrap();
        let style = canvas.style();
        style.set_property("width", "100%").unwrap();
        style.set_property("height", "100%").unwrap();
        style.set_property("display", "block").unwrap();
        body.append_child(&canvas).unwrap();
    }

    let app = App::new_async(window).await;
    event_loop.spawn_app(app);
}

#[cfg(windows)]
extern "system" {
    fn timeBeginPeriod(uPeriod: u32) -> u32;
    fn timeEndPeriod(uPeriod: u32) -> u32;
}

/// Desktop 入口：同步阻塞运行。
/// 
/// 命令行参数：
/// - `--extreme` / `-e`：启用极限性能测试模式（64×64 世界、无限制帧率、独占全屏）
pub fn desktop_main(extreme: bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[cfg(windows)]
        unsafe {
            timeBeginPeriod(1);
        }

        let event_loop = EventLoop::new().unwrap();
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
        #[allow(deprecated)]
        let window = event_loop.create_window(default_window_attrs()).unwrap();
        let mut app = pollster::block_on(App::new_async(window, extreme));
        let result = event_loop.run_app(&mut app);

        #[cfg(windows)]
        unsafe {
            timeEndPeriod(1);
        }

        result.unwrap();
    }
    #[cfg(target_arch = "wasm32")]
    {
        panic!("desktop_main() should only be called on non-wasm target");
    }
}

// ------------------------------------------------------------------
// 应用
// ------------------------------------------------------------------

pub struct App {
    window: Option<Arc<Window>>,
    renderer: Option<WgpuRenderer>,
    game_state: Option<GameState>,
    input_manager: InputManager,
    last_update: web_time::Instant,
    title_timer: f32,
    real_fps_frames: u32,
    real_fps_timer: f32,
    real_fps_display: usize,
    // 下一帧目标渲染时间（固定帧率时用 WaitUntil 控制 event loop）
    render_target: Option<web_time::Instant>,

    // egui
    egui_ctx: egui::Context,
    egui_winit: Option<egui_winit::State>,
    egui_renderer: Option<egui_wgpu::Renderer>,
    settings_open: bool,
    settings_anim: f32,
    last_frame_cursor_locked: bool,
    last_window_mode: WindowMode,
    last_exclusive_video_mode: Option<(u32, u32, u32)>,
    windowed_size: Option<PhysicalSize<u32>>,
    windowed_position: Option<winit::dpi::PhysicalPosition<i32>>,
    #[cfg(target_os = "android")]
    android_surface_needs_reconfig: bool,
    /// 是否启用极限性能测试模式（由桌面端命令行参数传入）。
    extreme_mode: bool,

    // Android 应用句柄（用于 JNI 调用）
    #[cfg(target_os = "android")]
    android_app: Option<android_activity::AndroidApp>,

    // 需要重建区域合批 mesh 的区域坐标集合（region_x, region_z）。
    dirty_regions: std::collections::HashSet<(i32, i32, i32)>,
    // 已加载到 game_state.chunks 中的 chunk 坐标集合，用于 O(1) 存在性判断。
    loaded_chunk_keys: std::collections::HashSet<(i32, i32, i32)>,
    // 每个 region 还有多少 chunk 在 pending_chunks 队列中未消费（region 稳定后才 upload）。
    pending_region_count: std::collections::HashMap<(i32, i32, i32), usize>,
    // UI 安全边距（物理像素，[left, top, right, bottom]）
    safe_insets: [f32; 4],
    #[cfg(target_os = "android")]
    safe_insets_inited: bool,
    // 显示器视频模式缓存（开局枚举一次，避免每帧查询系统）
    video_modes: Vec<(u32, u32, u32)>,
    // FPS 显示历史（每 0.5s 一条，与 HUD 同步）
    fps_display_history: Vec<usize>,
    /// 帧时间诊断开关。
    frame_diag_enabled: bool,
    /// 帧时间诊断累加器。
    #[allow(dead_code)]
    frame_diag: FrameDiagnostics,
    /// 世界重生成完成日志是否已打印（防刷屏）。
    world_regen_logged: bool,
    /// 当前进程内存占用（MB），每 1s 刷新一次。
    memory_mb: u64,
    /// 内存刷新计时器。
    memory_refresh_timer: f32,
    /// 上一帧的加载形状（用于检测 UI 切换后强制刷新）。
    last_load_shape: vw_game::LoadShape,
    /// 上一帧的渲染模式（用于检测 UI 切换后强制刷新）。
    last_render_mode: vw_game::RenderMode,
    /// PerChunk 模式下待卸载的 chunk 队列（限流卸载用）。
    pending_unload: VecDeque<(i32, i32, i32)>,
}

/// 帧时间诊断累加器。
struct FrameDiagnostics {
    sample_count: usize,
    update_acc: f32,
    rebuild_acc: f32,
    upload_acc: f32,
    begin_render_acc: f32,
    gizmos_acc: f32,
    render_world_acc: f32,
    egui_acc: f32,
    submit_acc: f32,
    apply_changes_acc: f32,
    total_acc: f32,
}

#[allow(dead_code)]
impl FrameDiagnostics {
    fn new() -> Self {
        Self {
            sample_count: 0,
            update_acc: 0.0,
            rebuild_acc: 0.0,
            upload_acc: 0.0,
            begin_render_acc: 0.0,
            gizmos_acc: 0.0,
            render_world_acc: 0.0,
            egui_acc: 0.0,
            submit_acc: 0.0,
            apply_changes_acc: 0.0,
            total_acc: 0.0,
        }
    }

    fn reset(&mut self) {
        self.sample_count = 0;
        self.update_acc = 0.0;
        self.rebuild_acc = 0.0;
        self.upload_acc = 0.0;
        self.begin_render_acc = 0.0;
        self.gizmos_acc = 0.0;
        self.render_world_acc = 0.0;
        self.egui_acc = 0.0;
        self.submit_acc = 0.0;
        self.apply_changes_acc = 0.0;
        self.total_acc = 0.0;
    }

    fn report(&self) {
        let n = self.sample_count.max(1) as f32;
        log::info!(
            "[FrameDiag] avg over {} frames | total={:.2}ms | update={:.2} | rebuild={:.2} | upload={:.2} | begin={:.2} | gizmos={:.2} | world={:.2} | egui={:.2} | submit={:.2} | apply={:.2}",
            self.sample_count,
            self.total_acc / n,
            self.update_acc / n,
            self.rebuild_acc / n,
            self.upload_acc / n,
            self.begin_render_acc / n,
            self.gizmos_acc / n,
            self.render_world_acc / n,
            self.egui_acc / n,
            self.submit_acc / n,
            self.apply_changes_acc / n,
        );
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    /// 通用初始化。
    pub fn new() -> Self {
        let egui_ctx = egui::Context::default();
        let font_config = FontConfig::default();
        apply_font_config(&egui_ctx, &font_config);

        Self {
            window: None,
            renderer: None,
            game_state: None,
            input_manager: InputManager::new([0, 0], GameConfig::default().touch_look_sensitivity),
            last_update: web_time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            render_target: None,
            egui_ctx,
            egui_winit: None,
            egui_renderer: None,
            settings_open: false,
            settings_anim: 0.0,
            last_frame_cursor_locked: false,
            last_window_mode: WindowMode::Windowed,
            last_exclusive_video_mode: None,
            windowed_size: None,
            windowed_position: None,
            #[cfg(target_os = "android")]
            android_surface_needs_reconfig: false,
            #[cfg(target_os = "android")]
            android_app: None,
            dirty_regions: std::collections::HashSet::new(),
            loaded_chunk_keys: std::collections::HashSet::new(),
            pending_region_count: std::collections::HashMap::new(),
            safe_insets: [0.0; 4],
            #[cfg(target_os = "android")]
            safe_insets_inited: false,
            video_modes: Vec::new(),
            fps_display_history: Vec::with_capacity(120),
            extreme_mode: false,
            frame_diag_enabled: false,
            frame_diag: FrameDiagnostics::new(),
            world_regen_logged: false,
            memory_mb: 0,
            memory_refresh_timer: 0.0,
            last_load_shape: vw_game::LoadShape::Cylinder,
            last_render_mode: vw_game::RenderMode::PerChunk,
            pending_unload: VecDeque::new(),
        }
    }

    /// Android 用：带 android_app 句柄的初始化。
    #[cfg(target_os = "android")]
    pub fn new_android(android_app: android_activity::AndroidApp, extreme: bool) -> Self {
        let mut app = Self::new();
        app.android_app = Some(android_app);
        app.extreme_mode = extreme;
        app
    }

    pub async fn new_async(window: Window, extreme: bool) -> Self {
        let mut app = Self::new();
        app.extreme_mode = extreme;
        app.init_async(Arc::new(window), extreme).await;
        app
    }

    async fn init_async(&mut self, window: Arc<Window>, extreme: bool) {
        let config = if extreme {
            vw_game::GameConfig::extreme_perf_test()
        } else {
            vw_game::GameConfig::default()
        };
        // 固定世界默认用 Flat（有限范围、层级清晰），动态无限世界默认用 Nature（噪声地形）
        let world_type = if config.world_gen.is_dynamic {
            WorldType::Nature
        } else {
            WorldType::Flat
        };
        let mut renderer = WgpuRenderer::new(
                window.clone(),
                config.fog_near,
                config.fog_far,
                config.shadow_half_size,
                config.shadow_bias,
                config.shadow_map_size,
            )
            .await
            .expect("渲染器初始化失败");
        let surface_format = renderer.surface_format();
        let game_state = GameState::new_with_world_type(config, world_type);
        renderer.set_block_world_size(game_state.config.block_size);

        // 注：初始 chunk 在后台线程异步生成，同步上传已废弃。
        // chunk 的 GPU 上传由 consume_pending_chunks → dirty_regions → upload_dirty_regions 负责。

        let viewport_id = self.egui_ctx.viewport_id();
        let egui_winit = egui_winit::State::new(
            self.egui_ctx.clone(),
            viewport_id,
            &window,
            None,
            None,
            Some(2048),
        );

        let egui_renderer =
            egui_wgpu::Renderer::new(renderer.device(), surface_format, None, 1, false);

        self.window = Some(window.clone());
        self.renderer = Some(renderer);
        self.game_state = Some(game_state);
        self.egui_winit = Some(egui_winit);
        self.egui_renderer = Some(egui_renderer);
        self.last_update = web_time::Instant::now();
        self.windowed_size = Some(window.inner_size());
        self.windowed_position = window.outer_position().ok();
        self.video_modes = self.enumerate_video_modes();
        self.apply_window_mode();
        if let Some(gs) = &self.game_state {
            self.last_window_mode = gs.config.window_mode;
            self.last_exclusive_video_mode = gs.config.exclusive_video_mode;
        }
        self.update_cursor_lock();
    }

    #[cfg(target_arch = "wasm32")]
    fn apply_window_mode(&self) {
        // Web 端不支持全屏切换
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_window_mode(&self) {
        let Some(window) = &self.window else { return };
        let Some(game_state) = &self.game_state else {
            return;
        };
        let mode = game_state.config.window_mode;
        let fs = match mode {
            WindowMode::Windowed => None,
            WindowMode::Borderless => Some(Fullscreen::Borderless(None)),
            WindowMode::Exclusive => {
                if let Some(monitor) = window.primary_monitor() {
                    let modes: Vec<_> = monitor.video_modes().collect();
                    if modes.is_empty() {
                        log::warn!("无法获取视频模式，回退到无边框全屏");
                        Some(Fullscreen::Borderless(None))
                    } else {
                        let chosen =
                            game_state
                                .config
                                .exclusive_video_mode
                                .and_then(|(w, h, hz)| {
                                    modes
                                        .iter()
                                        .find(|m| {
                                            let size = m.size();
                                            size.width == w
                                                && size.height == h
                                                && m.refresh_rate_millihertz() == hz
                                        })
                                        .cloned()
                                });
                        if let Some(vm) = chosen {
                            log::info!(
                                "独占全屏: {}x{} @ {}Hz",
                                vm.size().width,
                                vm.size().height,
                                vm.refresh_rate_millihertz() / 1000
                            );
                            Some(Fullscreen::Exclusive(vm))
                        } else {
                            let vm = modes.into_iter().next().unwrap();
                            log::info!(
                                "独占全屏（默认）: {}x{} @ {}Hz",
                                vm.size().width,
                                vm.size().height,
                                vm.refresh_rate_millihertz() / 1000
                            );
                            Some(Fullscreen::Exclusive(vm))
                        }
                    }
                } else {
                    log::warn!("无法获取主显示器，回退到无边框全屏");
                    Some(Fullscreen::Borderless(None))
                }
            }
        };
        window.set_fullscreen(fs);
    }

    fn update_cursor_lock(&self) {
        let Some(window) = &self.window else { return };
        let Some(game_state) = &self.game_state else {
            return;
        };
        use winit::window::CursorGrabMode;
        let grab_result = if game_state.cursor_locked {
            window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
        } else {
            window.set_cursor_grab(CursorGrabMode::None)
        };
        match grab_result {
            Ok(()) => log::info!(
                "[cursor] grab={:?} visible={}",
                if game_state.cursor_locked {
                    "Locked/Confined"
                } else {
                    "None"
                },
                !game_state.cursor_locked
            ),
            Err(e) => log::warn!("[cursor] grab FAILED: {:?}", e),
        }
        window.set_cursor_visible(!game_state.cursor_locked);
    }

    #[cfg(target_os = "android")]
    fn try_android_init(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match event_loop.create_window(default_window_attrs()) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("创建窗口失败: {:?}", e);
                return;
            }
        };
        let size = window.inner_size();
        self.input_manager.on_resized(size);
        pollster::block_on(self.init_async(window));
    }
}

impl ApplicationHandler for App {
    #[allow(unused_variables)]
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        {
            if self.window.is_some() {
                if let (Some(renderer), Some(window)) = (&mut self.renderer, self.window.clone()) {
                    renderer.recreate_surface(window);
                    log::info!("[Android] resumed, surface recreated");
                }
            } else {
                self.try_android_init(event_loop);
            }
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(target_os = "android")]
        {
            if let Some(renderer) = &mut self.renderer {
                renderer.suspend_surface();
                log::info!("[Android] suspended, surface dropped");
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // egui 优先消费事件
        if let Some(egui_winit) = &mut self.egui_winit {
            if let Some(window) = &self.window {
                // Android 触摸事件：已被认领的优先给 input_manager，避免被 UI 截断
                if let WindowEvent::Touch(touch) = &event {
                    if self.input_manager.is_touch_claimed(touch.id) {
                        self.input_manager.on_window_event(&event);
                        if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                            let _ = egui_winit.on_window_event(window, &event);
                        }
                        return;
                    }
                }

                let response = egui_winit.on_window_event(window, &event);
                // 键盘事件始终透传给游戏输入层（egui 焦点残留会导致 WASD 失效）
                if matches!(event, WindowEvent::KeyboardInput { .. }) {
                    self.input_manager.on_window_event(&event);
                }

                // Android 触摸事件处理
                if let WindowEvent::Touch(touch) = &event {
                    let scale_factor = window.scale_factor() as f32;
                    let egui_pos = egui::pos2(
                        touch.location.x as f32 / scale_factor,
                        touch.location.y as f32 / scale_factor,
                    );
                    let in_ui = self.egui_ctx.layer_id_at(egui_pos).is_some_and(|layer| {
                        let is_joystick = layer.id == egui::Id::new("joystick");
                        !is_joystick && layer.order != egui::Order::Background
                    });

                    log::info!(
                        "[App Touch] phase={:?} id={} pos=({:.0},{:.0}) egui_consumed={} in_ui={}",
                        touch.phase,
                        touch.id,
                        touch.location.x,
                        touch.location.y,
                        response.consumed,
                        in_ui
                    );

                    match touch.phase {
                        TouchPhase::Started => {
                            // 先给 input_manager 捕获摇杆
                            self.input_manager.on_window_event(&event);
                            // Android：任何触摸开始都启用操作输入
                            #[cfg(target_os = "android")]
                            if let Some(game_state) = &mut self.game_state {
                                game_state.cursor_locked = true;
                            }
                            // 修复：先判断是否在 UI 区域（排除摇杆），再检查 is_touch_claimed。
                            // 因为 on_window_event 会无条件设置 look_touch，如果先检查
                            // is_touch_claimed 则永远走不到 clear_look_touch 的分支。
                            if !self.input_manager.joystick().is_active()
                                && (response.consumed || in_ui)
                            {
                                self.input_manager.clear_look_touch();
                                return;
                            }
                            if self.input_manager.is_touch_claimed(touch.id) {
                                return;
                            }
                        }
                        TouchPhase::Moved => {
                            if response.consumed || in_ui {
                                return;
                            }
                            self.input_manager.on_window_event(&event);
                        }
                        TouchPhase::Ended | TouchPhase::Cancelled => {
                            self.input_manager.on_window_event(&event);
                        }
                    }
                    return;
                } else if response.consumed && !matches!(event, WindowEvent::KeyboardInput { .. }) {
                    return;
                }
            }
        }

        match &event {
            WindowEvent::CloseRequested => {
                self.print_fps_stats();
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                log::info!("[DEBUG] Resized: ({},{})", new_size.width, new_size.height);
                if new_size.width > 0 && new_size.height > 0 {
                    if let Some(renderer) = &mut self.renderer {
                        renderer.resize(*new_size);
                    }
                    self.input_manager.on_resized(*new_size);
                }
            }
            WindowEvent::KeyboardInput {
                event: key_event, ..
            } => {
                if let PhysicalKey::Code(code) = key_event.physical_key {
                    if code == WinitKeyCode::F11 && key_event.state == ElementState::Pressed {
                        if let Some(game_state) = &mut self.game_state {
                            game_state.config.window_mode = match game_state.config.window_mode {
                                WindowMode::Windowed => WindowMode::Borderless,
                                WindowMode::Borderless => WindowMode::Exclusive,
                                WindowMode::Exclusive => WindowMode::Windowed,
                            };
                            log::info!("F11 切换窗口模式: {:?}", game_state.config.window_mode);
                        }
                    }
                    if code == WinitKeyCode::Escape && key_event.state == ElementState::Pressed {
                        self.print_fps_stats();
                        event_loop.exit();
                        return;
                    }
                    if code == WinitKeyCode::KeyG
                        && key_event.state == ElementState::Pressed
                        && !key_event.repeat
                    {
                        if let Some(renderer) = &mut self.renderer {
                            renderer.set_show_chunk_boundaries(!renderer.show_chunk_boundaries());
                        }
                    }
                    // 2 切换固定大小立方体显示/隐藏
                    if code == WinitKeyCode::Digit2
                        && key_event.state == ElementState::Pressed
                        && !key_event.repeat
                    {
                        if let Some(renderer) = &mut self.renderer {
                            renderer.gizmos_mut().toggle();
                        }
                    }
                    // Tab 键在 egui 内部监听（此处被 egui_winit 消费，走不到）
                }
                self.input_manager.on_window_event(&event);
            }
            WindowEvent::MouseInput {
                button: winit::event::MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                if let Some(game_state) = &mut self.game_state {
                    if !game_state.cursor_locked {
                        game_state.cursor_locked = true;
                    } else {
                        game_state.break_focus_block();
                    }
                }
            }
            WindowEvent::MouseInput {
                button: winit::event::MouseButton::Right,
                state: ElementState::Pressed,
                ..
            } => {
                if let Some(game_state) = &mut self.game_state {
                    if game_state.cursor_locked {
                        let block = game_state.selected_block;
                        game_state.place_focus_block(block);
                    }
                }
            }

            WindowEvent::Touch(_) => {
                self.input_manager.on_window_event(&event);
                // Android：触摸任意位置启用操作输入（等效于桌面端点击锁定）
                if cfg!(target_os = "android") {
                    if let Some(game_state) = &mut self.game_state {
                        if !game_state.cursor_locked {
                            game_state.cursor_locked = true;
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
                // 固定帧率：推进下一帧目标时间
                if let Some(game_state) = &self.game_state {
                    if let vw_game::FrameRateMode::Fixed(target_fps) = game_state.config.mode {
                        let frame_duration = std::time::Duration::from_secs_f32(1.0 / target_fps as f32);
                        if let Some(target) = &mut self.render_target {
                            *target += frame_duration;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        self.input_manager.on_device_event(&event);
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(game_state) = &self.game_state {
            if let vw_game::FrameRateMode::Fixed(target_fps) = game_state.config.mode {
                let frame_duration = std::time::Duration::from_secs_f32(1.0 / target_fps as f32);
                let now = web_time::Instant::now();
                let target = self.render_target.get_or_insert(now + frame_duration);
                if *target <= now {
                    // 已经落后，不追帧，从当前时间重新开始
                    *target = now + frame_duration;
                }
                event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(*target));
                return;
            }
        }
        // 无限制模式：Poll
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    /// 由 chunk 坐标计算世界空间 Transform。
    fn chunk_transform(cx: i32, cy: i32, cz: i32, block_size: f32) -> vw_render_api::Transform {
        use glam::Vec3;
        let offset = Vec3::new(
            cx as f32 * vw_core::CHUNK_SIZE as f32 * block_size,
            cy as f32 * vw_core::CHUNK_SIZE as f32 * block_size,
            cz as f32 * vw_core::CHUNK_SIZE as f32 * block_size,
        );
        vw_render_api::Transform {
            position: offset.to_array(),
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [block_size, block_size, block_size],
        }
    }

    /// 打印 FPS 历史记录（程序退出前调用，每 1s 一条，与 HUD 同步）。
    fn print_fps_stats(&self) {
        if self.fps_display_history.is_empty() {
            return;
        }
        log::info!("[BEGIN] FPS 历史 (共 {} 条)", self.fps_display_history.len());
        for chunk in self.fps_display_history.chunks(10) {
            let line = chunk
                .iter()
                .map(|&fps| format!("{:>3}", fps))
                .collect::<Vec<_>>()
                .join(" ");
            log::info!("  {}", line);
        }
        log::info!("[END]");
    }

    /// 计算 Billboard 朝向：让面片始终面向 `camera_pos`。
    ///
    /// 返回 `Some(Quat)`，若 `billboard_pos` 与 `camera_pos` 重合则返回 `None`。
    fn billboard_quat(billboard_pos: glam::Vec3, camera_pos: glam::Vec3) -> Option<glam::Quat> {
        let to_camera = camera_pos - billboard_pos;
        let forward = to_camera.try_normalize()?;
        let world_up = glam::Vec3::Y;
        let right = world_up.cross(forward);
        let right = if right.length_squared() > 0.001 {
            right.normalize()
        } else {
            glam::Vec3::X.cross(forward).normalize()
        };
        let up = forward.cross(right);
        Some(glam::Quat::from_mat3(&glam::Mat3::from_cols(
            forward, up, -right,
        )))
    }

    /// 重建所有 dirty chunk 的 mesh（不直接上传 GPU，只标记 region dirty）。
    /// 返回实际重建的 chunk 数。
    fn rebuild_dirty_chunk_meshes(&mut self) -> usize {
        let (Some(game_state), Some(_renderer)) = (&mut self.game_state, &mut self.renderer) else {
            return 0;
        };
        let region_size = game_state.config.region_size as i32;

        // HashSet drain
        let to_rebuild: Vec<(i32, i32, i32)> = game_state.dirty_chunks.drain().collect();

        let mut dirty_region_set = std::collections::HashSet::new();
        for (cx, cy, cz) in &to_rebuild {
            let Some(cs) = game_state.chunks.get(&(*cx, *cy, *cz)) else { continue; };
            let mesh = if cs.chunk.is_empty() {
                vw_mesh::Mesh { vertices: vec![], indices: vec![] }
            } else {
                let neighbors = build_neighbors_for_states(&game_state.chunks, *cx, *cy, *cz);
                vw_mesh::greedy_mesh_with_neighbors(&cs.chunk, neighbors)
            };
            // mesh 计算完后先释放不可变借用，再获取可变借用来赋值
            let cs = game_state.chunks.get_mut(&(*cx, *cy, *cz)).unwrap();
            cs.mesh = Some(mesh);
            let rx = cx.div_euclid(region_size);
            let ry = cy.div_euclid(region_size);
            let rz = cz.div_euclid(region_size);
            self.dirty_regions.insert((rx, ry, rz));
            dirty_region_set.insert((rx, ry, rz));
        }
        if !to_rebuild.is_empty() {
            log::info!(
                "[Dirty] 重建 {} 个 chunk mesh，标记 {} 个 region 为 dirty",
                to_rebuild.len(),
                dirty_region_set.len()
            );
        }
        to_rebuild.len()
    }

    /// 将 dirty region 内所有 chunk mesh 合并上传为单个 GPU buffer。
    /// 每帧处理所有标记为 dirty 的区域。
    /// 若玩家位于刚上传的 region 内，会触发防覆盖检测。
    /// 返回实际上传的 region 数。
    fn upload_dirty_regions(&mut self) -> usize {
        let t0 = web_time::Instant::now();
        let (Some(game_state), Some(renderer)) = (&mut self.game_state, &mut self.renderer) else {
            return 0;
        };
        if self.dirty_regions.is_empty() {
            return 0;
        }

        let block_size = game_state.config.block_size;
        let region_size = game_state.config.region_size as i32;

        // 玩家当前所在 region（提前计算，避免循环中重复算）
        let pos = game_state.camera_controller.position();
        let player_cx = (pos[0] / block_size).floor() as i32 / vw_core::CHUNK_SIZE as i32;
        let player_cy = (pos[1] / block_size).floor() as i32 / vw_core::CHUNK_SIZE as i32;
        let player_cz = (pos[2] / block_size).floor() as i32 / vw_core::CHUNK_SIZE as i32;
        let player_ry = player_cy.div_euclid(region_size);
        let player_rx = player_cx.div_euclid(region_size);
        let player_rz = player_cz.div_euclid(region_size);

        // 取出所有 dirty region，避免迭代时修改集合
        let dirty: Vec<(i32, i32, i32)> = self.dirty_regions.drain().collect();
        let mut total_meshes = 0usize;
        let mut player_in_dirty_region = false;

        let is_per_region = game_state.config.world_gen.render_mode == vw_game::RenderMode::PerRegion;

        for (rx, ry, rz) in &dirty {
            let pending = self.pending_region_count.get(&(*rx, *ry, *rz)).copied().unwrap_or(0);
            // PerRegion 模式：所有 region 都必须等 pending 为 0 才上传（整 region 一起出现）
            // PerChunk 模式：仅玩家所在 region 严格要求稳定，其他 region 允许提前上传
            if pending > 0 {
                if is_per_region || (*rx == player_rx && *ry == player_ry && *rz == player_rz) {
                    self.dirty_regions.insert((*rx, *ry, *rz));
                    continue;
                }
            }
            // PerChunk 模式：其他 region 允许有少量 pending 时上传（避免永远延迟）

            let mut meshes = Vec::new();
            // 通过 region_index 直接获取该 region 的 chunk 坐标列表
            if let Some(chunk_keys) = game_state.region_index.get(&(*rx, *ry, *rz)) {
                for &key in chunk_keys {
                    if let Some(cs) = game_state.chunks.get(&key) {
                        if let Some(mesh) = &cs.mesh {
                            if !mesh.indices.is_empty() {
                                let mesh_data = vw_render_api::mesh_to_data(mesh);
                                let transform = Self::chunk_transform(key.0, key.1, key.2, block_size);
                                meshes.push((mesh_data, transform));
                            }
                        }
                    }
                }
            }
            total_meshes += meshes.len();
            renderer.upload_region_mesh(*rx, *ry, *rz, &meshes);

            // 若玩家位于本 region，标记需要防覆盖检查
            if *rx == player_rx && *ry == player_ry && *rz == player_rz {
                player_in_dirty_region = true;
            }
        }

        if player_in_dirty_region {
            game_state.resolve_player_overlap();
        }

        let uploaded = dirty.len() - self.dirty_regions.len();
        let delayed = self.dirty_regions.len();
        if uploaded > 0 || delayed > 0 {
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            log::info!(
                "[RegionBatch] 上传 {} 个 region（{} 个 mesh），延迟 {} 个 region | 耗时 {:.2}ms",
                uploaded, total_meshes, delayed, ms
            );
        }
        uploaded
    }

    fn render_frame(&mut self) {
        let frame_start = web_time::Instant::now();

        // 1. 更新帧状态（时间、输入、动画、游戏逻辑、FPS）
        let t0 = web_time::Instant::now();
        let (_dt, _input) = self.update_frame_state();
        let t_update = t0.elapsed().as_secs_f32() * 1000.0;

        // 2. 重建 dirty chunk mesh（方块修改后触发）
        let t0 = web_time::Instant::now();
        let rebuilt = self.rebuild_dirty_chunk_meshes();
        let t_rebuild = t0.elapsed().as_secs_f32() * 1000.0;

        // 3. 区域合批上传（将 dirty region 的 chunk mesh 合并到 GPU）
        let t0 = web_time::Instant::now();
        let uploaded = self.upload_dirty_regions();
        let t_upload = t0.elapsed().as_secs_f32() * 1000.0;

        // 记录重建耗时到 perf_stats（只在有实际工作时更新，保持数值停留）
        if rebuilt > 0 || uploaded > 0 {
            if let Some(game_state) = &mut self.game_state {
                game_state.perf_stats.last_rebuild_ms = t_rebuild + t_upload;
            }
        }

        // 4. 准备渲染目标（Surface → TextureView → CommandEncoder）
        let t0 = web_time::Instant::now();
        let Some((mut encoder, view, output)) = self.begin_render_frame() else {
            return;
        };
        let t_begin = t0.elapsed().as_secs_f32() * 1000.0;

        // 4. 渲染 Gizmos 演示场景（含太阳）
        let t0 = web_time::Instant::now();
        let enable_gizmos = self.renderer.as_ref().map_or(true, |r| r.diagnostics.enable_gizmos);
        if enable_gizmos {
            self.draw_gizmos_scene(&mut encoder);

            // TODO: 太阳光应该是一个独立的渲染 pass，且不受玩家视角限制（即使玩家在室内也能看到太阳光照射的效果）。目前为了测试先放在这里，后续需要重构。
            // TODO: 现在只能gizmos开启时才可见, 后续要修复.
            // 测试太阳代码
            if let (Some(renderer), Some(game_state)) = (&mut self.renderer, &self.game_state) {
                let camera_pos = glam::Vec3::from(game_state.camera().position);

                // 获取太阳方向（指向地面）
                let sun_dir_array = game_state.day_night.sun_direction();
                let sun_dir = glam::Vec3::from_array(sun_dir_array);
                let sky_dir = -sun_dir; // 从地面指向天空

                // 太阳世界位置 = 相机 + 天空方向 × 固定距离
                let sun_distance = 400.0;
                let sun_world_pos = camera_pos + sky_dir.normalize() * sun_distance;

                // 使用新的旋转计算
                if let Some(rot) = Self::billboard_quat(sun_world_pos, camera_pos) {
                    renderer.gizmos_mut().draw_fixed_plane(
                        sun_world_pos,
                        rot,
                        120.0,
                        [1.0, 1.0, 0.2],
                        glam::Vec3::ONE,
                        glam::Vec3::ONE,
                        1.0,
                    );
                }
            }
        }
        let t_gizmos = t0.elapsed().as_secs_f32() * 1000.0;

        // 5. 渲染世界（阴影 + 主渲染）
        let t0 = web_time::Instant::now();
        let enable_world = self.renderer.as_ref().map_or(true, |r| r.diagnostics.enable_world_render);
        if enable_world {
            self.render_world_scene(&mut encoder, &view);
        }
        let t_world = t0.elapsed().as_secs_f32() * 1000.0;

        // 6. 渲染 egui UI，收集 world_type_change（可通过诊断开关关闭）
        let t0 = web_time::Instant::now();
        let enable_egui = self.renderer.as_ref().map_or(true, |r| r.diagnostics.enable_egui);
        let world_type_change = if enable_egui {
            self.render_egui_ui(&mut encoder, &view)
        } else {
            None
        };
        let t_egui = t0.elapsed().as_secs_f32() * 1000.0;

        // 7. 提交命令队列并显示到屏幕
        let t0 = web_time::Instant::now();
        self.submit_frame(encoder, output);
        let t_submit = t0.elapsed().as_secs_f32() * 1000.0;

        // 8. 应用待处理的状态变更（世界类型、增量生成、光标、窗口模式）
        let t0 = web_time::Instant::now();
        self.apply_pending_changes(world_type_change);
        let t_apply = t0.elapsed().as_secs_f32() * 1000.0;

        // 9. 累加诊断数据并定期报告
        if self.frame_diag_enabled {
            let t_total = frame_start.elapsed().as_secs_f32() * 1000.0;
            let diag = &mut self.frame_diag;
            diag.sample_count += 1;
            diag.update_acc += t_update;
            diag.rebuild_acc += t_rebuild;
            diag.upload_acc += t_upload;
            diag.begin_render_acc += t_begin;
            diag.gizmos_acc += t_gizmos;
            diag.render_world_acc += t_world;
            diag.egui_acc += t_egui;
            diag.submit_acc += t_submit;
            diag.apply_changes_acc += t_apply;
            diag.total_acc += t_total;
            if diag.sample_count >= 60 {
                diag.report();
                diag.reset();
            }
        }

        // 帧率限制已移至 event loop（WaitUntil），此处不再做 spin_loop/sleep
    }

    /// 更新一帧的时间、输入、动画、游戏逻辑与 FPS 计数。
    ///
    /// 返回 `(dt, input)` 供后续阶段使用。
    fn update_frame_state(&mut self) -> (f32, vw_game::InputState) {
        let now = web_time::Instant::now();
        let dt = (now - self.last_update).as_secs_f32();
        self.last_update = now;

        let input = self.input_manager.build();

        // Android：获取刘海安全边距（保留检测能力，暂不应用到 UI）
        #[cfg(target_os = "android")]
        if !self.safe_insets_inited {
            if let Some(ref app) = self.android_app {
                self.safe_insets = crate::platform::get_safe_insets(app);
                self.safe_insets_inited = true;
            }
        }

        // 设置面板动画（ease-out，带来干脆的手感）
        self.animate_settings_panel(dt);

        // 更新游戏逻辑 + FPS 计数
        if let Some(game_state) = &mut self.game_state {
            game_state.update(dt, &input);
            // 相机位置同步到玩家位置（当前相机即玩家）
            game_state.player_position = game_state.camera_controller.position();
            game_state.sync_camera_to_player();

            // 动态加载/卸载触发：每帧检测 / chunk 跨越事件驱动 / 配置切换
            let shape_changed = game_state.config.world_gen.load_shape != self.last_load_shape;
            if shape_changed {
                self.last_load_shape = game_state.config.world_gen.load_shape;
            }
            let mode_changed = game_state.config.world_gen.render_mode != self.last_render_mode;
            if mode_changed {
                self.last_render_mode = game_state.config.world_gen.render_mode;
                // 渲染模式切换时清空所有 GPU mesh，下帧按新模式重建
                if let Some(renderer) = &mut self.renderer {
                    renderer.clear_region_meshes();
                }
                self.dirty_regions.clear();
                // 切换后强制触发一次完整重新计算
            }
            let should_update = game_state.config.world_gen.is_dynamic
                && (game_state.config.world_gen.load_every_frame
                    || game_state.check_player_chunk_moved()
                    || shape_changed
                    || mode_changed);
            if should_update {
                let region_size = game_state.config.region_size as i32;
                let (to_generate, to_unload) = game_state.update_region_loading();

                // 执行卸载
                let is_per_chunk = game_state.config.world_gen.render_mode == vw_game::RenderMode::PerChunk;
                if is_per_chunk {
                    // PerChunk 模式：待卸载 chunk 加入队列，限流逐帧处理
                    for key in to_unload {
                        if !self.pending_unload.contains(&key) {
                            self.pending_unload.push_back(key);
                        }
                    }
                    // 过滤掉已回到范围内的 chunk（玩家可能往回走了）
                    {
                        let bs = game_state.config.block_size;
                        let pcx = (game_state.player_position[0] / bs).floor() as i32 / vw_core::CHUNK_SIZE as i32;
                        let pcy = (game_state.player_position[1] / bs).floor() as i32 / vw_core::CHUNK_SIZE as i32;
                        let pcz = (game_state.player_position[2] / bs).floor() as i32 / vw_core::CHUNK_SIZE as i32;
                        let unload_r = game_state.config.world_gen.load_radius_chunks
                            + game_state.config.world_gen.unload_buffer_chunks;
                        let shape = game_state.config.world_gen.load_shape;
                        self.pending_unload.retain(|key| {
                            if !game_state.chunks.contains_key(key) {
                                return false;
                            }
                            let dx = key.0 - pcx;
                            let dy = key.1 - pcy;
                            let dz = key.2 - pcz;
                            match shape {
                                vw_game::LoadShape::Cylinder => {
                                    dx * dx + dz * dz > unload_r * unload_r || dy.abs() > unload_r
                                }
                                vw_game::LoadShape::Cube => {
                                    dx.abs() > unload_r || dy.abs() > unload_r || dz.abs() > unload_r
                                }
                            }
                        });
                    }
                    // 每帧最多卸载 unload_limit 个 chunk（与快轨对称）
                    let unload_limit = game_state.config.world_gen.fast_track_max_per_frame as usize;
                    let mut unloaded = 0usize;
                    while unloaded < unload_limit {
                        let Some(key) = self.pending_unload.pop_front() else { break; };
                        if !game_state.chunks.contains_key(&key) {
                            continue; // 可能已经通过其他途径移除了
                        }
                        game_state.chunks.remove(&key);
                        self.loaded_chunk_keys.remove(&key);
                        let rx = key.0.div_euclid(region_size);
                        let ry = key.1.div_euclid(region_size);
                        let rz = key.2.div_euclid(region_size);
                        if let Some(list) = game_state.region_index.get_mut(&(rx, ry, rz)) {
                            list.retain(|k| *k != key);
                            if list.is_empty() {
                                game_state.region_index.remove(&(rx, ry, rz));
                            }
                        }
                        self.dirty_regions.insert((rx, ry, rz));
                        unloaded += 1;
                    }
                } else {
                    // PerRegion 模式：一次性卸载所有待卸载 chunk
                    if !to_unload.is_empty() {
                        for key in &to_unload {
                            game_state.chunks.remove(key);
                            self.loaded_chunk_keys.remove(key);
                            let rx = key.0.div_euclid(region_size);
                            let ry = key.1.div_euclid(region_size);
                            let rz = key.2.div_euclid(region_size);
                            if let Some(list) = game_state.region_index.get_mut(&(rx, ry, rz)) {
                                list.retain(|k| k != key);
                                if list.is_empty() {
                                    game_state.region_index.remove(&(rx, ry, rz));
                                }
                            }
                            self.dirty_regions.insert((rx, ry, rz));
                        }
                    }
                    // 清空残留的 pending_unload（模式切换时可能有遗留）
                    self.pending_unload.retain(|k| game_state.chunks.contains_key(k));
                }

                // 触发新 chunk 生成（若后台线程空闲）
                if !to_generate.is_empty() && !game_state.world_gen.is_running() {
                    let started = game_state.world_gen.generate_chunks(
                        to_generate.clone(),
                        game_state.world_type,
                        &game_state.config,
                    );
                    #[cfg(not(target_arch = "wasm32"))]
                    if started {
                        log::info!("[动态加载] 启动 {} 个 chunk 生成", to_generate.len());
                    }
                }
            }

            self.update_fps_counter(dt);
        }

        // 每 1s 刷新一次内存占用
        self.memory_refresh_timer += dt;
        if self.memory_refresh_timer >= 1.0 {
            self.memory_refresh_timer = 0.0;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.memory_mb = get_memory_mb();
            }
        }
        // 窗口标题更新（在 &mut game_state 借用结束后）
        self.update_window_title();

        (dt, input)
    }

    /// 设置面板开闭动画（ease-out）。
    fn animate_settings_panel(&mut self, dt: f32) {
        let target = if self.settings_open { 1.0 } else { 0.0 };
        let diff = target - self.settings_anim;
        const SETTINGS_ANIM_SPEED: f32 = 14.0;
        const SETTINGS_ANIM_SNAP: f32 = 0.001;
        self.settings_anim += diff * SETTINGS_ANIM_SPEED * dt;
        // 非常接近目标时直接吸附，避免无限微动
        if diff.abs() < SETTINGS_ANIM_SNAP {
            self.settings_anim = target;
        }
    }

    /// FPS 计数器更新（每 1s 刷新一次显示值，同时记录到历史）。
    fn update_fps_counter(&mut self, dt: f32) {
        self.real_fps_frames += 1;
        self.real_fps_timer += dt;
        const FPS_UPDATE_INTERVAL: f32 = 1.0;
        const FPS_HISTORY_MAX: usize = 360;
        if self.real_fps_timer >= FPS_UPDATE_INTERVAL {
            self.real_fps_display = (self.real_fps_frames as f32 / self.real_fps_timer) as usize;
            self.real_fps_frames = 0;
            self.real_fps_timer = 0.0;
            self.fps_display_history.push(self.real_fps_display);
            if self.fps_display_history.len() > FPS_HISTORY_MAX {
                self.fps_display_history.drain(..self.fps_display_history.len() - FPS_HISTORY_MAX);
            }
        }
    }

    /// 每 1 秒用当前 FPS 更新窗口标题。
    fn update_window_title(&mut self) {
        let Some(game_state) = &self.game_state else {
            return;
        };
        self.title_timer += 0.016; // 近似，实际由调用方控制间隔
        const TITLE_UPDATE_INTERVAL: f32 = 1.0;
        if self.title_timer >= TITLE_UPDATE_INTERVAL {
            self.title_timer = 0.0;
            let dc = game_state.perf_stats.draw_calls;
            let tr = game_state.perf_stats.triangles;
            log::debug!("[Perf] {} FPS | {} draw calls | {} triangles", self.real_fps_display, dc, tr);
            if let Some(window) = &self.window {
                let hud = game_state.hud_text(self.real_fps_display);
                window.set_title(&format!(
                    "Voxel World — wgpu | {}",
                    hud.lines().next().unwrap_or("")
                ));
            }
        }
    }

    /// 获取当前帧的渲染目标（Surface、TextureView、CommandEncoder）。
    ///
    /// 若 renderer / game_state / window 任一未就绪，或 Surface 出错，返回 `None`。
    fn begin_render_frame(
        &mut self,
    ) -> Option<(
        wgpu::CommandEncoder,
        wgpu::TextureView,
        wgpu::SurfaceTexture,
    )> {
        let (renderer, _game_state, window) = (
            self.renderer.as_mut()?,
            self.game_state.as_ref()?,
            self.window.as_ref()?,
        );

        let surface = renderer.surface()?;
        let output = match surface.get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                renderer.resize(window.inner_size());
                return None;
            }
            Err(e) => {
                log::error!("Surface 错误: {:?}", e);
                return None;
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let encoder = renderer
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_encoder"),
            });

        Some((encoder, view, output))
    }

    /// 绘制 Gizmos 演示场景（固定立方体、平面、Billboard 面片）。
    fn draw_gizmos_scene(&mut self, _encoder: &mut wgpu::CommandEncoder) {
        let (Some(renderer), Some(game_state)) = (&mut self.renderer, &self.game_state) else {
            return;
        };
        if !renderer.gizmos().show() {
            return;
        }

        let g = renderer.gizmos_mut();
        let camera_pos = glam::Vec3::from(game_state.camera().position);

        // 演示基准位置：xz- 方向 (-5, 10, -5)
        const GIZMO_DEMO_POS: glam::Vec3 = glam::Vec3::new(-5.0, 10.0, -5.0);

        // 1. 白色立方体
        g.draw_fixed_cube(
            GIZMO_DEMO_POS,
            glam::Quat::from_euler(glam::EulerRot::YXZ, 0.3, 0.4, 0.0),
            80.0,
            [1.0, 1.0, 1.0],
            glam::Vec3::ONE,
            glam::Vec3::ONE,
            0.0,
        );

        // 2. 红色单面平面
        g.draw_fixed_plane(
            GIZMO_DEMO_POS + glam::Vec3::new(0.0, 0.0, -2.5),
            glam::Quat::IDENTITY,
            80.0,
            [1.0, 0.2, 0.2],
            glam::Vec3::ONE,
            glam::Vec3::ONE,
            0.0,
        );

        // 3. 绿色 Billboard 面片（始终面向相机）
        let billboard_pos = GIZMO_DEMO_POS + glam::Vec3::new(0.0, 0.0, -5.0);
        if let Some(rot) = Self::billboard_quat(billboard_pos, camera_pos) {
            g.draw_fixed_plane(
                billboard_pos,
                rot,
                80.0,
                [0.2, 1.0, 0.2],
                glam::Vec3::ONE,
                glam::Vec3::ONE,
                0.0,
            );
        }

        // 4. 蓝色细长柱子（无旋转）
        let thin = glam::Vec3::new(0.1, 2.0, 0.1);
        g.draw_fixed_cube(
            GIZMO_DEMO_POS + glam::Vec3::new(0.0, 0.0, -7.5),
            glam::Quat::IDENTITY,
            80.0,
            [0.2, 0.2, 1.0],
            thin,
            glam::Vec3::ONE,
            0.0,
        );

        // 5. 黄色细长 Billboard 面片（始终面向相机）
        let billboard_pos2 = GIZMO_DEMO_POS + glam::Vec3::new(0.0, 0.0, -10.0);
        if let Some(rot) = Self::billboard_quat(billboard_pos2, camera_pos) {
            g.draw_fixed_plane(
                billboard_pos2,
                rot,
                80.0,
                [1.0, 1.0, 0.2],
                thin,
                glam::Vec3::ONE,
                0.0,
            );
        }

        // 6. 黄色细长 Billboard 面片副本，放在右侧，不受光照
        let billboard_pos3 = GIZMO_DEMO_POS + glam::Vec3::new(2.5, 0.0, -10.0);
        if let Some(rot) = Self::billboard_quat(billboard_pos3, camera_pos) {
            g.draw_fixed_plane(
                billboard_pos3,
                rot,
                80.0,
                [1.0, 1.0, 0.2],
                thin,
                glam::Vec3::ONE,
                1.0,
            );
        }
    }

    /// 渲染世界场景（阴影 + 主渲染），并收集帧统计。
    fn render_world_scene(&mut self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let (Some(renderer), Some(game_state)) = (&mut self.renderer, &mut self.game_state) else {
            return;
        };

        renderer.set_focus_block(game_state.focus_block);
        renderer.set_sun_direction(game_state.day_night.sun_direction());
        renderer.set_fog_distance(game_state.config.fog_near, game_state.config.fog_far);
        renderer.set_shadow_half_size(game_state.config.shadow_half_size);
        renderer.set_shadow_bias(game_state.config.shadow_bias);
        renderer.set_shadow_map_size(game_state.config.shadow_map_size);
        renderer.set_shadow_max_distance(game_state.config.shadow_max_distance);
        renderer.set_shadow_max_distance(game_state.config.shadow_max_distance);
        renderer.render_world(encoder, game_state.camera(), view);

        let (draw_calls, triangles) = renderer.take_frame_stats();
        game_state.perf_stats.draw_calls = draw_calls;
        game_state.perf_stats.triangles = triangles;
    }

    /// 渲染 egui UI，返回用户可能请求的世界类型变更。
    fn render_egui_ui(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
    ) -> Option<WorldType> {
        // 先取诊断配置（避免与后续 &mut self.renderer 冲突）
        let ui_diag = self
            .renderer
            .as_ref()
            .map(|r| r.diagnostics.ui)
            .unwrap_or_default();

        // 1. 视频模式（已缓存，不再每帧枚举）
        let video_modes = &self.video_modes;

        let (Some(renderer), Some(game_state), Some(window)) =
            (&mut self.renderer, &mut self.game_state, &self.window)
        else {
            return None;
        };
        let (Some(egui_winit), Some(egui_renderer)) =
            (&mut self.egui_winit, &mut self.egui_renderer)
        else {
            return None;
        };

        let mut world_type_change: Option<WorldType> = None;

        // 2. 输入采集
        let raw_input = if ui_diag.enable_egui_input {
            egui_winit.take_egui_input(window)
        } else {
            egui::RawInput::default()
        };

        let scale_factor = window.scale_factor() as f32;
        // 桌面端：pixels_per_point 取整，让 pixel 字体对齐整数像素避免模糊
        let ppp = if cfg!(not(any(target_arch = "wasm32", target_os = "android"))) {
            scale_factor.round().max(1.0)
        } else {
            scale_factor
        };
        self.egui_ctx.set_pixels_per_point(ppp);

        // 3. egui run（核心布局+逻辑，即使空闭包也有固定开销）
        if !ui_diag.enable_egui_run {
            return None;
        }
        let old_region_size = game_state.config.region_size;
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            if ui_diag.enable_egui_layout {
                world_type_change = draw_ui(
                    ctx,
                    game_state,
                    renderer,
                    self.real_fps_display,
                    &mut self.settings_open,
                    &mut self.settings_anim,
                    &self.input_manager,
                    scale_factor,
                    self.safe_insets,
                    &video_modes,
                    ui_diag,
                    self.extreme_mode,
                    self.memory_mb,
                    self.loaded_chunk_keys.len(),
                    self.dirty_regions.len(),
                    self.fps_display_history.len(),
                );
            }
        });

        // region_size 动态切换：清除旧 region mesh，按新尺寸标记所有 chunk 为 dirty
        if game_state.config.region_size != old_region_size {
            renderer.clear_region_meshes();
            let region_size = game_state.config.region_size as i32;
            for cs in game_state.chunks.values() {
                let rx = cs.chunk.cx.div_euclid(region_size);
                let ry = cs.chunk.cy.div_euclid(region_size);
                let rz = cs.chunk.cz.div_euclid(region_size);
                self.dirty_regions.insert((rx, ry, rz));
            }
            game_state.rebuild_region_index(region_size);
            log::info!("[RegionBatch] region_size {} → {}，标记 {} 个 chunk 为 dirty", old_region_size, region_size, game_state.chunks.len());
        }

        // 4. platform output 处理
        if ui_diag.enable_egui_output {
            egui_winit.handle_platform_output(window, full_output.platform_output);
        }

        // 5. tessellation
        let tris = if ui_diag.enable_egui_tessellation {
            self.egui_ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point)
        } else {
            vec![]
        };
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [renderer.config().width, renderer.config().height],
            pixels_per_point: ppp,
        };

        // 6. GPU 数据上传
        if ui_diag.enable_egui_gpu_upload {
            for (id, image_delta) in &full_output.textures_delta.set {
                egui_renderer.update_texture(renderer.device(), renderer.queue(), *id, image_delta);
            }

            egui_renderer.update_buffers(
                renderer.device(),
                renderer.queue(),
                encoder,
                &tris,
                &screen_descriptor,
            );
        }

        // 7. GPU render pass
        if ui_diag.enable_egui_render_pass {
            let mut egui_pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                })
                .forget_lifetime();
            egui_renderer.render(&mut egui_pass, &tris, &screen_descriptor);
        }

        // 8. texture 清理
        if ui_diag.enable_egui_cleanup {
            for id in &full_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
        }

        world_type_change
    }

    /// 枚举当前显示器支持的独占全屏视频模式。
    fn enumerate_video_modes(&self) -> Vec<(u32, u32, u32)> {
        if cfg!(any(target_arch = "wasm32", target_os = "android")) {
            return Vec::new();
        }
        let Some(window) = &self.window else {
            return Vec::new();
        };
        window
            .primary_monitor()
            .map(|m| {
                m.video_modes()
                    .map(|vm| {
                        let size = vm.size();
                        (size.width, size.height, vm.refresh_rate_millihertz())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 提交渲染命令并显示到屏幕。
    fn submit_frame(&mut self, encoder: wgpu::CommandEncoder, output: wgpu::SurfaceTexture) {
        if let Some(renderer) = &mut self.renderer {
            renderer.queue().submit(std::iter::once(encoder.finish()));
        }
        output.present();
        self.input_manager.clear_frame();
    }

    /// 应用待处理的状态变更：世界类型重生成、增量 chunk 上传、光标锁定、窗口模式。
    fn apply_pending_changes(&mut self, world_type_change: Option<WorldType>) {
        // 世界类型变更 → 开始增量式重新生成
        if let Some(new_world_type) = world_type_change {
            if let Some(game_state) = &mut self.game_state {
                if let Some(renderer) = &mut self.renderer {
                    #[cfg(not(target_arch = "wasm32"))]
                    let mem_before = get_memory_mb();
                    game_state.start_regenerate(new_world_type);
                    renderer.clear_region_meshes();
                    self.dirty_regions.clear();
                    self.dirty_regions.shrink_to_fit();
                    self.loaded_chunk_keys.clear();
                    self.loaded_chunk_keys.shrink_to_fit();
                    self.pending_region_count.clear();
                    self.world_regen_logged = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let mem_after = get_memory_mb();
                        log::info!(
                            "[内存诊断] 重生成前后: {} MB → {} MB (差值 {} MB) | chunks={} pending={} regions={} loaded={} dirty={}",
                            mem_before, mem_after,
                            mem_after as i64 - mem_before as i64,
                            game_state.chunks.len(),
                            game_state.pending_chunks.len(),
                            renderer.region_mesh_count(),
                            self.loaded_chunk_keys.len(),
                            self.dirty_regions.len(),
                        );
                    }
                }
            }
        }

        // 增量式区块网格生成 —— 每帧处理一小批
        self.consume_pending_chunks();

        // 光标锁定状态同步
        self.sync_cursor_lock();

        // 窗口模式切换
        self.sync_window_mode();
    }

    /// 双轨重建：限流阀控制快轨（新增）与慢轨（替换）速率。
    /// chunk 只写入内存，GPU 上传由 upload_dirty_regions 按区域合批处理。
    fn consume_pending_chunks(&mut self) {
        let Some(game_state) = &mut self.game_state else {
            return;
        };

        let region_size = game_state.config.region_size as i32;

        // ---- 动态加载/卸载（无限世界模式） ----
        // 事件驱动：由 GameState::check_player_chunk_moved 触发，不再每帧 poll
        if game_state.config.world_gen.is_dynamic {
            // 卸载和生成由 update_frame_state 中事件驱动处理，此处只消费 pending
        }

        // 1. 从后台拉取 batch 到 pending 队列
        game_state.world_gen.poll();
        let poll_batch = game_state.world_gen.take_batch(1024);
        if !poll_batch.is_empty() {
            for cs in &poll_batch {
                let rx = cs.chunk.cx.div_euclid(region_size);
                let ry = cs.chunk.cy.div_euclid(region_size);
                let rz = cs.chunk.cz.div_euclid(region_size);
                *self.pending_region_count.entry((rx, ry, rz)).or_insert(0) += 1;
            }
            game_state.pending_chunks.extend(poll_batch);
        }

        // 2. 限流阀处理 pending 队列
        let fast_limit = game_state.config.world_gen.fast_track_max_per_frame;
        let slow_limit = game_state.config.world_gen.slow_track_max_per_frame;
        let mut fast_done = 0usize;
        let mut slow_done = 0usize;

        while let Some(cs) = game_state.pending_chunks.front() {
            let key = (cs.chunk.cx, cs.chunk.cy, cs.chunk.cz);
            let is_update = self.loaded_chunk_keys.contains(&key);

            if is_update && slow_done >= slow_limit {
                break;
            }
            if !is_update && fast_done >= fast_limit {
                break;
            }

            if is_update {
                slow_done += 1;
            } else {
                fast_done += 1;
            }

            let cs = game_state.pending_chunks.pop_front().unwrap();

            let is_new = !game_state.chunks.contains_key(&key);
            game_state.chunks.insert(key, cs);

            if is_new {
                self.loaded_chunk_keys.insert(key);
                game_state.insert_region_index(key.0, key.1, key.2, region_size);
                // 新 chunk 加载后，标记其已加载邻居为 dirty（自动慢轨：邻居面剔除修正）
                for &(nx, ny, nz) in &[
                    (key.0 + 1, key.1, key.2),
                    (key.0 - 1, key.1, key.2),
                    (key.0, key.1 + 1, key.2),
                    (key.0, key.1 - 1, key.2),
                    (key.0, key.1, key.2 + 1),
                    (key.0, key.1, key.2 - 1),
                ] {
                    if self.loaded_chunk_keys.contains(&(nx, ny, nz)) {
                        game_state.mark_chunk_dirty(nx, ny, nz);
                    }
                }
            }

            let rx = key.0.div_euclid(region_size);
            let ry = key.1.div_euclid(region_size);
            let rz = key.2.div_euclid(region_size);
            self.dirty_regions.insert((rx, ry, rz));

            if let Some(count) = self.pending_region_count.get_mut(&(rx, ry, rz)) {
                *count -= 1;
                if *count == 0 {
                    self.pending_region_count.remove(&(rx, ry, rz));
                }
            }
        }

        // 3. 更新性能统计
        game_state.perf_stats.fast_track_chunks = fast_done;
        game_state.perf_stats.slow_track_chunks = slow_done;

        // 4. 开局落地（仅第一次）
        if !game_state.first_spawn_done {
            game_state.try_land_player();
        }

        // 5. 完成日志（仅固定世界模式）
        if !game_state.config.world_gen.is_dynamic
            && game_state.pending_chunks.is_empty()
            && !game_state.world_gen.is_regenerating()
            && game_state.spawn_point_set
            && !self.world_regen_logged
        {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mem = get_memory_mb();
                log::info!(
                    "世界重生成完成 | 内存={} MB | chunks={}/{} pending={} regions={} loaded={} dirty={}",
                    mem,
                    game_state.chunks.len(),
                    game_state.chunks.capacity(),
                    game_state.pending_chunks.len(),
                    self.renderer.as_ref().map_or(0, |r| r.region_mesh_count()),
                    self.loaded_chunk_keys.len(),
                    self.dirty_regions.len(),
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                log::info!("世界重生成完成");
            }
            self.world_regen_logged = true;
        }
    }

    /// 同步光标锁定状态到系统。
    fn sync_cursor_lock(&mut self) {
        let Some(game_state) = &self.game_state else {
            return;
        };
        if self.last_frame_cursor_locked != game_state.cursor_locked {
            self.update_cursor_lock();
            self.last_frame_cursor_locked = game_state.cursor_locked;
        }
    }

    /// 同步窗口模式切换（含窗口化尺寸/位置恢复）。
    fn sync_window_mode(&mut self) {
        let Some(game_state) = &self.game_state else {
            return;
        };

        let mode_changed = self.last_window_mode != game_state.config.window_mode;
        let exclusive_mode_changed = game_state.config.window_mode == WindowMode::Exclusive
            && self.last_exclusive_video_mode != game_state.config.exclusive_video_mode;
        if !mode_changed && !exclusive_mode_changed {
            return;
        }

        // 离开窗口化时保存当前尺寸和位置
        if self.last_window_mode == WindowMode::Windowed {
            if let Some(window) = &self.window {
                self.windowed_size = Some(window.inner_size());
                self.windowed_position = window.outer_position().ok();
            }
        }

        self.apply_window_mode();

        // 进入窗口化时恢复尺寸和位置
        if game_state.config.window_mode == WindowMode::Windowed {
            if let Some(window) = &self.window {
                if let Some(size) = self.windowed_size {
                    let _ = window.request_inner_size(size);
                }
                if let Some(pos) = self.windowed_position {
                    window.set_outer_position(pos);
                }
            }
        }

        self.last_window_mode = game_state.config.window_mode;
        self.last_exclusive_video_mode = game_state.config.exclusive_video_mode;
    }
}

// ------------------------------------------------------------------
// UI
// ------------------------------------------------------------------

use ui::SETTINGS_PANEL_WIDTH;

#[allow(clippy::too_many_arguments)]
fn draw_ui(
    ctx: &egui::Context,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    real_fps: usize,
    settings_open: &mut bool,
    settings_anim: &mut f32,
    input_manager: &InputManager,
    scale_factor: f32,
    _safe_insets: [f32; 4],
    video_modes: &[(u32, u32, u32)],
    ui_diag: vw_render_wgpu::UiDiagnostics,
    extreme_mode: bool,
    memory_mb: u64,
    loaded_chunks: usize,
    dirty_regions: usize,
    fps_history_len: usize,
) -> Option<WorldType> {
    let mut world_type_change = None;

    // Tab 键：toggle settings 面板 + 同步光标状态（在 egui 内部监听，避免被 egui_winit 截胡）
    if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
        *settings_open = !*settings_open;
        if *settings_open {
            game_state.cursor_locked = false;
            log::info!("[展开] settings 面板从右侧拉出，光标解锁");
        } else {
            game_state.cursor_locked = true;
            log::info!("[收起] settings 面板从右侧推回，光标锁定");
        }
    }

    // 设置侧边面板（带动画从右侧滑入）
    if ui_diag.enable_settings_panel {
        let screen = ctx.screen_rect();
        let screen_w = screen.width();
        let screen_h = screen.height();
        let total_w = SETTINGS_PANEL_WIDTH;
        let margin = 12.0;
        let content_w = total_w - margin * 2.0;
        let offset_x = screen_w - total_w * *settings_anim;
        egui::Window::new("Settings")
            .collapsible(false)
            .title_bar(false)
            .resizable(false)
            .movable(false)
            .constrain(false)
            .order(egui::Order::Foreground)
            .current_pos(egui::pos2(offset_x, 0.0))
            .fixed_size([content_w, screen_h - margin * 2.0])
            .frame(
                egui::Frame::default()
                    .fill(egui::Color32::from_rgb(30, 30, 30))
                    .inner_margin(margin)
                    .stroke(egui::Stroke::NONE),
            )
            .show(ctx, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                ui.set_min_width(content_w);
                ui.set_max_width(content_w);
                settings_contents(
                    ui,
                    game_state,
                    renderer,
                    &mut world_type_change,
                    settings_open,
                    video_modes,
                );
            });

        // 汉堡按钮（面板关闭/滑入动画时可见）
        const HAMBURGER_SHOW_THRESHOLD: f32 = 0.99;
        const HAMBURGER_POS: [f32; 2] = [-10.0, 10.0];
        if *settings_anim < HAMBURGER_SHOW_THRESHOLD {
            egui::Area::new("hamburger_btn".into())
                .anchor(egui::Align2::RIGHT_TOP, HAMBURGER_POS)
                .show(ctx, |ui| {
                    egui::Frame::dark_canvas(ui.style())
                        .fill(egui::Color32::from_rgba_premultiplied(30, 30, 30, 230))
                        .corner_radius(8.0)
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            if ui.button("☰").clicked() {
                                *settings_open = true;
                            }
                        });
                });
        }
    }

    // HUD（监控信息）
    if ui_diag.enable_hud {
        const HUD_POS: [f32; 2] = [10.0, 10.0];
        egui::Area::new("hud_area".into())
            .anchor(egui::Align2::LEFT_TOP, HUD_POS)
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                egui::Frame::dark_canvas(ui.style())
                    .fill(egui::Color32::from_rgba_premultiplied(0, 0, 0, 200))
                    .corner_radius(4.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        if ui_diag.enable_hud_text {
                            ui.label(
                                egui::RichText::new(format!("FPS: {}", real_fps))
                                    .color(egui::Color32::YELLOW)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            let pos = game_state.camera().position;
                            let bs = game_state.config.block_size;
                            ui.label(
                                egui::RichText::new(format!(
                                    "玩家: [{:.1} {:.1} {:.1}] {} | {:.0}°/{:.0}°",
                                    pos[0] / bs,
                                    pos[1] / bs,
                                    pos[2] / bs,
                                    game_state.compass(),
                                    game_state.yaw().to_degrees(),
                                    game_state.pitch().to_degrees(),
                                ))
                                .color(egui::Color32::WHITE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Gizmos: {} (按 2 切换)",
                                    if renderer.gizmos().show() {
                                        "显示"
                                    } else {
                                        "隐藏"
                                    }
                                ))
                                .color(egui::Color32::LIGHT_BLUE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );

                            // test 显示太阳位置
                            let sun_dir_array = game_state.day_night.sun_direction();
                            let sun_dir = glam::Vec3::from_array(sun_dir_array);
                            let sky_dir = -sun_dir; // 从地面指向天空
                                                    // 太阳世界位置 = 相机 + 天空方向 × 固定距离
                            let sun_distance = 400.0;
                            let sun_pos = sky_dir.normalize() * sun_distance;
                            ui.label(
                                egui::RichText::new(format!("sun pos: {:.1?}", sun_pos))
                                    .color(egui::Color32::LIGHT_BLUE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );

                            if let Some(fb) = game_state.focus_block {
                                let s = vw_core::CHUNK_SIZE as i32;
                                let block = game_state
                                    .chunks
                                    .values()
                                    .find(|c| {
                                        let bx = fb[0] - c.chunk.cx * s;
                                        let by = fb[1] - c.chunk.cy * s;
                                        let bz = fb[2] - c.chunk.cz * s;
                                        bx >= 0 && bx < s && by >= 0 && by < s && bz >= 0 && bz < s
                                    })
                                    .map(|c| {
                                        let bx = (fb[0] - c.chunk.cx * s) as usize;
                                        let by = (fb[1] - c.chunk.cy * s) as usize;
                                        let bz = (fb[2] - c.chunk.cz * s) as usize;
                                        c.chunk.get(bx, by, bz)
                                    });
                                let name = block.map(|b| b.name()).unwrap_or("空");
                                ui.label(
                                    egui::RichText::new(format!(
                                        "瞄准: {} @ [{},{},{}]",
                                        name, fb[0], fb[1], fb[2]
                                    ))
                                    .color(egui::Color32::WHITE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                                );
                            }
                            // 分割线：上半（游戏信息）/ 下半（性能信息）
                            ui.separator();

                            let perf = &game_state.perf_stats;
                            ui.label(
                                egui::RichText::new(format!("Backend: {:?}", renderer.backend()))
                                    .color(egui::Color32::LIGHT_GRAY)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!("Draw Calls: {}", perf.draw_calls))
                                    .color(egui::Color32::WHITE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!("Triangles: {}", perf.triangles))
                                    .color(egui::Color32::WHITE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            let total_voxels = game_state.chunks.len() * vw_core::CHUNK_VOLUME;
                            ui.label(
                                egui::RichText::new(format!(
                                    "体素: {} / {} ({}% 空气)",
                                    perf.voxel_count,
                                    total_voxels,
                                    100 - (perf.voxel_count * 100 / total_voxels.max(1)),
                                ))
                                .color(egui::Color32::WHITE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            #[cfg(not(target_arch = "wasm32"))]
                            ui.label(
                                egui::RichText::new(format!("内存: {} MB", memory_mb))
                                    .color(egui::Color32::LIGHT_GREEN)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Chunks: {}/{} (cap={})",
                                    perf.non_empty_chunks,
                                    game_state.chunks.len(),
                                    game_state.chunks.capacity()
                                ))
                                .color(egui::Color32::WHITE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Regions: {} | Loaded: {} | Dirty: {}",
                                    renderer.region_mesh_count(),
                                    loaded_chunks,
                                    dirty_regions,
                                ))
                                .color(egui::Color32::WHITE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Pending: {} | FPS hist: {}",
                                    game_state.pending_chunks.len(),
                                    fps_history_len,
                                ))
                                .color(egui::Color32::WHITE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Fast: {} | Slow: {}",
                                    perf.fast_track_chunks, perf.slow_track_chunks
                                ))
                                .color(egui::Color32::LIGHT_BLUE)
                                .size(DEFAULT_HUD_FONT_SIZE),
                            );
                            ui.label(
                                egui::RichText::new(format!("Rebuild: {:.2}ms", perf.last_rebuild_ms))
                                    .color(egui::Color32::WHITE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                            );

                            // Android 触摸调试信息
                            if cfg!(target_os = "android") {
                                ui.separator();
                                let screen = ctx.screen_rect();
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Screen: egui=({:.0},{:.0})",
                                        screen.width(),
                                        screen.height()
                                    ))
                                    .color(egui::Color32::LIGHT_BLUE)
                                    .size(DEFAULT_HUD_FONT_SIZE),
                                );

                                let touch = input_manager.touch_debug();
                                if touch.active {
                                    let egui_x = touch.phys_x / scale_factor;
                                    let egui_y = touch.phys_y / scale_factor;
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Touch: phys=({:.0},{:.0}) egui=({:.0},{:.0})",
                                            touch.phys_x, touch.phys_y, egui_x, egui_y
                                        ))
                                        .color(egui::Color32::LIGHT_GREEN)
                                        .size(DEFAULT_HUD_FONT_SIZE),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Circle: anchor=LEFT_BOTTOM local=({:.0},{:.0})",
                                            egui_x, egui_y
                                        ))
                                        .color(egui::Color32::LIGHT_GRAY)
                                        .size(DEFAULT_HUD_FONT_SIZE),
                                    );
                                } else {
                                    ui.label(
                                        egui::RichText::new("Touch: (released)")
                                            .color(egui::Color32::GRAY)
                                            .size(DEFAULT_HUD_FONT_SIZE),
                                    );
                                }
                            }

                            // 完整配置参数显示（用于排查配置差异）
                            if ui_diag.show_all_config {
                                ui.separator();
                                ui.label(
                                    egui::RichText::new(format!("极限模式: {}", extreme_mode))
                                        .color(egui::Color32::YELLOW)
                                        .size(DEFAULT_HUD_FONT_SIZE),
                                );
                                let config_text = format!("{:#?}", game_state.config);
                                ui.label(
                                    egui::RichText::new(config_text)
                                        .color(egui::Color32::LIGHT_GRAY)
                                        .monospace()
                                        .size(11.0),
                                );
                            }
                        }
                    });
            });
    }

    // ------------------------------------------------------------------
    // 十字准星（屏幕中心）
    // ------------------------------------------------------------------
    if game_state.cursor_locked {
        let screen = ctx.screen_rect();
        let cx = screen.center().x;
        let cy = screen.center().y;
        egui::Area::new("crosshair".into())
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let p = ui.painter();
                let stroke = egui::Stroke::new(
                    2.0,
                    egui::Color32::from_rgba_premultiplied(255, 255, 255, 200),
                );
                // 竖线
                p.line_segment(
                    [
                        egui::pos2(cx - 1.0, cy - 7.0),
                        egui::pos2(cx - 1.0, cy + 7.0),
                    ],
                    stroke,
                );
                // 横线
                p.line_segment(
                    [
                        egui::pos2(cx - 7.0, cy - 1.0),
                        egui::pos2(cx + 7.0, cy - 1.0),
                    ],
                    stroke,
                );
                // 中心点（小方块，留空）
                p.rect_stroke(
                    egui::Rect::from_center_size(
                        egui::pos2(cx - 0.5, cy - 0.5),
                        egui::vec2(3.0, 3.0),
                    ),
                    0.0,
                    egui::Stroke::new(
                        1.0,
                        egui::Color32::from_rgba_premultiplied(255, 255, 255, 120),
                    ),
                    egui::StrokeKind::Inside,
                );
            });
    }

    // Android 摇杆绘制（物理坐标 → egui 逻辑坐标）
    if cfg!(target_os = "android") {
        let joy = input_manager.joystick();
        let center = joy.center();
        let radius = joy.radius();
        let knob_r = joy.knob_radius();
        let knob_pos = joy.knob_position();

        let cx = center.x / scale_factor;
        let cy = center.y / scale_factor;
        let r = radius / scale_factor;
        let kr = knob_r / scale_factor;
        let kx = knob_pos.x / scale_factor;
        let ky = knob_pos.y / scale_factor;

        egui::Area::new("joystick".into())
            .anchor(egui::Align2::LEFT_TOP, [0.0, 0.0])
            .show(ctx, |ui| {
                let p = ui.painter();
                // 底盘：极淡半透明白底 + 半透明白描边
                p.circle_filled(
                    egui::pos2(cx, cy),
                    r,
                    egui::Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                );
                p.circle_stroke(
                    egui::pos2(cx, cy),
                    r,
                    egui::Stroke::new(
                        2.5,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 140),
                    ),
                );
                // 旋钮：不透明白灰底 + 不透明亮灰描边
                p.circle_filled(
                    egui::pos2(kx, ky),
                    kr,
                    egui::Color32::from_rgba_unmultiplied(220, 220, 220, 255),
                );
                p.circle_stroke(
                    egui::pos2(kx, ky),
                    kr,
                    egui::Stroke::new(
                        2.0,
                        egui::Color32::from_rgba_unmultiplied(240, 240, 240, 255),
                    ),
                );
            });
    }

    world_type_change
}

/// 从 ChunkState HashMap 中构建指定 chunk 的邻居数组（用于动态 mesh 重建）。
fn build_neighbors_for_states(
    chunks: &std::collections::HashMap<(i32, i32, i32), vw_game::ChunkState>,
    cx: i32,
    cy: i32,
    cz: i32,
) -> vw_mesh::Neighbors<'_> {
    [
        chunks.get(&(cx, cy, cz + 1)).map(|c| &c.chunk),
        chunks.get(&(cx, cy, cz - 1)).map(|c| &c.chunk),
        chunks.get(&(cx + 1, cy, cz)).map(|c| &c.chunk),
        chunks.get(&(cx - 1, cy, cz)).map(|c| &c.chunk),
        chunks.get(&(cx, cy + 1, cz)).map(|c| &c.chunk),
        chunks.get(&(cx, cy - 1, cz)).map(|c| &c.chunk),
    ]
}


/// 获取当前进程内存占用（MB）。桌面端专用。
#[cfg(not(target_arch = "wasm32"))]
fn get_memory_mb() -> u64 {
    use sysinfo::{get_current_pid, System};
    let mut sys = System::new();
    sys.refresh_all();
    if let Some(process) = sys.process(get_current_pid().unwrap()) {
        process.memory() / 1024 / 1024
    } else {
        0
    }
}
