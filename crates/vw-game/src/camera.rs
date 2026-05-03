use crate::{ChunkState, InputState};
use vw_core::{BlockId, CHUNK_SIZE};
use vw_render_api::Camera;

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
/// DDA 射线最大检测距离（blocks）。
pub const RAYCAST_MAX_DIST: f32 = 6.0;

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

    pub fn update(
        &mut self,
        dt: f32,
        input: &InputState,
        cursor_locked: bool,
        move_speed: f32,
        mouse_sensitivity: f32,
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
            vw_core::flow_assert!("进入相机移动分支", cursor_locked, "cursor_locked={} move_vec={:.2?}", cursor_locked, input.move_vec);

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

            let mut speed = move_speed * dt;
            if input.sprint {
                speed *= 3.0;
            }
            let move_xz = [
                forward_xz[0] * input.move_vec.y + right[0] * input.move_vec.x,
                0.0,
                forward_xz[2] * input.move_vec.y + right[2] * input.move_vec.x,
            ];
            let pos_before = self.position;
            self.position[0] += move_xz[0] * speed;
            self.position[2] += move_xz[2] * speed;
            self.position[1] += input.vertical * speed;
            vw_core::flow_assert!("摇杆输入应导致玩家位置变化", 
                self.position != pos_before, "position_before={:.2?} position_after={:.2?}", pos_before, self.position);

            // 跨节点断言：验证 move_vec 与 input.rs 存储的摇杆原始输出映射一致
            if let Some(stored) = vw_core::flow_get!("joy_raw") {
                if let Some(joy_arr) = stored.as_f32_array_2() {
                    let expected = glam::Vec2::new(joy_arr[0], -joy_arr[1]);
                    vw_core::flow_assert!("move_vec与摇杆输出映射一致", input.move_vec == expected, "move_vec={:.2?} expected={:.2?}", input.move_vec, expected);
                }
            }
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

    pub fn raycast_focus(&self, chunks: &[ChunkState], max_dist: f32) -> Option<[i32; 3]> {
        let origin = self.position;
        let dir = self.camera.forward;
        let dir_len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        if dir_len < DIR_EPSILON {
            return None;
        }
        let rd = [dir[0] / dir_len, dir[1] / dir_len, dir[2] / dir_len];

        let mut map_pos = [
            origin[0].floor() as i32,
            origin[1].floor() as i32,
            origin[2].floor() as i32,
        ];

        let step = [
            if rd[0] > 0.0 { 1 } else { -1 },
            if rd[1] > 0.0 { 1 } else { -1 },
            if rd[2] > 0.0 { 1 } else { -1 },
        ];

        let t_delta = [
            (1.0 / rd[0]).abs(),
            (1.0 / rd[1]).abs(),
            (1.0 / rd[2]).abs(),
        ];

        let mut t_max = [
            if rd[0] > 0.0 {
                (map_pos[0] as f32 + 1.0 - origin[0]) * t_delta[0]
            } else {
                (origin[0] - map_pos[0] as f32) * t_delta[0]
            },
            if rd[1] > 0.0 {
                (map_pos[1] as f32 + 1.0 - origin[1]) * t_delta[1]
            } else {
                (origin[1] - map_pos[1] as f32) * t_delta[1]
            },
            if rd[2] > 0.0 {
                (map_pos[2] as f32 + 1.0 - origin[2]) * t_delta[2]
            } else {
                (origin[2] - map_pos[2] as f32) * t_delta[2]
            },
        ];

        // 交互距离终点坐标（空气位置，用于无命中时放置方块）
        let end_pos = [
            origin[0] + rd[0] * max_dist,
            origin[1] + rd[1] * max_dist,
            origin[2] + rd[2] * max_dist,
        ];
        let end_block = [
            end_pos[0].floor() as i32,
            end_pos[1].floor() as i32,
            end_pos[2].floor() as i32,
        ];

        // max_steps 为安全上限，实际由 t_total 距离跟踪控制
        let max_steps = (max_dist.ceil() as i32 + 2).max(1);
        let mut t_total = 0.0f32;
        for _ in 0..max_steps {
            if let Some(block) = get_block_world(chunks, map_pos[0], map_pos[1], map_pos[2]) {
                if block != BlockId::AIR {
                    return Some(map_pos);
                }
            }

            // 计算到下一个边界的步长（t 参数增量）
            let t_step = t_max.iter().cloned().fold(f32::INFINITY, f32::min);
            if t_total + t_step > max_dist {
                break;
            }
            t_total += t_step;

            if t_max[0] < t_max[1] {
                if t_max[0] < t_max[2] {
                    map_pos[0] += step[0];
                    t_max[0] += t_delta[0];
                } else {
                    map_pos[2] += step[2];
                    t_max[2] += t_delta[2];
                }
            } else {
                if t_max[1] < t_max[2] {
                    map_pos[1] += step[1];
                    t_max[1] += t_delta[1];
                } else {
                    map_pos[2] += step[2];
                    t_max[2] += t_delta[2];
                }
            }
        }
        // 未命中任何方块，返回交互距离终点的空气方块坐标
        Some(end_block)
    }
}

fn get_block_world(chunks: &[ChunkState], wx: i32, wy: i32, wz: i32) -> Option<BlockId> {
    let cx = wx.div_euclid(CHUNK_SIZE as i32);
    let cy = wy.div_euclid(CHUNK_SIZE as i32);
    let cz = wz.div_euclid(CHUNK_SIZE as i32);
    let chunk = chunks
        .iter()
        .find(|c| c.chunk.cx == cx && c.chunk.cy == cy && c.chunk.cz == cz)?;
    let lx = wx.rem_euclid(CHUNK_SIZE as i32) as usize;
    let ly = wy.rem_euclid(CHUNK_SIZE as i32) as usize;
    let lz = wz.rem_euclid(CHUNK_SIZE as i32) as usize;
    Some(chunk.chunk.get(lx, ly, lz))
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
        cc.update(1.0, &InputState::default(), false, 8.0, 0.005);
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
        );
        assert!((cc.position[0] - (pos_before[0] - 8.0)).abs() < 0.001);
        assert!((cc.position[2] - pos_before[2]).abs() < 0.001);
    }

    #[test]
    fn test_move_vec_diagonal() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        let diag = glam::Vec2::new(1.0, 1.0).normalize();
        cc.update(1.0, &input_with_move(diag), true, 8.0, 0.005);
        let expected_dx = -diag.x * 8.0;
        let expected_dz = diag.y * 8.0;
        assert!((cc.position[0] - (pos_before[0] + expected_dx)).abs() < 0.001);
        assert!((cc.position[2] - (pos_before[2] + expected_dz)).abs() < 0.001);
    }

    #[test]
    fn test_vertical_up() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(1.0, &input_with_vertical(1.0), true, 8.0, 0.005);
        assert!((cc.position[1] - (pos_before[1] + 8.0)).abs() < 0.001);
    }

    #[test]
    fn test_vertical_down() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        cc.update(1.0, &input_with_vertical(-1.0), true, 8.0, 0.005);
        assert!((cc.position[1] - (pos_before[1] - 8.0)).abs() < 0.001);
    }

    #[test]
    fn test_sprint() {
        let mut cc = CameraController::new([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let pos_before = cc.position;
        let mut input = input_with_move(glam::Vec2::new(0.0, 1.0));
        input.sprint = true;
        cc.update(1.0, &input, true, 8.0, 0.005);
        assert!((cc.position[2] - (pos_before[2] + 24.0)).abs() < 0.001);
    }
}
