//! 世界生成 — Chunk grid 生成与双轨重建（Fast Track + Quality Track）。

use std::collections::HashMap;
use std::sync::mpsc;
use vw_core::{Chunk, WorldType, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};

use crate::{ChunkState, WorldGenConfig};

// 平台特定：后台线程优先级设置
#[cfg(windows)]
extern "system" {
    fn GetCurrentThread() -> *mut std::ffi::c_void;
    fn SetThreadPriority(hThread: *mut std::ffi::c_void, nPriority: i32) -> i32;
}
#[cfg(windows)]
const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;

#[cfg(unix)]
extern "C" {
    fn nice(inc: i32) -> i32;
}

// ------------------------------------------------------------------
// 世界生成器
// ------------------------------------------------------------------

/// 世界生成器。支持后台线程双轨异步生成（桌面/安卓）或同步生成（WASM）。
pub struct WorldGenerator {
    /// 后台生成结果接收通道（Option<Vec<ChunkState>> = batch, None = 完成）。
    receiver: Option<mpsc::Receiver<Option<Vec<ChunkState>>>>,
    /// 已收到但未取出的 batch 队列。
    ready_batches: Vec<Vec<ChunkState>>,
    /// 是否已收到 Complete 信号。
    is_complete: bool,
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
            ready_batches: Vec::new(),
            is_complete: false,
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
    /// 固定世界：全量生成。
    /// 动态世界：预生成玩家附近核心区域（半径 4 chunks 的球），远处由主循环按需加载。
    pub fn start_generate(&mut self, world_type: WorldType, config: &crate::GameConfig) {
        self.ready_batches.clear();
        self.is_complete = false;
        self.uploaded_count = 0;

        let origin_cx = config.world_gen.origin_x.div_euclid(CHUNK_SIZE as i32);
        let origin_cy = config.world_gen.origin_y.div_euclid(CHUNK_SIZE as i32);
        let origin_cz = config.world_gen.origin_z.div_euclid(CHUNK_SIZE as i32);

        // 动态世界模式：预生成核心区域（半径 4 chunks ≈ 256 个 chunk），
        // 让玩家立即可玩，远处由 consume_pending_chunks 按需加载。
        if config.world_gen.is_dynamic {
            let core_radius = 4i32;
            let mut chunks = Vec::with_capacity(300);
            for dx in -core_radius..=core_radius {
                for dy in -core_radius..=core_radius {
                    for dz in -core_radius..=core_radius {
                        if dx * dx + dy * dy + dz * dz <= core_radius * core_radius {
                            chunks.push((origin_cx + dx, origin_cy + dy, origin_cz + dz));
                        }
                    }
                }
            }
            self.expected_count = chunks.len();
            self.generate_chunks_internal(
                chunks,
                origin_cx,
                origin_cy,
                origin_cz,
                world_type,
                config,
            );
            return;
        }

        // 固定世界模式：全量生成，以 (0,0) 为中心向 ± 扩散
        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;
        let total = (world_cx * world_cy * world_cz) as usize;
        self.expected_count = total;

        let x_min = -world_cx / 2;
        let z_min = -world_cz / 2;
        let mut chunks = Vec::with_capacity(total);
        for cx in x_min..x_min + world_cx {
            for cz in z_min..z_min + world_cz {
                for cy in 0..world_cy {
                    chunks.push((cx, cy, cz));
                }
            }
        }

        self.generate_chunks_internal(
            chunks,
            origin_cx,
            origin_cy,
            origin_cz,
            world_type,
            config,
        );
    }

    /// 按需生成指定 chunk 列表（动态无限世界）。
    /// 若后台线程正忙，返回 false，调用方应等待下次帧再试。
    pub fn generate_chunks(
        &mut self,
        chunks: Vec<(i32, i32, i32)>,
        world_type: WorldType,
        config: &crate::GameConfig,
    ) -> bool {
        if chunks.is_empty() {
            return true;
        }
        // 若已有后台任务在跑，不重叠启动
        if self.is_running() {
            return false;
        }

        let origin_cx = config.world_gen.origin_x.div_euclid(CHUNK_SIZE as i32);
        let origin_cy = config.world_gen.origin_y.div_euclid(CHUNK_SIZE as i32);
        let origin_cz = config.world_gen.origin_z.div_euclid(CHUNK_SIZE as i32);

        self.ready_batches.clear();
        self.is_complete = false;
        self.uploaded_count = 0;
        self.expected_count = chunks.len();

        self.generate_chunks_internal(
            chunks,
            origin_cx,
            origin_cy,
            origin_cz,
            world_type,
            config,
        );
        true
    }

