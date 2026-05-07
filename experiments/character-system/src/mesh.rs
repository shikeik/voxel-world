//! 角色 mesh 生成
//!
//! 将 .vox 体素体积转换为可渲染的三角形网格。
//! 当前实现：逐体素逐面生成，简单可靠（角色体素数少，无需 greedy 合并）。

use crate::vox_loader::{Color, VoxModel};

/// 角色顶点格式（含 bone_idx，供 GPU 骨骼动画使用）
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FigureVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub bone_idx: u32,
}

/// 角色 mesh（单部位）
#[derive(Debug, Default, Clone)]
pub struct FigureMesh {
    pub vertices: Vec<FigureVertex>,
    pub indices: Vec<u32>,
}

impl FigureMesh {
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }
}

/// 6 个面的法线方向
const FACE_NORMALS: [(i32, i32, i32); 6] = [
    (1, 0, 0),   // +X (East)
    (-1, 0, 0),  // -X (West)
    (0, 1, 0),   // +Y (North)
    (0, -1, 0),  // -Y (South)
    (0, 0, 1),   // +Z (Up)
    (0, 0, -1),  // -Z (Down)
];

/// 为单个面的四边形生成顶点和索引
///
/// face_idx: 0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z
fn push_face(
    verts: &mut Vec<FigureVertex>,
    idxs: &mut Vec<u32>,
    cx: f32,
    cy: f32,
    cz: f32,
    face_idx: usize,
    color: [f32; 3],
    bone_idx: u32,
) {
    let s = 0.5; // 半尺寸（体素中心在原点，边长为 1）
    // 法线同样做 Z-up → Y-up 转换
    let nx = FACE_NORMALS[face_idx].0 as f32;
    let ny = FACE_NORMALS[face_idx].2 as f32;
    let nz = -FACE_NORMALS[face_idx].1 as f32;
    let normal = [nx, ny, nz];

    // 根据面方向确定 4 个顶点
    let (p0, p1, p2, p3) = match face_idx {
        0 => ( // +X
            [cx + s, cy - s, cz - s],
            [cx + s, cy + s, cz - s],
            [cx + s, cy + s, cz + s],
            [cx + s, cy - s, cz + s],
        ),
        1 => ( // -X
            [cx - s, cy - s, cz + s],
            [cx - s, cy + s, cz + s],
            [cx - s, cy + s, cz - s],
            [cx - s, cy - s, cz - s],
        ),
        2 => ( // +Y
            [cx + s, cy + s, cz - s],
            [cx - s, cy + s, cz - s],
            [cx - s, cy + s, cz + s],
            [cx + s, cy + s, cz + s],
        ),
        3 => ( // -Y
            [cx - s, cy - s, cz - s],
            [cx + s, cy - s, cz - s],
            [cx + s, cy - s, cz + s],
            [cx - s, cy - s, cz + s],
        ),
        4 => ( // +Z
            [cx - s, cy - s, cz + s],
            [cx + s, cy - s, cz + s],
            [cx + s, cy + s, cz + s],
            [cx - s, cy + s, cz + s],
        ),
        5 => ( // -Z
            [cx + s, cy - s, cz - s],
            [cx - s, cy - s, cz - s],
            [cx - s, cy + s, cz - s],
            [cx + s, cy + s, cz - s],
        ),
        _ => unreachable!(),
    };

    let base = verts.len() as u32;
    verts.push(FigureVertex { position: p0, normal, color, bone_idx });
    verts.push(FigureVertex { position: p1, normal, color, bone_idx });
    verts.push(FigureVertex { position: p2, normal, color, bone_idx });
    verts.push(FigureVertex { position: p3, normal, color, bone_idx });

    // 两个三角形组成四边形
    idxs.push(base);
    idxs.push(base + 1);
    idxs.push(base + 2);
    idxs.push(base);
    idxs.push(base + 2);
    idxs.push(base + 3);
}

