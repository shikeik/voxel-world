//! vw-game — 游戏逻辑层（引擎无关）。
//!
//! 负责：世界生成、相机控制、输入响应、帧率限制。
//! 不依赖任何渲染引擎。

use std::collections::HashSet;
use vw_core::{Chunk, WorldType, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};
use vw_render_api::{mesh_to_data, Camera, MeshData, Transform};

pub mod camera;
use crate::camera::{CameraController, yaw_to_compass};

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

/// 游戏统一配置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GameConfig {
    /// 帧率限制模式（无限制 / 固定 FPS）
    pub mode: FrameRateMode,
    /// 是否开启垂直同步
    pub vsync: bool,
    /// 无限制模式下的目标帧率上限（仅影响逻辑步长计算）
    pub unlimited_rate: f32,
    /// 画质预设档位
    pub quality: QualityPreset,
    /// 快速近似抗锯齿（FXAA）
    pub fxaa: bool,
    /// 泛光（Bloom）后处理效果
    pub bloom: bool,
    /// 高动态范围渲染（HDR）
    pub hdr: bool,
    /// 屏幕空间环境光遮蔽（SSAO）
    pub ssao: bool,
    /// 光线散射 / 体积光效果
    pub light_scatter: bool,
    /// 视差贴图（增强表面凹凸感）
    pub parallax_mapping: bool,
    /// 软阴影（PCF 过滤）
    pub soft_shadows: bool,
    /// 桌面端鼠标视角灵敏度
    pub mouse_sensitivity: f32,
    /// Android 端触摸滑动视角灵敏度（乘数）
    pub touch_look_sensitivity: f32,
    /// 雾效起始距离（单位：blocks）
    pub fog_near: f32,
    /// 雾效完全覆盖距离（单位：blocks）
    pub fog_far: f32,
    /// 世界 X 方向区块数
    pub world_cx: i32,
    /// 世界 Z 方向区块数
    pub world_cz: i32,
    /// 世界高度（体素数）
    pub world_height_blocks: i32,
    /// 地形生成最大高度（单位：blocks）
    pub max_terrain_height: i32,
    /// 基础移动速度（单位：blocks/s）
    pub move_speed: f32,
}

impl Default for GameConfig {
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
            mouse_sensitivity: 0.005,
            touch_look_sensitivity: 1.6,
            fog_near: 30.0,
            fog_far: 150.0,
            world_cx: 4,
            world_cz: 4,
            world_height_blocks: 128,
            max_terrain_height: 96,
            move_speed: 8.0,
        }
    }
}

impl GameConfig {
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
    G,
}

/// 每帧输入状态。
#[derive(Debug, Default, Clone)]
pub struct InputState {
    pub keys_down: HashSet<KeyCode>,
    pub keys_pressed: HashSet<KeyCode>,
    pub mouse_delta: [f32; 2],
    /// 水平移动向量（游戏坐标系，已归一化）。
    /// x+: 右, x-: 左
    /// y+: 前, y-: 后
    pub move_vec: glam::Vec2,
    /// 垂直移动：+1=上升, -1=下降, 0=静止
    pub vertical: f32,
    /// 是否冲刺
    pub sprint: bool,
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
        self.mouse_delta = [0.0; 2];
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

/// 增量地形生成状态。
pub struct RegenState {
    chunk_grid: Vec<Vec<Vec<Chunk>>>,
    next_cy: i32,
    next_cz: i32,
    next_cx: i32,
}

/// 游戏主状态。
pub struct GameState {
    pub chunks: Vec<ChunkState>,
    pub camera_controller: CameraController,
    pub config: GameConfig,
    pub frame_sleep_accumulator: f32,
    pub fps_display: f32,
    pub cursor_locked: bool,
    /// DDA 射线命中方块（世界坐标），None 表示未命中。
    pub focus_block: Option<[i32; 3]>,
    /// 游戏内时间 0.0~24.0（小时）。
    pub time_of_day: f32,
    pub world_type: WorldType,

    fps_frames: u32,
    fps_timer: f32,

    /// 增量地形生成状态（None 表示没有在生成）。
    pub regen_state: Option<RegenState>,
}

impl GameState {
    pub fn new(config: GameConfig) -> Self {
        let world_type = WorldType::Flat;
        let chunks = Self::generate_chunks(world_type, &config);

        let camera_controller = CameraController::new([-2.0, 12.0, -2.0], [2.0, 12.0, 2.0]);

        Self {
            chunks,
            camera_controller,
            config,
            frame_sleep_accumulator: 0.0,
            fps_display: 0.0,
            cursor_locked: false,
            focus_block: None,
            time_of_day: 8.0,
            world_type,
            fps_frames: 0,
            fps_timer: 0.0,
            regen_state: None,
        }
    }

