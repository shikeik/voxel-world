//! 日夜循环 — 游戏内时间推进与太阳方向计算。

/// 游戏内日夜循环状态。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayNightCycle {
    /// 游戏内时间 0.0~24.0（小时）。
    pub time_of_day: f32,
    /// 是否自动推进时间。
    pub auto: bool,
}

impl DayNightCycle {
    pub fn new(time_of_day: f32) -> Self {
        Self {
            time_of_day,
            auto: true,
        }
    }

    /// 推进时间。
    /// 1 秒现实时间 = 0.5 小时游戏时间（48 秒一昼夜）。
    pub fn update(&mut self, dt: f32) {
        if self.auto {
            self.time_of_day += dt * 0.5;
            if self.time_of_day >= 24.0 {
                self.time_of_day -= 24.0;
            }
        }
    }

    /// 当前太阳方向（用于阴影和光照）。
    pub fn sun_direction(&self) -> [f32; 3] {
        // 角度：6:00 = 东方 (0 rad)，12:00 = 头顶 (pi/2)，18:00 = 西方 (pi)，24:00 = 下方 (3pi/2)
        let angle = ((self.time_of_day - 6.0) / 24.0) * std::f32::consts::TAU;
        let dx = angle.cos();
        let dy = -angle.sin();
        [dx, dy, 0.2]
    }
}
