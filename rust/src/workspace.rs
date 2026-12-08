use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;

use crate::features::FeatureSet;
use crate::fsutil::{atomic_write, copy_with_times, find_files, read_text, stamp, Stamp};
use crate::jars::{discover_mods, installed_jars};
use crate::jsonc::{detect_indent, parse_jsonc, to_json_text, Indent};
use crate::text::{fmt, is_debug, is_layout, make_label};
use crate::value::{leaves, node_mut, same, Seg};
use crate::versions::{switch_names, State};
use crate::{MAX_FILE_BYTES, OFF};

pub struct ConfigFile {
    pub path: PathBuf,
    pub raw: Value,
    pub comments: bool,
    pub backup: Option<PathBuf>,
    pub warned: bool,
    pub indent: Indent,
    pub stamp: Option<Stamp>,
}

pub struct Setting {
    pub uid: usize,
    pub mod_name: String,
    pub cf: usize,
    pub path: Vec<Seg>,
    pub key: String,
    pub label: String,
    pub value: Value,
    pub orig: Value,
    pub hay: String,
    pub shared: bool,
    pub domain: String,
    pub feature: Option<usize>,
    pub rec: Option<Value>,
    pub order: (usize, usize, usize, usize),
    pub locked: bool,
    pub layout: bool,
}

impl Setting {
    pub fn is_conflict(&self) -> bool {
        self.rec.as_ref().is_some_and(|r| !same(&self.value, r))
    }

    pub fn status_text(&self) -> String {
        if self.locked {
            "locked (debug)".into()
        } else if self.is_conflict() {
            format!("conflict; expect {}", fmt(self.rec.as_ref().unwrap_or(&Value::Null), 80))
        } else {
            "OK".into()
        }
    }
}

pub struct ModInfo {
    pub name: String,
    pub files: Vec<usize>,
    pub errors: Vec<String>,
    pub settings: Vec<usize>,
    pub shared: usize,
    pub installed: Option<String>,
    pub jar: Option<PathBuf>,
    pub latest: Option<(String, State)>,
    pub auto: bool,
}

impl ModInfo {
    fn new(name: &str, auto: bool) -> ModInfo {
        ModInfo { name: name.into(), files: Vec::new(), errors: Vec::new(), settings: Vec::new(), shared: 0,
                  installed: None, jar: None, latest: None, auto }
    }

    pub fn loaded(&self) -> bool {
        !self.files.is_empty()
    }
}

pub struct Feature {
    pub index: usize,
    pub area: String,
    pub name: String,
    pub key: String,
    pub switches: IndexMap<String, Vec<usize>>,
    pub winner: Option<String>,
}

impl Feature {
    pub fn contenders(&self) -> Vec<String> {
        self.switches.keys().cloned().collect()
    }

    pub fn live(&self) -> bool {
        self.switches.len() > 1 && self.switches.values().any(|v| !v.is_empty())
    }
}

pub type Counts = (HashMap<String, usize>, HashMap<String, usize>, HashMap<String, usize>);

pub struct Workspace {
    pub set: Arc<FeatureSet>,
    pub folder: Option<PathBuf>,
    pub game_version: String,
    pub mods: IndexMap<String, ModInfo>,
    pub files: Vec<ConfigFile>,
    pub settings: Vec<Setting>,
    pub index: HashMap<(String, String), usize>,
    pub changed: BTreeSet<usize>,
    pub priority: HashMap<String, String>,
    pub overrides: HashMap<String, String>,
    pub features: Vec<Feature>,
    pub choices: IndexMap<String, Vec<String>>,
    pub owner: HashMap<String, String>,
    pub shared: Vec<usize>,
    pub unique: Vec<usize>,
    ruled: Vec<usize>,
}

fn features_of(set: &FeatureSet) -> Vec<Feature> {
    set.features
        .iter()
        .enumerate()
        .map(|(i, f)| Feature { index: i, area: f.area.clone(), name: f.name.clone(), key: format!("{}/{}", f.area, f.name),
                                switches: IndexMap::new(), winner: None })
        .collect()
}

