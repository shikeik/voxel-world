//! vw-game — 游戏逻辑层（引擎无关）。
//!
//! 负责：世界生成、相机控制、输入响应、帧率限制。
//! 不依赖任何渲染引擎。

use std::collections::{HashMap, HashSet, VecDeque};
use vw_core::{noise::TerrainNoiseConfig, BlockId, Camera, Chunk, Face, WorldType, CHUNK_SIZE};

pub mod camera;
pub mod day_night;
pub mod world_gen;
use crate::camera::{yaw_to_compass, CameraController};
use crate::day_night::DayNightCycle;
use crate::world_gen::WorldGenerator;

// ------------------------------------------------------------------
// 性能统计
// ------------------------------------------------------------------

/// 性能统计。
#[derive(Debug, Clone, Copy)]
pub struct PerfStats {
    /// 最近一次 chunk mesh 重建耗时（ms）。
    pub last_rebuild_ms: f32,
    /// 本帧 Draw Call 数。
    pub draw_calls: usize,
    /// 本帧三角面数。
    pub triangles: usize,
    /// 全世界非空气体素总数（惰性刷新）。
    pub voxel_count: usize,
    /// 含非空气方块的 chunk 数（惰性刷新）。
    pub non_empty_chunks: usize,
    /// 本帧新增 chunk 数（快轨）。
    pub fast_track_chunks: usize,
    /// 本帧替换 chunk 数（慢轨）。
    pub slow_track_chunks: usize,
    /// 体素统计上次刷新时间。
    last_cache_time: web_time::Instant,
}

impl Default for PerfStats {
    fn default() -> Self {
        Self::new()
    }
}

impl PerfStats {
    pub fn new() -> Self {
        Self {
            last_rebuild_ms: 0.0,
            draw_calls: 0,
            triangles: 0,
            voxel_count: 0,
            non_empty_chunks: 0,
            fast_track_chunks: 0,
            slow_track_chunks: 0,
            last_cache_time: web_time::Instant::now(),
        }
    }

    /// 每帧开始时重置渲染统计。
    pub fn reset_frame(&mut self) {
        self.draw_calls = 0;
        self.triangles = 0;
        self.fast_track_chunks = 0;
        self.slow_track_chunks = 0;
    }

    /// 惰性刷新体素统计（每 500ms 最多一次）。
    pub fn refresh_voxel_stats(&mut self, chunks: &HashMap<(i32, i32, i32), crate::ChunkState>) {
        let now = web_time::Instant::now();
        if (now - self.last_cache_time).as_secs_f32() < 0.5 {
            return;
        }
        self.last_cache_time = now;

        let mut voxel_count = 0usize;
        let mut non_empty_chunks = 0usize;
        for cs in chunks.values() {
            let count = cs.non_air_count;
            if count > 0 {
                voxel_count += count;
                non_empty_chunks += 1;
            }
        }
        self.voxel_count = voxel_count;
        self.non_empty_chunks = non_empty_chunks;
    }
}

// ------------------------------------------------------------------
// 帧率与画质配置
// ------------------------------------------------------------------

/// 帧率控制模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FrameRateMode {
    #[default]
    Unlimited,
    Fixed(u32),
}

/// 窗口显示模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowMode {
    /// 窗口化
    #[default]
    Windowed,
    /// 无边框全屏
    Borderless,
    /// 独占全屏
    Exclusive,
}

// ------------------------------------------------------------------
// 世界生成配置
// ------------------------------------------------------------------

/// 动态加载形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadShape {
    /// 精确圆柱：XZ 圆 + Y 高，对角线距离正确。
    Cylinder,
    /// 纯立方体：|dx|≤r && |dy|≤r && |dz|≤r，无对角线过滤，角落多加载约 27%。
    Cube,
}

/// 渲染模式：决定加载/卸载的粒度与视觉效果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// 逐 chunk 视觉：chunk 级别扫描，边缘精确，region mesh 逐步增减。
    PerChunk,
    /// 逐 region 视觉：region 级别扫描，边缘锯齿，整 region 一起出现/消失。
    PerRegion,
}

