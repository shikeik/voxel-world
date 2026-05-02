//! Voxel Core — Chunk data structures, block types, and generation algorithms.
//!
//! This crate is engine-agnostic. It defines the fundamental data model
//! that all rendering and meshing backends consume.
//!
//! TODO:
//! - Add LOD (Level of Detail) variants for distant chunks
//! - Add block metadata system (light emission, hardness, etc.)
//! - Add chunk dirty flags for incremental updates

pub mod config;

use std::fmt;
#[cfg(test)]
use config::*;
pub use config::CHUNK_SIZE;
pub use config::CHUNK_VOLUME;

/// A single block type.
///
/// TODO: Expand to a richer block registry with:
/// - Block properties (opaque, translucent, solid, liquid)
/// - Block state variants (orientation, powered, etc.)
/// - Runtime block registration for mods
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockId(pub u16);

impl BlockId {
    /// Air — the default empty block.
    pub const AIR: Self = Self(0);
    /// Soil / dirt.
    pub const SOIL: Self = Self(3);
    /// Stone.
    pub const STONE: Self = Self(4);
    /// Plant / grass surface.
    pub const PLANT: Self = Self(9);
    /// Bedrock — indestructible bottom layer.
    pub const BEDROCK: Self = Self(13);
}

impl fmt::Display for BlockId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Block({})", self.0)
    }
}

/// 地形生成模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorldType {
    /// 平坦地形：基岩 y=0, 石头 y=1, 泥土 y=2, 植物 y=3
    #[default]
    Flat,
    /// 自然地形：噪声生成，保留基岩层
    Nature,
}

/// vox-sandbox terrain noise (ported to Rust).
/// Returns a value in [0, 1] representing the relative terrain elevation.
fn terrain_noise(x: f32, z: f32) -> f32 {
    let n = (x * 0.05).sin() * 20.0
        + (z * 0.05).cos() * 20.0
        + (x * 0.01 + z * 0.01).sin() * 50.0
        + (x * 0.03 - z * 0.02).cos() * 15.0;
    // Normalize from theoretical range [-105, 105] to [0, 1]
    ((n + 105.0) / 210.0).clamp(0.0, 1.0)
}

/// Dense chunk storage: one BlockId per voxel in a 16³ grid.
///
/// TODO:
/// - Explore sparse representations (e.g. palette + RLE) for mostly-air chunks
/// - Add heightmap caching for surface queries
/// - Add per-block light levels
#[derive(Clone)]
pub struct Chunk {
    data: [BlockId; CHUNK_VOLUME],
    /// Chunk world-space origin (in chunk coordinates, not block coordinates).
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
    /// TODO: LOD level for this chunk (0 = full detail, higher = simplified)
    pub lod: u8,
}

impl Chunk {
    /// Create a new chunk filled with air.
    pub fn new(cx: i32, cy: i32, cz: i32) -> Self {
        Self {
            data: [BlockId::AIR; CHUNK_VOLUME],
            cx,
            cy,
            cz,
            lod: 0,
        }
    }

    /// Convert 3D block-local coordinates to flat index.
    #[inline]
    fn index(x: usize, y: usize, z: usize) -> usize {
        x + y * CHUNK_SIZE + z * CHUNK_SIZE * CHUNK_SIZE
    }

    /// Get the block at local coordinates.
    ///
    /// Panics if coordinates are out of bounds.
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockId {
        self.data[Self::index(x, y, z)]
    }

    /// Set the block at local coordinates.
    ///
    /// Panics if coordinates are out of bounds.
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, block: BlockId) {
        self.data[Self::index(x, y, z)] = block;
    }

    /// Fill the entire chunk with a single block type.
    pub fn fill(&mut self, block: BlockId) {
        self.data = [block; CHUNK_VOLUME];
    }

    /// Generate terrain using vox-sandbox noise + MC-style layering.
    ///
    /// Layering (from bottom up):
    ///   y == 0          → BEDROCK
    ///   y < h - 4       → STONE
    ///   y < h           → SOIL
    ///   y == h          → PLANT (grass)
    ///   y > h           → AIR
    pub fn generate_terrain(&mut self, world_type: WorldType, max_terrain_height: i32, world_height_blocks: i32) {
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
                        let h = terrain_noise(wx as f32, wz as f32) * max_terrain_height as f32;
                        // Hard clamp by world height: no block can exist above the world top
                        let h = h.max(1.0).min((world_height_blocks - 1) as f32).round() as i32;
                        for y in 0..CHUNK_SIZE {
                            let wy = base_y + y as i32;
                            if wy == 0 {
                                self.set(x, y, z, BlockId::BEDROCK);
                            } else if wy < h - 4 {
                                self.set(x, y, z, BlockId::STONE);
                            } else if wy < h {
                                self.set(x, y, z, BlockId::SOIL);
                            } else if wy == h {
                                self.set(x, y, z, BlockId::PLANT);
                            } else {
                                self.set(x, y, z, BlockId::AIR);
                            }
                        }
                    }
                }
            }
        }
    }

    /// Iterate over all non-air blocks with their local coordinates.
    ///
    /// TODO: This is naive; optimize for sparse chunks.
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

    /// Raw access to the underlying data array.
    /// Used by meshing algorithms for performance.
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

/// Direction for face culling and neighbor lookups.
///
/// TODO: Add diagonal directions for ambient occlusion normals.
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
    /// All six cardinal directions.
    pub const ALL: [Face; 6] = [
        Face::North,
        Face::South,
        Face::East,
        Face::West,
        Face::Up,
        Face::Down,
    ];

    /// TODO: Return face normal vector (needed for lighting).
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
        chunk.generate_terrain(WorldType::Flat, 192, 256);
        // y=0 BEDROCK
        assert_eq!(chunk.get(0, 0, 0), BlockId::BEDROCK);
        // y=1 STONE
        assert_eq!(chunk.get(0, 1, 0), BlockId::STONE);
        // y=2 SOIL
        assert_eq!(chunk.get(0, 2, 0), BlockId::SOIL);
        // y=3 PLANT
        assert_eq!(chunk.get(0, 3, 0), BlockId::PLANT);
        // y=4 AIR
        assert_eq!(chunk.get(0, 4, 0), BlockId::AIR);
    }

    #[test]
    fn nature_terrain_height_limit() {
        let mut max_h = 0i32;
        for cz in 0..WORLD_CZ {
            for cx in 0..WORLD_CX {
                for cy in 0..WORLD_CY {
                    let mut chunk = Chunk::new(cx, cy, cz);
                    chunk.generate_terrain(WorldType::Nature, MAX_TERRAIN_HEIGHT, WORLD_HEIGHT_BLOCKS);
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
        chunk.generate_terrain(WorldType::Nature, 192, 256);
        // y=0 必须是基岩
        assert_eq!(chunk.get(0, 0, 0), BlockId::BEDROCK);
    }
}
