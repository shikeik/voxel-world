//! vw-game — 共享游戏逻辑（PC + Web 共用）。
//!
//! 包含 VoxelPlugin：FPS 相机、测试方块、Chunk Mesh、HUD、光标锁定、帧率控制。

use fyrox::{
    core::{
        algebra::{UnitQuaternion, Vector2, Vector3},
        color::Color,
        pool::Handle,
        reflect::prelude::*,
        uuid::Uuid,
        visitor::prelude::*,
    },
    engine::GraphicsContext,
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
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};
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
// Frame Rate Configuration
// ------------------------------------------------------------------

/// 帧率控制模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Visit)]
pub enum FrameRateMode {
    /// 无限制，让引擎跑多快是多快。
    Unlimited,
    /// 固定目标帧率（如 30、60、120）。
    Fixed(u32),
}

impl Default for FrameRateMode {
    fn default() -> Self {
        FrameRateMode::Unlimited
    }
}

/// 画质预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Reflect, Visit)]
pub enum QualityPreset {
    /// 全部关闭，最锐利、最高帧率。
    Performance,
    /// 平衡：关闭模糊类效果，保留阴影。
    Balanced,
    /// 全开。
    Quality,
}

impl Default for QualityPreset {
    fn default() -> Self {
        QualityPreset::Performance
    }
}

/// 帧率与画质综合配置，可在初始化时传入。
#[derive(Debug, Clone, Copy, PartialEq, Reflect, Visit)]
pub struct FrameRateConfig {
    /// 帧率模式，默认无限制。
    pub mode: FrameRateMode,
    /// 是否开启垂直同步（VSync）。
    /// 仅在初始化时生效，运行时切换需重新创建窗口。
    pub vsync: bool,
    /// Unlimited 模式下的逻辑帧率上限（默认 2000）。
    /// Fixed 模式将使用 Fixed 的值覆盖此字段。
    pub unlimited_rate: f32,
    /// 画质预设，决定后处理开关。
    pub quality: QualityPreset,
    /// 单独覆盖：是否开启 FXAA（抗锯齿，会让体素边变糊）。
    pub fxaa: bool,
    /// 单独覆盖：是否开启 Bloom（泛光）。
    pub bloom: bool,
    /// 单独覆盖：是否开启 HDR 管线。
    pub hdr: bool,
    /// 单独覆盖：是否开启 SSAO（环境光遮蔽，可能产生暗角模糊）。
    pub ssao: bool,
    /// 单独覆盖：是否开启 Light Scatter（体积光散射）。
    pub light_scatter: bool,
    /// 单独覆盖：是否开启 Parallax Mapping（视差映射）。
    pub parallax_mapping: bool,
    /// 单独覆盖：是否开启 Soft Shadows（PCF 柔化阴影）。
    pub soft_shadows: bool,
}

impl Default for FrameRateConfig {
    fn default() -> Self {
        Self {
            mode: FrameRateMode::Unlimited,
            vsync: false,
            unlimited_rate: 2000.0,
            quality: QualityPreset::Performance,
            fxaa: false,
            bloom: false,
            hdr: true,
            ssao: true,
            light_scatter: true,
            parallax_mapping: true,
            soft_shadows: true,
        }
    }
}

impl FrameRateConfig {
    /// 计算实际应使用的逻辑帧率（供 Executor::set_desired_update_rate 使用）。
    pub fn logic_rate(&self) -> f32 {
        match self.mode {
            FrameRateMode::Unlimited => self.unlimited_rate,
            FrameRateMode::Fixed(fps) => fps as f32,
        }
    }

    /// 常用预设：60 FPS + VSync 开启。
    pub fn vsync_60() -> Self {
        Self {
            mode: FrameRateMode::Fixed(60),
            vsync: true,
            ..Default::default()
        }
    }

    /// 常用预设：120 FPS，无 VSync。
    pub fn fixed_120() -> Self {
        Self {
            mode: FrameRateMode::Fixed(120),
            vsync: false,
            ..Default::default()
        }
    }

    /// 常用预设：30 FPS，无 VSync。
    pub fn fixed_30() -> Self {
        Self {
            mode: FrameRateMode::Fixed(30),
            vsync: false,
            ..Default::default()
        }
    }

    /// 按预设填充其余画质字段。
    pub fn apply_preset(&mut self) {
        match self.quality {
            QualityPreset::Performance => {
                self.fxaa = false;
                self.bloom = false;
                // 其余字段保持引擎默认，不动
            }
            QualityPreset::Balanced => {
                self.fxaa = false;
                self.bloom = false;
                self.ssao = false;
                self.light_scatter = false;
                self.parallax_mapping = false;
                // 其余字段保持引擎默认，不动
            }
            QualityPreset::Quality => {
                self.fxaa = true;
                self.bloom = true;
                self.hdr = true;
                self.ssao = true;
                self.light_scatter = true;
                self.parallax_mapping = true;
                self.soft_shadows = true;
            }
        }
    }
}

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
    // Frame rate limiting
    frame_rate_config: FrameRateConfig,
    frame_sleep_accumulator: f32,
}

