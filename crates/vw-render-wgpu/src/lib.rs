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
use vw_core::CHUNK_SIZE;
use vw_render_api::{Camera, MeshData, Transform};
use wgpu::util::DeviceExt;
use winit::window::Window;

/// Chunk mesh 在 GPU 侧的句柄。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkHandle(pub u64);

/// wgpu 渲染器。
pub struct WgpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    #[allow(dead_code)]
    light_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    chunk_meshes: HashMap<ChunkHandle, GpuChunkMesh>,
    next_handle: u64,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,

    // Shadow map
    #[allow(dead_code)]
    shadow_texture: wgpu::Texture,
    shadow_view: wgpu::TextureView,
    #[allow(dead_code)]
    shadow_sampler: wgpu::Sampler,
    light_mvp_buffer: wgpu::Buffer,
    shadow_mvp_bind_group: wgpu::BindGroup,
    shadow_map_bind_group: wgpu::BindGroup,
    shadow_pipeline: wgpu::RenderPipeline,

    // Colored line pipeline (chunk boundary + grid + axis + focus block)
    colored_line_pipeline: wgpu::RenderPipeline,
    show_chunk_boundaries: bool,
    // Chunk boundary (outline + side grid + axis)
    chunk_lines_buffer: Option<wgpu::Buffer>,
    chunk_lines_vertex_count: u32,
    last_boundary_chunk: Option<(i32, i32, i32)>,
    // Focus block wireframe
    focus_block_buffer: Option<wgpu::Buffer>,
    focus_block_vertex_count: u32,
    last_focus_block: Option<[i32; 3]>,
    // Day/night cycle
    sun_direction: [f32; 3],
    fog_near: f32,
    fog_far: f32,
}

struct GpuChunkMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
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
    _pad: f32,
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
    _pad1: [f32; 2],
}

impl LightUniform {
    const FOG_COLOR: [f32; 3] = [0.53, 0.81, 0.92];

    fn new(direction: [f32; 3], color: [f32; 3], fog_near: f32, fog_far: f32) -> Self {
        Self {
            direction: [direction[0], direction[1], direction[2], 0.0],
            color: [color[0], color[1], color[2], 1.0],
            fog_color: Self::FOG_COLOR,
            _pad0: 0.0,
            fog_near,
            fog_far,
            _pad1: [0.0, 0.0],
        }
    }
}

const MAIN_SHADER_WGSL: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    _pad: f32,
};
@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct LightUniform {
    direction: vec4<f32>,
    color: vec4<f32>,
    fog_color: vec3<f32>,
    _pad0: f32,
    fog_near: f32,
    fog_far: f32,
    _pad1: vec2<f32>,
};
@group(0) @binding(1)
var<uniform> light: LightUniform;

@group(1) @binding(0)
var<uniform> light_mvp: mat4x4<f32>;

@group(1) @binding(1)
var shadow_map: texture_depth_2d;

@group(1) @binding(2)
var shadow_sampler: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) block_id: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) @interpolate(flat) block_id: u32,
    @location(2) light_position: vec3<f32>,
    @location(3) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let world_pos = in.position;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_normal = in.normal;
    out.block_id = in.block_id;
    out.world_pos = world_pos;
    let lp = light_mvp * vec4<f32>(world_pos, 1.0);
    out.light_position = lp.xyz / lp.w;
    return out;
}

fn hash_seed(x: i32, y: i32, z: i32) -> u32 {
    var h = u32(x) * 374761393u + u32(y) * 668265263u + u32(z) * 1277312951u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    h = h ^ (h >> 16u);
    return h;
}

