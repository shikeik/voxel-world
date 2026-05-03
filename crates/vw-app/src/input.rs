//! 输入抽象层 — 聚合键盘、鼠标、虚拟摇杆、触摸视角滑动。
//!
//! 对外统一输出 `vw_game::InputState`（含 `move_vec: Vec2`），
//! 内部隔离平台差异与事件源细节。

use glam::Vec2;
use std::collections::HashSet;
use vw_game::{InputState, KeyCode};
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, ElementState, KeyEvent, TouchPhase, WindowEvent};
use winit::keyboard::PhysicalKey;

use crate::virtual_joystick::VirtualJoystick;

// ------------------------------------------------------------------
// 常量
// ------------------------------------------------------------------

const JOYSTICK_RADIUS_RATIO: f32 = 0.07;
const JOYSTICK_MARGIN_RATIO: f32 = 0.04;
const KNOB_RADIUS_RATIO: f32 = 0.375;
const JOYSTICK_DEADZONE: f32 = 0.15;
// ------------------------------------------------------------------
// 输入管理器
// ------------------------------------------------------------------

/// 触摸视角滑动追踪。
#[derive(Debug, Clone, Copy)]
struct LookTouch {
    id: u64,
    last_pos: Vec2,
}

/// 触摸调试信息。
#[derive(Debug, Clone, Copy, Default)]
pub struct TouchDebug {
    pub active: bool,
    pub phys_x: f32,
    pub phys_y: f32,
}

/// 统一输入管理器。
///
/// - 接收 winit 事件，维护内部状态
/// - 每帧通过 `build()` 生成 `InputState`
/// - 摇杆布局随窗口尺寸自动自适应
pub struct InputManager {
    keys_down: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    raw_mouse_delta: [f32; 2],

    joystick: VirtualJoystick,
    look_touch: Option<LookTouch>,
    touch_look_delta: [f32; 2],
    touch_debug: TouchDebug,
    touch_look_sensitivity: f32,

    window_size: [u32; 2],
}

impl InputManager {
    pub fn new(window_size: [u32; 2], touch_look_sensitivity: f32) -> Self {
        let joystick = create_joystick_for_size(window_size);
        Self {
            keys_down: HashSet::new(),
            keys_pressed: HashSet::new(),
            raw_mouse_delta: [0.0; 2],
            joystick,
            look_touch: None,
            touch_look_delta: [0.0; 2],
            touch_debug: TouchDebug::default(),
            touch_look_sensitivity,
            window_size,
        }
    }

    // ------------------------------------------------------------------
    // 事件处理
    // ------------------------------------------------------------------

