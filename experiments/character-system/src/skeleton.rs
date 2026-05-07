//! 角色骨骼系统
//!
//! 参考 Veloren 的 CharacterSkeleton，使用 glam 实现。
//! 16 根 mesh 骨骼 + 4 根逻辑骨骼，层级矩阵计算。

use glam::{Mat4, Quat, Vec3};

/// 骨骼本地变换
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    /// 转为 4×4 矩阵
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

/// 角色骨骼（完整定义）
///
/// 带 `+` 的为 mesh 骨骼（有对应的 .vox 模型），其余为逻辑骨骼。
#[derive(Debug, Clone)]
pub struct CharacterSkeleton {
    // --- 逻辑骨骼（无 mesh，用于层级组织） ---
    pub torso: Transform,
    pub control: Transform,
    pub control_l: Transform,
    pub control_r: Transform,

    // --- mesh 骨骼（有 .vox 模型） ---
    pub head: Transform,
    pub chest: Transform,
    pub belt: Transform,
    pub back: Transform,
    pub shorts: Transform,
    pub hand_l: Transform,
    pub hand_r: Transform,
    pub foot_l: Transform,
    pub foot_r: Transform,
    pub shoulder_l: Transform,
    pub shoulder_r: Transform,
    pub glider: Transform,
    pub main: Transform,
    pub second: Transform,
    pub lantern: Transform,
    pub hold: Transform,
}

impl Default for CharacterSkeleton {
    fn default() -> Self {
        Self {
            torso: Transform::default(),
            control: Transform::default(),
            control_l: Transform::default(),
            control_r: Transform::default(),
            head: Transform::default(),
            chest: Transform::default(),
            belt: Transform::default(),
            back: Transform::default(),
            shorts: Transform::default(),
            hand_l: Transform::default(),
            hand_r: Transform::default(),
            foot_l: Transform::default(),
            foot_r: Transform::default(),
            shoulder_l: Transform::default(),
            shoulder_r: Transform::default(),
            glider: Transform::default(),
            main: Transform::default(),
            second: Transform::default(),
            lantern: Transform::default(),
            hold: Transform::default(),
        }
    }
}

/// 计算后的角色骨骼（仅含 mesh 骨骼的世界矩阵）
#[derive(Debug, Clone)]
pub struct ComputedCharacterSkeleton {
    pub head: Mat4,
    pub chest: Mat4,
    pub belt: Mat4,
    pub back: Mat4,
    pub shorts: Mat4,
    pub hand_l: Mat4,
    pub hand_r: Mat4,
    pub foot_l: Mat4,
    pub foot_r: Mat4,
    pub shoulder_l: Mat4,
    pub shoulder_r: Mat4,
    pub glider: Mat4,
    pub main: Mat4,
    pub second: Mat4,
    pub lantern: Mat4,
    pub hold: Mat4,
}

impl ComputedCharacterSkeleton {
    /// 获取指定骨骼索引的矩阵（用于 GPU uniform）
    pub fn bone_mat(&self, idx: usize) -> Mat4 {
        match idx {
            0 => self.head,
            1 => self.chest,
            2 => self.belt,
            3 => self.back,
            4 => self.shorts,
            5 => self.hand_l,
            6 => self.hand_r,
            7 => self.foot_l,
            8 => self.foot_r,
            9 => self.shoulder_l,
            10 => self.shoulder_r,
            11 => self.glider,
            12 => self.main,
            13 => self.second,
            14 => self.lantern,
            15 => self.hold,
            _ => Mat4::IDENTITY,
        }
    }
}

/// 骨骼属性（尺寸/偏移参数）
///
/// 参考 Veloren 的 SkeletonAttr，根据身体类型调整。
#[derive(Debug, Clone)]
pub struct SkeletonAttr {
    pub scaler: f32,
    pub head_scale: f32,
    pub head: (f32, f32),
    pub chest: (f32, f32),
    pub belt: (f32, f32),
    pub back: (f32, f32),
    pub shorts: (f32, f32),
    pub hand: (f32, f32, f32),
    pub foot: (f32, f32, f32),
    pub shoulder: (f32, f32, f32),
    pub lantern: (f32, f32, f32),
}

impl Default for SkeletonAttr {
    fn default() -> Self {
        // Human Male 默认参数（参考 Veloren）
        Self {
            scaler: 0.81,
            head_scale: 0.9,
            head: (-2.3, 9.5),
            chest: (0.0, 8.0),
            belt: (0.0, -2.0),
            back: (-3.1, 7.25),
            shorts: (0.0, -5.0),
            hand: (7.0, -0.25, 0.5),
            foot: (3.4, 0.5, 2.0),
            shoulder: (5.0, 0.0, 5.0),
            lantern: (5.0, 2.5, 5.5),
        }
    }
}

/// 将 Veloren Z-up 矩阵转换为 wgpu Y-up 矩阵
///
/// MagicaVoxel / Veloren 使用右手 Z-up 坐标系：
///   X=右, Y=前, Z=上
/// wgpu/glam 使用右手 Y-up 坐标系：
///   X=右, Y=上, Z=后（相机看向 -Z）
/// 转换：X→X, Y→-Z, Z→Y
pub fn zup_to_yup(mat: Mat4) -> Mat4 {
    // 坐标转换矩阵 C：将 Z-up 点转为 Y-up 点
    // C = [1, 0, 0, 0]
    //     [0, 0, 1, 0]
    //     [0,-1, 0, 0]
    //     [0, 0, 0, 1]
    // M_yup = C * M_zup * C^{-1}
    let c = Mat4::from_cols_array_2d(&[
        [1.0,  0.0, 0.0, 0.0],
        [0.0,  0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0, 0.0],
        [0.0,  0.0, 0.0, 1.0],
    ]);
    let c_inv = c.transpose(); // C 是正交矩阵，逆 = 转置
    c * mat * c_inv
}