    fn generate_chunks_internal(
        &mut self,
        chunks: Vec<(i32, i32, i32)>,
        origin_cx: i32,
        origin_cy: i32,
        origin_cz: i32,
        world_type: WorldType,
        config: &crate::GameConfig,
    ) {
        #[cfg(target_arch = "wasm32")]
        {
            let mut grid: HashMap<(i32, i32, i32), Chunk> = HashMap::new();
            for (cx, cy, cz) in &chunks {
                let mut chunk = Chunk::new(*cx, *cy, *cz);
                chunk.generate_terrain(
                    world_type,
                    config.max_terrain_height,
                    config.world_height_blocks,
                    &config.terrain_noise,
                );
                grid.insert((*cx, *cy, *cz), chunk);
            }
            let mut batch = Vec::with_capacity(chunks.len());
            for (cx, cy, cz) in &chunks {
                let chunk = grid.get(&(*cx, *cy, *cz)).unwrap();
                let neighbors = build_neighbors_from_map_infinite(&grid, *cx, *cy, *cz);
                batch.push(mesh_chunk_state_no_perf(chunk, neighbors));
            }
            self.ready_batches.push(batch);
            self.is_complete = true;
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let max_terrain_height = config.max_terrain_height;
            let world_height_blocks = config.world_height_blocks;
            let noise_config = config.terrain_noise;
            let gen_config = config.world_gen;

            let (tx, rx) = mpsc::channel();
            self.receiver = Some(rx);

            std::thread::spawn(move || {
                #[cfg(windows)]
                unsafe {
                    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                #[cfg(unix)]
                unsafe {
                    let _ = nice(10);
                }

                if gen_config.enable_dual_track {
                    dual_track_generate(
                        chunks,
                        origin_cx,
                        origin_cy,
                        origin_cz,
                        world_type,
                        max_terrain_height,
                        world_height_blocks,
                        &noise_config,
                        &gen_config,
                        tx,
                    );
                } else {
                    let mut grid: HashMap<(i32, i32, i32), Chunk> = HashMap::new();
                    for (cx, cy, cz) in &chunks {
                        let mut chunk = Chunk::new(*cx, *cy, *cz);
                        chunk.generate_terrain(
                            world_type,
                            max_terrain_height,
                            world_height_blocks,
                            &noise_config,
                        );
                        grid.insert((*cx, *cy, *cz), chunk);
                    }
                    let mut batch = Vec::with_capacity(chunks.len());
                    for (cx, cy, cz) in &chunks {
                        let chunk = grid.get(&(*cx, *cy, *cz)).unwrap();
                        let neighbors = build_neighbors_from_map_infinite(&grid, *cx, *cy, *cz);
                        batch.push(mesh_chunk_state_no_perf(chunk, neighbors));
                    }
                    let _ = tx.send(Some(batch));
                    let _ = tx.send(None);
                }
            });
        }
    }

    /// 轮询后台线程，将收到的 batch 放入 `ready_batches`。
    pub fn poll(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.is_complete = true;
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(rx) = &self.receiver {
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        Some(batch) => self.ready_batches.push(batch),
                        None => {
                            self.is_complete = true;
                            break;
                        }
                    }
                }
                // 后台已完成且所有 batch 已被取出，清理 receiver
                if self.is_complete && self.ready_batches.is_empty() {
                    self.receiver = None;
                }
            }
        }
    }

    /// 从就绪队列中取出一批 chunk（从第一个 batch 头部切分）。
    pub fn take_batch(&mut self, batch_size: usize) -> Vec<ChunkState> {
        if self.ready_batches.is_empty() {
            return Vec::new();
        }
        let first = self.ready_batches.get_mut(0).unwrap();
        if first.len() <= batch_size {
            self.uploaded_count += first.len();
            self.ready_batches.remove(0)
        } else {
            let remaining = first.split_off(batch_size);
            let result = std::mem::take(first);
            *first = remaining;
            self.uploaded_count += result.len();
            result
        }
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
        !self.ready_batches.is_empty()
    }

    /// 是否还有生成工作在进行中。
    pub fn is_regenerating(&self) -> bool {
        self.is_running() || self.has_ready() || !self.is_complete
    }

    /// 生成进度：(已取出, 总数)。
    pub fn progress(&self) -> (usize, usize) {
        (self.uploaded_count, self.expected_count)
    }
}

