//! 线框几何生成 — 屏幕空间固定粗细的 billboard 线段。
//!
//! 实现原理：每个线段由 4 个顶点组成一个 billboard 四边形，
//! 在 vertex shader 中根据两端点在屏幕空间的投影方向，
//! 沿垂直方向按固定像素宽度扩展，实现无论远近线宽一致。

/// 线框顶点。
///
/// 每个线段需要 4 个顶点（两个三角形），顶点在 shader 中
/// 根据 `neighbor` 和 `side` 扩展为屏幕空间固定宽度的四边形。
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    /// 当前端点世界坐标。
    pub position: [f32; 3],
    /// 线段另一端点世界坐标（用于在 shader 中计算屏幕空间方向）。
    pub neighbor: [f32; 3],
    /// 颜色。
    pub color: [f32; 3],
    /// 侧向偏移标志：-1.0 或 +1.0。
    pub side: f32,
}

/// 线框渲染管线的 WGSL shader。
pub const COLORED_LINE_SHADER_WGSL: &str = r#"
struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    block_scale: f32,
    screen_size: vec2<f32>,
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
    @location(1) neighbor: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) side: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let a = camera.view_proj * vec4<f32>(in.position, 1.0);
    let b = camera.view_proj * vec4<f32>(in.neighbor, 1.0);

    // 屏幕空间方向（NDC 空间）
    let a2 = a.xy / a.w;
    let b2 = b.xy / b.w;
    let dir = b2 - a2;
    let len = length(dir);

    var out: VertexOutput;
    if (len < 0.0001) {
        // 退化线段，不扩展
        out.clip_position = a;
        out.color = in.color;
        return out;
    }

    let ndc_dir = dir / len;
    let ndc_normal = vec2<f32>(-ndc_dir.y, ndc_dir.x);

    // 固定像素宽度（2.0 像素）
    let pixel_width = 2.0;
    // NDC 法向转到屏幕空间并归一化，确保各向同性
    let screen_normal = ndc_normal * camera.screen_size * 0.5;
    let screen_normal_len = length(screen_normal);
    var ndc_offset = vec2<f32>(0.0, 0.0);
    if (screen_normal_len > 0.0001) {
        let screen_normal_unit = screen_normal / screen_normal_len;
        let screen_offset = screen_normal_unit * pixel_width * 0.5 * in.side;
        ndc_offset = screen_offset / camera.screen_size * 2.0;
    }

    out.clip_position = vec4<f32>(a.xy + ndc_offset * a.w, a.z, a.w);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

/// 单条线段 —— 生成 4 个顶点（billboard 四边形）+ 6 个索引。
pub fn line_segment(a: [f32; 3], b: [f32; 3], color: [f32; 3]) -> (Vec<LineVertex>, Vec<u32>) {
    let vertices = vec![
        LineVertex {
            position: a,
            neighbor: b,
            color,
            side: -1.0,
        },
        LineVertex {
            position: a,
            neighbor: b,
            color,
            side: 1.0,
        },
        LineVertex {
            position: b,
            neighbor: a,
            color,
            side: -1.0,
        },
        LineVertex {
            position: b,
            neighbor: a,
            color,
            side: 1.0,
        },
    ];
    let indices = vec![0, 1, 2, 1, 3, 2];
    (vertices, indices)
}

