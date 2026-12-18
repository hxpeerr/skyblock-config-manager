use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::features::FeatureSet;
use crate::fsutil::{atomic_write, path_key};
use crate::launchers::supported;

const PORTABLE_PREFS: &str = "skyblock_config_manager.settings.json";
const HOME_PREFS: &str = ".skyblock_config_manager.json";
const PORTABLE_CACHE: &str = "skyblock_config_manager.features.jsonc";
const HOME_CACHE: &str = ".skyblock_config_manager.features.jsonc";
const PORTABLE_DESCRIPTIONS: &str = "skyblock_config_manager.descriptions.json";
const HOME_DESCRIPTIONS: &str = ".skyblock_config_manager.descriptions.json";
pub const USER_FEATURES: &str = "features.jsonc";
const KEEP_RECENT: usize = 6;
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
    rename_areas(&mut data);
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

pub fn picks_text(priority: &HashMap<String, String>, overrides: &HashMap<String, String>, fallbacks: &HashMap<String, String>) -> String {
    let sorted = |m: &HashMap<String, String>| {
        let mut pairs: Vec<_> = m.iter().collect();
        pairs.sort();
        Value::Object(pairs.into_iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect())
    };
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
    let mut out = disk.clone();
    for key in base.keys().chain(mine.keys().filter(|k| !base.contains_key(*k))) {
        let (b, m) = (base.get(key), mine.get(key));
        if b == m {
            continue;
        }
        if let (Some(Value::Object(b)), Some(Value::Object(m))) = (b, m) && let Some(Value::Object(d)) = out.get_mut(key) {
            for sub in b.keys().chain(m.keys().filter(|k| !b.contains_key(*k))) {
                match (b.get(sub) == m.get(sub), m.get(sub)) {
                    (true, _) => {}
                    (false, Some(v)) => {
                        d.insert(sub.clone(), v.clone());
                    }
                    (false, None) => {
                        d.remove(sub);
                    }
                }
            }
            continue;
        }
        match m {
            Some(v) => out.insert(key.clone(), v.clone()),
            None => out.remove(key),
        };
    }
    out
}

pub fn save_prefs(prefs: &Map<String, Value>) {
    let text = serde_json::to_string_pretty(&Value::Object(prefs.clone())).unwrap_or_default();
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
    prefs.get("recent_dirs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect()
}

pub fn add_recent(prefs: &mut Map<String, Value>, dir: &Path) {
    let key = path_key(&dir.to_string_lossy());
    let mut dirs: Vec<Value> = vec![Value::String(dir.to_string_lossy().into_owned())];
    dirs.extend(recent_dirs(prefs).iter().filter(|d| path_key(&d.to_string_lossy()) != key).map(|d| Value::String(d.to_string_lossy().into_owned())));
    dirs.truncate(KEEP_RECENT);
    prefs.insert("recent_dirs".into(), Value::Array(dirs));
}

pub fn detect_config_dir(hints: &[String], set: &FeatureSet) -> Option<PathBuf> {
    if let Some(chosen) = hints.iter().filter(|h| !h.is_empty()).map(PathBuf::from).find(|h| h.is_dir()) {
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
    fn reads_files_saved_with_a_byte_order_mark() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prefs.json");
        std::fs::write(&path, "\u{feff}{\"config_dir\": \"C:/x\", \"overrides\": {\"a/b\": \"Odin\", \"c/d\": 1}}").unwrap();
        let data = read_prefs(&path).unwrap();
        assert_eq!(data["config_dir"], "C:/x");
        assert_eq!(data["overrides"].as_object().unwrap().len(), 1);
        std::fs::write(&path, "[1, 2]").unwrap();
        assert!(read_prefs(&path).is_none());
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
