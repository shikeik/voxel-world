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

/// 雾效
pub const FOG_NEAR: f32 = 80.0;
pub const FOG_FAR: f32 = 400.0;
