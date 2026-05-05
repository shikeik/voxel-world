//! Shadow map 渲染 — 深度预 pass 和光空间 MVP 构建。

use crate::WgpuRenderer;


const SHADOW_NEAR: f32 = 10.0;
const SHADOW_FAR: f32 = 400.0;
const SHADOW_EYE_DISTANCE: f32 = 200.0;

impl WgpuRenderer {
    /// 构建光空间 view-projection 矩阵（正交投影）。
    /// scene_center 使用相机位置并对齐到 shadow map texel 网格，消除移动时的阴影抖动。
    pub(crate) fn build_light_view_proj(&self, camera_position: [f32; 3]) -> [[f32; 4]; 4] {
        use glam::{Mat4, Vec3};

        let light_dir = Vec3::from_array(self.sun_direction).normalize();
        let scene_center = Vec3::from_array(camera_position);
        let up = Vec3::Y;

        let half_size = self.shadow_half_size;
        let texel_size = (2.0 * half_size) / self.shadow_map_size as f32;

        // 计算 light view 空间的基向量
        let right = up.cross(light_dir).normalize();
        let up_dir = light_dir.cross(right).normalize();

        // 将 scene_center 在 right 和 up_dir 方向上对齐到 texel 网格
        // 这样 shadow map 的像素在世界空间中保持固定，消除抖动
        let center_right = scene_center.dot(right);
        let center_up = scene_center.dot(up_dir);
        let snapped_center_right = (center_right / texel_size).round() * texel_size;
        let snapped_center_up = (center_up / texel_size).round() * texel_size;
        let snapped_center = right * snapped_center_right
            + up_dir * snapped_center_up
            + light_dir * scene_center.dot(light_dir);

        let eye = snapped_center - light_dir * SHADOW_EYE_DISTANCE;
        let target = snapped_center;

        let view = Mat4::look_at_rh(eye, target, up);
        let proj = Mat4::orthographic_rh(
            -half_size,
            half_size,
            -half_size,
            half_size,
            SHADOW_NEAR,
            SHADOW_FAR,
        );

        (proj * view).to_cols_array_2d()
    }

    /// 执行 shadow depth pass，只渲染相机附近落在阴影范围内的 chunk mesh。
    pub(crate) fn shadow_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        camera: &vw_render_api::Camera,
    ) {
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

        // 阴影正交投影覆盖范围（世界空间）
        let shadow_range = self.shadow_half_size * self.block_world_size;
        let cam_pos = camera.position;

        for mesh in self.region_meshes.values() {
            let center = mesh.aabb.center();
            let dx = center[0] - cam_pos[0];
            let dz = center[2] - cam_pos[2];
            let dist_sq = dx * dx + dz * dz;
            // 用 chunk 半对角线作余量，避免边缘被错误剔除
            let half_diag = mesh.aabb.size()[0] * 0.86;
            let max_dist = shadow_range + half_diag;
            if dist_sq > max_dist * max_dist {
                continue;
            }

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
    shadow_map_size: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let size = wgpu::Extent3d {
        width: shadow_map_size,
        height: shadow_map_size,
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
