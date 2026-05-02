//! Chunk Meshing — Validation crate for greedy meshing performance.
//!
//! This binary runs standalone benchmarks to validate that
//! `voxel-mesh::greedy_mesh()` is fast enough for real-time use.
//!
//! TODO:
//! - Add `criterion` benchmarks with various chunk densities
//! - Compare naive per-block meshing vs greedy meshing vertex counts
//! - Measure throughput in chunks/second
//! - Profile with `perf` or `cargo flamegraph`

use std::time::Instant;

use vw_core::{BlockId, Chunk};
use vw_mesh::greedy_mesh;

fn main() {
    println!("============================================");
    println!("  Chunk Meshing — Validation & Benchmark  ");
    println!("============================================");

    // --- Test 1: Empty chunk ---
    {
        let chunk = Chunk::new(0, 0, 0);
        let start = Instant::now();
        let mesh = greedy_mesh(&chunk);
        let elapsed = start.elapsed();
        println!(
            "[Empty chunk]  verts={:6}  tris={:6}  time={:?}",
            mesh.vertex_count(),
            mesh.triangle_count(),
            elapsed
        );
        assert!(mesh.is_empty());
    }

    // --- Test 2: Fully solid chunk ---
    {
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let start = Instant::now();
        let mesh = greedy_mesh(&chunk);
        let elapsed = start.elapsed();
        println!(
            "[Solid chunk]  verts={:6}  tris={:6}  time={:?}",
            mesh.vertex_count(),
            mesh.triangle_count(),
            elapsed
        );
        // With face culling + greedy merging, a solid chunk has 6 faces,
        // each face is one 16x16 quad = 4 vertices.
        // 6 quads x 4 vertices = 24 vertices
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.indices.len(), 36);
    }

    // --- Test 3: Checkerboard pattern (worst case for greedy) ---
    {
        let mut chunk = Chunk::new(0, 0, 0);
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    if (x + y + z) % 2 == 0 {
                        chunk.set(x, y, z, BlockId::STONE);
                    }
                }
            }
        }
        let start = Instant::now();
        let mesh = greedy_mesh(&chunk);
        let elapsed = start.elapsed();
        println!(
            "[Checkerboard] verts={:6}  tris={:6}  time={:?}",
            mesh.vertex_count(),
            mesh.triangle_count(),
            elapsed
        );
    }

    // --- Test 4: Half-filled chunk (upper 8 layers solid) ---
    {
        let mut chunk = Chunk::new(0, 0, 0);
        for x in 0..16 {
            for y in 0..8 {
                for z in 0..16 {
                    chunk.set(x, y, z, BlockId::STONE);
                }
            }
        }
        let start = Instant::now();
        let mesh = greedy_mesh(&chunk);
        let elapsed = start.elapsed();
        println!(
            "[Half-filled]  verts={:6}  tris={:6}  time={:?}",
            mesh.vertex_count(),
            mesh.triangle_count(),
            elapsed
        );
    }

    // --- Test 5: Batch throughput benchmark ---
    {
        const BATCH_SIZE: usize = 1000;
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);

        let start = Instant::now();
        for _ in 0..BATCH_SIZE {
            let _ = greedy_mesh(&chunk);
        }
        let elapsed = start.elapsed();
        let per_chunk = elapsed / BATCH_SIZE as u32;
        let chunks_per_sec = BATCH_SIZE as f64 / elapsed.as_secs_f64();

        println!("\n[Batch benchmark] {} chunks", BATCH_SIZE);
        println!("  Total time:   {:?}", elapsed);
        println!("  Per chunk:    {:?}", per_chunk);
        println!("  Throughput:   {:.1} chunks/second", chunks_per_sec);
        println!(
            "  Target (60fps): need >= {:.0} chunks/sec for 1 chunk/frame",
            60.0
        );
        if chunks_per_sec >= 60.0 {
            println!("  PASS — meshing is fast enough for real-time");
        } else {
            println!("  FAIL — needs optimization (greedy mesher not yet fully implemented)");
        }
    }

    // --- Summary ---
    println!("\n============================================");
    println!("  Validation complete.");
    println!("  TODO: Implement true greedy rectangle");
    println!("        merging to reduce vertex count.");
    println!("============================================");
}
