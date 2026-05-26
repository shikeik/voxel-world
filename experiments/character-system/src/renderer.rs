//! wgpu 渲染器
//!
//! 完全按 Veloren 方式：LocalsUniform = model_mat + model_pos，BonesUniform = 16 个 bone 矩阵。
//! Shader 中：world_pos = bone_mat * vertex + model_pos

use glam::{Mat4, Vec3};
use std::sync::Arc;
use winit::window::Window;

use crate::mesh::{FigureMesh, FigureVertex};
use wgpu::util::DeviceExt;
use crate::skeleton::ComputedCharacterSkeleton;

/// 相机 Uniform（与 shader 对齐）
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    pub position: [f32; 3],
    pub _pad: f32,
}

/// 光源 Uniform（与 shader 对齐）
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightUniform {
    pub direction: [f32; 4],
    pub color: [f32; 4],
    pub ambient: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub _pad2: f32,
}

/// Locals Uniform（Veloren 风格：model_mat + model_pos）
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LocalsUniform {
    pub model_mat: [[f32; 4]; 4],
    pub model_pos: [f32; 3],
    pub _pad: f32,
}

/// 骨骼数据（与 shader 对齐）
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BoneData {
    pub bone_mat: [[f32; 4]; 4],
    pub normals_mat: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BonesUniform {
    pub data: [BoneData; 16],
}

/// 单个部位渲染数据
pub struct FigurePart {
    pub name: String,
    pub bone_idx: u32,
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub locals_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
}

/// 渲染器主结构
pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,

    pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,

    camera_buffer: wgpu::Buffer,
    light_buffer: wgpu::Buffer,
    bones_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    locals_bind_group_layout: wgpu::BindGroupLayout,

    pub parts: Vec<FigurePart>,
    grid_vertex_buffer: Option<wgpu::Buffer>,
    grid_index_buffer: Option<wgpu::Buffer>,
    grid_index_count: u32,
    identity_bind_group: wgpu::BindGroup,

    cursor_vertex_buffer: Option<wgpu::Buffer>,
    cursor_index_buffer: Option<wgpu::Buffer>,
    cursor_index_count: u32,
    cursor_locals_buffer: wgpu::Buffer,
    cursor_bind_group: wgpu::BindGroup,
}

