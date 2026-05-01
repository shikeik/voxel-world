//! vw-client — PC 入口，Fyrox 引擎集成。
//!
//! FPS 相机控制器 + 测试方块 + chunk mesh。

use fyrox::{
    core::{
        algebra::{Matrix4, UnitQuaternion, Vector2, Vector3, Vector4},
        color::Color,
        math::TriangleDefinition,
        pool::Handle,
        reflect::prelude::*,
        uuid::Uuid,
        visitor::prelude::*,
    },
    event::{Event, WindowEvent},
    graph::SceneGraph,
    keyboard::KeyCode,
    material::{Material, MaterialResource},
    plugin::{error::GameResult, Plugin, PluginContext, PluginRegistrationContext},
    scene::{
        base::BaseBuilder,
        camera::CameraBuilder,
        graph::Graph,
        light::{directional::DirectionalLightBuilder, BaseLightBuilder},
        mesh::MeshBuilder,
        node::Node,
        transform::TransformBuilder,
        Scene,
    },
};
use fyrox_impl::scene::mesh::buffer::{TriangleBuffer, VertexBuffer};
use fyrox_impl::scene::mesh::surface::{SurfaceBuilder, SurfaceData, SurfaceResource};
use fyrox_impl::scene::mesh::vertex::StaticVertex;
use fyrox_resource::untyped::ResourceKind;

use winit::dpi::PhysicalPosition;
use vw_core::{BlockId, Chunk};
use vw_mesh::greedy_mesh;

// ------------------------------------------------------------------
// Plugin
// ------------------------------------------------------------------

#[derive(Default, Visit, Reflect, Debug)]
#[reflect(non_cloneable)]
pub struct VoxelPlugin {
    scene: Handle<Scene>,
    camera: Handle<Node>,
    yaw: f32,
    pitch: f32,
    position: Vector3<f32>,
}

impl VoxelPlugin {
    /// 从 Camera global rotation 提取水平面 forward 方向（投影到 XZ，忽略 pitch）
    fn get_forward_xz(&self, graph: &Graph) -> Vector3<f32> {
        let rotation = graph.global_rotation(self.camera);
        let world_forward = rotation * Vector3::new(0.0, 0.0, 1.0);
        Vector3::new(world_forward.x, 0.0, world_forward.z).normalize()
    }

    /// 从 Camera global rotation 提取水平面 right 方向
    fn get_right_xz(&self, graph: &Graph) -> Vector3<f32> {
        let rotation = graph.global_rotation(self.camera);
        let world_right = rotation * Vector3::new(-1.0, 0.0, 0.0);
        Vector3::new(world_right.x, 0.0, world_right.z).normalize()
    }

    /// 更新 Camera 的全局位置和朝向
    fn update_camera_transform(&self, graph: &mut Graph) {
        graph.set_global_position(self.camera, self.position);
        let yaw_q = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), self.yaw);
        let pitch_q = UnitQuaternion::from_axis_angle(&Vector3::x_axis(), self.pitch);
        graph.set_global_rotation(self.camera, yaw_q * pitch_q);
    }
}

impl Plugin for VoxelPlugin {
    fn register(
        &self,
        #[allow(unused_variables)] _context: PluginRegistrationContext,
    ) -> GameResult {
        Ok(())
    }

    fn init(
        &mut self,
        #[allow(unused_variables)] _scene_path: Option<&str>,
        context: PluginContext,
    ) -> GameResult {
        let mut scene = Scene::new();

        // --- Camera — 初始站在测试方块上方，俯视脚底 ---
        self.position = Vector3::new(7.0, 17.5, 7.0);
        self.yaw = 0.0;
        self.pitch = -60.0f32.to_radians();

        let camera_node = CameraBuilder::new(
            BaseBuilder::new().with_local_transform(
                TransformBuilder::new()
                    .with_local_position(self.position)
                    .build(),
            ),
        )
        .with_fov(75.0_f32.to_radians())
        .with_z_far(256.0)
        .build_node();
        self.camera = scene.graph.add_node(camera_node);

        // --- Light ---
        DirectionalLightBuilder::new(
            BaseLightBuilder::new(
                BaseBuilder::new().with_local_transform(
                    TransformBuilder::new()
                        .with_local_position(Vector3::new(0.0, 10.0, 0.0))
                        .build(),
                ),
            )
            .with_color(Color::WHITE),
        )
        .build(&mut scene.graph);

        // --- 测试方块 (2×2×2，亮红色，放在脚底) ---
        let cube_transform =
            Matrix4::new_translation(&Vector3::new(7.0, 16.0, 7.0)) // 左下角在 (7,16,7)
                * Matrix4::new_nonuniform_scaling(&Vector3::new(2.0, 2.0, 2.0)); // 放大到 2×2×2
        let cube_data = SurfaceData::make_cube(cube_transform);
        let cube_material = Material::standard();
        let cube_material_res = MaterialResource::new_ok(
            Uuid::new_v4(),
            ResourceKind::Embedded,
            cube_material,
        );
        MeshBuilder::new(BaseBuilder::new())
            .with_surfaces(vec![
                SurfaceBuilder::new(SurfaceResource::new_ok(
                    Uuid::new_v4(),
                    ResourceKind::Embedded,
                    cube_data,
                ))
                .with_material(cube_material_res)
                .build(),
            ])
            .build(&mut scene.graph);

        // --- Chunk Mesh ---
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let mesh = greedy_mesh(&chunk);

        let vertices: Vec<StaticVertex> = mesh
            .vertices
            .iter()
            .map(|v| StaticVertex {
                position: Vector3::new(v.position[0], v.position[1], v.position[2]),
                normal: Vector3::new(0.0, 1.0, 0.0),
                tex_coord: Vector2::new(0.0, 0.0),
                tangent: Vector4::new(0.0, 0.0, 0.0, 0.0),
            })
            .collect();

        let vertex_buffer = VertexBuffer::new(vertices.len(), vertices).unwrap();
        let triangles: Vec<TriangleDefinition> = (0..mesh.vertices.len() / 3)
            .map(|i| TriangleDefinition([
                (i * 3) as u32,
                (i * 3 + 1) as u32,
                (i * 3 + 2) as u32,
            ]))
            .collect();
        let triangle_buffer = TriangleBuffer::new(triangles);
        let surface_data = SurfaceData::new(vertex_buffer, triangle_buffer);

        let material = Material::standard();
        let material_res = MaterialResource::new_ok(
            Uuid::new_v4(),
            ResourceKind::Embedded,
            material,
        );

        MeshBuilder::new(BaseBuilder::new())
            .with_surfaces(vec![
                SurfaceBuilder::new(SurfaceResource::new_ok(
                    Uuid::new_v4(),
                    ResourceKind::Embedded,
                    surface_data,
                ))
                .with_material(material_res)
                .build(),
            ])
            .build(&mut scene.graph);

        self.scene = context.scenes.add(scene);
        Ok(())
    }

