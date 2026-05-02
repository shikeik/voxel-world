//! vw-game — 共享游戏逻辑（PC + Web 共用）。
//!
//! 包含 VoxelPlugin：FPS 相机、测试方块、Chunk Mesh、HUD、光标锁定。

use fyrox::{
    core::{
        algebra::{UnitQuaternion, Vector2, Vector3},
        color::Color,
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
use fyrox_impl::scene::mesh::surface::{SurfaceBuilder, SurfaceResource};
use fyrox_resource::untyped::ResourceKind;

use vw_core::Chunk;
use vw_mesh::greedy_mesh;
use vw_render_fyrox::mesh_to_surface_data;

#[cfg(not(target_arch = "wasm32"))]
use winit::dpi::PhysicalPosition;

// UI imports
use fyrox_ui::{
    brush::Brush,
    border::BorderBuilder,
    text::{TextBuilder, TextMessage},
    widget::WidgetBuilder,
    UiNode, UserInterface,
};

// ------------------------------------------------------------------
// Plugin
// ------------------------------------------------------------------

#[derive(Visit, Reflect, Debug)]
#[reflect(non_cloneable)]
pub struct VoxelPlugin {
    scene: Handle<Scene>,
    camera: Handle<Node>,
    yaw: f32,
    pitch: f32,
    position: Vector3<f32>,
    // HUD
    hud_text: Handle<UiNode>,
    hud_initialized: bool,
    // Cursor lock
    cursor_locked: bool,
    cursor_lock_initialized: bool,
    // FPS
    fps_frames: u32,
    fps_timer: f32,
    fps_display: f32,
}

impl Default for VoxelPlugin {
    fn default() -> Self {
        Self {
            scene: Handle::NONE,
            camera: Handle::NONE,
            yaw: 0.0,
            pitch: 0.0,
            position: Vector3::new(0.0, 0.0, 0.0),
            hud_text: Handle::NONE,
            hud_initialized: false,
            cursor_locked: true,
            cursor_lock_initialized: false,
            fps_frames: 0,
            fps_timer: 0.0,
            fps_display: 0.0,
        }
    }
}

impl VoxelPlugin {
    fn get_forward_xz(&self, graph: &Graph) -> Vector3<f32> {
        let rotation = graph.global_rotation(self.camera);
        let world_forward = rotation * Vector3::new(0.0, 0.0, 1.0);
        Vector3::new(world_forward.x, 0.0, world_forward.z).normalize()
    }

    fn get_right_xz(&self, graph: &Graph) -> Vector3<f32> {
        let rotation = graph.global_rotation(self.camera);
        let world_right = rotation * Vector3::new(-1.0, 0.0, 0.0);
        Vector3::new(world_right.x, 0.0, world_right.z).normalize()
    }

    fn update_camera_transform(&self, graph: &mut Graph) {
        graph.set_global_position(self.camera, self.position);
        let yaw_q = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), self.yaw);
        let pitch_q = UnitQuaternion::from_axis_angle(&Vector3::x_axis(), self.pitch);
        graph.set_global_rotation(self.camera, yaw_q * pitch_q);
    }

    /// 计算从 `pos` 看向 `target` 所需的 yaw 和 pitch（弧度）。
    /// yaw: Y轴旋转，0 表示看向 +Z，正值逆时针。
    /// pitch: X轴旋转，0 表示水平，正值向上看。
    fn look_at(pos: Vector3<f32>, target: Vector3<f32>) -> (f32, f32) {
        let dx = target.x - pos.x;
        let dy = target.y - pos.y;
        let dz = target.z - pos.z;
        let yaw = dx.atan2(dz);
        let dist_xz = (dx * dx + dz * dz).sqrt();
        let pitch = (-dy).atan2(dist_xz);
        (yaw, pitch)
    }

    fn yaw_to_compass(&self) -> &'static str {
        let deg = self.yaw.to_degrees() % 360.0;
        let deg = if deg < 0.0 { deg + 360.0 } else { deg };
        match deg {
            0.0..=22.5 => "N",
            22.5..=67.5 => "NE",
            67.5..=112.5 => "E",
            112.5..=157.5 => "SE",
            157.5..=202.5 => "S",
            202.5..=247.5 => "SW",
            247.5..=292.5 => "W",
            292.5..=337.5 => "NW",
            _ => "N",
        }
    }

    fn toggle_cursor_lock(&mut self, ctx: &mut PluginContext) {
        self.cursor_locked = !self.cursor_locked;
        #[cfg(not(target_arch = "wasm32"))]
        {
            use winit::window::CursorGrabMode;
            let gfx = ctx.graphics_context.as_initialized_ref();
            let mode = if self.cursor_locked {
                CursorGrabMode::Locked
            } else {
                CursorGrabMode::None
            };
            let _ = gfx.window.set_cursor_grab(mode);
            gfx.window.set_cursor_visible(!self.cursor_locked);
        }
        fyrox::core::log::Log::info(format!(
            "[vw-game] Cursor {}",
            if self.cursor_locked { "LOCKED" } else { "UNLOCKED" }
        ));
    }
}

