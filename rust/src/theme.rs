use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Shadow, Stroke, Style, TextStyle,
    Theme, ThemePreference,
};

pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card_alt: Color32,
    pub field: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub row_hover: Color32,
    pub selected: Color32,
    pub nav_hover: Color32,
    pub nav_selected: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub line_hover: Color32,
    pub line_active: Color32,
    pub fg: Color32,
    pub text2: Color32,
    pub muted: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub on_accent: Color32,
    pub accent_fg: Color32,
    pub accent_soft: Color32,
    pub switch_off: Color32,
    pub switch_off_hover: Color32,
    pub knob: Color32,
    pub bad: Color32,
    pub warn: Color32,
    pub link: Color32,
    pub shadow: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

static DARK: Palette = Palette {
    bg: rgb(0x111318),
    sidebar: rgb(0x16181d),
    card: rgb(0x1b1e24),
    card_alt: rgb(0x1f2229),
    field: rgb(0x0e1014),
    raised: rgb(0x23262d),
    hover: rgb(0x2b2f37),
    pressed: rgb(0x343842),
    row_hover: rgb(0x1a1d22),
    selected: rgb(0x22262e),
    nav_hover: rgb(0x1e2127),
    nav_selected: rgb(0x252930),
    line: rgb(0x23262d),
    line_strong: rgb(0x30343c),
    line_hover: rgb(0x3e434d),
    line_active: rgb(0x4a505b),
    fg: rgb(0xeceef2),
    text2: rgb(0xc4c8d0),
    muted: rgb(0x9ba1ac),
    dim: rgb(0x6c727d),
    accent: rgb(0x3a6bf0),
    accent_hover: rgb(0x4a78f7),
    accent_pressed: rgb(0x3260dc),
    on_accent: rgb(0xffffff),
    accent_fg: rgb(0x80a6ff),
    accent_soft: rgb(0x1d2b4c),
    switch_off: rgb(0x3a3f49),
    switch_off_hover: rgb(0x484e59),
    knob: rgb(0xeceef2),
    bad: rgb(0xff7b72),
    warn: rgb(0xe3b341),
    link: rgb(0x80a6ff),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 130),
};

static LIGHT: Palette = Palette {
    bg: rgb(0xffffff),
    sidebar: rgb(0xf6f7f9),
    card: rgb(0xffffff),
    card_alt: rgb(0xf6f7f9),
    field: rgb(0xffffff),
    raised: rgb(0xffffff),
    hover: rgb(0xf2f4f7),
    pressed: rgb(0xe7eaef),
    row_hover: rgb(0xf6f7f9),
    selected: rgb(0xeef1f6),
    nav_hover: rgb(0xeceef2),
    nav_selected: rgb(0xe5e8ee),
    line: rgb(0xe9ebef),
    line_strong: rgb(0xd5d9e0),
    line_hover: rgb(0xc3c8d1),
    line_active: rgb(0xb1b7c1),
    fg: rgb(0x16181d),
    text2: rgb(0x353a42),
    muted: rgb(0x565c67),
    dim: rgb(0x747a85),
    accent: rgb(0x2f62e8),
    accent_hover: rgb(0x2756d6),
    accent_pressed: rgb(0x214bc0),
    on_accent: rgb(0xffffff),
    accent_fg: rgb(0x2456d8),
    accent_soft: rgb(0xd9e5fd),
    switch_off: rgb(0xcbd0d8),
    switch_off_hover: rgb(0xbac0ca),
    knob: rgb(0xffffff),
    bad: rgb(0xcf222e),
    warn: rgb(0x9a6700),
    link: rgb(0x2456d8),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 38),
};

static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

pub fn pal() -> &'static Palette {
    if LIGHT_MODE.load(Ordering::Relaxed) { &LIGHT } else { &DARK }
}

pub fn sync(ctx: &egui::Context) {
    LIGHT_MODE.store(ctx.theme() == Theme::Light, Ordering::Relaxed);
}

pub fn is_dark() -> bool {
    !LIGHT_MODE.load(Ordering::Relaxed)
}

pub fn preference(saved: Option<&str>) -> ThemePreference {
    match saved {
        Some("light") => ThemePreference::Light,
        Some("dark") => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

pub const RADIUS: u8 = 7;

const BOLD: &str = "bold";

pub fn bold() -> FontFamily {
    FontFamily::Name(BOLD.into())
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(bold())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    strong(text).size(size).color(pal().fg)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(pal().muted)
}

pub fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).color(pal().muted)
}

pub fn caption(text: &str) -> RichText {
    strong(text.to_uppercase()).size(11.0).color(pal().dim).extra_letter_spacing(0.7)
}

pub fn install(ctx: &egui::Context, saved: Option<&str>) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.otf"))));
    fonts.font_data.insert("Inter-SemiBold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.otf"))));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let regular: Vec<String> = std::iter::once("Inter".to_string()).chain(fallback.iter().cloned()).chain(["Hack".to_string()]).collect();
    let heavy: Vec<String> = std::iter::once("Inter-SemiBold".to_string()).chain(regular.iter().cloned()).collect();
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(bold(), heavy);
    ctx.set_fonts(fonts);
    ctx.options_mut(|o| o.fallback_theme = Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |s| style(s, &DARK, true));
    ctx.style_mut_of(Theme::Light, |s| style(s, &LIGHT, false));
    ctx.set_theme(preference(saved));
    sync(ctx);
}

fn style(s: &mut Style, p: &Palette, dark: bool) {
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Heading, FontId::new(20.0, bold())),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    let v = &mut s.visuals;
    v.dark_mode = dark;
    v.override_text_color = None;
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.line_strong);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: p.shadow.gamma_multiply(0.8) };
    v.extreme_bg_color = p.field;
    v.text_edit_bg_color = Some(p.field);
    v.faint_bg_color = p.card_alt;
    v.code_bg_color = p.selected;
    v.hyperlink_color = p.link;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.bad;
    v.weak_text_color = Some(p.dim);
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent_fg);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent_fg);
    let radius = CornerRadius::same(RADIUS);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.fg);
    w.noninteractive.corner_radius = radius;
    for (state, fill, line) in [
        (&mut w.inactive, p.raised, p.line_strong),
        (&mut w.hovered, p.hover, p.line_hover),
        (&mut w.active, p.pressed, p.line_active),
        (&mut w.open, p.hover, p.line_strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.5, p.fg);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    s.spacing.item_spacing = egui::vec2(8.0, 8.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size = egui::vec2(40.0, 30.0);
    s.spacing.menu_margin = Margin::same(6);
    s.spacing.window_margin = Margin::same(20);
    s.spacing.combo_height = 320.0;
}
