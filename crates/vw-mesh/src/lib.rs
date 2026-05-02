//! Voxel Mesh — Greedy meshing and mesh generation algorithms.
//!
//! This crate takes `Chunk` data from `voxel-core` and produces
//! optimized triangle meshes by merging coplanar faces.
//!
//! TODO:
//! - Add texture coordinate generation per block face
//! - Add per-face normal vectors for lighting
//! - Add ambient occlusion vertex coloring

use vw_core::{BlockId, Chunk, CHUNK_SIZE, Face};

/// A single vertex in the mesh.
///
/// TODO:
/// - Add `normal: [f32; 3]` for lighting calculations
/// - Add `uv: [f32; 2]` for texture mapping
/// - Add `ao: f32` for ambient occlusion
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// TODO: Block ID for texture atlas lookup.
    pub block_id: u32,
}

/// A triangle mesh produced from a chunk.
#[derive(Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// Neighbor chunks for cross-boundary face culling.
///
/// Index order: `[North, South, East, West, Up, Down]` matching `Face::ALL`.
pub type Neighbors<'a> = [Option<&'a Chunk>; 6];

/// Greedy meshing: merge adjacent coplanar faces to reduce triangle count.
///
/// This is the simple API for standalone chunks (no neighbors).
/// Boundary faces are always considered exposed.
///
/// For multi-chunk worlds, use [`greedy_mesh_with_neighbors`].
pub fn greedy_mesh(chunk: &Chunk) -> Mesh {
    greedy_mesh_with_neighbors(chunk, [None; 6])
}

/// Greedy meshing with neighbor-aware face culling.
///
/// Input: a `Chunk` (16³ blocks) + optional neighbor chunks.
/// Output: a `Mesh` with merged faces using indexed rendering.
///
/// When a neighbor is provided for a given direction, the mesher will
/// query the neighbor's blocks at the shared boundary to determine
/// whether a face is truly exposed (and should be rendered) or
/// occluded by the neighbor (and should be culled).
///
/// Algorithm overview:
/// 1. For each of the 6 face directions, scan the chunk layer by layer.
/// 2. Within each layer, perform 2D greedy rectangle merging on exposed faces
///    of the same block type.
/// 3. Emit one indexed quad (4 vertices + 6 indices) per merged rectangle.
///
/// TODO:
/// - Optimize with bitmasks or integral images for faster region merging
/// - Support block type grouping for multi-material meshes
/// - Generate UV coordinates aligned to atlas grid
/// - Handle transparent blocks separately (no face culling between transparent neighbors)
pub fn greedy_mesh_with_neighbors(chunk: &Chunk, neighbors: Neighbors<'_>) -> Mesh {
    let mut mesh = Mesh::default();
    const S: usize = CHUNK_SIZE;

    // North (+Z)
    let north_neighbor = neighbors[0];
    for z in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for y in 0..S {
            for x in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if z == S - 1 {
                    north_neighbor.map_or(true, |n| n.get(x, y, 0) == BlockId::AIR)
                } else {
                    chunk.get(x, y, z + 1) == BlockId::AIR
                };
                if exposed {
                    grid[y][x] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |x, y, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::North, block);
        });
    }

    // South (-Z)
    let south_neighbor = neighbors[1];
    for z in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for y in 0..S {
            for x in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if z == 0 {
                    south_neighbor.map_or(true, |n| n.get(x, y, S - 1) == BlockId::AIR)
                } else {
                    chunk.get(x, y, z - 1) == BlockId::AIR
                };
                if exposed {
                    grid[y][x] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |x, y, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::South, block);
        });
    }

    // East (+X)
    let east_neighbor = neighbors[2];
    for x in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for y in 0..S {
            for z in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if x == S - 1 {
                    east_neighbor.map_or(true, |n| n.get(0, y, z) == BlockId::AIR)
                } else {
                    chunk.get(x + 1, y, z) == BlockId::AIR
                };
                if exposed {
                    grid[y][z] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |z, y, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::East, block);
        });
    }

    // West (-X)
    let west_neighbor = neighbors[3];
    for x in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for y in 0..S {
            for z in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if x == 0 {
                    west_neighbor.map_or(true, |n| n.get(S - 1, y, z) == BlockId::AIR)
                } else {
                    chunk.get(x - 1, y, z) == BlockId::AIR
                };
                if exposed {
                    grid[y][z] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |z, y, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::West, block);
        });
    }

    // Up (+Y)
    let up_neighbor = neighbors[4];
    for y in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for z in 0..S {
            for x in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if y == S - 1 {
                    up_neighbor.map_or(true, |n| n.get(x, 0, z) == BlockId::AIR)
                } else {
                    chunk.get(x, y + 1, z) == BlockId::AIR
                };
                if exposed {
                    grid[z][x] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |x, z, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::Up, block);
        });
    }

    // Down (-Y)
    let down_neighbor = neighbors[5];
    for y in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for z in 0..S {
            for x in 0..S {
                let b = chunk.get(x, y, z);
                if b == BlockId::AIR {
                    continue;
                }
                let exposed = if y == 0 {
                    down_neighbor.map_or(true, |n| n.get(x, S - 1, z) == BlockId::AIR)
                } else {
                    chunk.get(x, y - 1, z) == BlockId::AIR
                };
                if exposed {
                    grid[z][x] = b;
                }
            }
        }
        greedy_merge_2d(&mut grid, |x, z, w, h, block| {
            emit_indexed_quad(&mut mesh, x, y, z, w, h, Face::Down, block);
        });
    }

    mesh
}

