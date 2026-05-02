//! Settings UI — egui settings 面板内容。

use vw_core::WorldType;
use vw_game::GameState;
use vw_render_wgpu::WgpuRenderer;

/// Settings 面板总宽度（包含左右 margin）
pub const SETTINGS_PANEL_WIDTH: f32 = 310.0;

pub fn settings_contents(
    ui: &mut egui::Ui,
    game_state: &mut GameState,
    renderer: &mut WgpuRenderer,
    world_type_change: &mut Option<WorldType>,
    settings_open: &mut bool,
) {
    ui.horizontal(|ui| {
        ui.heading(
            egui::RichText::new("Settings").color(egui::Color32::WHITE),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("×").clicked() {
                *settings_open = false;
                game_state.cursor_locked = true;
            }
        });
    });
    ui.separator();
    ui.label(
        egui::RichText::new(format!("Time: {:.1}h", game_state.day_night.time_of_day))
            .color(egui::Color32::LIGHT_GRAY),
    );

    ui.add_space(4.0);
    ui.label(
        egui::RichText::new("World Type:").color(egui::Color32::WHITE),
    );
    ui.horizontal(|ui| {
        let current = game_state.world_type;
        let flat_active = current == WorldType::Flat;
        let nature_active = current == WorldType::Nature;
        if ui
            .selectable_label(flat_active, egui::RichText::new("Flat").color(egui::Color32::WHITE))
            .clicked()
            && !flat_active
        {
            *world_type_change = Some(WorldType::Flat);
        }
        if ui
            .selectable_label(nature_active, egui::RichText::new("Nature").color(egui::Color32::WHITE))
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
            egui::RichText::new("Chunk Boundaries (G)").color(egui::Color32::WHITE),
        )
        .changed()
    {
        renderer.set_show_chunk_boundaries(show_chunk);
    }

    // ---- Movement speed ----
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Move Speed:");
        ui.add(egui::Slider::new(&mut game_state.config.move_speed, 1.0..=30.0).text("blocks/s"));
    });

    // ---- Fog distance sliders ----
    ui.separator();
    ui.label(egui::RichText::new("Fog:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("Near:");
        ui.add(egui::Slider::new(&mut game_state.config.fog_near, 5.0..=200.0).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Far: ");
        ui.add(egui::Slider::new(&mut game_state.config.fog_far, 20.0..=800.0).text(""));
    });

    // ---- World generation settings ----
    ui.separator();
    ui.label(egui::RichText::new("World Gen:").color(egui::Color32::WHITE));
    ui.horizontal(|ui| {
        ui.label("Chunks X:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cx, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Chunks Z:");
        ui.add(egui::Slider::new(&mut game_state.config.world_cz, 1..=64).text(""));
    });
    ui.horizontal(|ui| {
        ui.label("Height:");
        ui.add(egui::Slider::new(&mut game_state.config.world_height_blocks, 32..=512).step_by(16.0).text("blocks"));
    });
    ui.horizontal(|ui| {
        ui.label("Max Terrain:");
        ui.add(egui::Slider::new(&mut game_state.config.max_terrain_height, 16..=400).text("blocks"));
    });
    if ui.button("Apply & Regenerate").clicked() {
        game_state.start_regenerate(game_state.world_type);
        renderer.clear_chunk_meshes();
    }
}
