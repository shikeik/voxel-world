//! 视锥体裁剪 —— 从 view-projection 矩阵提取 6 个裁剪平面，
//! 对 AABB 做快速包含测试。

use vw_render_api::AABB;

/// 裁剪平面：ax + by + cz + d = 0
#[derive(Debug, Clone, Copy)]
struct Plane {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl Plane {
    /// 计算点 (x, y, z) 到平面的 signed distance（未归一化，只用于符号判断）。
    fn distance(&self, x: f32, y: f32, z: f32) -> f32 {
        self.a * x + self.b * y + self.c * z + self.d
    }
}

/// 视锥体，由 6 个裁剪平面组成（左、右、下、上、近、远）。
pub struct Frustum {
    planes: [Plane; 6],
}

impl Frustum {
    /// 从 view-projection 矩阵（proj * view）提取 6 个裁剪平面。
    ///
    /// 传入的 `vp` 为 glam `Mat4::to_cols_array_2d()` 输出的列主序数组，
    /// 即 `vp[col][row]`。NDC 假设为 Vulkan/DirectX 风格：
    /// - x, y ∈ [-1, 1]
    /// - z ∈ [0, 1]
    pub fn from_vp(vp: [[f32; 4]; 4]) -> Self {
        // 列主序：vp[col][row]
        let m = vp;

        // Left:   x_clip + w_clip >= 0  →  row0 + row3
        let left = Plane {
            a: m[0][0] + m[0][3],
            b: m[1][0] + m[1][3],
            c: m[2][0] + m[2][3],
            d: m[3][0] + m[3][3],
        };
        // Right:  w_clip - x_clip >= 0  →  row3 - row0
        let right = Plane {
            a: m[0][3] - m[0][0],
            b: m[1][3] - m[1][0],
            c: m[2][3] - m[2][0],
            d: m[3][3] - m[3][0],
        };
        // Bottom: y_clip + w_clip >= 0  →  row1 + row3
        let bottom = Plane {
            a: m[0][1] + m[0][3],
            b: m[1][1] + m[1][3],
            c: m[2][1] + m[2][3],
            d: m[3][1] + m[3][3],
        };
        // Top:    w_clip - y_clip >= 0  →  row3 - row1
        let top = Plane {
            a: m[0][3] - m[0][1],
            b: m[1][3] - m[1][1],
            c: m[2][3] - m[2][1],
            d: m[3][3] - m[3][1],
        };
        // Near:   z_clip >= 0           →  row2
        let near = Plane {
            a: m[0][2],
            b: m[1][2],
            c: m[2][2],
            d: m[3][2],
        };
        // Far:    w_clip - z_clip >= 0  →  row3 - row2
        let far = Plane {
            a: m[0][3] - m[0][2],
            b: m[1][3] - m[1][2],
            c: m[2][3] - m[2][2],
            d: m[3][3] - m[3][2],
        };

        Self {
            planes: [left, right, bottom, top, near, far],
        }
    }