fn expand_home(folder: &Path) -> PathBuf {
    let s = folder.to_string_lossy();
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Some(h) = crate::prefs::home() {
            return h.join(s[1..].trim_start_matches(['/', '\\']));
        }
    }
    folder.to_path_buf()
}

impl Workspace {
    pub fn new(set: Arc<FeatureSet>, priority: HashMap<String, String>, overrides: HashMap<String, String>,
               game_version: &str) -> Workspace {
        let features = features_of(&set);
        let mut ws = Workspace { set, folder: None, game_version: game_version.into(), mods: IndexMap::new(), files: Vec::new(),
                                 settings: Vec::new(), index: HashMap::new(), changed: BTreeSet::new(), priority, overrides,
                                 features, choices: IndexMap::new(), owner: HashMap::new(), shared: Vec::new(),
                                 unique: Vec::new(), ruled: Vec::new() };
        ws.move_overrides();
        ws
    }

    fn move_overrides(&mut self) {
        let keys: HashSet<&str> = self.features.iter().map(|f| f.key.as_str()).collect();
        let mut stale: Vec<String> = self.overrides.keys().filter(|k| !keys.contains(k.as_str())).cloned().collect();
        stale.sort();
        for old in stale {
            let moved = self
                .features
                .iter()
                .filter(|f| old.strip_suffix(f.name.as_str()).is_some_and(|area| area.len() > 1 && area.ends_with('/')))
                .max_by_key(|f| f.name.len());
            if let Some(f) = moved.filter(|f| !self.overrides.contains_key(&f.key)) {
                let key = f.key.clone();
                let mod_name = self.overrides.remove(&old).expect("listed above");
                self.overrides.insert(key, mod_name);
            }
        }
    }

    pub fn load(&mut self, folder: &Path) -> Result<(), String> {
        let folder = expand_home(folder);
        if !folder.is_dir() {
            return Err(format!("Folder not found: {}", folder.display()));
        }
        let mut b = Building::default();
        let set = Arc::clone(&self.set);
        for (name, spec) in &set.mods {
            let paths = find_files(&folder, spec);
            b.add(&set, name, spec.dir.is_some(), &paths, false);
        }
        let claimed = b.claimed.clone();
        for (name, found) in discover_mods(&folder, &claimed, &set) {
            b.add(&set, &name, false, &found.paths, true);
            if b.mods[&name].loaded() {
                let m = b.mods.get_mut(&name).expect("just added");
                m.installed = Some(found.version.clone());
                m.jar = Some(found.jar.clone());
            } else {
                b.mods.shift_remove(&name);
            }
        }
        self.folder = Some(folder);
        self.mods = b.mods;
        self.files = b.files;
        self.settings = b.settings;
        self.index = b.index;
        self.changed.clear();
        self.ruled.clear();
        self.resolve_features();
        self.recompute();
        Ok(())
    }

    pub fn attach_installed(&mut self) {
        let Some(folder) = &self.folder else { return };
        let mods_dir = folder.parent().map(|p| p.join("mods")).unwrap_or_else(|| PathBuf::from("mods"));
        for (name, (version, jar)) in installed_jars(&mods_dir, &self.set) {
            if let Some(m) = self.mods.get_mut(&name) {
                m.installed = Some(version);
                m.jar = Some(jar);
            }
        }
    }

    pub fn set_feature_set(&mut self, set: Arc<FeatureSet>) {
        self.features = features_of(&set);
        self.set = set;
        self.move_overrides();
        if self.folder.is_some() {
            self.resolve_features();
            self.recompute();
        }
    }

    pub fn use_feature_set(&mut self, set: Arc<FeatureSet>) -> Result<(), String> {
        self.set_feature_set(set);
        match self.folder.clone() {
            Some(folder) => self.load(&folder),
            None => Ok(()),
        }
    }

