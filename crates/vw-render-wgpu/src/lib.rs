//! vw-render-wgpu — wgpu 渲染后端。
//!
//! 直接耦合 wgpu，没有抽象层开销。
//! 负责：窗口 surface 管理、渲染管线、chunk mesh GPU 上传、每帧绘制。
//!
//! 当前支持：
//! - Shadow map（方向光硬边阴影）
//! - Lambert 漫反射 + 方向光
//! - 按 block_id 着色

use std::collections::HashMap;
use vw_render_api::Camera;
use winit::window::Window;

mod error;
pub use error::RendererError;

mod chunk_renderer;
mod frustum;
mod gizmos;
mod line_geometry;
mod line_renderer;
mod shadow_renderer;

// ------------------------------------------------------------------
// 常量
// ------------------------------------------------------------------

// 注意：AMBIENT_INTENSITY (0.3) 和 SHADOW_BIAS (0.005) 在 WGSL shader 中硬编码。
// 外置 shader 文件后应统一为单一来源。

/// 天空/雾颜色 RGB（与 WGSL shader 中的 clear color 必须保持一致）。
const SKY_COLOR: [f32; 3] = [0.53, 0.81, 0.92];
/// 默认太阳方向（世界空间）。
const DEFAULT_SUN_DIRECTION: [f32; 3] = [0.3, -0.8, 0.5];

/// wgpu 渲染器。
pub struct WgpuRenderer {
    instance: wgpu::Instance,
    surface: Option<wgpu::Surface<'static>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    #[allow(dead_code)]
    light_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    region_meshes: HashMap<(i32, i32, i32), GpuRegionMesh>,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,

    // 阴影贴图（Shadow map）
    #[allow(dead_code)]
    shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    #[allow(dead_code)]
    shadow_sampler: wgpu::Sampler,
    light_mvp_buffer: wgpu::Buffer,
    shadow_mvp_bind_group: wgpu::BindGroup,
    shadow_map_bind_group: wgpu::BindGroup,
    shadow_pipeline: wgpu::RenderPipeline,

    // 彩色线框管线（chunk 边界 + 焦点方块）
    colored_line_pipeline: wgpu::RenderPipeline,
    show_chunk_boundaries: bool,
    // Chunk 边界（四角红柱 + 侧面黄蓝竖线 + 水平黄线）
    chunk_lines_buffer: Option<wgpu::Buffer>,
    chunk_lines_index_buffer: Option<wgpu::Buffer>,
    chunk_lines_index_count: u32,
    last_boundary_chunk: Option<(i32, i32, i32)>,
    // 焦点方块线框
    focus_block_buffer: Option<wgpu::Buffer>,
    focus_block_index_buffer: Option<wgpu::Buffer>,
    focus_block_index_count: u32,
    last_focus_block: Option<[i32; 3]>,
    // 日夜循环
    sun_direction: [f32; 3],
    fog_near: f32,
    fog_far: f32,
    // 每个方块在世界坐标中占多少单位（由 vw-app 设置）
    block_world_size: f32,
    // 阴影正交投影半尺寸（单位：blocks）
    shadow_half_size: f32,
    // 阴影偏移（防止 shadow acne）
    shadow_bias: f32,
    // 阴影贴图分辨率
    shadow_map_size: u32,
    // 阴影最大渲染距离（blocks）
    shadow_max_distance: f32,
    // shadow_map_bind_group_layout（分辨率变化时需重建 bind group）
    shadow_map_bind_group_layout: wgpu::BindGroupLayout,
    // 世界高度（用于 chunk 边界线贯通高度）
    world_height_blocks: i32,

    // Gizmos 渲染系统
    gizmos: gizmos::Gizmos,

    // 帧渲染统计
    frame_draw_calls: usize,
    frame_triangles: usize,

    // 诊断开关
    pub diagnostics: RenderDiagnostics,

    // GPU 后端信息（用于 HUD 显示）
    backend: wgpu::Backend,
}