    fn generate_chunks(world_type: WorldType, config: &GameConfig) -> Vec<ChunkState> {
        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;

        let chunk_grid = build_chunk_grid(
            world_cx, world_cy, world_cz,
            world_type, config.max_terrain_height, config.world_height_blocks,
        );

        let total_chunks = (world_cx * world_cy * world_cz) as usize;
        let mut chunks = Vec::with_capacity(total_chunks);
        for cy in 0..world_cy {
            for cz in 0..world_cz {
                for cx in 0..world_cx {
                    let chunk = &chunk_grid[cy as usize][cz as usize][cx as usize];
                    let neighbors = build_neighbors(
                        &chunk_grid, cx, cy, cz, world_cx, world_cy, world_cz,
                    );
                    chunks.push(mesh_chunk_state(chunk, neighbors, cx, cy, cz));
                }
            }
        }

        chunks
    }

    /// 开始增量地形生成。立即生成地形数据（不耗时），meshing 分帧执行。
    pub fn start_regenerate(&mut self, world_type: WorldType) {
        let world_cx = self.config.world_cx;
        let world_cz = self.config.world_cz;
        let world_cy = self.config.world_height_blocks / CHUNK_SIZE as i32;

        self.world_type = world_type;
        let chunk_grid = build_chunk_grid(
            world_cx, world_cy, world_cz,
            world_type, self.config.max_terrain_height, self.config.world_height_blocks,
        );

        self.chunks.clear();
        self.regen_state = Some(RegenState {
            chunk_grid,
            next_cy: 0,
            next_cz: 0,
            next_cx: 0,
        });
    }

    /// 增量生成一批 chunks 的 mesh。返回 `(已完成的数量, 总数量)`。
    /// 当返回 `done == total` 时，生成完成。
    pub fn regenerate_step(&mut self, batch_size: usize) -> (usize, usize) {
        let world_cx = self.config.world_cx;
        let world_cz = self.config.world_cz;
        let world_cy = self.config.world_height_blocks / CHUNK_SIZE as i32;

        let Some(state) = &mut self.regen_state else {
            return (self.chunks.len(), self.chunks.len());
        };

        let total = (world_cx * world_cy * world_cz) as usize;
        let mut processed = 0;

        while processed < batch_size {
            let cy = state.next_cy;
            let cz = state.next_cz;
            let cx = state.next_cx;

            if cy >= world_cy {
                // 全部完成
                self.regen_state = None;
                return (total, total);
            }

            let chunk = &state.chunk_grid[cy as usize][cz as usize][cx as usize];
            let neighbors = build_neighbors(
                &state.chunk_grid, cx, cy, cz, world_cx, world_cy, world_cz,
            );
            self.chunks.push(mesh_chunk_state(chunk, neighbors, cx, cy, cz));

            processed += 1;

            // 推进索引
            state.next_cx += 1;
            if state.next_cx >= world_cx {
                state.next_cx = 0;
                state.next_cz += 1;
                if state.next_cz >= world_cz {
                    state.next_cz = 0;
                    state.next_cy += 1;
                }
            }
        }

        (self.chunks.len(), total)
    }

    /// 是否正在增量生成地形。
    pub fn is_regenerating(&self) -> bool {
        self.regen_state.is_some()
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
            log::info!("[逗号] 光标切换: {}", if self.cursor_locked { "锁定" } else { "解锁" });
        }

        // ---- Camera update ----
        self.camera_controller.update(
            dt,
            input,
            self.cursor_locked,
            self.config.move_speed,
            self.config.mouse_sensitivity,
        );

        // ---- DDA raycast for focus block ----
        self.focus_block = self.camera_controller.raycast_focus(&self.chunks, 6.0);

        // ---- Day/night cycle ----
        // 1 second real time = 0.5 hour game time (48s per full day)
        self.time_of_day += dt * 0.5;
        if self.time_of_day >= 24.0 {
            self.time_of_day -= 24.0;
        }
    }

