//! Shadow map 渲染 — 深度预 pass 和光空间 MVP 构建。

use crate::WgpuRenderer;

const SHADOW_MAP_SIZE: u32 = 2048;
const SHADOW_HALF_SIZE: f32 = 80.0;
const SHADOW_NEAR: f32 = 10.0;
const SHADOW_FAR: f32 = 400.0;
const SHADOW_EYE_DISTANCE: f32 = 200.0;
const SHADOW_SCENE_CENTER: [f32; 3] = [32.0, 64.0, 32.0];

impl WgpuRenderer {
    /// 构建光空间 view-projection 矩阵（正交投影）。
    pub(crate) fn build_light_view_proj(&self) -> [[f32; 4]; 4] {
        use glam::{Mat4, Vec3};

        let light_dir = Vec3::from_array(self.sun_direction).normalize();
        let scene_center = Vec3::from_array(SHADOW_SCENE_CENTER);
        let eye = scene_center - light_dir * SHADOW_EYE_DISTANCE;
        let target = scene_center;
        let up = Vec3::Y;

        let view = Mat4::look_at_rh(eye, target, up);
        let proj = Mat4::orthographic_rh(
            -SHADOW_HALF_SIZE,
            SHADOW_HALF_SIZE,
            -SHADOW_HALF_SIZE,
            SHADOW_HALF_SIZE,
            SHADOW_NEAR,
            SHADOW_FAR,
        );

        (proj * view).to_cols_array_2d()
    }

    /// 执行 shadow depth pass，将所有 chunk mesh 渲染到 shadow map。
    pub(crate) fn shadow_pass(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow_pass"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });

        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &self.shadow_mvp_bind_group, &[]);

        for mesh in self.chunk_meshes.values() {
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            self.frame_draw_calls += 1;
            self.frame_triangles += mesh.index_count as usize / 3;
        }
    }
}

/// Shadow map 纹理和采样器创建辅助函数。
pub(crate) fn create_shadow_resources(
    device: &wgpu::Device,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let size = wgpu::Extent3d {
        width: SHADOW_MAP_SIZE,
        height: SHADOW_MAP_SIZE,
        depth_or_array_layers: 1,
    };
    let desc = wgpu::TextureDescriptor {
        label: Some("shadow_texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let texture = device.create_texture(&desc);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("shadow_sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::FilterMode::Nearest,
        compare: None,
        ..Default::default()
    });
    (texture, view, sampler)
}
