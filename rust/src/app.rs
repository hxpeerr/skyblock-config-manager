use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, pos2, vec2, Align, Color32, CursorIcon, FontId, Id, Key, Layout, Margin, Rect, RichText, Sense, Stroke, TextureHandle};
use egui_extras::{Column, TableBuilder};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use scm::features::{self, FeatureSet, Source};
use scm::instance;
use scm::prefs;
use scm::selfupdate::{self, Block, Progress, Release, Span};
use scm::text::{fmt, plural};
use scm::updates;
use scm::value::{parse_value, py_str, type_name};
use scm::versions::State;
use scm::workspace::{Counts, Setting, Workspace};
use scm::{APP_TITLE, OFF};

use crate::theme::*;
use crate::widgets::{self as w, Icon};

const FOLLOW: &str = "Area choice";
const OFF_LABEL: &str = "Off in every mod";
const ALL: &str = "All";
const FEATURES_EVERY: u64 = 6 * 3600;
const SIDEBAR_WIDTH: f32 = 200.0;

pub fn run() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_inner_size([1160.0, 760.0])
        .with_min_inner_size([920.0, 560.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(APP_TITLE, options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

fn icon_image(at_least: u32) -> Option<ico::IconImage> {
    let dir = ico::IconDir::read(std::io::Cursor::new(include_bytes!("../../packaging/icon.ico"))).ok()?;
    let entries = dir.entries();
    let entry = entries
        .iter()
        .filter(|e| e.width() >= at_least)
        .min_by_key(|e| e.width())
        .or_else(|| entries.iter().max_by_key(|e| e.width()))?;
    entry.decode().ok()
}

fn window_icon() -> Option<egui::IconData> {
    let image = icon_image(u32::MAX)?;
    Some(egui::IconData { rgba: image.rgba_data().to_vec(), width: image.width(), height: image.height() })
}

fn brand_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let image = icon_image(128)?;
    let color = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.rgba_data());
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    Some(ctx.load_texture("brand", color, options))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn many(n: usize, word: &str) -> String {
    format!("{} {word}{}", thousands(n), if n == 1 { "" } else { "s" })
}

fn edit_text(v: &Value) -> String {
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

fn truncated(ui: &egui::Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.painter().layout_job(job)
}

fn cell_painter(ui: &egui::Ui, pad: f32) -> (egui::Painter, Rect) {
    let cell = ui.max_rect().expand2(vec2(pad, 0.0));
    let clip = Rect::from_x_y_ranges(cell.x_range(), ui.clip_rect().y_range());
    (egui::Painter::new(ui.ctx().clone(), ui.layer_id(), clip), cell)
}

fn row_line(ui: &egui::Ui, pad: f32) {
    let (painter, cell) = cell_painter(ui, pad);
    painter.hline(cell.x_range(), cell.bottom() - 0.5, Stroke::new(1.0, pal().line));
}

fn head_cell(ui: &mut egui::Ui, text: &str, pad: f32) {
    let (painter, cell) = cell_painter(ui, pad);
    painter.hline(cell.x_range(), cell.bottom() - 0.5, Stroke::new(1.0, pal().line_strong));
    ui.label(RichText::new(text).size(12.5).color(pal().dim));
}

fn count_cell(ui: &mut egui::Ui, n: Option<usize>) {
    let text = match n {
        None => RichText::new("—").color(pal().dim),
        Some(0) => RichText::new("0").color(pal().dim),
        Some(n) => strong(n.to_string()).color(pal().bad),
    };
    ui.label(text);
}

fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(pal().card)
        .stroke(Stroke::new(1.0, pal().line_strong))
        .corner_radius(12)
        .inner_margin(Margin::same(24))
        .shadow(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: pal().shadow })
}

fn on_off(v: &Value) -> String {
    match v {
        Value::Bool(b) => (if *b { "On" } else { "Off" }).into(),
        other => fmt(other, 40),
    }
}

fn value_text(v: &Value, dim: bool) -> RichText {
    match v {
        Value::Bool(b) => RichText::new(on_off(v)).color(if dim { pal().dim } else if *b { pal().fg } else { pal().muted }),
        other => RichText::new(fmt(other, 80)).color(if dim { pal().dim } else { pal().fg }),
    }
}

fn status_cell(ui: &mut egui::Ui, s: &Setting, edited: bool) {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Priorities,
    Shared,
    Unique,
    AppUpdates,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Shared,
    Unique,
}

#[derive(Default)]
struct ListView {
    query: String,
    group: String,
    only_bad: bool,
    selected: Option<usize>,
    rows: Vec<usize>,
    built: Option<(u64, String, String, bool)>,
}

struct EditState {
    uid: usize,
    text: String,
    error: String,
    focus: bool,
}

enum Then {
    Load(String),
    Quit,
    Save,
    SaveWhileRunning,
    Restart(PathBuf),
}

enum Dialog {
    Confirm { title: String, text: String, then: Then },
    Error { title: String, text: String },
}

enum Msg {
    Updates { version: String, result: Result<IndexMap<String, (String, State)>, String> },
    Features { manual: bool, result: Result<(String, FeatureSet), String> },
    Release(Result<Release, String>),
    Installed(Result<PathBuf, String>),
}

enum Action {
    Load(String),
    Browse,
    Resolve(Option<String>),
    Save,
    SetVersion(String),
    CheckUpdates,
    AutoFeatures(bool),
    SetPriority(String, String),
    SetOverride(String, Option<String>),
    Area(String),
    Select(Kind, usize),
    Edit(usize),
    UseRecommended(usize),
    CheckApp,
    InstallApp,
    RestartApp,
    OpenReleasePage,
}

pub struct App {
    ws: Workspace,
    prefs: Map<String, Value>,
    path_text: String,
    tab: Tab,
    status: String,
    activity: Vec<String>,
    shared: ListView,
    unique: ListView,
    area: String,
    edit: Option<EditState>,
    dialog: Option<Dialog>,
    actions: Vec<Action>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    checking: bool,
    fetching_features: bool,
    pending_set: Option<Arc<FeatureSet>>,
    generation: u64,
    counts: Counts,
    allow_close: bool,
    ctx: egui::Context,
    release: Option<Release>,
    release_error: Option<String>,
    checking_app: bool,
    checked_app: bool,
    download: Option<Arc<Progress>>,
    installed: Option<PathBuf>,
    install_error: Option<String>,
    brand: Option<TextureHandle>,
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        let prefs = prefs::load_prefs();
        crate::theme::install(ctx, prefs.get("theme").and_then(Value::as_str));
        if let Ok(exe) = std::env::current_exe() {
            std::thread::spawn(move || selfupdate::cleanup(&exe));
        }
        let (set, notes) = features::choose(prefs::user_features_file().as_deref(), prefs::feature_cache_file().as_deref());
        let gv = prefs
            .get("game_version")
            .and_then(Value::as_str)
            .filter(|v| set.game_versions.iter().any(|g| g == v))
            .map(str::to_string)
            .unwrap_or_else(|| set.default_game_version.clone());
        let ws = Workspace::new(Arc::new(set), prefs::string_map(&prefs, "priority"), prefs::string_map(&prefs, "overrides"), &gv);
        let (tx, rx) = channel();
        let area = ws.set.areas[0].clone();
        let mut app = App {
            ws, prefs, path_text: String::new(), tab: Tab::Overview, status: String::new(), activity: Vec::new(),
            shared: ListView { group: ALL.into(), ..Default::default() },
            unique: ListView { group: ALL.into(), ..Default::default() }, area, edit: None, dialog: None,
            actions: Vec::new(), tx, rx, checking: false, fetching_features: false, pending_set: None, generation: 0,
            counts: Default::default(), allow_close: false, ctx: ctx.clone(), release: None, release_error: None,
            checking_app: false, checked_app: false, download: None, installed: None, install_error: None,
            brand: brand_texture(ctx),
        };
        for n in notes {
            app.log(&n);
        }
        app.log(&format!("Using {}.", app.ws.set.describe()));
        let hint = app.prefs.get("config_dir").and_then(Value::as_str).unwrap_or("").to_string();
        match prefs::detect_config_dir(&[hint], &app.ws.set) {
            Some(folder) => app.load_now(&folder.to_string_lossy()),
            None => app.say("Choose your Minecraft config folder to begin."),
        }
        app.check_features(false);
        app
    }

    fn say(&mut self, msg: &str) {
        self.status = msg.to_string();
    }

    fn set_dark(&mut self, dark: bool) {
        self.prefs.insert("theme".into(), Value::String(if dark { "dark" } else { "light" }.into()));
        prefs::save_prefs(&self.prefs);
        self.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        self.ctx.request_repaint();
    }

    fn log(&mut self, msg: &str) {
        self.activity.push(format!("{}  {msg}", chrono::Local::now().format("%H:%M:%S")));
    }

    fn note(&mut self, msg: &str) {
        self.say(msg);
        self.log(msg);
    }

    fn changed(&mut self) {
        self.generation += 1;
        self.counts = self.ws.conflicts();
    }

    fn auto_features(&self) -> bool {
        self.prefs.get("auto_update_features").and_then(Value::as_bool).unwrap_or(true)
    }

    fn remember(&mut self) {
        self.prefs.insert("priority".into(), serde_json::to_value(&self.ws.priority).unwrap_or_default());
        self.prefs.insert("overrides".into(), serde_json::to_value(&self.ws.overrides).unwrap_or_default());
        prefs::save_prefs(&self.prefs);
    }

    fn load(&mut self, folder: &str) {
        let folder = folder.trim().trim_matches('"').to_string();
        if folder.is_empty() {
            return self.say("Choose your Minecraft config folder to begin.");
        }
        if !self.ws.changed.is_empty() {
            self.dialog = Some(Dialog::Confirm {
                title: "Unsaved changes".into(),
                text: "Reloading discards your unsaved changes. Continue?".into(),
                then: Then::Load(folder),
            });
            return;
        }
        self.load_now(&folder);
    }

    fn load_now(&mut self, folder: &str) {
        let t0 = Instant::now();
        if let Some(set) = self.pending_set.take() {
            self.ws.set_feature_set(set);
            self.changed();
            self.log(&format!("Now using {}.", self.ws.set.describe()));
        }
        if let Err(e) = self.ws.load(&PathBuf::from(folder)) {
            self.dialog = Some(Dialog::Error { title: "Can't open folder".into(), text: e });
            return;
        }
        self.edit = None;
        let folder = self.ws.folder.clone().unwrap_or_default();
        self.follow_instance_version(&folder);
        self.path_text = folder.to_string_lossy().into_owned();
        self.prefs.insert("config_dir".into(), Value::String(self.path_text.clone()));
        self.remember();
        self.ws.attach_installed();
        let mut lines = Vec::new();
        for m in self.ws.mods.values() {
            for err in &m.errors {
                lines.push(format!("{}: could not read {err}", m.name));
            }
        }
        let auto: Vec<String> = self.ws.mods.values().filter(|m| m.loaded() && m.auto).map(|m| m.name.clone()).collect();
        if !auto.is_empty() {
            lines.push(format!("Found {} on its own: {}. Their settings are on the Unique tab; they aren't compared with other mods.",
                               plural(auto.len(), "more Hypixel SkyBlock mod"), auto.join(", ")));
        }
        let locked = self.ws.settings.iter().filter(|s| s.locked).count();
        if locked > 0 {
            lines.push(format!("Locked {}: they're shown in gray and can't be edited.", plural(locked, "debug setting")));
        }
        let layout = self.ws.settings.iter().filter(|s| s.layout && !s.shared).count();
        if layout > 0 {
            lines.push(format!("Left {} out of the Unique tab: HUD positions and scales are easier to set in each mod's own editor.",
                               plural(layout, "HUD position or scale setting")));
        }
        for l in lines {
            self.log(&l);
        }
        for view in [&mut self.shared, &mut self.unique] {
            view.selected = None;
            view.built = None;
        }
        if !self.ws.choices.contains_key(&self.area) {
            if let Some(first) = self.ws.choices.keys().next() {
                self.area = first.clone();
            }
        }
        self.changed();
        let found = self.ws.mods.values().filter(|m| m.loaded()).count();
        self.note(&format!("Loaded {} settings from {} in {:.2}s.", thousands(self.ws.settings.len()),
                           plural(found, "mod"), t0.elapsed().as_secs_f64()));
    }

    fn apply(&mut self, uid: usize, value: Value) {
        match self.ws.set_value(uid, value) {
            Ok(()) => {
                let s = &self.ws.settings[uid];
                let shown = if s.value.is_boolean() { on_off(&s.value) } else { fmt(&s.value, 80) };
                let msg = format!("{} › {} set to {shown}. Not saved yet.", s.mod_name, s.label);
                self.changed();
                self.say(&msg);
            }
            Err(e) => self.say(&e),
        }
    }

    fn edit_setting(&mut self, uid: usize) {
        let s = &self.ws.settings[uid];
        if s.locked {
            let msg = format!("{} › {} is a debug setting, so it can't be edited.", s.mod_name, s.label);
            return self.say(&msg);
        }
        if let Value::Bool(b) = s.value {
            return self.apply(uid, Value::Bool(!b));
        }
        self.edit = Some(EditState { uid, text: edit_text(&s.value), error: String::new(), focus: true });
    }

    fn resolve(&mut self, area: Option<String>) {
        let n = self.ws.resolve(area.as_deref(), None);
        if n == 0 {
            return self.say("No conflicts to resolve.");
        }
        self.changed();
        let at = area.map(|a| format!(" in {a}")).unwrap_or_default();
        self.note(&format!("Applied {}{at}. Save to keep them.", plural(n, "recommended value")));
    }

    fn save(&mut self) {
        if self.ws.dirty_files().is_empty() {
            return self.say("Nothing to save.");
        }
        if self.ws.folder.as_deref().is_some_and(instance::game_running) {
            self.dialog = Some(Dialog::Confirm {
                title: "Minecraft is running".into(),
                text: "Minecraft is running from this folder. Mods save their settings again when the game closes, which can undo these changes.\n\nClose the game first, then save. Save anyway?"
                    .into(),
                then: Then::SaveWhileRunning,
            });
            return;
        }
        self.save_checked();
    }

    fn save_checked(&mut self) {
        let files = self.ws.dirty_files();
        let folder = self.ws.folder.clone().unwrap_or_default();
        let risky: Vec<String> = files
            .iter()
            .map(|&f| &self.ws.files[f])
            .filter(|cf| cf.comments && !cf.warned)
            .map(|cf| cf.path.strip_prefix(&folder).unwrap_or(&cf.path).to_string_lossy().replace('\\', "/"))
            .collect();
        if !risky.is_empty() {
            self.dialog = Some(Dialog::Confirm {
                title: "Comments will be removed".into(),
                text: format!("These files contain comments, which can't be kept when saving:\n\n  {}\n\nA backup of each original is kept. Save anyway?",
                              risky.join("\n  ")),
                then: Then::Save,
            });
            return;
        }
        self.save_now();
    }

    fn save_now(&mut self) {
        for f in self.ws.dirty_files() {
            self.ws.files[f].warned = true;
        }
        let (saved, errors) = self.ws.save();
        self.changed();
        if !saved.is_empty() {
            self.log(&format!("Saved {}: {}. Originals are kept as .bak_* files.", plural(saved.len(), "file"), saved.join(", ")));
            if let [one] = saved.as_slice() {
                self.say(&format!("Saved {one}. The original is kept as a .bak_* file."));
            } else {
                self.say(&format!("Saved {}; see Activity for the list. Originals are kept as .bak_* files.", plural(saved.len(), "file")));
            }
        }
        if !errors.is_empty() {
            for e in &errors {
                self.log(&format!("Could not save {e}"));
            }
            self.dialog = Some(Dialog::Error { title: "Some files weren't saved".into(), text: errors.join("\n") });
        }
    }

    fn follow_instance_version(&mut self, folder: &Path) {
        let Some((version, source)) = instance::game_version(folder) else { return };
        if !self.ws.set.game_versions.contains(&version) {
            self.log(&format!("This instance runs Minecraft {version} (from {source}), which the mod list doesn't cover yet. Setting names and mod update checks still use {}.", self.ws.game_version));
        } else if version != self.ws.game_version {
            self.prefs.insert("game_version".into(), Value::String(version.clone()));
            self.ws.set_game_version(&version);
            self.log(&format!("This instance runs Minecraft {version} (from {source}), so setting names and mod update checks now use it."));
        }
    }

    fn set_game_version(&mut self, version: String) {
        if version == self.ws.game_version {
            return;
        }
        self.prefs.insert("game_version".into(), Value::String(version.clone()));
        prefs::save_prefs(&self.prefs);
        for m in self.ws.mods.values_mut() {
            m.latest = None;
        }
        self.ws.set_game_version(&version);
        if !self.ws.choices.contains_key(&self.area) {
            if let Some(first) = self.ws.choices.keys().next() {
                self.area = first.clone();
            }
        }
        self.changed();
        self.note(&format!("Minecraft {version} selected: setting names and Check for mod updates now follow it."));
    }

    fn check_updates(&mut self) {
        let jars: IndexMap<String, (String, PathBuf)> = self
            .ws
            .mods
            .values()
            .filter_map(|m| Some((m.name.clone(), (m.installed.clone()?, m.jar.clone()?))))
            .collect();
        self.check_features(true);
        if jars.is_empty() {
            return self.say("No mod jars found next to the config folder (../mods).");
        }
        let version = self.ws.game_version.clone();
        let set = Arc::clone(&self.ws.set);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.checking = true;
        self.say(&format!("Checking Modrinth and CurseForge for Fabric {version} builds…"));
        std::thread::spawn(move || {
            let result = updates::update_status(&jars, &version, &set);
            let _ = tx.send(Msg::Updates { version, result });
            ctx.request_repaint();
        });
    }

    fn check_features(&mut self, manual: bool) {
        if !self.auto_features() || self.fetching_features || matches!(self.ws.set.source, Source::UserFile(_)) {
            return;
        }
        let last = self.prefs.get("features_checked").and_then(Value::as_u64).unwrap_or(0);
        if !manual && now_secs().saturating_sub(last) < FEATURES_EVERY {
            return;
        }
        self.fetching_features = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Features { manual, result: updates::fetch_features() });
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Updates { version, result } => self.got_updates(version, result),
                Msg::Features { manual, result } => self.got_features(manual, result),
                Msg::Release(result) => self.got_release(result),
                Msg::Installed(result) => self.got_installed(result),
            }
        }
    }

    fn got_updates(&mut self, version: String, result: Result<IndexMap<String, (String, State)>, String>) {
        self.checking = false;
        if version != self.ws.game_version {
            let msg = format!("That check was for Minecraft {version}. Click Check for mod updates again for {}.", self.ws.game_version);
            return self.say(&msg);
        }
        let results = match result {
            Ok(r) => r,
            Err(e) => {
                self.log(&format!("Update check failed: {e}"));
                return self.say("Update check failed; see Activity.");
            }
        };
        for (name, r) in &results {
            if let Some(m) = self.ws.mods.get_mut(name) {
                m.latest = Some(r.clone());
            }
        }
        let new: Vec<&str> = results.iter().filter(|(_, (_, s))| *s == State::New).map(|(n, _)| n.as_str()).collect();
        let failed: Vec<&str> = results.iter().filter(|(_, (_, s))| *s == State::Failed).map(|(n, _)| n.as_str()).collect();
        let mut parts = Vec::new();
        if !new.is_empty() {
            parts.push(format!("Updates available for {}.", new.join(", ")));
        }
        if !failed.is_empty() {
            parts.push(format!("Couldn't check {}; try again later.", failed.join(", ")));
        }
        let msg = if parts.is_empty() { format!("Everything installed is up to date for Fabric {version}.") } else { parts.join(" ") };
        self.note(&msg);
    }

    fn got_features(&mut self, manual: bool, result: Result<(String, FeatureSet), String>) {
        self.fetching_features = false;
        self.prefs.insert("features_checked".into(), Value::from(now_secs()));
        prefs::save_prefs(&self.prefs);
        let (text, set) = match result {
            Ok(x) => x,
            Err(e) => return self.log(&format!("Couldn't check for a newer mod list: {e}")),
        };
        let current = self.pending_set.as_ref().map_or(self.ws.set.revision, |p| p.revision);
        if set.revision <= current {
            if manual {
                self.log(&format!("The mod list is up to date (revision {current})."));
            }
            return;
        }
        let saved_at = prefs::save_feature_cache(&text).unwrap_or_default();
        let set = Arc::new(FeatureSet { source: Source::Downloaded(saved_at), ..set });
        let revision = set.revision;
        if self.ws.changed.is_empty() {
            let folder = self.ws.folder.clone();
            self.pending_set = Some(set);
            match folder {
                Some(f) => self.load_now(&f.to_string_lossy()),
                None => {
                    let set = self.pending_set.take().expect("just set");
                    self.ws.set_feature_set(set);
                }
            }
            if !self.ws.set.game_versions.contains(&self.ws.game_version) {
                let v = self.ws.set.default_game_version.clone();
                self.set_game_version(v);
            }
            self.note(&format!("Updated the mod list to revision {revision}."));
        } else {
            self.pending_set = Some(set);
            self.log(&format!("Downloaded a newer mod list (revision {revision}). It's used the next time you load or reload the folder."));
        }
    }

    fn check_app(&mut self) {
        if self.checking_app {
            return;
        }
        self.checking_app = true;
        self.checked_app = true;
        self.release_error = None;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Release(selfupdate::latest_release()));
            ctx.request_repaint();
        });
    }

    fn got_release(&mut self, result: Result<Release, String>) {
        self.checking_app = false;
        match result {
            Ok(r) => {
                let msg = if r.is_newer_than(scm::VERSION) {
                    format!("Version {} of the app is available on the App updates tab.", r.version())
                } else {
                    format!("You have the latest version of the app ({}).", scm::VERSION)
                };
                self.say(&msg);
                self.release = Some(r);
            }
            Err(e) => {
                self.log(&format!("Couldn't check for app updates: {e}"));
                self.release_error = Some(e);
                self.say("Couldn't check for app updates; see the App updates tab.");
            }
        }
    }

    fn install_app(&mut self) {
        let Some(release) = self.release.clone() else { return };
        let Some(asset) = release.asset(selfupdate::asset_name()).cloned() else { return };
        let Ok(exe) = std::env::current_exe() else {
            self.install_error = Some("couldn't find where the app is".into());
            return;
        };
        let progress = Arc::new(Progress::default());
        self.download = Some(Arc::clone(&progress));
        self.install_error = None;
        let tmp = selfupdate::download_path(&exe);
        let version = release.version().to_string();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let result = selfupdate::download(&asset, &tmp, &progress).and_then(|()| selfupdate::install(&tmp, &exe, &version));
            if result.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            let _ = tx.send(Msg::Installed(result));
            ctx.request_repaint();
        });
        self.say(&format!("Downloading version {}…", release.version()));
    }

    fn got_installed(&mut self, result: Result<PathBuf, String>) {
        self.download = None;
        match result {
            Ok(target) => {
                let v = self.release.as_ref().map(|r| r.version().to_string()).unwrap_or_default();
                self.installed = Some(target);
                self.note(&format!("Updated to version {v}. Restart the app to use it."));
            }
            Err(e) => {
                self.log(&format!("Couldn't update the app: {e}"));
                self.install_error = Some(e);
                self.say("Couldn't update the app; see the App updates tab.");
            }
        }
    }

    fn restart_app(&mut self) {
        let Some(target) = self.installed.clone() else { return };
        if !self.ws.changed.is_empty() {
            self.dialog = Some(Dialog::Confirm {
                title: "Unsaved changes".into(),
                text: format!("Restart and discard {}?", plural(self.ws.changed.len(), "unsaved change")),
                then: Then::Restart(target),
            });
            return;
        }
        self.restart_now(&target);
    }

    fn restart_now(&mut self, target: &Path) {
        match selfupdate::restart(target) {
            Ok(()) => {
                self.allow_close = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.dialog = Some(Dialog::Error {
                    title: "Couldn't restart".into(),
                    text: format!("{e}. Close the app and open it again to use the new version."),
                });
            }
        }
    }

    fn run_actions(&mut self) {
        for action in std::mem::take(&mut self.actions) {
            match action {
                Action::Load(folder) => self.load(&folder),
                Action::Browse => {
                    let start = if self.path_text.is_empty() { prefs::home().unwrap_or_default() } else { PathBuf::from(&self.path_text) };
                    if let Some(p) = rfd::FileDialog::new().set_title("Select your Minecraft config folder").set_directory(start).pick_folder() {
                        self.load(&p.to_string_lossy());
                    }
                }
                Action::Resolve(area) => self.resolve(area),
                Action::Save => self.save(),
                Action::SetVersion(v) => self.set_game_version(v),
                Action::CheckUpdates => self.check_updates(),
                Action::AutoFeatures(on) => {
                    self.prefs.insert("auto_update_features".into(), Value::Bool(on));
                    prefs::save_prefs(&self.prefs);
                    if on {
                        self.check_features(true);
                    }
                    self.note(if on { "The mod list will be kept up to date." } else { "The mod list won't be updated." });
                }
                Action::SetPriority(area, m) => {
                    self.ws.set_priority(&area, &m);
                    self.remember();
                    self.changed();
                    self.note(&format!("{m} now has priority for {area}."));
                }
                Action::SetOverride(key, m) => {
                    self.ws.set_override(&key, m.as_deref());
                    self.remember();
                    self.changed();
                    let name = self.ws.features.iter().find(|f| f.key == key).map_or(key.clone(), |f| f.name.clone());
                    let what = match m.as_deref() {
                        None => "follows the area choice.".to_string(),
                        Some(OFF) => "off in every mod.".to_string(),
                        Some(m) => format!("uses {m}."),
                    };
                    self.note(&format!("{name}: {what}"));
                }
                Action::Area(a) => self.area = a,
                Action::Select(kind, uid) => self.view(kind).selected = Some(uid),
                Action::Edit(uid) => self.edit_setting(uid),
                Action::CheckApp => self.check_app(),
                Action::InstallApp => self.install_app(),
                Action::RestartApp => self.restart_app(),
                Action::OpenReleasePage => {
                    let page = self.release.as_ref().map_or_else(selfupdate::release_page, |r| r.page.clone());
                    selfupdate::open_in_browser(&page);
                }
                Action::UseRecommended(uid) => {
                    if let Some(rec) = self.ws.settings[uid].rec.clone().filter(|_| self.ws.settings[uid].is_conflict()) {
                        self.apply(uid, rec);
                    }
                }
            }
        }
    }

    fn view(&mut self, kind: Kind) -> &mut ListView {
        match kind {
            Kind::Shared => &mut self.shared,
            Kind::Unique => &mut self.unique,
        }
    }

    fn total_conflicts(&self) -> (usize, usize) {
        let all: usize = self.counts.0.values().sum();
        let shared: usize = self.counts.1.values().sum();
        (shared, all.saturating_sub(shared))
    }

    fn page(&self) -> (&'static str, String) {
        match self.tab {
            Tab::Overview => {
                let sub = if self.ws.folder.is_some() {
                    let found = self.ws.mods.values().filter(|m| m.loaded()).count();
                    format!("{} · {} settings · Minecraft {}", plural(found, "mod"), thousands(self.ws.settings.len()), self.ws.game_version)
                } else {
                    "Choose your Minecraft config folder to begin.".into()
                };
                ("Overview", sub)
            }
            Tab::Priorities => ("Priorities", "Pick the mod that keeps each shared feature switched on.".into()),
            Tab::Shared => ("Shared settings", "Settings for features that more than one of your mods has.".into()),
            Tab::Unique => ("Unique settings", "Settings that only one of your mods has.".into()),
            Tab::AppUpdates => ("App updates", format!("You have version {}.", scm::VERSION)),
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_space(6.0);
            if let Some(tex) = &self.brand {
                ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), vec2(30.0, 30.0))));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(title("SkyBlock", 14.0));
                ui.label(small("Config Manager"));
            });
        });
        ui.add_space(24.0);
        let (shared_bad, unique_bad) = self.total_conflicts();
        let count = |n: usize| (n > 0).then(|| (n.to_string(), pal().bad));
        let newer = self.release.as_ref().is_some_and(|r| r.is_newer_than(scm::VERSION));
        let app_badge = if self.installed.is_some() {
            Some(("Restart".to_string(), pal().accent_fg))
        } else if newer {
            Some(("New".to_string(), pal().warn))
        } else {
            None
        };
        let items = [
            (Tab::Overview, Icon::Grid, "Overview", None),
            (Tab::Priorities, Icon::Sliders, "Priorities", count(shared_bad)),
            (Tab::Shared, Icon::Shared, "Shared", None),
            (Tab::Unique, Icon::Unique, "Unique", count(unique_bad)),
            (Tab::AppUpdates, Icon::Download, "App updates", app_badge),
        ];
        ui.spacing_mut().item_spacing.y = 2.0;
        for (tab, icon, label, badge) in items {
            let hint = badge.as_ref().map(|_| match tab {
                Tab::Priorities => format!("{} in shared settings", plural(shared_bad, "conflict")),
                Tab::Unique => format!("{} in unique settings", plural(unique_bad, "conflict")),
                _ if self.installed.is_some() => "Restart the app to use the new version.".to_string(),
                _ => "A new version of the app is available.".to_string(),
            });
            let mut resp = w::nav_item(ui, icon, label, self.tab == tab, badge);
            if let Some(hint) = hint {
                resp = resp.on_hover_text(hint);
            }
            if resp.clicked() {
                self.tab = tab;
                if tab == Tab::AppUpdates && !self.checked_app {
                    self.actions.push(Action::CheckApp);
                }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let mut dark = crate::theme::is_dark();
            let switch = w::theme_switch(ui, &mut dark).on_hover_text("Switch between the light and dark look. The app remembers your pick.");
            if switch.changed() {
                self.set_dark(dark);
            }
            ui.add_space(12.0);
            let mut picked = self.ws.game_version.clone();
            egui::ComboBox::from_id_salt("mc-version")
                .selected_text(RichText::new(&picked).color(pal().fg))
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for v in &self.ws.set.game_versions {
                        ui.selectable_value(&mut picked, v.clone(), v);
                    }
                })
                .response
                .on_hover_text("Setting names and mod update checks follow this version.");
            if picked != self.ws.game_version {
                self.actions.push(Action::SetVersion(picked));
            }
            ui.label(caption("Minecraft version"));
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        let (heading, sub) = self.page();
        let n = self.ws.changed.len();
        let (shared_bad, unique_bad) = self.total_conflicts();
        let bad = shared_bad + unique_bad;
        let shortcut = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::S));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save = if n > 0 { w::primary(ui, true, strong("Save changes")) } else { w::secondary(ui, false, "Save changes") };
                if save.on_hover_text(shortcut).clicked() {
                    self.actions.push(Action::Save);
                }
                let resolve = if n == 0 && bad > 0 && self.tab != Tab::AppUpdates {
                    w::primary(ui, true, strong("Resolve conflicts"))
                } else {
                    w::secondary(ui, bad > 0, "Resolve conflicts")
                };
                if resolve.on_hover_text("Set every conflicting setting to its recommended value.").clicked() {
                    self.actions.push(Action::Resolve(None));
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(egui::Label::new(title(heading, 22.0)).truncate());
                        ui.add(egui::Label::new(muted(sub)).truncate());
                    });
                });
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(20.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.ws.changed.len();
                if n > 0 {
                    ui.label(RichText::new(plural(n, "unsaved change")).size(13.0).color(pal().accent_fg));
                }
                if self.checking || self.checking_app || self.fetching_features || self.download.is_some() {
                    ui.add(egui::Spinner::new().size(13.0).color(pal().muted));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(muted(&self.status).size(13.0)).truncate());
                });
            });
        });
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        let loaded = self.ws.folder.is_some();
        ui.label(caption("Config folder"));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let reload = w::secondary(ui, !self.path_text.trim().is_empty(), "Reload");
                if reload.on_hover_text("Read the config files again.").clicked() {
                    self.actions.push(Action::Load(self.path_text.clone()));
                }
                let browse = if loaded { w::secondary(ui, true, "Browse…") } else { w::primary(ui, true, strong("Browse…")) };
                if browse.clicked() {
                    self.actions.push(Action::Browse);
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.path_text)
                        .hint_text(RichText::new("Paste the path to your Minecraft config folder").color(pal().dim))
                        .margin(vec2(10.0, 6.0))
                        .desired_width(ui.available_width()),
                );
                if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.actions.push(Action::Load(self.path_text.clone()));
                }
            });
        });
        ui.add_space(18.0);

        egui::Panel::bottom("activity")
            .resizable(true)
            .default_size(140.0)
            .size_range(84.0..=480.0)
            .frame(egui::Frame::new().inner_margin(Margin { top: 14, ..Default::default() }))
            .show(ui, |ui| {
                ui.label(caption("Activity"));
                egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for line in &self.activity {
                        let (time, text) = line.split_once("  ").unwrap_or(("", line.as_str()));
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            ui.label(RichText::new(time).monospace().size(12.0).color(pal().dim));
                            ui.add(egui::Label::new(RichText::new(text).size(13.0).color(pal().muted)).wrap());
                        });
                    }
                });
            });

        let names: Vec<String> = self.ws.set.mods.keys().cloned()
            .chain(self.ws.mods.values().filter(|m| m.auto).map(|m| m.name.clone()))
            .filter(|n| self.ws.mods.get(n).is_some_and(|m| m.loaded() || m.installed.is_some() || !m.errors.is_empty()))
            .collect();
        ui.horizontal(|ui| {
            ui.label(caption("Mods"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = format!("Looks on Modrinth and CurseForge for newer Fabric {} builds of the mods in your mods folder.", self.ws.game_version);
                if w::secondary(ui, loaded && !self.checking, "Check for mod updates").on_hover_text(hint).clicked() {
                    self.actions.push(Action::CheckUpdates);
                }
                if self.checking {
                    ui.add(egui::Spinner::new().size(14.0).color(pal().muted));
                }
            });
        });
        if names.is_empty() {
            let (head, text) = if loaded {
                ("No supported mods found", "None of the supported mods are in this config folder or the mods folder next to it.")
            } else {
                ("No folder loaded", "Choose your config folder above to see your mods.")
            };
            w::empty_state(ui, head, text);
            return;
        }
        self.mods_table(ui, &names);
    }

    fn mods_table(&self, ui: &mut egui::Ui, names: &[String]) {
        let by_mod = &self.counts.0;
        let folder = self.ws.folder.clone().unwrap_or_default();
        let pad = 6.0;
        let latest_title = format!("Latest for {}", self.ws.game_version);
        ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
        TableBuilder::new(ui)
            .id_salt("overview")
            .striped(false)
            .vscroll(true)
            .auto_shrink([false, true])
            .min_scrolled_height(80.0)
            .max_scroll_height(f32::INFINITY)
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::remainder().at_least(200.0).clip(true))
            .column(Column::exact(84.0))
            .column(Column::exact(116.0).clip(true))
            .column(Column::exact(168.0).clip(true))
            .header(30.0, |mut h| {
                for t in ["Mod", "Conflicts", "Installed", latest_title.as_str()] {
                    h.col(|ui| head_cell(ui, t, pad));
                }
            })
            .body(|body| {
                body.rows(50.0, names.len(), |mut row| {
                    let name = &names[row.index()];
                    let m = self.ws.mods.get(name);
                    let loaded = m.is_some_and(|m| m.loaded());
                    let auto = m.is_some_and(|m| m.auto);
                    let (detail, detail_color) = match m {
                        Some(m) if m.loaded() => {
                            let first = &self.ws.files[m.files[0]].path;
                            let mut rel = first.strip_prefix(&folder).unwrap_or(first).to_string_lossy().replace('\\', "/");
                            if m.files.len() > 1 {
                                rel = format!("{rel} +{} more", m.files.len() - 1);
                            }
                            let mut parts = vec![rel, many(m.settings.len(), "setting")];
                            if m.auto {
                                parts.push("not compared".into());
                            }
                            (parts.join("  ·  "), pal().dim)
                        }
                        Some(m) if !m.errors.is_empty() => (format!("Couldn't read {}", m.errors[0]), pal().bad),
                        _ => ("No config file found".into(), pal().dim),
                    };
                    row.col(|ui| {
                        row_line(ui, pad);
                        let rect = ui.max_rect();
                        let resp = ui.allocate_rect(rect, Sense::hover());
                        let top = truncated(ui, name, FontId::new(14.0, bold()), if loaded { pal().fg } else { pal().muted }, rect.width());
                        let bottom = truncated(ui, &detail, FontId::proportional(12.0), detail_color, rect.width());
                        let top_h = top.size().y;
                        let y = rect.center().y - (top_h + 2.0 + bottom.size().y) / 2.0;
                        ui.painter().galley(pos2(rect.left(), y), top, pal().fg);
                        ui.painter().galley(pos2(rect.left(), y + top_h + 2.0), bottom, detail_color);
                        if auto {
                            resp.on_hover_text("Found on its own. Its settings are on the Unique tab and aren't compared with other mods.");
                        }
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        count_cell(ui, loaded.then(|| by_mod.get(name).copied().unwrap_or(0)));
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        match m.and_then(|m| m.installed.clone()) {
                            Some(v) => ui.add(egui::Label::new(RichText::new(v).color(pal().fg)).truncate()),
                            None => ui.label(RichText::new("not installed").color(pal().dim)),
                        };
                    });
                    row.col(|ui| {
                        row_line(ui, pad);
                        let (text, color) = match m.and_then(|m| m.latest.clone()) {
                            None => ("—".to_string(), pal().dim),
                            Some((t, State::New)) => (t, pal().warn),
                            Some((t, State::Ok | State::Info)) => (t, pal().muted),
                            Some((t, State::Failed)) => (t, pal().bad),
                            Some((t, State::Missing)) => (t, pal().dim),
                        };
                        ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
                    });
                });
            });
    }

    fn priorities(&mut self, ui: &mut egui::Ui) {
        let (_, by_area, by_feature) = &self.counts;
        egui::Panel::left("areas")
            .resizable(false)
            .exact_size(188.0)
            .frame(egui::Frame::new().inner_margin(Margin { right: 12, ..Default::default() }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("areas-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for a in &self.ws.set.areas {
                        let live = self.ws.choices.contains_key(a);
                        let n = by_area.get(a).copied().unwrap_or(0);
                        if w::area_item(ui, a, *a == self.area, live, n).clicked() {
                            self.actions.push(Action::Area(a.clone()));
                        }
                    }
                });
            });

        egui::CentralPanel::default_margins()
            .frame(egui::Frame::new().inner_margin(Margin { left: 24, ..Default::default() }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let area = self.area.clone();
                    let feats = self.ws.live_features(Some(&area));
                    let n = by_area.get(&area).copied().unwrap_or(0);
                    let owner = self.ws.owner.get(&area).cloned().unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.label(title(&area, 18.0));
                            if feats.is_empty() {
                                ui.label(muted("Not compared yet"));
                            } else if n > 0 {
                                ui.label(RichText::new(plural(n, "conflict")).color(pal().bad));
                            } else {
                                ui.label(muted("No conflicts"));
                            }
                        });
                        if n > 0 {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let apply = w::secondary(ui, true, "Apply area");
                                if apply.on_hover_text("Set every conflicting setting in this area to its recommended value.").clicked() {
                                    self.actions.push(Action::Resolve(Some(area.clone())));
                                }
                            });
                        }
                    });
                    ui.add_space(12.0);
                    if feats.is_empty() {
                        let lead = if self.ws.folder.is_some() {
                            "None of your mods share a feature in this area."
                        } else {
                            "Load your config folder to see which features your mods share."
                        };
                        ui.label(muted(format!("{lead} A feature is compared once two of its mods are installed.")));
                        ui.add_space(14.0);
                        egui::Grid::new("tracked").num_columns(2).spacing([32.0, 10.0]).show(ui, |ui| {
                            ui.label(RichText::new("Feature").size(12.5).color(pal().dim));
                            ui.label(RichText::new("Mods").size(12.5).color(pal().dim));
                            ui.end_row();
                            for f in self.ws.set.features.iter().filter(|f| f.area == area) {
                                ui.label(RichText::new(&f.name).color(pal().muted));
                                ui.label(RichText::new(f.mods.iter().map(|(m, _)| m.as_str()).collect::<Vec<_>>().join(", ")).size(13.0).color(pal().dim));
                                ui.end_row();
                            }
                        });
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Keep on in").color(pal().muted));
                        let mut picked = owner.clone();
                        egui::ComboBox::from_id_salt(("owner", &area)).selected_text(strong(&picked).color(pal().fg)).width(200.0).show_ui(ui, |ui| {
                            for m in &self.ws.choices[&area] {
                                ui.selectable_value(&mut picked, m.clone(), m);
                            }
                        });
                        if picked != owner {
                            self.actions.push(Action::SetPriority(area.clone(), picked));
                        }
                    });
                    ui.add(egui::Label::new(small("Each feature below stays on in this mod and is turned off in your other mods. To change a single feature, pick a different mod in the Use column or turn it off everywhere.")).wrap());
                    ui.add_space(16.0);

                    let follow = format!("{FOLLOW} ({owner})");
                    let pad = 7.0;
                    let wide = ui.available_width() > 600.0;
                    ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
                    let mut table = TableBuilder::new(ui)
                        .id_salt(("features", &area))
                        .vscroll(false)
                        .striped(false)
                        .cell_layout(Layout::left_to_right(Align::Center))
                        .column(Column::remainder().at_least(130.0).clip(true))
                        .column(Column::exact(212.0));
                    if wide {
                        table = table.column(Column::remainder().at_least(100.0).clip(true));
                    }
                    let heads: &[&str] = if wide { &["Feature", "Use", "Turns off", "Conflicts"] } else { &["Feature", "Use", "Conflicts"] };
                    table
                        .column(Column::exact(72.0))
                        .header(30.0, |mut h| {
                            for t in heads {
                                h.col(|ui| head_cell(ui, t, pad));
                            }
                        })
                        .body(|body| {
                            body.rows(44.0, feats.len(), |mut row| {
                                let f = &self.ws.features[feats[row.index()]];
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    ui.add(egui::Label::new(RichText::new(&f.name).color(pal().fg)).truncate());
                                });
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    let current = match self.ws.overrides.get(&f.key) {
                                        Some(o) if o == OFF => OFF_LABEL.to_string(),
                                        Some(o) if f.switches.contains_key(o) => o.clone(),
                                        _ => follow.clone(),
                                    };
                                    let mut picked = current.clone();
                                    let shown = if current == OFF_LABEL {
                                        RichText::new(&picked).color(pal().muted)
                                    } else if current == follow {
                                        RichText::new(&picked).color(pal().fg)
                                    } else {
                                        strong(&picked).color(pal().accent_fg)
                                    };
                                    egui::ComboBox::from_id_salt(("use", &f.key)).selected_text(shown).width(204.0).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut picked, follow.clone(), &follow);
                                        for m in f.switches.keys() {
                                            ui.selectable_value(&mut picked, m.clone(), m);
                                        }
                                        ui.selectable_value(&mut picked, OFF_LABEL.to_string(), OFF_LABEL);
                                    });
                                    if picked != current {
                                        let choice = if picked == follow { None } else if picked == OFF_LABEL { Some(OFF.to_string()) } else { Some(picked) };
                                        self.actions.push(Action::SetOverride(f.key.clone(), choice));
                                    }
                                });
                                if wide {
                                    row.col(|ui| {
                                        row_line(ui, pad);
                                        let losers: Vec<&str> = f.switches.keys().filter(|m| Some(*m) != f.winner.as_ref()).map(String::as_str).collect();
                                        let text = if losers.is_empty() { "—".to_string() } else { losers.join(", ") };
                                        ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).truncate());
                                    });
                                }
                                row.col(|ui| {
                                    row_line(ui, pad);
                                    count_cell(ui, Some(by_feature.get(&f.key).copied().unwrap_or(0)));
                                });
                            });
                        });
                });
            });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui, kind: Kind) {
        let generation = self.generation;
        let (source, group_label, all_label): (Vec<usize>, &str, &str) = match kind {
            Kind::Shared => (self.ws.shared.clone(), "Area", "All areas"),
            Kind::Unique => (self.ws.unique.clone(), "Mod", "All mods"),
        };
        let groups: Vec<String> = match kind {
            Kind::Shared => self.ws.choices.keys().cloned().collect(),
            Kind::Unique => self.ws.mods.values().filter(|m| m.loaded()).map(|m| m.name.clone()).collect(),
        };
        let selected_uid = self.view(kind).selected;
        let selected_conflict = selected_uid.is_some_and(|u| self.ws.settings[u].is_conflict());
        let selected_locked = selected_uid.is_some_and(|u| self.ws.settings[u].locked);
        let loaded = self.ws.folder.is_some();

        let view = match kind {
            Kind::Shared => &mut self.shared,
            Kind::Unique => &mut self.unique,
        };
        if view.group != ALL && !groups.contains(&view.group) {
            view.group = ALL.into();
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 400.0).clamp(200.0, 340.0);
            w::search_field(ui, &mut view.query, "Search settings", width);
            let shown = if view.group == ALL { all_label.to_string() } else { view.group.clone() };
            egui::ComboBox::from_id_salt(("group", group_label)).selected_text(RichText::new(shown).color(pal().fg)).width(170.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut view.group, ALL.to_string(), all_label);
                for g in &groups {
                    ui.selectable_value(&mut view.group, g.clone(), g);
                }
            });
            ui.add_space(8.0);
            w::toggle(ui, &mut view.only_bad, "Conflicts only");
        });
        ui.add_space(6.0);

        let key = (generation, view.query.clone(), view.group.clone(), view.only_bad);
        if view.built.as_ref() != Some(&key) {
            let terms: Vec<String> = view.query.to_lowercase().split_whitespace().map(str::to_string).collect();
            let ws = &self.ws;
            view.rows = source
                .into_iter()
                .filter(|&u| {
                    let s = &ws.settings[u];
                    let g = if kind == Kind::Shared { &s.domain } else { &s.mod_name };
                    (view.group == ALL || *g == view.group)
                        && (!view.only_bad || s.is_conflict())
                        && terms.iter().all(|t| s.hay.contains(t.as_str()))
                })
                .collect();
            view.built = Some(key);
        }

        let count = many(view.rows.len(), "setting");
        let filtered = !view.query.trim().is_empty() || view.group != ALL || view.only_bad;
        let rows = view.rows.clone();
        let where_text = selected_uid
            .map(|u| {
                let s = &self.ws.settings[u];
                let mut w = format!("{} › {}", s.mod_name, s.key);
                if s.shared {
                    if let Some(fi) = s.feature {
                        w = format!("{} › {}  ·  {w}", s.domain, self.ws.features[fi].name);
                    }
                }
                if s.locked {
                    w.push_str("  ·  debug setting, can't be edited");
                }
                w
            })
            .unwrap_or_else(|| "Select a setting to edit it.".into());
        egui::Panel::bottom(("footer", group_label))
            .frame(egui::Frame::new().inner_margin(Margin { top: 12, ..Default::default() }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(count).size(13.0).color(pal().muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let edit = w::secondary(ui, selected_uid.is_some() && !selected_locked, "Edit…");
                        if edit.on_hover_text("You can also double-click a setting or press Enter.").clicked() {
                            if let Some(u) = selected_uid {
                                self.actions.push(Action::Edit(u));
                            }
                        }
                        if w::secondary(ui, selected_conflict, "Use recommended").clicked() {
                            if let Some(u) = selected_uid {
                                self.actions.push(Action::UseRecommended(u));
                            }
                        }
                        ui.add_space(8.0);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add_space(8.0);
                            ui.add(egui::Label::new(RichText::new(where_text).size(12.5).color(pal().dim)).truncate());
                        });
                    });
                });
            });

        if rows.is_empty() {
            let (head, detail) = if !loaded {
                ("No folder loaded", "Choose your config folder on the Overview page to see settings.")
            } else if filtered {
                ("No matching settings", "Try a different search or filter.")
            } else {
                ("Nothing here", "None of your mods have settings in this list.")
            };
            w::empty_state(ui, head, detail);
            return;
        }
        let ws = &self.ws;
        let mut clicked: Option<(usize, bool)> = None;
        let mut toggled: Option<usize> = None;
        let pad = 6.0;
        ui.spacing_mut().item_spacing = vec2(2.0 * pad, 0.0);
        let v = ui.visuals_mut();
        v.widgets.hovered.bg_fill = pal().row_hover;
        v.selection.bg_fill = pal().selected;
        v.widgets.noninteractive.bg_stroke = Stroke::NONE;
        TableBuilder::new(ui)
            .id_salt(("settings", group_label))
            .striped(false)
            .sense(Sense::click())
            .auto_shrink([false, false])
            .cell_layout(Layout::left_to_right(Align::Center))
            .column(Column::exact(150.0).clip(true))
            .column(Column::remainder().at_least(160.0).clip(true))
            .column(Column::exact(170.0).clip(true))
            .column(Column::exact(132.0).clip(true))
            .header(30.0, |mut h| {
                for t in ["Mod", "Setting", "Current", "Status"] {
                    h.col(|ui| head_cell(ui, t, pad));
                }
            })
            .body(|body| {
                body.rows(36.0, rows.len(), |mut row| {
                    let uid = rows[row.index()];
                    let s = &ws.settings[uid];
                    row.set_selected(selected_uid == Some(uid));
                    let edited = ws.changed.contains(&uid);
                    let mut switch: Option<Rect> = None;
                    for col in 0..4 {
                        row.col(|ui| {
                            row_line(ui, pad);
                            match col {
                                0 => {
                                    ui.add(egui::Label::new(RichText::new(&s.mod_name).color(if s.locked { pal().dim } else { pal().muted })).truncate().selectable(false));
                                }
                                1 => {
                                    ui.add(egui::Label::new(RichText::new(&s.label).color(if s.locked { pal().dim } else { pal().fg })).truncate().selectable(false));
                                }
                                2 => {
                                    if let Value::Bool(b) = s.value {
                                        let (rect, _) = ui.allocate_exact_size(vec2(24.0, 16.0), Sense::hover());
                                        let hit = rect.expand(4.0);
                                        let hovered = !s.locked && ui.rect_contains_pointer(hit);
                                        w::mini_switch(ui.painter(), rect, b, s.locked, hovered);
                                        if !s.locked {
                                            switch = Some(hit);
                                        }
                                    }
                                    ui.add(egui::Label::new(value_text(&s.value, s.locked)).truncate().selectable(false));
                                }
                                _ => status_cell(ui, s, edited),
                            }
                        });
                    }
                    let resp = row.response();
                    let on_switch = |pos: Option<egui::Pos2>| switch.is_some_and(|r| pos.is_some_and(|p| r.contains(p)));
                    if on_switch(resp.hover_pos()) {
                        resp.ctx.set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() && on_switch(resp.interact_pointer_pos()) {
                        toggled = Some(uid);
                    } else if resp.double_clicked() {
                        clicked = Some((uid, true));
                    } else if resp.clicked() {
                        clicked = Some((uid, false));
                    }
                });
            });
        if let Some(uid) = toggled {
            self.actions.push(Action::Select(kind, uid));
            self.actions.push(Action::Edit(uid));
        } else if let Some((uid, double)) = clicked {
            self.actions.push(Action::Select(kind, uid));
            if double {
                self.actions.push(Action::Edit(uid));
            }
        }
        if let Some(u) = selected_uid {
            if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)) && self.edit.is_none() && self.dialog.is_none() {
                self.actions.push(Action::Edit(u));
            }
        }
    }

    fn edit_dialog(&mut self, ctx: &egui::Context) {
        let Some(edit) = &mut self.edit else { return };
        let s = &self.ws.settings[edit.uid];
        let (mut save, mut cancel) = (false, false);
        let modal = egui::Modal::new(Id::unique("edit-setting")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.add(egui::Label::new(title(format!("{} › {}", s.mod_name, s.label), 17.0)).wrap());
            ui.label(RichText::new(format!("{}  ·  {}", s.key, type_name(&s.value))).size(12.5).color(pal().dim));
            ui.add_space(8.0);
            let field = ui.add(egui::TextEdit::singleline(&mut edit.text).margin(vec2(10.0, 7.0)).desired_width(f32::INFINITY));
            if edit.focus {
                field.request_focus();
                edit.focus = false;
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                save = true;
            }
            if !edit.error.is_empty() {
                ui.label(RichText::new(&edit.error).color(pal().bad));
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::primary(ui, true, strong("Apply")).clicked() {
                    save = true;
                }
                if w::secondary(ui, true, "Cancel").clicked() {
                    cancel = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new("Saved to the file when you click Save changes.").size(12.5).color(pal().dim)).wrap());
                });
            });
        });
        if modal.should_close() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if save {
            match parse_value(&edit.text, &s.value) {
                Ok(v) => {
                    let (uid, unchanged) = (edit.uid, scm::value::same(&v, &s.value));
                    self.edit = None;
                    if !unchanged {
                        self.apply(uid, v);
                    }
                }
                Err(e) => {
                    edit.error = e;
                    edit.focus = true;
                }
            }
        } else if cancel {
            self.edit = None;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &self.dialog else { return };
        let (heading, text, yes_label) = match dialog {
            Dialog::Confirm { title, text, then } => {
                let label = match then {
                    Then::Load(_) => "Discard changes",
                    Then::Save | Then::SaveWhileRunning => "Save anyway",
                    Then::Restart(_) => "Restart",
                    Then::Quit => "Quit",
                };
                (title.clone(), text.clone(), Some(label))
            }
            Dialog::Error { title, text } => (title.clone(), text.clone(), None),
        };
        let (mut yes, mut close) = (false, false);
        let modal = egui::Modal::new(Id::unique("dialog")).frame(modal_frame()).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(title(&heading, 17.0));
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(&text).color(pal().text2)).wrap());
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match yes_label {
                Some(label) => {
                    if w::primary(ui, true, strong(label)).clicked() {
                        yes = true;
                    }
                    if w::secondary(ui, true, "Cancel").clicked() {
                        close = true;
                    }
                }
                None => {
                    if w::primary(ui, true, strong("OK")).clicked() {
                        close = true;
                    }
                }
            });
        });
        if modal.should_close() {
            close = true;
        }
        if yes {
            if let Some(Dialog::Confirm { then, .. }) = self.dialog.take() {
                match then {
                    Then::Load(folder) => self.load_now(&folder),
                    Then::Save => self.save_now(),
                    Then::SaveWhileRunning => self.save_checked(),
                    Then::Restart(target) => self.restart_now(&target),
                    Then::Quit => {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        } else if close {
            self.dialog = None;
        }
    }

    fn app_updates(&mut self, ui: &mut egui::Ui) {
        let newer = self.release.as_ref().is_some_and(|r| r.is_newer_than(scm::VERSION));
        let (text, color) = if self.checking_app {
            ("Checking GitHub for a newer version…".to_string(), pal().muted)
        } else if let Some(e) = &self.release_error {
            (format!("Couldn't check for app updates: {e}"), pal().bad)
        } else if let Some(r) = &self.release {
            if self.installed.is_some() {
                (format!("Version {} is installed. Restart the app to use it.", r.version()), pal().fg)
            } else if newer {
                let when = if r.published.is_empty() { String::new() } else { format!(" It was released {}.", r.published) };
                (format!("Version {} is available.{when}", r.version()), pal().warn)
            } else {
                ("You have the latest version.".to_string(), pal().fg)
            }
        } else {
            ("Not checked yet.".to_string(), pal().muted)
        };
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = !self.checking_app && self.download.is_none();
                if w::secondary(ui, enabled, "Check for app updates").clicked() {
                    self.actions.push(Action::CheckApp);
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(15.0).color(color)).wrap());
                });
            });
        });
        if let Some(release) = self.release.clone().filter(|_| newer) {
            ui.add_space(6.0);
            if self.installed.is_some() {
                if w::primary(ui, true, strong("Restart now")).clicked() {
                    self.actions.push(Action::RestartApp);
                }
            } else if let Some(progress) = &self.download {
                let mb = |b: u64| b as f64 / 1_048_576.0;
                let text = format!("Downloading… {:.1} of {:.1} MB", mb(progress.done.load(Ordering::Relaxed)), mb(progress.total.load(Ordering::Relaxed)));
                ui.label(muted(text));
                ui.add(egui::ProgressBar::new(progress.fraction()).desired_width(420.0).desired_height(6.0).fill(pal().accent).corner_radius(3));
            } else if let Some(asset) = release.asset(selfupdate::asset_name()).cloned() {
                ui.horizontal(|ui| {
                    if w::primary(ui, true, strong(format!("Update to {}", release.version()))).clicked() {
                        self.actions.push(Action::InstallApp);
                    }
                    ui.add_space(4.0);
                    let size = asset.size as f64 / 1_048_576.0;
                    ui.add(egui::Label::new(RichText::new(format!("Downloads {} ({size:.1} MB) from GitHub and replaces this copy of the app.", asset.name)).size(13.0).color(pal().dim)).wrap());
                });
            } else {
                ui.label(muted("This release doesn't have a download for your system yet."));
            }
            if let Some(e) = &self.install_error {
                ui.label(RichText::new(format!("Couldn't update the app: {e}")).color(pal().bad));
            }
        }

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(caption("Mod list"));
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut auto = self.auto_features();
                let hint = "Downloads the newest list of mods and settings from the project's page, so new mods and renamed settings work without a new release.";
                if w::toggle(ui, &mut auto, "Keep the mod list up to date").on_hover_text(hint).changed() {
                    self.actions.push(Action::AutoFeatures(auto));
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let mut line = format!("Using {}.", self.ws.set.describe());
                    if let Some(p) = &self.pending_set {
                        line.push_str(&format!(" Revision {} is ready and loads the next time you reload the folder.", p.revision));
                    }
                    ui.add(egui::Label::new(muted(line)).wrap());
                });
            });
        });

        let Some(release) = self.release.clone() else { return };
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(caption("Release notes"));
            let when = if release.published.is_empty() { String::new() } else { format!(" · {}", release.published) };
            ui.label(RichText::new(format!("{}{when}", release.version())).size(12.5).color(pal().dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.link("Open the release page").clicked() {
                    self.actions.push(Action::OpenReleasePage);
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| release_notes(ui, &release.notes));
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && !self.ws.changed.is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::Confirm {
                    title: "Unsaved changes".into(),
                    text: format!("Quit and discard {}?", plural(self.ws.changed.len(), "unsaved change")),
                    then: Then::Quit,
                });
            }
        }
    }
}

