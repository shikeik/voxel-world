use crate::InputState;
use vw_core::Camera;
use vw_core::BlockId;

// ------------------------------------------------------------------
// 相机常量
// ------------------------------------------------------------------

/// 默认垂直视野（度数）。
const DEFAULT_FOV_DEG: f32 = 75.0;
/// 相机近裁剪面。
const DEFAULT_NEAR: f32 = 0.1;
/// 相机远裁剪面。
const DEFAULT_FAR: f32 = 1000.0;
/// 最大俯仰角（度数），防止相机完全翻转。
const MAX_PITCH_DEG: f32 = 89.0;
/// 方向向量归一化 epsilon。
const DIR_EPSILON: f32 = 0.001;
/// DDA 射线最大检测距离的默认值（blocks）。
/// 实际运行时值由 `GameConfig.raycast_max_dist` 控制。
pub const RAYCAST_MAX_DIST_DEFAULT: f32 = 6.0;

pub struct CameraController {
    pub camera: Camera,
    yaw: f32,
    pitch: f32,
    position: [f32; 3],
}

impl CameraController {
    pub fn new(position: [f32; 3], target: [f32; 3]) -> Self {
        let (yaw, pitch) = look_at(position, target);
        let forward = forward_from_yaw_pitch(yaw, pitch);
        let camera = Camera {
            position,
            forward,
            up: [0.0, 1.0, 0.0],
            fov: DEFAULT_FOV_DEG.to_radians(),
            near: DEFAULT_NEAR,
            far: DEFAULT_FAR,
        };
        Self {
            camera,
            yaw,
            pitch,
            position,
        }
    }

    /// 强制设置相机位置（不触发移动插值）。
    pub fn set_position(&mut self, position: [f32; 3]) {
        self.position = position;
        self.camera.position = position;
    }

    /// 强制设置相机远近裁剪面。
    pub fn set_near_far(&mut self, near: f32, far: f32) {
        self.camera.near = near;
        self.camera.far = far;
    }

    /// 强制设置观察方向（通过 yaw/pitch）。
    pub fn look_dir(&mut self, dir: [f32; 3]) {
        let (yaw, pitch) = look_at(
            self.position,
            [
                self.position[0] + dir[0],
                self.position[1] + dir[1],
                self.position[2] + dir[2],
            ],
        );
        self.yaw = yaw;
        self.pitch = pitch;
        self.camera.forward = forward_from_yaw_pitch(yaw, pitch);
    }

