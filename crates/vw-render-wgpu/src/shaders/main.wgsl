struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    block_scale: f32,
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
    shadow_bias: f32,
    debug_mode: u32,
    _pad1: vec2<f32>,
    _pad2: vec2<f32>,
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
    let inv_scale = 1.0 / camera.block_scale;
    let block_coord = floor(world_pos * inv_scale - 0.5 * world_normal);
    let bx = i32(block_coord.x);
    let by = i32(block_coord.y);
    let bz = i32(block_coord.z);
    let h = hash_seed(bx, by, bz);
    switch(block_id) {
        case 1u: {
            let colors = array<vec3<f32>, 3>(
                vec3<f32>(0.901961, 0.760784, 0.533333), // #E6C288
                vec3<f32>(0.850980, 0.705882, 0.450980), // #D9B473
                vec3<f32>(0.952941, 0.819608, 0.600000)  // #F3D199
            );
            return colors[h % 3u];
        }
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
                vec3<f32>(0.622549, 0.686275, 0.691176) * 0.6, // #7F8C8D * 1.25 * 0.8
                vec3<f32>(0.421569, 0.495098, 0.563725) * 0.6, // #566573 * 1.25 * 0.8
                vec3<f32>(0.529412, 0.598039, 0.602941) * 0.6  // #6C7A7B * 1.25 * 0.8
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
                vec3<f32>(0.200000, 0.200000, 0.200000) * 0.9, // #333333 * 0.8
                vec3<f32>(0.133333, 0.133333, 0.133333) * 0.9, // #222222 * 0.8
                vec3<f32>(0.266667, 0.266667, 0.266667) * 0.9, // #444444 * 0.8
                vec3<f32>(0.164706, 0.164706, 0.164706) * 0.9  // #2a2a2a * 0.8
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
    // 诊断模式：直接输出法线颜色，跳过所有复杂计算
    if (light.debug_mode != 0u) {
        return vec4<f32>(in.world_normal * 0.5 + 0.5, 1.0);
    }
    let base_color = block_color(in.block_id, in.world_pos, in.world_normal);

    // Shadow map lookup
    let coord = in.light_position;
    let uv = coord.xy * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5, 0.5);
    let depth = coord.z;
    var shadow = 1.0;
    let sampled = textureSample(shadow_map, shadow_sampler, uv);
    let bias = light.shadow_bias;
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
