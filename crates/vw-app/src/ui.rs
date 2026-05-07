//! 设置 UI —— egui 设置面板内容。

use vw_core::WorldType;
use vw_game::GameState;
use vw_render_wgpu::WgpuRenderer;

/// 设置面板总宽度（包含左右 margin）
pub const SETTINGS_PANEL_WIDTH: f32 = 350.0;

// ------------------------------------------------------------------
// Tab 定义
// ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Game,
    Display,
    Performance,
    World,
    Help,
}

impl SettingsTab {
    const ALL: &[(Self, &'static str)] = &[
        (Self::Game, "游戏"),
        (Self::Display, "显示"),
        (Self::Performance, "性能"),
        (Self::World, "世界"),
        (Self::Help, "帮助"),
    ];
}

// ------------------------------------------------------------------
// 主入口
// ------------------------------------------------------------------

pub fn settings_contents(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    world_type_change: &mut Option<WorldType>,
    settings_open: &mut bool,
    video_modes: &[(u32, u32, u32)],
) {
    // ---- 标题栏 ----
    ui.horizontal(|ui| {
        ui.heading(egui::RichText::new("设置").color(egui::Color32::WHITE));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("×").clicked() {
                *settings_open = false;
                game_state.cursor_locked = true;
            }
        });
    });
    ui.separator();

    // ---- Tab 按钮行 ----
    let tab_id = ui.id().with("settings_tab");
    let mut tab = ui.ctx().data_mut(|d| {
        d.get_persisted::<u8>(tab_id)
            .and_then(|i| match i {
                0 => Some(SettingsTab::Game),
                1 => Some(SettingsTab::Display),
                2 => Some(SettingsTab::Performance),
                3 => Some(SettingsTab::World),
                4 => Some(SettingsTab::Help),
                _ => None,
            })
            .unwrap_or(SettingsTab::Game)
    });

    ui.horizontal(|ui| {
        ui.style_mut().spacing.item_spacing.x = 2.0;
        for (t, label) in SettingsTab::ALL {
            let active = tab == *t;
            if ui
                .selectable_label(
                    active,
                    egui::RichText::new(*label).color(egui::Color32::WHITE),
                )
                .clicked()
            {
                tab = *t;
            }
        }
    });
    ui.ctx().data_mut(|d| {
        let idx = match tab {
            SettingsTab::Game => 0u8,
            SettingsTab::Display => 1,
            SettingsTab::Performance => 2,
            SettingsTab::World => 3,
            SettingsTab::Help => 4,
        };
        d.insert_persisted(tab_id, idx);
    });
    ui.separator();

    // ---- Tab 内容（可滚动） ----
    egui::ScrollArea::vertical().show(ui, |ui| {
        match tab {
            SettingsTab::Game => game_tab(ui, game_state, world_type_change),
            SettingsTab::Display => display_tab(ui, game_state, renderer, video_modes),
            SettingsTab::Performance => performance_tab(ui, game_state, renderer),
            SettingsTab::World => world_tab(ui, game_state, renderer, world_type_change),
            SettingsTab::Help => help_tab(ui),
        }
        // 底部安全边距，避免最下方控件被裁切
        ui.add_space(16.0);
    });
}

// ------------------------------------------------------------------
// 各 Tab 内容
// ------------------------------------------------------------------

