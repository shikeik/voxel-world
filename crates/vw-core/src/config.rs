//! 集中配置 —— 从 vox-sandbox 移植并适配 Rust 版。

/// 区块边长（体素数）
pub const CHUNK_SIZE: usize = 16;
/// 区块体积
pub const CHUNK_VOLUME: usize = CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE;

/// 世界 X 方向区块数
pub const WORLD_CX: i32 = 8;
/// 世界 Z 方向区块数
pub const WORLD_CZ: i32 = 8;
/// 世界高度（体素数），直接控制
pub const WORLD_HEIGHT_BLOCKS: i32 = 256;
/// 世界 Y 方向区块数（反算）
pub const WORLD_CY: i32 = WORLD_HEIGHT_BLOCKS / CHUNK_SIZE as i32;

/// 山峰高度上限：世界高度的 3/4，防止切顶
pub const MAX_TERRAIN_HEIGHT: i32 = WORLD_HEIGHT_BLOCKS * 3 / 4; // 192

/// 基础移速
pub const BASE_SPEED: f32 = 0.45;
/// 冲刺倍率
pub const SPRINT_MULT: f32 = 3.5;
/// 飞行移速
pub const FLY_SPEED: f32 = 0.45;
/// 行走移速
pub const WALK_SPEED: f32 = 0.18;

/// 交互距离
pub const MAX_DIST: f32 = 100.0;
/// 最小交互距离
pub const MIN_DIST: f32 = 3.0;

/// DDA 射线最大步进距离
pub const DDA_MAX_DIST: f32 = 200.0;
/// 射线起点偏移，避免自命中
pub const DDA_START_OFFSET: f32 = 0.3;

/// 重力坠落速度（格/秒）
pub const FALL_SPEED: f32 = 20.0;

/// 雾效
pub const FOG_NEAR: f32 = 80.0;
pub const FOG_FAR: f32 = 400.0;
