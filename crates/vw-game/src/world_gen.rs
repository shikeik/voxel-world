//! 世界生成 — Chunk grid 生成与增量 meshing。

use std::sync::mpsc;
use vw_core::{Chunk, WorldType, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};

use crate::ChunkState;

// ------------------------------------------------------------------
// 世界生成器
// ------------------------------------------------------------------

/// 世界生成器。支持后台线程异步生成（桌面/安卓）或同步生成（WASM）。
pub struct WorldGenerator {
    /// 后台生成结果接收通道。
    receiver: Option<mpsc::Receiver<Vec<ChunkState>>>,
    /// 已收到但未上传的 chunk 列表。
    ready_chunks: Option<Vec<ChunkState>>,
    /// 预期总 chunk 数。
    expected_count: usize,
    /// 已取出的 chunk 数。
    uploaded_count: usize,
}

impl Default for WorldGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl WorldGenerator {
    pub fn new() -> Self {
        Self {
            receiver: None,
            ready_chunks: None,
            expected_count: 0,
            uploaded_count: 0,
        }
    }

    /// 同步生成完整世界（用于 CLI、测试或小世界）。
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
                    chunks.push(mesh_chunk_state(chunk, neighbors, perf));
                }
            }
        }

        chunks
    }

    /// 启动地形生成。
    ///
    /// - 非 WASM：在后台线程生成地形数据 + meshing，主线程不阻塞。
    /// - WASM：单线程环境，立即同步生成并存入 ready_chunks。
    pub fn start_generate(&mut self, world_type: WorldType, config: &crate::GameConfig) {
        self.ready_chunks = None;
        self.uploaded_count = 0;

        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;
        let total = (world_cx * world_cy * world_cz) as usize;
        self.expected_count = total;

        #[cfg(target_arch = "wasm32")]
        {
            // WASM 单线程：直接同步生成
            let mut perf = crate::PerfStats::new();
            let chunks = Self::generate(world_type, config, &mut perf);
            self.ready_chunks = Some(chunks);
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let max_terrain_height = config.max_terrain_height;
            let world_height_blocks = config.world_height_blocks;
            let noise_config = config.terrain_noise;

            let (tx, rx) = mpsc::channel();
            self.receiver = Some(rx);

            std::thread::spawn(move || {
                let chunk_grid = build_chunk_grid(
                    world_cx,
                    world_cy,
                    world_cz,
                    world_type,
                    max_terrain_height,
                    world_height_blocks,
                    &noise_config,
                );

                let mut chunks = Vec::with_capacity(total);
                for cy in 0..world_cy {
                    for cz in 0..world_cz {
                        for cx in 0..world_cx {
                            let chunk = &chunk_grid[cy as usize][cz as usize][cx as usize];
                            let neighbors =
                                build_neighbors(&chunk_grid, cx, cy, cz, world_cx, world_cy, world_cz);
                            chunks.push(mesh_chunk_state_no_perf(chunk, neighbors));
                        }
                    }
                }
                let _ = tx.send(chunks);
            });
        }
    }

    /// 检查后台线程是否完成。若完成，将结果移入 `ready_chunks`。
    ///
    /// 返回 `true` 表示后台已完成（无论是否已有 ready_chunks）。
    pub fn poll(&mut self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            return self.ready_chunks.is_some();
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.ready_chunks.is_some() {
                return true;
            }
            if let Some(rx) = &self.receiver {
                if let Ok(chunks) = rx.try_recv() {
                    self.ready_chunks = Some(chunks);
                    self.receiver = None;
                    return true;
                }
            }
            self.receiver.is_none()
        }
    }

    /// 从就绪队列头部取出一批 chunk（保持从底到顶的生成顺序）。
    ///
    /// 使用 `split_off` 实现 O(1) 批量切分，避免 `remove(0)` 的 O(n) 开销。
    pub fn take_batch(&mut self, batch_size: usize) -> Vec<ChunkState> {
        let Some(ref mut chunks) = self.ready_chunks else {
            return Vec::new();
        };
        let n = batch_size.min(chunks.len());
        let remaining = chunks.split_off(n); // chunks = 前 n 个
        let result = std::mem::take(chunks); // 拿走前 n 个
        *chunks = remaining;                 // 剩余放回
        self.uploaded_count += n;
        if chunks.is_empty() {
            self.ready_chunks = None;
        }
        result
    }

    /// 后台线程是否还在运行。
    pub fn is_running(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.receiver.is_some()
        }
    }

    /// 是否有已就绪但未取完的 chunk。
    pub fn has_ready(&self) -> bool {
        self.ready_chunks.is_some()
    }

    /// 是否还有生成工作在进行中（后台运行中 或 有未取完的 chunk）。
    pub fn is_regenerating(&self) -> bool {
        self.is_running() || self.has_ready()
    }

    /// 生成进度：(已取出, 总数)。
    pub fn progress(&self) -> (usize, usize) {
        (self.uploaded_count, self.expected_count)
    }
}

// ------------------------------------------------------------------
// 内部辅助
// ------------------------------------------------------------------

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
                chunk.generate_terrain(
                    world_type,
                    max_terrain_height,
                    world_height_blocks,
                    noise_config,
                );
                row.push(chunk);
            }
            z_layer.push(row);
        }
        chunk_grid.push(z_layer);
    }
    chunk_grid
}

fn mesh_chunk_state(
    chunk: &Chunk,
    neighbors: Neighbors<'_>,
    perf: &mut crate::PerfStats,
) -> ChunkState {
    if chunk.is_empty() {
        return ChunkState {
            chunk: chunk.clone(),
            mesh: None,
        };
    }
    let t0 = web_time::Instant::now();
    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
    perf.last_rebuild_ms = t0.elapsed().as_secs_f32() * 1000.0;
    ChunkState {
        chunk: chunk.clone(),
        mesh: Some(mesh),
    }
}

fn mesh_chunk_state_no_perf(chunk: &Chunk, neighbors: Neighbors<'_>) -> ChunkState {
    if chunk.is_empty() {
        return ChunkState {
            chunk: chunk.clone(),
            mesh: None,
        };
    }
    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
    ChunkState {
        chunk: chunk.clone(),
        mesh: Some(mesh),
    }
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
