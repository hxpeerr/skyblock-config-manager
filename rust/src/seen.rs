use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde_json::{json, Map, Value};

use crate::fsutil::atomic_write;
use crate::prefs::places;
use crate::workspace::Workspace;

const PORTABLE: &str = "skyblock_config_manager.seen.json";
const IN_HOME: &str = ".skyblock_config_manager.seen.json";
const KEEP_FOLDERS: usize = 12;

fn hash(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn folder_key(folder: &Path) -> String {
    let s = folder.to_string_lossy().replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s }
}

fn parse(hashes: &str) -> HashSet<u64> {
    hashes.as_bytes().chunks(16).filter_map(|c| std::str::from_utf8(c).ok().and_then(|c| u64::from_str_radix(c, 16).ok())).collect()
}

#[derive(Clone, Default)]
pub struct Seen {
    folders: Map<String, Value>,
}

impl Seen {
    pub fn load() -> Seen {
        let mut found: Vec<_> = places(PORTABLE, IN_HOME)
            .into_iter()
            .filter_map(|p| std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (t, p)))
            .collect();
        found.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        found.iter().find_map(|(_, p)| Seen::from_text(&std::fs::read_to_string(p).ok()?)).unwrap_or_default()
    }

    fn from_text(text: &str) -> Option<Seen> {
        match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).ok()?.get_mut("folders")?.take() {
            Value::Object(folders) => Some(Seen { folders }),
            _ => None,
        }
    }

    fn to_text(&self) -> String {
        json!({"format": 1, "folders": self.folders}).to_string()
    }

    fn mods(&self, folder: &Path) -> Option<&Map<String, Value>> {
        self.folders.get(&folder_key(folder))?.get("mods")?.as_object()
    }

    pub fn new_settings(&self, ws: &Workspace) -> Vec<usize> {
        let Some(before) = ws.folder.as_deref().and_then(|f| self.mods(f)) else { return Vec::new() };
        let before: HashMap<&str, HashSet<u64>> = before.iter().map(|(m, v)| (m.as_str(), parse(v.as_str().unwrap_or("")))).collect();
        ws.mods
            .values()
            .filter(|m| m.loaded())
            .flat_map(|m| {
                let old = before.get(m.name.as_str());
                m.settings.clone().filter(move |&u| old.is_none_or(|o| !o.contains(&hash(&ws.settings[u].key))))
            })
            .collect()
    }

    pub fn remember(&mut self, ws: &Workspace, now: u64) {
        let Some(folder) = ws.folder.as_deref() else { return };
        let mut mods = self.mods(folder).cloned().unwrap_or_default();
        for m in ws.mods.values().filter(|m| m.loaded()) {
            let mut hashes: Vec<u64> = m.settings.clone().map(|u| hash(&ws.settings[u].key)).collect();
            hashes.sort_unstable();
            hashes.dedup();
            mods.insert(m.name.clone(), Value::String(hashes.iter().map(|h| format!("{h:016x}")).collect()));
        }
        self.folders.insert(folder_key(folder), json!({"at": now, "mods": mods}));
        if self.folders.len() > KEEP_FOLDERS {
            let mut by_age: Vec<(u64, String)> =
                self.folders.iter().map(|(k, v)| (v.get("at").and_then(Value::as_u64).unwrap_or(0), k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(self.folders.len() - KEEP_FOLDERS) {
                self.folders.remove(&k);
            }
        }
    }

    pub fn save(&self) {
        let text = self.to_text();
        for path in places(PORTABLE, IN_HOME) {
            if atomic_write(&path, &text).is_ok() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::features::FeatureSet;

    #[test]
    fn finds_settings_added_since_the_folder_was_last_seen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("skyblocker.json");
        std::fs::write(&file, r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let mut seen = Seen::default();
        assert!(seen.new_settings(&ws).is_empty());
        seen.remember(&ws, 1);
        assert!(seen.new_settings(&ws).is_empty());
        std::fs::write(&file, r#"{"dungeons": {"dungeonMap": {"enableMap": true}, "newThing": false}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        ws.load(dir.path()).unwrap();
        let new: Vec<String> = seen.new_settings(&ws).iter().map(|&u| format!("{} {}", ws.mod_name(u), ws.settings[u].key)).collect();
        assert_eq!(new, ["Skyblocker dungeons.newThing", "Odin Dungeon Map.enabled"]);
        assert_eq!(Seen::from_text(&seen.to_text()).unwrap().new_settings(&ws).len(), 2);
        seen.remember(&ws, 2);
        assert!(seen.new_settings(&ws).is_empty());
    }
}