fn block_color(block_id: u32, world_pos: vec3<f32>, world_normal: vec3<f32>) -> vec3<f32> {
    let block_coord = floor(world_pos - 0.5 * world_normal);
    let bx = i32(block_coord.x);
    let by = i32(block_coord.y);
    let bz = i32(block_coord.z);
    let h = hash_seed(bx, by, bz);
    switch(block_id) {
        case 3u: {
            let colors = array<vec3<f32>, 3>(
                vec3<f32>(0.545098, 0.270588, 0.074510), // #8B4513
                vec3<f32>(0.627451, 0.321569, 0.176471), // #A0522D
                vec3<f32>(0.435294, 0.227451, 0.070588)  // #6F3A12
            );
            return colors[h % 3u];
        }
        case 4u: {
            let colors = array<vec3<f32>, 3>(
                vec3<f32>(0.622549, 0.686275, 0.691176), // #7F8C8D * 1.25
                vec3<f32>(0.421569, 0.495098, 0.563725), // #566573 * 1.25
                vec3<f32>(0.529412, 0.598039, 0.602941)  // #6C7A7B * 1.25
            );
            return colors[h % 3u];
        }
        case 9u: {
            let colors = array<vec3<f32>, 3>(
                vec3<f32>(0.180392, 0.800000, 0.443137), // #2ECC71
                vec3<f32>(0.152941, 0.682353, 0.376471), // #27AE60
                vec3<f32>(0.117647, 0.517647, 0.286275)  // #1E8449
            );
            return colors[h % 3u];
        }
        case 13u: {
            let colors = array<vec3<f32>, 4>(
                vec3<f32>(0.200000, 0.200000, 0.200000), // #333333
                vec3<f32>(0.133333, 0.133333, 0.133333), // #222222
                vec3<f32>(0.266667, 0.266667, 0.266667), // #444444
                vec3<f32>(0.164706, 0.164706, 0.164706)  // #2a2a2a
            );
            return colors[h % 4u];
        }
        default: {
            return vec3<f32>(0.470588, 0.701961, 0.309804);
        }
    }
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let base_color = block_color(in.block_id, in.world_pos, in.world_normal);

    // Shadow map lookup
    let coord = in.light_position;
    let uv = coord.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);
    let depth = coord.z;
    var shadow = 1.0;
    let sampled = textureSample(shadow_map, shadow_sampler, uv);
    let bias = 0.005;
    if (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0 && depth <= 1.0) {
        if (sampled < depth - bias) {
            shadow = 0.0;
        }
    }

    let ambient = 0.3;
    let diffuse = max(dot(in.world_normal, -light.direction.xyz), 0.0);
    let lit = base_color * (ambient + diffuse * light.color.xyz * shadow);

    // Fog
    let dist = length(in.world_pos - camera.position);
    let fog_factor = smoothstep(light.fog_near, light.fog_far, dist);
    let final_color = mix(lit, light.fog_color, fog_factor);

    return vec4<f32>(final_color, 1.0);
}
"#;

const SHADOW_SHADER_WGSL: &str = r#"
@group(0) @binding(0)
var<uniform> light_mvp: mat4x4<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) block_id: u32,
};

