use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, pos2, vec2, Align, CursorIcon, FontId, Id, Key, Layout, Margin, Rect, RichText, Sense, Stroke};
use egui_extras::{Column, TableBuilder};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use scm::descriptions::{self, Descriptions};
use scm::features::{self, FeatureSet, Source};
use scm::fsutil::path_key;
use scm::instance;
use scm::launchers::{self, Folders};
use scm::prefs;
use scm::agent;
use scm::prism::{self, Hook};
use scm::seen::Seen;
use scm::selfupdate::{self, Block, Progress, Release, Span};
use scm::text::{ago, and_list, fmt, plural, thousands};
use scm::updates;
use scm::value::{parse_value, py_str, type_name};
use scm::versions::State;
use scm::workspace::{Counts, ModInfo, RestorePoint, Setting, Workspace};
use scm::{APP_TITLE, LEAVE, OFF};

use crate::theme::*;
use crate::widgets::{self as w, Icon};

mod app_updates;
mod cells;
mod chrome;
mod dialogs;
mod overview;
mod priorities;
mod qol;
mod settings;
mod tasks;

use cells::*;

const FOLLOW: &str = "Area choice";
const OFF_LABEL: &str = "Off in every mod";
const LEAVE_LABEL: &str = "Leave as is";
const ALL: &str = "All";
const FEATURES_EVERY: u64 = 6 * 3600;
const SIDEBAR_WIDTH: f32 = 200.0;

pub fn run() -> eframe::Result {
    let saved = prefs::load_prefs();
    let (w, h) = prefs::window_size(&saved).unwrap_or((1160.0, 760.0));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_TITLE)
        .with_inner_size([w, h])
        .with_min_inner_size([920.0, 560.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(APP_TITLE, options, Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))))
}

fn window_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))).ok()
}

fn load_descriptions() -> Descriptions {
    descriptions::choose(prefs::description_cache_file().as_deref())
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Show {
    #[default]
    All,
    Conflicts,
    Unsaved,
    New,
    Ignored,
}

impl Show {
    const ALL: [Show; 5] = [Show::All, Show::Conflicts, Show::Unsaved, Show::New, Show::Ignored];

    fn label(self) -> &'static str {
        match self {
            Show::All => "All settings",
            Show::Conflicts => "Conflicts",
            Show::Unsaved => "Unsaved changes",
            Show::New => "New since last time",
            Show::Ignored => "Ignored",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Show::All => "all",
            Show::Conflicts => "conflicts",
            Show::Unsaved => "unsaved",
            Show::New => "new",
            Show::Ignored => "ignored",
        }
    }

    fn from_key(key: &str) -> Show {
        Show::ALL.into_iter().find(|s| s.key() == key).unwrap_or_default()
    }
}

#[derive(Default)]
struct ListView {
    query: String,
    group: String,
    show: Show,
    selected: Option<usize>,
    rows: Vec<usize>,
    built: Option<(u64, String, String, Show)>,
}

type Change = (usize, Value, Value);

#[derive(Default)]
struct History {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
}

const HISTORY_LIMIT: usize = 200;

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
    Restore(RestorePoint),
}

enum Dialog {
    Confirm { title: String, text: String, then: Then },
    Error { title: String, text: String },
    Restore(Vec<RestorePoint>),
    JavaArgument(String),
    SavePreview(Vec<SaveLine>),
    Compare(Box<Compare>),
    Wizard,
}

/// One file in the save preview: what it is called, how many settings change and where its backup goes.
struct SaveLine {
    name: String,
    changes: usize,
    backup: String,
}

#[derive(Default)]
struct Compare {
    other: PathBuf,
    picks: Vec<(String, String, String)>,
    only_here: usize,
    only_there: usize,
    conflicts_here: usize,
    conflicts_there: usize,
}

enum Msg {
    Updates { version: String, folder: Option<PathBuf>, result: Result<IndexMap<String, (String, State)>, String> },
    Features { manual: bool, result: Result<(String, FeatureSet), String> },
    Descriptions(Result<(String, Descriptions), String>),
    Release(Result<Release, String>),
    Installed(Result<PathBuf, String>),
    Folders(Folders),
}