    fn update(&mut self, context: &mut PluginContext) -> GameResult {
        let dt = context.dt;
        let input = context.input_state;
        let mouse = &input.mouse;

        // ---- 鼠标转向 ----
        let sensitivity = 0.005;
        self.yaw -= mouse.speed.x * sensitivity;
        self.pitch += mouse.speed.y * sensitivity;
        // 限制 pitch 防止翻转
        let max_pitch = 89.0f32.to_radians();
        self.pitch = self.pitch.clamp(-max_pitch, max_pitch);

        // ---- 先应用转向到 Camera，再读方向做移动 ----
        if let Ok(scene) = context.scenes.try_get_mut(self.scene) {
            self.update_camera_transform(&mut scene.graph);
        }

        // ---- WASD + Space/Ctrl 移动（地面模式）----
        let speed = 5.0 * dt;

        if let Ok(scene) = context.scenes.try_get(self.scene) {
            // 从 Camera 实际 rotation 提取 forward/right，确保和视角完全一致
            let forward = self.get_forward_xz(&scene.graph);
            let right = self.get_right_xz(&scene.graph);

            if input.is_key_down(KeyCode::KeyW) {
                self.position += forward * speed;
            }
            if input.is_key_down(KeyCode::KeyS) {
                self.position -= forward * speed;
            }
            if input.is_key_down(KeyCode::KeyA) {
                self.position -= right * speed;
            }
            if input.is_key_down(KeyCode::KeyD) {
                self.position += right * speed;
            }
        }

        if input.is_key_down(KeyCode::Space) {
            self.position.y += speed;
        }
        if input.is_key_down(KeyCode::ControlLeft) || input.is_key_down(KeyCode::ControlRight) {
            self.position.y -= speed;
        }

        // ---- 鼠标光标循环（移出边缘从对面进入）----
        let ctx = context.graphics_context.as_initialized_ref();
        let window = &ctx.window;
        let size = window.inner_size();
        let mouse_pos = &input.mouse.position;

        let w = size.width as f32;
        let h = size.height as f32;
        let mut new_x = mouse_pos.x;
        let mut new_y = mouse_pos.y;

        if new_x >= w { new_x -= w; }
        if new_x < 0.0 { new_x += w; }
        if new_y >= h { new_y -= h; }
        if new_y < 0.0 { new_y += h; }

        if (new_x - mouse_pos.x).abs() > 0.1 || (new_y - mouse_pos.y).abs() > 0.1 {
            let _ = window.set_cursor_position(PhysicalPosition::new(new_x as i32, new_y as i32));
        }

        Ok(())
    }

    fn on_os_event(
        &mut self,
        event: &Event<()>,
        #[allow(unused_variables)] _context: PluginContext,
    ) -> GameResult {
        // 窗口 resize 时更新渲染尺寸
        if let Event::WindowEvent {
            event: WindowEvent::Resized(size),
            ..
        } = event
        {
            println!("[vw-client] Window resized to {}x{}", size.width, size.height);
        }
        Ok(())
    }
}

// ------------------------------------------------------------------
// Main
// ------------------------------------------------------------------

fn main() {
    let event_loop = fyrox::event_loop::EventLoop::new().unwrap();
    let mut executor = fyrox::engine::executor::Executor::from_params(
        Some(event_loop),
        fyrox::engine::GraphicsContextParams {
            window_attributes: {
                let mut attrs = fyrox::window::WindowAttributes::default();
                attrs.title = "Voxel World — FPS Camera".to_string();
                attrs.resizable = true;
                attrs
            },
            vsync: true,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
    );
    executor.add_plugin(VoxelPlugin::default());
    executor.run();
}
