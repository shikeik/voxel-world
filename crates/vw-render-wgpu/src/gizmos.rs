//! Gizmos 渲染系统 —— 屏幕固定大小的 3D 辅助几何体。
//!
//! 当前提供：
//! - draw_fixed_cube：屏幕固定大小的实心立方体
//! - draw_fixed_plane：屏幕固定大小的双面平面（XY 轴）

use wgpu::util::DeviceExt;

/// 深度测试模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GizmoDepthMode {
    /// 正常深度测试与写入（被场景遮挡）。
    #[default]
    TestAndWrite,
    /// 总是显示在最前。
    Overlay,
}

/// 单个 Gizmo 实例数据。
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GizmoInstance {
    pub world_center: [f32; 3],
    pub color: [f32; 3],
    pub pixel_size: f32,
    pub world_rotation: [f32; 4],
    pub base_scale: [f32; 3],
    pub scale_mask: [f32; 3],
    /// 1.0 = 不受光照与雾影响，直接输出纯色。
    pub unlit: f32,
}

impl GizmoInstance {
    pub fn new(
        world_center: glam::Vec3,
        color: [f32; 3],
        pixel_size: f32,
        world_rotation: glam::Quat,
        base_scale: glam::Vec3,
        scale_mask: glam::Vec3,
        unlit: f32,
    ) -> Self {
        Self {
            world_center: world_center.to_array(),
            color,
            pixel_size,
            world_rotation: world_rotation.to_array(),
            base_scale: base_scale.to_array(),
            scale_mask: scale_mask.to_array(),
            unlit,
        }
    }
}

struct GizmoMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
}

/// Gizmos 渲染器。
pub struct Gizmos {
    show: bool,
    depth_mode: GizmoDepthMode,
    box_mesh: GizmoMesh,
    box_instances: Vec<GizmoInstance>,
    box_instance_buffer: wgpu::Buffer,
    plane_mesh: GizmoMesh,
    plane_instances: Vec<GizmoInstance>,
    plane_instance_buffer: wgpu::Buffer,
    pipeline_depth: wgpu::RenderPipeline,
    pipeline_overlay: wgpu::RenderPipeline,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GizmoVertex {
    position: [f32; 3],
    normal: [f32; 3],
}

fn create_plane_mesh(device: &wgpu::Device) -> GizmoMesh {
    // ZY 平面上的单位正方形，法线朝 +X（仅面向 x+ 方向可见，单面）
    // 顶点从 x+ 方向看为 CCW（配合 FrontFace::Ccw + CullMode::Back）
    let vertices = vec![
        GizmoVertex {
            position: [0.0, -0.5, -0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.0, -0.5, 0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.0, 0.5, 0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.0, 0.5, -0.5],
            normal: [1.0, 0.0, 0.0],
        },
    ];
    // indices 反转，使正面从 x+ 方向看为 CCW
    let indices: Vec<u32> = vec![2, 1, 0, 3, 2, 0];
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("gizmo_plane_vertex"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("gizmo_plane_index"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    GizmoMesh {
        vertex_buffer,
        index_buffer,
        index_count: indices.len() as u32,
    }
}

fn create_box_mesh(device: &wgpu::Device) -> GizmoMesh {
    let vertices = vec![
        // +X
        GizmoVertex {
            position: [0.5, -0.5, -0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, -0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, 0.5],
            normal: [1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, -0.5, 0.5],
            normal: [1.0, 0.0, 0.0],
        },
        // -X
        GizmoVertex {
            position: [-0.5, -0.5, 0.5],
            normal: [-1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [-0.5, 0.5, 0.5],
            normal: [-1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [-0.5, 0.5, -0.5],
            normal: [-1.0, 0.0, 0.0],
        },
        GizmoVertex {
            position: [-0.5, -0.5, -0.5],
            normal: [-1.0, 0.0, 0.0],
        },
        // +Y
        GizmoVertex {
            position: [-0.5, 0.5, 0.5],
            normal: [0.0, 1.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, 0.5],
            normal: [0.0, 1.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, -0.5],
            normal: [0.0, 1.0, 0.0],
        },
        GizmoVertex {
            position: [-0.5, 0.5, -0.5],
            normal: [0.0, 1.0, 0.0],
        },
        // -Y
        GizmoVertex {
            position: [-0.5, -0.5, -0.5],
            normal: [0.0, -1.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, -0.5, -0.5],
            normal: [0.0, -1.0, 0.0],
        },
        GizmoVertex {
            position: [0.5, -0.5, 0.5],
            normal: [0.0, -1.0, 0.0],
        },
        GizmoVertex {
            position: [-0.5, -0.5, 0.5],
            normal: [0.0, -1.0, 0.0],
        },
        // +Z
        GizmoVertex {
            position: [-0.5, -0.5, 0.5],
            normal: [0.0, 0.0, 1.0],
        },
        GizmoVertex {
            position: [0.5, -0.5, 0.5],
            normal: [0.0, 0.0, 1.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, 0.5],
            normal: [0.0, 0.0, 1.0],
        },
        GizmoVertex {
            position: [-0.5, 0.5, 0.5],
            normal: [0.0, 0.0, 1.0],
        },
        // -Z
        GizmoVertex {
            position: [0.5, -0.5, -0.5],
            normal: [0.0, 0.0, -1.0],
        },
        GizmoVertex {
            position: [-0.5, -0.5, -0.5],
            normal: [0.0, 0.0, -1.0],
        },
        GizmoVertex {
            position: [-0.5, 0.5, -0.5],
            normal: [0.0, 0.0, -1.0],
        },
        GizmoVertex {
            position: [0.5, 0.5, -0.5],
            normal: [0.0, 0.0, -1.0],
        },
    ];
    let indices: Vec<u32> = vec![
        0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 12, 14, 15, 16, 17,
        18, 16, 18, 19, 20, 21, 22, 20, 22, 23,
    ];
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("gizmo_box_vertex"),
        contents: bytemuck::cast_slice(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("gizmo_box_index"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    GizmoMesh {
        vertex_buffer,
        index_buffer,
        index_count: indices.len() as u32,
    }
}

fn create_gizmo_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    surface_format: wgpu::TextureFormat,
    depth_mode: GizmoDepthMode,
    label: &str,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("gizmo_shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
            "shaders/gizmos.wgsl"
        ))),
    });

    let vertex_buffer_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GizmoVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
        ],
    };

