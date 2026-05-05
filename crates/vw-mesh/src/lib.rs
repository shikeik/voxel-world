//! Voxel Mesh — 贪婪网格合并和网格生成算法。
//!
//! 此 crate 从 `voxel-core` 获取 `Chunk` 数据，并通过合并共面来生成优化的三角形网格。
//!
//! TODO:
//! - 添加逐方块面的纹理坐标生成
//! - 添加逐面法线向量用于光照
//! - 添加环境光遮蔽顶点着色

use vw_core::{BlockId, Chunk, Face, CHUNK_SIZE};

/// 网格中的单个顶点。
///
/// TODO:
/// - 为光照计算添加 `normal: [f32; 3]`
/// - 为纹理映射添加 `uv: [f32; 2]`
/// - 为环境光遮蔽添加 `ao: f32`
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// TODO: 用于纹理图集查找的方块 ID。
    pub block_id: u32,
}

/// 从 Chunk 生成的三角形网格。
#[derive(Debug, Default, Clone)]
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

/// 用于跨边界面剔除的邻居 Chunk。
///
/// 索引顺序：`[North, South, East, West, Up, Down]`，与 `Face::ALL` 匹配。
pub type Neighbors<'a> = [Option<&'a Chunk>; 6];

/// 贪婪网格合并：合并相邻共面以减少三角形数量。
///
/// 这是独立 Chunk（无邻居）的简单 API。
/// 边界面始终被视为暴露的。
///
/// 对于多 Chunk 世界，请使用 [`greedy_mesh_with_neighbors`]。
pub fn greedy_mesh(chunk: &Chunk) -> Mesh {
    greedy_mesh_with_neighbors(chunk, [None; 6])
}

/// 支持邻居感知的贪婪网格合并与面剔除。
///
/// 输入：一个 `Chunk`（16³ 个方块）+ 可选的邻居 Chunk。
/// 输出：一个使用索引渲染的合并面 `Mesh`。
///
/// 当为某个方向提供了邻居时，网格生成器会查询邻居在共享边界处的方块，
/// 以确定某个面是真正暴露的（应渲染）还是被邻居遮挡的（应剔除）。
///
/// 算法概述：
/// 1. 对 6 个面方向中的每一个，逐层扫描 Chunk。
/// 2. 在每一层内，对相同方块类型的暴露面执行 2D 贪婪矩形合并。
/// 3. 为每个合并后的矩形发出一个索引四边形（4 个顶点 + 6 个索引）。
///
/// TODO:
/// - 使用位掩码或积分图像优化区域合并
/// - 支持多材质网格的方块类型分组
/// - 生成与图集网格对齐的 UV 坐标
/// - 单独处理透明方块（透明邻居之间不进行面剔除）
pub fn greedy_mesh_with_neighbors(chunk: &Chunk, neighbors: Neighbors<'_>) -> Mesh {
    let mut mesh = Mesh::default();
    for face in Face::ALL {
        mesh_one_face(&mut mesh, chunk, neighbors[face as usize], face);
    }
    mesh
}