/// 世界生成配置（独立配置结构）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldGenConfig {
    /// 出生点方块坐标 X（生成原点）。
    pub origin_x: i32,
    /// 出生点方块坐标 Y（生成原点）。
    pub origin_y: i32,
    /// 出生点方块坐标 Z（生成原点）。
    pub origin_z: i32,
    /// 后台线程每批发送多少个 chunk。
    pub worker_batch_chunks: usize,
    /// 快轨限流阀：每帧最多上传多少新 chunk。
    pub fast_track_max_per_frame: usize,
    /// 慢轨限流阀：每帧最多替换多少已有 chunk。
    pub slow_track_max_per_frame: usize,
    /// 是否启用双轨重建。
    pub enable_dual_track: bool,
    /// 后台地形生成专用 rayon 线程数（1~4，避免抢光 CPU 导致主线程卡顿）。
    pub worker_threads: usize,
    /// 是否开启动态无限世界（XZ 无限延伸，按需加载/卸载）。
    /// false = 固定世界（开局全量生成，XZ 有限）。
    pub is_dynamic: bool,
    /// 动态加载半径（单位：chunks）。仅在 `is_dynamic = true` 时有效。
    /// XZ 平面与 Y 方向使用相同半径，形成正圆柱加载范围。
    pub load_radius_chunks: i32,
    /// 卸载缓冲（单位：chunks）。卸载半径 = 加载半径 + 缓冲。
    /// 避免玩家小幅移动时频繁加载/卸载。仅在 `is_dynamic = true` 时有效。
    pub unload_buffer_chunks: i32,
    /// 加载触发模式：true = 每帧都执行完整加载/卸载扫描（便于诊断）；
    /// false = 仅在玩家跨 chunk 边界时触发（性能更好）。
    pub load_every_frame: bool,
    /// 动态加载形状：Cylinder（精确圆柱）或 Cube（纯立方体）。
    /// Cylinder 对角线距离正确；Cube 无过滤问题但角落多加载。
    pub load_shape: LoadShape,
    /// 渲染模式：PerChunk（逐 chunk 视觉）或 PerRegion（逐 region 视觉）。
    pub render_mode: RenderMode,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_y: 128,
            origin_z: 0,
            worker_batch_chunks: 8,
            fast_track_max_per_frame: 8,
            slow_track_max_per_frame: 4,
            enable_dual_track: true,
            worker_threads: 4,
            is_dynamic: false,
            load_radius_chunks: 4,
            unload_buffer_chunks: 8,
            load_every_frame: false,
            load_shape: LoadShape::Cylinder,
            render_mode: RenderMode::PerChunk,
        }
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
    /// 桌面端鼠标视角灵敏度
    pub mouse_sensitivity: f32,
    /// Android 端触摸滑动视角灵敏度（乘数）
    pub touch_look_sensitivity: f32,

    // TODO 这里雾效当前可能是像素单位而不是blocks单位需要确认并修复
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
    /// 交互距离（DDA 射线最大检测距离，单位：blocks）
    pub raycast_max_dist: f32,
    /// 每个方块在世界坐标中占多少单位（默认 5.0 = 每个方块 5×5×5 世界单位）
    pub block_size: f32,
    /// 窗口显示模式
    pub window_mode: WindowMode,
    /// 独占全屏时使用的分辨率 (width, height, refresh_rate_millihertz)
    pub exclusive_video_mode: Option<(u32, u32, u32)>,
    /// 地形噪声生成参数
    pub terrain_noise: TerrainNoiseConfig,
    /// 阴影覆盖半尺寸（正交投影范围，单位：blocks）
    pub shadow_half_size: f32,
    /// 阴影贴图分辨率（如 512/1024/2048/4096）
    pub shadow_map_size: u32,
    /// 阴影偏移（防止 shadow acne）
    pub shadow_bias: f32,
    /// 相机远裁剪面（单位：world units）
    pub camera_far: f32,
    /// 阴影渲染最大距离（单位：blocks），超过此距离的物体不投射阴影。
    /// 减小此值可显著提升大世界的 FPS。
    pub shadow_max_distance: f32,
    /// 世界生成配置
    pub world_gen: WorldGenConfig,
    /// 区域合批大小（每 region_size × region_size 根柱合并为一个 draw call）
    pub region_size: u32,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            mode: FrameRateMode::Unlimited,
            vsync: false,
            unlimited_rate: 20000.0,
            mouse_sensitivity: 0.005,
            touch_look_sensitivity: 1.6,
            fog_near: 50.0,
            fog_far: 300.0,
            world_cx: 16,
            world_cz: 16,
            world_height_blocks: 256,
            max_terrain_height: 256,
            move_speed: 8.0,
            raycast_max_dist: 25.0,
            block_size: 5.0,
            shadow_half_size: 200.0,
            shadow_map_size: 2048,
            shadow_bias: 0.001,
            camera_far: 1000.0,
            shadow_max_distance: 500.0,
            region_size: 4,
            window_mode: WindowMode::Windowed,
            exclusive_video_mode: None,
            terrain_noise: TerrainNoiseConfig::default(),
            world_gen: WorldGenConfig::default(),
        }
    }
}

// 已废弃：极限模式改为桌面端命令行参数 `--extreme` / `-e` 控制。
// pub const EXTREME_PERF_TEST: bool = false;

