//! Voxel Mesh — Greedy meshing and mesh generation algorithms.
//!
//! This crate takes `Chunk` data from `voxel-core` and produces
//! optimized triangle meshes by merging coplanar faces.
//!
//! TODO:
//! - Add texture coordinate generation per block face
//! - Add per-face normal vectors for lighting
//! - Implement quad-based output (currently triangle-only)
//! - Add ambient occlusion vertex coloring

use voxel_core::{BlockId, Chunk, CHUNK_SIZE, Face};

/// A single vertex in the mesh.
///
/// TODO:
/// - Add `normal: [f32; 3]` for lighting calculations
/// - Add `uv: [f32; 2]` for texture mapping
/// - Add `ao: f32` for ambient occlusion
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    /// TODO: Block ID for texture atlas lookup.
    pub block_id: u16,
}

/// A triangle mesh produced from a chunk.
///
/// TODO: Support index buffers to reduce vertex duplication.
#[derive(Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    // TODO: Add `indices: Vec<u32>` for indexed rendering.
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.vertices.len() / 3
    }
}

/// Greedy meshing: merge adjacent coplanar faces to reduce triangle count.
///
/// Input: a `Chunk` (16³ blocks).
/// Output: a `Mesh` with merged faces.
///
/// Algorithm overview:
/// 1. For each of the 6 face directions, scan the chunk layer by layer.
/// 2. Within each layer, find rectangular regions of exposed faces
///    with the same block type.
/// 3. Emit one quad (2 triangles = 4 vertices) per merged region.
///
/// TODO:
/// - Optimize with bitmasks or integral images for faster region merging
/// - Support block type grouping for multi-material meshes
/// - Generate UV coordinates aligned to atlas grid
/// - Handle transparent blocks separately (no face culling between transparent neighbors)
pub fn greedy_mesh(chunk: &Chunk) -> Mesh {
    let mut mesh = Mesh::default();

    // Simple approach: for each face direction, scan each slice,
    // find contiguous same-block regions, emit quads.
    // For now, we emit per-block faces (naive — will be greedy later).

    for face in Face::ALL {
        match face {
            Face::North => {
                for z in 0..CHUNK_SIZE {
                    for y in 0..CHUNK_SIZE {
                        let mut x = 0;
                        while x < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                x += 1;
                                continue;
                            }
                            // TODO: Check neighbor chunk / boundary for face culling
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            x += w;
                        }
                    }
                }
            }
            Face::South => {
                for z in 0..CHUNK_SIZE {
                    for y in 0..CHUNK_SIZE {
                        let mut x = 0;
                        while x < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                x += 1;
                                continue;
                            }
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            x += w;
                        }
                    }
                }
            }
            Face::East => {
                for x in 0..CHUNK_SIZE {
                    for y in 0..CHUNK_SIZE {
                        let mut z = 0;
                        while z < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                z += 1;
                                continue;
                            }
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            z += w;
                        }
                    }
                }
            }
            Face::West => {
                for x in 0..CHUNK_SIZE {
                    for y in 0..CHUNK_SIZE {
                        let mut z = 0;
                        while z < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                z += 1;
                                continue;
                            }
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            z += w;
                        }
                    }
                }
            }
            Face::Up => {
                for y in 0..CHUNK_SIZE {
                    for z in 0..CHUNK_SIZE {
                        let mut x = 0;
                        while x < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                x += 1;
                                continue;
                            }
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            x += w;
                        }
                    }
                }
            }
            Face::Down => {
                for y in 0..CHUNK_SIZE {
                    for z in 0..CHUNK_SIZE {
                        let mut x = 0;
                        while x < CHUNK_SIZE {
                            let block = chunk.get(x, y, z);
                            if block == BlockId::AIR {
                                x += 1;
                                continue;
                            }
                            let (w, h) = find_rect(chunk, x, y, z, face, block);
                            emit_quad(&mut mesh, x, y, z, w, h, face, block);
                            x += w;
                        }
                    }
                }
            }
        }
    }

    mesh
}

/// Find the largest rectangle starting at (x, y, z) with the same block type
/// and exposed face. Returns (width, height) in the face's local 2D axes.
///
/// TODO: This is a naive greedy implementation.
///       Optimize with sweep-line or bitmask union-find.
fn find_rect(
    chunk: &Chunk,
    x: usize,
    y: usize,
    z: usize,
    face: Face,
    block: BlockId,
) -> (usize, usize) {
    // For a true greedy mesher, scan outward to find max rectangle.
    // For this skeleton, return (1, 1) — per-block quads.
    // The loop callers will advance and re-merge naturally
    // once this function is fully implemented.
    let _ = (chunk, x, y, z, face, block);
    (1, 1)
}

/// Emit a single quad (2 triangles = 4 vertices? no — 6 vertices for now,
/// non-indexed) into the mesh.
///
/// TODO:
/// - Switch to indexed rendering (4 verts + 6 indices per quad)
/// - Generate proper UVs for texture atlas
/// - Add per-vertex normals
fn emit_quad(
    mesh: &mut Mesh,
    x: usize,
    y: usize,
    z: usize,
    w: usize,
    h: usize,
    face: Face,
    block: BlockId,
) {
    let x0 = x as f32;
    let y0 = y as f32;
    let z0 = z as f32;
    let x1 = (x + w) as f32;
    let y1 = (y + h) as f32;
    let z1 = (z + 1) as f32;
    // z1 is placeholder — actual bounds depend on face orientation

    let bid = block.0;

    match face {
        Face::North => {
            // Face at +Z
            let verts = [
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y1, z1],
                [x1, y1, z1],
                [x0, y1, z1],
                [x0, y0, z1],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
        }
        Face::South => {
            // Face at -Z
            let verts = [
                [x1, y0, z0],
                [x0, y0, z0],
                [x0, y1, z0],
                [x0, y1, z0],
                [x1, y1, z0],
                [x1, y0, z0],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
        }
        Face::East => {
            // Face at +X
            let verts = [
                [x1, y0, z0],
                [x1, y1, z0],
                [x1, y1, z1],
                [x1, y1, z1],
                [x1, y0, z1],
                [x1, y0, z0],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
        }
        Face::West => {
            // Face at -X
            let verts = [
                [x0, y0, z1],
                [x0, y1, z1],
                [x0, y1, z0],
                [x0, y1, z0],
                [x0, y0, z0],
                [x0, y0, z1],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
        }
        Face::Up => {
            // Face at +Y
            let verts = [
                [x0, y1, z0],
                [x0, y1, z1],
                [x1, y1, z1],
                [x1, y1, z1],
                [x1, y1, z0],
                [x0, y1, z0],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
        }
        Face::Down => {
            // Face at -Y
            let verts = [
                [x0, y0, z1],
                [x0, y0, z0],
                [x1, y0, z0],
                [x1, y0, z0],
                [x1, y0, z1],
                [x0, y0, z1],
            ];
            for v in verts {
                mesh.vertices.push(Vertex {
                    position: v,
                    block_id: bid,
                });
            }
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
        // A fully solid chunk has 6 faces per block × 4096 blocks × 6 verts per face
        // = 147,456 vertices (non-indexed, no face culling yet)
        assert_eq!(mesh.vertex_count(), 147_456);
        assert_eq!(mesh.triangle_count(), 49_152);
    }
}