    let instance_buffer_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<GizmoInstance>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: 28,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: 44,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 56,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 68,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32,
            },
        ],
    };

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&format!("gizmo_pipeline_layout_{}", label)),
        bind_group_layouts: &[camera_bind_group_layout],
        push_constant_ranges: &[],
    });

    let (depth_compare, depth_write) = match depth_mode {
        GizmoDepthMode::TestAndWrite => (wgpu::CompareFunction::Less, true),
        GizmoDepthMode::Overlay => (wgpu::CompareFunction::Always, false),
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(&format!("gizmo_pipeline_{}", label)),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[vertex_buffer_layout, instance_buffer_layout],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Back),
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: depth_write,
            depth_compare,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

impl Gizmos {
    pub fn new(
        device: &wgpu::Device,
        camera_bind_group_layout: &wgpu::BindGroupLayout,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let box_mesh = create_box_mesh(device);
        let plane_mesh = create_plane_mesh(device);
        let initial_capacity = 1024usize;
        let instance_buffer_size = (initial_capacity * std::mem::size_of::<GizmoInstance>()) as u64;

        let box_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gizmo_box_instance"),
            size: instance_buffer_size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let plane_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gizmo_plane_instance"),
            size: instance_buffer_size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let pipeline_depth = create_gizmo_pipeline(
            device,
            camera_bind_group_layout,
            surface_format,
            GizmoDepthMode::TestAndWrite,
            "depth",
        );
        let pipeline_overlay = create_gizmo_pipeline(
            device,
            camera_bind_group_layout,
            surface_format,
            GizmoDepthMode::Overlay,
            "overlay",
        );

        Self {
            show: false,
            depth_mode: GizmoDepthMode::TestAndWrite,
            box_mesh,
            box_instances: Vec::new(),
            box_instance_buffer,
            plane_mesh,
            plane_instances: Vec::new(),
            plane_instance_buffer,
            pipeline_depth,
            pipeline_overlay,
        }
    }

