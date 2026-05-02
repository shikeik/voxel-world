//! Fyrox Backend — Fyrox 引擎的 RenderBackend 实现。
//!
//! ⚠️ 已废弃：项目已迁移到 wgpu 后端。保留文件仅供参考。

use vw_render_api::{AABB, Camera, MeshData, Transform};

/// Fyrox 渲染后端（废弃）。
pub struct FyroxBackend {
    next_handle: u64,
}

impl FyroxBackend {
    pub fn new() -> Self {
        Self { next_handle: 1 }
    }
}