fn release_notes(ui: &mut egui::Ui, notes: &str) {
    let lines = selfupdate::note_lines(notes);
    if lines.is_empty() {
        ui.label(muted("No release notes."));
        return;
    }
    let body = pal().text2;
    for line in lines {
        let mut job = egui::text::LayoutJob::default();
        for (span, text) in &line.spans {
            let mut piece = RichText::new(text).color(body);
            if line.block == Block::Heading {
                piece = piece.size(15.0).family(bold()).color(pal().fg);
            }
            piece = match span {
                Span::Plain => piece,
                Span::Strong => piece.family(bold()).color(pal().fg),
                Span::Code => piece.code(),
            };
            piece.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        }
        match line.block {
            Block::Gap => ui.add_space(6.0),
            Block::Heading => {
                ui.add_space(4.0);
                ui.add(egui::Label::new(job).wrap());
                ui.add_space(2.0);
            }
            Block::Bullet => {
                ui.horizontal_top(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(pos2(rect.center().x, rect.top() + 9.5), 2.0, pal().muted);
                    ui.add(egui::Label::new(job).wrap());
                });
            }
            Block::Text => {
                ui.add(egui::Label::new(job).wrap());
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::theme::sync(&ctx);
        self.poll();
        self.handle_close(&ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) && self.edit.is_none() && self.dialog.is_none() {
            self.actions.push(Action::Save);
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(SIDEBAR_WIDTH)
            .frame(egui::Frame::new().fill(pal().sidebar).inner_margin(Margin { left: 12, right: 12, top: 18, bottom: 16 }))
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin { left: 28, right: 28, top: 8, bottom: 8 }))
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::top("header")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin { left: 28, right: 28, top: 22, bottom: 18 }))
            .show(ui, |ui| self.header(ui));
        egui::CentralPanel::default_margins()
            .frame(egui::Frame::new().fill(pal().bg).inner_margin(Margin { left: 28, right: 28, top: 0, bottom: 16 }))
            .show(ui, |ui| match self.tab {
                Tab::Overview => self.overview(ui),
                Tab::Priorities => self.priorities(ui),
                Tab::Shared => self.settings_tab(ui, Kind::Shared),
                Tab::Unique => self.settings_tab(ui, Kind::Unique),
                Tab::AppUpdates => self.app_updates(ui),
            });
        if self.download.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.edit_dialog(&ctx);
        self.dialogs(&ctx);
        self.run_actions();
    }
}