impl Plugin for VoxelPlugin {
    fn register(&self, _context: PluginRegistrationContext) -> GameResult {
        Ok(())
    }

    fn init(&mut self, _scene_path: Option<&str>, context: PluginContext) -> GameResult {
        fyrox::core::log::Log::info("[vw-game] init() start");
        let mut scene = Scene::new();

        let (w, h, d) = (2.0, 12.0, 2.0);
        // Camera — 参照 vox-sandbox 项目: (-2, 8, -2), 看向 (2, 8, 2)
        self.position = Vector3::new(-w, h, -d);
        let target = Vector3::new(w, h, d);
        let (yaw, pitch) = Self::look_at(self.position, target);
        self.yaw = yaw;
        self.pitch = pitch;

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

        // Light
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

        // Terrain chunks: 4x4 grid at cy=0
        const CHUNK_GRID: i32 = 4;
        for cz in 0..CHUNK_GRID {
            for cx in 0..CHUNK_GRID {
                let mut chunk = Chunk::new(cx, 0, cz);
                chunk.generate_terrain();
                let mesh = greedy_mesh(&chunk);
                if mesh.is_empty() {
                    continue;
                }
                let chunk_data = mesh_to_surface_data(&mesh);
                let mut chunk_material = Material::standard();
                use fyrox::core::ImmutableString;
                use fyrox::material::MaterialProperty;
                chunk_material.set_property(
                    ImmutableString::from("diffuseColor"),
                    MaterialProperty::Color(Color::from_rgba(120, 180, 80, 255)),
                );
                let chunk_material_res = MaterialResource::new_ok(
                    Uuid::new_v4(),
                    ResourceKind::Embedded,
                    chunk_material,
                );
                MeshBuilder::new(BaseBuilder::new().with_local_transform(
                    TransformBuilder::new()
                        .with_local_position(Vector3::new(
                            (cx * 16) as f32,
                            0.0,
                            (cz * 16) as f32,
                        ))
                        .build(),
                ))
                .with_surfaces(vec![
                    SurfaceBuilder::new(SurfaceResource::new_ok(
                        Uuid::new_v4(),
                        ResourceKind::Embedded,
                        chunk_data,
                    ))
                    .with_material(chunk_material_res)
                    .build(),
                ])
                .build(&mut scene.graph);
            }
        }

        self.scene = context.scenes.add(scene);

        // 创建 UI 容器 — 参考 ui demo
        fyrox::core::log::Log::info("[vw-game] init() adding UI container");
        context
            .user_interfaces
            .add(UserInterface::new(Vector2::repeat(100.0)));
        fyrox::core::log::Log::info("[vw-game] init() UI container added");

        Ok(())
    }

