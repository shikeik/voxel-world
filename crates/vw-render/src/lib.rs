//! vw-render — 渲染抽象层（可替换后端）。
//!
//! 提供引擎无关的渲染接口 `RenderBackend`，
//! 当前包含 Fyrox 占位实现。
//!
//! TODO:
//! - 接入真正的 Fyrox 引擎依赖
//! - 实现 mesh_renderer.rs — 把 vw-mesh 的 Mesh 转成 MeshData
//! - 实现 camera.rs — 相机控制器（WASD + 鼠标）
//! - 实现 material.rs — 纹理图集与材质

pub mod backend_trait;
pub mod fyrox_backend;

pub use backend_trait::*;
pub use fyrox_backend::FyroxBackend;

/// 把 `vw_mesh::Mesh` 转成引擎无关的 `MeshData`。
///
/// TODO:
/// - 添加索引缓冲（目前是非索引的 triangle list）
/// - 添加法线和 UV
pub fn mesh_to_data(mesh: &vw_mesh::Mesh) -> MeshData {
    let vertices: Vec<f32> = mesh
        .vertices
        .iter()
        .flat_map(|v| v.position.iter().copied())
        .collect();

    // TODO: 生成索引缓冲
    let indices: Vec<u32> = (0..(vertices.len() / 3) as u32).collect();

    MeshData { vertices, indices }
}
