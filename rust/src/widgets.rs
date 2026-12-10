use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, FontId, IntoAtoms, Painter, Pos2, Rect, Response, RichText, Role, Sense,
    Shape, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo,
};

use crate::theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Grid,
    Sliders,
    Shared,
    Unique,
    Download,
    Search,
    Close,
    Lock,
}

pub fn paint_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 16.0;
    let c = rect.center();
    let at = |x: f32, y: f32| pos2(c.x + (x - 8.0) * s, c.y + (y - 8.0) * s);
    let line = Stroke::new((1.5 * s).max(1.2), color);
    let arc = |center: Pos2, r: f32, from: f32, to: f32| -> Vec<Pos2> {
        (0..=24)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 24.0).to_radians();
                pos2(center.x + r * a.cos(), center.y + r * a.sin())
            })
            .collect()
    };
    match icon {
        Icon::Grid => {
            for (x, y) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                let r = Rect::from_min_max(at(x, y), at(x + 5.0, y + 5.0));
                p.rect_stroke(r, CornerRadius::same((1.5 * s) as u8), line, StrokeKind::Middle);
            }
        }
        Icon::Sliders => {
            for (y, knob) in [(4.0, 10.5), (8.0, 5.0), (12.0, 11.0)] {
                p.line_segment([at(2.0, y), at(14.0, y)], line);
                p.circle_filled(at(knob, y), 2.2 * s, color);
            }
        }
        Icon::Shared => {
            p.circle_stroke(at(6.0, 8.0), 4.3 * s, line);
            p.circle_stroke(at(10.0, 8.0), 4.3 * s, line);
        }
        Icon::Unique => {
            p.circle_stroke(at(8.0, 8.0), 5.6 * s, line);
            p.circle_filled(at(8.0, 8.0), 2.1 * s, color);
        }
        Icon::Download => {
            p.line_segment([at(8.0, 2.0), at(8.0, 10.0)], line);
            p.add(Shape::line(vec![at(4.6, 6.8), at(8.0, 10.2), at(11.4, 6.8)], line));
            p.add(Shape::line(vec![at(2.5, 10.5), at(2.5, 13.5), at(13.5, 13.5), at(13.5, 10.5)], line));
        }
        Icon::Search => {
            p.circle_stroke(at(7.0, 7.0), 4.6 * s, line);
            p.line_segment([at(10.4, 10.4), at(14.0, 14.0)], line);
        }
        Icon::Close => {
            p.line_segment([at(4.0, 4.0), at(12.0, 12.0)], line);
            p.line_segment([at(12.0, 4.0), at(4.0, 12.0)], line);
        }
        Icon::Lock => {
            let body = Rect::from_min_max(at(3.5, 7.2), at(12.5, 14.0));
            p.rect_stroke(body, CornerRadius::same((1.6 * s) as u8), line, StrokeKind::Middle);
            let mut shackle = vec![at(5.6, 7.2)];
            shackle.extend(arc(at(8.0, 5.0), 2.4 * s, 180.0, 360.0));
            shackle.push(at(10.4, 7.2));
            p.add(Shape::line(shackle, line));
        }
    }
}

pub fn icon(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui.painter(), rect, icon, color);
    }
    resp
}

pub fn primary(ui: &mut Ui, enabled: bool, atoms: impl IntoAtoms<'static>) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (state, fill) in [(&mut w.inactive, ACCENT), (&mut w.hovered, ACCENT_HOVER), (&mut w.active, ACCENT_PRESSED)] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.5, ON_ACCENT);
        }
        let resp = ui.add_enabled(enabled, egui::Button::new(atoms));
        if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
    })
    .inner
}

