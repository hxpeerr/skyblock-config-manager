use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::features::{self, FeatureSet};
use crate::fsutil::{atomic_write, same_path};
use crate::launchers::folder_name;
use crate::text::plural;
use crate::workspace::Workspace;
use crate::{instance, prefs, APP_TITLE, VERSION};

pub fn folder(arg: Option<&str>, saved: &Map<String, Value>) -> Option<PathBuf> {
    if let Some(a) = arg.map(|a| a.trim().trim_matches('"')).filter(|a| !a.is_empty()) {
        return Some(crate::workspace::expand_home(Path::new(a)));
    }
    if let Some(game) = std::env::var_os("INST_MC_DIR").filter(|v| !v.is_empty()) {
        return Some(crate::workspace::expand_home(&PathBuf::from(game)).join("config"));
    }
    saved.get("config_dir").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| crate::workspace::expand_home(Path::new(s)))
}

const LOG: &str = "skyblock_config_manager.log";
const HOME_LOG: &str = ".skyblock_config_manager.log";
const KEEP_LOG: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Logged {
    pub when: String,
    pub at_start: bool,
    pub folder: String,
    pub text: String,
}

pub fn log_file() -> Option<PathBuf> {
    prefs::places(LOG, HOME_LOG).into_iter().find(|p| p.is_file())
}

pub fn append_log(path: &Path, when: &str, at_start: bool, folder: &Path, lines: &[String]) -> std::io::Result<()> {
    let old = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let source = if at_start { "start" } else { "command" };
    let plain = |s: &str| s.replace(['\r', '\n', '\t'], " ");
    let folder = plain(&folder.to_string_lossy());
    let mut all: Vec<String> = old.lines().map(str::to_string).collect();
    all.extend(lines.iter().map(|l| format!("{when}\t{source}\t{folder}\t{}", plain(l))));
    let keep = all.len().saturating_sub(KEEP_LOG);
    atomic_write(path, &(all[keep..].join("\n") + "\n"))
}

pub fn read_log(path: &Path, after: &str) -> Vec<Logged> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    text.lines()
        .filter_map(|l| {
            let parts: Vec<&str> = l.splitn(4, '\t').collect();
            let (when, source, folder, text) = match parts.as_slice() {
                [when, source, folder, text] => (*when, *source, *folder, *text),
                [when, source, text] => (*when, *source, "", *text),
                _ => return None,
            };
            (when > after).then(|| Logged { when: when.into(), at_start: source == "start", folder: folder.into(), text: text.into() })
        })
        .collect()
}

pub fn shown(entry: &Logged, loaded: Option<&Path>) -> String {
    let when = chrono::NaiveDateTime::parse_from_str(&entry.when, "%Y-%m-%d %H:%M:%S").map_or(entry.when.clone(), |t| t.format("%-d %b, %H:%M").to_string());
    let text = entry.text.split_once(": ").filter(|(head, _)| head.starts_with(APP_TITLE)).map_or(entry.text.as_str(), |(_, rest)| rest);
    let how = if entry.at_start { "When the game started" } else { "When the app ran with --apply" };
    let folder = Path::new(&entry.folder);
    let elsewhere = !entry.folder.is_empty() && !loaded.is_some_and(|l| same_path(folder, l));
    let place = if elsewhere { format!(" in {}", folder_name(folder)) } else { String::new() };
    format!("{how}{place} ({when}): {text}")
}

pub fn run(arg: Option<&str>, at_launch: bool) -> Vec<String> {
    run_with(arg, at_launch, false)
}

pub fn run_with(arg: Option<&str>, at_launch: bool, dry: bool) -> Vec<String> {
    let saved = prefs::load_prefs();
    let (set, notes) = features::choose(prefs::user_features_file().as_deref(), prefs::feature_cache_file().as_deref());
    let target = folder(arg, &saved);
    let mut lines = match &target {
        Some(f) => apply_with(f, &saved, set, at_launch, dry),
        None => vec![format!("{APP_TITLE} {VERSION}: no config folder. Run it as SkyblockConfigManager --apply <config folder>.")],
    };
    lines.extend(notes);
    if dry {
        return lines;
    }
    let when = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    let at_start = at_launch || std::env::var_os("INST_MC_DIR").is_some_and(|v| !v.is_empty());
    let target = target.map(|f| std::path::absolute(&f).unwrap_or(f)).unwrap_or_default();
    for path in prefs::places(LOG, HOME_LOG) {
        if append_log(&path, &when, at_start, &target, &lines).is_ok() {
            break;
        }
    }
    lines
}

