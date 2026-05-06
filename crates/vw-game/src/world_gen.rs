//! 世界生成 — Chunk grid 生成与双轨重建（Fast Track + Quality Track）。

use std::collections::HashMap;
use std::sync::mpsc;
use vw_core::{Chunk, WorldType, CHUNK_SIZE};
use vw_mesh::{greedy_mesh_with_neighbors, Neighbors};

use crate::{ChunkState, ColumnOrder, WorldGenConfig};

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
    ///
    /// - 非 WASM：在后台线程执行双轨重建，主线程不阻塞。
    /// - WASM：单线程环境，立即同步生成。
    pub fn start_generate(&mut self, world_type: WorldType, config: &crate::GameConfig) {
        self.ready_batches.clear();
        self.is_complete = false;
        self.uploaded_count = 0;

        let world_cx = config.world_cx;
        let world_cz = config.world_cz;
        let world_cy = config.world_height_blocks / CHUNK_SIZE as i32;
        let total = (world_cx * world_cy * world_cz) as usize;
        self.expected_count = total;

        let gen_config = config.world_gen;

        #[cfg(target_arch = "wasm32")]
        {
            let mut perf = crate::PerfStats::new();
            let chunks = Self::generate(world_type, config, &mut perf);
            self.ready_batches.push(chunks);
            self.is_complete = true;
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
                // 降低后台线程优先级，避免与主线程抢 CPU 导致顿帧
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
                        world_cx,
                        world_cy,
                        world_cz,
                        world_type,
                        max_terrain_height,
                        world_height_blocks,
                        &noise_config,
                        &gen_config,
                        tx,
                    );
                } else {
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
                    let _ = tx.send(Some(chunks));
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
                            self.receiver = None;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// 从就绪队列中取出一批 chunk（从第一个 batch 头部切分）。
    ///
    /// 使用 `split_off` 实现 O(1) 批量切分。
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
    world_cx: i32,
    world_cy: i32,
    world_cz: i32,
    world_type: WorldType,
    max_terrain_height: i32,
    world_height_blocks: i32,
    noise_config: &vw_core::noise::TerrainNoiseConfig,
    gen_config: &WorldGenConfig,
    tx: mpsc::Sender<Option<Vec<ChunkState>>>,
) {
    let origin_cx = gen_config.origin_x.div_euclid(CHUNK_SIZE as i32);
    let origin_cz = gen_config.origin_z.div_euclid(CHUNK_SIZE as i32);
    let origin_cy = world_cy / 2;

    // 球形加载半径（chunk 单位），0 = 不限制
    let radius_chunks = if gen_config.load_radius_blocks > 0 {
        (gen_config.load_radius_blocks + CHUNK_SIZE as i32 - 1).div_euclid(CHUNK_SIZE as i32)
    } else {
        i32::MAX
    };
    let radius_sq = radius_chunks.saturating_mul(radius_chunks);
    let spherical = gen_config.load_radius_blocks > 0;

    // 1. 确定柱顺序（球形加载时过滤并排序）
    let columns: Vec<(i32, i32, i32)> = {
        let base = match gen_config.column_order {
            ColumnOrder::Radial => columns_radial(origin_cx, origin_cz, world_cx, world_cz),
            ColumnOrder::SquareRing => columns_square_ring(origin_cx, origin_cz, world_cx, world_cz),
            ColumnOrder::Scanline => columns_scanline(world_cx, world_cz),
        };
        let mut cols: Vec<_> = base
            .into_iter()
            .filter_map(|(cx, cz)| {
                let dx = cx - origin_cx;
                let dz = cz - origin_cz;
                let dist_sq = dx * dx + dz * dz;
                if spherical && dist_sq > radius_sq {
                    return None;
                }
                Some((cx, cz, dist_sq))
            })
            .collect();
        // 按水平距离排序（从中心向外）
        cols.sort_by_key(|(_, _, dist_sq)| *dist_sq);
        cols
    };

    // 2. 柱内 Y 层顺序
    let cy_range: Vec<i32> = if spherical {
        // 球形加载：从 origin_y 向上下扩散（近处优先）
        let mut range = Vec::with_capacity(world_cy as usize);
        for dy in 0..world_cy {
            let cy_up = origin_cy + dy;
            if cy_up >= 0 && cy_up < world_cy {
                range.push(cy_up);
            }
            if dy > 0 {
                let cy_down = origin_cy - dy;
                if cy_down >= 0 && cy_down < world_cy {
                    range.push(cy_down);
                }
            }
        }
        range
    } else if gen_config.top_to_bottom {
        (0..world_cy).rev().collect()
    } else {
        (0..world_cy).collect()
    };

    // 3. 地形数据存储 + 已最终慢轨 meshing 的柱记录
    let mut grid: HashMap<(i32, i32, i32), Chunk> = HashMap::new();
    let mut pending_send: Vec<ChunkState> = Vec::new();
    let mut slow_tracked_columns: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();

    let batch_size = gen_config.worker_batch_columns.max(1) as usize;

    // 创建专用 rayon 线程池，限制并行度，避免抢光 CPU 导致主线程卡顿。
    #[cfg(not(target_arch = "wasm32"))]
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(gen_config.worker_threads.max(1))
        .build()
        .unwrap();

    // 按 batch 处理：每批并行生成地形 → 串行 meshing → 发送。
    // 避免一次性生成全部 chunk 导致内存爆炸和主线程饿死。
    for columns_batch in columns.chunks(batch_size) {
        // 阶段1：并行生成当前 batch 的所有柱（Simplex 噪声纯计算，无共享状态）。
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            let batch_chunks: Vec<Vec<(i32, i32, i32, Chunk)>> = pool.install(|| {
                columns_batch
                    .par_iter()
                    .map(|(cx, cz, dist_sq)| {
                        let mut col = Vec::with_capacity(world_cy as usize);
                        for &cy in &cy_range {
                            if spherical {
                                let dy = cy - origin_cy;
                                if dist_sq + dy * dy > radius_sq {
                                    continue;
                                }
                            }
                            let mut chunk = Chunk::new(*cx, cy, *cz);
                            chunk.generate_terrain(
                                world_type,
                                max_terrain_height,
                                world_height_blocks,
                                noise_config,
                            );
                            col.push((*cx, cy, *cz, chunk));
                        }
                        col
                    })
                    .collect()
            });
            for col in batch_chunks {
                for (cx, cy, cz, chunk) in col {
                    grid.insert((cx, cy, cz), chunk);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for (cx, cz, dist_sq) in columns_batch {
                for &cy in &cy_range {
                    if spherical {
                        let dy = cy - origin_cy;
                        if dist_sq + dy * dy > radius_sq {
                            continue;
                        }
                    }
                    let mut chunk = Chunk::new(*cx, cy, *cz);
                    chunk.generate_terrain(
                        world_type,
                        max_terrain_height,
                        world_height_blocks,
                        noise_config,
                    );
                    grid.insert((*cx, cy, *cz), chunk);
                }
            }
        }

        // 阶段2a：并行快轨 meshing（每个柱独立，只读 grid，线程安全）。
        #[cfg(not(target_arch = "wasm32"))]
        {
            use rayon::prelude::*;
            let fast_results: Vec<Vec<(i32, i32, i32, ChunkState)>> = pool.install(|| {
                columns_batch
                    .par_iter()
                    .map(|(cx, cz, dist_sq)| {
                        let mut col = Vec::with_capacity(world_cy as usize);
                        for &cy in &cy_range {
                            if spherical {
                                let dy = cy - origin_cy;
                                if dist_sq + dy * dy > radius_sq {
                                    continue;
                                }
                            }
                            let chunk = grid.get(&(*cx, cy, *cz)).unwrap();
                            let neighbors = build_neighbors_from_map(
                                &grid, *cx, cy, *cz, world_cx, world_cy, world_cz,
                            );
                            col.push((*cx, cy, *cz, mesh_chunk_state_no_perf(chunk, neighbors)));
                        }
                        col
                    })
                    .collect()
            });
            for col in fast_results {
                for (_, _, _, cs) in col {
                    pending_send.push(cs);
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for &(cx, cz, dist_sq) in columns_batch {
                for &cy in &cy_range {
                    if spherical {
                        let dy = cy - origin_cy;
                        if dist_sq + dy * dy > radius_sq {
                            continue;
                        }
                    }
                    let chunk = grid.get(&(cx, cy, cz)).unwrap();
                    let neighbors =
                        build_neighbors_from_map(&grid, cx, cy, cz, world_cx, world_cy, world_cz);
                    pending_send.push(mesh_chunk_state_no_perf(chunk, neighbors));
                }
            }
        }

        // 阶段2b：串行慢轨 meshing（最终版）。
        // 每根柱只进行一次最终慢轨，条件是全部 4 个水平邻居都已在 grid 中。
        // 候选柱 = 当前 batch 的柱 + 它们的直接邻居（这些柱的邻居完成状态可能因本 batch 而改变）。
        let mut candidates: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
        for &(cx, cz, _) in columns_batch {
            candidates.insert((cx, cz));
            for (nx, nz) in [(cx + 1, cz), (cx - 1, cz), (cx, cz + 1), (cx, cz - 1)] {
                if nx >= 0 && nx < world_cx && nz >= 0 && nz < world_cz {
                    candidates.insert((nx, nz));
                }
            }
        }
        for (cx, cz) in candidates {
            if slow_tracked_columns.contains(&(cx, cz)) {
                continue;
            }
            let all_neighbors_ready = [(cx + 1, cz), (cx - 1, cz), (cx, cz + 1), (cx, cz - 1)]
                .iter()
                .all(|(nx, nz)| {
                    if *nx < 0 || *nx >= world_cx || *nz < 0 || *nz >= world_cz {
                        return true;
                    }
                    cy_range.iter().all(|&cy| {
                        if spherical {
                            let dy = cy - origin_cy;
                            let dx = nx - origin_cx;
                            let dz = nz - origin_cz;
                            if dx * dx + dy * dy + dz * dz > radius_sq {
                                return true; // 球外视为已完成
                            }
                        }
                        grid.contains_key(&(*nx, cy, *nz))
                    })
                });
            if !all_neighbors_ready {
                continue;
            }
            for &cy in &cy_range {
                if spherical {
                    let dy = cy - origin_cy;
                    let dx = cx - origin_cx;
                    let dz = cz - origin_cz;
                    if dx * dx + dy * dy + dz * dz > radius_sq {
                        continue;
                    }
                }
                let chunk = grid.get(&(cx, cy, cz)).unwrap();
                let neighbors =
                    build_neighbors_from_map(&grid, cx, cy, cz, world_cx, world_cy, world_cz);
                pending_send.push(mesh_chunk_state_no_perf(chunk, neighbors));
            }
            slow_tracked_columns.insert((cx, cz));
        }

        // 发送当前 batch
        if !pending_send.is_empty() {
            let batch = std::mem::take(&mut pending_send);
            if tx.send(Some(batch)).is_err() {
                return;
            }
        }

        // 每批处理完后让出时间片，给主线程喘息机会
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // 发送完成信号
    let _ = tx.send(None);
}

// ------------------------------------------------------------------
// 柱排序算法
// ------------------------------------------------------------------

fn columns_radial(
    center_cx: i32,
    center_cz: i32,
    world_cx: i32,
    world_cz: i32,
) -> Vec<(i32, i32)> {
    let mut cols: Vec<(i32, i32)> = (0..world_cx)
        .flat_map(|cx| (0..world_cz).map(move |cz| (cx, cz)))
        .collect();
    cols.sort_by_key(|(cx, cz)| {
        let dx = cx - center_cx;
        let dz = cz - center_cz;
        dx * dx + dz * dz
    });
    cols
}

fn columns_square_ring(
    center_cx: i32,
    center_cz: i32,
    world_cx: i32,
    world_cz: i32,
) -> Vec<(i32, i32)> {
    let mut result = Vec::with_capacity((world_cx * world_cz) as usize);
    let max_radius = world_cx.max(world_cz) as i32;

    if center_cx >= 0 && center_cx < world_cx && center_cz >= 0 && center_cz < world_cz {
        result.push((center_cx, center_cz));
    }

    for radius in 1..=max_radius {
        // 上边缘（从右到左）
        let z = center_cz - radius;
        for x in (center_cx - radius)..=(center_cx + radius) {
            if x >= 0 && x < world_cx && z >= 0 && z < world_cz {
                result.push((x, z));
            }
        }
        // 左边缘（从上到下）
        let x = center_cx - radius;
        for z in (center_cz - radius + 1)..=(center_cz + radius) {
            if x >= 0 && x < world_cx && z >= 0 && z < world_cz {
                result.push((x, z));
            }
        }
        // 下边缘（从左到右）
        let z = center_cz + radius;
        for x in (center_cx - radius + 1)..=(center_cx + radius) {
            if x >= 0 && x < world_cx && z >= 0 && z < world_cz {
                result.push((x, z));
            }
        }
        // 右边缘（从下到上）
        let x = center_cx + radius;
        for z in (center_cz - radius)..=(center_cz + radius - 1) {
            if x >= 0 && x < world_cx && z >= 0 && z < world_cz {
                result.push((x, z));
            }
        }
    }
    result
}

fn columns_scanline(world_cx: i32, world_cz: i32) -> Vec<(i32, i32)> {
    (0..world_cx)
        .flat_map(|cx| (0..world_cz).map(move |cz| (cx, cz)))
        .collect()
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

fn build_neighbors_from_map<'a>(
    grid: &'a HashMap<(i32, i32, i32), Chunk>,
    cx: i32,
    cy: i32,
    cz: i32,
    world_cx: i32,
    world_cy: i32,
    world_cz: i32,
) -> Neighbors<'a> {
    [
        if cz + 1 < world_cz { grid.get(&(cx, cy, cz + 1)) } else { None },
        if cz > 0 { grid.get(&(cx, cy, cz - 1)) } else { None },
        if cx + 1 < world_cx { grid.get(&(cx + 1, cy, cz)) } else { None },
        if cx > 0 { grid.get(&(cx - 1, cy, cz)) } else { None },
        if cy + 1 < world_cy { grid.get(&(cx, cy + 1, cz)) } else { None },
        if cy > 0 { grid.get(&(cx, cy - 1, cz)) } else { None },
    ]
}

// ------------------------------------------------------------------
// 可视化测试 — 三种柱排序算法的加载路径
// ------------------------------------------------------------------

#[cfg(test)]
mod visual_tests {
    use super::*;

    fn print_order_grid(cols: &[(i32, i32)], world_cx: i32, world_cz: i32, name: &str) {
        let mut grid = vec![vec![0usize; world_cx as usize]; world_cz as usize];
        for (i, (cx, cz)) in cols.iter().enumerate() {
            grid[*cz as usize][*cx as usize] = i + 1;
        }
        println!("\n========== {} ({}×{}, origin=0,0) ==========", name, world_cx, world_cz);
        for z in 0..world_cz {
            for x in 0..world_cx {
                let v = grid[z as usize][x as usize];
                if v == 0 {
                    print!("  . ");
                } else if v <= 9 {
                    print!("  {} ", v);
                } else if v <= 99 {
                    print!(" {} ", v);
                } else {
                    print!("{:3} ", v);
                }
            }
            println!();
        }
    }

    fn print_heatmap(cols: &[(i32, i32)], world_cx: i32, world_cz: i32, name: &str) {
        let total = cols.len();
        let mut grid = vec![vec![0usize; world_cx as usize]; world_cz as usize];
        for (i, (cx, cz)) in cols.iter().enumerate() {
            grid[*cz as usize][*cx as usize] = i + 1;
        }
        println!("\n========== {} 热力图 (步数/总数) ==========", name);
        for z in 0..world_cz {
            for x in 0..world_cx {
                let v = grid[z as usize][x as usize];
                let ratio = v as f32 / total as f32;
                let ch = if ratio == 0.0 {
                    ' '
                } else if ratio < 0.1 {
                    '░'
                } else if ratio < 0.2 {
                    '▒'
                } else if ratio < 0.4 {
                    '▓'
                } else {
                    '█'
                };
                print!("{}", ch);
            }
            println!();
        }
    }

    #[test]
    fn debug_column_orders_8x8() {
        let world_cx = 8;
        let world_cz = 8;
        let origin_cx = 0;
        let origin_cz = 0;

        let spiral = columns_square_ring(origin_cx, origin_cz, world_cx, world_cz);
        let distance = columns_radial(origin_cx, origin_cz, world_cx, world_cz);
        let scanline = columns_scanline(world_cx, world_cz);

        print_order_grid(&spiral, world_cx, world_cz, "SquareRing (正方形层)");
        print_order_grid(&distance, world_cx, world_cz, "Radial (欧氏距离)");
        print_order_grid(&scanline, world_cx, world_cz, "Scanline (扫描线)");

        print_heatmap(&spiral, world_cx, world_cz, "Spiral");
        print_heatmap(&distance, world_cx, world_cz, "Distance");
        print_heatmap(&scanline, world_cx, world_cz, "Scanline");
    }

    #[test]
    fn debug_column_orders_16x16() {
        let world_cx = 16;
        let world_cz = 16;
        let origin_cx = 0;
        let origin_cz = 0;

        let spiral = columns_square_ring(origin_cx, origin_cz, world_cx, world_cz);
        let distance = columns_radial(origin_cx, origin_cz, world_cx, world_cz);
        let scanline = columns_scanline(world_cx, world_cz);

        print_heatmap(&spiral, world_cx, world_cz, "SquareRing 16×16");
        print_heatmap(&distance, world_cx, world_cz, "Radial 16×16");
        print_heatmap(&scanline, world_cx, world_cz, "Scanline 16×16");
    }
}