// ------------------------------------------------------------------
// 双轨重建核心
// ------------------------------------------------------------------

fn dual_track_generate(
    chunks: Vec<(i32, i32, i32)>,
    origin_cx: i32,
    origin_cy: i32,
    origin_cz: i32,
    world_type: WorldType,
    max_terrain_height: i32,
    world_height_blocks: i32,
    noise_config: &vw_core::noise::TerrainNoiseConfig,
    gen_config: &WorldGenConfig,
    tx: mpsc::Sender<Option<Vec<ChunkState>>>,
) {
    // 按 3D 距离排序（从加载中心向外）
    let mut all_chunks: Vec<(i32, i32, i32, i32)> = chunks
        .into_iter()
        .map(|(cx, cy, cz)| {
            let dx = cx - origin_cx;
            let dy = cy - origin_cy;
            let dz = cz - origin_cz;
            (cx, cy, cz, dx * dx + dy * dy + dz * dz)
        })
        .collect();
    all_chunks.sort_by_key(|(_, _, _, dist_sq)| *dist_sq);

    let mut grid: HashMap<(i32, i32, i32), Chunk> = HashMap::new();
    let mut pending_send: Vec<ChunkState> = Vec::new();
    let mut slow_tracked_chunks: std::collections::HashSet<(i32, i32, i32)> =
        std::collections::HashSet::new();

    let batch_size = gen_config.worker_batch_chunks.max(1);

    #[cfg(not(target_arch = "wasm32"))]
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(gen_config.worker_threads.max(1))
        .build()
        .unwrap();

    for chunk_batch in all_chunks.chunks(batch_size) {
        // 阶段1：并行生成地形
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            let batch_results: Vec<(i32, i32, i32, Chunk)> = pool.install(|| {
                chunk_batch
                    .par_iter()
                    .map(|(cx, cy, cz, _)| {
                        let mut chunk = Chunk::new(*cx, *cy, *cz);
                        chunk.generate_terrain(
                            world_type,
                            max_terrain_height,
                            world_height_blocks,
                            noise_config,
                        );
                        (*cx, *cy, *cz, chunk)
                    })
                    .collect()
            });
            for (cx, cy, cz, chunk) in batch_results {
                grid.insert((cx, cy, cz), chunk);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for (cx, cy, cz, _) in chunk_batch {
                let mut chunk = Chunk::new(*cx, *cy, *cz);
                chunk.generate_terrain(
                    world_type,
                    max_terrain_height,
                    world_height_blocks,
                    noise_config,
                );
                grid.insert((*cx, *cy, *cz), chunk);
            }
        }

        // 阶段2a：快轨 meshing（无限世界，无边界检查）
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            let fast_results: Vec<(i32, i32, i32, ChunkState)> = pool.install(|| {
                chunk_batch
                    .par_iter()
                    .map(|(cx, cy, cz, _)| {
                        let chunk = grid.get(&(*cx, *cy, *cz)).unwrap();
                        let neighbors = build_neighbors_from_map_infinite(&grid, *cx, *cy, *cz);
                        (*cx, *cy, *cz, mesh_chunk_state_no_perf(chunk, neighbors))
                    })
                    .collect()
            });
            for (_, _, _, cs) in fast_results {
                pending_send.push(cs);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for (cx, cy, cz, _) in chunk_batch {
                let chunk = grid.get(&(*cx, *cy, *cz)).unwrap();
                let neighbors = build_neighbors_from_map_infinite(&grid, *cx, *cy, *cz);
                pending_send.push(mesh_chunk_state_no_perf(chunk, neighbors));
            }
        }

        // 阶段2b：慢轨 meshing（6 邻居全部就绪）
        let mut candidates: std::collections::HashSet<(i32, i32, i32)> =
            std::collections::HashSet::new();
        for (cx, cy, cz, _) in chunk_batch {
            candidates.insert((*cx, *cy, *cz));
            for (nx, ny, nz) in [
                (cx + 1, *cy, *cz),
                (cx - 1, *cy, *cz),
                (*cx, cy + 1, *cz),
                (*cx, cy - 1, *cz),
                (*cx, *cy, cz + 1),
                (*cx, *cy, cz - 1),
            ] {
                candidates.insert((nx, ny, nz));
            }
        }
        for (cx, cy, cz) in candidates {
            if slow_tracked_chunks.contains(&(cx, cy, cz)) {
                continue;
            }
            let all_neighbors_ready = [
                (cx + 1, cy, cz),
                (cx - 1, cy, cz),
                (cx, cy + 1, cz),
                (cx, cy - 1, cz),
                (cx, cy, cz + 1),
                (cx, cy, cz - 1),
            ]
            .iter()
            .all(|(nx, ny, nz)| grid.contains_key(&(*nx, *ny, *nz)));
            if !all_neighbors_ready {
                continue;
            }
            if let Some(chunk) = grid.get(&(cx, cy, cz)) {
                let neighbors = build_neighbors_from_map_infinite(&grid, cx, cy, cz);
                pending_send.push(mesh_chunk_state_no_perf(chunk, neighbors));
                slow_tracked_chunks.insert((cx, cy, cz));
            }
        }

        if !pending_send.is_empty() {
            let batch = std::mem::take(&mut pending_send);
            if tx.send(Some(batch)).is_err() {
                return;
            }
        }

        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    let _ = tx.send(None);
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
    // 固定世界以 (0,0) 为中心向 ± 扩散，与动态世界原点一致
    let x_min = -world_cx / 2;
    let z_min = -world_cz / 2;
    let mut chunk_grid = Vec::with_capacity(world_cy as usize);
    for cy in 0..world_cy {
        let mut z_layer = Vec::with_capacity(world_cz as usize);
        for cz in 0..world_cz {
            let mut row = Vec::with_capacity(world_cx as usize);
            for cx in 0..world_cx {
                let mut chunk = Chunk::new(cx + x_min, cy, cz + z_min);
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
            non_air_count: 0,
        };
    }
    let t0 = web_time::Instant::now();
    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
    perf.last_rebuild_ms = t0.elapsed().as_secs_f32() * 1000.0;
    ChunkState {
        chunk: chunk.clone(),
        mesh: Some(mesh),
        non_air_count: chunk.non_air_count,
    }
}

fn mesh_chunk_state_no_perf(chunk: &Chunk, neighbors: Neighbors<'_>) -> ChunkState {
    if chunk.is_empty() {
        return ChunkState {
            chunk: chunk.clone(),
            mesh: None,
            non_air_count: 0,
        };
    }
    let mesh = greedy_mesh_with_neighbors(chunk, neighbors);
    ChunkState {
        chunk: chunk.clone(),
        mesh: Some(mesh),
        non_air_count: chunk.non_air_count,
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

/// 无限世界版本：不检查世界边界，直接查 grid。
fn build_neighbors_from_map_infinite<'a>(
    grid: &'a HashMap<(i32, i32, i32), Chunk>,
    cx: i32,
    cy: i32,
    cz: i32,
) -> Neighbors<'a> {
    [
        grid.get(&(cx, cy, cz + 1)),
        grid.get(&(cx, cy, cz - 1)),
        grid.get(&(cx + 1, cy, cz)),
        grid.get(&(cx - 1, cy, cz)),
        grid.get(&(cx, cy + 1, cz)),
        grid.get(&(cx, cy - 1, cz)),
    ]
}