    pub fn set_game_version(&mut self, version: &str) {
        self.game_version = version.into();
        if self.folder.is_some() {
            self.resolve_features();
            self.recompute();
        }
    }

    fn match_key(&self, mod_name: &str, key: &str, by_leaf: &HashMap<String, Vec<usize>>) -> Vec<usize> {
        if key.starts_with('*') {
            let tail = key.trim_start_matches(['*', '.']);
            let dotted = format!(".{tail}");
            let leaf = tail.rsplit('.').next().unwrap_or(tail);
            return by_leaf
                .get(leaf)
                .map(|v| v.iter().copied().filter(|&u| self.settings[u].key == tail || self.settings[u].key.ends_with(&dotted)).collect())
                .unwrap_or_default();
        }
        self.index.get(&(mod_name.to_string(), key.to_string())).map(|&u| vec![u]).unwrap_or_default()
    }

    fn resolve_features(&mut self) {
        let mut leaf_index: HashMap<String, HashMap<String, Vec<usize>>> = HashMap::new();
        let set = Arc::clone(&self.set);
        let mut all = Vec::with_capacity(self.features.len());
        for spec in &set.features {
            let mut switches = IndexMap::new();
            for (mod_name, sw) in &spec.mods {
                if !self.mods.get(mod_name).is_some_and(ModInfo::loaded) {
                    continue;
                }
                if matches!(sw, crate::features::SwitchSpec::NoSwitch) {
                    switches.insert(mod_name.clone(), Vec::new());
                    continue;
                }
                if !leaf_index.contains_key(mod_name) {
                    let mut d: HashMap<String, Vec<usize>> = HashMap::new();
                    for &u in &self.mods[mod_name].settings {
                        let leaf = self.settings[u].key.rsplit('.').next().unwrap_or("").to_string();
                        d.entry(leaf).or_default().push(u);
                    }
                    leaf_index.insert(mod_name.clone(), d);
                }
                let by_leaf = &leaf_index[mod_name];
                for keys in switch_names(sw, &self.game_version) {
                    let (mut found, mut seen) = (Vec::new(), HashSet::new());
                    for key in keys.iter() {
                        for u in self.match_key(mod_name, key, by_leaf) {
                            let s = &self.settings[u];
                            if s.value.is_boolean() && !s.locked && seen.insert(u) {
                                found.push(u);
                            }
                        }
                    }
                    if !found.is_empty() {
                        switches.insert(mod_name.clone(), found);
                        break;
                    }
                }
            }
            all.push(switches);
        }
        for (f, switches) in self.features.iter_mut().zip(all) {
            f.switches = switches;
        }
    }

    pub fn live_features(&self, area: Option<&str>) -> Vec<usize> {
        self.features.iter().filter(|f| f.live() && area.is_none_or(|a| f.area == a)).map(|f| f.index).collect()
    }