    pub fn update(
        &mut self,
        dt: f32,
        input: &InputState,
        cursor_locked: bool,
        move_speed: f32,
        mouse_sensitivity: f32,
        block_size: f32,
    ) {
        let should_look = cursor_locked || cfg!(target_os = "android");
        if should_look {
            self.yaw -= input.mouse_delta[0] * mouse_sensitivity;
            self.pitch += input.mouse_delta[1] * mouse_sensitivity;
            let max_pitch = MAX_PITCH_DEG.to_radians();
            self.pitch = self.pitch.clamp(-max_pitch, max_pitch);
        }

        let forward = forward_from_yaw_pitch(self.yaw, self.pitch);

        if cursor_locked {
            let forward_xz = {
                let f = [self.yaw.sin(), 0.0, self.yaw.cos()];
                let len = (f[0] * f[0] + f[2] * f[2]).sqrt();
                if len > DIR_EPSILON {
                    [f[0] / len, 0.0, f[2] / len]
                } else {
                    [0.0, 0.0, 1.0]
                }
            };
            let right = right_vector_xz(forward);

            let mut speed = move_speed * dt * block_size;
            if input.sprint {
                speed *= 3.0;
            }
            let move_xz = [
                forward_xz[0] * input.move_vec.y + right[0] * input.move_vec.x,
                0.0,
                forward_xz[2] * input.move_vec.y + right[2] * input.move_vec.x,
            ];
            self.position[0] += move_xz[0] * speed;
            self.position[2] += move_xz[2] * speed;
            self.position[1] += input.vertical * speed;
        }

        self.camera.position = self.position;
        self.camera.forward = forward;
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    pub fn position(&self) -> [f32; 3] {
        self.position
    }

    /// DDA 射线检测，返回命中的方块坐标和命中的面。
    ///
    /// ## DDA 算法简述
    ///
    /// 将射线参数化为 `origin + dir * t`。维护三个轴上到下一个 voxel 边界的最小 t 值
    ///（`t_max`），每次走最小的那个轴。当当前 voxel 是实体方块时命中返回。
    ///
    /// 返回：
    /// - 命中实体方块 → `(方块坐标, Some(命中的面))`
    /// - 未命中 → `(终点空气坐标, None)`
    /// - 射线长度为零 → `None`
    pub fn raycast_focus(
        &self,
        get_block: impl Fn(i32, i32, i32) -> Option<vw_core::BlockId>,
        max_dist: f32,
        block_size: f32,
    ) -> Option<([i32; 3], Option<vw_core::Face>)> {
        let origin = self.position;
        let dir = self.camera.forward;
        let dir_len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if dir_len < DIR_EPSILON || block_size <= 0.0 {
            return None;
        }
        let rd_raw = [dir[0] / dir_len, dir[1] / dir_len, dir[2] / dir_len];
        // epsilon 截断：极小数视为精确 0，避免 DDA 中 t_max 比较链出错
        let rd = [
            if rd_raw[0].abs() < DIR_EPSILON {
                0.0
            } else {
                rd_raw[0]
            },
            if rd_raw[1].abs() < DIR_EPSILON {
                0.0
            } else {
                rd_raw[1]
            },
            if rd_raw[2].abs() < DIR_EPSILON {
                0.0
            } else {
                rd_raw[2]
            },
        ];

        // 将世界坐标转换为 block 坐标进行 DDA 步进
        let origin_b = [
            origin[0] / block_size,
            origin[1] / block_size,
            origin[2] / block_size,
        ];
        let max_dist_b = max_dist;

        let mut map_pos = [
            origin_b[0].floor() as i32,
            origin_b[1].floor() as i32,
            origin_b[2].floor() as i32,
        ];

        let step = [
            if rd[0] > 0.0 { 1 } else { -1 },
            if rd[1] > 0.0 { 1 } else { -1 },
            if rd[2] > 0.0 { 1 } else { -1 },
        ];

        let t_delta = [
            if rd[0] == 0.0 {
                f32::INFINITY
            } else {
                (1.0 / rd[0]).abs()
            },
            if rd[1] == 0.0 {
                f32::INFINITY
            } else {
                (1.0 / rd[1]).abs()
            },
            if rd[2] == 0.0 {
                f32::INFINITY
            } else {
                (1.0 / rd[2]).abs()
            },
        ];

        let mut t_max = init_t_max(origin_b, map_pos, rd, t_delta);

        // 交互距离终点坐标（block 坐标）
        let end_block = [
            (origin_b[0] + rd[0] * max_dist_b).floor() as i32,
            (origin_b[1] + rd[1] * max_dist_b).floor() as i32,
            (origin_b[2] + rd[2] * max_dist_b).floor() as i32,
        ];

        // 保守估计最大步数
        let max_steps = ((max_dist_b * 3.0).ceil() as i32 + 2).max(1);
        let mut last_axis = 0usize;
        let mut last_step = 0i32;

        for _ in 0..max_steps {
            // 检查当前 voxel 是否实体
            if let Some(block) = get_block(map_pos[0], map_pos[1], map_pos[2]) {
                if block != BlockId::AIR {
                    let face = infer_hit_face(origin_b, map_pos, last_axis, last_step);
                    return Some((map_pos, Some(face)));
                }
            }

            // 走到下一个最近的 voxel 边界
            let (axis, t_step) = smallest_t_max_axis(t_max);
            if t_step > max_dist_b {
                break;
            }
            map_pos[axis] += step[axis];
            t_max[axis] += t_delta[axis];
            last_axis = axis;
            last_step = step[axis];
        }

        // 未命中任何实体方块
        Some((end_block, None))
    }
}

/// 初始化 DDA 的三个轴 t_max：从起点到第一个 voxel 边界的距离。
fn init_t_max(origin: [f32; 3], map_pos: [i32; 3], rd: [f32; 3], t_delta: [f32; 3]) -> [f32; 3] {
    let mut t_max = [f32::INFINITY; 3];
    for i in 0..3 {
        if rd[i] == 0.0 {
            t_max[i] = f32::INFINITY;
        } else if rd[i] > 0.0 {
            t_max[i] = (map_pos[i] as f32 + 1.0 - origin[i]) * t_delta[i];
        } else {
            t_max[i] = (origin[i] - map_pos[i] as f32) * t_delta[i];
        }
    }
    t_max
}

/// 根据最后步进的轴和方向推断命中面。
///
/// face 与 `last_step` 同向：表示射线步进方向的对面（Minecraft 风格的"被点击面"）。
/// 若 `last_step == 0`（初始位置即实体），根据相机位置推断最近面。
fn infer_hit_face(
    origin: [f32; 3],
    map_pos: [i32; 3],
    last_axis: usize,
    last_step: i32,
) -> vw_core::Face {
    match (last_axis, last_step) {
        (0, 1) => vw_core::Face::East,   // +X 步进 => East 面
        (0, -1) => vw_core::Face::West,  // -X 步进 => West 面
        (1, 1) => vw_core::Face::Up,     // +Y 步进 => Up 面
        (1, -1) => vw_core::Face::Down,  // -Y 步进 => Down 面
        (2, 1) => vw_core::Face::North,  // +Z 步进 => North 面
        (2, -1) => vw_core::Face::South, // -Z 步进 => South 面
        _ => infer_hit_face_from_origin(origin, map_pos),
    }
}

/// 初始位置即实体方块时，根据相机位置推断最近面。
fn infer_hit_face_from_origin(origin: [f32; 3], map_pos: [i32; 3]) -> vw_core::Face {
    let cx = map_pos[0] as f32 + 0.5;
    let cy = map_pos[1] as f32 + 0.5;
    let cz = map_pos[2] as f32 + 0.5;
    let dx = (origin[0] - cx).abs();
    let dy = (origin[1] - cy).abs();
    let dz = (origin[2] - cz).abs();
    if dx >= dy && dx >= dz {
        if origin[0] < cx {
            vw_core::Face::East
        } else {
            vw_core::Face::West
        }
    } else if dy >= dx && dy >= dz {
        if origin[1] < cy {
            vw_core::Face::Up
        } else {
            vw_core::Face::Down
        }
    } else {
        if origin[2] < cz {
            vw_core::Face::North
        } else {
            vw_core::Face::South
        }
    }
}

/// 返回 t_max 最小的轴及其对应的 t 值。
fn smallest_t_max_axis(t_max: [f32; 3]) -> (usize, f32) {
    if t_max[0] < t_max[1] {
        if t_max[0] < t_max[2] {
            (0, t_max[0])
        } else {
            (2, t_max[2])
        }
    } else {
        if t_max[1] < t_max[2] {
            (1, t_max[1])
        } else {
            (2, t_max[2])
        }
    }
}

fn look_at(pos: [f32; 3], target: [f32; 3]) -> (f32, f32) {
    let dx = target[0] - pos[0];
    let dy = target[1] - pos[1];
    let dz = target[2] - pos[2];
    let yaw = dx.atan2(dz);
    let dist_xz = (dx * dx + dz * dz).sqrt();
    let pitch = (-dy).atan2(dist_xz);
    (yaw, pitch)
}

fn forward_from_yaw_pitch(yaw: f32, pitch: f32) -> [f32; 3] {
    let cos_pitch = pitch.cos();
    [yaw.sin() * cos_pitch, -pitch.sin(), yaw.cos() * cos_pitch]
}

fn right_vector_xz(forward: [f32; 3]) -> [f32; 3] {
    let right = [-forward[2], 0.0, forward[0]];
    let len = (right[0] * right[0] + right[2] * right[2]).sqrt();
    if len > DIR_EPSILON {
        [right[0] / len, 0.0, right[2] / len]
    } else {
        [1.0, 0.0, 0.0]
    }
}

pub fn yaw_to_compass(yaw: f32) -> &'static str {
    let deg = yaw.to_degrees() % 360.0;
    let deg = if deg < 0.0 { deg + 360.0 } else { deg };
    match deg {
        0.0..=22.5 => "北",
        22.5..=67.5 => "东北",
        67.5..=112.5 => "东",
        112.5..=157.5 => "东南",
        157.5..=202.5 => "南",
        202.5..=247.5 => "西南",
        247.5..=292.5 => "西",
        292.5..=337.5 => "西北",
        _ => "北",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_with_move(vec: glam::Vec2) -> InputState {
        InputState {
            move_vec: vec,
            ..Default::default()
        }
    }

    fn input_with_vertical(v: f32) -> InputState {
        InputState {
            vertical: v,
            ..Default::default()
        }
    }

    #[test]
    fn test_move_vec_zero() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(1.0, &InputState::default(), false, 8.0, 0.005, 5.0);
        assert!((cc.position[0] - pos_before[0]).abs() < 0.001);
        assert!((cc.position[1] - pos_before[1]).abs() < 0.001);
        assert!((cc.position[2] - pos_before[2]).abs() < 0.001);
    }

