//! 角色系统独立验证场景 — Step 2: 静态角色渲染
//!
//! 目标：加载 .vox 角色模型，生成 mesh，静态渲染在场景中央，支持鼠标旋转观察。

use glam::{Mat4, Quat, Vec3};
use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{DeviceEvent, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

mod mesh;
mod renderer;
mod skeleton;
mod vox_loader;

use mesh::{vox_model_to_mesh, FigureMesh};
use renderer::Renderer;
use skeleton::{bone_idx, default_idle_skeleton, compute_skeleton};
use vox_loader::load_vox;

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// 简单轨道相机（Step 3 将替换为 Veloren 完整相机）
struct OrbitCamera {
    focus: Vec3,
    dist: f32,
    yaw: f32,
    pitch: f32,
    fov: f32,
    near: f32,
    far: f32,
}

impl OrbitCamera {
    fn new() -> Self {
        Self {
            focus: Vec3::new(0.0, 0.8, 0.0),
            dist: 8.0,
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: std::f32::consts::FRAC_PI_6,
            fov: 60.0_f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        }
    }

    fn position(&self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        let sin_pitch = self.pitch.sin();
        let cos_yaw = self.yaw.cos();
        let sin_yaw = self.yaw.sin();

        let offset = Vec3::new(
            cos_pitch * sin_yaw * self.dist,
            sin_pitch * self.dist,
            cos_pitch * cos_yaw * self.dist,
        );
        self.focus - offset
    }

    fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position(), self.focus, Vec3::Y)
    }

    fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(self.fov, aspect, self.near, self.far)
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect) * self.view_matrix()
    }
}

/// 应用状态
struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    camera: OrbitCamera,
    mouse_dragging: bool,
    last_mouse_pos: (f64, f64),
    aspect: f32,
}

impl App {
    fn new() -> Self {
        Self {
            window: None,
            renderer: None,
            camera: OrbitCamera::new(),
            mouse_dragging: false,
            last_mouse_pos: (0.0, 0.0),
            aspect: WINDOW_WIDTH as f32 / WINDOW_HEIGHT as f32,
        }
    }

    /// 初始化 wgpu 和加载模型
    async fn init(&mut self, window: Arc<Window>) {
        let mut renderer = Renderer::new(window.clone()).await;
        self.aspect = window.inner_size().width as f32 / window.inner_size().height.max(1) as f32;

        // 加载各部位 .vox 并生成 mesh
        let vox_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/vox/character");
        let scale = 1.0 / 11.0; // Veloren 标准缩放

        let parts_config: [(&str, &str); 6] = [
            ("head", "head_human_male.vox"),
            ("chest", "chest_male.vox"),
            ("belt", "belt_male.vox"),
            ("shorts", "pants_male.vox"),
            ("hand_l", "hand.vox"),
            ("foot_l", "foot.vox"),
        ];

        for (name, filename) in &parts_config {
            let path = std::path::Path::new(vox_dir).join(filename);
            match load_vox(&path) {
                Ok(model) => {
                    log::info!("加载 {}: {} voxels", name, model.voxels.len());
                    let b_idx = skeleton::bone_idx(name).unwrap_or(0) as u32;
                    let mut figure_mesh = vox_model_to_mesh(&model, b_idx, scale);

                    // 为对称部位生成镜像 mesh（hand_r, foot_r）
                    if *name == "hand_l" {
                        renderer.add_part("hand_l", b_idx, &figure_mesh);
                        // 镜像生成 hand_r
                        mirror_mesh_x(&mut figure_mesh);
                        let r_idx = skeleton::bone_idx("hand_r").unwrap_or(0) as u32;
                        renderer.add_part("hand_r", r_idx, &figure_mesh);
                    } else if *name == "foot_l" {
                        renderer.add_part("foot_l", b_idx, &figure_mesh);
                        mirror_mesh_x(&mut figure_mesh);
                        let r_idx = skeleton::bone_idx("foot_r").unwrap_or(0) as u32;
                        renderer.add_part("foot_r", r_idx, &figure_mesh);
                    } else {
                        renderer.add_part(name, b_idx, &figure_mesh);
                    }
                }
                Err(e) => {
                    log::error!("加载 {} 失败: {}", name, e);
                }
            }
        }

        // 生成地面网格
        let (grid_verts, grid_idxs) = mesh::generate_grid_mesh(20.0, 40, 0.0);
        renderer.set_grid(grid_verts, grid_idxs);

        // 生成焦点调试游标（红色空心立方线框）
        let (cursor_verts, cursor_idxs) = mesh::generate_focus_cursor(0.15);
        renderer.set_focus_cursor(cursor_verts, cursor_idxs);

        // 计算默认骨骼并应用到部位
        let skeleton = default_idle_skeleton();
        let computed = compute_skeleton(&skeleton, Mat4::IDENTITY, &skeleton::SkeletonAttr::default());
        renderer.update_parts_from_skeleton(&computed);

        self.renderer = Some(renderer);
        self.window = Some(window);
    }

    fn update_camera(&mut self) {
        if let Some(renderer) = &self.renderer {
            let vp = self.camera.view_proj(self.aspect);
            renderer.update_camera(vp, self.camera.position());
        }
    }

    fn render(&mut self) {
        if let Some(renderer) = &self.renderer {
            renderer.render(false);
        }
    }

    fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        self.aspect = new_size.width as f32 / new_size.height as f32;
        if let Some(renderer) = &mut self.renderer {
            renderer.resize(new_size);
        }
        self.update_camera();
    }
}

/// 将 mesh 沿 X 轴镜像（用于生成右手/右脚）
fn mirror_mesh_x(mesh: &mut FigureMesh) {
    for v in &mut mesh.vertices {
        v.position[0] = -v.position[0];
        v.normal[0] = -v.normal[0];
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let window_attrs = Window::default_attributes()
            .with_title("角色系统独立验证 — Step 2: 静态角色渲染")
            .with_inner_size(PhysicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT));

        let window = Arc::new(
            event_loop
                .create_window(window_attrs)
                .expect("创建窗口失败"),
        );

        pollster::block_on(self.init(window));
        self.update_camera();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                self.resize(new_size);
            }
            WindowEvent::MouseInput { button, state, .. } => {
                if button == MouseButton::Left {
                    self.mouse_dragging = state == ElementState::Pressed;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x, position.y);
                if self.mouse_dragging {
                    let dx = x - self.last_mouse_pos.0;
                    let dy = y - self.last_mouse_pos.1;
                    self.camera.yaw -= dx as f32 * 0.005;
                    self.camera.pitch -= dy as f32 * 0.005;
                    self.camera.pitch = self.camera.pitch.clamp(
                        -std::f32::consts::FRAC_PI_2 + 0.01,
                        std::f32::consts::FRAC_PI_2 - 0.01,
                    );
                    self.update_camera();
                }
                self.last_mouse_pos = (x, y);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.01,
                };
                self.camera.dist *= 1.0 - dy * 0.1;
                self.camera.dist = self.camera.dist.clamp(1.0, 50.0);
                self.update_camera();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let PhysicalKey::Code(KeyCode::Escape) = event.physical_key {
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render();
                if let Some(window) = &self.window {
                    window.request_redraw();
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
        // 占位，后续用于处理 RawMouseMotion
        let _ = event;
    }
}

fn main() {
    env_logger::init();
    log::info!("========== 角色系统独立验证 — Step 2 ==========");

    let event_loop = EventLoop::new().expect("创建事件循环失败");
    let mut app = App::new();
    event_loop.run_app(&mut app).expect("运行应用失败");
}
