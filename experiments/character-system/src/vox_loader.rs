//! .vox 文件加载器
//!
//! 封装 dot_vox crate，将 MagicaVoxel 格式的 .vox 文件解析为内部数据结构。

use std::path::Path;

/// 单个体素
#[derive(Debug, Clone, Copy)]
pub struct Voxel {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub color_index: u8,
}

/// 调色板颜色 (RGBA)
#[derive(Debug, Clone, Copy)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// 解析后的 .vox 模型
#[derive(Debug, Clone)]
pub struct VoxModel {
    /// 模型尺寸
    pub size: (u32, u32, u32),
    /// 体素列表
    pub voxels: Vec<Voxel>,
    /// 调色板（256 色，索引从 1 开始，0 表示无颜色）
    pub palette: Vec<Color>,
}

/// 包含多个模型的 .vox 场景（MagicaVoxel 支持一个文件内放置多个模型）
#[derive(Debug, Clone)]
pub struct VoxScene {
    /// 所有模型
    pub models: Vec<VoxModel>,
    /// 共享调色板
    pub palette: Vec<Color>,
}

/// 从文件路径加载 .vox 模型（只返回第一个模型，兼容旧接口）
pub fn load_vox<P: AsRef<Path>>(path: P) -> Result<VoxModel, String> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)
        .map_err(|e| format!("读取文件失败 {:?}: {}", path, e))?;

    let dot_vox_data = dot_vox::load_bytes(&bytes)
        .map_err(|e| format!("解析 .vox 失败 {:?}: {:?}", path, e))?;

    // dot_vox 返回的是模型列表，角色模型通常只有一个 model
    let model = dot_vox_data.models.first()
        .ok_or_else(|| format!("{:?} 中没有模型数据", path))?;

    let size = (model.size.x, model.size.y, model.size.z);

    let voxels: Vec<Voxel> = model.voxels.iter().map(|v| Voxel {
        x: v.x,
        y: v.y,
        z: v.z,
        color_index: v.i,
    }).collect();

    // dot_vox 默认提供 256 色调色板（如果文件中没有则使用默认 MagicaVoxel 调色板）
    let palette: Vec<Color> = dot_vox_data.palette.iter().map(|c| Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }).collect();

    Ok(VoxModel { size, voxels, palette })
}

/// 从文件路径加载 .vox 场景（包含所有模型）
pub fn load_vox_scene<P: AsRef<Path>>(path: P) -> Result<VoxScene, String> {
    let path = path.as_ref();
    let bytes = std::fs::read(path)
        .map_err(|e| format!("读取文件失败 {:?}: {}", path, e))?;

    let dot_vox_data = dot_vox::load_bytes(&bytes)
        .map_err(|e| format!("解析 .vox 失败 {:?}: {:?}", path, e))?;

    let palette: Vec<Color> = dot_vox_data.palette.iter().map(|c| Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }).collect();

    let mut models = Vec::with_capacity(dot_vox_data.models.len());
    for model in &dot_vox_data.models {
        let size = (model.size.x, model.size.y, model.size.z);
        let voxels: Vec<Voxel> = model.voxels.iter().map(|v| Voxel {
            x: v.x,
            y: v.y,
            z: v.z,
            color_index: v.i,
        }).collect();
        models.push(VoxModel {
            size,
            voxels,
            palette: palette.clone(),
        });
    }

    Ok(VoxScene { models, palette })
}

/// 解析 MagicaVoxel `_r` 旋转字节为 Z-up 3×3 整数矩阵
///
/// 编码规则（来自 MagicaVoxel 官方文档）：
/// bit 0-1: row0 的非零列索引
/// bit 2-3: row1 的非零列索引
/// bit 4  : row0 符号 (0=正, 1=负)
/// bit 5  : row1 符号 (0=正, 1=负)
/// bit 6  : row2 符号 (0=正, 1=负)
/// row2 列索引由 {0,1,2} 中剩余项决定
pub fn parse_vox_rotation(r: u8) -> [[i32; 3]; 3] {
    let row0_col = (r & 0b11) as usize;
    let row1_col = ((r >> 2) & 0b11) as usize;
    let row0_sign = if (r >> 4) & 1 == 1 { -1 } else { 1 };
    let row1_sign = if (r >> 5) & 1 == 1 { -1 } else { 1 };
    let row2_sign = if (r >> 6) & 1 == 1 { -1 } else { 1 };

    let mut used = [false; 3];
    used[row0_col] = true;
    used[row1_col] = true;
    let row2_col = used.iter().position(|&u| !u).unwrap_or(2);

    let mut mat = [[0i32; 3]; 3];
    mat[0][row0_col] = row0_sign;
    mat[1][row1_col] = row1_sign;
    mat[2][row2_col] = row2_sign;
    mat
}

