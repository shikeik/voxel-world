//! vw-app — 共用应用逻辑（winit + wgpu + egui）。
//!
//! 被 vw-web（WebAssembly）、vw-client（桌面端）和 vw-android（Android）共用。
//! 平台特定代码（入口、canvas 挂载）由调用方处理。

use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{DeviceEvent, ElementState, KeyEvent, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};
#[cfg(target_os = "android")]
use winit::event_loop::EventLoopBuilder;
use vw_game::{FrameRateConfig, GameState, InputState, KeyCode};
use vw_core::WorldType;
use vw_render_wgpu::WgpuRenderer;

#[cfg(target_arch = "wasm32")]
use winit::platform::web::EventLoopExtWebSys;

// ------------------------------------------------------------------
// Public API: 平台入口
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

fn default_window_attrs() -> winit::window::WindowAttributes {
    Window::default_attributes()
        .with_title("Voxel World — wgpu")
        .with_inner_size(PhysicalSize::new(1280, 720))
}

#[cfg(target_arch = "wasm32")]
async fn web_run() {
    let event_loop = EventLoop::new().unwrap();
    #[allow(deprecated)]
    let window = event_loop
        .create_window(default_window_attrs())
        .unwrap_or_else(|e| panic!("Failed to create window: {:?}", e));

    // Attach canvas to DOM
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

/// Desktop 入口：同步阻塞运行。
pub fn desktop_main() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let event_loop = EventLoop::new().unwrap();
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
        #[allow(deprecated)]
        let window = event_loop
            .create_window(default_window_attrs())
            .unwrap();
        let mut app = pollster::block_on(App::new_async(window));
        event_loop.run_app(&mut app).unwrap();
    }
    #[cfg(target_arch = "wasm32")]
    {
        panic!("desktop_main() should only be called on non-wasm target");
    }
}

/// Android onCreate 回调：在 UI 线程上设置沉浸模式。
#[cfg(target_os = "android")]
#[no_mangle]
fn android_on_create(state: &android_activity::OnCreateState) {
    set_immersive_mode_on_create(state);
}

/// Android 入口：延迟初始化（resumed 时创建 window/renderer）。
#[cfg(target_os = "android")]
pub fn android_main(android_app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info),
    );
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let mut builder = EventLoopBuilder::default();
    builder.with_android_app(android_app.clone());
    let event_loop = builder.build().unwrap();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    let mut app = App::new_android(android_app);
    event_loop.run_app(&mut app).unwrap();
}

