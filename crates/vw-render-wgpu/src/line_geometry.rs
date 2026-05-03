//! 线框几何生成 — 填充式粗线段、线框立方体、chunk 边界线。

/// 线框顶点。
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

/// 线框渲染管线的 WGSL shader。
pub const COLORED_LINE_SHADER_WGSL: &str = r#"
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
"#;

/// 把一条线段扩展成有正方形截面的 3D 长方体（填充）。
/// 返回 36 个顶点 = 12 个三角形 = 6 个面，用 TriangleList 绘制。
const LINE_THICKNESS: f32 = 0.05;

pub fn thick_line_segment(a: [f32; 3], b: [f32; 3], color: [f32; 3]) -> Vec<LineVertex> {
    let thickness = LINE_THICKNESS;
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 0.0001 {
        return Vec::new();
    }
    let dir = [dx / len, dy / len, dz / len];
    let up = if dir[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let ux = up[1] * dir[2] - up[2] * dir[1];
    let uy = up[2] * dir[0] - up[0] * dir[2];
    let uz = up[0] * dir[1] - up[1] * dir[0];
    let u_len = (ux * ux + uy * uy + uz * uz).sqrt();
    let u = [ux / u_len, uy / u_len, uz / u_len];
    let vx = dir[1] * u[2] - dir[2] * u[1];
    let vy = dir[2] * u[0] - dir[0] * u[2];
    let vz = dir[0] * u[1] - dir[1] * u[0];
    let v = [vx, vy, vz];

    let h = thickness * 0.5;
    let corners: [[f32; 3]; 8] = [
        [
            a[0] + u[0] * h + v[0] * h,
            a[1] + u[1] * h + v[1] * h,
            a[2] + u[2] * h + v[2] * h,
        ],
        [
            a[0] - u[0] * h + v[0] * h,
            a[1] - u[1] * h + v[1] * h,
            a[2] - u[2] * h + v[2] * h,
        ],
        [
            a[0] - u[0] * h - v[0] * h,
            a[1] - u[1] * h - v[1] * h,
            a[2] - u[2] * h - v[2] * h,
        ],
        [
            a[0] + u[0] * h - v[0] * h,
            a[1] + u[1] * h - v[1] * h,
            a[2] + u[2] * h - v[2] * h,
        ],
        [
            b[0] + u[0] * h + v[0] * h,
            b[1] + u[1] * h + v[1] * h,
            b[2] + u[2] * h + v[2] * h,
        ],
        [
            b[0] - u[0] * h + v[0] * h,
            b[1] - u[1] * h + v[1] * h,
            b[2] - u[2] * h + v[2] * h,
        ],
        [
            b[0] - u[0] * h - v[0] * h,
            b[1] - u[1] * h - v[1] * h,
            b[2] - u[2] * h - v[2] * h,
        ],
        [
            b[0] + u[0] * h - v[0] * h,
            b[1] + u[1] * h - v[1] * h,
            b[2] + u[2] * h - v[2] * h,
        ],
    ];
    let faces: [[usize; 4]; 6] = [
        [0, 1, 2, 3], // a 端 cap
        [4, 7, 6, 5], // b 端 cap
        [0, 4, 5, 1], // 侧面 1
        [1, 5, 6, 2], // 侧面 2
        [2, 6, 7, 3], // 侧面 3
        [3, 7, 4, 0], // 侧面 4
    ];
    let mut vertices = Vec::with_capacity(36);
    for f in &faces {
        vertices.push(LineVertex {
            position: corners[f[0]],
            color,
        });
        vertices.push(LineVertex {
            position: corners[f[1]],
            color,
        });
        vertices.push(LineVertex {
            position: corners[f[2]],
            color,
        });
        vertices.push(LineVertex {
            position: corners[f[0]],
            color,
        });
        vertices.push(LineVertex {
            position: corners[f[2]],
            color,
        });
        vertices.push(LineVertex {
            position: corners[f[3]],
            color,
        });
    }
    vertices
}

/// 生成填充式粗线框立方体（所有边都是填充长方体管）。
pub fn thick_wireframe_cube(origin: [f32; 3], size: f32, color: [f32; 3]) -> Vec<LineVertex> {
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
/// `size` 为缩放后的 chunk 总尺寸，网格按 `CHUNK_SIZE` 等分。
pub fn chunk_side_grid_lines(origin: [f32; 3], size: f32, color: [f32; 3]) -> Vec<LineVertex> {
    let [ox, oy, oz] = origin;
    let s = size;
    let n = vw_core::CHUNK_SIZE;
    let step = s / n as f32;
    let mut lines: Vec<([f32; 3], [f32; 3])> = Vec::new();

    for i in 0..=n {
        let t = i as f32 * step;
        lines.push(([ox, oy + t, oz], [ox, oy + t, oz + s]));
        lines.push(([ox, oy, oz + t], [ox, oy + s, oz + t]));
    }
    for i in 0..=n {
        let t = i as f32 * step;
        lines.push(([ox + s, oy + t, oz], [ox + s, oy + t, oz + s]));
        lines.push(([ox + s, oy, oz + t], [ox + s, oy + s, oz + t]));
    }
    for i in 0..=n {
        let t = i as f32 * step;
        lines.push(([ox + t, oy, oz], [ox + t, oy + s, oz]));
        lines.push(([ox, oy + t, oz], [ox + s, oy + t, oz]));
    }
    for i in 0..=n {
        let t = i as f32 * step;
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
pub fn chunk_axis_lines(origin: [f32; 3], size: f32) -> Vec<LineVertex> {
    let [ox, oy, oz] = origin;
    let s = size;
    let cx = ox + s * 0.5;
    let cz = oz + s * 0.5;
    let mut vertices = Vec::with_capacity(4 * 36);
    vertices.extend(thick_line_segment(
        [ox, oy, cz],
        [ox, oy + s, cz],
        [0.2, 0.5, 1.0],
    ));
    vertices.extend(thick_line_segment(
        [ox + s, oy, cz],
        [ox + s, oy + s, cz],
        [0.2, 0.5, 1.0],
    ));
    vertices.extend(thick_line_segment(
        [cx, oy, oz],
        [cx, oy + s, oz],
        [1.0, 0.2, 0.2],
    ));
    vertices.extend(thick_line_segment(
        [cx, oy, oz + s],
        [cx, oy + s, oz + s],
        [1.0, 0.2, 0.2],
    ));
    vertices
}