    /// 当前太阳方向（用于阴影和光照）。
    pub fn sun_direction(&self) -> [f32; 3] {
        // Angle: 6:00 = east (0 rad), 12:00 = overhead (pi/2), 18:00 = west (pi), 24:00 = below (3pi/2)
        let angle = ((self.time_of_day - 6.0) / 24.0) * std::f32::consts::TAU;
        let dx = angle.cos();
        let dy = -angle.sin();
        [dx, dy, 0.2]
    }

    /// 格式化的 HUD 文本。
    pub fn yaw(&self) -> f32 {
        self.camera_controller.yaw()
    }

    pub fn pitch(&self) -> f32 {
        self.camera_controller.pitch()
    }

    pub fn camera(&self) -> &Camera {
        &self.camera_controller.camera
    }

    pub fn hud_text(&self, real_fps: usize) -> String {
        let mode_str = match self.config.mode {
            FrameRateMode::Unlimited => "Unlimited".to_string(),
            FrameRateMode::Fixed(fps) => format!("{} FPS", fps),
        };
        let vsync_str = if self.config.vsync {
            "VSync ON"
        } else {
            "VSync OFF"
        };
        let q = self.config.quality;
        let pos = self.camera_controller.position();
        format!(
            "FPS: {} (Real) / {:.0} (Logic)\nMode: {} | {}\nQ:{:?} FXAA:{} Bloom:{} HDR:{}\nPos: [{:.1}, {:.1}, {:.1}]\nPitch: {:.1}°  Yaw: {:.1}°  {}",
            real_fps,
            self.fps_display,
            mode_str,
            vsync_str,
            q,
            self.config.fxaa,
            self.config.bloom,
            self.config.hdr,
            pos[0],
            pos[1],
            pos[2],
            self.camera_controller.pitch().to_degrees(),
            self.camera_controller.yaw().to_degrees(),
            yaw_to_compass(self.camera_controller.yaw()),
        )
    }
}

// ------------------------------------------------------------------
// Chunk generation helpers
// ------------------------------------------------------------------

fn build_chunk_grid(
    world_cx: i32,
    world_cy: i32,
    world_cz: i32,
    world_type: WorldType,
    max_terrain_height: i32,
    world_height_blocks: i32,
) -> Vec<Vec<Vec<Chunk>>> {
    let mut chunk_grid = Vec::with_capacity(world_cy as usize);
    for cy in 0..world_cy {
        let mut z_layer = Vec::with_capacity(world_cz as usize);
        for cz in 0..world_cz {
            let mut row = Vec::with_capacity(world_cx as usize);
            for cx in 0..world_cx {
                let mut chunk = Chunk::new(cx, cy, cz);
                chunk.generate_terrain(world_type, max_terrain_height, world_height_blocks);
                row.push(chunk);
            }
            z_layer.push(row);
        }
        chunk_grid.push(z_layer);
    }
    chunk_grid
}

fn build_neighbors<'a>(
    grid: &'a [Vec<Vec<Chunk>>],
    cx: i32,
    cy: i32,
    cz: i32,
    world_cx: i32,
    world_cy: i32,
    world_cz: i32,
) -> Neighbors<'a> {
    [
        if cz + 1 < world_cz { Some(&grid[cy as usize][(cz + 1) as usize][cx as usize]) } else { None },
        if cz > 0 { Some(&grid[cy as usize][(cz - 1) as usize][cx as usize]) } else { None },
        if cx + 1 < world_cx { Some(&grid[cy as usize][cz as usize][(cx + 1) as usize]) } else { None },
        if cx > 0 { Some(&grid[cy as usize][cz as usize][(cx - 1) as usize]) } else { None },
        if cy + 1 < world_cy { Some(&grid[(cy + 1) as usize][cz as usize][cx as usize]) } else { None },
        if cy > 0 { Some(&grid[(cy - 1) as usize][cz as usize][cx as usize]) } else { None },
    ]
}

fn mesh_chunk_state(chunk: &Chunk, neighbors: Neighbors<'_>, cx: i32, cy: i32, cz: i32) -> ChunkState {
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
    ChunkState {
        chunk: chunk.clone(),
        mesh_data,
        transform,
        render_handle: 0,
    }
}

// ------------------------------------------------------------------
// Tests
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_comma_toggles_cursor_lock() {
        let mut gs = GameState::new(GameConfig::default());
        let before = gs.cursor_locked;
        let mut input = InputState::default();
        input.keys_pressed.insert(KeyCode::Comma);
        gs.update(0.016, &input);
        assert_eq!(gs.cursor_locked, !before);
    }
}
