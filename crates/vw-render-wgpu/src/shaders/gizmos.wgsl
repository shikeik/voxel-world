struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    block_scale: f32,
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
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
    @location(1) normal: vec3<f32>,
    @location(2) world_center: vec3<f32>,
    @location(3) color: vec3<f32>,
    @location(4) pixel_size: f32,
    @location(5) world_rotation: vec4<f32>,
    @location(6) base_scale: vec3<f32>,
    @location(7) scale_mask: vec3<f32>,
    @location(8) unlit: f32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) unlit: f32,
};

fn quat_rotate(v: vec3<f32>, q: vec4<f32>) -> vec3<f32> {
    let qv = vec3<f32>(q.x, q.y, q.z);
    return v + 2.0 * cross(qv, cross(qv, v) + q.w * v);
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;

    let view_center = camera.view * vec4<f32>(in.world_center, 1.0);
    let dist = -view_center.z;

    var view_scale = 0.0;
    if (dist >= 0.001) {
        let ndc_per_pixel = 2.0 / camera.screen_size.y;
        let target_ndc_height = in.pixel_size * ndc_per_pixel;
        view_scale = target_ndc_height * dist / camera.proj[1][1];
    }

    let final_scale = mix(in.base_scale, in.base_scale * view_scale, in.scale_mask);

    let rot_pos = quat_rotate(in.position, in.world_rotation);
    let rot_normal = quat_rotate(in.normal, in.world_rotation);

    let world_offset = rot_pos * final_scale;
    let view_offset = (camera.view * vec4<f32>(world_offset, 0.0)).xyz;
    let view_pos = view_center.xyz + view_offset;

    out.clip_position = camera.proj * vec4<f32>(view_pos, 1.0);
    out.world_normal = rot_normal;
    out.world_pos = in.world_center + world_offset;
    out.color = in.color;
    out.unlit = in.unlit;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.unlit > 0.5) {
        return vec4<f32>(in.color, 1.0);
    }
    let n = normalize(in.world_normal);
    let ambient = 0.3;
    let diffuse = max(dot(n, -light.direction.xyz), 0.0);
    let lit = in.color * (ambient + diffuse * light.color.xyz);
    let dist = length(in.world_pos - camera.position);
    let fog_factor = smoothstep(light.fog_near, light.fog_far, dist);
    let final_color = mix(lit, light.fog_color, fog_factor);
    return vec4<f32>(final_color, 1.0);
}
