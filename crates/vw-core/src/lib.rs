//! Voxel Core — Chunk data structures, block types, and generation algorithms.
//!
//! This crate is engine-agnostic. It defines the fundamental data model
//! that all rendering and meshing backends consume.
//!
//! TODO:
//! - Add LOD (Level of Detail) variants for distant chunks
//! - Add block metadata system (light emission, hardness, etc.)
//! - Add chunk dirty flags for incremental updates

use std::fmt;

/// Chunk dimensions. Standard Minecraft-style 16³.
pub const CHUNK_SIZE: usize = 16;
pub const CHUNK_VOLUME: usize = CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE;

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

/// vox-sandbox terrain noise (ported to Rust).
fn terrain_noise(x: f32, z: f32) -> f32 {
    (x * 0.05).sin() * 20.0
        + (z * 0.05).cos() * 20.0
        + (x * 0.01 + z * 0.01).sin() * 50.0
        + (x * 0.03 - z * 0.02).cos() * 15.0
        + 80.0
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
    pub fn generate_terrain(&mut self) {
        let base_y = self.cy * CHUNK_SIZE as i32;
        for z in 0..CHUNK_SIZE {
            let wz = self.cz * CHUNK_SIZE as i32 + z as i32;
            for x in 0..CHUNK_SIZE {
                let wx = self.cx * CHUNK_SIZE as i32 + x as i32;
                let h = terrain_noise(wx as f32, wz as f32);
                let h = h.max(1.0).round() as i32;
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
}