/// 将 Z-up 旋转矩阵转换为 Y-up 旋转矩阵
///
/// Y-up 变换: T([x,y,z]) = [x, z, -y]
/// R_yup = T * R_zup * T^{-1}
/// 推导结果:
/// [  R00,   R02,  -R01 ]
/// [  R20,   R22,  -R21 ]
/// [ -R10,  -R12,   R11 ]
pub fn zup_rot_to_yup_rot(r: [[i32; 3]; 3]) -> [[i32; 3]; 3] {
    [
        [ r[0][0],  r[0][2], -r[0][1] ],
        [ r[2][0],  r[2][2], -r[2][1] ],
        [-r[1][0], -r[1][2],  r[1][1] ],
    ]
}

/// 从场景图中提取每个 model 的世界平移（Z-up 坐标系）和可选旋转
///
/// 返回 Vec<(model_id, [tx, ty, tz], Option<_r>)>
pub fn extract_model_transforms(data: &dot_vox::DotVoxData) -> Vec<(usize, [i32; 3], Option<u8>)> {
    let mut result = Vec::new();
    if data.scenes.is_empty() {
        // 无场景图时，所有模型在原点
        for i in 0..data.models.len() {
            result.push((i, [0, 0, 0], None));
        }
        return result;
    }

    fn visit_node(
        node_idx: usize,
        parent_t: [i32; 3],
        scenes: &[dot_vox::SceneNode],
        result: &mut Vec<(usize, [i32; 3], Option<u8>)>,
    ) {
        let node = match scenes.get(node_idx) {
            Some(n) => n,
            None => return,
        };
        match node {
            dot_vox::SceneNode::Transform { frames, child, .. } => {
                let mut local_t = [0, 0, 0];
                let mut local_r = None;
                if let Some(frame) = frames.first() {
                    if let Some(t_str) = frame.attributes.get("_t") {
                        let parts: Vec<i32> = t_str
                            .split_whitespace()
                            .filter_map(|s| s.parse().ok())
                            .collect();
                        if parts.len() == 3 {
                            local_t = [parts[0], parts[1], parts[2]];
                        }
                    }
                    if let Some(r_str) = frame.attributes.get("_r") {
                        local_r = r_str.parse::<u8>().ok();
                    }
                }
                let world_t = [
                    parent_t[0] + local_t[0],
                    parent_t[1] + local_t[1],
                    parent_t[2] + local_t[2],
                ];
                visit_node_with_rot(*child as usize, world_t, local_r, scenes, result);
            }
            dot_vox::SceneNode::Group { children, .. } => {
                for &c in children {
                    visit_node(c as usize, parent_t, scenes, result);
                }
            }
            dot_vox::SceneNode::Shape { models, .. } => {
                for sm in models {
                    result.push((sm.model_id as usize, parent_t, None));
                }
            }
        }
    }

    fn visit_node_with_rot(
        node_idx: usize,
        parent_t: [i32; 3],
        parent_r: Option<u8>,
        scenes: &[dot_vox::SceneNode],
        result: &mut Vec<(usize, [i32; 3], Option<u8>)>,
    ) {
        let node = match scenes.get(node_idx) {
            Some(n) => n,
            None => return,
        };
        match node {
            dot_vox::SceneNode::Transform { frames, child, .. } => {
                let mut local_t = [0, 0, 0];
                let mut local_r = parent_r;
                if let Some(frame) = frames.first() {
                    if let Some(t_str) = frame.attributes.get("_t") {
                        let parts: Vec<i32> = t_str
                            .split_whitespace()
                            .filter_map(|s| s.parse().ok())
                            .collect();
                        if parts.len() == 3 {
                            local_t = [parts[0], parts[1], parts[2]];
                        }
                    }
                    if let Some(r_str) = frame.attributes.get("_r") {
                        if let Ok(r) = r_str.parse::<u8>() {
                            local_r = Some(r);
                        }
                    }
                }
                let world_t = [
                    parent_t[0] + local_t[0],
                    parent_t[1] + local_t[1],
                    parent_t[2] + local_t[2],
                ];
                visit_node_with_rot(*child as usize, world_t, local_r, scenes, result);
            }
            dot_vox::SceneNode::Group { children, .. } => {
                for &c in children {
                    visit_node_with_rot(c as usize, parent_t, parent_r, scenes, result);
                }
            }
            dot_vox::SceneNode::Shape { models, .. } => {
                for sm in models {
                    result.push((sm.model_id as usize, parent_t, parent_r));
                }
            }
        }
    }

    // 通常场景图根节点是索引 0 的 Transform
    visit_node(0, [0, 0, 0], &data.scenes, &mut result);
    result
}

