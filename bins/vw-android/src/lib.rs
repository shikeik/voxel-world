//! vw-android — Android 入口（winit + wgpu + egui）。

use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoopBuilder},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};
use winit::platform::android::EventLoopBuilderExtAndroid;
use vw_game::{FrameRateConfig, GameState, InputState, KeyCode};
use vw_render_wgpu::WgpuRenderer;

#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    let mut builder = EventLoopBuilder::default();
    builder.with_android_app(app);
    let event_loop = builder.build().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<WgpuRenderer>,
    game_state: Option<GameState>,
    input_state: InputState,
    last_update: std::time::Instant,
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
    fn new() -> Self {
        Self {
            window: None,
            renderer: None,
            game_state: None,
            input_state: InputState::default(),
            last_update: std::time::Instant::now(),
            title_timer: 0.0,
            real_fps_frames: 0,
            real_fps_timer: 0.0,
            real_fps_display: 0,
            egui_ctx: egui::Context::default(),
            egui_winit: None,
            egui_renderer: None,
        }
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
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("Voxel World — wgpu")
                        .with_inner_size(PhysicalSize::new(1280, 720)),
                )
                .unwrap(),
        );

        let mut renderer = pollster::block_on(WgpuRenderer::new(window.clone()));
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

        // Init egui-winit
        let viewport_id = self.egui_ctx.viewport_id();
        let egui_winit = egui_winit::State::new(
            self.egui_ctx.clone(),
            viewport_id,
            &window,
            None,
            None,
            Some(2048),
        );

        // Init egui-wgpu renderer
        let egui_renderer =
            egui_wgpu::Renderer::new(renderer.device(), surface_format, None, 1, false);

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.game_state = Some(game_state);
        self.egui_winit = Some(egui_winit);
        self.egui_renderer = Some(egui_renderer);
        self.last_update = std::time::Instant::now();
        self.update_cursor_lock();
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
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size);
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
        let now = std::time::Instant::now();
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
        if let (Some(egui_winit), Some(egui_renderer)) =
            (&mut self.egui_winit, &mut self.egui_renderer)
        {
            let raw_input = egui_winit.take_egui_input(window);
            let full_output = self.egui_ctx.run(raw_input, |ctx| {
                draw_ui(ctx, game_state, renderer, self.real_fps_display);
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
    }
}

fn draw_ui(ctx: &egui::Context, game_state: &GameState, renderer: &mut WgpuRenderer, real_fps: usize) {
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
                .fill(egui::Color32::from_rgba_premultiplied(0, 0, 0, 200))
                .corner_radius(8.0)
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.heading("Settings");
                    ui.separator();
                    ui.label(format!("Time: {:.1}h", game_state.time_of_day));
                    let mut show_chunk = renderer.show_chunk_boundaries();
                    if ui.checkbox(&mut show_chunk, "Chunk Boundaries (G)").changed() {
                        renderer.set_show_chunk_boundaries(show_chunk);
                    }
                });
        });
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