impl GameConfig {
    /// 极限性能测试配置（大世界、远距离、高速度）。
    pub fn extreme_perf_test() -> Self {
        Self {
            mode: FrameRateMode::Unlimited,
            vsync: false,
            move_speed: 60.0,
            raycast_max_dist: 200.0,
            camera_far: 10000.0,
            shadow_max_distance: 5000.0,
            fog_near: 5000.0,
            fog_far: 10000.0,
            shadow_half_size: 500.0,
            // ⚠️ 绝对不能开局就使用 Exclusive 独占全屏！
            // 在 RTX 3050 Laptop + Vulkan 环境下，若 surface 在窗口创建时就是 Exclusive，
            // 会导致 wgpu present 效率暴跌（即使后续切回 Windowed 再切 Exclusive 也无效）。
            // Borderless 无边框全屏不受此影响；运行时从 Borderless/Windowed 切换为 Exclusive 也正常。
            window_mode: WindowMode::Borderless,
            region_size: 4,
            world_cx: 64,
            world_cz: 64,
            world_height_blocks: 512,
            max_terrain_height: 512,
            world_gen: WorldGenConfig {
                is_dynamic: false,
                load_radius_chunks: 8,
                unload_buffer_chunks: 8,
                worker_batch_chunks: 16,
                fast_track_max_per_frame: 16,
                slow_track_max_per_frame: 8,
                ..WorldGenConfig::default()
            },
            ..Default::default()
        }
    }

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

    pub fn fixed_300() -> Self {
        Self {
            mode: FrameRateMode::Fixed(300),
            vsync: false,
            ..Default::default()
        }
    }
}

// ------------------------------------------------------------------
// 输入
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
// 游戏状态
// ------------------------------------------------------------------

/// Chunk 世界状态（含预生成的引擎无关 mesh）。
#[derive(Clone)]
pub struct ChunkState {
    pub chunk: Chunk,
    /// 引擎无关 mesh 数据（由前端转成 MeshData 后上传 GPU）。
    pub mesh: Option<vw_mesh::Mesh>,
    /// 缓存的非空气方块数（O(1) 读取，避免每次遍历 chunk）。
    pub non_air_count: usize,
}

/// 游戏主状态。
pub struct GameState {
    pub chunks: HashMap<(i32, i32, i32), ChunkState>,
    pub camera_controller: CameraController,
    pub config: GameConfig,
    pub frame_sleep_accumulator: f32,
    pub fps_display: f32,
    pub cursor_locked: bool,
    /// DDA 射线命中方块（世界坐标），None 表示未命中。
    pub focus_block: Option<[i32; 3]>,
    /// 命中的面（用于放置方块时确定相邻位置）。
    pub focus_face: Option<Face>,
    /// 需要重建 mesh 的 chunk 坐标集合。
    pub dirty_chunks: HashSet<(i32, i32, i32)>,
    /// 当前手持/选中的方块（右键放置时使用）。
    pub selected_block: BlockId,
    pub day_night: DayNightCycle,
    pub world_type: WorldType,

    fps_frames: u32,
    fps_timer: f32,

    pub world_gen: WorldGenerator,
    pub perf_stats: PerfStats,

    /// 待上传/替换的 chunk 积压队列（限流阀未处理完的部分）。
    pub pending_chunks: VecDeque<ChunkState>,
    /// 是否已设置安全出生点。
    pub spawn_point_set: bool,
    /// 是否已完成首次出生传送（true = 不再是开局，后续重生成不传送玩家）。
    pub first_spawn_done: bool,

    /// region 反向索引（region_x, region_y, region_z）→ chunk 坐标列表，供渲染器快速查找。
    pub region_index: HashMap<(i32, i32, i32), Vec<(i32, i32, i32)>>,

    /// 玩家上次检测时的 region 坐标（用于动态加载增量检测）。
    pub player_last_region: (i32, i32, i32),

    /// 玩家实际位置（world space）。所有生成以此为中心。
    pub player_position: [f32; 3],
    /// 玩家上次检测时的 chunk 坐标（用于事件驱动加载判定）。
    pub player_last_chunk: (i32, i32, i32),
}

impl GameState {
    pub fn new(config: GameConfig) -> Self {
        Self::new_with_world_type(config, WorldType::Flat)
    }

    pub fn new_with_world_type(config: GameConfig, world_type: WorldType) -> Self {
        let mut world_gen = WorldGenerator::new();

        let ox = config.world_gen.origin_x as f32 * config.block_size;
        let oz = config.world_gen.origin_z as f32 * config.block_size;
        let spawn_y = config.world_height_blocks as f32 * config.block_size + 10.0;
        let start_pos = [ox, spawn_y, oz];
        let target_pos = [ox + 10.0, spawn_y, oz + 10.0];
        let mut camera_controller = CameraController::new(start_pos, target_pos);
        camera_controller.set_near_far(camera_controller.camera.near, config.camera_far);

        let player_position = [ox, spawn_y, oz];

        let pcx = (ox / config.block_size).floor() as i32 / CHUNK_SIZE as i32;
        let pcy = (spawn_y / config.block_size).floor() as i32 / CHUNK_SIZE as i32;
        let pcz = (oz / config.block_size).floor() as i32 / CHUNK_SIZE as i32;
        world_gen.set_player_chunk_pos(pcx, pcy, pcz);
        world_gen.start_generate(world_type, &config);

        Self {
            chunks: HashMap::new(),
            camera_controller,
            config,
            frame_sleep_accumulator: 0.0,
            fps_display: 0.0,
            cursor_locked: false,
            focus_block: None,
            focus_face: None,
            dirty_chunks: HashSet::new(),
            selected_block: BlockId::SOIL,
            day_night: DayNightCycle::new(8.0),
            world_type,
            fps_frames: 0,
            fps_timer: 0.0,
            world_gen,
            perf_stats: PerfStats::new(),
            pending_chunks: VecDeque::new(),
            spawn_point_set: false,
            first_spawn_done: false,
            region_index: HashMap::new(),
            player_last_region: (i32::MAX, i32::MAX, i32::MAX),
            player_position,
            player_last_chunk: (i32::MAX, i32::MAX, i32::MAX),
        }
    }

