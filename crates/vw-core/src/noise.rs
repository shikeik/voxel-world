//! 噪声生成 —— 2D Simplex 噪声 + fbm（分形布朗运动）。
//!
//! 此模块零外部依赖，仅使用标准库。

// ------------------------------------------------------------------
// 常量
// ------------------------------------------------------------------

/// 2D 斜坐标变换因子 F2 = (sqrt(3) - 1) / 2
const F2: f32 = 0.366_025_4;
/// 2D 逆变换因子 G2 = (3 - sqrt(3)) / 6
const G2: f32 = 0.211_324_87;
/// 2D Simplex 噪声归一化因子，将输出映射到 ~[-1, 1]
const NORM_2D: f32 = 70.0;

/// 梯度方向表（8 个均匀分布的 2D 梯度）。
const GRAD2: [[f32; 2]; 8] = [
    [1.0, 1.0],
    [-1.0, 1.0],
    [1.0, -1.0],
    [-1.0, -1.0],
    [1.0, 0.0],
    [-1.0, 0.0],
    [0.0, 1.0],
    [0.0, -1.0],
];

// ------------------------------------------------------------------
// Simplex 噪声
// ------------------------------------------------------------------

/// 2D Simplex 噪声生成器。
pub struct SimplexNoise2D {
    /// 512 项置换表（重复一次避免取模）。
    perm: [u8; 512],
}

impl SimplexNoise2D {
    /// 使用给定种子创建噪声生成器。
    pub fn new(seed: u32) -> Self {
        let mut perm: [u8; 256] = std::array::from_fn(|i| i as u8);
        let mut state = seed as u64;
        // Fisher–Yates shuffle via SplitMix64
        for i in (1..256).rev() {
            state = splitmix64(state);
            let j = (state % (i as u64 + 1)) as usize;
            perm.swap(i, j);
        }
        let mut full_perm = [0u8; 512];
        for i in 0..512 {
            full_perm[i] = perm[i & 0xFF];
        }
        Self { perm: full_perm }
    }

    /// 采样单点，返回值约在 [-1, 1] 范围内。
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        // 1. 斜坐标变换
        let s = (x + z) * F2;
        let i = (x + s).floor() as i32;
        let j = (z + s).floor() as i32;
        let t = ((i + j) as f32) * G2;

        // 单形原点（顶角 0）到输入点的偏移
        let x0 = x - (i as f32 - t);
        let z0 = z - (j as f32 - t);

        // 2. 确定另外两个顶点的单形坐标偏移
        let (i1, j1): (i32, i32);
        if x0 > z0 {
            //  lower triangle, XY order: (0,0)->(1,0)->(1,1)
            i1 = 1;
            j1 = 0;
        } else {
            //  upper triangle, YX order: (0,0)->(0,1)->(1,1)
            i1 = 0;
            j1 = 1;
        }

        // 顶点 1、2 的偏移
        let x1 = x0 - i1 as f32 + G2;
        let z1 = z0 - j1 as f32 + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let z2 = z0 - 1.0 + 2.0 * G2;

        // 3. 计算三个顶点的贡献值
        let mut n0 = 0.0f32;
        let mut n1 = 0.0f32;
        let mut n2 = 0.0f32;

        // 顶点 0
        let mut t0 = 0.5 - x0 * x0 - z0 * z0;
        if t0 >= 0.0 {
            t0 *= t0;
            let gi0 = self.grad_index(i, j);
            n0 = t0 * t0 * (GRAD2[gi0][0] * x0 + GRAD2[gi0][1] * z0);
        }

        // 顶点 1
        let mut t1 = 0.5 - x1 * x1 - z1 * z1;
        if t1 >= 0.0 {
            t1 *= t1;
            let gi1 = self.grad_index(i + i1, j + j1);
            n1 = t1 * t1 * (GRAD2[gi1][0] * x1 + GRAD2[gi1][1] * z1);
        }

        // 顶点 2
        let mut t2 = 0.5 - x2 * x2 - z2 * z2;
        if t2 >= 0.0 {
            t2 *= t2;
            let gi2 = self.grad_index(i + 1, j + 1);
            n2 = t2 * t2 * (GRAD2[gi2][0] * x2 + GRAD2[gi2][1] * z2);
        }

