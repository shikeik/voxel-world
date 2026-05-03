//! 设置 UI —— egui 设置面板内容。

use vw_core::WorldType;
use vw_game::GameState;
use vw_render_wgpu::WgpuRenderer;

/// 设置面板总宽度（包含左右 margin）
pub const SETTINGS_PANEL_WIDTH: f32 = 350.0;

pub fn settings_contents(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    world_type_change: &mut Option<WorldType>,
    settings_open: &mut bool,
) {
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
    ui.label(
        egui::RichText::new(format!("时间: {:.1}h", game_state.day_night.time_of_day))
            .color(egui::Color32::LIGHT_GRAY),
    );

    ui.add_space(4.0);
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

    ui.add_space(4.0);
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

    // ---- 移动速度 ----
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("移动速度:");
        ui.add(egui::Slider::new(&mut game_state.config.move_speed, 1.0..=30.0).text("blocks/s"));
    });

    // ---- 窗口模式 ----
    ui.separator();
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
            if ui.selectable_label(active, egui::RichText::new(label).color(egui::Color32::WHITE)).clicked() && !active {
                game_state.config.window_mode = mode;
            }
        }
    });

    // ---- 雾效距离 ----
    ui.separator();
    ui.label(egui::RichText::new("雾效:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("近:");
        ui.add(egui::Slider::new(&mut game_state.config.fog_near, 5.0..=200.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("远: ");
        ui.add(egui::Slider::new(&mut game_state.config.fog_far, 20.0..=800.0).text(""));
    });

    // ---- 世界生成设置 ----
    ui.separator();
    ui.label(egui::RichText::new("世界生成:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("X 方向区块:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cx, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Z 方向区块:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cz, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("高度:");
        ui.add(
            egui::Slider::new(&mut game_state.config.world_height_blocks, 32..=512)
                .step_by(16.0)
                .text("blocks"),
        );
    });
    ui.horizontal(|ui| {
        ui.label("最大地形高度:");
        ui.add(
            egui::Slider::new(&mut game_state.config.max_terrain_height, 16..=400).text("blocks"),
        );
    });
    if ui.button("应用并重生成").clicked() {
        game_state.start_regenerate(game_state.world_type);
        renderer.clear_chunk_meshes();
    }
}
