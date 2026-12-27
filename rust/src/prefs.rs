use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sha1::{Digest, Sha1};

use crate::features::FeatureSet;
use crate::fsutil::{atomic_write, path_key, same_path};
use crate::launchers::supported;

const PORTABLE_PREFS: &str = "skyblock_config_manager.settings.json";
const HOME_PREFS: &str = ".skyblock_config_manager.json";
const PORTABLE_CACHE: &str = "skyblock_config_manager.features.jsonc";
const HOME_CACHE: &str = ".skyblock_config_manager.features.jsonc";
const PORTABLE_DESCRIPTIONS: &str = "skyblock_config_manager.descriptions.json";
const HOME_DESCRIPTIONS: &str = ".skyblock_config_manager.descriptions.json";
pub const USER_FEATURES: &str = "features.jsonc";
const KEEP_RECENT: usize = 6;
const FOLDERS: &str = "folders";
const KEEP_FOLDERS: usize = 24;
const PICK_KINDS: [&str; 3] = ["priority", "overrides", "fallbacks"];
const STAMP: &str = "picks_stamp";
const PICKS_FORMAT: u64 = 1;
const OLD_AREA_NAMES: &[(&str, &str)] = &[("Garden", "Farming"), ("Diana", "Events"), ("Etherwarp", "Visuals")];

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
}

pub fn home() -> Option<PathBuf> {
    std::env::home_dir()
}

pub(crate) fn places(portable: &str, in_home: &str) -> Vec<PathBuf> {
    exe_dir().map(|d| d.join(portable)).into_iter().chain(home().map(|h| h.join(in_home))).collect()
}

pub fn prefs_files() -> Vec<PathBuf> {
    places(PORTABLE_PREFS, HOME_PREFS)
}

pub fn feature_cache_files() -> Vec<PathBuf> {
    places(PORTABLE_CACHE, HOME_CACHE)
}

pub fn user_features_file() -> Option<PathBuf> {
    // A feature set next to the app changes which files get written, so it is only honored when the
    // user asks for it. Otherwise anyone who can write to a shared install folder could plant one.
    let opted_in = std::env::var_os("SCM_PORTABLE_FEATURES").is_some_and(|v| !v.is_empty());
    if !opted_in {
        return None;
    }
    portable_features_file()
}

/// The feature set next to the app, whether or not it is opted in.
pub fn portable_features_file() -> Option<PathBuf> {
    exe_dir().map(|d| d.join(USER_FEATURES))
}

fn renamed_area_key(key: &str) -> String {
    for (old, new) in OLD_AREA_NAMES {
        if let Some(rest) = key.strip_prefix(&format!("{old}/")) {
            return format!("{new}/{rest}");
        }
    }
    key.to_string()
}

fn read_prefs(path: &Path) -> Option<Map<String, Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    let Ok(Value::Object(mut data)) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { return None };
    let untouched = data.get(STAMP).and_then(Value::as_str).is_some_and(|s| s == stamp(&data));
    rename_areas(&mut data);
    if let Some(Value::Object(folders)) = data.get_mut(FOLDERS) {
        for entry in folders.values_mut().filter_map(Value::as_object_mut) {
            rename_areas(entry);
        }
    }
    if untouched {
        data.insert(STAMP.into(), Value::String(stamp(&data)));
    }
    Some(data)
}

fn rename_areas(data: &mut Map<String, Value>) {
    if let Some(Value::Object(pr)) = data.get("priority") {
        let renamed: Map<String, Value> = pr
            .iter()
            .filter(|(_, v)| v.is_string())
            .map(|(k, v)| {
                let k = OLD_AREA_NAMES.iter().find(|(o, _)| o == k).map_or(k.clone(), |(_, n)| n.to_string());
                (k, v.clone())
            })
            .collect();
        data.insert("priority".into(), Value::Object(renamed));
    }
    for key in ["overrides", "fallbacks"] {
        if let Some(Value::Object(ov)) = data.get(key) {
            let renamed: Map<String, Value> =
                ov.iter().filter(|(_, v)| v.is_string()).map(|(k, v)| (renamed_area_key(k), v.clone())).collect();
            data.insert(key.into(), Value::Object(renamed));
        }
    }
}

pub type Picks = (HashMap<String, String>, HashMap<String, String>, HashMap<String, String>);

fn sorted(m: &HashMap<String, String>) -> Value {
    let mut pairs: Vec<_> = m.iter().collect();
    pairs.sort();
    Value::Object(pairs.into_iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect())
}

pub fn last_picks(prefs: &Map<String, Value>) -> Picks {
    (string_map(prefs, "priority"), string_map(prefs, "overrides"), string_map(prefs, "fallbacks"))
}

