// 角色系统渲染管线 — Step 2 简化版
// 支持：静态模型渲染 + Lambert 光照 + GPU 骨骼预留（bone_idx）

struct CameraUniform {
    view_proj: mat4x4<f32>,
    position: vec3<f32>,
    _pad: f32,
};

struct LightUniform {
    direction: vec4<f32>,
    color: vec4<f32>,
    ambient: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct Locals {
    model_mat: mat4x4<f32>,
};

struct BoneData {
    bone_mat: mat4x4<f32>,
    normals_mat: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(0) @binding(1)
var<uniform> light: LightUniform;

@group(1) @binding(0)
var<uniform> locals: Locals;

@group(1) @binding(1)
var<uniform> bones: BonesUniform;

struct BonesUniform {
    data: array<BoneData, 16>,
};

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) bone_idx: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;

    // GPU 骨骼动画（Step 4 启用，Step 2 预留）
    let bone = bones.data[in.bone_idx];
    var world_pos = bone.bone_mat * vec4<f32>(in.position, 1.0);
    world_pos = locals.model_mat * world_pos;

    var world_normal = (bone.normals_mat * vec4<f32>(in.normal, 0.0)).xyz;
    world_normal = (locals.model_mat * vec4<f32>(world_normal, 0.0)).xyz;

    out.clip_position = camera.view_proj * world_pos;
    out.world_normal = normalize(world_normal);
    out.color = in.color;
    out.world_pos = world_pos.xyz;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let base_color = in.color;

    // Lambert 漫反射
    let diffuse = max(dot(in.world_normal, -light.direction.xyz), 0.0);
    let lit = base_color * (light.ambient + diffuse * light.color.rgb);

    return vec4<f32>(lit, 1.0);
}
