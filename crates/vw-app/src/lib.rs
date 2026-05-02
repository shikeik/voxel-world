//! vw-app — 共用应用逻辑（winit + wgpu + egui）。
//!
//! 被 vw-web（WebAssembly）、vw-client（桌面端）和 vw-android（Android）共用。
//! 平台特定代码（入口、canvas 挂载）由调用方处理。

use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};
#[cfg(target_os = "android")]
use winit::event_loop::EventLoopBuilder;
use vw_game::{GameConfig, GameState};
use vw_core::WorldType;
use vw_render_wgpu::WgpuRenderer;

mod input;
mod virtual_joystick;
use input::InputManager;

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

    // egui
    egui_ctx: egui::Context,
    egui_winit: Option<egui_winit::State>,
    egui_renderer: Option<egui_wgpu::Renderer>,
    settings_open: bool,
    settings_anim: f32,
    last_frame_cursor_locked: bool,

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
            input_manager: InputManager::new([0, 0], GameConfig::default().touch_look_sensitivity),
            last_update: web_time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            egui_ctx: egui::Context::default(),
            egui_winit: None,
            egui_renderer: None,
            settings_open: false,
            settings_anim: 0.0,
            last_frame_cursor_locked: false,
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
        let config = GameConfig::default();
        let mut renderer = WgpuRenderer::new(window.clone(), config.fog_near, config.fog_far).await;
        let surface_format = renderer.surface_format();
        let mut game_state = GameState::new(config);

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
        let grab_result = if game_state.cursor_locked {
            window.set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
        } else {
            window.set_cursor_grab(CursorGrabMode::None)
        };
        match grab_result {
            Ok(()) => log::info!("[cursor] grab={:?} visible={}",
                if game_state.cursor_locked { "Locked/Confined" } else { "None" },
                !game_state.cursor_locked),
            Err(e) => log::warn!("[cursor] grab FAILED: {:?}", e),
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
            let size = window.inner_size();
            self.input_manager.on_resized(size);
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
                // 键盘事件始终透传给游戏输入层（egui 焦点残留会导致 WASD 失效）
                if matches!(event, WindowEvent::KeyboardInput { .. }) {
                    self.input_manager.on_window_event(&event);
                }
                if response.consumed {
                    return;
                }
            }
        }

        match &event {
            WindowEvent::CloseRequested => {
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
            WindowEvent::KeyboardInput { event: key_event, .. } => {
                if let PhysicalKey::Code(code) = key_event.physical_key {
                    if code == WinitKeyCode::Escape && key_event.state == ElementState::Pressed {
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
                    }
                }
            }

            WindowEvent::Touch(_) => {
                self.input_manager.on_window_event(&event);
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
        self.input_manager.on_device_event(&event);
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

        let input = self.input_manager.build();

        // Animate settings panel (ease-out for snappy feel)
        let target = if self.settings_open { 1.0 } else { 0.0 };
        let diff = target - self.settings_anim;
        self.settings_anim += diff * 14.0 * dt;
        // Snap to target when very close to avoid infinite micro-movement
        if diff.abs() < 0.001 {
            self.settings_anim = target;
        }

        // Update game logic
        if let Some(game_state) = &mut self.game_state {
            game_state.update(dt, &input);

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
        renderer.set_sun_direction(game_state.day_night.sun_direction());
        renderer.set_fog_distance(game_state.config.fog_near, game_state.config.fog_far);
        renderer.render_world(&mut encoder, game_state.camera(), &view);

        // 2. egui render
        let mut world_type_change: Option<WorldType> = None;
        if let (Some(egui_winit), Some(egui_renderer)) =
            (&mut self.egui_winit, &mut self.egui_renderer)
        {
            let raw_input = egui_winit.take_egui_input(window);
            let full_output = self.egui_ctx.run(raw_input, |ctx| {
                #[cfg(target_os = "android")]
                let scale_factor = window.scale_factor() as f32;
                world_type_change = draw_ui(
                    ctx, game_state, renderer, self.real_fps_display,
                    &mut self.settings_open,
                    &mut self.settings_anim,
                    #[cfg(target_os = "android")]
                    &self.input_manager,
                    #[cfg(target_os = "android")]
                    scale_factor,
                );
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

        self.input_manager.clear_frame();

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

        // 统一处理光标锁定状态变化（所有路径只改状态，此处统一应用到系统）
        if let Some(game_state) = &self.game_state {
            if self.last_frame_cursor_locked != game_state.cursor_locked {
                self.update_cursor_lock();
                self.last_frame_cursor_locked = game_state.cursor_locked;
            }
        }
    }
}

// ------------------------------------------------------------------
// UI
// ------------------------------------------------------------------

/// Settings 面板总宽度（包含左右 margin）
const SETTINGS_PANEL_WIDTH: f32 = 310.0;

fn draw_ui(
    ctx: &egui::Context,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    real_fps: usize,
    settings_open: &mut bool,
    settings_anim: &mut f32,
    #[cfg(target_os = "android")] input_manager: &InputManager,
    #[cfg(target_os = "android")] scale_factor: f32,
) -> Option<WorldType> {
    let mut world_type_change = None;

    // Tab 键：toggle settings 面板 + 同步光标状态（在 egui 内部监听，避免被 egui_winit 截胡）
    if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
        *settings_open = !*settings_open;
        if *settings_open {
            game_state.cursor_locked = false;
            log::info!("[展开] settings 面板拉出，光标解锁");
        } else {
            game_state.cursor_locked = true;
            log::info!("[收起] settings 面板推回，光标锁定");
        }
    }

    // Settings side panel (slides out from left with animation)
    {
        let screen_h = ctx.screen_rect().height();
        let total_w = SETTINGS_PANEL_WIDTH;
        let margin = 12.0;
        let content_w = total_w - margin * 2.0;
        let offset_x = -total_w + total_w * *settings_anim;
        egui::Window::new("Settings")
            .collapsible(false)
            .title_bar(false)
            .resizable(false)
            .movable(false)
            .constrain(false)
            .order(egui::Order::Foreground)
            .current_pos(egui::pos2(offset_x, 0.0))
            .fixed_size([content_w, screen_h])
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
                settings_contents(ui, game_state, renderer, &mut world_type_change, settings_open);
            });
    }

    // Hamburger button (visible when panel is closed / animating out)
    if *settings_anim < 0.99 {
        egui::Area::new("hamburger_btn".into())
            .anchor(egui::Align2::LEFT_TOP, [10.0, 10.0])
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

    // HUD (monitoring info)
    egui::Area::new("hud_area".into())
        .anchor(egui::Align2::RIGHT_TOP, [-10.0, 10.0])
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
                            game_state.camera().position[0],
                            game_state.camera().position[1],
                            game_state.camera().position[2]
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

                    // Android 触摸调试信息
                    #[cfg(target_os = "android")]
                    {
                        ui.separator();
                        let screen = ctx.screen_rect();
                        ui.label(egui::RichText::new(format!(
                            "Screen: egui=({:.0},{:.0})",
                            screen.width(), screen.height()
                        )).color(egui::Color32::LIGHT_BLUE));

                        let touch = input_manager.touch_debug();
                        if touch.active {
                            let egui_x = touch.phys_x / scale_factor;
                            let egui_y = touch.phys_y / scale_factor;
                            ui.label(egui::RichText::new(format!(
                                "Touch: phys=({:.0},{:.0}) egui=({:.0},{:.0})",
                                touch.phys_x, touch.phys_y, egui_x, egui_y
                            )).color(egui::Color32::LIGHT_GREEN));
                            ui.label(egui::RichText::new(format!(
                                "Circle: anchor=LEFT_BOTTOM local=({:.0},{:.0})",
                                egui_x, egui_y
                            )).color(egui::Color32::LIGHT_GRAY));
                        } else {
                            ui.label(egui::RichText::new("Touch: (released)").color(egui::Color32::GRAY));
                        }
                    }
                });
        });

    // Android 摇杆绘制（物理坐标 → egui 逻辑坐标）
    #[cfg(target_os = "android")]
    {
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
                    egui::Stroke::new(2.5, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 140)),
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
                    egui::Stroke::new(2.0, egui::Color32::from_rgba_unmultiplied(240, 240, 240, 255)),
                );
            });
    }

    world_type_change
}

