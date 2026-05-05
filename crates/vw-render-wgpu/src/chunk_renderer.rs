//! Chunk mesh GPU 资源管理 — 上传、删除、清空。

use wgpu::util::DeviceExt;

use vw_render_api::{ChunkHandle, MeshData, Transform};

use crate::{GpuChunkMesh, GpuVertex, WgpuRenderer};

impl WgpuRenderer {
    /// 上传 chunk mesh 到 GPU，返回句柄。
    /// 顶点会根据 `transform.position` 偏移到世界空间。
    pub fn upload_chunk_mesh(&mut self, mesh: &MeshData, transform: &Transform) -> ChunkHandle {
        // 空 mesh 不上传，避免创建大小为 0 的 buffer 导致 wgpu slice panic
        if mesh.indices.is_empty() {
            return ChunkHandle(0);
        }

        let handle = ChunkHandle(self.next_handle);
        self.next_handle += 1;

        let sx = transform.scale[0];
        let sy = transform.scale[1];
        let sz = transform.scale[2];
        let gpu_vertices: Vec<GpuVertex> = mesh
            .vertices
            .iter()
            .map(|v| {
                let mut gv: GpuVertex = (*v).into();
                gv.position[0] = gv.position[0] * sx + transform.position[0];
                gv.position[1] = gv.position[1] * sy + transform.position[1];
                gv.position[2] = gv.position[2] * sz + transform.position[2];
                gv
            })
            .collect();

        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("chunk_vertex_buffer"),
                contents: bytemuck::cast_slice(&gpu_vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("chunk_index_buffer"),
                contents: bytemuck::cast_slice(&mesh.indices),
                usage: wgpu::BufferUsages::INDEX,
            });

        let aabb_min = transform.position;
        let aabb_max = [
            transform.position[0] + transform.scale[0] * vw_core::CHUNK_SIZE as f32,
            transform.position[1] + transform.scale[1] * vw_core::CHUNK_SIZE as f32,
            transform.position[2] + transform.scale[2] * vw_core::CHUNK_SIZE as f32,
        ];
        let aabb = vw_render_api::AABB::new(aabb_min, aabb_max);

        self.chunk_meshes.insert(
            handle,
            GpuChunkMesh {
                vertex_buffer,
                index_buffer,
                index_count: mesh.indices.len() as u32,
                aabb,
            },
        );
        handle
    }

    /// 移除指定 chunk mesh。
    pub fn remove_chunk_mesh(&mut self, handle: ChunkHandle) {
        self.chunk_meshes.remove(&handle);
    }

    /// 清空所有 chunk mesh。
    pub fn clear_chunk_meshes(&mut self) {
        self.chunk_meshes.clear();
    }
}