fn version_for(folder: &Path, saved: &Map<String, Value>, set: &FeatureSet) -> String {
    let known = |v: &str| set.game_versions.iter().any(|g| g == v);
    instance::game_version(folder)
        .map(|(v, _)| set.closest_version(&v).to_string())
        .or_else(|| saved.get("game_version").and_then(Value::as_str).filter(|v| known(v)).map(str::to_string))
        .unwrap_or_else(|| set.default_game_version.clone())
}

pub fn apply(folder: &Path, saved: &Map<String, Value>, set: FeatureSet, at_launch: bool) -> Vec<String> {
    apply_with(folder, saved, set, at_launch, false)
}

pub fn apply_with(folder: &Path, saved: &Map<String, Value>, set: FeatureSet, at_launch: bool, dry: bool) -> Vec<String> {
    let head = format!("{APP_TITLE} {VERSION}");
    if !at_launch && instance::game_running(folder) {
        return vec![format!("{head}: Minecraft is running from this folder, so nothing was changed.")];
    }
    let version = version_for(folder, saved, &set);
    let mut saved = saved.clone();
    prefs::adopt_older_picks(&mut saved, 0);
    let (priority, overrides, fallbacks) = prefs::folder_picks(&saved, folder).unwrap_or_else(|| prefs::last_picks(&saved));
    let mut ws = Workspace::new(Arc::new(set), priority, overrides, &version);
    ws.set_fallbacks(fallbacks);
    if let Err(e) = ws.load(folder) {
        return vec![format!("{head}: {e}")];
    }
    let root = ws.folder.clone().unwrap_or_else(|| folder.to_path_buf());
    let ignored = prefs::ignored(&saved, &root);
    if !ignored.is_empty() {
        ws.set_ignored(&ignored);
    }
    let mut notes: Vec<String> = ws.mods.values().flat_map(|m| m.errors.iter().map(move |e| format!("{}: couldn't read {e}", m.name))).collect();
    let done = ws.resolve(None, None);
    if done.is_empty() {
        notes.insert(0, format!("{head}: no conflicts in {}, nothing to change.", root.display()));
        return notes;
    }
    if dry {
        let files: Vec<String> = ws.dirty_files().into_iter().map(|f| &ws.files[f])
            .map(|f| f.path.strip_prefix(&root).unwrap_or(&f.path).to_string_lossy().replace('\\', "/")).collect();
        notes.insert(0, format!("{head}: would set {} to the recommended value in {}: {}. Nothing was written.",
                                plural(done.len(), "setting"), plural(files.len(), "file"), files.join(", ")));
        return notes;
    }
    let commented: Vec<String> = ws.dirty_files().into_iter().map(|f| &ws.files[f]).filter(|f| f.comments)
        .map(|f| f.path.strip_prefix(&root).unwrap_or(&f.path).to_string_lossy().replace('\\', "/")).collect();
    let (saved_files, errors) = ws.save();
    if saved_files.is_empty() {
        notes.insert(0, format!("{head}: couldn't save changes in {}.", root.display()));
    } else {
        notes.insert(0, format!("{head}: set {} to the recommended value in {}: {}. The originals are kept as .bak_* files.",
                                plural(done.len(), "setting"), plural(saved_files.len(), "file"), saved_files.join(", ")));
    }
    let commented_saved: Vec<String> = commented.into_iter().filter(|f| saved_files.contains(f)).collect();
    if !commented_saved.is_empty() {
        notes.push(format!("Comments were removed from {}.", commented_saved.join(", ")));
    }
    notes.extend(errors.into_iter().map(|e| format!("Couldn't save {e}")));
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_argument_expands_a_tilde() {
        let saved = Map::new();
        assert_eq!(folder(Some("  \"C:/cfg\"  "), &saved), Some(PathBuf::from("C:/cfg")));
        assert_eq!(folder(Some("   "), &saved).is_some(), std::env::var_os("INST_MC_DIR").is_some_and(|v| !v.is_empty()));
        if let Some(home) = prefs::home() {
            assert_eq!(folder(Some("~/cfg"), &saved), Some(home.join("cfg")));
            assert_eq!(folder(Some("~"), &saved), Some(home));
        }
    }

    #[test]
    fn a_dry_run_reports_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        let odin = dir.path().join("odin/odin-config.json");
        std::fs::write(&odin, r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let before = std::fs::read_to_string(&odin).unwrap();
        let notes = apply_with(dir.path(), &Map::new(), FeatureSet::builtin(), true, true);
        assert!(notes[0].contains("would set"), "{notes:?}");
        assert!(notes[0].contains("Nothing was written"), "{notes:?}");
        assert_eq!(std::fs::read_to_string(&odin).unwrap(), before, "the file is left alone");
        let backups = std::fs::read_dir(dir.path()).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".bak_")).count();
        assert_eq!(backups, 0, "no backup is made either");
    }

    #[test]
    fn ignored_settings_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::create_dir_all(config.join("odin")).unwrap();
        std::fs::write(config.join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::write(config.join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let mut saved = Map::new();
        saved.insert("priority".into(), serde_json::json!({"Dungeons": "Odin"}));
        let ignored = std::collections::HashSet::from([prefs::ignore_id("Skyblocker", "dungeons.dungeonMap.enableMap")]);
        prefs::set_ignored(&mut saved, &config, &ignored);
        let out = apply_with(&config, &saved, FeatureSet::builtin(), false, false);
        assert!(out[0].contains("nothing to change"), "{out:?}");
        let text: Value = serde_json::from_str(&std::fs::read_to_string(config.join("skyblocker.json")).unwrap()).unwrap();
        assert_eq!(text["dungeons"]["dungeonMap"]["enableMap"], true);
    }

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

    #[test]
    fn picks_changed_by_an_older_version_are_used_for_the_folder_it_had_open() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config");
        std::fs::create_dir_all(config.join("odin")).unwrap();
        std::fs::write(config.join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::write(config.join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let picks = |m: &str| -> prefs::Picks { (std::collections::HashMap::from([("Dungeons".to_string(), m.to_string())]), Default::default(), Default::default()) };
        let mut saved = Map::new();
        saved.insert("config_dir".into(), Value::String(config.to_string_lossy().into_owned()));
        prefs::set_last_picks(&mut saved, &picks("Odin"));
        prefs::set_folder_picks(&mut saved, &config, &picks("Odin"), 1);
        let mut saved = prefs::stamped(&saved);
        prefs::set_last_picks(&mut saved, &picks("Skyblocker"));
        let out = apply(&config, &saved, FeatureSet::builtin(), false);
        assert!(out[0].contains("set 1 setting"), "{out:?}");
        let read = |file: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(config.join(file)).unwrap()).unwrap();
        assert_eq!((read("skyblocker.json")["dungeons"]["dungeonMap"]["enableMap"] == true, read("odin/odin-config.json")[0]["enabled"] == true), (true, false));
    }

    #[test]
    fn each_folder_gets_its_own_picks() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str| {
            let config = dir.path().join(name).join("config");
            std::fs::create_dir_all(config.join("odin")).unwrap();
            std::fs::write(config.join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
            std::fs::write(config.join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
            config
        };
        let (a, b, c) = (make("a"), make("b"), make("c"));
        let picks = |m: &str| -> prefs::Picks { (std::collections::HashMap::from([("Dungeons".to_string(), m.to_string())]), Default::default(), Default::default()) };
        let mut saved = Map::new();
        prefs::set_last_picks(&mut saved, &picks("Odin"));
        prefs::set_folder_picks(&mut saved, &a, &picks("Skyblocker"), 1);
        prefs::set_folder_picks(&mut saved, &b, &picks("Odin"), 2);
        let set = FeatureSet::builtin();
        for config in [&a, &b, &c] {
            let out = apply(config, &saved, set.clone(), false);
            assert!(out[0].contains("set 1 setting"), "{out:?}");
        }
        let on = |config: &Path| {
            let read = |file: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(config.join(file)).unwrap()).unwrap();
            (read("skyblocker.json")["dungeons"]["dungeonMap"]["enableMap"] == true, read("odin/odin-config.json")[0]["enabled"] == true)
        };
        assert_eq!(on(&a), (true, false), "the folder's own pick, Skyblocker");
        assert_eq!(on(&b), (false, true), "the folder's own pick, Odin");
        assert_eq!(on(&c), (false, true), "a folder without picks of its own uses the ones used last");
    }

    #[test]
    fn an_instance_on_a_version_the_list_lacks_uses_the_closest_one() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("inst/minecraft/config");
        std::fs::create_dir_all(&config).unwrap();
        let set = FeatureSet { game_versions: ["26.2", "1.21.10", "1.21.8"].map(String::from).to_vec(), default_game_version: "26.2".into(), ..FeatureSet::builtin() };
        let mut saved = Map::new();
        assert_eq!(version_for(&config, &saved, &set), "26.2");
        saved.insert("game_version".into(), "1.21.10".into());
        assert_eq!(version_for(&config, &saved, &set), "1.21.10");
        let pack = |version: &str| std::fs::write(dir.path().join("inst/mmc-pack.json"), format!(r#"{{"components": [{{"uid": "net.minecraft", "version": "{version}"}}]}}"#)).unwrap();
        pack("1.21.8");
        assert_eq!(version_for(&config, &saved, &set), "1.21.8");
        pack("1.21.9");
        assert_eq!(version_for(&config, &saved, &set), "1.21.8");
        pack("27.1");
        assert_eq!(version_for(&config, &saved, &set), "26.2");
        saved.insert("game_version".into(), "1.19".into());
        std::fs::remove_file(dir.path().join("inst/mmc-pack.json")).unwrap();
        assert_eq!(version_for(&config, &saved, &set), "26.2");
    }

    #[test]
    fn keeps_a_short_log_of_what_it_did() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("skyblock_config_manager.log");
        assert!(read_log(&log, "").is_empty());
        let dungeons = dir.path().join("Dungeons/minecraft/config");
        std::fs::create_dir_all(&dungeons).unwrap();
        std::fs::write(&log, "2026-12-15 08:00:00\tstart\tApp 0.9: set 1 setting\n").unwrap();
        append_log(&log, "2026-12-16 18:02:11", true, &dungeons, &["App 1.0: set 3 settings".into(), "Odin: couldn't read\nodin-config.json".into()]).unwrap();
        append_log(&log, "2026-12-17 09:30:00", false, Path::new("odd\tname/config"), &["App 1.0: no conflicts".into()]).unwrap();
        let all = read_log(&log, "");
        assert_eq!(all.len(), 4);
        assert_eq!(all[0], Logged { when: "2026-12-15 08:00:00".into(), at_start: true, folder: String::new(), text: "App 0.9: set 1 setting".into() });
        assert_eq!(all[1], Logged { when: "2026-12-16 18:02:11".into(), at_start: true, folder: dungeons.to_string_lossy().into_owned(), text: "App 1.0: set 3 settings".into() });
        assert_eq!(all[2].text, "Odin: couldn't read odin-config.json");
        let last = Logged { when: "2026-12-17 09:30:00".into(), at_start: false, folder: "odd name/config".into(), text: "App 1.0: no conflicts".into() };
        assert_eq!(read_log(&log, "2026-12-16 18:02:11"), vec![last]);

        let title = format!("{APP_TITLE} 1.0: set 3 settings");
        let entry = Logged { text: title, ..all[1].clone() };
        assert_eq!(shown(&entry, Some(&dungeons)), "When the game started (16 Dec, 18:02): set 3 settings");
        assert_eq!(shown(&entry, Some(&dir.path().join("Dungeons/minecraft/./config"))), "When the game started (16 Dec, 18:02): set 3 settings");
        assert_eq!(shown(&entry, Some(&dir.path().join("Fishing/minecraft/config"))), "When the game started in Dungeons (16 Dec, 18:02): set 3 settings");
        assert_eq!(shown(&entry, None), "When the game started in Dungeons (16 Dec, 18:02): set 3 settings");
        assert_eq!(shown(&all[0], Some(&dungeons)), "When the game started (15 Dec, 08:00): App 0.9: set 1 setting");
        assert_eq!(shown(&Logged { at_start: false, ..entry }, Some(&dungeons)), "When the app ran with --apply (16 Dec, 18:02): set 3 settings");
        let many: Vec<String> = (0..KEEP_LOG + 5).map(|i| format!("line {i}")).collect();
        append_log(&log, "2026-12-18 10:00:00", true, &dungeons, &many).unwrap();
        let kept = read_log(&log, "");
        assert_eq!(kept.len(), KEEP_LOG);
        assert_eq!(kept.last().unwrap().text, format!("line {}", KEEP_LOG + 4));
    }
}