pub fn set_last_picks(prefs: &mut Map<String, Value>, picks: &Picks) {
    for (kind, map) in PICK_KINDS.iter().zip([&picks.0, &picks.1, &picks.2]) {
        prefs.insert((*kind).into(), sorted(map));
    }
}

fn folder_key(prefs: &Map<String, Value>, folder: &Path) -> Option<String> {
    let entries = prefs.get(FOLDERS)?.as_object()?;
    let key = path_key(&folder.to_string_lossy());
    if entries.get(&key).is_some_and(Value::is_object) {
        return Some(key);
    }
    let same = |entry: &Value| entry.get("path").and_then(Value::as_str).is_some_and(|p| same_path(&crate::workspace::expand_home(Path::new(p)), &crate::workspace::expand_home(folder)));
    entries.iter().find(|(_, entry)| same(entry)).map(|(k, _)| k.clone())
}

pub fn has_folders(prefs: &Map<String, Value>) -> bool {
    prefs.get(FOLDERS).and_then(Value::as_object).is_some_and(|f| !f.is_empty())
}

pub fn folder_picks(prefs: &Map<String, Value>, folder: &Path) -> Option<Picks> {
    let key = folder_key(prefs, folder)?;
    prefs.get(FOLDERS)?.get(&key)?.as_object().map(last_picks)
}

pub fn set_folder_picks(prefs: &mut Map<String, Value>, folder: &Path, picks: &Picks, now: u64) {
    let key = folder_key(prefs, folder).unwrap_or_else(|| path_key(&folder.to_string_lossy()));
    let mut entries = prefs.get(FOLDERS).and_then(Value::as_object).cloned().unwrap_or_default();
    let path = entries.get(&key).and_then(|e| e.get("path")).and_then(Value::as_str).map_or_else(|| folder.to_string_lossy().into_owned(), str::to_string);
    let mut entry = Map::new();
    entry.insert("path".into(), Value::String(path));
    entry.insert("at".into(), Value::from(now));
    set_last_picks(&mut entry, picks);
    entries.insert(key, Value::Object(entry));
    if entries.len() > KEEP_FOLDERS {
        let mut used: Vec<(u64, String)> = entries.iter().map(|(k, e)| (e.get("at").and_then(Value::as_u64).unwrap_or(0), k.clone())).collect();
        used.sort();
        for (_, oldest) in used.iter().take(entries.len() - KEEP_FOLDERS) {
            entries.shift_remove(oldest);
        }
    }
    prefs.insert(FOLDERS.into(), Value::Object(entries));
}

pub fn start_folders(prefs: &mut Map<String, Value>, now: u64) {
    if prefs.get(FOLDERS).is_some_and(Value::is_object) {
        return;
    }
    prefs.insert(FOLDERS.into(), Value::Object(Map::new()));
    let picks = last_picks(prefs);
    let current = prefs.get("config_dir").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| crate::workspace::expand_home(Path::new(s)));
    for (i, dir) in current.into_iter().chain(recent_dirs(prefs)).enumerate() {
        if folder_key(prefs, &dir).is_none() {
            set_folder_picks(prefs, &dir, &picks, now.saturating_sub(i as u64));
        }
    }
}

const VIEWS: &str = "views";
const IGNORED: &str = "ignored";
const WINDOW: &str = "window";

/// The search text, group and filter a settings page had last time, so reopening the app keeps them.
pub fn view(prefs: &Map<String, Value>, kind: &str) -> (String, String, String) {
    let entry = prefs.get(VIEWS).and_then(|v| v.get(kind));
    let text = |k: &str| entry.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or_default().to_string();
    (text("query"), text("group"), text("show"))
}

pub fn set_view(prefs: &mut Map<String, Value>, kind: &str, query: &str, group: &str, show: &str) {
    let mut views = prefs.get(VIEWS).and_then(Value::as_object).cloned().unwrap_or_default();
    views.insert(kind.into(), serde_json::json!({"query": query, "group": group, "show": show}));
    prefs.insert(VIEWS.into(), Value::Object(views));
}

pub fn window_size(prefs: &Map<String, Value>) -> Option<(f32, f32)> {
    let w = prefs.get(WINDOW)?.get("w")?.as_f64()? as f32;
    let h = prefs.get(WINDOW)?.get("h")?.as_f64()? as f32;
    (w >= 920.0 && h >= 560.0 && w <= 16384.0 && h <= 16384.0 && w.is_finite() && h.is_finite()).then_some((w, h))
}

pub fn set_window_size(prefs: &mut Map<String, Value>, w: f32, h: f32) {
    if !w.is_finite() || !h.is_finite() || w < 920.0 || h < 560.0 || w > 16384.0 || h > 16384.0 {
        return;
    }
    prefs.insert(WINDOW.into(), serde_json::json!({"w": (w.round() as u32), "h": (h.round() as u32)}));
}

fn ignored_key(mod_name: &str, key: &str) -> String {
    serde_json::json!([mod_name, key]).to_string()
}