        // 4. 归一化
        (n0 + n1 + n2) * NORM_2D
    }

    /// 根据网格坐标取梯度索引。
    #[inline]
    fn grad_index(&self, i: i32, j: i32) -> usize {
        let idx = self.perm[(i & 0xFF) as usize] as usize;
        (self.perm[(idx + (j & 0xFF) as usize) & 0x1FF] & 0x07) as usize
    }
}

// ------------------------------------------------------------------
// fbm (Fractal Brownian Motion)
// ------------------------------------------------------------------

/// 地形噪声配置参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainNoiseConfig {
    /// 基础频率。
    pub frequency: f32,
    /// 频率倍增因子（lacunarity）。
    pub lacunarity: f32,
    /// 振幅衰减因子（persistence）。
    pub persistence: f32,
    /// 叠加层数（octaves）。
    pub octaves: u32,
    /// 随机种子。
    pub seed: u32,
    /// 整体振幅缩放。
    pub amplitude: f32,
}

impl Default for TerrainNoiseConfig {
    fn default() -> Self {
        Self {
            frequency: 0.0025,
            lacunarity: 2.0,
            persistence: 0.5,
            octaves: 4,
            seed: 42,
            amplitude: 1.0,
        }
    }
}

/// fbm 多层噪声采样。
///
/// 返回值范围约为 [-1, 1]，再经 `amplitude` 缩放。
pub fn fbm(noise: &SimplexNoise2D, x: f32, z: f32, config: &TerrainNoiseConfig) -> f32 {
    let mut total = 0.0f32;
    let mut amplitude = 1.0f32;
    let mut frequency = config.frequency;
    let mut max_value = 0.0f32;

    for _ in 0..config.octaves {
        total += noise.sample(x * frequency, z * frequency) * amplitude;
        max_value += amplitude;
        amplitude *= config.persistence;
        frequency *= config.lacunarity;
    }

    // 归一化到 [-1, 1] 后再应用振幅缩放
    (total / max_value) * config.amplitude
}

/// 便捷函数：直接生成 [0, 1] 范围内的地形高度系数。
pub fn terrain_height_factor(x: f32, z: f32, config: &TerrainNoiseConfig) -> f32 {
    let n = fbm(&SimplexNoise2D::new(config.seed), x, z, config);
    // 从 [-1, 1] 映射到 [0, 1]
    ((n + 1.0) * 0.5).clamp(0.0, 1.0)
}

// ------------------------------------------------------------------
// 内部辅助
// ------------------------------------------------------------------

/// SplitMix64 伪随机数生成器，用于种子初始化。
#[inline]
fn splitmix64(state: u64) -> u64 {
    let mut z = state.wrapping_add(0x9e3779b97f4a7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

// ------------------------------------------------------------------
// 测试
// ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplex_range_approx() {
        let noise = SimplexNoise2D::new(12345);
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for i in 0..1000 {
            for j in 0..1000 {
                let v = noise.sample(i as f32 * 0.1, j as f32 * 0.1);
                min = min.min(v);
                max = max.max(v);
            }
        }
        assert!(
            min >= -1.0 && max <= 1.0,
            "Simplex output out of range: [{}, {}]",
            min,
            max
        );
    }

    #[test]
    fn fbm_range() {
        let config = TerrainNoiseConfig::default();
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for i in 0..500 {
            for j in 0..500 {
                let v = terrain_height_factor(i as f32, j as f32, &config);
                min = min.min(v);
                max = max.max(v);
            }
        }
        assert!(
            min >= 0.0 && max <= 1.0,
            "fbm terrain factor out of range: [{}, {}]",
            min,
            max
        );
    }

    #[test]
    fn seed_determinism() {
        let config = TerrainNoiseConfig {
            seed: 999,
            ..Default::default()
        };
        let a = terrain_height_factor(10.0, 20.0, &config);
        let b = terrain_height_factor(10.0, 20.0, &config);
        assert_eq!(a, b, "Same seed must produce same output");
    }

    #[test]
    fn different_seeds_produce_different_output() {
        let c1 = TerrainNoiseConfig {
            seed: 1,
            ..Default::default()
        };
        let c2 = TerrainNoiseConfig {
            seed: 2,
            ..Default::default()
        };
        let a = terrain_height_factor(10.0, 20.0, &c1);
        let b = terrain_height_factor(10.0, 20.0, &c2);
        assert_ne!(a, b, "Different seeds should produce different output");
    }
}