    #[test]
    fn test_move_vec_forward() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(
            1.0,
            &input_with_move(glam::Vec2::new(0.0, 1.0)),
            true,
            8.0,
            0.005,
            5.0,
        );
        assert!((cc.position[0] - pos_before[0]).abs() < 0.001);
        assert!((cc.position[2] - (pos_before[2] + 8.0)).abs() < 0.001);
    }

    #[test]
    fn test_move_vec_right() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(
            1.0,
            &input_with_move(glam::Vec2::new(1.0, 0.0)),
            true,
            8.0,
            0.005,
            5.0,
        );
        assert!((cc.position[0] - (pos_before[0] - 8.0)).abs() < 0.001);
        assert!((cc.position[2] - pos_before[2]).abs() < 0.001);
    }

    #[test]
    fn test_move_vec_diagonal() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        let diag = glam::Vec2::new(1.0, 1.0).normalize();
        cc.update(1.0, &input_with_move(diag), true, 8.0, 0.005, 5.0);
        let expected_dx = -diag.x * 8.0;
        let expected_dz = diag.y * 8.0;
        assert!((cc.position[0] - (pos_before[0] + expected_dx)).abs() < 0.001);
        assert!((cc.position[2] - (pos_before[2] + expected_dz)).abs() < 0.001);
    }

    #[test]
    fn test_vertical_up() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(1.0, &input_with_vertical(1.0), true, 8.0, 0.005, 5.0);
        assert!((cc.position[1] - (pos_before[1] + 8.0)).abs() < 0.001);
    }

    #[test]
    fn test_vertical_down() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(1.0, &input_with_vertical(-1.0), true, 8.0, 0.005, 5.0);
        assert!((cc.position[1] - (pos_before[1] - 8.0)).abs() < 0.001);
    }

    #[test]
    fn test_sprint() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        let mut input = input_with_move(glam::Vec2::new(0.0, 1.0));
        input.sprint = true;
        cc.update(1.0, &input, true, 8.0, 0.005, 5.0);
        assert!((cc.position[2] - (pos_before[2] + 24.0)).abs() < 0.001);
    }

    /// 验证 DDA 在 max_dist=25 时能否正确命中 (19,11,4)。
    #[test]
    fn test_dda_hit_target_block() {
        let mut chunk = vw_core::Chunk::new(1, 0, 0);
        // (19,11,4) 在 chunk(1,0,0) 中的局部坐标是 (3,11,4)
        chunk.set(3, 11, 4, vw_core::BlockId::STONE);
        let non_air_count = chunk.non_air_count;
        let mut chunks = std::collections::HashMap::new();
        chunks.insert((1, 0, 0), crate::ChunkState {
            chunk,
            mesh: None,
            non_air_count,
        });

        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        cc.set_position([16.6, 13.3, 0.9]);

        let yaw = 39.0_f32.to_radians();
        let pitch = 19.0_f32.to_radians();
        let cos_pitch = pitch.cos();
        let dir = [
            yaw.sin() * cos_pitch,
            -pitch.sin(),
            yaw.cos() * cos_pitch,
        ];
        cc.look_dir(dir);

        let result = cc.raycast_focus(
            |x, y, z| {
                chunks.get(&(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16)))
                    .and_then(|cs| {
                        let lx = x.rem_euclid(16) as usize;
                        let ly = y.rem_euclid(16) as usize;
                        let lz = z.rem_euclid(16) as usize;
                        Some(cs.chunk.get(lx, ly, lz))
                    })
            },
            25.0,
            5.0,
        );
        // 实际模拟中射线是从 +Z 方向进入 (19,11,4) 的（先到达 (19,11,3) 再步进 Z）
        assert_eq!(
            result,
            Some(([19, 11, 4], Some(vw_core::Face::North))),
            "DDA 应命中 (19,11,4)，实际结果为 {:?}",
            result
        );
    }

    /// 复现 TODO 中记录的 DDA 穿透 Bug：
    /// 当 max_dist 较小时（默认交互距离 6.0），max_steps = max_dist.ceil() + 2 = 8，
    /// 但对于斜向射线到达 (19,11,4) 需要约 10 步，导致循环提前退出，
    /// 从而"穿透"了本应命中的实体方块。
    #[test]
    fn test_dda_penetration_with_small_max_dist() {
        let mut chunk = vw_core::Chunk::new(1, 0, 0);
        chunk.set(3, 11, 4, vw_core::BlockId::STONE);
        let non_air_count = chunk.non_air_count;
        let mut chunks = std::collections::HashMap::new();
        chunks.insert((1, 0, 0), crate::ChunkState {
            chunk,
            mesh: None,
            non_air_count,
        });

        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        cc.set_position([16.6, 13.3, 0.9]);

        let yaw = 39.0_f32.to_radians();
        let pitch = 19.0_f32.to_radians();
        let cos_pitch = pitch.cos();
        let dir = [
            yaw.sin() * cos_pitch,
            -pitch.sin(),
            yaw.cos() * cos_pitch,
        ];
        cc.look_dir(dir);

        // 使用默认交互距离 6.0
        let result = cc.raycast_focus(
            |x, y, z| {
                chunks.get(&(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16)))
                    .and_then(|cs| {
                        let lx = x.rem_euclid(16) as usize;
                        let ly = y.rem_euclid(16) as usize;
                        let lz = z.rem_euclid(16) as usize;
                        Some(cs.chunk.get(lx, ly, lz))
                    })
            },
            6.0,
            5.0,
        );

        // 在修复前，这会因为 max_steps=8 不够而返回 end_block（未命中）
        // 修复后，应能正确命中 (19,11,4)
        assert!(
            result == Some(([19, 11, 4], Some(vw_core::Face::North))),
            "DDA 在 max_dist=6 时不应穿透 (19,11,4)，实际结果为 {:?}",
            result
        );
    }
}
