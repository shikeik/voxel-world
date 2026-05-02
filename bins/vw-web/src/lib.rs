//! vw-web — WebAssembly 入口（winit + wgpu + egui）。

use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};

#[cfg(target_arch = "wasm32")]
use winit::platform::web::EventLoopExtWebSys;
use vw_game::{FrameRateConfig, GameState, InputState, KeyCode};
use vw_core::WorldType;
use vw_render_wgpu::WgpuRenderer;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn main() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(run());
}

#[cfg(target_arch = "wasm32")]
async fn run() {
    let event_loop = EventLoop::new().unwrap();
    let window = event_loop
        .create_window(Window::default_attributes().with_inner_size(PhysicalSize::new(1280, 720)))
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

    let mut app = App::new_async(window).await;
    event_loop.spawn_app(app);
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let event_loop = EventLoop::new().unwrap();
    let window = event_loop
        .create_window(Window::default_attributes().with_inner_size(PhysicalSize::new(1280, 720)))
        .unwrap();
    let mut app = pollster::block_on(App::new_async(window));
    event_loop.run_app(&mut app).unwrap();
}

struct App {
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
}

impl App {
    #[cfg(target_arch = "wasm32")]
    async fn new_async(window: Window) -> Self {
        let window = Arc::new(window);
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

        let egui_ctx = egui::Context::default();
        let viewport_id = egui_ctx.viewport_id();
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            viewport_id,
            &window,
            None,
            None,
            Some(2048),
        );

        let egui_renderer =
            egui_wgpu::Renderer::new(renderer.device(), surface_format, None, 1, false);

        let mut app = Self {
            window: Some(window),
            renderer: Some(renderer),
            game_state: Some(game_state),
            input_state: InputState::default(),
            last_update: web_time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            egui_ctx,
            egui_winit: Some(egui_winit),
            egui_renderer: Some(egui_renderer),
        };
        app.update_cursor_lock();
        app
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn new_async(window: Window) -> Self {
        let window = Arc::new(window);
        let mut renderer = WgpuRenderer::new(window.clone()).await;
        let surface_format = renderer.surface_format();

        let frame_rate_config = FrameRateConfig::default();
        let mut game_state = GameState::new(frame_rate_config);

        for chunk in &mut game_state.chunks {
            if chunk.mesh_data.indices.is_empty() {
                continue;
            }
            let handle = renderer.upload_chunk_mesh(&chunk.mesh_data, &chunk.transform);
            chunk.render_handle = handle.0;
        }

        let egui_ctx = egui::Context::default();
        let viewport_id = egui_ctx.viewport_id();
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            viewport_id,
            &window,
            None,
            None,
            Some(2048),
        );

        let egui_renderer =
            egui_wgpu::Renderer::new(renderer.device(), surface_format, None, 1, false);

        let mut app = Self {
            window: Some(window),
            renderer: Some(renderer),
            game_state: Some(game_state),
            input_state: InputState::default(),
            last_update: web_time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            egui_ctx,
            egui_winit: Some(egui_winit),
            egui_renderer: Some(egui_renderer),
        };
        app.update_cursor_lock();
        app
    }

    fn update_cursor_lock(&self) {
        let Some(window) = &self.window else { return };
        let Some(game_state) = &self.game_state else { return };
        use winit::window::CursorGrabMode;
        let mode = if game_state.cursor_locked {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        let _ = window.set_cursor_grab(mode);
        window.set_cursor_visible(!game_state.cursor_locked);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        // All initialization is done in new_async; on wasm resumed may fire multiple times.
        if self.window.is_none() {
            // Fallback: if new_async wasn't used (shouldn't happen), create window here.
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
                world_type_change = draw_ui(ctx, game_state, renderer, self.real_fps_display);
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

        // Handle world type change after egui render (needs mutable game_state and renderer)
        if let Some(new_world_type) = world_type_change {
            if let Some(game_state) = &mut self.game_state {
                if let Some(renderer) = &mut self.renderer {
                    game_state.regenerate_world(new_world_type);
                    for chunk in &mut game_state.chunks {
                        if chunk.mesh_data.indices.is_empty() {
                            continue;
                        }
                        let handle = renderer.upload_chunk_mesh(&chunk.mesh_data, &chunk.transform);
                        chunk.render_handle = handle.0;
                    }
                }
            }
        }
    }
}

fn draw_ui(
    ctx: &egui::Context,
    game_state: &GameState,
    renderer: &mut WgpuRenderer,
    real_fps: usize,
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

// ------------------------------------------------------------------
// Pointer Lock API — JS 调用
// ------------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn request_pointer_lock() {
    let document = web_sys::window().unwrap().document().unwrap();
    let canvas = match document.query_selector("canvas") {
        Ok(Some(el)) => el.dyn_into::<web_sys::HtmlCanvasElement>().ok(),
        _ => None,
    };
    if let Some(canvas) = canvas {
        canvas.request_pointer_lock();
    } else {
        web_sys::console::warn_1(&"[vw-web] request_pointer_lock: canvas not found".into());
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn exit_pointer_lock() {
    let document = web_sys::window().unwrap().document().unwrap();
    document.exit_pointer_lock();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn is_pointer_locked() -> bool {
    let document = web_sys::window().unwrap().document().unwrap();
    document.pointer_lock_element().is_some()
}