    pub fn set_depth_mode(&mut self, mode: GizmoDepthMode) {
        self.depth_mode = mode;
    }

    pub fn depth_mode(&self) -> GizmoDepthMode {
        self.depth_mode
    }

    pub fn show(&self) -> bool {
        self.show
    }

    pub fn set_show(&mut self, show: bool) {
        if self.show != show {
            log::info!("Gizmos: {}", if show { "显示" } else { "隐藏" });
            self.show = show;
        }
    }

    pub fn toggle(&mut self) {
        self.set_show(!self.show);
    }

    pub fn clear(&mut self) {
        self.box_instances.clear();
        self.plane_instances.clear();
    }

    /// 屏幕固定大小的实心立方体（无论远近，屏幕像素尺寸恒定）。
    pub fn draw_fixed_cube(
        &mut self,
        center: glam::Vec3,
        rotation: glam::Quat,
        pixel_size: f32,
        color: [f32; 3],
        base_scale: glam::Vec3,
        scale_mask: glam::Vec3,
        unlit: f32,
    ) {
        self.box_instances.push(GizmoInstance::new(
            center, color, pixel_size, rotation, base_scale, scale_mask, unlit,
        ));
    }

    /// 屏幕固定大小的单面平面（ZY 轴，法线朝 +X），无论远近屏幕像素尺寸恒定。
    pub fn draw_fixed_plane(
        &mut self,
        center: glam::Vec3,
        rotation: glam::Quat,
        pixel_size: f32,
        color: [f32; 3],
        base_scale: glam::Vec3,
        scale_mask: glam::Vec3,
        unlit: f32,
    ) {
        self.plane_instances.push(GizmoInstance::new(
            center, color, pixel_size, rotation, base_scale, scale_mask, unlit,
        ));
    }

    pub fn render(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        camera_bind_group: &wgpu::BindGroup,
    ) {
        if !self.show {
            return;
        }
        self.render_internal(render_pass, queue, camera_bind_group);
    }

    pub(crate) fn render_always(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        camera_bind_group: &wgpu::BindGroup,
    ) {
        self.render_internal(render_pass, queue, camera_bind_group);
    }

    fn render_internal(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        camera_bind_group: &wgpu::BindGroup,
    ) {
        let pipeline = match self.depth_mode {
            GizmoDepthMode::TestAndWrite => &self.pipeline_depth,
            GizmoDepthMode::Overlay => &self.pipeline_overlay,
        };
        render_pass.set_pipeline(pipeline);
        render_pass.set_bind_group(0, camera_bind_group, &[]);

        if !self.box_instances.is_empty() {
            let data = bytemuck::cast_slice(&self.box_instances);
            if data.len() as u64 > self.box_instance_buffer.size() {
                log::warn!("Gizmos box instance buffer 不足，部分实例被丢弃");
            } else {
                queue.write_buffer(&self.box_instance_buffer, 0, data);
                render_pass.set_vertex_buffer(0, self.box_mesh.vertex_buffer.slice(..));
                render_pass
                    .set_vertex_buffer(1, self.box_instance_buffer.slice(..data.len() as u64));
                render_pass.set_index_buffer(
                    self.box_mesh.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                render_pass.draw_indexed(
                    0..self.box_mesh.index_count,
                    0,
                    0..self.box_instances.len() as u32,
                );
            }
        }

        if !self.plane_instances.is_empty() {
            let data = bytemuck::cast_slice(&self.plane_instances);
            if data.len() as u64 > self.plane_instance_buffer.size() {
                log::warn!("Gizmos plane instance buffer 不足，部分实例被丢弃");
            } else {
                queue.write_buffer(&self.plane_instance_buffer, 0, data);
                render_pass.set_vertex_buffer(0, self.plane_mesh.vertex_buffer.slice(..));
                render_pass
                    .set_vertex_buffer(1, self.plane_instance_buffer.slice(..data.len() as u64));
                render_pass.set_index_buffer(
                    self.plane_mesh.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                render_pass.draw_indexed(
                    0..self.plane_mesh.index_count,
                    0,
                    0..self.plane_instances.len() as u32,
                );
            }
        }
    }
}
