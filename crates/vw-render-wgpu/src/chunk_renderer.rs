//! Chunk mesh GPU 资源管理 — 区域合批上传、删除、清空。
//!
//! 将 region_size × region_size × region_size 个 chunk 的 mesh 合并为单个 GPU buffer，
//! 每区域只需 1 次 draw call。

use wgpu::util::DeviceExt;

use vw_render_api::{MeshData, Transform};

use crate::{GpuRegionMesh, WgpuRenderer};

impl WgpuRenderer {
    /// 上传一个区域（region）的合并 mesh 到 GPU。
    ///
    /// `region_x`, `region_y`, `region_z` 为区域坐标（由 chunk 坐标除以 region_size 得到）。
    /// `meshes` 为区域内所有非空 chunk 的 (MeshData, Transform) 列表。
    /// 空 mesh 会被自动跳过。
    pub fn upload_region_mesh(
        &mut self,
        region_x: i32,
        region_y: i32,
        region_z: i32,
        meshes: &[(MeshData, Transform)],
    ) {
        if meshes.is_empty() {
            self.remove_region_mesh(region_x, region_y, region_z);
            return;
        }

        // 合并所有 chunk 的顶点和索引
        let mut all_vertices = Vec::new();
        let mut all_indices = Vec::new();
        let mut global_aabb_min = [f32::MAX, f32::MAX, f32::MAX];
        let mut global_aabb_max = [f32::MIN, f32::MIN, f32::MIN];

        for (mesh, transform) in meshes {
            if mesh.indices.is_empty() {
                continue;
            }

            let base_index = all_vertices.len() as u32;
            let sx = transform.scale[0];
            let sy = transform.scale[1];
            let sz = transform.scale[2];
            let tx = transform.position[0];
            let ty = transform.position[1];
            let tz = transform.position[2];

            // bake transform 到顶点并追加
            for v in &mesh.vertices {
                let mut gv: crate::GpuVertex = (*v).into();
                gv.position[0] = gv.position[0] * sx + tx;
                gv.position[1] = gv.position[1] * sy + ty;
                gv.position[2] = gv.position[2] * sz + tz;
                all_vertices.push(gv);

                // 扩展 AABB
                for i in 0..3 {
                    if gv.position[i] < global_aabb_min[i] {
                        global_aabb_min[i] = gv.position[i];
                    }
                    if gv.position[i] > global_aabb_max[i] {
                        global_aabb_max[i] = gv.position[i];
                    }
                }
            }

            // 索引偏移后追加
            for &idx in &mesh.indices {
                all_indices.push(base_index + idx);
            }
        }

        if all_indices.is_empty() {
            self.remove_region_mesh(region_x, region_y, region_z);
            return;
        }

        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("region_vertex_buffer"),
                contents: bytemuck::cast_slice(&all_vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("region_index_buffer"),
                contents: bytemuck::cast_slice(&all_indices),
                usage: wgpu::BufferUsages::INDEX,
            });

        let aabb = vw_render_api::AABB::new(global_aabb_min, global_aabb_max);

        self.region_meshes.insert(
            (region_x, region_y, region_z),
            GpuRegionMesh {
                vertex_buffer,
                index_buffer,
                index_count: all_indices.len() as u32,
                aabb,
            },
        );
    }

    /// 移除指定区域的 mesh。
    pub fn remove_region_mesh(&mut self, region_x: i32, region_y: i32, region_z: i32) {
        self.region_meshes.remove(&(region_x, region_y, region_z));
    }

    /// 清空所有区域 mesh。
    pub fn clear_region_meshes(&mut self) {
        self.region_meshes.clear();
        self.region_meshes.shrink_to_fit();
    }
}
