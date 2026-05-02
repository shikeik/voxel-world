//! 渲染数据协议 —— 纯数据结构，不含任何渲染引擎依赖。
//!
//! wgpu、Fyrox 或任何未来的后端都消费这些数据。

use vw_mesh::Vertex;

/// 引擎无关的 mesh 数据，可直接上传 GPU。
#[derive(Debug, Clone)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// 世界空间变换。
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// 渲染命令 —— 游戏逻辑每帧输出给渲染器的数据。
#[derive(Debug, Clone)]
pub struct RenderFrame {
    /// 相机参数。
    pub camera: Camera,
    /// 需要绘制的 chunk mesh 列表（世界空间位置已包含在 vertex position 中）。
    pub chunks: Vec<ChunkRenderData>,
    /// 窗口是否需要重绘（false 时可跳过渲染节省电量）。
    pub should_render: bool,
}

/// 单个 chunk 的渲染数据。
#[derive(Debug, Clone)]
pub struct ChunkRenderData {
    pub mesh: MeshData,
}
