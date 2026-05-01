//! vw-client — PC 入口，Fyrox 引擎集成。
//!
//! 显示第一个体素 chunk（16³ 实心方块）。

use fyrox::{
    core::{
        algebra::{Vector2, Vector3, Vector4},
        color::Color,
        math::TriangleDefinition,
        reflect::prelude::*,
        uuid::Uuid,
        visitor::prelude::*,
    },
    event::Event,
    material::{Material, MaterialResource},
    plugin::{error::GameResult, Plugin, PluginContext, PluginRegistrationContext},
    scene::{
        base::BaseBuilder,
        camera::CameraBuilder,
        light::{directional::DirectionalLightBuilder, BaseLightBuilder},
        mesh::MeshBuilder,
        transform::TransformBuilder,
        Scene,
    },
};
use fyrox_impl::scene::mesh::buffer::{TriangleBuffer, VertexBuffer};
use fyrox_impl::scene::mesh::surface::{SurfaceBuilder, SurfaceData, SurfaceResource};
use fyrox_impl::scene::mesh::vertex::StaticVertex;
use fyrox_resource::untyped::ResourceKind;

use vw_core::{BlockId, Chunk};
use vw_mesh::greedy_mesh;

// ------------------------------------------------------------------
// Plugin
// ------------------------------------------------------------------

#[derive(Default, Visit, Reflect, Debug)]
#[reflect(non_cloneable)]
pub struct VoxelPlugin;

impl Plugin for VoxelPlugin {
    fn register(
        &self,
        #[allow(unused_variables)] _context: PluginRegistrationContext,
    ) -> GameResult {
        Ok(())
    }

    fn init(
        &mut self,
        #[allow(unused_variables)] _scene_path: Option<&str>,
        context: PluginContext,
    ) -> GameResult {
        let mut scene = Scene::new();

        // --- Camera ---
        CameraBuilder::new(
            BaseBuilder::new().with_local_transform(
                TransformBuilder::new()
                    .with_local_position(Vector3::new(8.0, 8.0, 32.0))
                    .build(),
            ),
        )
        .with_fov(75.0_f32.to_radians())
        .with_z_far(256.0)
        .build(&mut scene.graph);

        // --- Light ---
        DirectionalLightBuilder::new(
            BaseLightBuilder::new(
                BaseBuilder::new().with_local_transform(
                    TransformBuilder::new()
                        .with_local_position(Vector3::new(0.0, 10.0, 0.0))
                        .build(),
                ),
            )
            .with_color(Color::WHITE),
        )
        .build(&mut scene.graph);

        // --- Chunk Mesh ---
        let mut chunk = Chunk::new(0, 0, 0);
        chunk.fill(BlockId::STONE);
        let mesh = greedy_mesh(&chunk);

        let vertices: Vec<StaticVertex> = mesh
            .vertices
            .iter()
            .map(|v| StaticVertex {
                position: Vector3::new(v.position[0], v.position[1], v.position[2]),
                normal: Vector3::new(0.0, 1.0, 0.0),
                tex_coord: Vector2::new(0.0, 0.0),
                tangent: Vector4::new(0.0, 0.0, 0.0, 0.0),
            })
            .collect();

        let vertex_buffer = VertexBuffer::new(vertices.len(), vertices).unwrap();
        let triangles: Vec<TriangleDefinition> = (0..mesh.vertices.len() / 3)
            .map(|i| TriangleDefinition([
                (i * 3) as u32,
                (i * 3 + 1) as u32,
                (i * 3 + 2) as u32,
            ]))
            .collect();
        let triangle_buffer = TriangleBuffer::new(triangles);
        let surface_data = SurfaceData::new(vertex_buffer, triangle_buffer);

        let material = Material::standard();
        let material_res = MaterialResource::new_ok(
            Uuid::new_v4(),
            ResourceKind::Embedded,
            material,
        );

        MeshBuilder::new(BaseBuilder::new())
            .with_surfaces(vec![
                SurfaceBuilder::new(SurfaceResource::new_ok(
                    Uuid::new_v4(),
                    ResourceKind::Embedded,
                    surface_data,
                ))
                .with_material(material_res)
                .build(),
            ])
            .build(&mut scene.graph);

        context.scenes.add(scene);
        Ok(())
    }

    fn update(
        &mut self,
        #[allow(unused_variables)] _context: &mut PluginContext,
    ) -> GameResult {
        Ok(())
    }

    fn on_os_event(
        &mut self,
        #[allow(unused_variables)] _event: &Event<()>,
        #[allow(unused_variables)] _context: PluginContext,
    ) -> GameResult {
        Ok(())
    }
}

// ------------------------------------------------------------------
// Main
// ------------------------------------------------------------------

fn main() {
    let event_loop = fyrox::event_loop::EventLoop::new().unwrap();
    let mut executor = fyrox::engine::executor::Executor::from_params(
        Some(event_loop),
        fyrox::engine::GraphicsContextParams {
            window_attributes: {
                let mut attrs = fyrox::window::WindowAttributes::default();
                attrs.title = "Voxel World — Fyrox".to_string();
                attrs.resizable = true;
                attrs
            },
            vsync: true,
            msaa_sample_count: None,
            graphics_server_constructor: Default::default(),
            named_objects: false,
        },
    );
    executor.add_plugin(VoxelPlugin::default());
    executor.run();

}
