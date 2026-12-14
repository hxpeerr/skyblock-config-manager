use super::*;

pub(super) fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn many(n: usize, word: &str) -> String {
    format!("{} {word}{}", thousands(n), if n == 1 { "" } else { "s" })
}

pub(super) fn edit_text(v: &Value) -> String {
    struct Spaced;
    impl serde_json::ser::Formatter for Spaced {
        fn begin_array_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_key<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
            w.write_all(b": ")
        }
    }
    match v {
        Value::Array(_) | Value::Object(_) => {
            let mut buf = Vec::new();
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, Spaced);
            serde::Serialize::serialize(v, &mut ser).ok();
            String::from_utf8(buf).unwrap_or_default()
        }
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        other => py_str(other),
    }
}

pub(super) fn truncated(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

pub(super) fn cell_painter(ui: &egui::Ui, pad: f32) -> (egui::Painter, Rect) {
    let cell = ui.max_rect().expand2(vec2(pad, 0.0));
    let clip = Rect::from_x_y_ranges(cell.x_range(), ui.clip_rect().y_range());
    (egui::Painter::new(ui.ctx().clone(), ui.layer_id(), clip), cell)
}

pub(super) fn row_line(ui: &egui::Ui, pad: f32) {
    let (painter, cell) = cell_painter(ui, pad);
    painter.hline(cell.x_range(), cell.bottom() - 0.5, Stroke::new(1.0, pal().line));
}

pub(super) fn head_cell(ui: &mut egui::Ui, text: &str, pad: f32) {
    let (painter, cell) = cell_painter(ui, pad);
    painter.hline(cell.x_range(), cell.bottom() - 0.5, Stroke::new(1.0, pal().line_strong));
    ui.label(RichText::new(text).size(12.5).color(pal().dim));
}

pub(super) fn count_cell(ui: &mut egui::Ui, n: Option<usize>) {
    let text = match n {
        None => RichText::new("—").color(pal().dim),
        Some(0) => RichText::new("0").color(pal().dim),
        Some(n) => strong(n.to_string()).color(pal().bad),
    };
    ui.label(text);
}

pub(super) fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(pal().card)
        .stroke(Stroke::new(1.0, pal().line_strong))
        .corner_radius(12)
        .inner_margin(Margin::same(24))
        .shadow(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: pal().shadow })
}

pub(super) fn on_off(v: &Value) -> String {
    match v {
        Value::Bool(b) => (if *b { "On" } else { "Off" }).into(),
        other => fmt(other, 40),
    }
}

pub(super) fn value_text(v: &Value, dim: bool) -> RichText {
    match v {
        Value::Bool(b) => RichText::new(on_off(v)).color(if dim { pal().dim } else if *b { pal().fg } else { pal().muted }),
        other => RichText::new(fmt(other, 80)).color(if dim { pal().dim } else { pal().fg }),
    }
}

pub(super) fn status_cell(ui: &mut egui::Ui, s: &Setting, edited: bool) {
    if s.locked {
        w::icon(ui, Icon::Lock, 12.0, pal().dim);
        ui.add(egui::Label::new(RichText::new("Locked").color(pal().dim)).selectable(false))
            .on_hover_text("Debug setting, so it can't be edited.");
    } else if let Some(rec) = s.rec.as_ref().filter(|_| s.is_conflict()) {
        let text = RichText::new(format!("Should be {}", on_off(rec))).color(pal().bad);
        ui.add(egui::Label::new(text).truncate().selectable(false))
            .on_hover_text("Click Use recommended, or Resolve conflicts to fix every conflict at once.");
    } else if edited {
        ui.add(egui::Label::new(RichText::new("Unsaved").color(pal().accent_fg)).selectable(false));
    }
}
