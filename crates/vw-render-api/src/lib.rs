//! vw-render-api — 引擎无关的渲染数据协议。
//!
//! 提供纯数据结构，不依赖任何渲染引擎。
//! 所有渲染后端（wgpu、Fyrox 等）都消费这些数据。

pub mod backend_trait;
pub use backend_trait::*;

/// Chunk mesh 在 GPU 侧的句柄。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkHandle(pub u64);

/// 把 `vw_mesh::Mesh` 转成引擎无关的 `MeshData`。
pub fn mesh_to_data(mesh: &vw_mesh::Mesh) -> MeshData {
    MeshData {
        vertices: mesh.vertices.clone(),
        indices: mesh.indices.clone(),
    }
}
