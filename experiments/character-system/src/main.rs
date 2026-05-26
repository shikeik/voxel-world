//! 角色系统独立验证场景 — Step 2: 静态角色渲染
//!
//! 方案 B：Y-up 相机 + mesh 原始坐标 + Z-up→Y-up 转换。
//! 骨骼矩阵在 Rust 端计算并传给 shader 的 model_mat。

use glam::{Mat4, Vec3};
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
use skeleton::{default_idle_skeleton, compute_skeleton};
use vox_loader::{load_vox_scene, extract_model_transforms, parse_vox_rotation, zup_rot_to_yup_rot};

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// Veloren 风格的部位配置：(.vox 文件名, bone 名称, offset [x, y, z])
///
/// offset 来自 Veloren manifest（Z-up 坐标系）：
/// - head: humanoid_head_manifest.ron  offset
/// - chest/belt/shorts/hand/foot: armor manifest default
const PART_CONFIGS: [(&str, &str, [f32; 3]); 6] = [
    ("head_human_male.vox", "head", [-7.0, -0.5, -2.0]),
    ("chest_male.vox", "chest", [-7.0, -3.5, 2.0]),
    ("belt_male.vox", "belt", [-5.0, -3.5, 2.0]),
    ("pants_male.vox", "shorts", [-5.0, -3.5, 1.0]),
    ("hand.vox", "hand_l", [-1.5, -1.5, -2.5]),
    ("foot.vox", "foot_l", [-2.5, -3.5, -2.0]),
];

/// 标准 Y-up 轨道相机
struct OrbitCamera {
    focus: Vec3,   // Y-up 注视点
    dist: f32,
    yaw: f32,      // 绕 Y 轴
    pitch: f32,    // 从水平面向上
    fov: f32,
    near: f32,
    far: f32,
}

impl OrbitCamera {
    fn new() -> Self {
        Self {
            focus: Vec3::new(0.0, 0.0, 0.0), // 场景中心，车的高度附近
            dist: 50.0,                      // 拉远以容纳两侧车辆
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: std::f32::consts::FRAC_PI_6,
            fov: 60.0_f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        }
    }

    /// Y-up 球坐标计算相机位置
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
        // 用 + 号：pitch 为正时相机在 focus 上方，俯视场景
        self.focus + offset
    }

    /// 标准 Y-up view matrix
    fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position(), self.focus, Vec3::Y)
    }

    /// 标准 perspective
    fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(self.fov, aspect, self.near, self.far)
    }

    /// 完整的 view_proj：proj * view（标准 Y-up）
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

    /// 初始化 wgpu 和加载 test_multi_cars.vox（多模型场景）
    async fn init(&mut self, window: Arc<Window>) {
        let mut renderer = Renderer::new(window.clone()).await;
        self.aspect = window.inner_size().width as f32 / window.inner_size().height.max(1) as f32;

        // 加载 .vox 原始数据以获取场景图变换
        let cars_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/vox/test_multi_cars.vox");
        let dot_vox_data = match dot_vox::load_bytes(
            &std::fs::read(cars_path).expect("读取 test_multi_cars.vox 失败")
        ) {
            Ok(d) => d,
            Err(e) => {
                log::error!("解析 test_multi_cars.vox 失败: {:?}", e);
                self.renderer = Some(renderer);
                self.window = Some(window);
                return;
            }
        };

        let transforms = extract_model_transforms(&dot_vox_data);
        let scene = load_vox_scene(cars_path).expect("加载场景失败");

        let mut center_acc = Vec3::ZERO;
        let mut valid_count = 0;

        for (model_id, t, rot) in &transforms {
            let model = match scene.models.get(*model_id) {
                Some(m) => m,
                None => continue,
            };

            // 原始坐标生成，不居中；模型原点 = MagicaVoxel 中的局部原点
            let figure_mesh = vox_model_to_mesh(model, 0, [0.0, 0.0, 0.0], 1.0);
            let name = format!("car_{}", model_id);
            renderer.add_part(&name, 0, &figure_mesh);

            // Z-up (x, y, z) → Y-up (x, z, -y)
            let world_pos = Vec3::new(
                t[0] as f32,
                t[2] as f32,
                -(t[1] as f32),
            );

            // 解析旋转矩阵（Z-up → Y-up）
            let rot_mat = rot.map(|r| {
                let r_zup = parse_vox_rotation(r);
                let r_yup = zup_rot_to_yup_rot(r_zup);
                Mat4::from_cols_array_2d(&[
                    [r_yup[0][0] as f32, r_yup[1][0] as f32, r_yup[2][0] as f32, 0.0],
                    [r_yup[0][1] as f32, r_yup[1][1] as f32, r_yup[2][1] as f32, 0.0],
                    [r_yup[0][2] as f32, r_yup[1][2] as f32, r_yup[2][2] as f32, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ])
            }).unwrap_or(Mat4::IDENTITY);

            let part_idx = renderer.parts.len() - 1;
            renderer.set_part_transform(part_idx, rot_mat, world_pos);

            log::info!("模型[{}] {}: {}x{}x{} @ {:?} rot={:?}", model_id, name,
                model.size.0, model.size.1, model.size.2, world_pos, rot);

            // 累加场景中心（取模型原点）
            center_acc += world_pos;
            valid_count += 1;
        }

        // 自动计算场景中心作为相机焦点
        if valid_count > 0 {
            let center = center_acc / valid_count as f32;
            self.camera.focus = center;
            self.camera.dist = 60.0;
            log::info!("场景中心: {:?}, 相机距离: {}", center, self.camera.dist);
        }

        // 生成地面网格（Y-up，地面在 Y=0）
        let (grid_verts, grid_idxs) = mesh::generate_grid_mesh(80.0, 80, 0.0);
        renderer.set_grid(grid_verts, grid_idxs);

        // 设置 identity 骨骼（无动画）
        renderer.update_identity_bones();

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
        let _ = event;
    }
}

fn main() {
    env_logger::init();
    log::info!("========== 角色系统独立验证 — Step 2 (方案 B: Y-up) ==========");

    let event_loop = EventLoop::new().expect("创建事件循环失败");
    let mut app = App::new();
    event_loop.run_app(&mut app).expect("运行应用失败");
}