    /// 开始异步地形重生成。后台线程生成地形数据 + meshing，主线程分帧上传。
    pub fn start_regenerate(&mut self, world_type: WorldType) {
        self.world_type = world_type;

        // 预计算容量，直接重建容器（旧容器被 drop 释放内存，新容器预分配避免 rehash）
        let world_cy = self.config.world_height_blocks / CHUNK_SIZE as i32;
        let total_chunks = (self.config.world_cx * world_cy * self.config.world_cz) as usize;
        let rs = self.config.region_size as i32;
        let region_count_x = (self.config.world_cx + rs - 1).div_euclid(rs);
        let region_count_z = (self.config.world_cz + rs - 1).div_euclid(rs);
        let total_regions = (region_count_x * region_count_z) as usize;

        self.chunks = HashMap::with_capacity(total_chunks);
        self.dirty_chunks = HashSet::new();
        self.region_index = HashMap::with_capacity(total_regions);
        self.pending_chunks = VecDeque::new();

        self.spawn_point_set = false;
        // first_spawn_done 不重置：开局传送只做一次，后续重生成不传送玩家

        // 以玩家当前位置作为生成中心，不从重生点扩散
        let bs = self.config.block_size;
        let pcx = (self.player_position[0] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcy = (self.player_position[1] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcz = (self.player_position[2] / bs).floor() as i32 / CHUNK_SIZE as i32;
        self.world_gen.set_player_chunk_pos(pcx, pcy, pcz);
        self.world_gen.start_generate(world_type, &self.config);
    }

    /// 动态加载/卸载检测。
    /// 根据玩家当前位置，返回 `(待生成 chunk 列表, 待卸载 chunk 列表)`。
    /// PerChunk 模式：chunk 级别扫描，边缘精确。
    /// PerRegion 模式：region 级别扫描，整 region 一起变动。
    pub fn update_region_loading(&mut self) -> (Vec<(i32, i32, i32)>, Vec<(i32, i32, i32)>) {
        if !self.config.world_gen.is_dynamic {
            return (Vec::new(), Vec::new());
        }

        let bs = self.config.block_size;
        let pcx = (self.player_position[0] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcy = (self.player_position[1] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcz = (self.player_position[2] / bs).floor() as i32 / CHUNK_SIZE as i32;

        let load_r = self.config.world_gen.load_radius_chunks;
        let unload_r = load_r + self.config.world_gen.unload_buffer_chunks;
        let world_cy = self.config.world_height_blocks.div_euclid(CHUNK_SIZE as i32);
        let shape = self.config.world_gen.load_shape;
        let mode = self.config.world_gen.render_mode;

        let mut to_unload = Vec::new();
        let mut to_generate = Vec::new();

        match mode {
            RenderMode::PerChunk => {
                // 1. 卸载：chunk 级别
                for &key in self.chunks.keys() {
                    let dx = key.0 - pcx;
                    let dy = key.1 - pcy;
                    let dz = key.2 - pcz;
                    let should_unload = match shape {
                        LoadShape::Cylinder => dx * dx + dz * dz > unload_r * unload_r || dy.abs() > unload_r,
                        LoadShape::Cube => dx.abs() > unload_r || dy.abs() > unload_r || dz.abs() > unload_r,
                    };
                    if should_unload {
                        to_unload.push(key);
                    }
                }

                // 2. 加载：chunk 级别扫描
                let min_cy = (pcy - load_r).max(0);
                let max_cy = (pcy + load_r).min(world_cy - 1);
                for cx in (pcx - load_r)..=(pcx + load_r) {
                    for cz in (pcz - load_r)..=(pcz + load_r) {
                        for cy in min_cy..=max_cy {
                            let dx = cx - pcx;
                            let dy = cy - pcy;
                            let dz = cz - pcz;
                            let in_range = match shape {
                                LoadShape::Cylinder => dx * dx + dz * dz <= load_r * load_r && dy.abs() <= load_r,
                                LoadShape::Cube => dx.abs() <= load_r && dy.abs() <= load_r && dz.abs() <= load_r,
                            };
                            if !in_range {
                                continue;
                            }
                            let key = (cx, cy, cz);
                            if !self.chunks.contains_key(&key)
                                && !self.pending_chunks.iter().any(|cs| {
                                    (cs.chunk.cx, cs.chunk.cy, cs.chunk.cz) == key
                                })
                            {
                                to_generate.push(key);
                            }
                        }
                    }
                }
            }
            RenderMode::PerRegion => {
                let region_size = self.config.region_size as i32;
                let prx = pcx.div_euclid(region_size);
                let pry = pcy.div_euclid(region_size);
                let prz = pcz.div_euclid(region_size);

                let xz_half = (load_r + region_size - 1) / region_size;
                let y_half = (load_r + region_size - 1) / region_size;
                let unload_xz_half = (unload_r + region_size - 1) / region_size;
                let unload_y_half = (unload_r + region_size - 1) / region_size;

                // 1. 卸载：region 级别
                for &key in self.chunks.keys() {
                    let rcx = key.0.div_euclid(region_size);
                    let rcy = key.1.div_euclid(region_size);
                    let rcz = key.2.div_euclid(region_size);
                    let dx = rcx - prx;
                    let dy = rcy - pry;
                    let dz = rcz - prz;
                    let should_unload = match shape {
                        LoadShape::Cylinder => dx * dx + dz * dz > unload_xz_half * unload_xz_half || dy.abs() > unload_y_half,
                        LoadShape::Cube => dx.abs() > unload_xz_half || dy.abs() > unload_y_half || dz.abs() > unload_xz_half,
                    };
                    if should_unload {
                        to_unload.push(key);
                    }
                }

                // 2. 加载：region 级别扫描
                for drx in -xz_half..=xz_half {
                    for drz in -xz_half..=xz_half {
                        if drx * drx + drz * drz > xz_half * xz_half {
                            continue;
                        }
                        for dry in -y_half..=y_half {
                            let rcx = prx + drx;
                            let rcy = pry + dry;
                            let rcz = prz + drz;

                            let min_rcy = 0i32;
                            let max_rcy = (world_cy + region_size - 1).div_euclid(region_size) - 1;
                            if rcy < min_rcy || rcy > max_rcy {
                                continue;
                            }

                            let cx_start = rcx * region_size;
                            let cy_start = rcy * region_size;
                            let cz_start = rcz * region_size;

                            for cx in cx_start..cx_start + region_size {
                                for cy in cy_start..cy_start + region_size {
                                    for cz in cz_start..cz_start + region_size {
                                        if cy < 0 || cy >= world_cy {
                                            continue;
                                        }
                                        let key = (cx, cy, cz);
                                        if !self.chunks.contains_key(&key)
                                            && !self.pending_chunks.iter().any(|cs| {
                                                (cs.chunk.cx, cs.chunk.cy, cs.chunk.cz) == key
                                            })
                                        {
                                            to_generate.push(key);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 加载：按 chunk 到玩家的距离排序（近的优先）
        to_generate.sort_by_key(|(cx, cy, cz)| {
            let dx = cx - pcx;
            let dy = cy - pcy;
            let dz = cz - pcz;
            dx * dx + dy * dy + dz * dz
        });

        // 卸载：按距离从远到近排序（远的优先卸载）
        to_unload.sort_by_key(|(cx, cy, cz)| {
            let dx = cx - pcx;
            let dy = cy - pcy;
            let dz = cz - pcz;
            -(dx * dx + dy * dy + dz * dz)
        });

        (to_generate, to_unload)
    }

    /// 分帧拉取后台生成的 chunk 到 pending 队列。
    /// 返回 `(已拉取的总数, 预期总数)`。
    pub fn regenerate_step(&mut self, batch_size: usize) -> (usize, usize) {
        self.world_gen.poll();
        let batch = self.world_gen.take_batch(batch_size);
        self.pending_chunks.extend(batch);
        let (uploaded, total) = self.world_gen.progress();
        (uploaded, total)
    }

    /// 是否还有生成工作在进行中（含 pending 未处理完的）。
    pub fn is_regenerating(&self) -> bool {
        self.world_gen.is_regenerating() || !self.pending_chunks.is_empty()
    }

    /// 传送到重生点（原点柱最高非空气方块上方）。
    /// 动态世界下只遍历已加载的 chunk，找到最高非空气方块。
    /// 玩家重生流程：将玩家放置到重生点（origin 上方高空）。
    /// 当前仅设置位置，后续会加入实体创建、重力启用、碰撞初始化等。
    pub fn respawn_player(&mut self) {
        let ox = self.config.world_gen.origin_x as f32 * self.config.block_size;
        let oz = self.config.world_gen.origin_z as f32 * self.config.block_size;
        let spawn_y = self.config.world_height_blocks as f32 * self.config.block_size + 10.0;
        self.player_position = [ox, spawn_y, oz];
        self.sync_camera_to_player();
        self.spawn_point_set = false;
        log::info!("玩家重生至: [{:.1}, {:.1}, {:.1}]", ox, spawn_y, oz);
    }

    /// 相机硬跟随玩家（当前无平滑，直接同步）。
    pub fn sync_camera_to_player(&mut self) {
        self.camera_controller.set_position(self.player_position);
    }

    /// 将玩家落到地表（找到玩家当前所在列的地表上方安全位置）。
    /// 当前基于 2D 高度图直接计算，后续 3D 噪声下改为扫描列数据。
    pub fn try_land_player(&mut self) {
        if self.spawn_point_set || self.first_spawn_done {
            return;
        }
        let bs = self.config.block_size;
        // 使用玩家当前位置对应的列（而非固定 origin），支持动态模式下玩家移动后的正确落地
        let wx = (self.player_position[0] / bs) as i32;
        let wz = (self.player_position[2] / bs) as i32;

        let h = vw_core::get_column_surface_height(
            wx, wz,
            self.world_type,
            self.config.max_terrain_height,
            self.config.world_height_blocks,
            &self.config.terrain_noise,
        );
        let land_y = (h + 3) as f32 * bs;

        self.player_position = [wx as f32 * bs, land_y, wz as f32 * bs];
        self.sync_camera_to_player();
        self.spawn_point_set = true;
        self.first_spawn_done = true;
        log::info!("玩家已落地: [{:.1}, {:.1}, {:.1}] (地表高度 y={})", wx as f32 * bs, land_y, wz as f32 * bs, h);
    }

    /// 检测玩家 chunk/region 是否发生变动，变动时返回 true。
    /// 用于事件驱动调用 update_region_loading，避免每帧 poll。
    pub fn check_player_chunk_moved(&mut self) -> bool {
        let bs = self.config.block_size;
        let pcx = (self.player_position[0] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcy = (self.player_position[1] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let pcz = (self.player_position[2] / bs).floor() as i32 / CHUNK_SIZE as i32;
        let chunk_pos = (pcx, pcy, pcz);
        if chunk_pos == self.player_last_chunk {
            return false;
        }
        self.player_last_chunk = chunk_pos;
        true
    }

    /// 检测玩家当前位置是否被非空气方块覆盖，如果被覆盖则向上挤出到空气位置。
    pub fn resolve_player_overlap(&mut self) {
        let pos = self.camera_controller.position();
        let bs = self.config.block_size;
        let bx = (pos[0] / bs).floor() as i32;
        let by = (pos[1] / bs).floor() as i32;
        let bz = (pos[2] / bs).floor() as i32;

        let cx = bx.div_euclid(CHUNK_SIZE as i32);
        let cy = by.div_euclid(CHUNK_SIZE as i32);
        let cz = bz.div_euclid(CHUNK_SIZE as i32);

        let lx = bx.rem_euclid(CHUNK_SIZE as i32) as usize;
        let ly = by.rem_euclid(CHUNK_SIZE as i32) as usize;
        let lz = bz.rem_euclid(CHUNK_SIZE as i32) as usize;

        // 检查脚底方块是否存在且为非空气
        let Some(cs) = self.chunks.get(&(cx, cy, cz)) else { return };
        if cs.chunk.get(lx, ly, lz) == BlockId::AIR {
            return;
        }

        // 被覆盖了：向上搜索最近的空气位置
        let max_height = self.config.world_height_blocks;
        for search_y in (by + 1)..max_height {
            let scy = search_y.div_euclid(CHUNK_SIZE as i32);
            let sly = search_y.rem_euclid(CHUNK_SIZE as i32) as usize;
            if let Some(cs) = self.chunks.get(&(cx, scy, cz)) {
                if cs.chunk.get(lx, sly, lz) == BlockId::AIR {
                    let new_y = search_y as f32 * bs + 1.0;
                    self.camera_controller.set_position([pos[0], new_y, pos[2]]);
                    log::info!(
                        "玩家被地形覆盖，向上挤出: [{:.1}, {:.1}, {:.1}] → [{:.1}, {:.1}, {:.1}]",
                        pos[0], pos[1], pos[2], pos[0], new_y, pos[2]
                    );
                    return;
                }
            } else {
                // 上方 chunk 未加载，无法确定安全位置，直接跳出
                break;
            }
        }
    }

    // ------------------------------------------------------------------
    // 方块动态
    // ------------------------------------------------------------------

    /// 破坏焦点方块（设为空气），并触发同列重力结算。
    pub fn break_focus_block(&mut self) {
        if let Some(pos) = self.focus_block {
            self.set_block_world(pos[0], pos[1], pos[2], BlockId::AIR);
            self.apply_gravity_to_column(pos[0], pos[2]);
        }
    }

    /// 在焦点方块的相邻面（或空气终点）放置新方块。
    pub fn place_focus_block(&mut self, block: BlockId) {
        if let Some(pos) = self.focus_block {
            let new_pos = if let Some(face) = self.focus_face {
                let normal = face.normal();
                [
                    pos[0] - normal[0] as i32,
                    pos[1] - normal[1] as i32,
                    pos[2] - normal[2] as i32,
                ]
            } else {
                // 未命中实体方块，直接在终点空气位置放置
                pos
            };
            self.set_block_world(new_pos[0], new_pos[1], new_pos[2], block);
        }
    }

    /// 设置世界坐标处的方块，并标记相关 chunk 为 dirty。
    pub fn set_block_world(&mut self, wx: i32, wy: i32, wz: i32, block: BlockId) {
        let cx = wx.div_euclid(CHUNK_SIZE as i32);
        let cy = wy.div_euclid(CHUNK_SIZE as i32);
        let cz = wz.div_euclid(CHUNK_SIZE as i32);
        if let Some(cs) = self.chunks.get_mut(&(cx, cy, cz)) {
            let lx = wx.rem_euclid(CHUNK_SIZE as i32) as usize;
            let ly = wy.rem_euclid(CHUNK_SIZE as i32) as usize;
            let lz = wz.rem_euclid(CHUNK_SIZE as i32) as usize;
            cs.chunk.set(lx, ly, lz, block);
            cs.non_air_count = cs.chunk.non_air_count;
            self.mark_chunk_dirty(cx, cy, cz);
            // 若修改的是 chunk 边界上的方块，邻居 chunk 的面剔除也会变化
            let on_edge = lx == 0
                || lx == CHUNK_SIZE - 1
                || ly == 0
                || ly == CHUNK_SIZE - 1
                || lz == 0
                || lz == CHUNK_SIZE - 1;
            if on_edge {
                let neighbors = [
                    (cx + 1, cy, cz),
                    (cx - 1, cy, cz),
                    (cx, cy + 1, cz),
                    (cx, cy - 1, cz),
                    (cx, cy, cz + 1),
                    (cx, cy, cz - 1),
                ];
                for &(nx, ny, nz) in &neighbors {
                    self.mark_chunk_dirty(nx, ny, nz);
                }
            }
        }
    }

    pub fn get_block_world(&self, wx: i32, wy: i32, wz: i32) -> Option<BlockId> {
        let cx = wx.div_euclid(CHUNK_SIZE as i32);
        let cy = wy.div_euclid(CHUNK_SIZE as i32);
        let cz = wz.div_euclid(CHUNK_SIZE as i32);
        let chunk = self.chunks.get(&(cx, cy, cz))?;
        let lx = wx.rem_euclid(CHUNK_SIZE as i32) as usize;
        let ly = wy.rem_euclid(CHUNK_SIZE as i32) as usize;
        let lz = wz.rem_euclid(CHUNK_SIZE as i32) as usize;
        Some(chunk.chunk.get(lx, ly, lz))
    }

    /// 对指定列应用重力：受重力影响的方块（SOIL/SAND）下落到最近的实体方块上方。
    ///
    /// ## 算法思路
    ///
    /// 从底向上扫描一列方块，维护 `write_y`（下一个可写入位置）：
    /// - 遇到空气：跳过，不占用写入位置
    /// - 遇到受重力方块（SOIL/SAND）：堆积到 `write_y`，然后 `write_y += 1`
    /// - 遇到不受重力方块（STONE/BEDROCK 等）：固定在原地，`write_y = wy + 1`，
    ///   后续重力方块只能堆积在该支撑方块上方
    fn apply_gravity_to_column(&mut self, wx: i32, wz: i32) {
        let world_height = self.config.world_height_blocks;
        let column: Vec<BlockId> = (0..world_height)
            .map(|wy| self.get_block_world(wx, wy, wz).unwrap_or(BlockId::AIR))
            .collect();

        let mut new_column = vec![BlockId::AIR; world_height as usize];
        let mut write_y = 0usize; // 下一个重力方块可以下落到的高度

        for wy in 0..world_height as usize {
            let block = column[wy];
            if block == BlockId::AIR {
                continue; // 空气不占空间
            }
            if block.is_gravity_affected() {
                // 重力方块：下落到当前最低可堆积位置
                new_column[write_y] = block;
                write_y += 1;
            } else {
                // 实体支撑方块：固定在原地，后续方块只能从它上方开始堆积
                new_column[wy] = block;
                write_y = wy + 1;
            }
        }

        // 只写回发生变化的方块，减少 dirty chunk 标记
        for wy in 0..world_height {
            let old = column[wy as usize];
            let new = new_column[wy as usize];
            if old != new {
                self.set_block_world(wx, wy, wz, new);
            }
        }
    }

    pub fn mark_chunk_dirty(&mut self, cx: i32, cy: i32, cz: i32) {
        self.dirty_chunks.insert((cx, cy, cz));
    }

    pub fn update(&mut self, dt: f32, input: &InputState) {
        // ---- FPS 计数器 ----
        self.fps_frames += 1;
        self.fps_timer += dt;
        if self.fps_timer >= 0.5 {
            self.fps_display = self.fps_frames as f32 / self.fps_timer;
            self.fps_frames = 0;
            self.fps_timer = 0.0;
        }

        // ---- 光标锁定切换 ----
        if input.is_key_pressed(KeyCode::Comma) {
            self.cursor_locked = !self.cursor_locked;
            log::info!(
                "[逗号] 光标切换: {}",
                if self.cursor_locked {
                    "锁定"
                } else {
                    "解锁"
                }
            );
        }

        // ---- 相机更新 ----
        self.camera_controller.update(
            dt,
            input,
            self.cursor_locked,
            self.config.move_speed,
            self.config.mouse_sensitivity,
            self.config.block_size,
        );

        // ---- DDA 射线检测焦点方块 ----
        let hit = self.camera_controller.raycast_focus(
            |wx, wy, wz| self.get_block_world(wx, wy, wz),
            self.config.raycast_max_dist,
            self.config.block_size,
        );
        self.focus_block = hit.map(|(pos, _)| pos);
        self.focus_face = hit.and_then(|(_, face)| face);

        // ---- 性能统计惰性刷新（体素数 + 非空 chunk 数） ----
        self.perf_stats.refresh_voxel_stats(&self.chunks);

        // ---- 日夜循环 ----
        self.day_night.update(dt);
    }

    /// 格式化的 HUD 文本。
    pub fn yaw(&self) -> f32 {
        self.camera_controller.yaw()
    }

    pub fn pitch(&self) -> f32 {
        self.camera_controller.pitch()
    }

    /// 根据 yaw 返回 8 方向朝向文字。
    pub fn compass(&self) -> &'static str {
        const DIRS: [&str; 8] = ["南", "西南", "西", "西北", "北", "东北", "东", "东南"];
        let deg = self.yaw().to_degrees();
        // 将 yaw 转换为 0~360 的罗盘角度，然后映射到 8 个方向扇区
        let normalized = (-deg + 180.0 + 360.0) % 360.0; // 0~360
        let sector = (normalized / 45.0).round() as usize; // 0~8
        let idx = sector % 8; // 处理 360° 与 0° 重叠
        DIRS[idx]
    }

    pub fn camera(&self) -> &Camera {
        &self.camera_controller.camera
    }

    pub fn hud_text(&self, real_fps: usize) -> String {
        let mode_str = match self.config.mode {
            FrameRateMode::Unlimited => "无限制".to_string(),
            FrameRateMode::Fixed(fps) => format!("{} FPS", fps),
        };
        let vsync_str = if self.config.vsync {
            "VSync ON"
        } else {
            "VSync OFF"
        };
        let pos = self.camera_controller.position();
        format!(
            "FPS: {} (实际) / {:.0} (逻辑)\n模式: {} | {}\n位置: [{:.1}, {:.1}, {:.1}]\n俯仰: {:.1}°  偏航: {:.1}°  {}",
            real_fps,
            self.fps_display,
            mode_str,
            vsync_str,
            pos[0],
            pos[1],
            pos[2],
            self.camera_controller.pitch().to_degrees(),
            self.camera_controller.yaw().to_degrees(),
            yaw_to_compass(self.camera_controller.yaw()),
        )
    }

    /// 向 region_index 插入 chunk 坐标（chunk 新增时调用）。
    pub fn insert_region_index(&mut self, cx: i32, cy: i32, cz: i32, region_size: i32) {
        let rx = cx.div_euclid(region_size);
        let ry = cy.div_euclid(region_size);
        let rz = cz.div_euclid(region_size);
        let key = (cx, cy, cz);
        let entry = self.region_index.entry((rx, ry, rz)).or_default();
        if !entry.contains(&key) {
            entry.push(key);
        }
    }

    /// 从 region_index 移除 chunk 坐标（chunk 删除时调用）。
    pub fn remove_region_index(&mut self, cx: i32, cy: i32, cz: i32, region_size: i32) {
        let rx = cx.div_euclid(region_size);
        let ry = cy.div_euclid(region_size);
        let rz = cz.div_euclid(region_size);
        if let Some(list) = self.region_index.get_mut(&(rx, ry, rz)) {
            list.retain(|&k| k != (cx, cy, cz));
            if list.is_empty() {
                self.region_index.remove(&(rx, ry, rz));
            }
        }
    }

    /// 完全重建 region_index（region_size 切换时调用）。
    pub fn rebuild_region_index(&mut self, region_size: i32) {
        self.region_index.clear();
        for (&key, cs) in &self.chunks {
            let rx = cs.chunk.cx.div_euclid(region_size);
            let ry = cs.chunk.cy.div_euclid(region_size);
            let rz = cs.chunk.cz.div_euclid(region_size);
            self.region_index.entry((rx, ry, rz)).or_default().push(key);
        }
    }
}

// ------------------------------------------------------------------
// 测试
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