/// 将体素体积转换为 mesh
///
/// - `model`: .vox 解析结果
/// - `bone_idx`: 该部位对应的骨骼索引（写入顶点供 GPU 使用）
/// - `scale`: 体素缩放（Veloren 使用 1/11）
pub fn vox_model_to_mesh(model: &VoxModel, bone_idx: u32, scale: f32) -> FigureMesh {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();

    // 计算中心偏移，使模型中心对齐原点
    let cx = (model.size.0 as f32 - 1.0) * 0.5;
    let cy = (model.size.1 as f32 - 1.0) * 0.5;
    let cz = (model.size.2 as f32 - 1.0) * 0.5;

    // 构建体素占用查找表（加速邻居查询）
    let mut occupied = vec![false; (model.size.0 * model.size.1 * model.size.2) as usize];
    for v in &model.voxels {
        let idx = (v.z as u32 * model.size.1 * model.size.0 + v.y as u32 * model.size.0 + v.x as u32) as usize;
        if idx < occupied.len() {
            occupied[idx] = true;
        }
    }

    let get_occupied = |x: i32, y: i32, z: i32| -> bool {
        if x < 0 || y < 0 || z < 0 {
            return false;
        }
        let ux = x as u32;
        let uy = y as u32;
        let uz = z as u32;
        if ux >= model.size.0 || uy >= model.size.1 || uz >= model.size.2 {
            return false;
        }
        let idx = (uz * model.size.1 * model.size.0 + uy * model.size.0 + ux) as usize;
        occupied.get(idx).copied().unwrap_or(false)
    };

    for v in &model.voxels {
        let vx = v.x as i32;
        let vy = v.y as i32;
        let vz = v.z as i32;

        // 获取颜色（dot_vox 已将 palette 索引转为 0-based）
        let color = if (v.color_index as usize) < model.palette.len() {
            let c = model.palette[v.color_index as usize];
            [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0]
        } else {
            [1.0, 0.0, 1.0] // 错误颜色：紫色
        };

        // MagicaVoxel 是 Z-up 坐标系，转换为 wgpu Y-up
        // X → X, Y → -Z, Z → Y
        let wx = (v.x as f32 - cx) * scale;
        let wy = (v.z as f32 - cz) * scale;
        let wz = -(v.y as f32 - cy) * scale;

        // 6 个方向检查邻居，暴露的面生成四边形
        if !get_occupied(vx + 1, vy, vz) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 0, color, bone_idx);
        }
        if !get_occupied(vx - 1, vy, vz) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 1, color, bone_idx);
        }
        if !get_occupied(vx, vy + 1, vz) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 2, color, bone_idx);
        }
        if !get_occupied(vx, vy - 1, vz) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 3, color, bone_idx);
        }
        if !get_occupied(vx, vy, vz + 1) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 4, color, bone_idx);
        }
        if !get_occupied(vx, vy, vz - 1) {
            push_face(&mut verts, &mut idxs, wx, wy, wz, 5, color, bone_idx);
        }
    }

    FigureMesh { vertices: verts, indices: idxs }
}

/// 生成地面网格（网格线）
pub fn generate_grid_mesh(size: f32, divisions: u32, y: f32) -> (Vec<FigureVertex>, Vec<u32>) {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    let half = size * 0.5;
    let step = size / divisions as f32;

    let color = [0.3, 0.3, 0.3];
    let bone_idx = 0u32;

    // X 方向线
    for i in 0..=divisions {
        let z = -half + i as f32 * step;
        let base = verts.len() as u32;
        verts.push(FigureVertex { position: [-half, y, z], normal: [0.0, 1.0, 0.0], color, bone_idx });
        verts.push(FigureVertex { position: [half, y, z], normal: [0.0, 1.0, 0.0], color, bone_idx });
        idxs.push(base);
        idxs.push(base + 1);
    }

    // Z 方向线
    for i in 0..=divisions {
        let x = -half + i as f32 * step;
        let base = verts.len() as u32;
        verts.push(FigureVertex { position: [x, y, -half], normal: [0.0, 1.0, 0.0], color, bone_idx });
        verts.push(FigureVertex { position: [x, y, half], normal: [0.0, 1.0, 0.0], color, bone_idx });
        idxs.push(base);
        idxs.push(base + 1);
    }

    (verts, idxs)
}

/// 生成焦点调试游标（红色空心立方线框）
pub fn generate_focus_cursor(size: f32) -> (Vec<FigureVertex>, Vec<u32>) {
    let s = size * 0.5;
    let color = [1.0, 0.0, 0.0]; // 红色
    let bone_idx = 0u32;
    let normal = [0.0, 0.0, 0.0];

    let verts = vec![
        FigureVertex { position: [-s, -s, -s], normal, color, bone_idx },
        FigureVertex { position: [ s, -s, -s], normal, color, bone_idx },
        FigureVertex { position: [ s,  s, -s], normal, color, bone_idx },
        FigureVertex { position: [-s,  s, -s], normal, color, bone_idx },
        FigureVertex { position: [-s, -s,  s], normal, color, bone_idx },
        FigureVertex { position: [ s, -s,  s], normal, color, bone_idx },
        FigureVertex { position: [ s,  s,  s], normal, color, bone_idx },
        FigureVertex { position: [-s,  s,  s], normal, color, bone_idx },
    ];

    let idxs = vec![
        // 底面
        0,1, 1,2, 2,3, 3,0,
        // 顶面
        4,5, 5,6, 6,7, 7,4,
        // 竖边
        0,4, 1,5, 2,6, 3,7,
    ];

    (verts, idxs)
}
