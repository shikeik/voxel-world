//! RenderBackend Trait — 引擎无关的渲染抽象层。
//!
//! 所有渲染后端（Fyrox、wgpu 等）都必须实现这个 trait。
//! 上层游戏逻辑只与 `RenderBackend` 交互，不直接依赖任何引擎。

/// 引擎无关的 mesh 数据。
///
/// TODO:
/// - 把 Vertex 结构从 vw-mesh 映射过来
/// - 添加 per-vertex normal / UV
pub struct MeshData {
    pub vertices: Vec<f32>, // 每 3 个 float 一个顶点位置
    pub indices: Vec<u32>,
    // TODO: normals
    // TODO: uvs
    // TODO: per-vertex block_id / color
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / 3
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// 世界空间变换。
pub struct Transform {
    pub position: [f32; 3],
    pub rotation: [f32; 4], // quaternion (x, y, z, w)
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }
    }
}

/// 相机参数。
pub struct Camera {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub fov: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            forward: [0.0, 0.0, -1.0],
            up: [0.0, 1.0, 0.0],
            fov: 75.0_f32.to_radians(),
            near: 0.1,
            far: 1000.0,
        }
    }
}

/// 轴对齐包围盒，用于视锥体裁剪。
pub struct AABB {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl AABB {
    pub fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    pub fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    pub fn size(&self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }
}

/// Mesh 在 GPU 侧的句柄。
///
/// TODO: 实际实现中应包装引擎特定的 mesh 资源 ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshHandle(pub u64);

/// 渲染后端 trait。
///
/// 实现者：FyroxBackend、WgpuBackend 等。
pub trait RenderBackend {
    /// 提交 mesh 数据到 GPU，返回句柄。
    fn submit_mesh(&mut self, mesh: &MeshData, transform: &Transform) -> MeshHandle;

    /// 移除 mesh，释放 GPU 资源。
    fn remove_mesh(&mut self, handle: MeshHandle);

    /// 设置相机。
    fn set_camera(&mut self, camera: &Camera);

    /// 视锥体裁剪：判断 AABB 是否在视野内。
    fn cull_frustum(&self, bounds: &AABB) -> bool;

    /// 呈现一帧。
    fn present(&mut self);
}