struct GpuRegionMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    /// 世界空间轴对齐包围盒，用于视锥/距离剔除。
    aabb: vw_render_api::AABB,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    block_id: u32,
}

impl From<vw_mesh::Vertex> for GpuVertex {
    fn from(v: vw_mesh::Vertex) -> Self {
        Self {
            position: v.position,
            normal: v.normal,
            block_id: v.block_id,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    position: [f32; 3],
    block_scale: f32,
    screen_size: [f32; 2],
    _pad: [f32; 2],
    view: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
}

/// 渲染诊断开关（代码中修改默认值即可切换，无需 UI）。
#[derive(Copy, Clone, Debug)]
pub struct RenderDiagnostics {
    /// 开关 shadow depth pass。
    pub enable_shadow_pass: bool,
    /// 限制渲染 chunk 数量（None = 不限制）。
    pub max_draw_chunks: Option<usize>,
    /// true = fragment shader 直接输出法线颜色，跳过光照/shadow/雾效。
    pub simple_fragment: bool,
    /// 开关 egui UI 渲染。
    pub enable_egui: bool,
    /// 开关世界渲染（shadow + main pass）。
    pub enable_world_render: bool,
    /// 开关 Gizmos 渲染（含太阳）。
    pub enable_gizmos: bool,
    /// UI 子诊断。
    pub ui: UiDiagnostics,
}

impl Default for RenderDiagnostics {
    fn default() -> Self {
        Self {
            enable_shadow_pass: true,
            max_draw_chunks: Some(16000usize),
            simple_fragment: false,
            enable_egui: true,
            enable_world_render: true,
            enable_gizmos: true,
            ui: UiDiagnostics::default(),
        }
    }
}

/// UI 子诊断开关。
#[derive(Copy, Clone, Debug)]
pub struct UiDiagnostics {
    /// Settings 面板（含汉堡按钮）。
    pub enable_settings_panel: bool,
    /// HUD 信息面板整体。
    pub enable_hud: bool,
    /// HUD 内文字标签（false = 保留背景框但无文字，用于定位字体 tessellation 瓶颈）。
    pub enable_hud_text: bool,
    /// 十字准星。
    pub enable_crosshair: bool,
    /// Android 摇杆。
    pub enable_joystick: bool,
    /// 是否枚举显示器视频模式（render_egui_ui 开头）。
    pub enable_egui_video_modes: bool,
    /// 是否采集 winit 输入（take_egui_input）。
    pub enable_egui_input: bool,
    /// 是否执行 egui_ctx.run（即使空闭包也有固定开销）。
    pub enable_egui_run: bool,
    /// 是否执行 draw_ui 闭包内容（run 的子集）。
    pub enable_egui_layout: bool,
    /// 是否处理 platform_output（handle_platform_output）。
    pub enable_egui_output: bool,
    /// 是否执行 tessellation（CPU 顶点生成）。
    pub enable_egui_tessellation: bool,
    /// 是否上传 GPU texture/buffer。
    pub enable_egui_gpu_upload: bool,
    /// 是否执行 GPU render pass。
    pub enable_egui_render_pass: bool,
    /// 是否释放过期 texture（free_texture）。
    pub enable_egui_cleanup: bool,
    /// HUD 上显示完整配置参数（用于排查配置差异）。
    pub show_all_config: bool,
}

impl Default for UiDiagnostics {
    fn default() -> Self {
        Self {
            enable_settings_panel: true,
            enable_hud: true,
            enable_hud_text: true,
            enable_crosshair: true,
            enable_joystick: true,
            enable_egui_video_modes: true,
            enable_egui_input: true,

            enable_egui_run: true,
            enable_egui_layout: true,
            enable_egui_output: true,
            enable_egui_tessellation: true,
            enable_egui_gpu_upload: true,
            enable_egui_render_pass: true,
            enable_egui_cleanup: true,
            show_all_config: true,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct LightUniform {
    direction: [f32; 4],
    color: [f32; 4],
    fog_color: [f32; 3],
    _pad0: f32,
    fog_near: f32,
    fog_far: f32,
    shadow_bias: f32,
    debug_mode: u32,
    _pad1: glam::Vec2,
    _pad2: glam::Vec2,
}

impl LightUniform {
    const FOG_COLOR: [f32; 3] = SKY_COLOR;

    fn new(direction: [f32; 3], color: [f32; 3], fog_near: f32, fog_far: f32, shadow_bias: f32, debug_mode: u32) -> Self {
        Self {
            direction: [direction[0], direction[1], direction[2], 0.0],
            color: [color[0], color[1], color[2], 1.0],
            fog_color: Self::FOG_COLOR,
            _pad0: 0.0,
            fog_near,
            fog_far,
            shadow_bias,
            debug_mode,
            _pad1: glam::Vec2::ZERO,
            _pad2: glam::Vec2::ZERO,
        }
    }
}

impl WgpuRenderer {
    /// 异步初始化 wgpu。在同步上下文中可用 `pollster::block_on` 调用。
    pub async fn new(
        window: std::sync::Arc<Window>,
        fog_near: f32,
        fog_far: f32,
        shadow_half_size: f32,
        shadow_bias: f32,
        shadow_map_size: u32,
    ) -> Result<Self, RendererError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let size = window.inner_size();
        let surface = instance
            .create_surface(window)
            .map_err(RendererError::SurfaceCreate)?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or(RendererError::AdapterNotFound)?;
        log::info!("[Renderer] 选用适配器: {} | 后端: {:?}", adapter.get_info().name, adapter.get_info().backend);

        let mut limits = wgpu::Limits::default();
        limits.max_texture_dimension_2d = adapter.limits().max_texture_dimension_2d;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    required_features: wgpu::Features::empty(),
                    required_limits: limits,
                    label: Some("vw-render-wgpu device"),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .map_err(RendererError::DeviceRequestFailed)?;

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| f.is_srgb())
            .copied()
            .unwrap_or(surface_caps.formats[0]);

        // 优先使用 Immediate（真正的无缓冲直接呈现），不支持则回退 AutoNoVsync
        let present_mode = if surface_caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        log::info!("[Renderer] PresentMode: {:?} | 支持的 modes: {:?}", present_mode, surface_caps.present_modes);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        // Camera 与 Light uniform buffer
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera_uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let light_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light_uniform"),
            size: std::mem::size_of::<LightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("camera_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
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

        let (shadow_texture, shadow_view, shadow_sampler) =
            shadow_renderer::create_shadow_resources(&device, shadow_map_size);

        let light_mvp_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light_mvp_uniform"),
            size: std::mem::size_of::<[[f32; 4]; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Shadow MVP BindGroup（shadow pass 使用，无纹理）
        let shadow_mvp_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("shadow_mvp_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let shadow_mvp_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_mvp_bind_group"),
            layout: &shadow_mvp_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: light_mvp_buffer.as_entire_binding(),
            }],
        });

        // Shadow map BindGroup（main pass 的 fragment shader 使用）
        let shadow_map_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("shadow_map_bind_group_layout"),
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
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering),
                        count: None,
                    },
                ],
            });

        let shadow_map_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_map_bind_group"),
            layout: &shadow_map_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: light_mvp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });

        // Shadow 管线（仅深度）
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow_pipeline_layout"),
                bind_group_layouts: &[&shadow_mvp_bind_group_layout],
                push_constant_ranges: &[],
            });

        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/shadow.wgsl"
            ))),
        });

        let vertex_buffer_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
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
                wgpu::VertexAttribute {
                    offset: std::mem::size_of::<[f32; 6]>() as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow_pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: std::slice::from_ref(&vertex_buffer_layout),
            },
            fragment: None,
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
                bias: wgpu::DepthBiasState {
                    constant: 4,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        // 主管线
        let main_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main_pipeline_layout"),
            bind_group_layouts: &[&camera_bind_group_layout, &shadow_map_bind_group_layout],
            push_constant_ranges: &[],
        });

        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("main_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/main.wgsl"
            ))),
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chunk_pipeline"),
            layout: Some(&main_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &main_shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[vertex_buffer_layout],
            },
            fragment: Some(wgpu::FragmentState {
                module: &main_shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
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
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview: None,
            cache: None,
        });

        let light = LightUniform::new(DEFAULT_SUN_DIRECTION, [1.0, 1.0, 1.0], fog_near, fog_far, shadow_bias, 0);
        queue.write_buffer(&light_buffer, 0, bytemuck::cast_slice(&[light]));

        let (depth_texture, depth_view) = Self::create_depth_texture(&device, &config);
        let colored_line_pipeline = line_renderer::create_colored_line_pipeline(
            &device,
            &camera_bind_group_layout,
            surface_format,
        );

        let gizmos = gizmos::Gizmos::new(&device, &camera_bind_group_layout, surface_format);
        let backend = adapter.get_info().backend;

        Ok(Self {
            instance,
            surface: Some(surface),
            device,
            queue,
            config,
            pipeline,
            camera_buffer,
            light_buffer,
            camera_bind_group,
            region_meshes: HashMap::new(),
            depth_texture,
            depth_view,
            shadow_texture,
            shadow_view,
            shadow_sampler,
            light_mvp_buffer,
            shadow_mvp_bind_group,
            shadow_map_bind_group,
            shadow_pipeline,

            colored_line_pipeline,
            show_chunk_boundaries: false,
            chunk_lines_buffer: None,
            chunk_lines_index_buffer: None,
            chunk_lines_index_count: 0,
            last_boundary_chunk: None,
            focus_block_buffer: None,
            focus_block_index_buffer: None,
            focus_block_index_count: 0,
            last_focus_block: None,
            sun_direction: DEFAULT_SUN_DIRECTION,
            fog_near,
            fog_far,
            block_world_size: 1.0,
            shadow_half_size,
            shadow_bias,
            shadow_map_size,
            shadow_max_distance: 500.0,
            shadow_map_bind_group_layout,
            world_height_blocks: 128,
            diagnostics: RenderDiagnostics::default(),

            gizmos,

            frame_draw_calls: 0,
            frame_triangles: 0,
            backend,
        })
    }

    /// 窗口大小变化时调用。
    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
            let (depth_texture, depth_view) =
                Self::create_depth_texture(&self.device, &self.config);
            self.depth_texture = depth_texture;
            self.depth_view = depth_view;
        }
    }

    /// 返回 surface 引用。
    pub fn surface(&self) -> Option<&wgpu::Surface<'static>> {
        self.surface.as_ref()
    }

    /// Android suspended 时释放 surface。
    pub fn suspend_surface(&mut self) {
        self.surface = None;
    }

    /// Android resumed 时重新创建 surface。
    pub fn recreate_surface(&mut self, window: std::sync::Arc<winit::window::Window>) {
        match self.instance.create_surface(window) {
            Ok(surface) => {
                surface.configure(&self.device, &self.config);
                self.surface = Some(surface);
            }
            Err(err) => {
                log::error!("重新创建 surface 失败: {:?}", err);
            }
        }
    }

    /// 取走本帧渲染统计并清零。
    pub fn take_frame_stats(&mut self) -> (usize, usize) {
        let dc = self.frame_draw_calls;
        let tr = self.frame_triangles;
        self.frame_draw_calls = 0;
        self.frame_triangles = 0;
        (dc, tr)
    }

    /// 返回当前 GPU 后端（Dx12 / Vulkan / Metal 等）。
    pub fn backend(&self) -> wgpu::Backend {
        self.backend
    }

    /// 渲染世界（shadow pass + main pass）到给定的 encoder 和 output view。
    /// 由调用方负责创建 encoder、submit 和 present。
    pub fn render_world(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        output_view: &wgpu::TextureView,
    ) {
        self.frame_draw_calls = 0;
        self.frame_triangles = 0;

        // 更新 light MVP（shadow map 也会使用）
        // camera.position 已由 vw-app 转换为世界坐标
        let light_mvp = self.build_light_view_proj(camera.position);
        self.queue.write_buffer(
            &self.light_mvp_buffer,
            0,
            bytemuck::cast_slice(&[light_mvp]),
        );

        // 更新 camera uniform
        let vp = self.build_view_proj_matrix(camera);
        let (view, proj) = self.build_view_and_proj(camera);
        let camera_uniform = CameraUniform {
            view_proj: vp,
            position: camera.position,
            block_scale: self.block_world_size,
            screen_size: [self.config.width as f32, self.config.height as f32],
            _pad: [0.0; 2],
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
        };
        self.queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[camera_uniform]),
        );

        // 更新 light uniform（日夜循环 + 雾）
        let sun_y = -self.sun_direction[1];
        let intensity = sun_y.clamp(0.05, 1.0);
        let debug_mode = if self.diagnostics.simple_fragment { 1u32 } else { 0u32 };
        let light = LightUniform::new(
            self.sun_direction,
            [intensity, intensity * 0.92, intensity * 0.75],
            self.fog_near,
            self.fog_far,
            self.shadow_bias,
            debug_mode,
        );
        self.queue
            .write_buffer(&self.light_buffer, 0, bytemuck::cast_slice(&[light]));

        // 1. Shadow pass（只渲染阴影范围内的 chunk，统计在 shadow_pass 内部累加）
        if self.diagnostics.enable_shadow_pass {
            self.shadow_pass(encoder, camera, light_mvp, self.shadow_max_distance);
        }

        // 2. Main pass
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chunk_render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: SKY_COLOR[0] as f64,
                            g: SKY_COLOR[1] as f64,
                            b: SKY_COLOR[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            render_pass.set_pipeline(&self.pipeline);
            render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
            render_pass.set_bind_group(1, &self.shadow_map_bind_group, &[]);

            let max_regions = self.diagnostics.max_draw_chunks.unwrap_or(usize::MAX);
            let frustum = frustum::Frustum::from_vp(vp);
            let cam_pos = glam::Vec3::from(camera.position);
            let fog_far_sq = self.fog_far * self.fog_far;

            // 收集可见 region 并按距离排序（从近到远），减少 overdraw
            let mut visible: Vec<(&GpuRegionMesh, f32)> = Vec::new();
            for mesh in self.region_meshes.values().take(max_regions) {
                let center = glam::Vec3::new(
                    (mesh.aabb.min[0] + mesh.aabb.max[0]) * 0.5,
                    (mesh.aabb.min[1] + mesh.aabb.max[1]) * 0.5,
                    (mesh.aabb.min[2] + mesh.aabb.max[2]) * 0.5,
                );
                if (cam_pos - center).length_squared() > fog_far_sq {
                    continue;
                }
                if !frustum.contains_aabb(&mesh.aabb) {
                    continue;
                }
                let dist_sq = (cam_pos - center).length_squared();
                visible.push((mesh, dist_sq));
            }
            visible.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());

            for (mesh, _) in visible {
                render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                render_pass
                    .set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                self.frame_draw_calls += 1;
                self.frame_triangles += mesh.index_count as usize / 3;
            }

            self.line_pass(&mut render_pass, camera);
            // line_pass 的 draw 调用也计入统计（在 line_pass 内部累加）

            if self.gizmos.show() || self.show_chunk_boundaries {
                self.gizmos
                    .render_always(&mut render_pass, &self.queue, &self.camera_bind_group);
            }
            self.gizmos.clear();
        }
    }

    /// 渲染一帧（不含 egui overlay）。
    pub fn render_frame(&mut self, camera: &Camera) {
        let surface = match &self.surface {
            Some(s) => s,
            None => return,
        };
        let output = match surface.get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                surface.configure(&self.device, &self.config);
                return;
            }
            Err(e) => {
                log::error!("Surface 错误: {:?}", e);
                return;
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_encoder"),
            });

        self.render_world(&mut encoder, camera, &view);

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
    }

    /// 返回 surface 纹理格式（供 egui 等上层集成使用）。
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// 返回 device 引用（供外部集成使用）。
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// 返回 queue 引用（供外部集成使用）。
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// 返回 surface config（供 egui 等外部集成使用）。
    pub fn config(&self) -> &wgpu::SurfaceConfiguration {
        &self.config
    }

    fn create_depth_texture(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let size = wgpu::Extent3d {
            width: config.width.max(1),
            height: config.height.max(1),
            depth_or_array_layers: 1,
        };
        let desc = wgpu::TextureDescriptor {
            label: Some("depth_texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let texture = device.create_texture(&desc);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    /// 设置太阳方向（用于日夜循环和阴影）。
    pub fn set_sun_direction(&mut self, dir: [f32; 3]) {
        self.sun_direction = dir;
    }

    pub fn set_fog_distance(&mut self, near: f32, far: f32) {
        self.fog_near = near;
        self.fog_far = far;
    }

    pub fn set_block_world_size(&mut self, size: f32) {
        if (self.block_world_size - size).abs() > f32::EPSILON {
            self.block_world_size = size;
            // scale 变化后，线框缓冲需要重建
            self.chunk_lines_buffer = None;
            self.chunk_lines_index_buffer = None;
            self.focus_block_buffer = None;
            self.focus_block_index_buffer = None;
        }
    }

    pub fn set_shadow_half_size(&mut self, size: f32) {
        self.shadow_half_size = size;
    }

    pub fn set_shadow_bias(&mut self, bias: f32) {
        self.shadow_bias = bias;
    }

    pub fn set_shadow_max_distance(&mut self, distance: f32) {
        self.shadow_max_distance = distance;
    }

    /// 修改 shadow map 分辨率（如 512/1024/2048/4096）。
    /// 变化时会重建 shadow texture、view、sampler 和 bind group。
    pub fn set_shadow_map_size(&mut self, size: u32) {
        if self.shadow_map_size == size {
            return;
        }
        self.shadow_map_size = size;
        let (shadow_texture, shadow_view, shadow_sampler) =
            shadow_renderer::create_shadow_resources(&self.device, size);
        self.shadow_texture = shadow_texture;
        self.shadow_view = shadow_view;
        self.shadow_sampler = shadow_sampler;
        self.shadow_map_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_map_bind_group"),
            layout: &self.shadow_map_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.light_mvp_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
            ],
        });
    }

    /// 设置世界高度（用于 chunk 边界线贯通高度）。
    pub fn set_world_height_blocks(&mut self, height: i32) {
        if self.world_height_blocks != height {
            self.world_height_blocks = height;
            self.chunk_lines_buffer = None;
            self.chunk_lines_index_buffer = None;
        }
    }

    pub fn gizmos(&self) -> &gizmos::Gizmos {
        &self.gizmos
    }

    pub fn gizmos_mut(&mut self) -> &mut gizmos::Gizmos {
        &mut self.gizmos
    }

    /// 当前已上传的 region mesh 数量。
    pub fn region_mesh_count(&self) -> usize {
        self.region_meshes.len()
    }

    fn build_view_proj_matrix(&self, camera: &Camera) -> [[f32; 4]; 4] {
        let (view, proj) = self.build_view_and_proj(camera);
        (proj * view).to_cols_array_2d()
    }

    fn build_view_and_proj(&self, camera: &Camera) -> (glam::Mat4, glam::Mat4) {
        use glam::{Mat4, Vec3};

        let eye = Vec3::from_array(camera.position);
        let target = eye + Vec3::from_array(camera.forward);
        let up = Vec3::from_array(camera.up);

        let view = Mat4::look_at_rh(eye, target, up);
        let proj = Mat4::perspective_rh(
            camera.fov,
            self.config.width as f32 / self.config.height.max(1) as f32,
            camera.near,
            camera.far,
        );

        (view, proj)
    }
}