/// 生成 chunk 边界线（MC F3+G 风格）。
///
/// 包含：
/// - 四角红色贯通柱线
/// - 侧面黄蓝交替竖线（每 2 格一条）
/// - 水平网格线（每 2 格一条，黄色）
///
/// # 参数
/// - `origin`: chunk 左下角原点 `[ox, oy, oz]`
/// - `size`: chunk 总尺寸（已缩放）
/// - `world_height`: 世界总高度（已缩放），柱线贯通此高度
/// - `grid_step`: 网格线间隔（已缩放），MC 中为 2 格
pub fn chunk_boundary_lines(
    origin: [f32; 3],
    size: f32,
    world_height: f32,
    grid_step: f32,
) -> (Vec<LineVertex>, Vec<u32>) {
    let [ox, _oy, oz] = origin;
    let s = size;
    let h = world_height;

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // 辅助闭包：添加线段
    let mut add_line = |a: [f32; 3], b: [f32; 3], color: [f32; 3]| {
        let base = vertices.len() as u32;
        let (mut v, mut i) = line_segment(a, b, color);
        for idx in &mut i {
            *idx += base;
        }
        vertices.append(&mut v);
        indices.append(&mut i);
    };

    // ---- 四角红色贯通柱线 ----
    let red = [1.0, 0.15, 0.15];
    let corners = [
        [ox, 0.0, oz],
        [ox + s, 0.0, oz],
        [ox + s, 0.0, oz + s],
        [ox, 0.0, oz + s],
    ];
    for c in &corners {
        add_line(*c, [c[0], h, c[2]], red);
    }

    // ---- 侧面竖线（每 2 格一条，黄蓝交替） ----
    let yellow = [1.0, 0.9, 0.2];
    let blue = [0.2, 0.5, 1.0];

    // 东西侧面（X = ox 和 X = ox+s，沿 Z 方向每 2 格，跳过四角）
    let mut z = oz + grid_step;
    let mut toggle = false;
    while z < oz + s - 0.001 {
        let color = if toggle { blue } else { yellow };
        add_line([ox, 0.0, z], [ox, h, z], color);
        add_line([ox + s, 0.0, z], [ox + s, h, z], color);
        z += grid_step;
        toggle = !toggle;
    }

    // 南北侧面（Z = oz 和 Z = oz+s，沿 X 方向每 2 格，跳过四角）
    let mut x = ox + grid_step;
    let mut toggle = false;
    while x < ox + s - 0.001 {
        let color = if toggle { blue } else { yellow };
        add_line([x, 0.0, oz], [x, h, oz], color);
        add_line([x, 0.0, oz + s], [x, h, oz + s], color);
        x += grid_step;
        toggle = !toggle;
    }

    // ---- 侧面水平网格线（每 2 格一条，黄蓝交替） ----
    // 东/西侧面（固定 X，沿 Z 方向的水平线）
    let mut y = 0.0;
    let mut toggle = false;
    while y <= h + 0.001 {
        let color = if toggle { blue } else { yellow };
        add_line([ox, y, oz], [ox, y, oz + s], color);
        add_line([ox + s, y, oz], [ox + s, y, oz + s], color);
        y += grid_step;
        toggle = !toggle;
    }
    // 南/北侧面（固定 Z，沿 X 方向的水平线）
    let mut y = 0.0;
    let mut toggle = false;
    while y <= h + 0.001 {
        let color = if toggle { blue } else { yellow };
        add_line([ox, y, oz], [ox + s, y, oz], color);
        add_line([ox, y, oz + s], [ox + s, y, oz + s], color);
        y += grid_step;
        toggle = !toggle;
    }

    (vertices, indices)
}

/// 焦点方块线框（白色）。
pub fn focus_block_wireframe(origin: [f32; 3], size: f32) -> (Vec<LineVertex>, Vec<u32>) {
    let [ox, oy, oz] = origin;
    let s = size;
    let white = [1.0, 1.0, 1.0];

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let mut add_line = |a: [f32; 3], b: [f32; 3], color: [f32; 3]| {
        let base = vertices.len() as u32;
        let (mut v, mut i) = line_segment(a, b, color);
        for idx in &mut i {
            *idx += base;
        }
        vertices.append(&mut v);
        indices.append(&mut i);
    };

    // 底面 4 条
    add_line([ox, oy, oz], [ox + s, oy, oz], white);
    add_line([ox + s, oy, oz], [ox + s, oy, oz + s], white);
    add_line([ox + s, oy, oz + s], [ox, oy, oz + s], white);
    add_line([ox, oy, oz + s], [ox, oy, oz], white);
    // 顶面 4 条
    add_line([ox, oy + s, oz], [ox + s, oy + s, oz], white);
    add_line([ox + s, oy + s, oz], [ox + s, oy + s, oz + s], white);
    add_line([ox + s, oy + s, oz + s], [ox, oy + s, oz + s], white);
    add_line([ox, oy + s, oz + s], [ox, oy + s, oz], white);
    // 竖直 4 条
    add_line([ox, oy, oz], [ox, oy + s, oz], white);
    add_line([ox + s, oy, oz], [ox + s, oy + s, oz], white);
    add_line([ox + s, oy, oz + s], [ox + s, oy + s, oz + s], white);
    add_line([ox, oy, oz + s], [ox, oy + s, oz + s], white);

    (vertices, indices)
}
