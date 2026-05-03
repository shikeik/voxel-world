//! 字体配置 — 支持编译期切换中文字体族与默认字号。

/// 可选中文字体族。
#[allow(dead_code)]
pub enum FontFamily {
    /// 10px 比例像素字体（3.9MB，缝合像素风格，覆盖 GBK 11340+ 字符，适合游戏 HUD）。
    Pixel,
    /// 汉仪宋韵朗黑（3.7MB，清晰规范，适合 UI 面板）。
    HYSongYun,
}

/// UI + HUD 字体配置。
pub struct FontConfig {
    /// 主字体族。
    pub family: FontFamily,
    /// egui UI 默认字号（设置面板、按钮等）。
    pub ui_font_size: f32,
    /// HUD / 调试监视信息字号。
    #[allow(dead_code)]
    pub hud_font_size: f32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: FontFamily::HYSongYun,
            ui_font_size: DEFAULT_UI_FONT_SIZE,
            hud_font_size: DEFAULT_HUD_FONT_SIZE,
        }
    }
}

/// 默认 UI 字号（egui Body/TextStyle）。
pub const DEFAULT_UI_FONT_SIZE: f32 = 14.0;
/// 默认 HUD / 调试监视信息字号。
pub const DEFAULT_HUD_FONT_SIZE: f32 = 12.0;

/// 根据配置加载字体字节数据。
pub fn load_font_data(family: &FontFamily) -> Vec<u8> {
    match family {
        FontFamily::Pixel => {
            include_bytes!("../../../data/fonts/fusion-pixel-10px-proportional-zh_hans.ttf")
                .to_vec()
        }
        FontFamily::HYSongYun => {
            include_bytes!("../../../data/fonts/HYSongYunLangHeiW-1.ttf").to_vec()
        }
    }
}

/// 将配置应用到 egui Context（字体 + 默认字号）。
pub fn apply_font_config(ctx: &egui::Context, config: &FontConfig) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "main_font".to_owned(),
        egui::FontData::from_owned(load_font_data(&config.family)).into(),
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "main_font".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "main_font".to_owned());
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(config.ui_font_size, egui::FontFamily::Proportional),
    );
    ctx.set_style(style);
}