fn settings_contents(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    world_type_change: &mut Option<WorldType>,
    settings_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new("Settings").color(egui::Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("×").clicked() {
                *settings_open = false;
                game_state.cursor_locked = true;
            }
        });
    });
    ui.separator();
    ui.label(
        egui::RichText::new(format!("Time: {:.1}h", game_state.day_night.time_of_day))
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
            *world_type_change = Some(WorldType::Flat);
        }
        if ui
            .selectable_label(nature_active, egui::RichText::new("Nature").color(egui::Color32::WHITE))
            .clicked()
            && !nature_active
        {
            *world_type_change = Some(WorldType::Nature);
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

    // ---- Movement speed ----
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Move Speed:");
        ui.add(egui::Slider::new(&mut game_state.config.move_speed, 1.0..=30.0).text("blocks/s"));
    });

    // ---- Fog distance sliders ----
    ui.separator();
    ui.label(egui::RichText::new("Fog:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("Near:");
        ui.add(egui::Slider::new(&mut game_state.config.fog_near, 5.0..=200.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Far: ");
        ui.add(egui::Slider::new(&mut game_state.config.fog_far, 20.0..=800.0).text(""));
    });

    // ---- World generation settings ----
    ui.separator();
    ui.label(egui::RichText::new("World Gen:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("Chunks X:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cx, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Chunks Z:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cz, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Height:");
        ui.add(egui::Slider::new(&mut game_state.config.world_height_blocks, 32..=512).step_by(16.0).text("blocks"));
    });
    ui.horizontal(|ui| {
        ui.label("Max Terrain:");
        ui.add(egui::Slider::new(&mut game_state.config.max_terrain_height, 16..=400).text("blocks"));
    });
    if ui.button("Apply & Regenerate").clicked() {
        game_state.start_regenerate(game_state.world_type);
        renderer.clear_chunk_meshes();
    }
}


