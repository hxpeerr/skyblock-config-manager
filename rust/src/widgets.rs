use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, FontId, Galley, IntoAtoms, Painter, Pos2, Rect, Response, RichText, Role,
    Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo,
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
    Moon,
    Undo,
    Redo,
    Chevron,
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
        Icon::Undo | Icon::Redo => {
            let flip = |x: f32| if icon == Icon::Redo { 16.0 - x } else { x };
            p.add(Shape::line([(6.0, 9.3), (2.7, 6.0), (6.0, 2.7)].iter().map(|&(x, y)| at(flip(x), y)).collect(), line));
            let mut path = vec![at(flip(2.7), 6.0)];
            path.extend((0..=16).map(|i| {
                let a = (-90.0 + 180.0 * i as f32 / 16.0).to_radians();
                at(flip(9.7 + 3.7 * a.cos()), 9.7 + 3.7 * a.sin())
            }));
            path.push(at(flip(7.3), 13.4));
            p.add(Shape::line(path, line));
        }
        Icon::Chevron => {
            p.add(Shape::line(vec![at(4.0, 6.0), at(8.0, 10.0), at(12.0, 6.0)], line));
        }
        Icon::Moon => {
            let (r, ri, d) = (5.8 * s, 4.6 * s, 4.4 * s);
            let c0 = at(8.4, 7.6);
            let theta = -std::f32::consts::FRAC_PI_4;
            let c1 = c0 + vec2(theta.cos(), theta.sin()) * d;
            let a = (r * r - ri * ri + d * d) / (2.0 * d);
            let alpha = (a / r).clamp(-1.0, 1.0).acos();
            let beta = (r * alpha.sin()).atan2(a - d);
            let tau = std::f32::consts::TAU;
            let point = |c: Pos2, radius: f32, angle: f32| c + vec2(angle.cos(), angle.sin()) * radius;
            let mut moon: Vec<Pos2> = (0..=24).map(|i| point(c0, r, theta + alpha + (tau - 2.0 * alpha) * i as f32 / 24.0)).collect();
            moon.extend((1..24).map(|i| point(c1, ri, theta + (tau - beta) - (tau - 2.0 * beta) * i as f32 / 24.0)));
            p.add(Shape::closed_line(moon, line));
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
        for (state, fill) in [(&mut w.inactive, pal().accent), (&mut w.hovered, pal().accent_hover), (&mut w.active, pal().accent_pressed)] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.5, pal().on_accent);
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

pub fn icon_button(ui: &mut Ui, icon: Icon, enabled: bool, label: &str) -> Response {
    let atom = egui::Atom::paint(vec2(14.0, 14.0), move |ui, args| paint_icon(ui.painter(), args.rect, icon, args.fallback_text_color));
    let resp = secondary(ui, enabled, atom);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    resp
}

pub fn truncated(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

pub fn menu_entry(ui: &mut Ui, name: &str, detail: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(6), pal().hover);
        }
        let width = rect.width() - 20.0;
        let top = truncated(ui, name, FontId::proportional(14.0), pal().fg, width);
        let bottom = truncated(ui, detail, FontId::proportional(12.0), pal().dim, width);
        let y = rect.center().y - (top.size().y + 2.0 + bottom.size().y) / 2.0;
        let below = y + top.size().y + 2.0;
        ui.painter().galley(pos2(rect.left() + 10.0, y), top, pal().fg);
        ui.painter().galley(pos2(rect.left() + 10.0, below), bottom, pal().dim);
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, name));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (w, h): (f32, f32) = (30.0, 17.0);
    let font = TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, pal().fg);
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
        let off = if resp.hovered() { pal().switch_off_hover } else { pal().switch_off };
        let p = ui.painter();
        p.rect_filled(track, CornerRadius::same((h / 2.0) as u8), off.lerp_to_gamma(pal().accent, t));
        let x = egui::lerp((track.left() + h / 2.0)..=(track.right() - h / 2.0), t);
        p.circle_filled(pos2(x, track.center().y), h / 2.0 - 3.0, pal().knob.lerp_to_gamma(pal().on_accent, t));
        let color = if !enabled { pal().dim } else if resp.hovered() { pal().fg } else { pal().muted };
        p.galley(pos2(track.right() + gap, rect.center().y - galley.size().y / 2.0), galley, color);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn mini_switch(p: &Painter, rect: Rect, on: bool, dim: bool, hovered: bool) {
    let (w, h): (f32, f32) = (24.0, 14.0);
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - h / 2.0), vec2(w, h));
    let fill = match (on, dim) {
        (true, false) => if hovered { pal().accent_hover } else { pal().accent },
        (true, true) => pal().accent.gamma_multiply(0.4),
        (false, false) => if hovered { pal().switch_off_hover } else { pal().switch_off },
        (false, true) => pal().line,
    };
    p.rect_filled(track, CornerRadius::same((h / 2.0) as u8), fill);
    let x = if on { track.right() - h / 2.0 } else { track.left() + h / 2.0 };
    let knob = if on { pal().on_accent } else if dim { pal().dim } else { pal().knob };
    p.circle_filled(pos2(x, track.center().y), h / 2.0 - 2.5, knob);
}