/// 设置 Android 沉浸模式：隐藏状态栏、导航栏、刘海。
/// 在 android_on_create 中调用（UI 线程）。
#[cfg(target_os = "android")]
fn set_immersive_mode_on_create(state: &android_activity::OnCreateState) {
    use jni::objects::JObject;

    let vm = match unsafe { jni::JavaVM::from_raw(state.vm_as_ptr() as *mut jni::sys::JavaVM) } {
        Ok(v) => v,
        Err(e) => {
            log::warn!("Failed to create JavaVM: {:?}", e);
            return;
        }
    };

    let mut env = match vm.attach_current_thread_permanently() {
        Ok(e) => e,
        Err(e) => {
            log::warn!("Failed to attach JNI thread: {:?}", e);
            return;
        }
    };

    let activity = unsafe { JObject::from_raw(state.activity_as_ptr() as jni::sys::jobject) };

    // 1. 获取 Window: activity.getWindow()
    let window = match env.call_method(
        &activity,
        "getWindow",
        "()Landroid/view/Window;",
        &[],
    ) {
        Ok(w) => match w.l() { Ok(obj) => obj, Err(e) => { log::warn!("getWindow return not object: {:?}", e); return; } },
        Err(e) => {
            log::warn!("getWindow failed: {:?}", e);
            return;
        }
    };

    // 2. 获取 DecorView: window.getDecorView()
    let decor_view = match env.call_method(
        &window,
        "getDecorView",
        "()Landroid/view/View;",
        &[],
    ) {
        Ok(v) => match v.l() { Ok(obj) => obj, Err(e) => { log::warn!("getDecorView return not object: {:?}", e); return; } },
        Err(e) => {
            log::warn!("getDecorView failed: {:?}", e);
            return;
        }
    };

    // 3. 设置 SystemUiVisibility（旧版 API，兼容性好）
    // SYSTEM_UI_FLAG_IMMERSIVE_STICKY = 0x00001000
    // SYSTEM_UI_FLAG_FULLSCREEN       = 0x00000004
    // SYSTEM_UI_FLAG_HIDE_NAVIGATION  = 0x00000002
    // SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN = 0x00000400
    // SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION = 0x00000200
    // SYSTEM_UI_FLAG_LAYOUT_STABLE    = 0x00000100
    let flags = 0x00001000 // IMMERSIVE_STICKY
        | 0x00000004       // FULLSCREEN
        | 0x00000002       // HIDE_NAVIGATION
        | 0x00000400       // LAYOUT_FULLSCREEN
        | 0x00000200       // LAYOUT_HIDE_NAVIGATION
        | 0x00000100;      // LAYOUT_STABLE

    if let Err(e) = env.call_method(
        &decor_view,
        "setSystemUiVisibility",
        "(I)V",
        &[jni::objects::JValue::Int(flags)],
    ) {
        log::warn!("setSystemUiVisibility failed: {:?}", e);
        return;
    }

    // 4. 设置刘海模式（Android P+，API 28+）
    // LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES = 1
    let sdk_int = env.get_static_field(
        "android/os/Build$VERSION",
        "SDK_INT",
        "I",
    ).ok().and_then(|v| v.i().ok()).unwrap_or(0);

    if sdk_int >= 28 {
        let lp = match env.call_method(
            &window,
            "getAttributes",
            "()Landroid/view/WindowManager$LayoutParams;",
            &[],
        ) {
            Ok(a) => match a.l() { Ok(obj) => obj, Err(e) => { log::warn!("getAttributes return not object: {:?}", e); return; } },
            Err(e) => {
                log::warn!("getAttributes failed: {:?}", e);
                return;
            }
        };

        // layoutInDisplayCutoutMode = 1 (SHORT_EDGES)
        if let Err(e) = env.set_field(
            &lp,
            "layoutInDisplayCutoutMode",
            "I",
            jni::objects::JValue::Int(1),
        ) {
            log::warn!("set layoutInDisplayCutoutMode failed: {:?}", e);
            return;
        }

        // window.setAttributes(lp)
        if let Err(e) = env.call_method(
            &window,
            "setAttributes",
            "(Landroid/view/WindowManager$LayoutParams;)V",
            &[jni::objects::JValue::Object(&lp)],
        ) {
            log::warn!("setAttributes failed: {:?}", e);
            return;
        }
    }

    log::info!("Immersive mode set in onCreate (SDK_INT={})", sdk_int);
}

// ------------------------------------------------------------------
// App
// ------------------------------------------------------------------

/// 单个触摸点的跟踪状态。
#[derive(Debug, Clone)]
struct TouchTracker {
    id: u64,
    /// 摇杆中心位置（仅摇杆触摸用）
    start_pos: PhysicalPosition<f64>,
    last_pos: PhysicalPosition<f64>,
    /// true = 左半屏（摇杆），false = 右半屏（视角）
    is_joystick: bool,
}

/// 触摸输入状态管理（移动端虚拟摇杆 + 视角滑动）。
#[derive(Debug, Default)]
struct TouchState {
    touches: Vec<TouchTracker>,
    /// 视角滑动输出（每帧 delta）
    look_delta: [f32; 2],
}

pub struct App {
    window: Option<Arc<Window>>,
    renderer: Option<WgpuRenderer>,
    game_state: Option<GameState>,
    input_state: InputState,
    last_update: web_time::Instant,
    title_timer: f32,
    real_fps_frames: u32,
    real_fps_timer: f32,
    real_fps_display: usize,

    // egui
    egui_ctx: egui::Context,
    egui_winit: Option<egui_winit::State>,
    egui_renderer: Option<egui_wgpu::Renderer>,

    // 触摸输入（Android/iOS）
    touch_state: TouchState,

    // Android 应用句柄（用于 JNI 调用）
    #[cfg(target_os = "android")]
    android_app: Option<android_activity::AndroidApp>,
}

impl App {
    /// 通用初始化。
    pub fn new() -> Self {
        Self {
            window: None,
            renderer: None,
            game_state: None,
            input_state: InputState::default(),
            last_update: web_time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            egui_ctx: egui::Context::default(),
            egui_winit: None,
            egui_renderer: None,
            touch_state: TouchState::default(),
            #[cfg(target_os = "android")]
            android_app: None,
        }
    }

    /// Android 用：带 android_app 句柄的初始化。
    #[cfg(target_os = "android")]
    pub fn new_android(android_app: android_activity::AndroidApp) -> Self {
        let mut app = Self::new();
        app.android_app = Some(android_app);
        app
    }