/// 2D greedy rectangle merge on a single slice.
///
/// Scans rows left-to-right, top-to-bottom. At each unvisited exposed cell,
/// expands width as far as possible, then height as far as possible,
/// marks the rectangle consumed, and emits it via `emit`.
fn greedy_merge_2d(
    grid: &mut [[BlockId; CHUNK_SIZE]; CHUNK_SIZE],
    mut emit: impl FnMut(usize, usize, usize, usize, BlockId),
) {
    const S: usize = CHUNK_SIZE;
    for y in 0..S {
        for x in 0..S {
            let block = grid[y][x];
            if block == BlockId::AIR {
                continue;
            }
            // Expand width (same row)
            let mut w = 1;
            while x + w < S && grid[y][x + w] == block {
                w += 1;
            }
            // Expand height (full width must match)
            let mut h = 1;
            'expand_h: while y + h < S {
                for dx in 0..w {
                    if grid[y + h][x + dx] != block {
                        break 'expand_h;
                    }
                }
                h += 1;
            }
            // Mark consumed
            for dy in 0..h {
                for dx in 0..w {
                    grid[y + dy][x + dx] = BlockId::AIR;
                }
            }
            emit(x, y, w, h, block);
        }
    }
}

/// Emit a single indexed quad (4 vertices + 6 indices) into the mesh.
///
/// TODO:
/// - Generate proper UVs for texture atlas
/// - Add per-vertex normals
fn emit_indexed_quad(
    mesh: &mut Mesh,
    x: usize,
    y: usize,
    z: usize,
    w: usize,
    h: usize,
    face: Face,
    block: BlockId,
) {
    let bid = block.0 as u32;
    let base = mesh.vertices.len() as u32;
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

    let n = face.normal();
    let normal = [n[0] as f32, n[1] as f32, n[2] as f32];

    match face {
        Face::North => {
            let x0 = x as f32;
            let y0 = y as f32;
            let x1 = (x + w) as f32;
            let y1 = (y + h) as f32;
            let zf = (z + 1) as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [x0, y0, zf], normal, block_id: bid },
                Vertex { position: [x1, y0, zf], normal, block_id: bid },
                Vertex { position: [x1, y1, zf], normal, block_id: bid },
                Vertex { position: [x0, y1, zf], normal, block_id: bid },
            ]);
        }
        Face::South => {
            let x0 = x as f32;
            let y0 = y as f32;
            let x1 = (x + w) as f32;
            let y1 = (y + h) as f32;
            let zf = z as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [x1, y0, zf], normal, block_id: bid },
                Vertex { position: [x0, y0, zf], normal, block_id: bid },
                Vertex { position: [x0, y1, zf], normal, block_id: bid },
                Vertex { position: [x1, y1, zf], normal, block_id: bid },
            ]);
        }
        Face::East => {
            let y0 = y as f32;
            let z0 = z as f32;
            let y1 = (y + h) as f32;
            let z1 = (z + w) as f32;
            let xf = (x + 1) as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [xf, y0, z0], normal, block_id: bid },
                Vertex { position: [xf, y1, z0], normal, block_id: bid },
                Vertex { position: [xf, y1, z1], normal, block_id: bid },
                Vertex { position: [xf, y0, z1], normal, block_id: bid },
            ]);
        }
        Face::West => {
            let y0 = y as f32;
            let z0 = z as f32;
            let y1 = (y + h) as f32;
            let z1 = (z + w) as f32;
            let xf = x as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [xf, y0, z1], normal, block_id: bid },
                Vertex { position: [xf, y1, z1], normal, block_id: bid },
                Vertex { position: [xf, y1, z0], normal, block_id: bid },
                Vertex { position: [xf, y0, z0], normal, block_id: bid },
            ]);
        }
        Face::Up => {
            let x0 = x as f32;
            let z0 = z as f32;
            let x1 = (x + w) as f32;
            let z1 = (z + h) as f32;
            let yf = (y + 1) as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [x0, yf, z0], normal, block_id: bid },
                Vertex { position: [x0, yf, z1], normal, block_id: bid },
                Vertex { position: [x1, yf, z1], normal, block_id: bid },
                Vertex { position: [x1, yf, z0], normal, block_id: bid },
            ]);
        }
        Face::Down => {
            let x0 = x as f32;
            let z0 = z as f32;
            let x1 = (x + w) as f32;
            let z1 = (z + h) as f32;
            let yf = y as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex { position: [x0, yf, z1], normal, block_id: bid },
                Vertex { position: [x0, yf, z0], normal, block_id: bid },
                Vertex { position: [x1, yf, z0], normal, block_id: bid },
                Vertex { position: [x1, yf, z1], normal, block_id: bid },
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_chunk_empty_mesh() {
        let chunk = Chunk::new(0, 0, 0);
        let mesh = greedy_mesh(&chunk);
        assert!(mesh.is_empty());
    }

    #[test]
    fn solid_chunk_has_faces() {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let mesh = greedy_mesh(&chunk);
        // A fully solid chunk has 6 exposed faces.
        // With greedy merging, each face is one 16×16 quad.
        // 6 quads × 4 vertices = 24 vertices
        // 6 quads × 6 indices = 36 indices
        // 6 quads × 2 triangles = 12 triangles
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.triangle_count(), 12);
    }

    #[test]
    fn adjacent_solid_chunks_cull_shared_face() {
        // Two solid chunks side-by-side along +Z (North)
        let mut chunk_a = Chunk::new(0, 0, 0);
        chunk_a.fill(BlockId::STONE);
        let mut chunk_b = Chunk::new(0, 0, 1);
        chunk_b.fill(BlockId::STONE);

        // chunk_a with chunk_b as its North neighbor
        let neighbors: Neighbors<'_> = [Some(&chunk_b), None, None, None, None, None];
        let mesh_a = greedy_mesh_with_neighbors(&chunk_a, neighbors);

        // chunk_a should only have 5 exposed faces (North face culled by chunk_b)
        // 5 quads × 4 vertices = 20 vertices
        assert_eq!(mesh_a.vertex_count(), 20, "chunk_a North face should be culled by neighbor");
        assert_eq!(mesh_a.triangle_count(), 10);

        // chunk_b with chunk_a as its South neighbor
        let neighbors: Neighbors<'_> = [None, Some(&chunk_a), None, None, None, None];
        let mesh_b = greedy_mesh_with_neighbors(&chunk_b, neighbors);

        // chunk_b should only have 5 exposed faces (South face culled by chunk_a)
        assert_eq!(mesh_b.vertex_count(), 20, "chunk_b South face should be culled by neighbor");
        assert_eq!(mesh_b.triangle_count(), 10);
    }

    #[test]
    fn neighbor_air_exposes_face() {
        // Solid chunk with air neighbor — face should be exposed
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let air_neighbor = Chunk::new(0, 0, 1); // all air by default

        let neighbors: Neighbors<'_> = [Some(&air_neighbor), None, None, None, None, None];
        let mesh = greedy_mesh_with_neighbors(&chunk, neighbors);

        // Air neighbor means North face is still exposed: 6 faces = 24 vertices
        assert_eq!(mesh.vertex_count(), 24, "face to air neighbor should still be exposed");
        assert_eq!(mesh.triangle_count(), 12);
    }
}
