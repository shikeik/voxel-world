//! 角色 mesh 生成
//!
//! 方案 B：保持 Y-up 相机，但 mesh 不居中 + 原始坐标 + Veloren offset + Z-up→Y-up。
//! 这和 Veloren 数学等价，但相机用标准 Y-up。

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

/// 6 个面的法线方向（Z-up 坐标系）
const FACE_NORMALS: [(i32, i32, i32); 6] = [
    (1, 0, 0),   // +X
    (-1, 0, 0),  // -X
    (0, 1, 0),   // +Y
    (0, -1, 0),  // -Y
    (0, 0, 1),   // +Z (Up)
    (0, 0, -1),  // -Z (Down)
];

/// Z-up → Y-up 坐标转换
/// Veloren 内部 Z-up (X=右, Y=前, Z=上) → wgpu Y-up (X=右, Y=上, Z=后)
fn zup_to_yup_point(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

fn zup_to_yup_normal(n: [f32; 3]) -> [f32; 3] {
    [n[0], n[2], -n[1]]
}

/// 为单个面的四边形生成顶点和索引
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
    let s = 0.5;
    let nx = FACE_NORMALS[face_idx].0 as f32;
    let ny = FACE_NORMALS[face_idx].1 as f32;
    let nz = FACE_NORMALS[face_idx].2 as f32;

    let (p0, p1, p2, p3) = match face_idx {
        0 => (
            [cx + s, cy - s, cz - s],
            [cx + s, cy + s, cz - s],
            [cx + s, cy + s, cz + s],
            [cx + s, cy - s, cz + s],
        ),
        1 => (
            [cx - s, cy - s, cz + s],
            [cx - s, cy + s, cz + s],
            [cx - s, cy + s, cz - s],
            [cx - s, cy - s, cz - s],
        ),
        2 => (
            [cx + s, cy + s, cz - s],
            [cx - s, cy + s, cz - s],
            [cx - s, cy + s, cz + s],
            [cx + s, cy + s, cz + s],
        ),
        3 => (
            [cx - s, cy - s, cz - s],
            [cx + s, cy - s, cz - s],
            [cx + s, cy - s, cz + s],
            [cx - s, cy - s, cz + s],
        ),
        4 => (
            [cx - s, cy - s, cz + s],
            [cx + s, cy - s, cz + s],
            [cx + s, cy + s, cz + s],
            [cx - s, cy + s, cz + s],
        ),
        5 => (
            [cx + s, cy - s, cz - s],
            [cx - s, cy - s, cz - s],
            [cx - s, cy + s, cz - s],
            [cx + s, cy + s, cz - s],
        ),
        _ => unreachable!(),
    };

    let base = verts.len() as u32;
    let n = zup_to_yup_normal([nx, ny, nz]);
    verts.push(FigureVertex { position: zup_to_yup_point(p0), normal: n, color, bone_idx });
    verts.push(FigureVertex { position: zup_to_yup_point(p1), normal: n, color, bone_idx });
    verts.push(FigureVertex { position: zup_to_yup_point(p2), normal: n, color, bone_idx });
    verts.push(FigureVertex { position: zup_to_yup_point(p3), normal: n, color, bone_idx });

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
/// - `bone_idx`: 该部位对应的骨骼索引
/// - `offset`: Veloren 风格的体素原点偏移（Z-up）
/// - `scale`: 体素缩放（Veloren mesh 生成用 1.0，缩放由 bone_mat 负责）
pub fn vox_model_to_mesh(model: &crate::vox_loader::VoxModel, bone_idx: u32, offset: [f32; 3], scale: f32) -> FigureMesh {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();

    let ox = offset[0];
    let oy = offset[1];
    let oz = offset[2];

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

        let color = if (v.color_index as usize) < model.palette.len() {
            let c = model.palette[v.color_index as usize];
            [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0]
        } else {
            [1.0, 0.0, 1.0]
        };

        // Veloren 风格：原始坐标 + offset（Z-up），然后整体转换到 Y-up
        let wx = (v.x as f32 + ox) * scale;
        let wy = (v.y as f32 + oy) * scale;
        let wz = (v.z as f32 + oz) * scale;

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

/// 生成地面网格（Y-up 坐标系，地面在 Y=0）
pub fn generate_grid_mesh(size: f32, divisions: u32, y: f32) -> (Vec<FigureVertex>, Vec<u32>) {
    let mut verts = Vec::new();
    let mut idxs = Vec::new();
    let half = size * 0.5;
    let step = size / divisions as f32;

    let color = [0.3, 0.3, 0.3];
    let bone_idx = 0u32;

    for i in 0..=divisions {
        let z = -half + i as f32 * step;
        let base = verts.len() as u32;
        verts.push(FigureVertex { position: [-half, y, z], normal: [0.0, 1.0, 0.0], color, bone_idx });
        verts.push(FigureVertex { position: [half, y, z], normal: [0.0, 1.0, 0.0], color, bone_idx });
        idxs.push(base);
        idxs.push(base + 1);
    }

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

/// 生成焦点调试游标（红色空心立方线框，Y-up）
pub fn generate_focus_cursor(size: f32) -> (Vec<FigureVertex>, Vec<u32>) {
    let s = size * 0.5;
    let color = [1.0, 0.0, 0.0];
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
        0,1, 1,2, 2,3, 3,0,
        4,5, 5,6, 6,7, 7,4,
        0,4, 1,5, 2,6, 3,7,
    ];

    (verts, idxs)
}