    pub async fn new_async(window: Window) -> Self {
        let mut app = Self::new();
        app.init_async(Arc::new(window)).await;
        app
    }

    async fn init_async(&mut self, window: Arc<Window>) {
        let mut renderer = WgpuRenderer::new(window.clone()).await;
        let surface_format = renderer.surface_format();

        let frame_rate_config = FrameRateConfig::default();
        let mut game_state = GameState::new(frame_rate_config);

        // Upload chunk meshes to GPU (skip empty meshes)
        for chunk in &mut game_state.chunks {
            if chunk.mesh_data.indices.is_empty() {
                continue;
            }
            let handle = renderer.upload_chunk_mesh(&chunk.mesh_data, &chunk.transform);
            chunk.render_handle = handle.0;
        }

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

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.game_state = Some(game_state);
        self.egui_winit = Some(egui_winit);
        self.egui_renderer = Some(egui_renderer);
        self.last_update = web_time::Instant::now();
        self.update_cursor_lock();
    }

    fn update_cursor_lock(&self) {
        let Some(window) = &self.window else { return };
        let Some(game_state) = &self.game_state else { return };
        use winit::window::CursorGrabMode;
        if game_state.cursor_locked {
            // Try Locked first (hides cursor, raw input), fallback to Confined if unsupported.
            if window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
            }
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
        }
        window.set_cursor_visible(!game_state.cursor_locked);
    }
}

