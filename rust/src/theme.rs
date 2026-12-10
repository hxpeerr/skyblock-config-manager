use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Shadow, Stroke, TextStyle, Theme,
};

pub const BG: Color32 = Color32::from_rgb(0x10, 0x12, 0x17);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x14, 0x17, 0x1d);
pub const CARD: Color32 = Color32::from_rgb(0x18, 0x1c, 0x23);
pub const CARD_ALT: Color32 = Color32::from_rgb(0x1c, 0x20, 0x28);
pub const FIELD: Color32 = Color32::from_rgb(0x12, 0x15, 0x1a);
pub const RAISED: Color32 = Color32::from_rgb(0x23, 0x28, 0x32);
pub const HOVER: Color32 = Color32::from_rgb(0x2b, 0x31, 0x3c);
pub const PRESSED: Color32 = Color32::from_rgb(0x33, 0x3a, 0x46);
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x21, 0x26, 0x2f);
pub const LINE: Color32 = Color32::from_rgb(0x25, 0x2a, 0x33);
pub const LINE_STRONG: Color32 = Color32::from_rgb(0x32, 0x38, 0x44);
pub const FG: Color32 = Color32::from_rgb(0xe8, 0xeb, 0xf0);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa2, 0xb0);
pub const DIM: Color32 = Color32::from_rgb(0x62, 0x6a, 0x78);
pub const ACCENT: Color32 = Color32::from_rgb(0x5c, 0xd3, 0xaa);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x76, 0xe0, 0xbc);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x4a, 0xbd, 0x96);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x07, 0x1a, 0x13);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x19, 0x33, 0x2c);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x8b, 0x7e);
pub const WARN: Color32 = Color32::from_rgb(0xf4, 0xc3, 0x6c);
pub const LINK: Color32 = Color32::from_rgb(0x82, 0xb9, 0xff);

pub const RADIUS: u8 = 7;

const BOLD: &str = "bold";

pub fn bold() -> FontFamily {
    FontFamily::Name(BOLD.into())
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(bold())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    strong(text).size(size).color(FG)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).color(MUTED)
}

pub fn caption(text: &str) -> RichText {
    strong(text.to_uppercase()).size(11.0).color(DIM).extra_letter_spacing(0.7)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.otf"))));
    fonts.font_data.insert("Inter-SemiBold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.otf"))));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let regular: Vec<String> = std::iter::once("Inter".to_string()).chain(fallback.iter().cloned()).chain(["Hack".to_string()]).collect();
    let heavy: Vec<String> = std::iter::once("Inter-SemiBold".to_string()).chain(regular.iter().cloned()).collect();
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(bold(), heavy);
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::new(20.0, bold())),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, LINE_STRONG);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(120) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(100) };
        v.extreme_bg_color = FIELD;
        v.text_edit_bg_color = Some(FIELD);
        v.faint_bg_color = CARD_ALT;
        v.code_bg_color = RAISED;
        v.hyperlink_color = LINK;
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;
        v.selection.bg_fill = ACCENT_SOFT;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
        let radius = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, FG);
        w.noninteractive.corner_radius = radius;
        for (state, fill, line) in [
            (&mut w.inactive, RAISED, LINE_STRONG),
            (&mut w.hovered, HOVER, Color32::from_rgb(0x41, 0x49, 0x57)),
            (&mut w.active, PRESSED, Color32::from_rgb(0x4a, 0x53, 0x62)),
            (&mut w.open, HOVER, LINE_STRONG),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.5, FG);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size = egui::vec2(40.0, 30.0);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.window_margin = Margin::same(20);
        s.spacing.combo_height = 320.0;
    });
}
