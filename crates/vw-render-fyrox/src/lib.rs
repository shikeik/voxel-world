//! vw-render-fyrox — Fyrox 引擎的 RenderBackend 实现。
//!
//! 将 `vw-render-api` 的抽象接口映射到 Fyrox 的具体 API。

pub mod backend;
pub use backend::FyroxBackend;

/// 把 `vw_mesh::Mesh` 转成 Fyrox `SurfaceData`。
///
/// 这个转换是 Fyrox 特定的，因此放在本 crate 中。
pub fn mesh_to_surface_data(mesh: &vw_mesh::Mesh) -> fyrox_impl::scene::mesh::surface::SurfaceData {
    use fyrox::core::algebra::{Vector2, Vector3, Vector4};
    use fyrox::core::math::TriangleDefinition;
    use fyrox_impl::scene::mesh::surface::SurfaceData;
    use fyrox_impl::scene::mesh::vertex::StaticVertex;
    use fyrox_impl::utils::raw_mesh::RawMesh;

    let vertices: Vec<StaticVertex> = mesh
        .vertices
        .iter()
        .map(|v| StaticVertex {
            position: Vector3::new(v.position[0], v.position[1], v.position[2]),
            tex_coord: Vector2::default(),
            normal: Vector3::default(), // 先置零，让 calculate_normals() 按面自动计算
            tangent: Vector4::default(),
        })
        .collect();

    let triangles: Vec<TriangleDefinition> = mesh
        .indices
        .chunks_exact(3)
        .map(|i| TriangleDefinition([i[0], i[1], i[2]]))
        .collect();

    let raw = RawMesh {
        vertices,
        triangles,
    };

    let mut data = SurfaceData::from_raw_mesh(raw);
    let _ = data.calculate_normals();
    data
}
