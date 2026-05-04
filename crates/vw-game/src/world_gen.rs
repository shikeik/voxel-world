//! 世界生成 — Chunk grid 生成与增量 meshing。

use vw_core::{Chunk, WorldType, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};
use vw_render_api::{mesh_to_data, ChunkHandle, Transform};

use crate::ChunkState;

/// 增量地形生成状态。
pub struct RegenState {
    chunk_grid: Vec<Vec<Vec<Chunk>>>,
    next_cy: i32,
    next_cz: i32,
    next_cx: i32,
}

/// 世界生成器。
pub struct WorldGenerator {
    regen_state: Option<RegenState>,
}

impl Default for WorldGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldGenerator {
    pub fn new() -> Self {
        Self { regen_state: None }
    }

    /// 生成完整世界（含 mesh）。
    pub fn generate(
        world_type: WorldType,
        config: &crate::GameConfig,
        perf: &mut crate::PerfStats,
    ) -> Vec<ChunkState> {
        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;

        let chunk_grid = build_chunk_grid(
            world_cx,
            world_cy,
            world_cz,
            world_type,
            config.max_terrain_height,
            config.world_height_blocks,
            &config.terrain_noise,
        );

        let total_chunks = (world_cx * world_cy * world_cz) as usize;
        let mut chunks = Vec::with_capacity(total_chunks);
        for cy in 0..world_cy {
            for cz in 0..world_cz {
                for cx in 0..world_cx {
                    let chunk = &chunk_grid[cy as usize][cz as usize][cx as usize];
                    let neighbors =
                        build_neighbors(&chunk_grid, cx, cy, cz, world_cx, world_cy, world_cz);
                    chunks.push(mesh_chunk_state(chunk, neighbors, cx, cy, cz, config.block_render_scale, perf));
                }
            }
        }

        chunks
    }

    /// 开始增量地形生成。立即生成地形数据（不耗时），meshing 分帧执行。
    pub fn start_regenerate(&mut self, world_type: WorldType, config: &crate::GameConfig) {
        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;

        let chunk_grid = build_chunk_grid(
            world_cx,
            world_cy,
            world_cz,
            world_type,
            config.max_terrain_height,
            config.world_height_blocks,
            &config.terrain_noise,
        );

        self.regen_state = Some(RegenState {
            chunk_grid,
            next_cy: 0,
            next_cz: 0,
            next_cx: 0,
        });
    }

    /// 增量生成一批 chunks 的 mesh。返回 `(已完成的数量, 总数量)`。
    /// 当返回 `done == total` 时，生成完成。
    pub fn regenerate_step(
        &mut self,
        chunks: &mut Vec<ChunkState>,
        config: &crate::GameConfig,
        batch_size: usize,
        perf: &mut crate::PerfStats,
    ) -> (usize, usize) {
        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;

        let Some(state) = &mut self.regen_state else {
            return (chunks.len(), chunks.len());
        };

        let total = (world_cx * world_cy * world_cz) as usize;
        let mut processed = 0;

        while processed < batch_size {
            let cy = state.next_cy;
            let cz = state.next_cz;
            let cx = state.next_cx;

            if cy >= world_cy {
                self.regen_state = None;
                return (total, total);
            }

            let chunk = &state.chunk_grid[cy as usize][cz as usize][cx as usize];
            let neighbors =
                build_neighbors(&state.chunk_grid, cx, cy, cz, world_cx, world_cy, world_cz);
            chunks.push(mesh_chunk_state(chunk, neighbors, cx, cy, cz, config.block_render_scale, perf));

            processed += 1;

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

        (chunks.len(), total)
    }

    /// 是否正在增量生成地形。
    pub fn is_regenerating(&self) -> bool {
        self.regen_state.is_some()
    }
}

fn build_chunk_grid(
    world_cx: i32,
    world_cy: i32,
    world_cz: i32,
    world_type: WorldType,
    max_terrain_height: i32,
    world_height_blocks: i32,
    noise_config: &vw_core::noise::TerrainNoiseConfig,
) -> Vec<Vec<Vec<Chunk>>> {
    let mut chunk_grid = Vec::with_capacity(world_cy as usize);
    for cy in 0..world_cy {
        let mut z_layer = Vec::with_capacity(world_cz as usize);
        for cz in 0..world_cz {
            let mut row = Vec::with_capacity(world_cx as usize);
            for cx in 0..world_cx {
                let mut chunk = Chunk::new(cx, cy, cz);
                chunk.generate_terrain(world_type, max_terrain_height, world_height_blocks, noise_config);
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
        if cz + 1 < world_cz {
            Some(&grid[cy as usize][(cz + 1) as usize][cx as usize])
        } else {
            None
        },
        if cz > 0 {
            Some(&grid[cy as usize][(cz - 1) as usize][cx as usize])
        } else {
            None
        },
        if cx + 1 < world_cx {
            Some(&grid[cy as usize][cz as usize][(cx + 1) as usize])
        } else {
            None
        },
        if cx > 0 {
            Some(&grid[cy as usize][cz as usize][(cx - 1) as usize])
        } else {
            None
        },
        if cy + 1 < world_cy {
            Some(&grid[(cy + 1) as usize][cz as usize][cx as usize])
        } else {
            None
        },
        if cy > 0 {
            Some(&grid[(cy - 1) as usize][cz as usize][cx as usize])
        } else {
            None
        },
    ]
}

fn mesh_chunk_state(
    chunk: &Chunk,
    neighbors: Neighbors<'_>,
    cx: i32,
    cy: i32,
    cz: i32,
    block_render_scale: f32,
    perf: &mut crate::PerfStats,
) -> ChunkState {
    let t0 = web_time::Instant::now();
    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
    perf.last_rebuild_ms = t0.elapsed().as_secs_f32() * 1000.0;
    let mesh_data = mesh_to_data(&mesh);
    let scale = block_render_scale;
    let transform = Transform {
        position: [
            (cx * CHUNK_SIZE as i32) as f32 * scale,
            (cy * CHUNK_SIZE as i32) as f32 * scale,
            (cz * CHUNK_SIZE as i32) as f32 * scale,
        ],
        scale: [scale, scale, scale],
        ..Default::default()
    };
    ChunkState {
        chunk: chunk.clone(),
        mesh_data,
        transform,
        render_handle: ChunkHandle(0),
    }
}
