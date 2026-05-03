//! 线框渲染 — chunk 边界、坐标轴、焦点方块高亮。

use vw_core::CHUNK_SIZE;
use wgpu::util::DeviceExt;

use crate::line_geometry;
use crate::WgpuRenderer;

impl WgpuRenderer {
    /// 切换区块边界线显示。
    pub fn set_show_chunk_boundaries(&mut self, show: bool) {
        self.show_chunk_boundaries = show;
    }

    /// 是否显示区块边界线。
    pub fn show_chunk_boundaries(&self) -> bool {
        self.show_chunk_boundaries
    }

    /// 设置焦点方块（DDA 射线命中），None 表示清除高亮。
    pub fn set_focus_block(&mut self, block: Option<[i32; 3]>) {
        if self.last_focus_block != block {
            self.last_focus_block = block;
            self.focus_block_buffer = None; // 下次渲染时重新创建
        }
    }

    /// 在已有的 main render pass 中绘制线框（chunk boundary + focus block）。
    pub(crate) fn line_pass(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        camera: &vw_render_api::Camera,
    ) {
        let scale = self.block_render_scale;
        // Chunk 边界：填充粗线轮廓 + 侧面网格 + 坐标轴
        if self.show_chunk_boundaries {
            let s = CHUNK_SIZE as f32 * scale;
            let cx = (camera.position[0] / s).floor() as i32;
            let cy = (camera.position[1] / s).floor() as i32;
            let cz = (camera.position[2] / s).floor() as i32;
            if self.last_boundary_chunk != Some((cx, cy, cz)) || self.chunk_lines_buffer.is_none() {
                let ox = cx as f32 * s;
                let oy = cy as f32 * s;
                let oz = cz as f32 * s;
                let mut vertices = Vec::new();
                vertices.extend(line_geometry::thick_wireframe_cube(
                    [ox, oy, oz],
                    s,
                    [1.0, 1.0, 0.2],
                ));
                vertices.extend(line_geometry::chunk_side_grid_lines(
                    [ox, oy, oz],
                    s,
                    [0.85, 0.8, 0.25],
                ));
                vertices.extend(line_geometry::chunk_axis_lines([ox, oy, oz], s));
                let buffer = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("chunk_lines_buffer"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                self.chunk_lines_buffer = Some(buffer);
                self.chunk_lines_vertex_count = vertices.len() as u32;
                self.last_boundary_chunk = Some((cx, cy, cz));
            }
            if let Some(ref buf) = self.chunk_lines_buffer {
                render_pass.set_pipeline(&self.colored_line_pipeline);
                render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                render_pass.set_vertex_buffer(0, buf.slice(..));
                render_pass.draw(0..self.chunk_lines_vertex_count, 0..1);
                self.frame_draw_calls += 1;
                self.frame_triangles += self.chunk_lines_vertex_count as usize / 3;
            }
        }

        // 焦点方块填充粗线线框（白色）
        if let Some(fb) = self.last_focus_block {
            if self.focus_block_buffer.is_none() {
                let ox = fb[0] as f32 * scale;
                let oy = fb[1] as f32 * scale;
                let oz = fb[2] as f32 * scale;
                let vertices =
                    line_geometry::thick_wireframe_cube([ox, oy, oz], scale, [1.0, 1.0, 1.0]);
                let buffer = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("focus_block_buffer"),
                        contents: bytemuck::cast_slice(&vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                self.focus_block_buffer = Some(buffer);
                self.focus_block_vertex_count = vertices.len() as u32;
            }
            if let Some(ref buf) = self.focus_block_buffer {
                render_pass.set_pipeline(&self.colored_line_pipeline);
                render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
                render_pass.set_vertex_buffer(0, buf.slice(..));
                render_pass.draw(0..self.focus_block_vertex_count, 0..1);
                self.frame_draw_calls += 1;
                self.frame_triangles += self.focus_block_vertex_count as usize / 3;
            }
        }
    }
}

/// 创建 colored line pipeline（用于线框渲染）。
pub(crate) fn create_colored_line_pipeline(
    device: &wgpu::Device,
    camera_bind_group_layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("colored_line_shader"),
        source: wgpu::ShaderSource::Wgsl(line_geometry::COLORED_LINE_SHADER_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("colored_line_pipeline_layout"),
        bind_group_layouts: &[camera_bind_group_layout],
        push_constant_ranges: &[],
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("colored_line_pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 24,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x3,
                    },
                    wgpu::VertexAttribute {
                        offset: 12,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x3,
                    },
                ],
            }],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: wgpu::PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}