impl ApplicationHandler for App {
    #[allow(unused_variables)]
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Desktop/Web: already initialized in new_async.
        // Android: delay-initialize on first resumed (may fire multiple times on lifecycle changes).
        #[cfg(target_os = "android")]
        {
            if self.window.is_some() {
                return;
            }
            let window = match event_loop.create_window(default_window_attrs()) {
                Ok(w) => Arc::new(w),
                Err(e) => {
                    log::error!("Failed to create window: {:?}", e);
                    return;
                }
            };
            pollster::block_on(self.init_async(window.clone()));
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        // egui eats events first
        if let Some(egui_winit) = &mut self.egui_winit {
            if let Some(window) = &self.window {
                let response = egui_winit.on_window_event(window, &event);
                if response.consumed {
                    return;
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if new_size.width > 0 && new_size.height > 0 {
                    if let Some(renderer) = &mut self.renderer {
                        renderer.resize(new_size);
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                if code == WinitKeyCode::Escape {
                    event_loop.exit();
                    return;
                }
                if code == WinitKeyCode::KeyG && state == ElementState::Pressed {
                    if let Some(renderer) = &mut self.renderer {
                        renderer.set_show_chunk_boundaries(!renderer.show_chunk_boundaries());
                    }
                }
                if let Some(key) = map_key(code) {
                    match state {
                        ElementState::Pressed => {
                            if !self.input_state.keys_down.contains(&key) {
                                self.input_state.keys_pressed.insert(key);
                            }
                            self.input_state.keys_down.insert(key);
                        }
                        ElementState::Released => {
                            self.input_state.keys_down.remove(&key);
                        }
                    }
                }
            }
            WindowEvent::MouseInput {
                button: winit::event::MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } => {
                // Click on empty area to lock cursor (all platforms)
                if let Some(game_state) = &mut self.game_state {
                    if !game_state.cursor_locked {
                        game_state.cursor_locked = true;
                        self.update_cursor_lock();
                    }
                }
            }
            WindowEvent::Touch(touch) => {
                let width = self.window.as_ref().map(|w| w.inner_size().width as f64).unwrap_or(0.0);
                let half_w = width / 2.0;
                match touch.phase {
                    TouchPhase::Started => {
                        let is_joystick = touch.location.x < half_w;
                        self.touch_state.touches.push(TouchTracker {
                            id: touch.id,
                            start_pos: touch.location,
                            last_pos: touch.location,
                            is_joystick,
                        });
                    }
                    TouchPhase::Moved => {
                        if let Some(t) = self.touch_state.touches.iter_mut().find(|t| t.id == touch.id) {
                            let dx = (touch.location.x - t.last_pos.x) as f32;
                            let dy = (touch.location.y - t.last_pos.y) as f32;
                            if !t.is_joystick {
                                // 右半屏：视角滑动（增量 delta，每帧累积）
                                self.touch_state.look_delta[0] += dx;
                                self.touch_state.look_delta[1] += dy;
                            }
                            t.last_pos = touch.location;
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        if let Some(idx) = self.touch_state.touches.iter().position(|t| t.id == touch.id) {
                            self.touch_state.touches.remove(idx);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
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
        if let DeviceEvent::MouseMotion { delta } = event {
            self.input_state.mouse_delta[0] += delta.0 as f32;
            self.input_state.mouse_delta[1] += delta.1 as f32;
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    fn render_frame(&mut self) {
        let now = web_time::Instant::now();
        let dt = (now - self.last_update).as_secs_f32();
        self.last_update = now;

        // Apply touch input before game update
        self.apply_touch_input();

        // Update game logic
        let mut cursor_changed = false;
        if let Some(game_state) = &mut self.game_state {
            let was_locked = game_state.cursor_locked;
            game_state.update(dt, &self.input_state);
            cursor_changed = game_state.cursor_locked != was_locked;

            // Real FPS counter
            self.real_fps_frames += 1;
            self.real_fps_timer += dt;
            if self.real_fps_timer >= 0.5 {
                self.real_fps_display =
                    (self.real_fps_frames as f32 / self.real_fps_timer) as usize;
                self.real_fps_frames = 0;
                self.real_fps_timer = 0.0;
            }

            // Update window title with FPS every 0.5s
            self.title_timer += dt;
            if self.title_timer >= 0.5 {
                self.title_timer = 0.0;
                if let Some(window) = &self.window {
                    let hud = game_state.hud_text(self.real_fps_display);
                    window.set_title(&format!(
                        "Voxel World — wgpu | {}",
                        hud.lines().next().unwrap_or("")
                    ));
                }
            }
        }
        if cursor_changed {
            self.update_cursor_lock();
        }

        // Render world + egui
        let (Some(renderer), Some(game_state), Some(window)) =
            (&mut self.renderer, &mut self.game_state, &self.window)
        else {
            return;
        };

        let output = match renderer.surface().get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                renderer.resize(window.inner_size());
                return;
            }
            Err(e) => {
                log::error!("Surface error: {:?}", e);
                return;
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = renderer
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_encoder"),
            });

        // 1. World render (shadow + main)
        renderer.set_focus_block(game_state.focus_block);
        renderer.set_sun_direction(game_state.sun_direction());
        renderer.render_world(&mut encoder, &game_state.camera, &view);

        // 2. egui render
        let mut world_type_change: Option<WorldType> = None;
        if let (Some(egui_winit), Some(egui_renderer)) =
            (&mut self.egui_winit, &mut self.egui_renderer)
        {
            let raw_input = egui_winit.take_egui_input(window);
            let full_output = self.egui_ctx.run(raw_input, |ctx| {
                let screen_size = window.inner_size();
                world_type_change = draw_ui(ctx, game_state, renderer, self.real_fps_display, &self.touch_state, screen_size);
            });
            egui_winit.handle_platform_output(window, full_output.platform_output);

            let tris = self
                .egui_ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            let screen_descriptor = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [renderer.config().width, renderer.config().height],
                pixels_per_point: window.scale_factor() as f32,
            };

            for (id, image_delta) in &full_output.textures_delta.set {
                egui_renderer.update_texture(renderer.device(), renderer.queue(), *id, image_delta);
            }

            egui_renderer.update_buffers(
                renderer.device(),
                renderer.queue(),
                &mut encoder,
                &tris,
                &screen_descriptor,
            );

            let mut egui_pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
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

            for id in &full_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
        }

        renderer.queue().submit(std::iter::once(encoder.finish()));
        output.present();

        self.input_state.clear_frame();
        // Reset per-frame touch deltas
        self.touch_state.look_delta = [0.0; 2];

        // Handle world type change after egui render — start incremental regeneration
        if let Some(new_world_type) = world_type_change {
            if let Some(game_state) = &mut self.game_state {
                if let Some(renderer) = &mut self.renderer {
                    game_state.start_regenerate(new_world_type);
                    renderer.clear_chunk_meshes();
                }
            }
        }

        // Incremental chunk mesh generation — process a small batch per frame
        if let Some(game_state) = &mut self.game_state {
            if game_state.is_regenerating() {
                if let Some(renderer) = &mut self.renderer {
                    const BATCH_SIZE: usize = 16;
                    let (done, total) = game_state.regenerate_step(BATCH_SIZE);
                    // Upload newly generated chunks to GPU
                    let start_idx = done.saturating_sub(BATCH_SIZE);
                    for i in start_idx..done {
                        let chunk = &mut game_state.chunks[i];
                        if chunk.mesh_data.indices.is_empty() {
                            continue;
                        }
                        let handle = renderer.upload_chunk_mesh(&chunk.mesh_data, &chunk.transform);
                        chunk.render_handle = handle.0;
                    }
                    if done >= total {
                        log::info!("World regeneration complete: {} chunks", total);
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------
// Touch Input
// ------------------------------------------------------------------

impl App {
    /// 将触摸输入映射到 InputState（摇杆 → WASD，视角滑动 → mouse_delta）。
    /// 只在有活跃摇杆触摸时覆盖键盘 WASD，避免干扰桌面端键盘输入。
    fn apply_touch_input(&mut self) {
        // 视角滑动（右半屏触摸）—— 直接映射到 mouse_delta
        // 乘灵敏度系数使触摸和鼠标手感一致
        const TOUCH_LOOK_SENSITIVITY: f32 = 0.008;
        self.input_state.mouse_delta[0] += self.touch_state.look_delta[0] * TOUCH_LOOK_SENSITIVITY / 0.005;
        self.input_state.mouse_delta[1] += self.touch_state.look_delta[1] * TOUCH_LOOK_SENSITIVITY / 0.005;

        // 检查是否有活跃的摇杆触摸
        let joystick_touch = self.touch_state.touches.iter().find(|t| t.is_joystick);
        if let Some(t) = joystick_touch {
            // 摇杆：当前偏移相对于摇杆中心，归一化到 [-1, 1]
            const JOYSTICK_MAX_R: f32 = 80.0; // 像素，摇杆有效半径
            let mut dx = (t.last_pos.x - t.start_pos.x) as f32;
            let mut dy = (t.last_pos.y - t.start_pos.y) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > JOYSTICK_MAX_R {
                dx = (dx / dist) * JOYSTICK_MAX_R;
                dy = (dy / dist) * JOYSTICK_MAX_R;
            }
            let nx = dx / JOYSTICK_MAX_R;
            let ny = dy / JOYSTICK_MAX_R;

            const DEADZONE: f32 = 0.15;
            if ny < -DEADZONE {
                self.input_state.keys_down.insert(KeyCode::W);
            } else {
                self.input_state.keys_down.remove(&KeyCode::W);
            }
            if ny > DEADZONE {
                self.input_state.keys_down.insert(KeyCode::S);
            } else {
                self.input_state.keys_down.remove(&KeyCode::S);
            }
            if nx < -DEADZONE {
                self.input_state.keys_down.insert(KeyCode::A);
            } else {
                self.input_state.keys_down.remove(&KeyCode::A);
            }
            if nx > DEADZONE {
                self.input_state.keys_down.insert(KeyCode::D);
            } else {
                self.input_state.keys_down.remove(&KeyCode::D);
            }
        }
    }
}

// ------------------------------------------------------------------
// UI
// ------------------------------------------------------------------

fn draw_ui(
    ctx: &egui::Context,
    game_state: &GameState,
    renderer: &mut WgpuRenderer,
    real_fps: usize,
    touch_state: &TouchState,
    screen_size: PhysicalSize<u32>,
) -> Option<WorldType> {
    let mut world_type_change = None;

    // HUD
    egui::Area::new("hud_area".into())
        .anchor(egui::Align2::LEFT_TOP, [10.0, 10.0])
        .show(ctx, |ui| {
            egui::Frame::dark_canvas(ui.style())
                .fill(egui::Color32::from_rgba_premultiplied(0, 0, 0, 200))
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        format!("FPS: {} / {:.0}", real_fps, game_state.fps_display),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Pos: [{:.1}, {:.1}, {:.1}]",
                            game_state.camera.position[0],
                            game_state.camera.position[1],
                            game_state.camera.position[2]
                        ))
                        .color(egui::Color32::WHITE),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Yaw: {:.1}°  Pitch: {:.1}°",
                            game_state.yaw().to_degrees(),
                            game_state.pitch().to_degrees()
                        ))
                        .color(egui::Color32::WHITE),
                    );
                    ui.label(
                        egui::RichText::new(format!("Chunks: {}", game_state.chunks.len()))
                            .color(egui::Color32::WHITE),
                    );
                });
        });

    // Settings panel
    egui::Area::new("settings_area".into())
        .anchor(egui::Align2::RIGHT_TOP, [-10.0, 10.0])
        .show(ctx, |ui| {
            egui::Frame::dark_canvas(ui.style())
                .fill(egui::Color32::from_rgba_premultiplied(30, 30, 30, 230))
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.heading(
                        egui::RichText::new("Settings").color(egui::Color32::WHITE),
                    );
                    ui.separator();
                    ui.label(
                        egui::RichText::new(format!("Time: {:.1}h", game_state.time_of_day))
                            .color(egui::Color32::LIGHT_GRAY),
                    );

                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("World Type:").color(egui::Color32::WHITE),
                    );
                    ui.horizontal(|ui| {
                        let current = game_state.world_type;
                        let flat_active = current == WorldType::Flat;
                        let nature_active = current == WorldType::Nature;
                        if ui
                            .selectable_label(flat_active, egui::RichText::new("Flat").color(egui::Color32::WHITE))
                            .clicked()
                            && !flat_active
                        {
                            world_type_change = Some(WorldType::Flat);
                        }
                        if ui
                            .selectable_label(nature_active, egui::RichText::new("Nature").color(egui::Color32::WHITE))
                            .clicked()
                            && !nature_active
                        {
                            world_type_change = Some(WorldType::Nature);
                        }
                    });

                    ui.add_space(4.0);
                    let mut show_chunk = renderer.show_chunk_boundaries();
                    if ui
                        .checkbox(
                            &mut show_chunk,
                            egui::RichText::new("Chunk Boundaries (G)").color(egui::Color32::WHITE),
                        )
                        .changed()
                    {
                        renderer.set_show_chunk_boundaries(show_chunk);
                    }
                });
        });

    // 虚拟摇杆可视化（仅在 Android 平台显示）
    #[cfg(target_os = "android")]
    {
        const JOYSTICK_BASE_R: f32 = 80.0;
        const JOYSTICK_KNOB_R: f32 = 30.0;
        // 左下角摇杆底板中心（固定）
        let base_center = egui::pos2(JOYSTICK_BASE_R + 24.0, screen_size.height as f32 - JOYSTICK_BASE_R - 24.0);

        // 摇杆底板（半透明圆）
        egui::Area::new("joystick_base".into())
            .fixed_pos(base_center)
            .show(ctx, |ui| {
                let painter = ui.painter();
                // 使用局部坐标：Area 原点在 base_center，所以圆心在 (0,0)
                painter.circle_filled(egui::pos2(0.0, 0.0), JOYSTICK_BASE_R, egui::Color32::from_rgba_premultiplied(255, 255, 255, 40));
                painter.circle_stroke(egui::pos2(0.0, 0.0), JOYSTICK_BASE_R, egui::Stroke::new(2.0, egui::Color32::from_rgba_premultiplied(255, 255, 255, 80)));
            });

        // 摇杆头（跟随触摸位置，相对底板中心）
        if let Some(t) = touch_state.touches.iter().find(|t| t.is_joystick) {
            let mut dx = (t.last_pos.x - t.start_pos.x) as f32;
            let mut dy = (t.last_pos.y - t.start_pos.y) as f32;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > JOYSTICK_BASE_R {
                dx = (dx / dist) * JOYSTICK_BASE_R;
                dy = (dy / dist) * JOYSTICK_BASE_R;
            }
            let knob_center = egui::pos2(base_center.x + dx, base_center.y + dy);
            egui::Area::new("joystick_knob".into())
                .fixed_pos(knob_center)
                .show(ctx, |ui| {
                    let painter = ui.painter();
                    painter.circle_filled(egui::pos2(0.0, 0.0), JOYSTICK_KNOB_R, egui::Color32::from_rgba_premultiplied(220, 220, 220, 200));
                });
        }
    }

    world_type_change
}

fn map_key(code: WinitKeyCode) -> Option<KeyCode> {
    use winit::keyboard::KeyCode as W;
    match code {
        W::KeyW => Some(KeyCode::W),
        W::KeyA => Some(KeyCode::A),
        W::KeyS => Some(KeyCode::S),
        W::KeyD => Some(KeyCode::D),
        W::Space => Some(KeyCode::Space),
        W::ShiftLeft => Some(KeyCode::ShiftLeft),
        W::ShiftRight => Some(KeyCode::ShiftRight),
        W::ControlLeft => Some(KeyCode::ControlLeft),
        W::ControlRight => Some(KeyCode::ControlRight),
        W::Comma => Some(KeyCode::Comma),
        W::Escape => Some(KeyCode::Escape),
        W::KeyG => Some(KeyCode::G),
        _ => None,
    }
}
