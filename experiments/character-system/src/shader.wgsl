// 角色系统渲染管线 — 完全按 Veloren 方式
// bone_mat 变换顶点 + model_pos 世界偏移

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
    model_pos: vec3<f32>,
    _pad: f32,
};

struct BoneData {
    bone_mat: mat4x4<f32>,
    normals_mat: mat4x4<f32>,
};

struct BonesUniform {
    data: array<BoneData, 16>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(0) @binding(1)
var<uniform> light: LightUniform;

@group(1) @binding(0)
var<uniform> locals: Locals;

@group(1) @binding(1)
var<uniform> bones: BonesUniform;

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

    // model_mat 先变换局部坐标（用于 vox 模型旋转）
    let local_pos = locals.model_mat * vec4<f32>(in.position, 1.0);
    let local_normal = locals.model_mat * vec4<f32>(in.normal, 0.0);

    // Veloren 风格：bone_mat 将局部坐标转换到角色原点相对坐标
    let bone = bones.data[in.bone_idx];
    var bone_pos = bone.bone_mat * local_pos;
    var world_pos = vec4<f32>(bone_pos.xyz + locals.model_pos, 1.0);

    var world_normal = (bone.normals_mat * local_normal).xyz;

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