fn game_tab(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    world_type_change: &mut Option<WorldType>,
) {
    ui.label(
        egui::RichText::new(format!("时间: {:.1}h", game_state.day_night.time_of_day))
            .color(egui::Color32::LIGHT_GRAY),
    );
    ui.horizontal(|ui| {
        ui.checkbox(&mut game_state.day_night.auto, "自动推进");
    });
    let slider =
        ui.add(egui::Slider::new(&mut game_state.day_night.time_of_day, 0.0..=24.0).text("h"));
    if slider.dragged() {
        game_state.day_night.auto = false;
    }

    ui.add_space(8.0);
    ui.label(egui::RichText::new("世界类型:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        let current = game_state.world_type;
        let flat_active = current == WorldType::Flat;
        let nature_active = current == WorldType::Nature;
        if ui
            .selectable_label(
                flat_active,
                egui::RichText::new("平坦").color(egui::Color32::WHITE),
            )
            .clicked()
            && !flat_active
        {
            *world_type_change = Some(WorldType::Flat);
        }
        if ui
            .selectable_label(
                nature_active,
                egui::RichText::new("自然").color(egui::Color32::WHITE),
            )
            .clicked()
            && !nature_active
        {
            *world_type_change = Some(WorldType::Nature);
        }
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("移动速度:");
        ui.add(egui::Slider::new(&mut game_state.config.move_speed, 1.0..=60.0).text("blocks/s"));
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label("交互距离:");
        ui.add(
            egui::Slider::new(&mut game_state.config.raycast_max_dist, 2.0..=200.0).text("blocks"),
        );
    });

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("手持方块:").color(egui::Color32::WHITE));
    let placeable = vw_core::BlockId::PLACEABLE;
    let selected = game_state.selected_block;
    let slot_gap = 6.0;

    // 标准网格布局：Frame 横向铺满，内部4列均分宽度，间隙均匀
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_premultiplied(45, 45, 45, 200))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            let inner_width = ui.available_width();
            let cell_size = (inner_width - 3.0 * slot_gap) / 4.0;
            for chunk in placeable.chunks(4) {
                ui.horizontal(|ui| {
                    ui.style_mut().spacing.item_spacing.x = 0.0;
                    for (i, block) in chunk.iter().enumerate() {
                        let is_selected = *block == selected;
                        let color = block.ui_color();
                        let (rect, resp) = ui
                            .allocate_exact_size(egui::vec2(cell_size, cell_size), egui::Sense::click());

                        // 背景槽
                        let bg_color = if is_selected {
                            egui::Color32::from_rgba_premultiplied(80, 80, 80, 240)
                        } else {
                            egui::Color32::from_rgba_premultiplied(55, 55, 55, 230)
                        };
                        ui.painter().rect_filled(rect, 6.0, bg_color);

                        if is_selected {
                            ui.painter().rect_stroke(
                                rect,
                                6.0,
                                egui::Stroke::new(2.5, egui::Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                        } else {
                            ui.painter().rect_stroke(
                                rect,
                                6.0,
                                egui::Stroke::new(
                                    1.0,
                                    egui::Color32::from_rgba_premultiplied(255, 255, 255, 80),
                                ),
                                egui::StrokeKind::Inside,
                            );
                        }

                        // 颜色方块（居中偏上，大小随格子自适应）
                        let dot_size = cell_size * 0.45;
                        let dot_rect = egui::Rect::from_center_size(
                            rect.center() - egui::vec2(0.0, cell_size * 0.1),
                            egui::vec2(dot_size, dot_size),
                        );
                        ui.painter().rect_filled(
                            dot_rect,
                            4.0,
                            egui::Color32::from_rgb(color[0], color[1], color[2]),
                        );

                        // 方块名称（底部居中）
                        ui.painter().text(
                            rect.center_bottom() - egui::vec2(0.0, cell_size * 0.12),
                            egui::Align2::CENTER_BOTTOM,
                            block.name(),
                            egui::FontId::proportional(cell_size * 0.22),
                            egui::Color32::WHITE,
                        );

                        if resp.clicked() {
                            game_state.selected_block = *block;
                        }

                        if i < chunk.len() - 1 {
                            ui.add_space(slot_gap);
                        }
                    }
                });
            }
        });
}