/// Settings the user marked as "not a conflict for me", per config folder.
pub fn ignored(prefs: &Map<String, Value>, folder: &Path) -> std::collections::HashSet<String> {
    let key = path_key(&crate::workspace::expand_home(folder).to_string_lossy());
    prefs
        .get(IGNORED)
        .and_then(|v| v.get(&key))
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

pub fn set_ignored(prefs: &mut Map<String, Value>, folder: &Path, set: &std::collections::HashSet<String>) {
    let mut all = prefs.get(IGNORED).and_then(Value::as_object).cloned().unwrap_or_default();
    let key = path_key(&crate::workspace::expand_home(folder).to_string_lossy());
    if set.is_empty() {
        all.shift_remove(&key);
    } else {
        let mut list: Vec<&String> = set.iter().collect();
        list.sort();
        all.insert(key, Value::Array(list.into_iter().map(|s| Value::String(s.clone())).collect()));
    }
    prefs.insert(IGNORED.into(), Value::Object(all));
}

pub fn ignore_id(mod_name: &str, key: &str) -> String {
    ignored_key(mod_name, key)
}

pub fn wizard_done(prefs: &Map<String, Value>) -> bool {
    prefs.get("wizard_done").and_then(Value::as_bool).unwrap_or(false)
}

pub fn set_wizard_done(prefs: &mut Map<String, Value>) {
    prefs.insert("wizard_done".into(), Value::Bool(true));
}

fn stamp(prefs: &Map<String, Value>) -> String {
    let (priority, overrides, fallbacks) = last_picks(prefs);
    let text = Value::Array(vec![sorted(&priority), sorted(&overrides), sorted(&fallbacks)]).to_string();
    Sha1::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn stamped(prefs: &Map<String, Value>) -> Map<String, Value> {
    let mut out = prefs.clone();
    out.insert(STAMP.into(), Value::String(stamp(prefs)));
    out
}

pub fn adopt_older_picks(prefs: &mut Map<String, Value>, now: u64) -> bool {
    if prefs.get(STAMP).and_then(Value::as_str).is_none_or(|s| s == stamp(prefs)) {
        return false;
    }
    let Some(dir) = prefs.get("config_dir").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| crate::workspace::expand_home(Path::new(s))) else { return false };
    let last = last_picks(prefs);
    if folder_picks(prefs, &dir).is_none_or(|p| p == last) {
        return false;
    }
    set_folder_picks(prefs, &dir, &last, now);
    true
}

pub fn picks_text(priority: &HashMap<String, String>, overrides: &HashMap<String, String>, fallbacks: &HashMap<String, String>) -> String {
    let data = serde_json::json!({"format": PICKS_FORMAT, "app": crate::APP_TITLE, "version": crate::VERSION,
                                  "priority": sorted(priority), "overrides": sorted(overrides), "fallbacks": sorted(fallbacks)});
    serde_json::to_string_pretty(&data).unwrap_or_default() + "\n"
}

pub fn read_picks(text: &str) -> Result<Picks, String> {
    let Ok(Value::Object(mut data)) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return Err("This file isn't a picks file. Pick one saved with Export… on the Priorities page.".into());
    };
    if data.get("format").is_some_and(|f| f.as_u64() != Some(PICKS_FORMAT)) {
        return Err("These picks were saved by a newer version of the app. Update the app, then import them again.".into());
    }
    if !["priority", "overrides"].iter().any(|k| data.get(*k).is_some_and(Value::is_object)) {
        return Err("This file has no picks in it. Pick one saved with Export… on the Priorities page.".into());
    }
    rename_areas(&mut data);
    Ok((string_map(&data, "priority"), string_map(&data, "overrides"), string_map(&data, "fallbacks")))
}

pub fn load_prefs() -> Map<String, Value> {
    saved_prefs().unwrap_or_default()
}

pub fn saved_prefs() -> Option<Map<String, Value>> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = prefs_files()
        .into_iter()
        .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
        .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found.iter().find_map(|(_, path)| read_prefs(path))
}

pub fn merge_prefs(base: &Map<String, Value>, mine: &Map<String, Value>, disk: &Map<String, Value>) -> Map<String, Value> {
    merge_maps(base, mine, disk, &|key| if key == FOLDERS { 3 } else { 1 })
}

fn merge_maps(base: &Map<String, Value>, mine: &Map<String, Value>, disk: &Map<String, Value>, deeper: &dyn Fn(&str) -> usize) -> Map<String, Value> {
    let mut out = disk.clone();
    for key in base.keys().chain(mine.keys().filter(|k| !base.contains_key(*k))) {
        let (b, m) = (base.get(key), mine.get(key));
        if b == m {
            continue;
        }
        let levels = deeper(key);
        if levels > 0 && let (Some(Value::Object(m)), Some(Value::Object(d))) = (m, out.get(key)) {
            let b = b.and_then(Value::as_object).cloned().unwrap_or_default();
            let merged = merge_maps(&b, m, d, &|_| levels - 1);
            out.insert(key.clone(), Value::Object(merged));
            continue;
        }
        match m {
            Some(v) => out.insert(key.clone(), v.clone()),
            None => out.shift_remove(key),
        };
    }
    out
}