@vertex
fn vs_main(in: VertexInput) -> @builtin(position) vec4<f32> {
    return light_mvp * vec4<f32>(in.position, 1.0);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct LineVertex {
    position: [f32; 3],
    color: [f32; 3],
}

/// 把一条线段扩展成有正方形截面的 3D 长方体（填充）。
/// 返回 36 个顶点 = 12 个三角形 = 6 个面，用 TriangleList 绘制。
const LINE_THICKNESS: f32 = 0.05;

fn thick_line_segment(a: [f32; 3], b: [f32; 3], color: [f32; 3]) -> Vec<LineVertex> {
    let thickness = LINE_THICKNESS;
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 0.0001 {
        return Vec::new();
    }
    // 线段方向（归一化）
    let dir = [dx / len, dy / len, dz / len];
    // 找一个与 dir 不平行的向量作为 up
    let up = if dir[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    // u: 垂直于 dir 的一个水平方向
    let ux = up[1] * dir[2] - up[2] * dir[1];
    let uy = up[2] * dir[0] - up[0] * dir[2];
    let uz = up[0] * dir[1] - up[1] * dir[0];
    let u_len = (ux * ux + uy * uy + uz * uz).sqrt();
    let u = [ux / u_len, uy / u_len, uz / u_len];
    // v: 同时垂直于 dir 和 u
    let vx = dir[1] * u[2] - dir[2] * u[1];
    let vy = dir[2] * u[0] - dir[0] * u[2];
    let vz = dir[0] * u[1] - dir[1] * u[0];
    let v = [vx, vy, vz];

    let h = thickness * 0.5;
    // 8 个角点：a 端 4 个 + b 端 4 个
    let corners: [[f32; 3]; 8] = [
        [a[0] + u[0] * h + v[0] * h, a[1] + u[1] * h + v[1] * h, a[2] + u[2] * h + v[2] * h],
        [a[0] - u[0] * h + v[0] * h, a[1] - u[1] * h + v[1] * h, a[2] - u[2] * h + v[2] * h],
        [a[0] - u[0] * h - v[0] * h, a[1] - u[1] * h - v[1] * h, a[2] - u[2] * h - v[2] * h],
        [a[0] + u[0] * h - v[0] * h, a[1] + u[1] * h - v[1] * h, a[2] + u[2] * h - v[2] * h],
        [b[0] + u[0] * h + v[0] * h, b[1] + u[1] * h + v[1] * h, b[2] + u[2] * h + v[2] * h],
        [b[0] - u[0] * h + v[0] * h, b[1] - u[1] * h + v[1] * h, b[2] - u[2] * h + v[2] * h],
        [b[0] - u[0] * h - v[0] * h, b[1] - u[1] * h - v[1] * h, b[2] - u[2] * h - v[2] * h],
        [b[0] + u[0] * h - v[0] * h, b[1] + u[1] * h - v[1] * h, b[2] + u[2] * h - v[2] * h],
    ];
    // 6 个面，每个面 2 个三角形（CCW）
    let faces: [[usize; 4]; 6] = [
        [0, 1, 2, 3], // a 端 cap
        [4, 7, 6, 5], // b 端 cap（注意顺序保持 CCW）
        [0, 4, 5, 1], // 侧面 1
        [1, 5, 6, 2], // 侧面 2
        [2, 6, 7, 3], // 侧面 3
        [3, 7, 4, 0], // 侧面 4
    ];
    let mut vertices = Vec::with_capacity(36);
    for f in &faces {
        // tri 1: f[0], f[1], f[2]
        vertices.push(LineVertex { position: corners[f[0]], color });
        vertices.push(LineVertex { position: corners[f[1]], color });
        vertices.push(LineVertex { position: corners[f[2]], color });
        // tri 2: f[0], f[2], f[3]
        vertices.push(LineVertex { position: corners[f[0]], color });
        vertices.push(LineVertex { position: corners[f[2]], color });
        vertices.push(LineVertex { position: corners[f[3]], color });
    }
    vertices
}

/// 生成填充式粗线框立方体（所有边都是填充长方体管）。
fn thick_wireframe_cube(origin: [f32; 3], size: f32, color: [f32; 3]) -> Vec<LineVertex> {
    let [ox, oy, oz] = origin;
    let s = size;
    let edges: [([f32; 3], [f32; 3]); 12] = [
        ([ox, oy, oz], [ox + s, oy, oz]),
        ([ox + s, oy, oz], [ox + s, oy, oz + s]),
        ([ox + s, oy, oz + s], [ox, oy, oz + s]),
        ([ox, oy, oz + s], [ox, oy, oz]),
        ([ox, oy + s, oz], [ox + s, oy + s, oz]),
        ([ox + s, oy + s, oz], [ox + s, oy + s, oz + s]),
        ([ox + s, oy + s, oz + s], [ox, oy + s, oz + s]),
        ([ox, oy + s, oz + s], [ox, oy + s, oz]),
        ([ox, oy, oz], [ox, oy + s, oz]),
        ([ox + s, oy, oz], [ox + s, oy + s, oz]),
        ([ox + s, oy, oz + s], [ox + s, oy + s, oz + s]),
        ([ox, oy, oz + s], [ox, oy + s, oz + s]),
    ];
    let mut vertices = Vec::with_capacity(12 * 36);
    for (a, b) in &edges {
        vertices.extend(thick_line_segment(*a, *b, color));
    }
    vertices
}

/// 生成 chunk 四个侧面的方块网格线（仅侧面，填充粗线）。
fn chunk_side_grid_lines(origin: [f32; 3], size: f32, color: [f32; 3]) -> Vec<LineVertex> {
    let [ox, oy, oz] = origin;
    let s = size;
    let n = CHUNK_SIZE;
    let mut lines: Vec<([f32; 3], [f32; 3])> = Vec::new();

    // 西侧面 (x = ox)
    for i in 0..=n {
        let t = i as f32;
        lines.push(([ox, oy + t, oz], [ox, oy + t, oz + s]));
        lines.push(([ox, oy, oz + t], [ox, oy + s, oz + t]));
    }
    // 东侧面 (x = ox + s)
    for i in 0..=n {
        let t = i as f32;
        lines.push(([ox + s, oy + t, oz], [ox + s, oy + t, oz + s]));
        lines.push(([ox + s, oy, oz + t], [ox + s, oy + s, oz + t]));
    }
    // 南侧面 (z = oz)
    for i in 0..=n {
        let t = i as f32;
        lines.push(([ox + t, oy, oz], [ox + t, oy + s, oz]));
        lines.push(([ox, oy + t, oz], [ox + s, oy + t, oz]));
    }
    // 北侧面 (z = oz + s)
    for i in 0..=n {
        let t = i as f32;
        lines.push(([ox + t, oy, oz + s], [ox + t, oy + s, oz + s]));
        lines.push(([ox, oy + t, oz + s], [ox + s, oy + t, oz + s]));
    }

    let mut vertices = Vec::with_capacity(lines.len() * 36);
    for (a, b) in &lines {
        vertices.extend(thick_line_segment(*a, *b, color));
    }
    vertices
}

/// 生成 chunk 四个侧面居中的竖线：东西侧面蓝线，南北侧面红线（填充粗线）。
fn chunk_axis_lines(origin: [f32; 3], size: f32) -> Vec<LineVertex> {
    let [ox, oy, oz] = origin;
    let s = size;
    let cx = ox + s * 0.5;
    let cz = oz + s * 0.5;
    let mut vertices = Vec::with_capacity(4 * 36);
    // 西侧面 (x=ox) 居中竖线 — 蓝色
    vertices.extend(thick_line_segment([ox, oy, cz], [ox, oy + s, cz], [0.2, 0.5, 1.0]));
    // 东侧面 (x=ox+s) 居中竖线 — 蓝色
    vertices.extend(thick_line_segment([ox + s, oy, cz], [ox + s, oy + s, cz], [0.2, 0.5, 1.0]));
    // 南侧面 (z=oz) 居中竖线 — 红色
    vertices.extend(thick_line_segment([cx, oy, oz], [cx, oy + s, oz], [1.0, 0.2, 0.2]));
    // 北侧面 (z=oz+s) 居中竖线 — 红色
    vertices.extend(thick_line_segment([cx, oy, oz + s], [cx, oy + s, oz + s], [1.0, 0.2, 0.2]));
    vertices
}

fn colored_line_shader_wgsl() -> &'static str {
    r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    _pad: f32,
};
@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct LightUniform {
    direction: vec4<f32>,
    color: vec4<f32>,
    fog_color: vec3<f32>,
    _pad0: f32,
    fog_near: f32,
    fog_far: f32,
    _pad1: vec2<f32>,
};
@group(0) @binding(1)
var<uniform> light: LightUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(in.position, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#
}

impl WgpuRenderer {
    /// 异步初始化 wgpu。在同步上下文中可用 `pollster::block_on` 调用。
    pub async fn new(window: std::sync::Arc<Window>, fog_near: f32, fog_far: f32) -> Self {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let size = window.inner_size();
        let surface = instance.create_surface(window).unwrap();

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .expect("Failed to find suitable GPU adapter");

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
            .expect("Failed to create wgpu device");

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| f.is_srgb())
            .copied()
            .unwrap_or(surface_caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        // Camera & Light uniform buffers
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

        // Shadow map (2048x2048 depth texture)
        let shadow_extent = wgpu::Extent3d {
            width: 2048,
            height: 2048,
            depth_or_array_layers: 1,
        };
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow_texture"),
            size: shadow_extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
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

        let light_mvp_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light_mvp_uniform"),
            size: std::mem::size_of::<[[f32; 4]; 4]>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Shadow MVP bind group (used by shadow pass, no texture)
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

        // Shadow map bind group (used by main pass fragment shader)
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

        // Shadow pipeline (depth-only)
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow_pipeline_layout"),
                bind_group_layouts: &[&shadow_mvp_bind_group_layout],
                push_constant_ranges: &[],
            });

        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(SHADOW_SHADER_WGSL)),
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
                buffers: &[vertex_buffer_layout.clone()],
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

        // Main pipeline
        let main_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("main_pipeline_layout"),
                bind_group_layouts: &[&camera_bind_group_layout, &shadow_map_bind_group_layout],
                push_constant_ranges: &[],
            });

        let main_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("main_shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(MAIN_SHADER_WGSL)),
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

        let light = LightUniform::new([0.3, -0.8, 0.5], [1.0, 1.0, 1.0], fog_near, fog_far);
        queue.write_buffer(&light_buffer, 0, bytemuck::cast_slice(&[light]));

        let (depth_texture, depth_view) = Self::create_depth_texture(&device, &config);
        let colored_line_pipeline = Self::create_colored_line_pipeline(&device, &camera_bind_group_layout, surface_format);

        Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            camera_buffer,
            light_buffer,
            camera_bind_group,
            chunk_meshes: HashMap::new(),
            next_handle: 1,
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
            chunk_lines_vertex_count: 0,
            last_boundary_chunk: None,
            focus_block_buffer: None,
            focus_block_vertex_count: 0,
            last_focus_block: None,
            sun_direction: [0.3, -0.8, 0.5],
            fog_near,
            fog_far,
        }
    }

    /// 窗口大小变化时调用。
    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.surface.configure(&self.device, &self.config);
            let (depth_texture, depth_view) = Self::create_depth_texture(&self.device, &self.config);
            self.depth_texture = depth_texture;
            self.depth_view = depth_view;
        }
    }

    /// 上传 chunk mesh 到 GPU，返回句柄。
    /// 顶点会根据 `transform.position` 偏移到世界空间。
    pub fn upload_chunk_mesh(&mut self, mesh: &MeshData, transform: &Transform) -> ChunkHandle {
        let handle = ChunkHandle(self.next_handle);
        self.next_handle += 1;

        // Offset vertices to world space
        let gpu_vertices: Vec<GpuVertex> = mesh
            .vertices
            .iter()
            .map(|v| {
                let mut gv: GpuVertex = (*v).into();
                gv.position[0] += transform.position[0];
                gv.position[1] += transform.position[1];
                gv.position[2] += transform.position[2];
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

        self.chunk_meshes.insert(
            handle,
            GpuChunkMesh {
                vertex_buffer,
                index_buffer,
                index_count: mesh.indices.len() as u32,
            },
        );

        handle
    }

    /// 移除 chunk mesh，释放 GPU 资源。
    pub fn remove_chunk_mesh(&mut self, handle: ChunkHandle) {
        self.chunk_meshes.remove(&handle);
    }

    /// 清空所有 chunk mesh，释放 GPU 资源。
    pub fn clear_chunk_meshes(&mut self) {
        self.chunk_meshes.clear();
        self.next_handle = 1;
    }

    /// 返回 surface 引用。
    pub fn surface(&self) -> &wgpu::Surface<'static> {
        &self.surface
    }

    /// 渲染世界（shadow pass + main pass）到给定的 encoder 和 output view。
    /// 由调用方负责创建 encoder、submit 和 present。
    pub fn render_world(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        output_view: &wgpu::TextureView,
    ) {
        // Update light MVP (shadow map uses it too)
        let light_mvp = self.build_light_view_proj();
        self.queue
            .write_buffer(&self.light_mvp_buffer, 0, bytemuck::cast_slice(&[light_mvp]));

        // Update camera uniform
        let vp = self.build_view_proj_matrix(camera);
        let camera_uniform = CameraUniform {
            view_proj: vp,
            position: camera.position,
            _pad: 0.0,
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[camera_uniform]));

        // Update light uniform (day/night cycle + fog)
        let sun_y = -self.sun_direction[1];
        let intensity = sun_y.clamp(0.05, 1.0);
        let light = LightUniform::new(
            self.sun_direction,
            [intensity, intensity * 0.92, intensity * 0.75],
            self.fog_near,
            self.fog_far,
        );
        self.queue
            .write_buffer(&self.light_buffer, 0, bytemuck::cast_slice(&[light]));

        // 1. Shadow pass
        {
            let mut shadow_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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

            shadow_pass.set_pipeline(&self.shadow_pipeline);
            shadow_pass.set_bind_group(0, &self.shadow_mvp_bind_group, &[]);

            for mesh in self.chunk_meshes.values() {
                shadow_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                shadow_pass
                    .set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                shadow_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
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
                            r: 0.53,
                            g: 0.81,
                            b: 0.92,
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

            for mesh in self.chunk_meshes.values() {
                render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                render_pass
                    .set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                render_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }

            // Chunk boundary: thick filled outline + side grid + axis lines
            if self.show_chunk_boundaries {
                let s = CHUNK_SIZE as f32;
                let cx = (camera.position[0] / s).floor() as i32;
                let cy = (camera.position[1] / s).floor() as i32;
                let cz = (camera.position[2] / s).floor() as i32;
                if self.last_boundary_chunk != Some((cx, cy, cz)) || self.chunk_lines_buffer.is_none() {
                    let ox = cx as f32 * s;
                    let oy = cy as f32 * s;
                    let oz = cz as f32 * s;
                    let mut vertices = Vec::new();
                    // 轮廓（黄色填充粗线）
                    vertices.extend(thick_wireframe_cube(
                        [ox, oy, oz], s, [1.0, 1.0, 0.2],
                    ));
                    // 侧面网格线（淡黄色填充粗线）
                    vertices.extend(chunk_side_grid_lines(
                        [ox, oy, oz], s, [0.85, 0.8, 0.25],
                    ));
                    // 坐标轴线（红蓝填充粗线）
                    vertices.extend(chunk_axis_lines([ox, oy, oz], s));
                    let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("chunk_lines_buffer"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    self.chunk_lines_buffer = Some(buffer);
                    self.chunk_lines_vertex_count = vertices.len() as u32;
                    self.last_boundary_chunk = Some((cx, cy, cz));
                }
                if let Some(ref buf) = self.chunk_lines_buffer {
                    render_pass.set_pipeline(&self.colored_line_pipeline);
                    render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                    render_pass.set_vertex_buffer(0, buf.slice(..));
                    render_pass.draw(0..self.chunk_lines_vertex_count, 0..1);
                }
            }

            // Focus block thick filled wireframe (white)
            if let Some(fb) = self.last_focus_block {
                if self.focus_block_buffer.is_none() {
                    let ox = fb[0] as f32;
                    let oy = fb[1] as f32;
                    let oz = fb[2] as f32;
                    let vertices = thick_wireframe_cube(
                        [ox, oy, oz], 1.0, [1.0, 1.0, 1.0],
                    );
                    let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("focus_block_buffer"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                    self.focus_block_buffer = Some(buffer);
                    self.focus_block_vertex_count = vertices.len() as u32;
                }
                if let Some(ref buf) = self.focus_block_buffer {
                    render_pass.set_pipeline(&self.colored_line_pipeline);
                    render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                    render_pass.set_vertex_buffer(0, buf.slice(..));
                    render_pass.draw(0..self.focus_block_vertex_count, 0..1);
                }
            }
        }
    }

    /// 渲染一帧（不含 egui overlay）。
    pub fn render_frame(&mut self, camera: &Camera) {
        let output = match self.surface.get_current_texture() {
            Ok(t) => t,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
            Err(e) => {
                log::error!("Surface error: {:?}", e);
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

    fn create_colored_line_pipeline(
        device: &wgpu::Device,
        camera_bind_group_layout: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("colored_line_shader"),
            source: wgpu::ShaderSource::Wgsl(colored_line_shader_wgsl().into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("colored_line_pipeline_layout"),
            bind_group_layouts: &[camera_bind_group_layout],
            push_constant_ranges: &[],
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("colored_line_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                        wgpu::VertexAttribute {
                            offset: 12,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x3,
                        },
                    ],
                }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        })
    }

    /// 切换区块边界线显示。
    pub fn set_show_chunk_boundaries(&mut self, show: bool) {
        self.show_chunk_boundaries = show;
    }

    /// 是否显示区块边界线。
    pub fn show_chunk_boundaries(&self) -> bool {
        self.show_chunk_boundaries
    }

    /// 设置焦点方块（DDA 射线命中），None 表示清除高亮。
    pub fn set_focus_block(&mut self, block: Option<[i32; 3]>) {
        if self.last_focus_block != block {
            self.last_focus_block = block;
            self.focus_block_buffer = None; // will be recreated on next render
        }
    }

    /// 设置太阳方向（用于日夜循环和阴影）。
    pub fn set_sun_direction(&mut self, dir: [f32; 3]) {
        self.sun_direction = dir;
    }

    pub fn set_fog_distance(&mut self, near: f32, far: f32) {
        self.fog_near = near;
        self.fog_far = far;
    }

    fn build_view_proj_matrix(&self, camera: &Camera) -> [[f32; 4]; 4] {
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

        (proj * view).to_cols_array_2d()
    }

    fn build_light_view_proj(&self) -> [[f32; 4]; 4] {
        use glam::{Mat4, Vec3};

        let light_dir = Vec3::from_array(self.sun_direction).normalize();
        let scene_center = Vec3::new(32.0, 64.0, 32.0);
        let eye = scene_center - light_dir * 200.0;
        let target = scene_center;
        let up = Vec3::Y;

        let view = Mat4::look_at_rh(eye, target, up);

        // Orthographic projection covering the whole world
        let half_size = 80.0;
        let near = 10.0;
        let far = 400.0;
        let proj = Mat4::orthographic_rh(
            -half_size,
            half_size,
            -half_size,
            half_size,
            near,
            far,
        );

        (proj * view).to_cols_array_2d()
    }
}
