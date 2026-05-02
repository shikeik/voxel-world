//! vw-render-api — 引擎无关的渲染抽象层。
//!
//! 提供纯数据结构、trait 和工具函数，不依赖任何渲染引擎。
//! 所有渲染后端（Fyrox、wgpu 等）都必须实现 `RenderBackend` trait。

pub mod backend_trait;
pub use backend_trait::*;

/// 把 `vw_mesh::Mesh` 转成引擎无关的 `MeshData`。
///
/// TODO:
/// - 添加法线和 UV
pub fn mesh_to_data(mesh: &vw_mesh::Mesh) -> MeshData {
    let vertices: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|v| v.position.iter().copied())
        .collect();

    MeshData {
        vertices,
        indices: mesh.indices.clone(),
    }
}