/// 加载目录下所有 .vox 文件并打印报告
pub fn load_and_report(dir: &str) {
    let path = Path::new(dir);
    if !path.exists() {
        log::error!(".vox 目录不存在: {}", dir);
        return;
    }

    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            log::error!("读取目录失败 {}: {}", dir, e);
            return;
        }
    };

    let mut total_files = 0;
    let mut total_voxels = 0;

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };

        let file_path = entry.path();
        if file_path.extension().and_then(|s| s.to_str()) != Some("vox") {
            continue;
        }

        total_files += 1;
        let file_name = file_path.file_name().unwrap_or_default().to_string_lossy();

        match load_vox(&file_path) {
            Ok(model) => {
                total_voxels += model.voxels.len();
                log::info!(
                    "[OK] {}: size=({}x{}x{}), voxels={}, palette={}",
                    file_name,
                    model.size.0, model.size.1, model.size.2,
                    model.voxels.len(),
                    model.palette.len()
                );
            }
            Err(e) => {
                log::error!("[ERR] {}: {}", file_name, e);
            }
        }
    }

    log::info!("总计: {} 个 .vox 文件, {} 个体素", total_files, total_voxels);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_vox_head() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/vox/character/head_human_male.vox");
        let model = load_vox(path).expect("加载 head_human_male.vox 失败");
        assert!(model.voxels.len() > 0, "体素数量应大于 0");
        assert!(model.palette.len() == 256, "调色板应为 256 色");
        println!("head_human_male.vox: {:?}x{:?}x{:?}, {} voxels",
            model.size.0, model.size.1, model.size.2, model.voxels.len());
    }

    #[test]
    fn test_load_multi_cars() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/vox/test_multi_cars.vox");
        let scene = load_vox_scene(path).expect("加载 test_multi_cars.vox 失败");
        assert!(!scene.models.is_empty(), "场景中至少应有一个模型");
        assert!(scene.palette.len() == 256, "调色板应为 256 色");

        println!("test_multi_cars.vox: 共 {} 个模型", scene.models.len());
        for (i, model) in scene.models.iter().enumerate() {
            let mut used_indices: Vec<u8> = model.voxels.iter().map(|v| v.color_index).collect();
            used_indices.sort_unstable();
            used_indices.dedup();
            println!(
                "  模型[{}]: {}x{}x{}, {} voxels, 使用 {} 种颜色",
                i,
                model.size.0, model.size.1, model.size.2,
                model.voxels.len(),
                used_indices.len()
            );
            for idx in &used_indices {
                let c = &model.palette[*idx as usize];
                println!("    颜色索引 {}: R={}, G={}, B={}, A={} ({} 个)",
                    idx, c.r, c.g, c.b, c.a,
                    model.voxels.iter().filter(|v| v.color_index == *idx).count()
                );
            }
        }
    }

    #[test]
    fn test_explore_dot_vox_structure() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/vox/test_multi_cars.vox");
        let bytes = std::fs::read(path).unwrap();
        let data = dot_vox::load_bytes(&bytes).unwrap();
        println!("models: {}", data.models.len());
        println!("palette: {}", data.palette.len());
        // dot_vox 5.2 支持场景图，尝试访问 scenes
        println!("scenes: {:?}", data.scenes);
        println!("layers: {:?}", data.layers);
    }
}