impl Renderer {
    pub async fn new(window: Arc<Window>) -> Self {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let surface = instance.create_surface(window.clone()).unwrap();

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .expect("请求适配器失败");

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    label: Some("device"),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await
            .expect("请求设备失败");

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("获取默认配置失败");
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        // --- Shader ---
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("figure_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        // --- Bind Group Layouts ---
        let camera_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera_bind_group_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        // Veloren 风格：locals (binding 0) + bones (binding 1)
        let locals_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("locals_bind_group_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        // --- Uniform Buffers ---
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera_buffer"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let light_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light_buffer"),
            size: std::mem::size_of::<LightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bones_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bones_buffer"),
            size: std::mem::size_of::<BonesUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bind_group"),
            layout: &camera_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: light_buffer.as_entire_binding(),
                },
            ],
        });

        // --- Pipelines ---
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline_layout"),
            bind_group_layouts: &[&camera_bind_group_layout, &locals_bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("figure_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<FigureVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 36, shader_location: 3, format: wgpu::VertexFormat::Uint32 },
                    ],
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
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
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 线框 pipeline（用于网格线）
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("line_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<FigureVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x3 },
                        wgpu::VertexAttribute { offset: 36, shader_location: 3, format: wgpu::VertexFormat::Uint32 },
                    ],
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 网格用的 identity bind group（model_mat = identity, model_pos = 0）
        let identity_locals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("identity_locals"),
            size: std::mem::size_of::<LocalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let identity_locals = LocalsUniform {
            model_mat: Mat4::IDENTITY.to_cols_array_2d(),
            model_pos: [0.0, 0.0, 0.0],
            _pad: 0.0,
        };
        queue.write_buffer(&identity_locals_buffer, 0, bytemuck::cast_slice(&[identity_locals]));
        let identity_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("identity_bind_group"),
            layout: &locals_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: identity_locals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bones_buffer.as_entire_binding(),
                },
            ],
        });

        // 游标 bind group
        let cursor_locals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cursor_locals"),
            size: std::mem::size_of::<LocalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cursor_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cursor_bind_group"),
            layout: &locals_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: cursor_locals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: bones_buffer.as_entire_binding(),
                },
            ],
        });

        let renderer = Self {
            device,
            queue,
            surface,
            config,
            pipeline,
            line_pipeline,
            camera_buffer,
            light_buffer,
            bones_buffer,
            camera_bind_group,
            locals_bind_group_layout,
            parts: Vec::new(),
            grid_vertex_buffer: None,
            grid_index_buffer: None,
            grid_index_count: 0,
            identity_bind_group,
            cursor_vertex_buffer: None,
            cursor_index_buffer: None,
            cursor_index_count: 0,
            cursor_locals_buffer,
            cursor_bind_group,
        };

        // 初始化默认光源和 identity 骨骼
        renderer.update_light(Vec3::new(0.3, -0.8, 0.5).normalize(), Vec3::new(1.0, 0.95, 0.8), 0.3);
        renderer.update_identity_bones();

        renderer
    }

    /// 创建深度纹理
    fn create_depth_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth_texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// 添加部位 mesh
    pub fn add_part(&mut self, name: &str, bone_idx: u32, mesh: &FigureMesh) {
        if mesh.is_empty() {
            log::warn!("部位 {} 的 mesh 为空，跳过", name);
            return;
        }

        let vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}_vertices", name)),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("{}_indices", name)),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let locals_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{}_locals", name)),
            size: std::mem::size_of::<LocalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("{}_bind_group", name)),
            layout: &self.locals_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: locals_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.bones_buffer.as_entire_binding(),
                },
            ],
        });

        self.parts.push(FigurePart {
            name: name.to_string(),
            bone_idx,
            vertex_buffer,
            index_buffer,
            index_count: mesh.indices.len() as u32,
            locals_buffer,
            bind_group,
        });
    }

    /// 设置地面网格
    pub fn set_grid(&mut self, vertices: Vec<FigureVertex>, indices: Vec<u32>) {
        self.grid_vertex_buffer = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid_vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        self.grid_index_buffer = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid_indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }));
        self.grid_index_count = indices.len() as u32;
    }

    /// 设置焦点调试游标（红色空心立方线框）
    pub fn set_focus_cursor(&mut self, vertices: Vec<FigureVertex>, indices: Vec<u32>, pos: Vec3) {
        self.cursor_vertex_buffer = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cursor_vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
        self.cursor_index_buffer = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cursor_indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        }));
        self.cursor_index_count = indices.len() as u32;

        self.update_focus_cursor_pos(pos);
    }

    /// 更新游标位置
    pub fn update_focus_cursor_pos(&self, pos: Vec3) {
        let locals = LocalsUniform {
            model_mat: Mat4::IDENTITY.to_cols_array_2d(),
            model_pos: pos.to_array(),
            _pad: 0.0,
        };
        self.queue.write_buffer(&self.cursor_locals_buffer, 0, bytemuck::cast_slice(&[locals]));
    }

    /// 更新相机
    pub fn update_camera(&self, view_proj: Mat4, position: Vec3) {
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            position: position.to_array(),
            _pad: 0.0,
        };
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[uniform]));
    }

    /// 更新光源
    pub fn update_light(&self, direction: Vec3, color: Vec3, ambient: f32) {
        let uniform = LightUniform {
            direction: [direction.x, direction.y, direction.z, 0.0],
            color: [color.x, color.y, color.z, 1.0],
            ambient,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        };
        self.queue.write_buffer(&self.light_buffer, 0, bytemuck::cast_slice(&[uniform]));
    }

    /// 更新骨骼为 identity
    pub fn update_identity_bones(&self) {
        let identity = Mat4::IDENTITY.to_cols_array_2d();
        let bone = BoneData {
            bone_mat: identity,
            normals_mat: identity,
        };
        let bones = BonesUniform {
            data: [bone; 16],
        };
        self.queue.write_buffer(&self.bones_buffer, 0, bytemuck::cast_slice(&[bones]));
    }

    /// 更新骨骼 uniform buffer
    pub fn update_bones(&self, computed: &ComputedCharacterSkeleton) {
        let identity = Mat4::IDENTITY.to_cols_array_2d();
        let mut bones = BonesUniform {
            data: [BoneData { bone_mat: identity, normals_mat: identity }; 16],
        };

        for (i, bone_data) in bones.data.iter_mut().enumerate() {
            let mat = computed.bone_mat(i);
            bone_data.bone_mat = mat.to_cols_array_2d();
            bone_data.normals_mat = mat.to_cols_array_2d();
        }

        self.queue.write_buffer(&self.bones_buffer, 0, bytemuck::cast_slice(&[bones]));
    }

    /// 设置角色世界位置（Y-up）
    pub fn set_model_pos(&self, pos: Vec3) {
        let locals = LocalsUniform {
            model_mat: Mat4::IDENTITY.to_cols_array_2d(),
            model_pos: pos.to_array(),
            _pad: 0.0,
        };
        for part in &self.parts {
            self.queue.write_buffer(&part.locals_buffer, 0, bytemuck::cast_slice(&[locals]));
        }
    }

    /// 单独设置某个 part 的 model_mat 和 model_pos
    pub fn set_part_transform(&self, idx: usize, model_mat: Mat4, pos: Vec3) {
        if let Some(part) = self.parts.get(idx) {
            let locals = LocalsUniform {
                model_mat: model_mat.to_cols_array_2d(),
                model_pos: pos.to_array(),
                _pad: 0.0,
            };
            self.queue.write_buffer(&part.locals_buffer, 0, bytemuck::cast_slice(&[locals]));
        }
    }

    /// 调整大小
    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        self.surface.configure(&self.device, &self.config);
    }

    /// 渲染一帧
    pub fn render(&self, _first_person: bool) {
        let frame = match self.surface.get_current_texture() {
            Ok(t) => t,
            Err(e) => {
                log::warn!("获取 surface texture 失败: {:?}", e);
                return;
            }
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth_view = Self::create_depth_texture(&self.device, self.config.width, self.config.height);

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render_encoder"),
        });

        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.53,
                            g: 0.81,
                            b: 0.92,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // 绘制角色部位
            render_pass.set_pipeline(&self.pipeline);
            render_pass.set_bind_group(0, &self.camera_bind_group, &[]);

            for part in &self.parts {
                render_pass.set_bind_group(1, &part.bind_group, &[]);
                render_pass.set_vertex_buffer(0, part.vertex_buffer.slice(..));
                render_pass.set_index_buffer(part.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..part.index_count, 0, 0..1);
            }

            // 绘制地面网格（identity model_mat + model_pos = 0）
            if let (Some(vb), Some(ib)) = (&self.grid_vertex_buffer, &self.grid_index_buffer) {
                render_pass.set_pipeline(&self.line_pipeline);
                render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                render_pass.set_bind_group(1, &self.identity_bind_group, &[]);
                render_pass.set_vertex_buffer(0, vb.slice(..));
                render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..self.grid_index_count, 0, 0..1);
            }

            // 绘制焦点调试游标
            if let (Some(vb), Some(ib)) = (&self.cursor_vertex_buffer, &self.cursor_index_buffer) {
                render_pass.set_pipeline(&self.line_pipeline);
                render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                render_pass.set_bind_group(1, &self.cursor_bind_group, &[]);
                render_pass.set_vertex_buffer(0, vb.slice(..));
                render_pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..self.cursor_index_count, 0, 0..1);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        frame.present();
    }
}
