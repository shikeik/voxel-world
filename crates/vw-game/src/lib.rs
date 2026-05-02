//! vw-game — 游戏逻辑层（引擎无关）。
//!
//! 负责：世界生成、相机控制、输入响应、帧率限制。
//! 不依赖任何渲染引擎。

use std::collections::HashSet;
use vw_core::{Chunk, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};
use vw_render_api::{mesh_to_data, Camera, MeshData, Transform};

// ------------------------------------------------------------------
// Frame Rate & Quality Configuration
// ------------------------------------------------------------------

/// 帧率控制模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameRateMode {
    Unlimited,
    Fixed(u32),
}

impl Default for FrameRateMode {
    fn default() -> Self {
        FrameRateMode::Unlimited
    }
}

/// 画质预设。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityPreset {
    Performance,
    Balanced,
    Quality,
}

impl Default for QualityPreset {
    fn default() -> Self {
        QualityPreset::Performance
    }
}

/// 帧率与画质综合配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameRateConfig {
    pub mode: FrameRateMode,
    pub vsync: bool,
    pub unlimited_rate: f32,
    pub quality: QualityPreset,
    pub fxaa: bool,
    pub bloom: bool,
    pub hdr: bool,
    pub ssao: bool,
    pub light_scatter: bool,
    pub parallax_mapping: bool,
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
    pub fn logic_rate(&self) -> f32 {
        match self.mode {
            FrameRateMode::Unlimited => self.unlimited_rate,
            FrameRateMode::Fixed(fps) => fps as f32,
        }
    }

    pub fn vsync_60() -> Self {
        Self {
            mode: FrameRateMode::Fixed(60),
            vsync: true,
            ..Default::default()
        }
    }

    pub fn fixed_120() -> Self {
        Self {
            mode: FrameRateMode::Fixed(120),
            vsync: false,
            ..Default::default()
        }
    }

    pub fn fixed_30() -> Self {
        Self {
            mode: FrameRateMode::Fixed(30),
            vsync: false,
            ..Default::default()
        }
    }

    pub fn apply_preset(&mut self) {
        match self.quality {
            QualityPreset::Performance => {
                self.fxaa = false;
                self.bloom = false;
            }
            QualityPreset::Balanced => {
                self.fxaa = false;
                self.bloom = false;
                self.ssao = false;
                self.light_scatter = false;
                self.parallax_mapping = false;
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
// Input
// ------------------------------------------------------------------

/// 简化的键码枚举（由前端映射后传入）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    W,
    A,
    S,
    D,
    Space,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    Comma,
    Escape,
}

/// 每帧输入状态。
#[derive(Debug, Default, Clone)]
pub struct InputState {
    pub keys_down: HashSet<KeyCode>,
    pub keys_pressed: HashSet<KeyCode>,
    pub mouse_delta: [f32; 2],
}

impl InputState {
    pub fn is_key_down(&self, key: KeyCode) -> bool {
        self.keys_down.contains(&key)
    }

    pub fn is_key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }

    pub fn clear_frame(&mut self) {
        self.keys_pressed.clear();
        self.mouse_delta = [0.0, 0.0];
    }
}

// ------------------------------------------------------------------
// Game State
// ------------------------------------------------------------------

/// Chunk 世界状态（含预生成的 mesh）。
pub struct ChunkState {
    pub chunk: Chunk,
    pub mesh_data: MeshData,
    pub transform: Transform,
    /// 渲染句柄，由前端填充。
    pub render_handle: u64,
}

/// 游戏主状态。
pub struct GameState {
    pub chunks: Vec<ChunkState>,
    pub camera: Camera,
    pub frame_rate_config: FrameRateConfig,
    pub frame_sleep_accumulator: f32,
    pub fps_display: f32,
    pub cursor_locked: bool,

    yaw: f32,
    pitch: f32,
    position: [f32; 3],
    fps_frames: u32,
    fps_timer: f32,
}

impl GameState {
    pub fn new(frame_rate_config: FrameRateConfig) -> Self {
        // ---- Generate 4x8x4 chunks (world height ~128 blocks) ----
        const CHUNK_GRID_X: i32 = 4;
        const CHUNK_GRID_Y: i32 = 8;
        const CHUNK_GRID_Z: i32 = 4;

        let mut chunk_grid: Vec<Vec<Vec<Chunk>>> =
            Vec::with_capacity(CHUNK_GRID_Y as usize);
        for cy in 0..CHUNK_GRID_Y {
            let mut z_layer = Vec::with_capacity(CHUNK_GRID_Z as usize);
            for cz in 0..CHUNK_GRID_Z {
                let mut row = Vec::with_capacity(CHUNK_GRID_X as usize);
                for cx in 0..CHUNK_GRID_X {
                    let mut chunk = Chunk::new(cx, cy, cz);
                    chunk.generate_terrain();
                    row.push(chunk);
                }
                z_layer.push(row);
            }
            chunk_grid.push(z_layer);
        }

        let total_chunks = (CHUNK_GRID_X * CHUNK_GRID_Y * CHUNK_GRID_Z) as usize;
        let mut chunks = Vec::with_capacity(total_chunks);
        for cy in 0..CHUNK_GRID_Y {
            for cz in 0..CHUNK_GRID_Z {
                for cx in 0..CHUNK_GRID_X {
                    let chunk = &chunk_grid[cy as usize][cz as usize][cx as usize];
                    let neighbors: Neighbors<'_> = [
                        // North (+Z)
                        if cz + 1 < CHUNK_GRID_Z {
                            Some(&chunk_grid[cy as usize][(cz + 1) as usize][cx as usize])
                        } else {
                            None
                        },
                        // South (-Z)
                        if cz > 0 {
                            Some(&chunk_grid[cy as usize][(cz - 1) as usize][cx as usize])
                        } else {
                            None
                        },
                        // East (+X)
                        if cx + 1 < CHUNK_GRID_X {
                            Some(&chunk_grid[cy as usize][cz as usize][(cx + 1) as usize])
                        } else {
                            None
                        },
                        // West (-X)
                        if cx > 0 {
                            Some(&chunk_grid[cy as usize][cz as usize][(cx - 1) as usize])
                        } else {
                            None
                        },
                        // Up (+Y)
                        if cy + 1 < CHUNK_GRID_Y {
                            Some(&chunk_grid[(cy + 1) as usize][cz as usize][cx as usize])
                        } else {
                            None
                        },
                        // Down (-Y)
                        if cy > 0 {
                            Some(&chunk_grid[(cy - 1) as usize][cz as usize][cx as usize])
                        } else {
                            None
                        },
                    ];

                    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
                    let mesh_data = mesh_to_data(&mesh);
                    let transform = Transform {
                        position: [
                            (cx * CHUNK_SIZE as i32) as f32,
                            (cy * CHUNK_SIZE as i32) as f32,
                            (cz * CHUNK_SIZE as i32) as f32,
                        ],
                        ..Default::default()
                    };

                    chunks.push(ChunkState {
                        chunk: chunk.clone(),
                        mesh_data,
                        transform,
                        render_handle: 0,
                    });
                }
            }
        }

        // ---- Camera initial pose (centre of world, above terrain) ----
        let position = [32.0, 92.0, 32.0];
        let yaw = 45.0_f32.to_radians();
        let pitch = 10.0_f32.to_radians();
        let forward = forward_from_yaw_pitch(yaw, pitch);

        let camera = Camera {
            position,
            forward,
            up: [0.0, 1.0, 0.0],
            fov: 75.0_f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        };

        Self {
            chunks,
            camera,
            frame_rate_config,
            frame_sleep_accumulator: 0.0,
            fps_display: 0.0,
            cursor_locked: true,
            yaw,
            pitch,
            position,
            fps_frames: 0,
            fps_timer: 0.0,
        }
    }

    pub fn update(&mut self, dt: f32, input: &InputState) {
        // ---- FPS counter ----
        self.fps_frames += 1;
        self.fps_timer += dt;
        if self.fps_timer >= 0.5 {
            self.fps_display = self.fps_frames as f32 / self.fps_timer;
            self.fps_frames = 0;
            self.fps_timer = 0.0;
        }

        // ---- Cursor lock toggle ----
        if input.is_key_pressed(KeyCode::Comma) {
            self.cursor_locked = !self.cursor_locked;
        }

        // ---- Mouse look ----
        if self.cursor_locked {
            let sensitivity = 0.005;
            self.yaw -= input.mouse_delta[0] * sensitivity;
            self.pitch += input.mouse_delta[1] * sensitivity;
            let max_pitch = 89.0_f32.to_radians();
            self.pitch = self.pitch.clamp(-max_pitch, max_pitch);
        }

        let forward = forward_from_yaw_pitch(self.yaw, self.pitch);
        let right = right_vector_xz(forward);

        // ---- WASD move (with Shift sprint) ----
        let mut speed = 5.0 * dt;
        if input.is_key_down(KeyCode::ShiftLeft) || input.is_key_down(KeyCode::ShiftRight) {
            speed *= 2.5;
        }
        if input.is_key_down(KeyCode::W) {
            self.position[0] += forward[0] * speed;
            self.position[2] += forward[2] * speed;
        }
        if input.is_key_down(KeyCode::S) {
            self.position[0] -= forward[0] * speed;
            self.position[2] -= forward[2] * speed;
        }
        if input.is_key_down(KeyCode::A) {
            self.position[0] -= right[0] * speed;
            self.position[2] -= right[2] * speed;
        }
        if input.is_key_down(KeyCode::D) {
            self.position[0] += right[0] * speed;
            self.position[2] += right[2] * speed;
        }
        if input.is_key_down(KeyCode::Space) {
            self.position[1] += speed;
        }
        if input.is_key_down(KeyCode::ControlLeft) || input.is_key_down(KeyCode::ControlRight) {
            self.position[1] -= speed;
        }

        // ---- Update camera ----
        self.camera.position = self.position;
        self.camera.forward = forward;
    }

    /// 格式化的 HUD 文本。
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    pub fn hud_text(&self, real_fps: usize) -> String {
        let mode_str = match self.frame_rate_config.mode {
            FrameRateMode::Unlimited => "Unlimited".to_string(),
            FrameRateMode::Fixed(fps) => format!("{} FPS", fps),
        };
        let vsync_str = if self.frame_rate_config.vsync {
            "VSync ON"
        } else {
            "VSync OFF"
        };
        let q = self.frame_rate_config.quality;
        format!(
            "FPS: {} (Real) / {:.0} (Logic)\nMode: {} | {}\nQ:{:?} FXAA:{} Bloom:{} HDR:{}\nPos: [{:.1}, {:.1}, {:.1}]\nPitch: {:.1}°  Yaw: {:.1}°  {}",
            real_fps,
            self.fps_display,
            mode_str,
            vsync_str,
            q,
            self.frame_rate_config.fxaa,
            self.frame_rate_config.bloom,
            self.frame_rate_config.hdr,
            self.position[0],
            self.position[1],
            self.position[2],
            self.pitch.to_degrees(),
            self.yaw.to_degrees(),
            yaw_to_compass(self.yaw),
        )
    }
}

// ------------------------------------------------------------------
// Helpers
// ------------------------------------------------------------------

fn forward_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 3] {
    let cos_pitch = pitch.cos();
    [yaw.sin() * cos_pitch, -pitch.sin(), yaw.cos() * cos_pitch]
}

fn right_vector_xz(forward: [f32; 3]) -> [f32; 3] {
    // 与 Fyrox 保持一致: rotation * (-1, 0, 0)
    let right = [-forward[2], 0.0, forward[0]];
    let len = (right[0] * right[0] + right[2] * right[2]).sqrt();
    if len > 0.001 {
        [right[0] / len, 0.0, right[2] / len]
    } else {
        [1.0, 0.0, 0.0]
    }
}

fn yaw_to_compass(yaw: f32) -> &'static str {
    let deg = yaw.to_degrees() % 360.0;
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
