//! vw-client — PC 入口（winit + wgpu）。

use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode as WinitKeyCode, PhysicalKey},
    window::{Window, WindowId},
};
use vw_game::{FrameRateConfig, GameState, InputState, KeyCode};
use vw_render_wgpu::WgpuRenderer;

fn main() {
    let event_loop = EventLoop::new().unwrap();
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

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.game_state = Some(game_state);
        self.last_update = std::time::Instant::now();
        self.update_cursor_lock();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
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
                self.real_fps_display = (self.real_fps_frames as f32 / self.real_fps_timer) as usize;
                self.real_fps_frames = 0;
                self.real_fps_timer = 0.0;
            }

            // Update window title with FPS every 0.5s
            self.title_timer += dt;
            if self.title_timer >= 0.5 {
                self.title_timer = 0.0;
                if let Some(window) = &self.window {
                    let hud = game_state.hud_text(self.real_fps_display);
                    window.set_title(&format!("Voxel World — wgpu | {}", hud.lines().next().unwrap_or("")));
                }
            }
        }
        if cursor_changed {
            self.update_cursor_lock();
        }
        // Render
        if let (Some(renderer), Some(game_state)) = (&mut self.renderer, &self.game_state) {
            renderer.render_frame(&game_state.camera);
        }

        self.input_state.clear_frame();
    }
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
        _ => None,
    }
}