pub fn save_prefs(prefs: &Map<String, Value>) {
    let text = serde_json::to_string_pretty(&Value::Object(stamped(prefs))).unwrap_or_default();
    for path in prefs_files() {
        if atomic_write(&path, &text).is_ok() {
            return;
        }
    }
}

pub fn save_feature_cache(text: &str) -> Option<PathBuf> {
    feature_cache_files().into_iter().find(|p| atomic_write(p, text).is_ok())
}

pub fn feature_cache_file() -> Option<PathBuf> {
    feature_cache_files().into_iter().find(|p| p.is_file())
}

pub fn save_description_cache(text: &str) -> Option<PathBuf> {
    places(PORTABLE_DESCRIPTIONS, HOME_DESCRIPTIONS).into_iter().find(|p| atomic_write(p, text).is_ok())
}

pub fn description_cache_file() -> Option<PathBuf> {
    places(PORTABLE_DESCRIPTIONS, HOME_DESCRIPTIONS).into_iter().find(|p| p.is_file())
}

pub fn string_map(prefs: &Map<String, Value>, key: &str) -> HashMap<String, String> {
    prefs
        .get(key)
        .and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect())
        .unwrap_or_default()
}

pub fn recent_dirs(prefs: &Map<String, Value>) -> Vec<PathBuf> {
    prefs.get("recent_dirs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|s| crate::workspace::expand_home(Path::new(s))).collect()
}

pub fn add_recent(prefs: &mut Map<String, Value>, dir: &Path) {
    let key = path_key(&dir.to_string_lossy());
    let mut dirs: Vec<Value> = vec![Value::String(dir.to_string_lossy().into_owned())];
    dirs.extend(recent_dirs(prefs).iter().filter(|d| path_key(&d.to_string_lossy()) != key).map(|d| Value::String(d.to_string_lossy().into_owned())));
    dirs.truncate(KEEP_RECENT);
    prefs.insert("recent_dirs".into(), Value::Array(dirs));
}

pub fn detect_config_dir(hints: &[String], set: &FeatureSet) -> Option<PathBuf> {
    if let Some(chosen) = hints.iter().filter(|h| !h.is_empty()).map(|h| crate::workspace::expand_home(Path::new(h))).find(|h| h.is_dir()) {
        return Some(chosen);
    }
    let appdata = std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from);
    first_config_dir(std::env::current_dir().ok(), exe_dir(), appdata, home(), set)
}