impl VoxelPlugin {
    /// 使用自定义帧率配置创建插件。
    pub fn with_frame_rate_config(mut self, config: FrameRateConfig) -> Self {
        self.frame_rate_config = config;
        self
    }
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
            frame_rate_config: FrameRateConfig::default(),
            frame_sleep_accumulator: 0.0,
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

        // Phase 1: Generate all chunks
        let mut chunks: Vec<Vec<Chunk>> = Vec::with_capacity(CHUNK_GRID as usize);
        for cz in 0..CHUNK_GRID {
            let mut row = Vec::with_capacity(CHUNK_GRID as usize);
            for cx in 0..CHUNK_GRID {
                let mut chunk = Chunk::new(cx, 0, cz);
                chunk.generate_terrain();
                row.push(chunk);
            }
            chunks.push(row);
        }

        // Phase 2: Mesh each chunk with its neighbors
        for cz in 0..CHUNK_GRID {
            for cx in 0..CHUNK_GRID {
                let chunk = &chunks[cz as usize][cx as usize];

                // Look up neighbors (North=+Z, South=-Z, East=+X, West=-X, Up=+Y, Down=-Y)
                let neighbors: Neighbors<'_> = [
                    // North (+Z)
                    if cz + 1 < CHUNK_GRID {
                        Some(&chunks[(cz + 1) as usize][cx as usize])
                    } else {
                        None
                    },
                    // South (-Z)
                    if cz > 0 {
                        Some(&chunks[(cz - 1) as usize][cx as usize])
                    } else {
                        None
                    },
                    // East (+X)
                    if cx + 1 < CHUNK_GRID {
                        Some(&chunks[cz as usize][(cx + 1) as usize])
                    } else {
                        None
                    },
                    // West (-X)
                    if cx > 0 {
                        Some(&chunks[cz as usize][(cx - 1) as usize])
                    } else {
                        None
                    },
                    // Up (+Y) — none at cy=0 top layer for now
                    None,
                    // Down (-Y) — none below cy=0 for now
                    None,
                ];

                let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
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

        // 只修改明确导致模糊的开关（FXAA / Bloom），其余保持引擎默认。
        // 注意：Fyrox 1.0.1 的 set_quality_settings 在关闭某些后处理组合时
        // 可能触发纯色渲染 bug，因此不要批量关闭 SSAO/Scatter 等。
        if let GraphicsContext::Initialized(ref mut gfx) = context.graphics_context {
            let mut settings = gfx.renderer.get_quality_settings();
            let cfg = &self.frame_rate_config;

            settings.fxaa = cfg.fxaa;
            settings.hdr_settings.bloom_settings.use_bloom = cfg.bloom;

            fyrox::core::log::Log::verify(gfx.renderer.set_quality_settings(&settings));
            fyrox::core::log::Log::info(format!(
                "[vw-game] Quality applied | FXAA:{} Bloom:{} (其余保持引擎默认)",
                cfg.fxaa, cfg.bloom,
            ));
        }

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

        // ---- Frame rate limiting (Fixed mode) ----
        #[cfg(not(target_arch = "wasm32"))]
        if let FrameRateMode::Fixed(target_fps) = self.frame_rate_config.mode {
            let target_dt = 1.0 / target_fps as f32;
            let sleep_needed = target_dt - dt;
            if sleep_needed > 0.0 {
                self.frame_sleep_accumulator += sleep_needed;
                // 累积超过 1ms 才 sleep，避免过于频繁的短 sleep
                if self.frame_sleep_accumulator >= 0.001 {
                    let sleep_secs = self.frame_sleep_accumulator;
                    std::thread::sleep(std::time::Duration::from_secs_f32(sleep_secs));
                    self.frame_sleep_accumulator = 0.0;
                }
            }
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
            let fps_mode_str = match self.frame_rate_config.mode {
                FrameRateMode::Unlimited => "Unlimited".to_string(),
                FrameRateMode::Fixed(fps) => format!("{} FPS", fps),
            };
            let vsync_str = if self.frame_rate_config.vsync { "VSync ON" } else { "VSync OFF" };
            let real_fps = if let GraphicsContext::Initialized(ref gfx) = context.graphics_context {
                gfx.renderer.get_statistics().frames_per_second
            } else {
                self.fps_display as usize
            };
            let quality_str = format!(
                "Q:{} FXAA:{} Bloom:{} HDR:{} SSAO:{} Scatter:{} Parallax:{} SoftShadows:{}",
                match self.frame_rate_config.quality {
                    QualityPreset::Performance => "Perf",
                    QualityPreset::Balanced => "Bal",
                    QualityPreset::Quality => "Qual",
                },
                self.frame_rate_config.fxaa,
                self.frame_rate_config.bloom,
                self.frame_rate_config.hdr,
                self.frame_rate_config.ssao,
                self.frame_rate_config.light_scatter,
                self.frame_rate_config.parallax_mapping,
                self.frame_rate_config.soft_shadows,
            );
            let hud = format!(
                "FPS: {} (Real) / {:.0} (Logic)\nMode: {} | {}\n{}\nPos: [{:.1}, {:.1}, {:.1}]\nPitch: {:.1}°  Yaw: {:.1}°  {}",
                real_fps,
                self.fps_display,
                fps_mode_str,
                vsync_str,
                quality_str,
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