    /// 测试 AABB 是否与视锥体相交（部分在内也算在内）。
    ///
    /// 对每个平面，取 AABB 上离平面**最远**的点（即沿法向量方向最远的角）：
    /// - 若平面法向量分量为正，取 max；为负，取 min。
    /// - 若该最远点到平面的距离 < 0，说明整个 AABB 都在平面外侧 → 剔除。
    ///
    /// 注意：本函数提取的平面法向量指向视锥体**内部**（NDC 约定），
    /// 因此用"最远点"而非"最近点"。
    pub fn contains_aabb(&self, aabb: &AABB) -> bool {
        for plane in &self.planes {
            // AABB 上离平面最远的点（最可能在内侧的点）
            let x = if plane.a > 0.0 { aabb.max[0] } else { aabb.min[0] };
            let y = if plane.b > 0.0 { aabb.max[1] } else { aabb.min[1] };
            let z = if plane.c > 0.0 { aabb.max[2] } else { aabb.min[2] };

            if plane.distance(x, y, z) < 0.0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 使用真实透视 VP 矩阵做确定性验证。
    /// 相机在原点，看向 -z，fov=90°，aspect=1.0，near=0.1，far=100.0。
    #[test]
    fn test_frustum_with_real_camera() {
        use glam::{Mat4, Vec3};

        let eye = Vec3::ZERO;
        let target = Vec3::new(0.0, 0.0, -1.0);
        let up = Vec3::Y;
        let view = Mat4::look_at_rh(eye, target, up);
        let proj = Mat4::perspective_rh(
            std::f32::consts::FRAC_PI_2, // 90°
            1.0,
            0.1,
            100.0,
        );
        let vp = (proj * view).to_cols_array_2d();
        let frustum = Frustum::from_vp(vp);

        // === 完全在视锥内 ===
        let front = AABB::new([-0.1, -0.1, -1.1], [0.1, 0.1, -0.9]);
        assert!(frustum.contains_aabb(&front), "正前方 1 单位应在视锥内");

        let front_far = AABB::new([-0.1, -0.1, -50.1], [0.1, 0.1, -49.9]);
        assert!(frustum.contains_aabb(&front_far), "正前方 50 单位应在视锥内");

        let left_in = AABB::new([-9.1, -0.1, -10.1], [-8.9, 0.1, -9.9]);
        assert!(frustum.contains_aabb(&left_in), "左边界内侧应在视锥内");

        // === 完全在视锥外（应被剔除） ===
        let back = AABB::new([-0.1, -0.1, 0.9], [0.1, 0.1, 1.1]);
        assert!(!frustum.contains_aabb(&back), "相机后方应被剔除");

        let too_near = AABB::new([-0.1, -0.1, -0.06], [0.1, 0.1, -0.04]);
        assert!(!frustum.contains_aabb(&too_near), "比 near 还近应被剔除");

        let too_far = AABB::new([-0.1, -0.1, -101.1], [0.1, 0.1, -100.9]);
        assert!(!frustum.contains_aabb(&too_far), "超过 far 应被剔除");

        let left_out = AABB::new([-11.1, -0.1, -10.1], [-10.9, 0.1, -9.9]);
        assert!(!frustum.contains_aabb(&left_out), "左边界外侧应被剔除");

        let right_out = AABB::new([10.9, -0.1, -10.1], [11.1, 0.1, -9.9]);
        assert!(!frustum.contains_aabb(&right_out), "右边界外侧应被剔除");

        let top_out = AABB::new([-0.1, 10.9, -10.1], [0.1, 11.1, -9.9]);
        assert!(!frustum.contains_aabb(&top_out), "上边界外侧应被剔除");

        let bottom_out = AABB::new([-0.1, -11.1, -10.1], [0.1, -10.9, -9.9]);
        assert!(!frustum.contains_aabb(&bottom_out), "下边界外侧应被剔除");

        // === 跨越 near 平面（大部分在内，应保留）——这是本 bug 的核心回归测试 ===
        let span_near = AABB::new([-1.0, -1.0, -0.5], [1.0, 1.0, 0.5]);
        assert!(
            frustum.contains_aabb(&span_near),
            "跨越 near 平面的 AABB 应保留（不能错误剔除）"
        );

        // === 模拟大型 region AABB 跨越视锥体（类似 4×4 region 的尺寸） ===
        // region 从 z=-5 延伸到 z=5，跨越 near 平面；x 和 y 范围足够大覆盖视锥
        let big_region = AABB::new([-200.0, -200.0, -5.0], [200.0, 200.0, 5.0]);
        assert!(
            frustum.contains_aabb(&big_region),
            "大型 region AABB 跨越视锥体应保留"
        );

        // === 相机俯视地面场景：y=335 向下看，region 在 y=0..320 之间 ===
        // 模拟实际运行时相机向下看地面的情形
        let eye = Vec3::new(0.0, 335.0, 0.0);
        let target = Vec3::new(0.0, 0.0, 0.0); // 看向地面原点
        let up = Vec3::Z; // z 朝上
        let view_down = Mat4::look_at_rh(eye, target, up);
        let vp_down = (proj * view_down).to_cols_array_2d();
        let frustum_down = Frustum::from_vp(vp_down);

        // region (0,0) 的 AABB：x=[0,320], y=[0,320], z=[0,320]
        let region_00 = AABB::new([0.0, 0.0, 0.0], [320.0, 320.0, 320.0]);
        assert!(
            frustum_down.contains_aabb(&region_00),
            "相机俯视时脚下 region 应被保留，不能错误剔除"
        );

        // region 远在背后应被剔除
        let region_far = AABB::new([0.0, 400.0, 0.0], [320.0, 700.0, 320.0]);
        assert!(
            !frustum_down.contains_aabb(&region_far),
            "相机背后 region 应被剔除"
        );
    }
}