pub fn secondary(ui: &mut Ui, enabled: bool, atoms: impl IntoAtoms<'static>) -> Response {
    let resp = ui.add_enabled(enabled, egui::Button::new(atoms));
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (w, h): (f32, f32) = (30.0, 17.0);
    let font = TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, FG);
    let gap = if label.is_empty() { 0.0 } else { 9.0 };
    let size = vec2(w + gap + galley.size().x, h.max(galley.size().y).max(ui.spacing().interact_size.y));
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, value, label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, value);
        let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - h / 2.0), vec2(w, h));
        let off = if resp.hovered() { Color32::from_rgb(0x46, 0x4e, 0x5c) } else { LINE_STRONG };
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same((h / 2.0) as u8), off.lerp_to_gamma(ACCENT, t));
        let x = egui::lerp((track.left() + h / 2.0)..=(track.right() - h / 2.0), t);
        p.circle_filled(pos2(x, track.center().y), h / 2.0 - 3.0, FG.lerp_to_gamma(ON_ACCENT, t));
        let color = if !enabled { DIM } else if resp.hovered() { FG } else { MUTED };
        p.galley(pos2(track.right() + gap, rect.center().y - galley.size().y / 2.0), galley, color);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn mini_switch(p: &Painter, rect: Rect, on: bool, dim: bool, hovered: bool) {
    let (w, h): (f32, f32) = (24.0, 14.0);
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - h / 2.0), vec2(w, h));
    let fill = match (on, dim) {
        (true, false) => if hovered { ACCENT_HOVER } else { ACCENT },
        (true, true) => ACCENT.gamma_multiply(0.4),
        (false, false) => if hovered { Color32::from_rgb(0x46, 0x4e, 0x5c) } else { LINE_STRONG },
        (false, true) => LINE,
    };
    p.rect_filled(track, CornerRadius::same((h / 2.0) as u8), fill);
    let x = if on { track.right() - h / 2.0 } else { track.left() + h / 2.0 };
    let knob = if on { ON_ACCENT } else if dim { DIM } else { FG };
    p.circle_filled(pos2(x, track.center().y), h / 2.0 - 2.5, knob);
}

pub fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool, badge: Option<(String, Color32)>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(8), RAISED);
        } else if hovered {
            p.rect_filled(rect, CornerRadius::same(8), ROW_HOVER);
        }
        let color = if selected { ACCENT } else if hovered { FG } else { MUTED };
        paint_icon(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), icon, color);
        let text_color = if selected || hovered { FG } else { MUTED };
        let galley = p.layout_no_wrap(label.to_string(), FontId::proportional(14.0), text_color);
        p.galley(pos2(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0), galley, text_color);
        if let Some((text, color)) = badge {
            let badge = p.layout_no_wrap(text, FontId::new(12.5, bold()), color);
            p.galley(pos2(rect.right() - 12.0 - badge.size().x, rect.center().y - badge.size().y / 2.0), badge, color);
        }
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn area_item(ui: &mut Ui, label: &str, selected: bool, live: bool, conflicts: usize) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(7), RAISED);
        } else if hovered {
            p.rect_filled(rect, CornerRadius::same(7), ROW_HOVER);
        }
        let color = if selected || (live && hovered) { FG } else if live { Color32::from_rgb(0xc2, 0xc8, 0xd2) } else { DIM };
        let galley = p.layout_no_wrap(label.to_string(), FontId::proportional(14.0), color);
        p.galley(pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, color);
        if conflicts > 0 {
            let count = p.layout_no_wrap(conflicts.to_string(), FontId::new(12.5, bold()), BAD);
            p.galley(pos2(rect.right() - 12.0 - count.size().x, rect.center().y - count.size().y / 2.0), count, BAD);
        }
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let id = ui.scope_id().with(("search", hint));
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused { Stroke::new(1.0, ACCENT) } else { Stroke::new(1.0, LINE_STRONG) };
    egui::Frame::new()
        .fill(FIELD)
        .stroke(stroke)
        .corner_radius(RADIUS)
        .inner_margin(egui::Margin { left: 9, right: 6, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_height(ui.spacing().interact_size.y - 2.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icon(ui, Icon::Search, 14.0, if focused { ACCENT } else { DIM });
                let room = if text.is_empty() { 0.0 } else { 26.0 };
                let edit = egui::TextEdit::singleline(text)
                    .id(id)
                    .hint_text(RichText::new(hint).color(DIM))
                    .frame(egui::Frame::NONE)
                    .align(egui::Align2::LEFT_CENTER)
                    .desired_width(width - 40.0 - room);
                let resp = ui.add(edit);
                if !text.is_empty() {
                    let clear = egui::Atom::paint(vec2(12.0, 12.0), |ui, args| paint_icon(ui.painter(), args.rect, Icon::Close, args.fallback_text_color));
                    let clear = ui.add(egui::Button::new(clear).frame_when_inactive(false).min_size(vec2(22.0, 22.0)));
                    if clear.on_hover_text("Clear the search").clicked() {
                        text.clear();
                    }
                }
                resp
            })
            .inner
        })
        .inner
}

pub fn empty_state(ui: &mut Ui, headline: &str, detail: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).max(20.0));
        ui.label(title(headline, 16.0));
        if !detail.is_empty() {
            ui.label(muted(detail));
        }
    });
}
