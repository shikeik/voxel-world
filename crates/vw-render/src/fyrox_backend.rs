//! Fyrox Backend — Fyrox 引擎的 RenderBackend 实现。
//!
//! TODO:
//! - 引入 fyrox crate 依赖
//! - 实现 submit_mesh：把 MeshData 转成 Fyrox Surface
//! - 实现 set_camera：控制 Fyrox Scene 的 Camera 节点
//! - 实现 present：调用 Fyrox 的 render 一帧

use crate::backend_trait::{AABB, Camera, MeshData, MeshHandle, RenderBackend, Transform};

/// Fyrox 渲染后端。
///
/// TODO: 持有 Fyrox Engine、Scene、Camera Node 的引用。
pub struct FyroxBackend {
    /// TODO: 下一帧可用的 mesh 句柄计数器。
    next_handle: u64,
}

impl FyroxBackend {
    pub fn new() -> Self {
        Self { next_handle: 1 }
    }

    /// TODO: 初始化 Fyrox 引擎、创建窗口、创建默认 Scene 和 Camera。
    pub fn init(&mut self) {
        // Stub — 将在引入 fyrox 依赖后实现。
    }
}

impl RenderBackend for FyroxBackend {
    fn submit_mesh(&mut self, mesh: &MeshData, transform: &Transform) -> MeshHandle {
        let _ = (mesh, transform);
        let handle = MeshHandle(self.next_handle);
        self.next_handle += 1;
        // TODO: 创建 Fyrox Mesh/Surface，绑定材质和纹理。
        handle
    }

    fn remove_mesh(&mut self, _handle: MeshHandle) {
        // TODO: 从 Fyrox Scene 中移除对应的 Node/Mesh。
    }

    fn set_camera(&mut self, _camera: &Camera) {
        // TODO: 更新 Fyrox Camera 节点的位置、朝向、fov。
    }

    fn cull_frustum(&self, _bounds: &AABB) -> bool {
        // TODO: 用 Fyrox 的 Camera frustum 做剔除。
        true // 保守策略：全部渲染
    }

    fn present(&mut self) {
        // TODO: 调用 Fyrox Engine::update/render 完成一帧。
    }
}
