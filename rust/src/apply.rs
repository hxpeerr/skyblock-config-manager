use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::features::{self, FeatureSet};
use crate::text::plural;
use crate::workspace::Workspace;
use crate::{instance, prefs, APP_TITLE, VERSION};

pub fn folder(arg: Option<&str>, saved: &Map<String, Value>) -> Option<PathBuf> {
    if let Some(a) = arg.map(|a| a.trim().trim_matches('"')).filter(|a| !a.is_empty()) {
        return Some(PathBuf::from(a));
    }
    if let Some(game) = std::env::var_os("INST_MC_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(game).join("config"));
    }
    saved.get("config_dir").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from)
}

pub fn run(arg: Option<&str>, at_launch: bool) -> Vec<String> {
    let saved = prefs::load_prefs();
    let (set, _) = features::choose(prefs::user_features_file().as_deref(), prefs::feature_cache_file().as_deref());
    match folder(arg, &saved) {
        Some(f) => apply(&f, &saved, set, at_launch),
        None => vec![format!("{APP_TITLE} {VERSION}: no config folder. Run it as SkyblockConfigManager --apply <config folder>.")],
    }
}

pub fn apply(folder: &Path, saved: &Map<String, Value>, set: FeatureSet, at_launch: bool) -> Vec<String> {
    let head = format!("{APP_TITLE} {VERSION}");
    if !at_launch && instance::game_running(folder) {
        return vec![format!("{head}: Minecraft is running from this folder, so nothing was changed.")];
    }
    let known = |v: &str| set.game_versions.iter().any(|g| g == v);
    let version = instance::game_version(folder)
        .map(|(v, _)| v)
        .filter(|v| known(v))
        .or_else(|| saved.get("game_version").and_then(Value::as_str).filter(|v| known(v)).map(str::to_string))
        .unwrap_or_else(|| set.default_game_version.clone());
    let mut ws = Workspace::new(Arc::new(set), prefs::string_map(saved, "priority"), prefs::string_map(saved, "overrides"), &version);
    if let Err(e) = ws.load(folder) {
        return vec![format!("{head}: {e}")];
    }
    let mut notes: Vec<String> = ws.mods.values().flat_map(|m| m.errors.iter().map(move |e| format!("{}: couldn't read {e}", m.name))).collect();
    let done = ws.resolve(None, None);
    if done.is_empty() {
        notes.insert(0, format!("{head}: no conflicts in {}, nothing to change.", folder.display()));
        return notes;
    }
    let commented: Vec<String> = ws.dirty_files().into_iter().map(|f| &ws.files[f]).filter(|f| f.comments)
        .map(|f| f.path.strip_prefix(folder).unwrap_or(&f.path).to_string_lossy().replace('\\', "/")).collect();
    let (saved_files, errors) = ws.save();
    notes.insert(0, format!("{head}: set {} to the recommended value in {}: {}. The originals are kept as .bak_* files.",
                            plural(done.len(), "setting"), plural(saved_files.len(), "file"), saved_files.join(", ")));
    if !commented.is_empty() {
        notes.push(format!("Comments were removed from {}.", commented.join(", ")));
    }
    notes.extend(errors.into_iter().map(|e| format!("Couldn't save {e}")));
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_the_picks_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::create_dir_all(config.join("odin")).unwrap();
        std::fs::write(config.join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::write(config.join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = FeatureSet::builtin();
        let mut saved = Map::new();
        saved.insert("priority".into(), serde_json::json!({"Dungeons": "Odin"}));
        let out = apply(&config, &saved, set.clone(), false);
        assert!(out[0].contains("set 1 setting to the recommended value in 1 file: skyblocker.json"), "{out:?}");
        let text: Value = serde_json::from_str(&std::fs::read_to_string(config.join("skyblocker.json")).unwrap()).unwrap();
        assert_eq!(text["dungeons"]["dungeonMap"]["enableMap"], false);
        assert_eq!(std::fs::read_dir(&config).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".bak_")).count(), 1);
        let again = apply(&config, &saved, set.clone(), false);
        assert!(again[0].contains("nothing to change"), "{again:?}");
        assert_eq!(folder(Some(" \"D:/mc/config\" "), &saved), Some(PathBuf::from("D:/mc/config")));
    }
}