enum Action {
    Load(String),
    Browse,
    FindFolders,
    SetHook(bool),
    SetAgent(bool),
    HookThisCopy,
    AgentThisCopy,
    ShowArgument,
    OpenRestore,
    Resolve(Option<String>),
    Save,
    SetVersion(String),
    CheckUpdates,
    AutoFeatures(bool),
    SetPriority(String, String),
    SetOverride(String, Option<String>),
    ExportPicks,
    ImportPicks,
    Area(String),
    Select(Kind, usize),
    Edit(usize),
    UseRecommended(usize),
    Revert(usize),
    Undo,
    Redo,
    CheckApp,
    InstallApp,
    RestartApp,
    OpenReleasePage,
    RequestSupport(String),
    BulkSet(Kind, bool),
    BulkRevert(Kind),
    Ignore(usize),
    OpenHistory,
    JumpHistory(usize),
    Compare,
    CompareWith(PathBuf),
    ReloadStale,
    Reveal(PathBuf),
    ExportReport,
    FinishWizard,
}

pub struct App {
    ws: Workspace,
    prefs: Map<String, Value>,
    prefs_base: Map<String, Value>,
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
    history: History,
    seen: Seen,
    seen_before: Seen,
    new_settings: HashSet<usize>,
    descriptions: Option<Descriptions>,
    folders: Option<Folders>,
    scanning: bool,
    hook: Option<Hook>,
    agent: agent::Status,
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
    ignored: HashSet<String>,
    stale: Vec<usize>,
    history_open: bool,
    wizard: bool,
    window: (f32, f32),
    focus_search: bool,
    backups: Option<PathBuf>,
    stale_at: Instant,
    views_dirty: bool,
    views_at: Instant,
}

fn agent_status() -> agent::Status {
    match (agent::jar(), std::env::current_exe()) {
        (Some(jar), Ok(exe)) => agent::status(&jar, &exe),
        _ => agent::Status::default(),
    }
}

