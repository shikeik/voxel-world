//! Voxel Core — Chunk 数据结构、方块类型和生成算法。
//!
//! 此 crate 与引擎无关。它定义了所有渲染和网格后端消费的基础数据模型。
//!
//! TODO:
//! - 为远处 Chunk 添加 LOD（细节层次）变体
//! - 添加方块元数据系统（光照发射、硬度等）
//! - 添加 Chunk 脏标记以支持增量更新

pub mod config;
pub mod noise;
pub mod trace_log;

pub use config::CHUNK_SIZE;
pub use config::CHUNK_VOLUME;
use std::fmt;

/// 单个方块类型。
///
/// TODO: 扩展为更丰富的方块注册表，包括：
/// - 方块属性（不透明、半透明、实心、液体）
/// - 方块状态变体（朝向、充能等）
/// - 支持模组的运行时方块注册
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockId(pub u16);

impl BlockId {
    /// 空气 —— 默认的空方块。
    pub const AIR: Self = Self(0);
    /// 沙子 —— 受重力影响。
    pub const SAND: Self = Self(1);
    /// 土壤 / 泥土。
    pub const SOIL: Self = Self(3);
    /// 石头。
    pub const STONE: Self = Self(4);
    /// 草地 / 草皮表面。
    pub const PLANT: Self = Self(9);
    /// 基岩 —— 不可破坏的底层。
    pub const BEDROCK: Self = Self(13);
}

impl BlockId {
    /// 方块显示名称。
    pub fn name(&self) -> &'static str {
        match self.0 {
            0 => "空气",
            1 => "沙子",
            3 => "土壤",
            4 => "石头",
            9 => "草地",
            13 => "基岩",
            _ => "未知",
        }
    }

    /// 方块在 UI 中显示的代表色（RGB）。
    pub fn ui_color(&self) -> [u8; 3] {
        match self.0 {
            0 => [200, 230, 255],
            1 => [230, 194, 136],
            3 => [139, 69, 19],
            4 => [127, 140, 141],
            9 => [46, 204, 113],
            13 => [51, 51, 51],
            _ => [255, 255, 255],
        }
    }

    /// 所有可放置的方块列表（供 UI 选择条使用）。
    pub const PLACEABLE: &[Self] = &[
        Self::SAND,
        Self::SOIL,
        Self::STONE,
        Self::PLANT,
        Self::BEDROCK,
    ];
    
    /// 是否受重力影响
    pub fn is_gravity_affected(&self) -> bool {
        matches!(*self, Self::SAND)
    }
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.name(), self.0)
    }
}

/// 相机参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            forward: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov: 75.0_f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        }
    }
}

/// 地形生成模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorldType {
    /// 平坦地形：基岩 y=0, 石头 y=1, 泥土 y=2, 草地 y=3
    #[default]
    Flat,
    /// 自然地形：噪声生成，保留基岩层
    Nature,
}

/// 旧版三角函数地形噪声（保留作 fallback）。
pub fn legacy_terrain_noise(x: f32, z: f32) -> f32 {
    let n = (x * 0.05).sin() * 20.0
        + (z * 0.05).cos() * 20.0
        + (x * 0.01 + z * 0.01).sin() * 50.0
        + (x * 0.03 - z * 0.02).cos() * 15.0;
    ((n + 105.0) / 210.0).clamp(0.0, 1.0)
}

/// 获取指定世界坐标列的地表高度（最高非空气方块的 Y）。
/// 兼容 2D 高度图，预留 3D 噪声扩展接口。
pub fn get_column_surface_height(
    wx: i32,
    wz: i32,
    world_type: WorldType,
    max_terrain_height: i32,
    world_height_blocks: i32,
    noise_config: &noise::TerrainNoiseConfig,
) -> i32 {
    match world_type {
        WorldType::Flat => 3,
        WorldType::Nature => {
            let h = if noise_config.octaves == 0 {
                legacy_terrain_noise(wx as f32, wz as f32) * max_terrain_height as f32
            } else {
                noise::terrain_height_factor(wx as f32, wz as f32, noise_config)
                    * max_terrain_height as f32
            };
            h.max(1.0).min((world_height_blocks - 1) as f32).round() as i32
        }
    }
}

/// 稠密 Chunk 存储：16³ 网格中每个体素对应一个 BlockId。
///
/// TODO:
/// - 探索稀疏表示（例如调色板 + RLE）用于 mostly-air 的 Chunk
/// - 添加高度图缓存用于表面查询
/// - 添加逐方块光照等级
#[derive(Clone)]
pub struct Chunk {
    data: [BlockId; CHUNK_VOLUME],
    /// Chunk 在世界空间中的原点（以 Chunk 坐标计，非方块坐标）。
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
    /// TODO: 此 Chunk 的 LOD 等级（0 = 完整细节，越高 = 越简化）
    pub lod: u8,
    /// 非空气体素数量（缓存，set/fill/generate_terrain 时自动维护）。
    pub non_air_count: usize,
}

