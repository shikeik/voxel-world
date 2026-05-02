//! 虚拟摇杆 — 移动端触控输入封装。
//!
//! 职责：
//! - 接收触摸事件（start/move/end），判断是否在底盘范围内
//! - 输出归一化方向向量 Vec2（-1~1，已应用死区）
//! - 提供绘制参数（底盘中心、半径、摇杆头位置）
//!
//! 不依赖 egui，不依赖 winit，纯数学逻辑。

use glam::Vec2;

/// 虚拟摇杆状态。
#[derive(Debug, Clone)]
pub struct VirtualJoystick {
    /// 底盘中心（屏幕坐标，物理像素）
    center: Vec2,
    /// 底盘半径（物理像素）
    radius: f32,
    /// 摇杆头半径（物理像素，仅用于绘制）
    #[cfg(target_os = "android")]
    knob_radius: f32,
    /// 死区阈值（0~1，相对于 radius）
    deadzone: f32,

    /// 当前绑定的触摸 ID（None = 未激活）
    touch_id: Option<u64>,
    /// 触摸起始位置（用于计算相对偏移）
    touch_start: Vec2,
    /// 当前触摸位置
    touch_current: Vec2,
    /// 当前输出向量（已归一化、已应用死区）
    output: Vec2,
}

impl VirtualJoystick {
    /// 创建摇杆。
    ///
    /// - `center`: 底盘中心屏幕坐标（物理像素）
    /// - `radius`: 底盘半径（物理像素）
    /// - `knob_radius`: 摇杆头半径（物理像素）
    /// - `deadzone`: 死区阈值（0~1）
    #[cfg(target_os = "android")]
    pub fn new(center: Vec2, radius: f32, knob_radius: f32, deadzone: f32) -> Self {
        Self {
            center,
            radius,
            knob_radius,
            deadzone,
            touch_id: None,
            touch_start: Vec2::ZERO,
            touch_current: Vec2::ZERO,
            output: Vec2::ZERO,
        }
    }

    #[cfg(not(target_os = "android"))]
    pub fn new(center: Vec2, radius: f32, _knob_radius: f32, deadzone: f32) -> Self {
        Self {
            center,
            radius,
            deadzone,
            touch_id: None,
            touch_start: Vec2::ZERO,
            touch_current: Vec2::ZERO,
            output: Vec2::ZERO,
        }
    }

    // ------------------------------------------------------------------
    // 输入事件
    // ------------------------------------------------------------------

    /// 触摸开始。返回 `true` 表示该触摸被摇杆捕获。
    pub fn on_touch_start(&mut self, id: u64, pos: Vec2) -> bool {
        if self.touch_id.is_some() {
            return false; // 已有活跃触摸，忽略新触摸
        }
        if pos.distance(self.center) > self.radius {
            return false; // 在底盘外，忽略
        }
        self.touch_id = Some(id);
        self.touch_start = pos;
        self.touch_current = pos;
        self.update_output();
        true
    }

    /// 触摸移动。只有当前绑定的触摸 ID 才处理。
    pub fn on_touch_move(&mut self, id: u64, pos: Vec2) {
        if self.touch_id != Some(id) {
            return;
        }
        self.touch_current = pos;
        self.update_output();
    }

    /// 触摸结束/取消。只有当前绑定的触摸 ID 才处理。
    pub fn on_touch_end(&mut self, id: u64) {
        if self.touch_id != Some(id) {
            return;
        }
        self.touch_id = None;
        self.touch_start = Vec2::ZERO;
        self.touch_current = Vec2::ZERO;
        self.output = Vec2::ZERO;
    }

    // ------------------------------------------------------------------
    // 查询
    // ------------------------------------------------------------------

    /// 是否正在拖拽中。
    #[cfg(target_os = "android")]
    pub fn is_active(&self) -> bool {
        self.touch_id.is_some()
    }

    /// 当前输出向量（-1~1，已应用死区）。
    ///
    /// x 正 = 右，x 负 = 左
    /// y 正 = 下，y 负 = 上（屏幕坐标系）
    ///
    /// 调用方若用于 WASD 映射，注意 y 轴翻转。
    #[cfg(target_os = "android")]
    pub fn output(&self) -> Vec2 {
        self.output
    }