fn pinned_note(pinned: &[(String, String)]) -> String {
    let named: Vec<String> = pinned.iter().take(3).map(|(area, m)| format!("{m} for {area}")).collect();
    let more = plural(pinned.len().saturating_sub(3), "more area");
    let mut list: Vec<&str> = named.iter().map(String::as_str).collect();
    if pinned.len() > 3 {
        list.push(&more);
    }
    let them = if pinned.len() == 1 { "it" } else { "them" };
    format!("Saved {} as your {}, so a newer mod list won't change {them}. You can change {them} on the Priorities page.",
            and_list(&list), if pinned.len() == 1 { "pick" } else { "picks" })
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        let saved = prefs::load_prefs();
        let mut prefs = saved.clone();
        let older = prefs::adopt_older_picks(&mut prefs, now_secs());
        prefs::start_folders(&mut prefs, now_secs());
        crate::theme::install(ctx, prefs.get("theme").and_then(Value::as_str));
        if let Ok(exe) = std::env::current_exe() {
            std::thread::spawn(move || selfupdate::cleanup(&exe));
        }
        let (set, mut notes) = features::choose(prefs::user_features_file().as_deref(), prefs::feature_cache_file().as_deref());
        if prefs.get("portable_note_shown").and_then(Value::as_bool) == Some(true) {
            notes.retain(|n| !n.contains("SCM_PORTABLE_FEATURES"));
        } else if notes.iter().any(|n| n.contains("SCM_PORTABLE_FEATURES")) {
            prefs.insert("portable_note_shown".into(), Value::Bool(true));
        }
        let gv = prefs
            .get("game_version")
            .and_then(Value::as_str)
            .filter(|v| set.game_versions.iter().any(|g| g == v))
            .map(str::to_string)
            .unwrap_or_else(|| set.default_game_version.clone());
        let (priority, overrides, fallbacks) = prefs::last_picks(&prefs);
        let mut ws = Workspace::new(Arc::new(set), priority, overrides, &gv);
        ws.set_fallbacks(fallbacks);
        prefs::set_last_picks(&mut prefs, &ws.picks());
        prefs::save_prefs(&prefs);
        let (tx, rx) = channel();
        let area = ws.set.areas[0].clone();
        let seen = Seen::load();
        let wizard = !prefs::wizard_done(&prefs);
        let window = prefs::window_size(&prefs).unwrap_or((1160.0, 760.0));
        let mut app = App {
            ws, prefs_base: saved, prefs, path_text: String::new(), tab: Tab::Overview, status: String::new(), activity: Vec::new(),
            shared: ListView { group: ALL.into(), ..Default::default() },
            unique: ListView { group: ALL.into(), ..Default::default() }, area, edit: None, dialog: None,
            actions: Vec::new(), history: History::default(), seen_before: seen.clone(), seen, new_settings: HashSet::new(), descriptions: None, folders: None, scanning: false, hook: None, agent: agent_status(), tx, rx, checking: false, fetching_features: false, pending_set: None, generation: 0,
            counts: Default::default(), allow_close: false, ctx: ctx.clone(), release: None, release_error: None,
            checking_app: false, checked_app: false, download: None, installed: None, install_error: None,
            ignored: HashSet::new(), stale: Vec::new(), history_open: false,
            wizard, window, focus_search: false, backups: None, stale_at: Instant::now(),
            views_dirty: false, views_at: Instant::now(),
        };
        app.restore_views();
        for n in notes {
            app.log(&n);
        }
        app.log(&format!("Using {}.", app.ws.set.describe()));
        if older {
            app.log("Picked up the picks you made in an older version of the app.");
        }
        let hint = app.prefs.get("config_dir").and_then(Value::as_str).unwrap_or("").to_string();
        let hint_path = scm::workspace::expand_home(Path::new(&hint));
        let found = prefs::detect_config_dir(std::slice::from_ref(&hint), &app.ws.set);
        if !hint.is_empty() && found.as_deref() != Some(hint_path.as_path()) {
            app.log(&match &found {
                Some(f) => format!("Your config folder {hint} isn't there anymore, so the app opened {} instead. Pick the old one under Recent once it's back.", f.display()),
                None => format!("Your config folder {hint} isn't there anymore. Choose your Minecraft config folder."),
            });
        }
        match found {
            Some(folder) => {
                app.load_now(&folder.to_string_lossy());
            }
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
        self.save_prefs();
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

    fn keep_picks(&mut self) {
        let picks = self.ws.picks();
        prefs::set_last_picks(&mut self.prefs, &picks);
        if let Some(folder) = self.ws.folder.clone() {
            prefs::set_folder_picks(&mut self.prefs, &folder, &picks, now_secs());
        }
    }

    fn remember(&mut self) {
        self.keep_picks();
        self.save_prefs();
    }

    fn read_prefs(&mut self) {
        let Some(disk) = prefs::saved_prefs() else { return };
        self.prefs = prefs::merge_prefs(&self.prefs_base, &self.prefs, &disk);
        self.prefs_base = disk;
    }

    fn save_prefs(&mut self) {
        self.read_prefs();
        prefs::save_prefs(&self.prefs);
        self.prefs_base = self.prefs.clone();
        let Some(folder) = self.ws.folder.clone() else { return };
        let Some(picks) = prefs::folder_picks(&self.prefs, &folder) else { return };
        if picks != self.ws.picks() {
            self.ws.set_picks(picks.0, picks.1, picks.2);
            self.keep_picks();
            self.changed();
            self.log("Picked up the picks you made for this folder in another window of the app.");
        }
    }

    fn use_folder_picks(&mut self, folder: &Path) -> bool {
        self.read_prefs();
        let known = prefs::folder_picks(&self.prefs, folder);
        let new_here = known.is_none() && prefs::has_folders(&self.prefs);
        let (priority, overrides, fallbacks) = known.unwrap_or_else(|| prefs::last_picks(&self.prefs));
        self.ws.set_picks(priority, overrides, fallbacks);
        new_here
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

    fn load_now(&mut self, folder: &str) -> bool {
        let t0 = Instant::now();
        if let Some(set) = self.pending_set.take() {
            self.ws.set_feature_set(set);
            self.changed();
            self.log(&format!("Now using {}.", self.ws.set.describe()));
        }
        if let Err(e) = self.ws.load(&PathBuf::from(folder)) {
            self.dialog = Some(Dialog::Error { title: "Can't open folder".into(), text: e });
            return false;
        }
        self.edit = None;
        self.history = History::default();
        self.stale.clear();
        let folder = self.ws.folder.clone().unwrap_or_default();
        if self.backups.as_deref().is_some_and(|b| !scm::fsutil::same_path(b, &folder)) {
            self.backups = None;
        }
        self.follow_instance_version(&folder);
        self.hook = prism::find(&folder);
        self.agent = agent_status();
        self.path_text = folder.to_string_lossy().into_owned();
        self.prefs.insert("config_dir".into(), Value::String(self.path_text.clone()));
        prefs::add_recent(&mut self.prefs, &folder);
        let new_here = self.use_folder_picks(&folder);
        self.ignored = prefs::ignored(&self.prefs, &folder);
        let ids = self.ignored.clone();
        self.ws.set_ignored(&ids);
        let pinned = self.ws.pin_picks();
        let launches = self.read_launch_log();
        self.remember();
        let mut lines = launches;
        if new_here {
            lines.push("This folder is new to the app, so it starts with the picks you used last. From now on each folder keeps its own picks.".into());
        }
        if !pinned.is_empty() {
            lines.push(pinned_note(&pinned));
        }
        for m in self.ws.mods.values() {
            for err in &m.errors {
                lines.push(format!("{}: could not read {err}", m.name));
            }
        }
        let auto: Vec<String> = self.ws.mods.values().filter(|m| m.loaded() && m.auto).map(|m| m.name.clone()).collect();
        if !auto.is_empty() {
            lines.push(format!("Found {} on its own: {}. Their settings are on the Unique tab; they aren't compared with other mods. Click Request next to one to ask for it to be supported.",
                               plural(auto.len(), "more Hypixel SkyBlock mod"), auto.join(", ")));
        }
        let missing: Vec<&str> = self.ws.mods.values().filter(|m| m.loaded() && m.missing).map(|m| m.name.as_str()).collect();
        if !missing.is_empty() {
            let (it, its) = if missing.len() == 1 { ("it, or it's", "Its") } else { ("them, or they're", "Their") };
            lines.push(format!("Not comparing {} with your other mods: the mods folder doesn't have {it} turned off there. {its} settings are on the Unique tab.",
                               and_list(&missing)));
        }
        let locked = self.ws.settings.iter().filter(|s| s.locked).count();
        if locked > 0 {
            lines.push(format!("Locked {}: they're shown in gray and can't be edited.", plural(locked, "debug setting")));
        }
        self.new_settings = self.seen_before.new_settings(&self.ws).into_iter().collect();
        let fresh = self.seen.new_settings(&self.ws);
        self.seen.remember(&self.ws, now_secs());
        self.seen.save();
        if !fresh.is_empty() {
            let mut by_mod: IndexMap<&str, usize> = IndexMap::new();
            for &u in &fresh {
                *by_mod.entry(self.ws.mod_name(u)).or_default() += 1;
            }
            by_mod.sort_by(|a, an, b, bn| bn.cmp(an).then(a.cmp(b)));
            let list: Vec<String> = by_mod.iter().map(|(m, n)| format!("{m} {}", thousands(*n))).collect();
            lines.push(format!("Found {} that weren't there last time ({}). Pick Show › {} on the Shared or Unique page to see them.",
                               plural(fresh.len(), "setting"), list.join(", "), Show::New.label()));
        }
        let layout = self.ws.settings.iter().filter(|s| s.layout && !s.shared()).count();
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
        if !self.ws.choices.contains_key(&self.area) && let Some(first) = self.ws.choices.keys().next() {
            self.area = first.clone();
        }
        self.changed();
        let found = self.ws.mods.values().filter(|m| m.loaded()).count();
        self.note(&format!("Loaded {} from {} in {:.2}s.", plural(self.ws.settings.len(), "setting"), plural(found, "mod"), t0.elapsed().as_secs_f64()));
        true
    }

    fn read_launch_log(&mut self) -> Vec<String> {
        let after = self.prefs.get("log_read").and_then(Value::as_str).unwrap_or_default().to_string();
        let logged = scm::apply::log_file().map(|p| scm::apply::read_log(&p, &after)).unwrap_or_default();
        let Some(last) = logged.last() else { return Vec::new() };
        self.prefs.insert("log_read".into(), Value::String(last.when.clone()));
        let shown: Vec<&scm::apply::Logged> = logged.iter().filter(|e| !e.text.ends_with("nothing to change.")).collect();
        shown[shown.len().saturating_sub(10)..].iter().map(|e| scm::apply::shown(e, self.ws.folder.as_deref())).collect()
    }

    fn relative(&self, path: &Path) -> String {
        let folder = self.ws.folder.as_deref().unwrap_or(Path::new(""));
        path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }

    fn set_agent(&mut self, on: bool) {
        let Some(jar) = agent::jar() else {
            self.dialog = Some(Dialog::Error { title: "Couldn't find your home folder".into(), text: "The helper file goes in your home folder, and the app couldn't tell where that is.".into() });
            return;
        };
        let switching = on && self.agent.on;
        match std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| agent::write(&jar, &exe, on)) {
            Ok(()) => {
                self.agent = agent_status();
                if switching {
                    self.note("The Java argument now runs this copy of the app, so the game starts with the picks you make here.");
                } else if on {
                    self.note("Add the Java argument to your launcher, and the game applies your picks each time it starts.");
                    self.dialog = Some(Dialog::JavaArgument(agent::argument(&jar)));
                } else {
                    self.note(&format!("The game no longer applies your picks when it starts. You can take the Java argument out of your launcher now. Until you do, keep {}, or the game won't start.", jar.display()));
                }
            }
            Err(e) => {
                let title = if on { "Couldn't turn this on" } else { "Couldn't turn this off" };
                self.dialog = Some(Dialog::Error { title: title.into(), text: e });
            }
        }
    }

    fn set_hook(&mut self, on: bool) {
        let Some(hook) = self.hook.clone() else { return };
        let launcher = hook.launcher;
        if let Some(running) = instance::launcher_running() {
            let text = format!("The app changes this instance's settings file, and {running} would put its own copy back when it closes. Close {running}, then try again.");
            self.dialog = Some(Dialog::Error { title: format!("Close {running} first"), text });
            return;
        }
        let key = path_key(&hook.cfg.to_string_lossy());
        let mut hooks = self.prefs.get("prism_hooks").and_then(Value::as_object).cloned().unwrap_or_default();
        let switching = on && hook.on;
        let result = if on {
            std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| prism::install(&hook, &exe)).map(|change| {
                if !switching {
                    hooks.insert(key, change.to_json());
                }
            })
        } else {
            let change = hooks.get(&key).and_then(prism::Change::from_json);
            prism::remove(&hook, change.as_ref()).map(|()| {
                hooks.remove(&key);
            })
        };
        match result {
            Ok(()) => {
                self.prefs.insert("prism_hooks".into(), Value::Object(hooks));
                self.save_prefs();
                self.hook = self.ws.folder.as_deref().and_then(prism::find);
                self.note(&if switching {
                    format!("{launcher} now runs this copy of the app when it starts this instance, so the game starts with the picks you make here.")
                } else if on {
                    format!("{launcher} now applies your picks each time it starts this instance. Turn this off before you move or delete the app.")
                } else {
                    format!("{launcher} no longer runs the app when it starts this instance.")
                });
            }
            Err(e) => {
                let title = if on { "Couldn't add the launch command" } else { "Couldn't remove the launch command" };
                self.dialog = Some(Dialog::Error { title: title.into(), text: e });
            }
        }
    }

    fn picks_summary(&self) -> String {
        format!("{} and {}", plural(self.ws.priority.len(), "area pick"), plural(self.ws.overrides.len(), "feature pick"))
    }

    fn export_picks(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export your picks")
            .add_filter("Picks", &["json"])
            .set_file_name("skyblock-config-picks.json")
            .save_file()
        else {
            return;
        };
        let text = prefs::picks_text(&self.ws.priority, &self.ws.overrides, &self.ws.fallbacks);
        match scm::fsutil::atomic_write(&path, &text) {
            Ok(()) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.note(&format!("Exported {} to {name}.", self.picks_summary()));
            }
            Err(e) => self.dialog = Some(Dialog::Error { title: "Couldn't export your picks".into(), text: format!("{}: {e}", path.display()) }),
        }
    }

    fn import_picks(&mut self) {
        let Some(path) = rfd::FileDialog::new().set_title("Import picks").add_filter("Picks", &["json"]).pick_file() else { return };
        let read = scm::fsutil::read_text(&path).map_err(|e| e.to_string()).and_then(|text| prefs::read_picks(&text));
        match read {
            Ok((priority, overrides, fallbacks)) => {
                self.ws.set_picks(priority, overrides, fallbacks);
                let summary = self.picks_summary();
                self.ws.pin_picks();
                self.remember();
                self.changed();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.note(&format!("Imported {summary} from {name}. They replace the picks you had."));
            }
            Err(e) => self.dialog = Some(Dialog::Error { title: "Couldn't import picks".into(), text: e }),
        }
    }

    fn request_support(&mut self, name: &str) {
        let Some(m) = self.ws.mods.get(name) else { return };
        let files: Vec<String> = m.files.iter().map(|&f| self.relative(&self.ws.files[f].path)).collect();
        let url = selfupdate::support_request(&m.name, m.id.as_deref().unwrap_or("unknown"), m.installed.as_deref().unwrap_or("unknown"),
                                              &self.ws.game_version, &files);
        selfupdate::open_in_browser(&url);
        self.note(&format!("Opened a request for {name} in your browser. Nothing is sent until you submit it there."));
    }

    fn open_restore(&mut self) {
        let points = self.ws.restore_points();
        if points.is_empty() {
            return self.say("There are no backups yet. The app keeps one the first time it saves each file.");
        }
        self.dialog = Some(Dialog::Restore(points));
    }

    fn ask_restore(&mut self, point: RestorePoint) {
        let names: Vec<String> = point.files.iter().map(|(p, _)| self.relative(p)).collect();
        let mut text = match names.as_slice() {
            [one] => format!("Put back {one} as it was just before you saved on {}?\n\nThe file you have now is backed up first, so you can restore it later.", point.when()),
            _ => format!("Put back these {} as they were just before you saved on {}?\n\n  {}\n\nThe files you have now are backed up first, so you can restore them later.",
                         plural(names.len(), "file"), point.when(), names.join("\n  ")),
        };
        if !self.ws.changed.is_empty() {
            text.push_str(&format!(" Your {} are discarded.", plural(self.ws.changed.len(), "unsaved change")));
        }
        if self.ws.folder.as_deref().is_some_and(instance::game_running) {
            text.push_str("\n\nMinecraft is running from this folder. Close it first, or the mods may save over the restored files when the game closes.");
        }
        self.dialog = Some(Dialog::Confirm { title: "Restore a backup".into(), text, then: Then::Restore(point) });
    }

    fn restore_now(&mut self, point: RestorePoint) {
        let what = match point.files.as_slice() {
            [(one, _)] => format!("{} as it was", self.relative(one)),
            files => format!("{} as they were", plural(files.len(), "file")),
        };
        let result = point.restore();
        let folder = self.ws.folder.clone().unwrap_or_default();
        self.load_now(&folder.to_string_lossy());
        match result {
            Ok(_) => self.note(&format!("Restored {what} before you saved on {}. What you had is kept as a backup too.", point.when())),
            Err(e) => self.dialog = Some(Dialog::Error { title: "Couldn't restore the backup".into(), text: e }),
        }
    }

    fn apply(&mut self, uid: usize, value: Value) {
        let old = self.ws.settings[uid].value.clone();
        match self.ws.set_value(uid, value.clone()) {
            Ok(()) => {
                self.record(vec![(uid, old, value)]);
                let s = &self.ws.settings[uid];
                let msg = format!("{} › {} set to {}. Not saved yet.", self.ws.mod_name(uid), s.label, shown_value(&s.value));
                self.changed();
                self.say(&msg);
            }
            Err(e) => self.say(&e),
        }
    }

    fn record(&mut self, batch: Vec<Change>) {
        if batch.is_empty() {
            return;
        }
        self.history.undo.push(batch);
        if self.history.undo.len() > HISTORY_LIMIT {
            self.history.undo.remove(0);
        }
        self.history.redo.clear();
    }

    fn step(&mut self, back: bool) {
        let popped = if back { self.history.undo.pop() } else { self.history.redo.pop() };
        let Some(batch) = popped else { return };
        let n = batch.len();
        for i in 0..n {
            let (uid, before, after) = &batch[if back { n - 1 - i } else { i }];
            let _ = self.ws.set_value(*uid, if back { before } else { after }.clone());
        }
        let msg = match batch.as_slice() {
            [(uid, _, _)] => {
                let s = &self.ws.settings[*uid];
                format!("{}: {} › {} is {} again.", if back { "Undone" } else { "Redone" }, self.ws.mod_name(*uid), s.label, shown_value(&s.value))
            }
            _ => format!("{} {}.", if back { "Undid" } else { "Redid" }, plural(n, "change")),
        };
        if back {
            self.history.redo.push(batch);
        } else {
            self.history.undo.push(batch);
        }
        self.changed();
        self.say(&msg);
    }

    fn edit_setting(&mut self, uid: usize) {
        let s = &self.ws.settings[uid];
        if s.locked {
            let msg = format!("{} › {} is a debug setting, so it can't be edited.", self.ws.mod_name(uid), s.label);
            return self.say(&msg);
        }
        if let Value::Bool(b) = s.value {
            return self.apply(uid, Value::Bool(!b));
        }
        self.edit = Some(EditState { uid, text: edit_text(&s.value), error: String::new(), focus: true });
    }

    fn resolve(&mut self, area: Option<String>) {
        let done = self.ws.resolve(area.as_deref(), None);
        let n = done.len();
        if n == 0 {
            return self.say("No conflicts to resolve.");
        }
        self.record(done);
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
        self.save_preview();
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
        let pinned = self.ws.pin_picks();
        self.remember();
        if !pinned.is_empty() {
            self.log(&pinned_note(&pinned));
        }
        self.changed();
        if !saved.is_empty() {
            self.backups = self.ws.folder.clone();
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
                Action::FindFolders => self.find_folders(),
                Action::SetHook(on) => self.set_hook(on),
                Action::SetAgent(on) => self.set_agent(on),
                Action::HookThisCopy => self.set_hook(true),
                Action::AgentThisCopy => self.set_agent(true),
                Action::ShowArgument => {
                    if let Some(jar) = agent::jar() {
                        self.dialog = Some(Dialog::JavaArgument(agent::argument(&jar)));
                    }
                }
                Action::OpenRestore => self.open_restore(),
                Action::Resolve(area) => self.resolve(area),
                Action::Save => self.save(),
                Action::SetVersion(v) => self.set_game_version(v),
                Action::CheckUpdates => self.check_updates(),
                Action::AutoFeatures(on) => {
                    self.prefs.insert("auto_update_features".into(), Value::Bool(on));
                    self.save_prefs();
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
                        Some(LEAVE) => "left as it is in every mod.".to_string(),
                        Some(m) => format!("uses {m}."),
                    };
                    self.note(&format!("{name}: {what}"));
                }
                Action::ExportPicks => self.export_picks(),
                Action::ImportPicks => self.import_picks(),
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
                Action::Revert(uid) => {
                    if let Some(orig) = self.ws.changed.get(&uid).cloned() {
                        self.apply(uid, orig);
                    }
                }
                Action::RequestSupport(name) => self.request_support(&name),
                Action::Undo => self.step(true),
                Action::Redo => self.step(false),
                Action::BulkSet(kind, on) => self.bulk_set(kind, on),
                Action::BulkRevert(kind) => self.bulk_revert(kind),
                Action::Ignore(uid) => self.toggle_ignore(uid),
                Action::OpenHistory => self.history_open = true,
                Action::JumpHistory(at) => self.jump_history(at),
                Action::Compare => self.open_compare(),
                Action::CompareWith(other) => self.compare_with(other),
                Action::ReloadStale => self.reload_stale(),
                Action::Reveal(path) => Self::reveal(&path),
                Action::ExportReport => self.export_report(),
                Action::FinishWizard => {
                    self.wizard = false;
                    prefs::set_wizard_done(&mut self.prefs);
                    self.save_prefs();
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
        (self.counts.shared, self.counts.unique)
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing {
            self.flush_views();
        }
        if closing && !self.allow_close && !self.ws.changed.is_empty() {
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        crate::theme::sync(&ctx);
        self.poll();
        self.handle_close(&ctx);
        if self.wizard && self.dialog.is_none() {
            self.dialog = Some(Dialog::Wizard);
        }
        if self.edit.is_none() && self.dialog.is_none() && !self.history_open {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) {
                self.actions.push(Action::Save);
            }
            if !ctx.egui_wants_keyboard_input() {
                let redo = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z) || i.consume_key(egui::Modifiers::COMMAND, Key::Y));
                if redo {
                    self.actions.push(Action::Redo);
                } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
                    self.actions.push(Action::Undo);
                }
                for (key, tab) in [(Key::Num1, Tab::Overview), (Key::Num2, Tab::Priorities), (Key::Num3, Tab::Shared), (Key::Num4, Tab::Unique), (Key::Num5, Tab::AppUpdates)] {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                        self.tab = tab;
                    }
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::R)) {
                    self.actions.push(Action::ReloadStale);
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::F)) {
                    if !matches!(self.tab, Tab::Shared | Tab::Unique) {
                        self.tab = Tab::Shared;
                    }
                    self.focus_search = true;
                }
            }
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
        self.save_preview_dialog(&ctx);
        self.compare_dialog(&ctx);
        self.wizard_dialog(&ctx);
        self.history_dialog(&ctx);
        self.track_window(&ctx);
        self.check_stale();
        self.save_views(&ctx);
        self.run_actions();
    }
}