    /// 处理 `WindowEvent`。返回 `true` 表示事件被输入层消费。
    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                self.on_keyboard_input(event);
                true
            }
            WindowEvent::Touch(touch) => {
                self.on_touch(touch);
                true
            }
            WindowEvent::Resized(size) => {
                self.on_resized(*size);
                false
            }
            _ => false,
        }
    }

    pub fn on_device_event(&mut self, event: &DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.raw_mouse_delta[0] += delta.0 as f32;
            self.raw_mouse_delta[1] += delta.1 as f32;
        }
    }

    pub fn on_resized(&mut self, size: PhysicalSize<u32>) {
        self.window_size = [size.width, size.height];
        self.update_joystick_layout();
    }

    // ------------------------------------------------------------------
    // 帧构建
    // ------------------------------------------------------------------

    /// 构建当前帧的 `InputState`。
    ///
    /// - 合并鼠标与触摸视角滑动到 `mouse_delta`
    /// - 合并键盘 WASD 与虚拟摇杆到 `move_vec`
    /// - 垂直移动、冲刺由键盘决定
    pub fn build(&mut self) -> InputState {
        let mut state = InputState {
            keys_down: self.keys_down.clone(),
            keys_pressed: self.keys_pressed.clone(),
            mouse_delta: [
                self.raw_mouse_delta[0] + self.touch_look_delta[0] * self.touch_look_sensitivity,
                self.raw_mouse_delta[1] + self.touch_look_delta[1] * self.touch_look_sensitivity,
            ],
            ..Default::default()
        };

        // ---- 水平移动：键盘 WASD ----
        let mut move_vec = Vec2::ZERO;
        if self.keys_down.contains(&KeyCode::W) {
            move_vec.y += 1.0;
        }
        if self.keys_down.contains(&KeyCode::S) {
            move_vec.y -= 1.0;
        }
        if self.keys_down.contains(&KeyCode::A) {
            move_vec.x -= 1.0;
        }
        if self.keys_down.contains(&KeyCode::D) {
            move_vec.x += 1.0;
        }

        // ---- 水平移动：虚拟摇杆覆盖 ----
        if self.joystick.is_active() {
            let joy = self.joystick.output();
            // 屏幕坐标系 Y 向下为正，游戏坐标系 Y 向前为正
            move_vec = Vec2::new(joy.x, -joy.y);
            if joy.length() > JOYSTICK_DEADZONE {
                vw_core::flow_step!("move_vec=({:.2},{:.2}) joy=({:.2},{:.2})", move_vec.x, move_vec.y, joy.x, joy.y);
            }
        }

        // 键盘对角线归一化（保证键盘斜走速度不超标）
        if move_vec.length_squared() > 1.0 {
            move_vec = move_vec.normalize();
        }

        state.move_vec = move_vec;

        // ---- 垂直移动 ----
        if self.keys_down.contains(&KeyCode::Space) {
            state.vertical += 1.0;
        }
        if self.keys_down.contains(&KeyCode::ControlLeft)
            || self.keys_down.contains(&KeyCode::ControlRight)
        {
            state.vertical -= 1.0;
        }

        // ---- 冲刺 ----
        state.sprint = self.keys_down.contains(&KeyCode::ShiftLeft)
            || self.keys_down.contains(&KeyCode::ShiftRight);

        state
    }

    /// 每帧末尾调用，清除单帧累积量。
    pub fn clear_frame(&mut self) {
        self.keys_pressed.clear();
        self.raw_mouse_delta = [0.0; 2];
        self.touch_look_delta = [0.0; 2];
    }

    // ------------------------------------------------------------------
    // 查询（Android UI / 绘制用）
    // ------------------------------------------------------------------

    pub fn joystick(&self) -> &VirtualJoystick {
        &self.joystick
    }

    /// 检查指定触摸 ID 是否已被输入层认领（摇杆或滑屏转视角）。
    pub fn is_touch_claimed(&self, id: u64) -> bool {
        self.joystick.active_touch_id() == Some(id)
            || self.look_touch.map(|lt| lt.id) == Some(id)
    }

    /// 强制清除滑屏转视角追踪（用于 UI 优先场景）。
    pub fn clear_look_touch(&mut self) {
        self.look_touch = None;
    }

    pub fn touch_debug(&self) -> &TouchDebug {
        &self.touch_debug
    }

    // ------------------------------------------------------------------
    // 内部
    // ------------------------------------------------------------------

    fn on_keyboard_input(&mut self, event: &KeyEvent) {
        if let PhysicalKey::Code(code) = event.physical_key {
            if let Some(key) = map_key(code) {
                match event.state {
                    ElementState::Pressed => self.press_key(key),
                    ElementState::Released => self.release_key(key),
                }
            }
        }
    }

    fn press_key(&mut self, key: KeyCode) {
        if !self.keys_down.contains(&key) {
            self.keys_pressed.insert(key);
        }
        self.keys_down.insert(key);
        vw_core::trace_log::flow_begin();
    }

    fn release_key(&mut self, key: KeyCode) {
        self.keys_down.remove(&key);
        if self.keys_down.is_empty() {
            vw_core::trace_log::flow_end();
        }
    }

    fn on_touch(&mut self, touch: &winit::event::Touch) {
        let phys_x = touch.location.x as f32;
        let phys_y = touch.location.y as f32;
        let pos = Vec2::new(phys_x, phys_y);

        self.touch_debug.active = true;
        self.touch_debug.phys_x = phys_x;
        self.touch_debug.phys_y = phys_y;

        match touch.phase {
            TouchPhase::Started => {
                log::info!(
                    "[InputManager] Touch Started id={} pos=({:.0},{:.0})",
                    touch.id,
                    phys_x,
                    phys_y
                );
                let captured = self.joystick.on_touch_start(touch.id, pos);
                if captured {
                    vw_core::trace_log::flow_begin();
                }
                log::info!(
                    "[JoystickDebug] on_touch_start id={} pos=({:.0},{:.0}) center=({:.0},{:.0}) radius={:.0} captured={}",
                    touch.id, pos.x, pos.y,
                    self.joystick.center().x, self.joystick.center().y,
                    self.joystick.radius(),
                    captured
                );
                if captured {
                    log::info!(
                        "[InputManager] Touch Started id={} captured by joystick",
                        touch.id
                    );
                    return;
                }
                // 直接覆盖，防止残留 look_touch 导致跳变
                self.look_touch = Some(LookTouch {
                    id: touch.id,
                    last_pos: pos,
                });
                log::info!(
                    "[InputManager] Touch Started id={} set look_touch",
                    touch.id
                );
            }
            TouchPhase::Moved => {
                self.joystick.on_touch_move(touch.id, pos);
                if self.joystick.output().length() > JOYSTICK_DEADZONE {
                    vw_core::flow_step!("joy=({:.2},{:.2}) pos=({:.0},{:.0})", self.joystick.output().x, self.joystick.output().y, pos.x, pos.y);
                }
                if let Some(ref mut lt) = self.look_touch {
                    if lt.id == touch.id {
                        let dx = pos.x - lt.last_pos.x;
                        let dy = pos.y - lt.last_pos.y;
                        self.touch_look_delta[0] += dx;
                        self.touch_look_delta[1] += dy;
                        lt.last_pos = pos;
                    }
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                log::info!(
                    "[InputManager] Touch Ended/Cancelled id={} pos=({:.0},{:.0})",
                    touch.id,
                    phys_x,
                    phys_y
                );
                self.joystick.on_touch_end(touch.id);
                vw_core::trace_log::flow_end();
                self.touch_debug.active = false;
                if let Some(lt) = self.look_touch {
                    if lt.id == touch.id {
                        self.look_touch = None;
                        log::info!(
                            "[InputManager] Touch Ended id={} cleared look_touch",
                            touch.id
                        );
                    }
                }
            }
        }
    }

    fn update_joystick_layout(&mut self) {
        let [w, h] = self.window_size;
        let radius = w as f32 * JOYSTICK_RADIUS_RATIO;
        let margin = w as f32 * JOYSTICK_MARGIN_RATIO;
        let center = Vec2::new(radius + margin, h as f32 - radius - margin);
        let knob_r = radius * KNOB_RADIUS_RATIO;
        self.joystick = VirtualJoystick::new(center, radius, knob_r, JOYSTICK_DEADZONE);
    }
}

