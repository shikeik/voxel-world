//! PC Entry Point — Fyrox-based voxel world game.
//!
//! This is the main executable for the PC platform.
//! It will eventually own the game loop, window, and input handling.
//!
//! TODO:
//! - Initialize Fyrox engine and create a window
//! - Set up the world renderer
//! - Load or generate an initial set of chunks
//! - Handle keyboard/mouse input for camera movement
//! - Add a simple UI for debug info (FPS, chunk count, etc.)

use voxel_core::Chunk;
use voxel_mesh::greedy_mesh;
use voxel_render::WorldRenderer;

fn main() {
    println!("Voxel World — PC Entry Point");
    println!("==============================");

    // --- Quick sanity check: create a test chunk and mesh it ---
    let mut chunk = Chunk::new(0, 0, 0);
    chunk.fill(voxel_core::BlockId::STONE);

    let mesh = greedy_mesh(&chunk);
    println!(
        "Test chunk mesh: {} vertices, {} triangles",
        mesh.vertex_count(),
        mesh.triangle_count()
    );

    // --- Initialize renderer (stub) ---
    let mut renderer = WorldRenderer::new();
    renderer.add_chunk(&chunk);
    println!("Active render chunks: {}", renderer.chunks.len());

    // TODO: Enter the Fyrox game loop here.
    // For now, just print a message and exit.
    println!("\nTODO: Initialize Fyrox engine and start game loop.");
    println!("Run `cargo run -p chunk-meshing` for the meshing benchmark.");
}