/// 计算骨骼世界矩阵
///
/// 层级结构（与 Veloren 一致）：
/// ```text
/// base_mat (缩放 scaler/11)
///   └── torso
///       └── chest
///           ├── head
///           ├── belt
///           ├── back
///           ├── shorts
///           ├── shoulder_l
///           ├── shoulder_r
///           ├── glider
///           └── control
///               ├── control_l
///               │   └── hand_l
///               ├── control_r
///               │   └── hand_r
///               ├── main
///               ├── second
///               └── hold
///       └── foot_l
///       └── foot_r
///       └── lantern (conditional)
/// ```
pub fn compute_skeleton(
    skeleton: &CharacterSkeleton,
    base_mat: Mat4,
    s_a: &SkeletonAttr,
) -> ComputedCharacterSkeleton {
    let scale = s_a.scaler / 11.0;
    let base = base_mat * Mat4::from_scale(Vec3::splat(scale));

    let torso_mat = base * skeleton.torso.to_mat4();
    let chest_mat = torso_mat * skeleton.chest.to_mat4();
    let control_mat = chest_mat * skeleton.control.to_mat4();
    let control_l_mat = control_mat * skeleton.control_l.to_mat4();
    let control_r_mat = control_mat * skeleton.control_r.to_mat4();

    ComputedCharacterSkeleton {
        head: zup_to_yup(chest_mat * skeleton.head.to_mat4()),
        chest: zup_to_yup(chest_mat),
        belt: zup_to_yup(chest_mat * skeleton.belt.to_mat4()),
        back: zup_to_yup(chest_mat * skeleton.back.to_mat4()),
        shorts: zup_to_yup(chest_mat * skeleton.shorts.to_mat4()),
        hand_l: zup_to_yup(control_l_mat * skeleton.hand_l.to_mat4()),
        hand_r: zup_to_yup(control_r_mat * skeleton.hand_r.to_mat4()),
        foot_l: zup_to_yup(torso_mat * skeleton.foot_l.to_mat4()),
        foot_r: zup_to_yup(torso_mat * skeleton.foot_r.to_mat4()),
        shoulder_l: zup_to_yup(chest_mat * skeleton.shoulder_l.to_mat4()),
        shoulder_r: zup_to_yup(chest_mat * skeleton.shoulder_r.to_mat4()),
        glider: zup_to_yup(chest_mat * skeleton.glider.to_mat4()),
        main: zup_to_yup(control_l_mat * skeleton.main.to_mat4()),
        second: zup_to_yup(control_r_mat * skeleton.second.to_mat4()),
        lantern: zup_to_yup(torso_mat * skeleton.lantern.to_mat4()),
        hold: zup_to_yup(control_l_mat * skeleton.hold.to_mat4()),
    }
}

/// 创建默认 idle 姿势的骨骼（所有本地变换归零）
pub fn default_idle_skeleton() -> CharacterSkeleton {
    let mut sk = CharacterSkeleton::default();
    // 应用 SkeletonAttr 的基础偏移到各个部位
    let s_a = SkeletonAttr::default();

    sk.head.position = Vec3::new(0.0, s_a.head.0, s_a.head.1);
    sk.chest.position = Vec3::new(0.0, s_a.chest.0, s_a.chest.1);
    sk.belt.position = Vec3::new(0.0, s_a.belt.0, s_a.belt.1);
    sk.back.position = Vec3::new(0.0, s_a.back.0, s_a.back.1);
    sk.shorts.position = Vec3::new(0.0, s_a.shorts.0, s_a.shorts.1);
    sk.hand_l.position = Vec3::new(-s_a.hand.0, s_a.hand.1, s_a.hand.2);
    sk.hand_r.position = Vec3::new(s_a.hand.0, s_a.hand.1, s_a.hand.2);
    sk.foot_l.position = Vec3::new(-s_a.foot.0, s_a.foot.1, s_a.foot.2);
    sk.foot_r.position = Vec3::new(s_a.foot.0, s_a.foot.1, s_a.foot.2);
    sk.shoulder_l.position = Vec3::new(-s_a.shoulder.0, s_a.shoulder.1, s_a.shoulder.2);
    sk.shoulder_r.position = Vec3::new(s_a.shoulder.0, s_a.shoulder.1, s_a.shoulder.2);
    sk.lantern.position = Vec3::new(s_a.lantern.0, s_a.lantern.1, s_a.lantern.2);
    sk.glider.position = Vec3::new(0.0, 0.0, 10.0);
    sk.hold.position = Vec3::new(0.4, -0.3, -5.8);

    sk
}

/// 骨骼名称到索引映射（用于 GPU shader）
pub const BONE_NAMES: [&str; 16] = [
    "head", "chest", "belt", "back",
    "shorts", "hand_l", "hand_r", "foot_l",
    "foot_r", "shoulder_l", "shoulder_r", "glider",
    "main", "second", "lantern", "hold",
];

/// 根据名称获取骨骼索引
pub fn bone_idx(name: &str) -> Option<usize> {
    BONE_NAMES.iter().position(|&n| n == name)
}