#[allow(unused_variables)]
fn display_tab(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    video_modes: &[(u32, u32, u32)],
) {
    let mut show_chunk = renderer.show_chunk_boundaries();
    if ui
        .checkbox(
            &mut show_chunk,
            egui::RichText::new("区块边界 (G)").color(egui::Color32::WHITE),
        )
        .changed()
    {
        renderer.set_show_chunk_boundaries(show_chunk);
    }

    ui.add_space(8.0);
    ui.label(egui::RichText::new("相机:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("近:");
        ui.add(egui::Slider::new(&mut game_state.camera_controller.camera.near, 0.1..=100.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("远: ");
        ui.add(egui::Slider::new(&mut game_state.camera_controller.camera.far, 500.0..=10000.0).text(""));
    });

    ui.add_space(8.0);
    ui.label(egui::RichText::new("雾效:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("近:");
        ui.add(egui::Slider::new(&mut game_state.config.fog_near, 5.0..=5000.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("远: ");
        ui.add(egui::Slider::new(&mut game_state.config.fog_far, 20.0..=10000.0).text(""));
    });

    ui.add_space(8.0);
    ui.label(egui::RichText::new("阴影:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("覆盖范围:");
        ui.add(
            egui::Slider::new(&mut game_state.config.shadow_half_size, 20.0..=500.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("偏移:");
        ui.add(
            egui::Slider::new(&mut game_state.config.shadow_bias, 0.001..=0.02)
                .text(""),
        );
    });
    ui.horizontal(|ui| {
        ui.label("阴影距离:");
        ui.add(
            egui::Slider::new(&mut game_state.config.shadow_max_distance, 100.0..=5000.0)
                .step_by(100.0)
                .text("blocks"),
        );
    });
    // ---- 窗口模式（仅桌面端） ----
    #[cfg(not(target_os = "android"))]
    {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("窗口模式:").color(egui::Color32::WHITE));
        ui.horizontal(|ui| {
            use vw_game::WindowMode;
            let current = game_state.config.window_mode;
            let modes = [
                (WindowMode::Windowed, "窗口化"),
                (WindowMode::Borderless, "无边框全屏"),
                (WindowMode::Exclusive, "独占全屏"),
            ];
            for (mode, label) in modes {
                let active = current == mode;
                if ui
                    .selectable_label(
                        active,
                        egui::RichText::new(label).color(egui::Color32::WHITE),
                    )
                    .clicked()
                    && !active
                {
                    game_state.config.window_mode = mode;
                }
            }
        });

        // 独占全屏分辨率选择
        if game_state.config.window_mode == vw_game::WindowMode::Exclusive
            && !video_modes.is_empty()
        {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("分辨率:").color(egui::Color32::WHITE));
            let mut modes: Vec<_> = video_modes.to_vec();
            modes.sort_by(|a, b| {
                let res_cmp = b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1));
                res_cmp.then_with(|| b.2.cmp(&a.2))
            });
            modes.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1 && a.2 == b.2);

            let current = game_state.config.exclusive_video_mode;
            let current_label = current
                .map(|(w, h, hz)| format!("{}×{} @ {}Hz", w, h, hz / 1000))
                .unwrap_or_else(|| "默认".to_string());

            egui::ComboBox::from_id_salt("exclusive_resolution")
                .width(ui.available_width())
                .selected_text(egui::RichText::new(&current_label).color(egui::Color32::WHITE))
                .show_ui(ui, |ui| {
                    for (w, h, hz) in &modes {
                        let label = format!("{}×{} @ {}Hz", w, h, hz / 1000);
                        let selected = current == Some((*w, *h, *hz));
                        if ui
                            .selectable_label(
                                selected,
                                egui::RichText::new(&label).color(egui::Color32::WHITE),
                            )
                            .clicked()
                            && !selected
                        {
                            game_state.config.exclusive_video_mode = Some((*w, *h, *hz));
                        }
                    }
                });
        }

    }
}

fn performance_tab(ui: &mut egui::Ui, game_state: &mut GameState, renderer: &mut WgpuRenderer) {
    ui.label(egui::RichText::new("渲染合批:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("区域大小:");
        let current = game_state.config.region_size;
        for size in [1u32, 2, 4, 8] {
            let label = format!("{}×{}", size, size);
            if ui.selectable_label(current == size, label).clicked() && current != size {
                game_state.config.region_size = size;
            }
        }
    });

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("阴影:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("分辨率:");
        let sizes = [(512, "512"), (1024, "1024"), (2048, "2048"), (4096, "4096")];
        let current = game_state.config.shadow_map_size;
        egui::ComboBox::from_id_salt("shadow_map_size")
            .width(ui.available_width())
            .selected_text(
                egui::RichText::new(current.to_string()).color(egui::Color32::WHITE),
            )
            .show_ui(ui, |ui| {
                for (size, label) in sizes {
                    let selected = current == size;
                    if ui
                        .selectable_label(
                            selected,
                            egui::RichText::new(label).color(egui::Color32::WHITE),
                        )
                        .clicked()
                        && !selected
                    {
                        game_state.config.shadow_map_size = size;
                    }
                }
            });
    });

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("帧率:").color(egui::Color32::WHITE));
    {
        use vw_game::FrameRateMode;
        let current = game_state.config.mode;
        let current_label = match current {
            FrameRateMode::Unlimited => "无限制".to_string(),
            FrameRateMode::Fixed(fps) => format!("{} FPS", fps),
        };
        let modes = [
            (FrameRateMode::Unlimited, "无限制"),
            (FrameRateMode::Fixed(60), "60 FPS"),
            (FrameRateMode::Fixed(120), "120 FPS"),
            (FrameRateMode::Fixed(144), "144 FPS"),
            (FrameRateMode::Fixed(240), "240 FPS"),
            (FrameRateMode::Fixed(300), "300 FPS"),
            (FrameRateMode::Fixed(330), "330 FPS"),
        ];
        egui::ComboBox::from_id_salt("frame_rate_limit")
            .width(ui.available_width())
            .selected_text(egui::RichText::new(&current_label).color(egui::Color32::WHITE))
            .show_ui(ui, |ui| {
                for (mode, label) in modes {
                    let selected = current == mode;
                    if ui
                        .selectable_label(
                            selected,
                            egui::RichText::new(label).color(egui::Color32::WHITE),
                        )
                        .clicked()
                        && !selected
                    {
                        game_state.config.mode = mode;
                    }
                }
            });
    }

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("诊断开关（逐个关闭排查帧率瓶颈）:").color(egui::Color32::WHITE));

    let diag = &mut renderer.diagnostics;
    ui.checkbox(&mut diag.enable_shadow_pass, "Shadow Pass");
    ui.checkbox(&mut diag.enable_world_render, "World Render");
    ui.checkbox(&mut diag.enable_gizmos, "Gizmos");
    ui.checkbox(&mut diag.simple_fragment, "Simple Fragment（跳过光照/阴影/雾）");

    ui.add_space(4.0);
    ui.label(egui::RichText::new("限制渲染 region 数:").color(egui::Color32::LIGHT_GRAY));
    ui.horizontal(|ui| {
        let mut limit_enabled = diag.max_draw_chunks.is_some();
        ui.checkbox(&mut limit_enabled, "启用限制");
        if limit_enabled {
            let current = diag.max_draw_chunks.unwrap_or(64);
            let mut new_val = current as i32;
            ui.add(egui::Slider::new(&mut new_val, 1..=256).text("regions"));
            diag.max_draw_chunks = Some(new_val as usize);
        } else {
            diag.max_draw_chunks = None;
        }
    });
}