    pub fn recompute(&mut self) {
        for &u in &self.ruled {
            let s = &mut self.settings[u];
            (s.rec, s.shared, s.feature, s.order) = (None, false, None, (0, 0, 0, 0));
            s.domain.clear();
        }
        for m in self.mods.values_mut() {
            m.shared = 0;
        }
        let live = self.live_features(None);
        let mut choices: HashMap<String, Vec<String>> = HashMap::new();
        for &fi in &live {
            let f = &self.features[fi];
            let pool = choices.entry(f.area.clone()).or_default();
            for m in f.switches.keys() {
                if !pool.contains(m) {
                    pool.push(m.clone());
                }
            }
        }
        self.choices = self.set.areas.iter().filter_map(|a| choices.remove(a).map(|p| (a.clone(), p))).collect();
        let split: HashMap<&str, &str> = self.set.split_from.iter().map(|(new, old)| (new.as_str(), old.as_str())).collect();
        let mut owner: HashMap<String, String> = HashMap::new();
        for later in [false, true] {
            for (area, pool) in self.choices.iter().filter(|(a, _)| split.contains_key(a.as_str()) == later) {
                let want = self
                    .priority
                    .get(area)
                    .or_else(|| split.get(area.as_str()).and_then(|old| owner.get(*old)))
                    .filter(|w| pool.contains(w))
                    .cloned();
                owner.insert(area.clone(), want.unwrap_or_else(|| pool[0].clone()));
            }
        }
        self.owner = owner;

        let (mut ruled, mut seen) = (Vec::new(), HashSet::new());
        for f in &mut self.features {
            f.winner = None;
        }
        for fi in live {
            let (present, area, key) = {
                let f = &self.features[fi];
                (f.contenders(), f.area.clone(), f.key.clone())
            };
            let Some(owner) = self.owner.get(&area).cloned() else { continue };
            let winner = match self.overrides.get(&key) {
                Some(ov) if ov == OFF => None,
                Some(ov) if present.contains(ov) => Some(ov.clone()),
                _ => Some(if present.contains(&owner) { owner } else { present[0].clone() }),
            };
            self.features[fi].winner = winner.clone();
            let area_i = self.set.area_index(&area);
            let mut ranked = present.clone();
            ranked.sort_by_key(|m| Some(m) != winner.as_ref());
            for (rank, m) in ranked.iter().enumerate() {
                let uids = self.features[fi].switches[m].clone();
                for (j, u) in uids.into_iter().enumerate() {
                    if !seen.insert(u) {
                        continue;
                    }
                    let s = &mut self.settings[u];
                    s.rec = Some(Value::Bool(Some(m) == winner.as_ref()));
                    s.shared = true;
                    s.domain = area.clone();
                    s.feature = Some(fi);
                    s.order = (area_i, fi, rank, j);
                    if let Some(info) = self.mods.get_mut(m) {
                        info.shared += 1;
                    }
                    ruled.push(u);
                }
            }
        }
        for p in &self.set.preferred {
            if let Some(&u) = self.index.get(&(p.mod_name.clone(), p.key.clone())) {
                let s = &mut self.settings[u];
                if !s.shared && !s.locked && s.value.is_boolean() == p.value.is_boolean() {
                    s.rec = Some(p.value.clone());
                    ruled.push(u);
                }
            }
        }
        let mut shared: Vec<usize> = ruled.iter().copied().filter(|&u| self.settings[u].shared).collect();
        shared.sort_by_key(|&u| self.settings[u].order);
        self.shared = shared;
        self.unique = self.settings.iter().filter(|s| !s.shared && !s.layout).map(|s| s.uid).collect();
        self.ruled = ruled;
    }

    pub fn set_priority(&mut self, area: &str, mod_name: &str) {
        self.priority.insert(area.into(), mod_name.into());
        self.recompute();
    }

    pub fn set_override(&mut self, feature_key: &str, mod_name: Option<&str>) {
        match mod_name {
            None => self.overrides.remove(feature_key),
            Some(m) => self.overrides.insert(feature_key.into(), m.into()),
        };
        self.recompute();
    }