fn first_config_dir(cwd: Option<PathBuf>, exe: Option<PathBuf>, appdata: Option<PathBuf>, home: Option<PathBuf>, set: &FeatureSet) -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    let mut bases: Vec<PathBuf> = cwd.into_iter().collect();
    if let Some(exe) = exe {
        if let Some(parent) = exe.parent() {
            cands.push(parent.join("config"));
        }
        if !bases.contains(&exe) {
            bases.push(exe);
        }
    }
    for b in bases {
        cands.extend([b.clone(), b.join("config"), b.join("minecraft").join("config"), b.join(".minecraft").join("config")]);
    }
    if let Some(appdata) = appdata {
        cands.push(appdata.join(".minecraft").join("config"));
    }
    if let Some(h) = home {
        cands.push(h.join(".minecraft").join("config"));
        cands.push(h.join("Library").join("Application Support").join("minecraft").join("config"));
    }
    cands.into_iter().find(|c| supported(c, set))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_the_view_and_window_size() {
        let mut prefs = Map::new();
        assert_eq!(view(&prefs, "shared"), (String::new(), String::new(), String::new()));
        set_view(&mut prefs, "shared", "map", "Dungeons", "conflicts");
        assert_eq!(view(&prefs, "shared"), ("map".into(), "Dungeons".into(), "conflicts".into()));
        assert_eq!(view(&prefs, "unique").0, "");
        assert_eq!(window_size(&prefs), None);
        set_window_size(&mut prefs, 1280.4, 800.6);
        assert_eq!(window_size(&prefs), Some((1280.0, 801.0)));
        set_window_size(&mut prefs, 100.0, 100.0);
        assert_eq!(window_size(&prefs), Some((1280.0, 801.0)), "a size below the minimum is ignored");
    }

    #[test]
    fn a_folder_saved_with_a_tilde_is_found_by_its_expanded_path() {
        let Some(home) = crate::prefs::home() else { return };
        let mut prefs = Map::new();
        let picks = Picks::default();
        set_folder_picks(&mut prefs, Path::new("~/mc/config"), &picks, 7);
        assert_eq!(folder_picks(&prefs, &home.join("mc").join("config")), Some(picks.clone()), "the expanded path finds the entry saved with a tilde");
        assert_eq!(folder_picks(&prefs, Path::new("~/mc/config")), Some(picks));
    }

    #[test]
    fn keeps_ignored_settings_per_folder() {
        let mut prefs = Map::new();
        let (a, b) = (Path::new("C:/one"), Path::new("C:/two"));
        assert!(ignored(&prefs, a).is_empty());
        let set = std::collections::HashSet::from([ignore_id("Odin", "dungeons.map")]);
        set_ignored(&mut prefs, a, &set);
        assert_eq!(ignored(&prefs, a), set);
        assert!(ignored(&prefs, b).is_empty(), "another folder keeps its own list");
        set_ignored(&mut prefs, a, &std::collections::HashSet::new());
        assert!(ignored(&prefs, a).is_empty());
    }

    #[test]
    fn the_wizard_runs_once() {
        let mut prefs = Map::new();
        assert!(!wizard_done(&prefs));
        set_wizard_done(&mut prefs);
        assert!(wizard_done(&prefs));
    }

    #[test]
    fn the_portable_feature_set_needs_an_explicit_opt_in() {
        if std::env::var_os("SCM_PORTABLE_FEATURES").is_some() {
            return;
        }
        assert_eq!(user_features_file(), None);
    }

    #[test]
    fn reads_files_saved_with_a_byte_order_mark() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.json");
        std::fs::write(&path, "\u{feff}{\"config_dir\": \"C:/x\", \"overrides\": {\"a/b\": \"Odin\", \"c/d\": 1}}").unwrap();
        let data = read_prefs(&path).unwrap();
        assert_eq!(data["config_dir"], "C:/x");
        assert_eq!(data["overrides"].as_object().unwrap().len(), 1);
        std::fs::write(&path, "[1, 2]").unwrap();
        assert!(read_prefs(&path).is_none());
        std::fs::write(&path, r#"{"priority": {"Garden": "SkyHanni"}, "folders": {"c:/a": {"path": "C:/a", "priority": {"Diana": "Odin"}, "overrides": {"Garden/Visitor Helper": "Off"}}, "bad": 3}}"#).unwrap();
        let data = read_prefs(&path).unwrap();
        assert_eq!(last_picks(&data).0, HashMap::from([("Farming".to_string(), "SkyHanni".to_string())]));
        let (priority, overrides, _) = folder_picks(&data, Path::new("C:/a")).unwrap();
        assert_eq!(priority, HashMap::from([("Events".to_string(), "Odin".to_string())]));
        assert_eq!(overrides, HashMap::from([("Farming/Visitor Helper".to_string(), "Off".to_string())]));
    }

    #[test]
    fn exports_and_imports_picks() {
        let priority = HashMap::from([("Dungeons".to_string(), "Odin".to_string()), ("Mining".into(), "SkyHanni".into())]);
        let overrides = HashMap::from([("Dungeons/Dungeon Map".to_string(), "Off".to_string())]);
        let fallbacks = HashMap::from([("Misc".to_string(), "Odin".to_string()), ("Dungeons/Score Display".into(), "Skyblocker".into())]);
        let text = picks_text(&priority, &overrides, &fallbacks);
        assert!(text.find("\"Dungeons\"").unwrap() < text.find("\"Mining\"").unwrap());
        assert_eq!(read_picks(&text), Ok((priority, overrides, fallbacks)));
        let old = read_picks("\u{feff}{\"theme\": \"dark\", \"priority\": {\"Garden\": \"SkyHanni\", \"Bad\": 3}}").unwrap();
        assert_eq!(old.0, HashMap::from([("Farming".to_string(), "SkyHanni".to_string())]));
        assert!(old.1.is_empty() && old.2.is_empty());
        assert!(read_picks("{\"format\": 2, \"priority\": {}}").unwrap_err().contains("newer version"));
        assert!(read_picks("{\"theme\": \"dark\"}").unwrap_err().contains("no picks"));
        assert!(read_picks("[]").is_err());
    }

    #[test]
    fn keeps_what_another_window_saved_and_what_this_one_changed() {
        let map = |v: Value| v.as_object().unwrap().clone();
        let base = map(serde_json::json!({"theme": "dark", "game_version": "26.2", "priority": {"Dungeons": "Odin", "Mining": "SkyHanni", "Slayers": "Odin"},
                                          "overrides": {}, "recent_dirs": ["a"]}));
        let mut mine = base.clone();
        mine.insert("theme".into(), "light".into());
        mine.insert("priority".into(), serde_json::json!({"Dungeons": "Skyblocker", "Mining": "SkyHanni", "Fishing": "Feesh"}));
        mine.remove("game_version");
        let disk = map(serde_json::json!({"theme": "dark", "game_version": "26.2", "priority": {"Dungeons": "Odin", "Mining": "Firmament", "Slayers": "Odin", "Farming": "SkyHanni"},
                                          "overrides": {"Dungeons/Dungeon Map": "Off"}, "recent_dirs": ["b", "a"], "log_read": "2026-12-17 10:00:00"}));
        let merged = merge_prefs(&base, &mine, &disk);
        assert_eq!(Value::Object(merged), serde_json::json!({"theme": "light", "priority": {"Dungeons": "Skyblocker", "Mining": "Firmament", "Farming": "SkyHanni", "Fishing": "Feesh"},
                                                             "overrides": {"Dungeons/Dungeon Map": "Off"}, "recent_dirs": ["b", "a"], "log_read": "2026-12-17 10:00:00"}));
        assert_eq!(merge_prefs(&base, &base, &disk), disk);
        assert_eq!(merge_prefs(&Map::new(), &mine, &Map::new()), mine);
    }

    #[test]
    fn two_windows_can_save_picks_for_the_same_or_different_folders() {
        let map = |v: Value| v.as_object().unwrap().clone();
        let entry = |dungeons: &str, mining: &str| serde_json::json!({"path": "C:/a", "at": 1, "priority": {"Dungeons": dungeons, "Mining": mining}, "overrides": {}, "fallbacks": {}});
        let base = map(serde_json::json!({"folders": {"c:/a": entry("Odin", "SkyHanni")}}));
        let mine = map(serde_json::json!({"folders": {"c:/a": entry("Skyblocker", "SkyHanni")}}));
        let other = serde_json::json!({"path": "C:/b", "at": 2, "priority": {"Dungeons": "Odin"}, "overrides": {"Dungeons/Dungeon Map": "Off"}, "fallbacks": {}});
        let disk = map(serde_json::json!({"folders": {"c:/a": entry("Odin", "Firmament"), "c:/b": other.clone()}}));
        let merged = merge_prefs(&base, &mine, &disk);
        assert_eq!(Value::Object(merged), serde_json::json!({"folders": {"c:/a": entry("Skyblocker", "Firmament"), "c:/b": other.clone()}}));

        let fresh = map(serde_json::json!({"theme": "dark"}));
        let mine = map(serde_json::json!({"theme": "dark", "folders": {"c:/a": entry("Odin", "SkyHanni")}}));
        let disk = map(serde_json::json!({"theme": "dark", "folders": {"c:/b": other.clone()}}));
        assert_eq!(Value::Object(merge_prefs(&fresh, &mine, &disk)), serde_json::json!({"theme": "dark", "folders": {"c:/b": other.clone(), "c:/a": entry("Odin", "SkyHanni")}}));

        let base = map(serde_json::json!({"folders": {"c:/a": entry("Odin", "SkyHanni"), "c:/b": other.clone()}}));
        let mine = map(serde_json::json!({"folders": {"c:/b": other.clone()}}));
        let disk = map(serde_json::json!({"folders": {"c:/a": entry("Odin", "SkyHanni"), "c:/b": other.clone(), "c:/c": other.clone()}}));
        assert_eq!(Value::Object(merge_prefs(&base, &mine, &disk)), serde_json::json!({"folders": {"c:/b": other.clone(), "c:/c": other}}));
    }

    #[test]
    fn each_folder_keeps_its_own_picks() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a/config"), dir.path().join("b/config"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let picks = |m: &str| -> Picks {
            (HashMap::from([("Dungeons".to_string(), m.to_string())]), HashMap::from([("Dungeons/Dungeon Map".to_string(), "Off".to_string())]), HashMap::from([("Misc".to_string(), m.to_string())]))
        };
        let mut prefs = Map::new();
        assert!(!has_folders(&prefs));
        assert_eq!(folder_picks(&prefs, &a), None);
        set_last_picks(&mut prefs, &picks("SkyHanni"));
        set_folder_picks(&mut prefs, &a, &picks("Odin"), 100);
        set_folder_picks(&mut prefs, &b, &picks("Skyblocker"), 200);
        assert!(has_folders(&prefs));
        assert_eq!(folder_picks(&prefs, &a), Some(picks("Odin")));
        assert_eq!(folder_picks(&prefs, &b), Some(picks("Skyblocker")));
        assert_eq!(folder_picks(&prefs, &dir.path().join("c/config")), None);
        assert_eq!(last_picks(&prefs), picks("SkyHanni"));
        let entry = &prefs["folders"][path_key(&a.to_string_lossy())];
        assert_eq!((entry["path"].as_str(), entry["at"].as_u64()), (Some(&*a.to_string_lossy()), Some(100)));

        let round = dir.path().join("b/../a/./config");
        assert_eq!(folder_picks(&prefs, &round), Some(picks("Odin")));
        set_folder_picks(&mut prefs, &round, &picks("Firmament"), 300);
        assert_eq!(prefs["folders"].as_object().unwrap().len(), 2);
        assert_eq!(folder_picks(&prefs, &a), Some(picks("Firmament")));

        let link = dir.path().join("link");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(dir.path().join("b"), &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_dir(dir.path().join("b"), &link);
        if made.is_ok() {
            assert_eq!(folder_picks(&prefs, &link.join("config")), Some(picks("Skyblocker")));
        }

        let text = serde_json::to_string(&Value::Object(prefs.clone())).unwrap();
        let again: Map<String, Value> = serde_json::from_str(&text).unwrap();
        assert_eq!(folder_picks(&again, &b), Some(picks("Skyblocker")));
    }

    #[test]
    fn renaming_an_area_on_load_isnt_taken_for_an_older_version() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        let picks = |m: &str| -> Picks { (HashMap::from([("Garden".to_string(), m.to_string())]), HashMap::from([("Garden/Pest Timer".to_string(), m.to_string())]), HashMap::new()) };
        let mut prefs = Map::new();
        prefs.insert("config_dir".into(), Value::String(config.to_string_lossy().into_owned()));
        set_folder_picks(&mut prefs, &config, &picks("Odin"), 1);
        set_last_picks(&mut prefs, &picks("SkyHanni"));
        let file = dir.path().join("settings.json");
        let written = stamped(&prefs);
        std::fs::write(&file, serde_json::to_string(&Value::Object(written.clone())).unwrap()).unwrap();

        let mut read = read_prefs(&file).unwrap();
        assert_eq!(string_map(&read, "priority"), HashMap::from([("Farming".to_string(), "SkyHanni".to_string())]));
        assert_ne!(read[STAMP], written[STAMP]);
        assert!(!adopt_older_picks(&mut read, 9));
        assert_eq!(folder_picks(&read, &config).unwrap().0, HashMap::from([("Farming".to_string(), "Odin".to_string())]));

        let mut older = written.clone();
        set_last_picks(&mut older, &picks("NoFrills"));
        std::fs::write(&file, serde_json::to_string(&Value::Object(older)).unwrap()).unwrap();
        let mut read = read_prefs(&file).unwrap();
        assert_eq!(read[STAMP], written[STAMP]);
        assert!(adopt_older_picks(&mut read, 9));
        assert_eq!(folder_picks(&read, &config).unwrap(), (HashMap::from([("Farming".to_string(), "NoFrills".to_string())]), HashMap::from([("Farming/Pest Timer".to_string(), "NoFrills".to_string())]), HashMap::new()));
    }

    #[test]
    fn picks_changed_by_an_older_version_go_to_the_folder_it_had_open() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a/config"), dir.path().join("b/config"));
        let picks = |m: &str| -> Picks { (HashMap::from([("Dungeons".to_string(), m.to_string())]), HashMap::new(), HashMap::from([("Misc".to_string(), m.to_string())])) };
        let mut prefs = Map::new();
        prefs.insert("config_dir".into(), Value::String(a.to_string_lossy().into_owned()));
        set_folder_picks(&mut prefs, &a, &picks("Odin"), 1);
        set_folder_picks(&mut prefs, &b, &picks("Skyblocker"), 2);
        set_last_picks(&mut prefs, &picks("Odin"));
        let saved = stamped(&prefs);

        let mut same = saved.clone();
        assert!(!adopt_older_picks(&mut same, 9));
        assert_eq!(same, saved);

        let mut reordered = saved.clone();
        reordered.insert("priority".into(), serde_json::json!({"Dungeons": "Odin"}));
        reordered.insert("fallbacks".into(), serde_json::json!({"Misc": "Odin"}));
        assert!(!adopt_older_picks(&mut reordered, 9));

        let mut older = saved.clone();
        set_last_picks(&mut older, &picks("NoFrills"));
        assert!(adopt_older_picks(&mut older, 9));
        assert_eq!(folder_picks(&older, &a), Some(picks("NoFrills")));
        assert_eq!(folder_picks(&older, &b), Some(picks("Skyblocker")));
        assert_eq!(older["folders"][path_key(&a.to_string_lossy())]["at"].as_u64(), Some(9));

        let mut elsewhere = saved.clone();
        set_last_picks(&mut elsewhere, &picks("NoFrills"));
        elsewhere.insert("config_dir".into(), Value::String(dir.path().join("c/config").to_string_lossy().into_owned()));
        assert!(!adopt_older_picks(&mut elsewhere, 9));
        assert_eq!(folder_picks(&elsewhere, &a), Some(picks("Odin")));

        let mut never_stamped = prefs.clone();
        set_last_picks(&mut never_stamped, &picks("NoFrills"));
        assert!(!adopt_older_picks(&mut never_stamped, 9));
        assert_eq!(folder_picks(&never_stamped, &a), Some(picks("Odin")));
    }

    #[test]
    fn keeps_picks_for_the_folders_used_most_recently() {
        let mut prefs = Map::new();
        let picks: Picks = Default::default();
        for i in 0..KEEP_FOLDERS + 6 {
            set_folder_picks(&mut prefs, Path::new(&format!("/games/{i}/config")), &picks, 1000 + i as u64);
        }
        let has = |prefs: &Map<String, Value>, i: usize| prefs["folders"].as_object().unwrap().contains_key(&format!("/games/{i}/config"));
        assert_eq!(prefs["folders"].as_object().unwrap().len(), KEEP_FOLDERS);
        assert!(!has(&prefs, 5) && has(&prefs, 6));
        set_folder_picks(&mut prefs, Path::new("/games/7/config"), &picks, 5000);
        for i in [40, 41] {
            set_folder_picks(&mut prefs, Path::new(&format!("/games/{i}/config")), &picks, 5000 + i as u64);
        }
        assert_eq!(prefs["folders"].as_object().unwrap().len(), KEEP_FOLDERS);
        assert!(!has(&prefs, 6) && has(&prefs, 7) && !has(&prefs, 8) && has(&prefs, 9) && has(&prefs, 41));
        assert_eq!(folder_picks(&prefs, Path::new("/games/29/config/")), Some(picks));
    }

    #[test]
    fn folders_used_before_start_with_the_picks_they_had() {
        let map = |v: Value| v.as_object().unwrap().clone();
        let mut prefs = map(serde_json::json!({"config_dir": "/games/a/config", "recent_dirs": ["/games/a/config", "/games/b/config"],
                                               "priority": {"Dungeons": "Odin"}, "overrides": {"Dungeons/Dungeon Map": "Off"}}));
        start_folders(&mut prefs, 1000);
        let had = last_picks(&prefs);
        assert_eq!(had.0, HashMap::from([("Dungeons".to_string(), "Odin".to_string())]));
        assert_eq!(folder_picks(&prefs, Path::new("/games/a/config")), Some(had.clone()));
        assert_eq!(folder_picks(&prefs, Path::new("/games/b/config")), Some(had.clone()));
        assert_eq!(folder_picks(&prefs, Path::new("/games/c/config")), None);
        assert_eq!(prefs["folders"].as_object().unwrap().len(), 2);
        prefs.insert("recent_dirs".into(), serde_json::json!(["/games/c/config"]));
        start_folders(&mut prefs, 2000);
        assert_eq!(folder_picks(&prefs, Path::new("/games/c/config")), None);
        let mut fresh = Map::new();
        start_folders(&mut fresh, 1000);
        assert_eq!(Value::Object(fresh), serde_json::json!({"folders": {}}));
    }

    #[test]
    fn opens_the_saved_folder_while_it_is_there() {
        let set = FeatureSet::builtin();
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("fresh/config");
        std::fs::create_dir_all(&fresh).unwrap();
        let hint = fresh.to_string_lossy().into_owned();
        assert_eq!(detect_config_dir(&[hint], &set), Some(fresh.clone()));
        let gone = dir.path().join("gone/config").to_string_lossy().into_owned();
        assert_ne!(detect_config_dir(&[gone], &set), Some(dir.path().join("gone/config")));
    }

    #[test]
    fn a_folder_with_only_config_json_isnt_taken_for_a_minecraft_folder() {
        let set = FeatureSet::builtin();
        let dir = tempfile::tempdir().unwrap();
        let (tools, game) = (dir.path().join("tools"), dir.path().join("home/.minecraft/config"));
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(tools.join("config.json"), "{}").unwrap();
        std::fs::write(game.join("config.json"), "{}").unwrap();
        let find = || first_config_dir(Some(tools.clone()), Some(tools.clone()), None, Some(dir.path().join("home")), &set);
        assert_eq!(find(), None);
        std::fs::write(game.join("skyblocker.json"), "{}").unwrap();
        assert_eq!(find(), Some(game.clone()));
        std::fs::create_dir_all(tools.join("config/skyhanni")).unwrap();
        std::fs::write(tools.join("config/skyhanni/config.json"), "{}").unwrap();
        assert_eq!(find(), Some(tools.join("config")));
    }

    #[test]
    fn keeps_recent_folders_newest_first() {
        let mut prefs = Map::new();
        for d in ["a", "b", "c", "b", "d", "e", "f", "g"] {
            add_recent(&mut prefs, Path::new(d));
        }
        let dirs: Vec<String> = recent_dirs(&prefs).iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(dirs, ["g", "f", "e", "d", "b", "c"]);
    }
}
