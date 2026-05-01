//! Voxel Render — Rendering abstraction layer with a Fyrox backend.
//!
//! This crate bridges `voxel-core` / `voxel-mesh` data to the GPU.
//! It is intentionally thin: the real work is in `voxel-mesh`,
//! and this crate just uploads buffers and draws.
//!
//! TODO:
//! - Integrate Fyrox Scene/Node pipeline for chunk rendering
//! - Implement frustum culling and distance-based LOD switching
//! - Add chunk manager for async loading/unloading
//! - Support instanced rendering for identical blocks

use voxel_core::Chunk;
use voxel_mesh::{Mesh, greedy_mesh};

/// A renderable chunk on the GPU.
///
/// TODO:
/// - Replace with Fyrox Mesh resource handles
/// - Add material/texture atlas binding
/// - Add transform matrix for world placement
/// - Add bounding box for frustum culling
pub struct RenderChunk {
    /// Local mesh data (CPU side).
    /// TODO: Replace with GPU buffer handles once Fyrox is integrated.
    pub mesh: Mesh,
    /// World-space chunk coordinates.
    pub cx: i32,
    pub cy: i32,
    pub cz: i32,
    /// TODO: Distance from camera for LOD selection.
    pub distance: f32,
}

impl RenderChunk {
    /// Build a `RenderChunk` from raw `Chunk` data.
    ///
    /// This runs mesh generation synchronously.
    /// TODO: Offload to a background thread / task pool.
    pub fn from_chunk(chunk: &Chunk) -> Self {
        let mesh = greedy_mesh(chunk);
        Self {
            mesh,
            cx: chunk.cx,
            cy: chunk.cy,
            cz: chunk.cz,
            distance: 0.0,
        }
    }

    /// TODO: Submit this chunk's mesh to the GPU renderer.
    pub fn upload(&mut self) {
        // Stub — will upload vertex buffers to Fyrox / wgpu / raw GL.
        let _ = self.mesh.vertex_count();
    }

    /// TODO: Issue a draw call for this chunk.
    pub fn draw(&self) {
        // Stub — will bind buffers and call drawIndexed / drawArrays.
        let _ = self.mesh.vertex_count();
    }

    /// TODO: Free GPU resources when the chunk is unloaded.
    pub fn destroy(&mut self) {
        // Stub — will drop Fyrox mesh handles.
    }
}

/// The world renderer manages all active chunks.
///
/// TODO:
/// - Maintain a spatial hash (e.g. HashMap<(i32,i32,i32), RenderChunk>)
/// - Async chunk loading pipeline (disk → generate → mesh → GPU)
/// - Occlusion culling
/// - Render distance limits
pub struct WorldRenderer {
    /// TODO: Active render chunks.
    pub chunks: Vec<RenderChunk>,
}

impl WorldRenderer {
    pub fn new() -> Self {
        Self { chunks: Vec::new() }
    }

    /// TODO: Add a chunk to the render list and trigger async meshing.
    pub fn add_chunk(&mut self, chunk: &Chunk) {
        let rc = RenderChunk::from_chunk(chunk);
        self.chunks.push(rc);
    }

    /// TODO: Remove a chunk and free its GPU resources.
    pub fn remove_chunk(&mut self, cx: i32, cy: i32, cz: i32) {
        let _ = (cx, cy, cz);
        // Find and remove the chunk, then destroy it.
    }

    /// TODO: Render all visible chunks for the current frame.
    pub fn render_frame(&self) {
        for chunk in &self.chunks {
            chunk.draw();
        }
    }

    /// TODO: Update LOD and culling every frame.
    pub fn update(&mut self, _camera_pos: [f32; 3]) {
        // Sort chunks by distance, switch LOD levels, cull outside frustum.
    }
}

impl Default for WorldRenderer {
    fn default() -> Self {
        Self::new()
    }
}