impl Chunk {
    /// 创建一个充满空气的新 Chunk。
    pub fn new(cx: i32, cy: i32, cz: i32) -> Self {
        Self {
            data: [BlockId::AIR; CHUNK_VOLUME],
            cx,
            cy,
            cz,
            lod: 0,
            non_air_count: 0,
        }
    }

    /// 将 3D 方块局部坐标转换为扁平索引。
    #[inline]
    fn index(x: usize, y: usize, z: usize) -> usize {
        x + y * CHUNK_SIZE + z * CHUNK_SIZE * CHUNK_SIZE
    }

    /// 获取局部坐标处的方块。
    ///
    /// 若坐标越界则 panic。
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockId {
        self.data[Self::index(x, y, z)]
    }

    /// 设置局部坐标处的方块。
    ///
    /// 若坐标越界则 panic。
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, block: BlockId) {
        let idx = Self::index(x, y, z);
        let old = self.data[idx];
        self.data[idx] = block;
        if old == BlockId::AIR && block != BlockId::AIR {
            self.non_air_count += 1;
        } else if old != BlockId::AIR && block == BlockId::AIR {
            self.non_air_count -= 1;
        }
    }

    /// 用单个方块类型填充整个 Chunk。
    pub fn fill(&mut self, block: BlockId) {
        self.data = [block; CHUNK_VOLUME];
        self.non_air_count = if block == BlockId::AIR { 0 } else { CHUNK_VOLUME };
    }

    /// 统计非空气体素数量（返回缓存值，O(1)）。
    #[inline]
    pub fn count_non_air(&self) -> usize {
        self.non_air_count
    }

    /// 检查 chunk 是否全为空（所有方块均为 AIR）。
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.non_air_count == 0
    }

    /// 使用 Simplex + fbm 噪声 + MC 风格分层生成地形。
    ///
    /// 分层（自底向上）：
    ///   y == 0          → BEDROCK
    ///   y < h - 4       → STONE
    ///   y < h           → SOIL
    ///   y == h          → PLANT（草）
    ///   y > h           → AIR
    pub fn generate_terrain(
        &mut self,
        world_type: WorldType,
        max_terrain_height: i32,
        world_height_blocks: i32,
        noise_config: &noise::TerrainNoiseConfig,
    ) {
        let base_y = self.cy * CHUNK_SIZE as i32;
        for z in 0..CHUNK_SIZE {
            let wz = self.cz * CHUNK_SIZE as i32 + z as i32;
            for x in 0..CHUNK_SIZE {
                let wx = self.cx * CHUNK_SIZE as i32 + x as i32;

                match world_type {
                    WorldType::Flat => {
                        for y in 0..CHUNK_SIZE {
                            let wy = base_y + y as i32;
                            if wy == 0 {
                                self.set(x, y, z, BlockId::BEDROCK);
                            } else if wy == 1 {
                                self.set(x, y, z, BlockId::STONE);
                            } else if wy == 2 {
                                self.set(x, y, z, BlockId::SOIL);
                            } else if wy == 3 {
                                self.set(x, y, z, BlockId::PLANT);
                            } else {
                                self.set(x, y, z, BlockId::AIR);
                            }
                        }
                    }
                    WorldType::Nature => {
                        let h = if noise_config.octaves == 0 {
                            legacy_terrain_noise(wx as f32, wz as f32) * max_terrain_height as f32
                        } else {
                            noise::terrain_height_factor(wx as f32, wz as f32, noise_config)
                                * max_terrain_height as f32
                        };
                        // 按世界高度硬截断：世界顶部上方不能存在任何方块
                        let h = h.max(1.0).min((world_height_blocks - 1) as f32).round() as i32;
                        for y in 0..CHUNK_SIZE {
                            let wy = base_y + y as i32;
                            if wy == 0 {
                                self.set(x, y, z, BlockId::BEDROCK);
                            } else if wy < h - 4 {
                                self.set(x, y, z, BlockId::STONE);
                            } else if wy < h - 1 {
                                self.set(x, y, z, BlockId::SOIL);
                            } else if wy == h - 1 {
                                // 地表下一层：低海拔用沙子，高海拔用土壤
                                if h < max_terrain_height / 3 {
                                    self.set(x, y, z, BlockId::SAND);
                                } else {
                                    self.set(x, y, z, BlockId::SOIL);
                                }
                            } else if wy == h {
                                // 最顶层：低海拔沙子表面，高海拔草地
                                if h < max_terrain_height / 3 {
                                    self.set(x, y, z, BlockId::SAND);
                                } else {
                                    self.set(x, y, z, BlockId::PLANT);
                                }
                            } else {
                                self.set(x, y, z, BlockId::AIR);
                            }
                        }
                    }
                }
            }
        }
    }

    /// 遍历所有非空气方块及其局部坐标。
    ///
    /// TODO: 此方法较朴素；针对稀疏 Chunk 进行优化。
    pub fn iter_solid(&self) -> impl Iterator<Item = (usize, usize, usize, BlockId)> + '_ {
        self.data.iter().enumerate().filter_map(move |(i, &b)| {
            if b == BlockId::AIR {
                return None;
            }
            let x = i % CHUNK_SIZE;
            let y = (i / CHUNK_SIZE) % CHUNK_SIZE;
            let z = i / (CHUNK_SIZE * CHUNK_SIZE);
            Some((x, y, z, b))
        })
    }

    /// 对底层数据数组的原始访问。
    /// 供网格生成算法用于性能优化。
    #[inline]
    pub fn raw_data(&self) -> &[BlockId; CHUNK_VOLUME] {
        &self.data
    }
}