/// 为单个面方向生成 mesh。
///
/// 通用化 6 个面的扫描逻辑：外层遍历面法线轴，内层扫描另外两轴。
/// 用 `match face` 处理不同面的坐标映射差异。
fn mesh_one_face(mesh: &mut Mesh, chunk: &Chunk, neighbor: Option<&Chunk>, face: Face) {
    const S: usize = CHUNK_SIZE;
    for slice in 0..S {
        let mut grid = [[BlockId::AIR; S]; S];
        for (a, row) in grid.iter_mut().enumerate() {
            for (b, cell) in row.iter_mut().enumerate() {
                let (x, y, z) = match face {
                    Face::North | Face::South => (b, a, slice),
                    Face::East | Face::West => (slice, a, b),
                    Face::Up | Face::Down => (b, slice, a),
                };
                let block_id = chunk.get(x, y, z);
                if block_id == BlockId::AIR {
                    continue;
                }
                let exposed = match face {
                    Face::North => {
                        if slice == S - 1 {
                            neighbor.map_or(true, |n| n.get(b, a, 0) == BlockId::AIR)
                        } else {
                            chunk.get(b, a, slice + 1) == BlockId::AIR
                        }
                    }
                    Face::South => {
                        if slice == 0 {
                            neighbor.map_or(true, |n| n.get(b, a, S - 1) == BlockId::AIR)
                        } else {
                            chunk.get(b, a, slice - 1) == BlockId::AIR
                        }
                    }
                    Face::East => {
                        if slice == S - 1 {
                            neighbor.map_or(true, |n| n.get(0, a, b) == BlockId::AIR)
                        } else {
                            chunk.get(slice + 1, a, b) == BlockId::AIR
                        }
                    }
                    Face::West => {
                        if slice == 0 {
                            neighbor.map_or(true, |n| n.get(S - 1, a, b) == BlockId::AIR)
                        } else {
                            chunk.get(slice - 1, a, b) == BlockId::AIR
                        }
                    }
                    Face::Up => {
                        if slice == S - 1 {
                            neighbor.map_or(true, |n| n.get(b, 0, a) == BlockId::AIR)
                        } else {
                            chunk.get(b, slice + 1, a) == BlockId::AIR
                        }
                    }
                    Face::Down => {
                        if slice == 0 {
                            neighbor.map_or(true, |n| n.get(b, S - 1, a) == BlockId::AIR)
                        } else {
                            chunk.get(b, slice - 1, a) == BlockId::AIR
                        }
                    }
                };
                if exposed {
                    *cell = block_id;
                }
            }
        }
        greedy_merge_2d(&mut grid, |u, v, w, h, block| match face {
            Face::North => emit_indexed_quad(mesh, u, v, slice, w, h, Face::North, block),
            Face::South => emit_indexed_quad(mesh, u, v, slice, w, h, Face::South, block),
            Face::East => emit_indexed_quad(mesh, slice, v, u, w, h, Face::East, block),
            Face::West => emit_indexed_quad(mesh, slice, v, u, w, h, Face::West, block),
            Face::Up => emit_indexed_quad(mesh, u, slice, v, w, h, Face::Up, block),
            Face::Down => emit_indexed_quad(mesh, u, slice, v, w, h, Face::Down, block),
        });
    }
}

/// 单层上的 2D 贪婪矩形合并。
///
/// 从左到右、从上到下扫描行。在每个未访问的暴露单元格处，
/// 尽可能扩展宽度，然后尽可能扩展高度，
/// 标记该矩形已消费，并通过 `emit` 发出。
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
            // 扩展宽度（同一行）
            let mut w = 1;
            while x + w < S && grid[y][x + w] == block {
                w += 1;
            }
            // 扩展高度（整行必须匹配）
            let mut h = 1;
            'expand_h: while y + h < S {
                for dx in 0..w {
                    if grid[y + h][x + dx] != block {
                        break 'expand_h;
                    }
                }
                h += 1;
            }
            // 标记已消费
            for dy in 0..h {
                for dx in 0..w {
                    grid[y + dy][x + dx] = BlockId::AIR;
                }
            }
            emit(x, y, w, h, block);
        }
    }
}