    pub fn conflicts(&self) -> Counts {
        let (mut by_mod, mut by_area, mut by_feature) = (HashMap::new(), HashMap::new(), HashMap::new());
        for &u in &self.ruled {
            let s = &self.settings[u];
            if s.is_conflict() {
                *by_mod.entry(s.mod_name.clone()).or_insert(0) += 1;
                if s.shared {
                    *by_area.entry(s.domain.clone()).or_insert(0) += 1;
                    if let Some(fi) = s.feature {
                        *by_feature.entry(self.features[fi].key.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        (by_mod, by_area, by_feature)
    }

    pub fn set_value(&mut self, uid: usize, value: Value) -> Result<(), String> {
        let s = &self.settings[uid];
        if s.locked {
            return Err(format!("{} › {} is a debug setting, which can't be edited", s.mod_name, s.key));
        }
        let node = node_mut(&mut self.files[s.cf].raw, &s.path).ok_or("the setting is no longer in its file")?;
        *node = value.clone();
        let s = &mut self.settings[uid];
        s.value = value;
        if same(&s.value, &s.orig) {
            self.changed.remove(&uid);
        } else {
            self.changed.insert(uid);
        }
        Ok(())
    }

    pub fn resolve(&mut self, area: Option<&str>, feature_key: Option<&str>) -> usize {
        let mut n = 0;
        for u in self.ruled.clone() {
            let s = &self.settings[u];
            if !s.is_conflict() {
                continue;
            }
            if area.is_some_and(|a| !(s.shared && s.domain == a)) {
                continue;
            }
            if feature_key.is_some_and(|k| !(s.shared && s.feature.is_some_and(|fi| self.features[fi].key == k))) {
                continue;
            }
            let rec = s.rec.clone().expect("a conflict has a recommendation");
            if self.set_value(u, rec).is_ok() {
                n += 1;
            }
        }
        n
    }

    pub fn dirty_files(&self) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for &u in &self.changed {
            let cf = self.settings[u].cf;
            if !out.contains(&cf) {
                out.push(cf);
            }
        }
        out
    }

    pub fn save(&mut self) -> (Vec<String>, Vec<String>) {
        let when = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let (mut saved, mut errors) = (Vec::new(), Vec::new());
        let mut by_file: HashMap<usize, Vec<usize>> = HashMap::new();
        for &u in &self.changed {
            by_file.entry(self.settings[u].cf).or_default().push(u);
        }
        let folder = self.folder.clone().unwrap_or_default();
        for cf in self.dirty_files() {
            let file = &mut self.files[cf];
            let name = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let shown = file.path.strip_prefix(&folder).unwrap_or(&file.path).to_string_lossy().replace('\\', "/");
            if let Err(e) = write_one(file, &name, &when) {
                errors.push(format!("{shown}: {e}"));
                continue;
            }
            for &u in &by_file[&cf] {
                let s = &mut self.settings[u];
                s.orig = s.value.clone();
                self.changed.remove(&u);
            }
            saved.push(shown);
        }
        (saved, errors)
    }
}

pub const KEEP_BACKUPS: usize = 5;

static BACKUP_STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{8}_\d{6})(?:_(\d+))?$").unwrap());

fn prune_backups(path: &Path, name: &str) {
    let Some(dir) = path.parent() else { return };
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let prefix = format!("{name}.bak_");
    let mut backups: Vec<((String, u64), PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let c = BACKUP_STAMP.captures(file.strip_prefix(&prefix)?)?;
            let n = c.get(2).map_or(0, |m| m.as_str().parse().unwrap_or(u64::MAX));
            Some(((c[1].to_string(), n), e.path()))
        })
        .collect();
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old) in backups.into_iter().skip(KEEP_BACKUPS) {
        let _ = std::fs::remove_file(old);
    }
}

fn write_one(file: &mut ConfigFile, name: &str, when: &str) -> Result<(), String> {
    if let Some(st) = file.stamp {
        if stamp(&file.path).map_err(|e| e.to_string())? != st {
            return Err("it was changed on disk after loading (is the game running?). Reload, then make the change again".into());
        }
    }
    if file.backup.is_none() {
        let mut bak = file.path.with_file_name(format!("{name}.bak_{when}"));
        let mut n = 1;
        while bak.exists() {
            bak = file.path.with_file_name(format!("{name}.bak_{when}_{n}"));
            n += 1;
        }
        copy_with_times(&file.path, &bak).map_err(|e| e.to_string())?;
        file.backup = Some(bak);
        prune_backups(&file.path, name);
    }
    let text = to_json_text(&file.raw, &file.indent) + "\n";
    atomic_write(&file.path, &text).map_err(|e| e.to_string())?;
    file.stamp = stamp(&file.path).ok();
    Ok(())
}

#[derive(Default)]
struct Building {
    mods: IndexMap<String, ModInfo>,
    files: Vec<ConfigFile>,
    settings: Vec<Setting>,
    index: HashMap<(String, String), usize>,
    claimed: HashSet<PathBuf>,
}

impl Building {
    fn add(&mut self, set: &FeatureSet, name: &str, has_dir: bool, paths: &[PathBuf], auto: bool) {
        let mut info = ModInfo::new(name, auto);
        for path in paths {
            let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let loaded = (|| -> Result<(Value, bool, Indent, Stamp), String> {
                let st = stamp(path).map_err(|e| e.to_string())?;
                if st.0 > MAX_FILE_BYTES {
                    return Err("file is larger than 25 MB".into());
                }
                let text = read_text(path).map_err(|e| e.to_string())?;
                let (raw, comments) = parse_jsonc(&text)?;
                Ok((raw, comments, detect_indent(&text), st))
            })();
            let (raw, comments, indent, st) = match loaded {
                Ok(x) => x,
                Err(e) => {
                    info.errors.push(format!("{file_name} ({e})"));
                    continue;
                }
            };
            if !(raw.is_object() || raw.is_array()) {
                info.errors.push(format!("{file_name} (not a JSON object)"));
                continue;
            }
            let cf = self.files.len();
            let prefix: Vec<String> = if has_dir || paths.len() > 1 {
                vec![path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()]
            } else {
                Vec::new()
            };
            for (real, shown, value) in leaves(&raw) {
                if real.is_empty() {
                    continue;
                }
                let shown: Vec<String> = prefix.iter().cloned().chain(shown).collect();
                let key = shown.join(".");
                let label = make_label(&set.labels, name, &key, &shown);
                let uid = self.settings.len();
                let hay = format!("{name} {label} {key}").to_lowercase();
                self.settings.push(Setting {
                    uid, mod_name: name.into(), cf, path: real, key: key.clone(), label, value: value.clone(),
                    orig: value.clone(), hay, shared: false, domain: String::new(), feature: None, rec: None,
                    order: (0, 0, 0, 0), locked: is_debug(&shown), layout: is_layout(&shown, value),
                });
                info.settings.push(uid);
                self.index.entry((name.to_string(), key)).or_insert(uid);
            }
            self.files.push(ConfigFile { path: path.clone(), raw, comments, backup: None, warned: false, indent, stamp: Some(st) });
            info.files.push(cf);
            self.claimed.insert(path.clone());
        }
        self.mods.insert(name.into(), info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_feature_set_never_leaves_settings_pointing_at_old_features() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        assert!(!ws.shared.is_empty(), "the dungeon map should be shared by Odin and Skyblocker");
        assert!(!ws.conflicts().0.is_empty(), "both maps are on, so one of them should be a conflict");

        let mut smaller = (*set).clone();
        smaller.features.clear();
        ws.set_feature_set(Arc::new(smaller));
        assert!(ws.shared.is_empty());
        assert!(ws.settings.iter().all(|s| s.feature.is_none() && !s.shared));
        assert!(ws.conflicts().2.is_empty());
    }

    #[test]
    fn overrides_follow_features_into_split_areas() {
        let set = Arc::new(FeatureSet::builtin());
        let overrides = HashMap::from([("Misc/Copy chat".to_string(), "Firmament".to_string()),
                                       ("Dungeons/Wither door / key highlight".to_string(), OFF.to_string()),
                                       ("GUI/HUD/TPS display".to_string(), "Odin".to_string()),
                                       ("Misc/Hide fog".to_string(), "Noba".to_string()),
                                       ("Visuals/Hide fog".to_string(), "Skyblocker".to_string()),
                                       ("Misc/Gone feature".to_string(), "Odin".to_string())]);
        let ws = Workspace::new(Arc::clone(&set), HashMap::new(), overrides, &set.default_game_version);
        assert_eq!(ws.overrides["Chat/Copy chat"], "Firmament");
        assert_eq!(ws.overrides["Dungeons/Wither door / key highlight"], OFF);
        assert_eq!(ws.overrides["GUI/HUD/TPS display"], "Odin");
        assert_eq!(ws.overrides["Visuals/Hide fog"], "Skyblocker");
        assert_eq!(ws.overrides["Misc/Hide fog"], "Noba");
        assert_eq!(ws.overrides["Misc/Gone feature"], "Odin");
        assert!(!ws.overrides.contains_key("Misc/Copy chat"));
        assert_eq!(ws.overrides.len(), 6);
    }

    #[test]
    fn split_areas_follow_their_old_area_until_picked() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"),
                       r#"[{"name": "Highlight", "enabled": true}, {"name": "Secret Clicked", "enabled": true}]"#).unwrap();
        std::fs::create_dir_all(dir.path().join("skyhanni")).unwrap();
        std::fs::write(dir.path().join("skyhanni/config.json"),
                       r#"{"dungeon": {"secretChime": {"enabled": true}, "objectHighlighter": {"starred": {"highlight": true}}}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        assert_eq!(ws.choices["Secrets"][0], "SkyHanni");
        assert_eq!(ws.owner["Dungeons"], "Odin");
        assert_eq!(ws.owner["Secrets"], "Odin");
        ws.set_priority("Dungeons", "SkyHanni");
        assert_eq!(ws.owner["Secrets"], "SkyHanni");
        ws.set_priority("Secrets", "Odin");
        ws.set_priority("Dungeons", "Odin");
        assert_eq!(ws.owner["Secrets"], "Odin");
        ws.set_priority("Dungeons", "SkyHanni");
        assert_eq!(ws.owner["Secrets"], "Odin");
    }

    #[test]
    fn saving_keeps_only_the_newest_backups() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("skyhanni")).unwrap();
        std::fs::write(d.join("skyhanni/config.json"), r#"{"chat": {"peekChat": 0}}"#).unwrap();
        let old = ["20250101_000000", "20250102_000000", "20250103_000000", "20250104_000000", "20250105_000000",
                   "20250105_000000_1", "20250105_000000_2", "20250105_000000_10"];
        for stamp in old {
            std::fs::write(d.join(format!("skyhanni/config.json.bak_{stamp}")), "{}").unwrap();
        }
        for other in ["config.json.bak_mine", "other.json.bak_20240101_000000", "config.json.bak_20240101_000000.txt"] {
            std::fs::write(d.join("skyhanni").join(other), "{}").unwrap();
        }
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(d).unwrap();
        let u = ws.settings.iter().position(|s| s.key == "chat.peekChat").unwrap();
        ws.set_value(u, serde_json::json!(3)).unwrap();
        let (_, errors) = ws.save();
        assert!(errors.is_empty(), "{errors:?}");
        let mut left: Vec<String> = std::fs::read_dir(d.join("skyhanni")).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != "config.json")
            .collect();
        left.sort();
        let newest = ws.files[0].backup.as_ref().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut want: Vec<String> = ["config.json.bak_20250105_000000_10", "config.json.bak_20250105_000000_2",
                                     "config.json.bak_20250105_000000_1", "config.json.bak_20250105_000000"]
            .iter().map(|s| s.to_string())
            .chain([newest, "config.json.bak_mine".into(), "other.json.bak_20240101_000000".into(),
                    "config.json.bak_20240101_000000.txt".into()])
            .collect();
        want.sort();
        assert_eq!(left, want);
    }

    #[test]
    fn saved_files_are_named_by_their_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("skyhanni")).unwrap();
        std::fs::create_dir_all(dir.path().join("noba")).unwrap();
        std::fs::write(dir.path().join("skyhanni/config.json"), r#"{"chat": {"peekChat": 0}}"#).unwrap();
        std::fs::write(dir.path().join("noba/config.json"), r#"{"misc": {"on": false}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        for u in 0..ws.settings.len() {
            let flipped = match &ws.settings[u].value {
                Value::Bool(b) => Value::Bool(!b),
                _ => serde_json::json!(7),
            };
            ws.set_value(u, flipped).unwrap();
        }
        let (mut saved, errors) = ws.save();
        saved.sort();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(saved, ["noba/config.json", "skyhanni/config.json"]);
    }
}
