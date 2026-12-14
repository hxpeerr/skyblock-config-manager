use super::*;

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

pub(super) fn shown_value(v: &Value) -> String {
    if v.is_boolean() { on_off(v) } else { fmt(v, 80) }
}

pub(super) fn value_text(v: &Value, dim: bool) -> RichText {
    match v {
        Value::Bool(b) => RichText::new(on_off(v)).color(if dim { pal().dim } else if *b { pal().fg } else { pal().muted }),
        other => RichText::new(fmt(other, 80)).color(if dim { pal().dim } else { pal().fg }),
    }
}

pub(super) fn status_cell(ui: &mut egui::Ui, s: &Setting, edited: bool, new: bool) {
    if s.locked {
        w::icon(ui, Icon::Lock, 12.0, pal().dim);
        ui.add(egui::Label::new(RichText::new("Locked").color(pal().dim)).selectable(false));
    } else if let Some(rec) = s.rec.as_ref().filter(|_| s.is_conflict()) {
        let text = RichText::new(format!("Should be {}", on_off(rec))).color(pal().bad);
        ui.add(egui::Label::new(text).truncate().show_tooltip_when_elided(false).selectable(false));
    } else if edited {
        ui.add(egui::Label::new(RichText::new("Unsaved").color(pal().accent_fg)).selectable(false));
    } else if new {
        ui.add(egui::Label::new(RichText::new("New").color(pal().muted)).selectable(false));
    }
}

pub(super) fn setting_tip(ui: &mut egui::Ui, ws: &Workspace, about: Option<&str>, uid: usize, new: bool) {
    egui::Frame::new().inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| tip_lines(ui, ws, about, uid, new));
}

fn tip_lines(ui: &mut egui::Ui, ws: &Workspace, about: Option<&str>, uid: usize, new: bool) {
    let s = &ws.settings[uid];
    let name = ws.mods[s.m].name.as_str();
    ui.set_max_width(380.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.label(strong(&*s.label).color(pal().fg));
    if let Some(about) = about {
        ui.label(RichText::new(about).color(pal().fg));
    }
    if !s.value.is_boolean() {
        ui.label(muted(format!("Value: {}", fmt(&s.value, 200))));
    }
    ui.add_space(4.0);
    let path = &ws.files[s.cf].path;
    let file = match ws.folder.as_deref().and_then(|f| Some((f.file_name()?, path.strip_prefix(f).ok()?))) {
        Some((folder, rel)) => format!("{}/{}", folder.to_string_lossy(), rel.to_string_lossy()),
        None => path.to_string_lossy().into_owned(),
    }
    .replace('\\', "/");
    ui.label(small(format!("{name} › {}", s.key)).color(pal().dim));
    ui.label(small(file).color(pal().dim));
    if let Some(f) = s.feature.map(|fi| &ws.features[fi]) {
        let others: Vec<&str> = f.switches.keys().map(String::as_str).filter(|&m| m != name).collect();
        let kept = match f.winner.as_deref() {
            Some(w) if w == name => format!("Kept on here and off in {}.", and_list(&others)),
            Some(w) => format!("Kept on in {w}, so it should be off here."),
            None if s.rec.is_none() => "Left as is in every mod.".to_string(),
            None => "Off in every mod.".to_string(),
        };
        ui.add_space(4.0);
        ui.label(small(format!("Shared: {} › {}, also in {}.", f.area, f.name, and_list(&others))));
        ui.label(small(kept));
    }
    let mut status = Vec::new();
    if s.locked {
        status.push(("Debug setting, so it can't be edited.".to_string(), pal().dim));
    }
    if let Some(rec) = s.rec.as_ref().filter(|_| s.is_conflict()) {
        status.push((format!("Should be {}. Click Use recommended, or Resolve conflicts to fix every conflict at once.", on_off(rec)), pal().bad));
    }
    if let Some(old) = ws.changed.get(&uid) {
        status.push((format!("Not saved yet. It was {} when loaded.", shown_value(old)), pal().accent_fg));
    }
    if new {
        status.push(("New: this setting wasn't in the file the last time the app opened this folder.".to_string(), pal().muted));
    }
    if !status.is_empty() {
        ui.add_space(4.0);
    }
    for (text, color) in status {
        ui.label(RichText::new(text).size(12.0).color(color));
    }
}