    fn on_graphics_context_initialized(
        &mut self,
        mut context: PluginContext,
    ) -> GameResult {
        fyrox::core::log::Log::info("[vw-game] on_graphics_context_initialized() start");
        // 图形上下文就绪后创建 HUD
        let ui = context.user_interfaces.first_mut();
        let root = ui.root();
        // HUD 容器：半透明黑色背景 + 白色文字
        let text_handle: Handle<fyrox_ui::text::Text> = TextBuilder::new(
            WidgetBuilder::new()
                .with_foreground(Brush::Solid(Color::WHITE).into()),
        )
        .with_text("HUD")
        .build(&mut ui.build_ctx());
        let hud_bg = BorderBuilder::new(
            WidgetBuilder::new()
                .with_desired_position(Vector2::new(10.0, 10.0))
                .with_child(text_handle.transmute::<fyrox_ui::text::Text>()),
        )
        .with_pad_by_corner_radius(false)
        .build(&mut ui.build_ctx());
        self.hud_text = text_handle.transmute();
        // 链接到根节点，否则不会被渲染
        ui.link_nodes(hud_bg, root, false);
        self.hud_initialized = true;
        fyrox::core::log::Log::info("[vw-game] HUD created and linked to root");

        // PC 光标锁定
        #[cfg(not(target_arch = "wasm32"))]
        {
            use winit::window::CursorGrabMode;
            if let fyrox::engine::GraphicsContext::Initialized(gfx) = context.graphics_context {
                let _ = gfx.window.set_cursor_grab(CursorGrabMode::Locked);
                gfx.window.set_cursor_visible(false);
                self.cursor_lock_initialized = true;
            }
        }

        Ok(())
    }

    fn update(&mut self, context: &mut PluginContext) -> GameResult {
        if !self.hud_initialized {
            fyrox::core::log::Log::info("[vw-game] update() HUD not initialized yet");
        }
        let dt = context.dt;
        let input = context.input_state;
        let mouse = &input.mouse;

        // ---- FPS ----
        self.fps_frames += 1;
        self.fps_timer += dt;
        if self.fps_timer >= 0.5 {
            self.fps_display = self.fps_frames as f32 / self.fps_timer;
            self.fps_frames = 0;
            self.fps_timer = 0.0;
        }

        // ---- Cursor lock toggle (comma key) ----
        if input.is_key_pressed(KeyCode::Comma) {
            self.toggle_cursor_lock(context);
        }

        // ---- Mouse look (only when locked) ----
        if self.cursor_locked {
            let sensitivity = 0.005;
            self.yaw -= mouse.speed.x * sensitivity;
            self.pitch += mouse.speed.y * sensitivity;
            let max_pitch = 89.0f32.to_radians();
            self.pitch = self.pitch.clamp(-max_pitch, max_pitch);
        }

        // ---- Apply camera transform ----
        if let Ok(scene) = context.scenes.try_get_mut(self.scene) {
            self.update_camera_transform(&mut scene.graph);
        }

        // ---- WASD move ----
        let speed = 5.0 * dt;
        if let Ok(scene) = context.scenes.try_get(self.scene) {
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

        // ---- Update HUD ----
        if self.hud_initialized {
            let hud = format!(
                "FPS: {:.0}\nPos: [{:.1}, {:.1}, {:.1}]\nPitch: {:.1}°  Yaw: {:.1}°  {}",
                self.fps_display,
                self.position.x,
                self.position.y,
                self.position.z,
                self.pitch.to_degrees(),
                self.yaw.to_degrees(),
                self.yaw_to_compass(),
            );
            let ui = context.user_interfaces.first_mut();
            ui.send(self.hud_text, TextMessage::Text(hud));
        }

        // ---- PC cursor wrap (fallback when not locked) ----
        #[cfg(not(target_arch = "wasm32"))]
        if !self.cursor_locked {
            let gfx = context.graphics_context.as_initialized_ref();
            let window = &gfx.window;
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
        }

        Ok(())
    }

    fn on_os_event(&mut self, event: &Event<()>, _context: PluginContext) -> GameResult {
        if let Event::WindowEvent {
            event: WindowEvent::Resized(size),
            ..
        } = event
        {
            fyrox::core::log::Log::info(format!(
                "[vw-client] Window resized to {}x{}",
                size.width, size.height
            ));
        }
        Ok(())
    }
}