// ------------------------------------------------------------------
// 辅助函数
// ------------------------------------------------------------------

fn map_key(code: winit::keyboard::KeyCode) -> Option<KeyCode> {
    use winit::keyboard::KeyCode as W;
    match code {
        W::KeyW => Some(KeyCode::W),
        W::KeyA => Some(KeyCode::A),
        W::KeyS => Some(KeyCode::S),
        W::KeyD => Some(KeyCode::D),
        W::Space => Some(KeyCode::Space),
        W::ShiftLeft => Some(KeyCode::ShiftLeft),
        W::ShiftRight => Some(KeyCode::ShiftRight),
        W::ControlLeft => Some(KeyCode::ControlLeft),
        W::ControlRight => Some(KeyCode::ControlRight),
        W::Comma => Some(KeyCode::Comma),
        W::Escape => Some(KeyCode::Escape),
        W::KeyG => Some(KeyCode::G),
        _ => None,
    }
}

fn create_joystick_for_size(size: [u32; 2]) -> VirtualJoystick {
    let w = size[0] as f32;
    let h = size[1] as f32;
    let radius = w * JOYSTICK_RADIUS_RATIO;
    let margin = w * JOYSTICK_MARGIN_RATIO;
    let center = Vec2::new(radius + margin, h - radius - margin);
    let knob_r = radius * KNOB_RADIUS_RATIO;
    VirtualJoystick::new(center, radius, knob_r, JOYSTICK_DEADZONE)
}