/// 向网格发出单个索引四边形（4 个顶点 + 6 个索引）。
///
/// TODO:
/// - 为纹理图集生成正确的 UV
/// - 添加逐顶点法线
#[allow(clippy::too_many_arguments)]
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
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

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
                Vertex {
                    position: [x0, y0, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, y0, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, y1, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x0, y1, zf],
                    normal,
                    block_id: bid,
                },
            ]);
        }
        Face::South => {
            let x0 = x as f32;
            let y0 = y as f32;
            let x1 = (x + w) as f32;
            let y1 = (y + h) as f32;
            let zf = z as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    position: [x1, y0, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x0, y0, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x0, y1, zf],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, y1, zf],
                    normal,
                    block_id: bid,
                },
            ]);
        }
        Face::East => {
            let y0 = y as f32;
            let z0 = z as f32;
            let y1 = (y + h) as f32;
            let z1 = (z + w) as f32;
            let xf = (x + 1) as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    position: [xf, y0, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y1, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y1, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y0, z1],
                    normal,
                    block_id: bid,
                },
            ]);
        }
        Face::West => {
            let y0 = y as f32;
            let z0 = z as f32;
            let y1 = (y + h) as f32;
            let z1 = (z + w) as f32;
            let xf = x as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    position: [xf, y0, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y1, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y1, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [xf, y0, z0],
                    normal,
                    block_id: bid,
                },
            ]);
        }
        Face::Up => {
            let x0 = x as f32;
            let z0 = z as f32;
            let x1 = (x + w) as f32;
            let z1 = (z + h) as f32;
            let yf = (y + 1) as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    position: [x0, yf, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x0, yf, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, yf, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, yf, z0],
                    normal,
                    block_id: bid,
                },
            ]);
        }
        Face::Down => {
            let x0 = x as f32;
            let z0 = z as f32;
            let x1 = (x + w) as f32;
            let z1 = (z + h) as f32;
            let yf = y as f32;
            mesh.vertices.extend_from_slice(&[
                Vertex {
                    position: [x0, yf, z1],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x0, yf, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, yf, z0],
                    normal,
                    block_id: bid,
                },
                Vertex {
                    position: [x1, yf, z1],
                    normal,
                    block_id: bid,
                },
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
        // 一个完全实心的 Chunk 有 6 个暴露面。
        // 使用贪婪合并后，每个面是一个 16×16 的四边形。
        // 6 个四边形 × 4 个顶点 = 24 个顶点
        // 6 个四边形 × 6 个索引 = 36 个索引
        // 6 个四边形 × 2 个三角形 = 12 个三角形
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.indices.len(), 36);
        assert_eq!(mesh.triangle_count(), 12);
    }

    #[test]
    fn adjacent_solid_chunks_cull_shared_face() {
        // 两个沿 +Z（北）并排放置的实心 Chunk
        let mut chunk_a = Chunk::new(0, 0, 0);
        chunk_a.fill(BlockId::STONE);
        let mut chunk_b = Chunk::new(0, 0, 1);
        chunk_b.fill(BlockId::STONE);

        // chunk_a 以 chunk_b 作为其北邻居
        let neighbors: Neighbors<'_> = [Some(&chunk_b), None, None, None, None, None];
        let mesh_a = greedy_mesh_with_neighbors(&chunk_a, neighbors);

        // chunk_a 应该只有 5 个暴露面（北面被 chunk_b 剔除）
        // 5 quads × 4 vertices = 20 vertices
        assert_eq!(
            mesh_a.vertex_count(),
            20,
            "chunk_a North face should be culled by neighbor"
        );
        assert_eq!(mesh_a.triangle_count(), 10);

        // chunk_b 以 chunk_a 作为其南邻居
        let neighbors: Neighbors<'_> = [None, Some(&chunk_a), None, None, None, None];
        let mesh_b = greedy_mesh_with_neighbors(&chunk_b, neighbors);

        // chunk_b 应该只有 5 个暴露面（南面被 chunk_a 剔除）
        assert_eq!(
            mesh_b.vertex_count(),
            20,
            "chunk_b South face should be culled by neighbor"
        );
        assert_eq!(mesh_b.triangle_count(), 10);
    }

    #[test]
    fn neighbor_air_exposes_face() {
        // 空气邻居的实心 Chunk —— 面应该暴露
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let air_neighbor = Chunk::new(0, 0, 1); // 默认全为空气

        let neighbors: Neighbors<'_> = [Some(&air_neighbor), None, None, None, None, None];
        let mesh = greedy_mesh_with_neighbors(&chunk, neighbors);

        // 空气邻居意味着北面仍然暴露：6 个面 = 24 个顶点
        assert_eq!(
            mesh.vertex_count(),
            24,
            "face to air neighbor should still be exposed"
        );
        assert_eq!(mesh.triangle_count(), 12);
    }
}