    /// 死区阈值。
    #[cfg(target_os = "android")]
    pub fn deadzone(&self) -> f32 {
        self.deadzone
    }

    /// 更新底盘位置（屏幕旋转/resize 时调用）。
    pub fn set_center(&mut self, center: Vec2) {
        self.center = center;
    }

    // ------------------------------------------------------------------
    // 绘制查询（Android 专用）
    // ------------------------------------------------------------------

    /// 底盘中心（绘制用）。
    #[cfg(target_os = "android")]
    pub fn center(&self) -> Vec2 {
        self.center
    }

    /// 底盘半径（绘制用）。
    #[cfg(target_os = "android")]
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// 摇杆头半径（绘制用）。
    #[cfg(target_os = "android")]
    pub fn knob_radius(&self) -> f32 {
        self.knob_radius
    }

    /// 摇杆头当前位置（绘制用）。
    ///
    /// 未激活时返回底盘中心。
    #[cfg(target_os = "android")]
    pub fn knob_position(&self) -> Vec2 {
        if self.is_active() {
            self.center + self.output * self.radius
        } else {
            self.center
        }
    }

    // ------------------------------------------------------------------
    // 内部
    // ------------------------------------------------------------------

    fn update_output(&mut self) {
        let delta = self.touch_current - self.touch_start;
        let dist = delta.length();
        if dist <= 0.0 {
            self.output = Vec2::ZERO;
            return;
        }
        // 限制在底盘半径内
        let clamped = if dist > self.radius {
            delta / dist * self.radius
        } else {
            delta
        };
        // 归一化到 [-1, 1]
        let normalized = clamped / self.radius;
        // 应用死区
        self.output = apply_deadzone(normalized, self.deadzone);
    }
}

fn apply_deadzone(v: Vec2, deadzone: f32) -> Vec2 {
    let len = v.length();
    if len < deadzone {
        return Vec2::ZERO;
    }
    // 从死区边缘重新映射到 0~1
    let remapped = (len - deadzone) / (1.0 - deadzone);
    let remapped = remapped.min(1.0);
    v.normalize() * remapped
}

// ------------------------------------------------------------------
// 测试
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_captures_touch_inside() {
        let mut joy = VirtualJoystick::new(Vec2::new(100.0, 100.0), 50.0, 15.0, 0.15);
        assert!(joy.on_touch_start(1, Vec2::new(110.0, 110.0)));
        assert!(joy.is_active());
    }

    #[test]
    fn test_ignores_touch_outside() {
        let mut joy = VirtualJoystick::new(Vec2::new(100.0, 100.0), 50.0, 15.0, 0.15);
        assert!(!joy.on_touch_start(1, Vec2::new(200.0, 200.0)));
        assert!(!joy.is_active());
    }

    #[test]
    fn test_output_normalized() {
        let mut joy = VirtualJoystick::new(Vec2::new(100.0, 100.0), 50.0, 15.0, 0.0);
        joy.on_touch_start(1, Vec2::new(100.0, 100.0));
        joy.on_touch_move(1, Vec2::new(150.0, 100.0)); // 右移到底盘边缘
        assert!((joy.output().x - 1.0).abs() < 0.01);
        assert!(joy.output().y.abs() < 0.01);
    }

    #[test]
    fn test_deadzone() {
        let mut joy = VirtualJoystick::new(Vec2::new(100.0, 100.0), 50.0, 15.0, 0.2);
        joy.on_touch_start(1, Vec2::new(100.0, 100.0));
        joy.on_touch_move(1, Vec2::new(105.0, 100.0)); // 只移动了 5px，在死区内
        assert_eq!(joy.output(), Vec2::ZERO);
    }

    #[test]
    fn test_reset_on_end() {
        let mut joy = VirtualJoystick::new(Vec2::new(100.0, 100.0), 50.0, 15.0, 0.15);
        joy.on_touch_start(1, Vec2::new(110.0, 110.0));
        joy.on_touch_move(1, Vec2::new(150.0, 150.0));
        joy.on_touch_end(1);
        assert!(!joy.is_active());
        assert_eq!(joy.output(), Vec2::ZERO);
    }
}