fn world_tab(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    _renderer: &mut WgpuRenderer,
    world_type_change: &mut Option<WorldType>,
) {
    let mut is_dynamic = game_state.config.world_gen.is_dynamic;

    // ---- 固定 / 无限 模式切换 ----
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("世界模式:").color(egui::Color32::WHITE));
        ui.add_space(8.0);
        let mut dynamic_enabled = is_dynamic;
        if ui.checkbox(&mut dynamic_enabled, "").changed() {
            is_dynamic = dynamic_enabled;
            game_state.config.world_gen.is_dynamic = is_dynamic;
            // 只切换模式，load_radius_chunks 保持用户当前值（开局自动读到默认值）
        }
        ui.label(
            egui::RichText::new(if is_dynamic { " 无限世界" } else { " 固定世界" })
                .color(if is_dynamic { egui::Color32::LIGHT_GREEN } else { egui::Color32::LIGHT_BLUE })
                .size(14.0),
        );
    });
    ui.label(
        egui::RichText::new(if is_dynamic {
            "XZ 方向无限延伸，玩家移动时按需加载/卸载"
        } else {
            "开局生成全部区块，范围由 X/Z 尺寸决定"
        })
        .color(egui::Color32::GRAY)
        .size(11.0),
    );

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("世界尺寸:").color(egui::Color32::WHITE));
    if !is_dynamic {
        ui.horizontal(|ui| {
            ui.label("X 方向区块:");
            ui.add(egui::Slider::new(&mut game_state.config.world_cx, 1..=128).text(""));
        });
        ui.horizontal(|ui| {
            ui.label("Z 方向区块:");
            ui.add(egui::Slider::new(&mut game_state.config.world_cz, 1..=128).text(""));
        });
    }
    ui.horizontal(|ui| {
        ui.label("高度:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_height_blocks, 32..=512)
                .step_by(16.0)
                .text("blocks"),
        );
    });
    let max_h = game_state.config.world_height_blocks;
    if game_state.config.max_terrain_height > max_h {
        game_state.config.max_terrain_height = max_h;
    }
    ui.horizontal(|ui| {
        ui.label("最大地形高度:");
        ui.add(
            egui::Slider::new(&mut game_state.config.max_terrain_height, 16..=max_h)
                .step_by(16.0)
                .text("blocks"),
        );
    });

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("生成原点（重生点）:").color(egui::Color32::WHITE));
    let max_h = game_state.config.world_height_blocks;
    ui.horizontal(|ui| {
        ui.label("X:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.origin_x, -2048..=2048)
                .step_by(1.0)
                .text("blocks"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Y:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.origin_y, 0..=max_h)
                .step_by(1.0)
                .text("blocks"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Z:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.origin_z, -2048..=2048)
                .step_by(1.0)
                .text("blocks"),
        );
    });
    ui.label(
        egui::RichText::new("↑ 动态世界：加载中心；固定世界：重生点所在列")
            .color(egui::Color32::GRAY)
            .size(11.0),
    );

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("加载范围:").color(egui::Color32::WHITE));
    if is_dynamic {
        ui.horizontal(|ui| {
            ui.label("渲染模式:");
            let is_per_chunk = game_state.config.world_gen.render_mode == vw_game::RenderMode::PerChunk;
            if ui
                .selectable_label(is_per_chunk, egui::RichText::new("逐区块").color(egui::Color32::WHITE))
                .clicked()
                && !is_per_chunk
            {
                game_state.config.world_gen.render_mode = vw_game::RenderMode::PerChunk;
            }
            if ui
                .selectable_label(!is_per_chunk, egui::RichText::new("逐区域").color(egui::Color32::WHITE))
                .clicked()
                && is_per_chunk
            {
                game_state.config.world_gen.render_mode = vw_game::RenderMode::PerRegion;
            }
        });
        ui.label(
            egui::RichText::new("逐区块=边缘精确，region mesh 逐步增减；逐区域=整 region 一起出现/消失")
                .color(egui::Color32::GRAY)
                .size(11.0),
        );
        ui.horizontal(|ui| {
            ui.label("加载形状:");
            let is_cylinder = game_state.config.world_gen.load_shape == vw_game::LoadShape::Cylinder;
            if ui
                .selectable_label(is_cylinder, egui::RichText::new("圆柱").color(egui::Color32::WHITE))
                .clicked()
                && !is_cylinder
            {
                game_state.config.world_gen.load_shape = vw_game::LoadShape::Cylinder;
            }
            if ui
                .selectable_label(!is_cylinder, egui::RichText::new("立方体").color(egui::Color32::WHITE))
                .clicked()
                && is_cylinder
            {
                game_state.config.world_gen.load_shape = vw_game::LoadShape::Cube;
            }
        });
        ui.label(
            egui::RichText::new("圆柱=精确距离，对角线正确；立方体=无过滤，角落多加载约 27%")
                .color(egui::Color32::GRAY)
                .size(11.0),
        );
        ui.horizontal(|ui| {
            ui.label("加载半径:");
            ui.add(
                egui::Slider::new(&mut game_state.config.world_gen.load_radius_chunks, 0..=32)
                    .step_by(1.0)
                    .text("chunks"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("卸载缓冲:");
            ui.add(
                egui::Slider::new(&mut game_state.config.world_gen.unload_buffer_chunks, 1..=32)
                    .step_by(1.0)
                    .text("chunks"),
            );
        });
    } else {
        ui.label(
            egui::RichText::new("固定世界模式：加载范围由 X/Z 尺寸决定")
                .color(egui::Color32::GRAY)
                .size(11.0),
        );
    }

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("生成并行度:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("后台线程数:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.worker_threads, 1..=4)
                .step_by(1.0)
                .text("rayon threads"),
        );
    });
    ui.label(
        egui::RichText::new("↑ 限制后台并行度，防止抢光 CPU 导致主线程顿帧；1=最流畅，4=最快")
            .color(egui::Color32::GRAY)
            .size(11.0),
    );
    ui.horizontal(|ui| {
        ui.label("并行 Chunk 数:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.worker_batch_chunks, 1..=16)
                .step_by(1.0)
                .text("chunk/batch"),
        );
    });
    ui.label(
        egui::RichText::new("↑ 数值越大并行度越高，但首屏延迟越大；1=完全串行")
            .color(egui::Color32::GRAY)
            .size(11.0),
    );
    ui.horizontal(|ui| {
        ui.label("快轨/帧:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.fast_track_max_per_frame, 1..=128)
                .step_by(1.0)
                .text("chunk"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("慢轨/帧:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_gen.slow_track_max_per_frame, 1..=64)
                .step_by(1.0)
                .text("chunk"),
        );
    });
    ui.label(
        egui::RichText::new("↑ 主线程每帧消费速度，直接决定区块柱出现快慢")
            .color(egui::Color32::GRAY)
            .size(11.0),
    );

    ui.add_space(8.0);
    ui.separator();
    ui.label(egui::RichText::new("地形噪声:").color(egui::Color32::WHITE));

    let noise = &mut game_state.config.terrain_noise;
    ui.horizontal(|ui| {
        ui.label("频率:");
        ui.add(
            egui::Slider::new(&mut noise.frequency, 0.001..=0.1)
                .logarithmic(true)
                .text(""),
        );
    });
    ui.horizontal(|ui| {
        ui.label("倍频:");
        ui.add(egui::Slider::new(&mut noise.lacunarity, 1.5..=3.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("衰减:");
        ui.add(egui::Slider::new(&mut noise.persistence, 0.1..=0.9).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("层数:");
        ui.add(
            egui::Slider::new(&mut noise.octaves, 1..=8)
                .step_by(1.0)
                .text("octaves"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("振幅:");
        ui.add(egui::Slider::new(&mut noise.amplitude, 0.5..=2.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("种子:");
        ui.add(
            egui::Slider::new(&mut noise.seed, 0..=10_000)
                .step_by(1.0)
                .text(""),
        );
        if ui.button("🎲").clicked() {
            noise.seed = rand::random::<u32>() % 10_001;
        }
    });

    ui.add_space(8.0);
    if ui.button("应用并重生成").clicked() {
        *world_type_change = Some(game_state.world_type);
    }
}

fn help_tab(ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("操作指南").color(egui::Color32::WHITE));
    ui.separator();

    ui.label(
        egui::RichText::new("桌面端")
            .color(egui::Color32::LIGHT_GRAY)
            .strong(),
    );
    ui.label("• 点击画面锁定视角 | WASD 移动");
    ui.label("• 空格上升 | Shift 下降");
    ui.label("• 逗号键切换光标锁定");
    ui.label("• G 键切换区块边界显示");

    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("移动端")
            .color(egui::Color32::LIGHT_GRAY)
            .strong(),
    );
    ui.label("• 左下摇杆移动");
    ui.label("• 右半屏滑动视角");
    ui.label("• 点击 ☰ 打开设置面板");

    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("设置面板")
            .color(egui::Color32::LIGHT_GRAY)
            .strong(),
    );
    ui.label("• 游戏：时间、世界类型、移动速度");
    ui.label("• 显示：窗口模式、雾效、区块边界");
    ui.label("• 世界：世界尺寸、地形高度、重生成");
}