// ------------------------------------------------------------------
// 测试
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keyboard_w_to_move_vec() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::W);
        let input = im.build();
        assert!(input.move_vec.y > 0.99);
        assert!(input.move_vec.x.abs() < 0.01);
    }

    #[test]
    fn test_keyboard_ad_diagonal_clamp() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::W);
        im.press_key(KeyCode::D);
        let input = im.build();
        assert!((input.move_vec.length() - 1.0).abs() < 0.01);
    }

    #[test]
    fn test_joystick_y_flipped() {
        let mut im = InputManager::new([1280, 720], 1.6);
        let center = im.joystick.center();
        let radius = im.joystick.radius();
        // 摇杆向上推（屏幕坐标系 Y 减小）
        let up_pos = center + Vec2::new(0.0, -radius);
        im.joystick.on_touch_start(1, center);
        im.joystick.on_touch_move(1, up_pos);
        assert!(im.joystick.is_active());
        let input = im.build();
        assert!(input.move_vec.y > 0.99);
        assert!(input.move_vec.x.abs() < 0.01);
    }

    #[test]
    fn test_joystick_override_keyboard() {
        let mut im = InputManager::new([1280, 720], 1.6);
        // 键盘按 S（应向后）
        im.press_key(KeyCode::S);
        // 摇杆向上推（应向前）
        let center = im.joystick.center();
        let radius = im.joystick.radius();
        let up_pos = center + Vec2::new(0.0, -radius);
        im.joystick.on_touch_start(1, center);
        im.joystick.on_touch_move(1, up_pos);
        let input = im.build();
        // 摇杆活跃时，以摇杆为准（向前）
        assert!(input.move_vec.y > 0.99);
    }

    #[test]
    fn test_joystick_inactive_fallback_keyboard() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::A);
        let input = im.build();
        assert!(input.move_vec.x < -0.99);
    }

    #[test]
    fn test_clear_frame() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::W);
        im.on_device_event(&DeviceEvent::MouseMotion {
            delta: (10.0, 20.0),
        });
        im.clear_frame();
        let input = im.build();
        assert!(!input.keys_pressed.contains(&KeyCode::W));
        assert_eq!(input.mouse_delta, [0.0, 0.0]);
        // keys_down 是持续状态，clear_frame 不清除
        assert!(input.keys_down.contains(&KeyCode::W));
    }

    #[test]
    fn test_look_delta_accumulated() {
        let mut im = InputManager::new([1280, 720], 1.6);
        let pos1 = Vec2::new(100.0, 100.0);
        let pos2 = Vec2::new(120.0, 80.0);
        // 模拟两次触摸移动
        im.on_touch(&fake_touch(1, pos1, TouchPhase::Started));
        im.on_touch(&fake_touch(1, pos2, TouchPhase::Moved));
        let input = im.build();
        let sens = 1.6;
        assert!((input.mouse_delta[0] - 20.0 * sens).abs() < 0.001);
        assert!((input.mouse_delta[1] - (-20.0) * sens).abs() < 0.001);
    }

    #[test]
    fn test_vertical_from_keys() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::Space);
        let input = im.build();
        assert!(input.vertical > 0.99);
    }

    #[test]
    fn test_sprint_from_shift() {
        let mut im = InputManager::new([1280, 720], 1.6);
        im.press_key(KeyCode::ShiftLeft);
        let input = im.build();
        assert!(input.sprint);
    }

    // ------------------------------------------------------------------
    // 测试辅助函数
    // ------------------------------------------------------------------

    fn fake_touch(id: u64, pos: Vec2, phase: TouchPhase) -> winit::event::Touch {
        winit::event::Touch {
            device_id: unsafe { std::mem::zeroed() },
            id,
            location: winit::dpi::PhysicalPosition::new(pos.x as f64, pos.y as f64),
            force: None,
            phase,
        }
    }
}