pub fn nav_item(ui: &mut Ui, icon: Icon, label: &str, selected: bool, badge: Option<(String, Color32)>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(8), pal().nav_selected);
        } else if hovered {
            p.rect_filled(rect, CornerRadius::same(8), pal().nav_hover);
        }
        let color = if selected { pal().accent_fg } else if hovered { pal().fg } else { pal().muted };
        paint_icon(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), icon, color);
        let text_color = if selected || hovered { pal().fg } else { pal().muted };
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

pub fn theme_switch(ui: &mut Ui, dark: &mut bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if resp.clicked() {
        *dark = !*dark;
        resp.mark_changed();
    }
    let value = *dark;
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, true, value, "Dark mode"));
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        if hovered {
            p.rect_filled(rect, CornerRadius::same(8), pal().nav_hover);
        }
        let color = if hovered { pal().fg } else { pal().muted };
        paint_icon(p, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(15.0, 15.0)), Icon::Moon, color);
        let galley = p.layout_no_wrap("Dark mode".to_string(), FontId::proportional(14.0), color);
        p.galley(pos2(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0), galley, color);
        let t = ui.ctx().animate_bool_responsive(resp.id, value);
        let (w, h): (f32, f32) = (28.0, 16.0);
        let track = Rect::from_min_size(pos2(rect.right() - 10.0 - w, rect.center().y - h / 2.0), vec2(w, h));
        let off = if hovered { pal().switch_off_hover } else { pal().switch_off };
        p.rect_filled(track, CornerRadius::same((h / 2.0) as u8), off.lerp_to_gamma(pal().accent, t));
        let x = egui::lerp((track.left() + h / 2.0)..=(track.right() - h / 2.0), t);
        p.circle_filled(pos2(x, track.center().y), h / 2.0 - 3.0, pal().knob.lerp_to_gamma(pal().on_accent, t));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn area_item(ui: &mut Ui, label: &str, selected: bool, live: bool, conflicts: usize) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        if selected {
            p.rect_filled(rect, CornerRadius::same(7), pal().selected);
        } else if hovered {
            p.rect_filled(rect, CornerRadius::same(7), pal().row_hover);
        }
        let color = if selected || (live && hovered) { pal().fg } else if live { pal().text2 } else { pal().dim };
        let galley = p.layout_no_wrap(label.to_string(), FontId::proportional(14.0), color);
        p.galley(pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0), galley, color);
        if conflicts > 0 {
            let count = p.layout_no_wrap(conflicts.to_string(), FontId::new(12.5, bold()), pal().bad);
            p.galley(pos2(rect.right() - 12.0 - count.size().x, rect.center().y - count.size().y / 2.0), count, pal().bad);
        }
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let id = ui.scope_id().with(("search", hint));
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused { Stroke::new(1.0, pal().accent_fg) } else { Stroke::new(1.0, pal().line_strong) };
    egui::Frame::new()
        .fill(pal().field)
        .stroke(stroke)
        .corner_radius(RADIUS)
        .inner_margin(egui::Margin { left: 9, right: 6, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_height(ui.spacing().interact_size.y - 2.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icon(ui, Icon::Search, 14.0, if focused { pal().accent_fg } else { pal().dim });
                let room = if text.is_empty() { 0.0 } else { 26.0 };
                let edit = egui::TextEdit::singleline(text)
                    .id(id)
                    .hint_text(RichText::new(hint).color(pal().dim))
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
