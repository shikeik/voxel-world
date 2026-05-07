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

/// 从文件路径加载 .vox 模型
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
}