impl fmt::Debug for Chunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chunk")
            .field("cx", &self.cx)
            .field("cy", &self.cy)
            .field("cz", &self.cz)
            .field("lod", &self.lod)
            .field("solid_count", &self.iter_solid().count())
            .finish()
    }
}

/// 用于面剔除和邻居查询的方向。
///
/// TODO: 添加对角线方向用于环境光遮蔽法线。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    North, // +Z
    South, // -Z
    East,  // +X
    West,  // -X
    Up,    // +Y
    Down,  // -Y
}

impl Face {
    /// 全部六个主方向。
    pub const ALL: [Face; 6] = [
        Face::North,
        Face::South,
        Face::East,
        Face::West,
        Face::Up,
        Face::Down,
    ];

    /// TODO: 返回面法线向量（光照所需）。
    pub fn normal(&self) -> [i8; 3] {
        match self {
            Face::North => [0, 0, 1],
            Face::South => [0, 0, -1],
            Face::East => [1, 0, 0],
            Face::West => [-1, 0, 0],
            Face::Up => [0, 1, 0],
            Face::Down => [0, -1, 0],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORLD_CX: i32 = 8;
    const WORLD_CZ: i32 = 8;
    const WORLD_HEIGHT_BLOCKS: i32 = 256;
    const WORLD_CY: i32 = WORLD_HEIGHT_BLOCKS / CHUNK_SIZE as i32;
    const MAX_TERRAIN_HEIGHT: i32 = WORLD_HEIGHT_BLOCKS * 3 / 4;

    #[test]
    fn chunk_air_by_default() {
        let chunk = Chunk::new(0, 0, 0);
        assert_eq!(chunk.get(0, 0, 0), BlockId::AIR);
        assert_eq!(chunk.get(15, 15, 15), BlockId::AIR);
    }

    #[test]
    fn chunk_set_get() {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.set(5, 5, 5, BlockId::STONE);
        assert_eq!(chunk.get(5, 5, 5), BlockId::STONE);
    }

    #[test]
    fn chunk_fill() {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        assert_eq!(chunk.iter_solid().count(), CHUNK_VOLUME);
    }

    #[test]
    fn flat_terrain_layering() {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.generate_terrain(
            WorldType::Flat,
            192,
            256,
            &noise::TerrainNoiseConfig::default(),
        );
        // y=0 基岩
        assert_eq!(chunk.get(0, 0, 0), BlockId::BEDROCK);
        // y=1 石头
        assert_eq!(chunk.get(0, 1, 0), BlockId::STONE);
        // y=2 泥土
        assert_eq!(chunk.get(0, 2, 0), BlockId::SOIL);
        // y=3 草地
        assert_eq!(chunk.get(0, 3, 0), BlockId::PLANT);
        // y=4 空气
        assert_eq!(chunk.get(0, 4, 0), BlockId::AIR);
    }

    #[test]
    fn nature_terrain_height_limit() {
        let mut max_h = 0i32;
        for cz in 0..WORLD_CZ {
            for cx in 0..WORLD_CX {
                for cy in 0..WORLD_CY {
                    let mut chunk = Chunk::new(cx, cy, cz);
                    chunk.generate_terrain(
                        WorldType::Nature,
                        MAX_TERRAIN_HEIGHT,
                        WORLD_HEIGHT_BLOCKS,
                        &noise::TerrainNoiseConfig::default(),
                    );
                    for z in 0..CHUNK_SIZE {
                        for x in 0..CHUNK_SIZE {
                            for y in 0..CHUNK_SIZE {
                                let wy = cy * CHUNK_SIZE as i32 + y as i32;
                                let block = chunk.get(x, y, z);
                                if block != BlockId::AIR {
                                    max_h = max_h.max(wy);
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(
            max_h <= MAX_TERRAIN_HEIGHT,
            "max terrain height {} exceeds limit {}",
            max_h,
            MAX_TERRAIN_HEIGHT
        );
    }

    #[test]
    fn nature_terrain_has_bedrock() {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.generate_terrain(
            WorldType::Nature,
            192,
            256,
            &noise::TerrainNoiseConfig::default(),
        );
        // y=0 必须是基岩
        assert_eq!(chunk.get(0, 0, 0), BlockId::BEDROCK);
    }
}
