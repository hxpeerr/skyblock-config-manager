use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use indexmap::IndexMap;
use regex_lite::Regex;
use serde_json::Value;

use crate::features::{FeatureSet, SwitchSpec};
use crate::fsutil::{atomic_write_bytes, atomic_write_checked, copy_with_times, find_files, hash_of, inside, refuse_read_only, stamp, Stamp};
use crate::jars::{discover_mods, installed_jars, mods_dir, scan_mods};
use crate::jsonc::{detect_indent, parse_jsonc, to_json_text, Indent};
use crate::par::par_map;
use crate::text::{is_debug, is_layout, make_label};
use crate::value::{for_each_leaf, node_mut, same, Seg};
use crate::versions::{switch_names, State};
use crate::{LEAVE, MAX_FILE_BYTES, OFF};

pub struct ConfigFile {
    pub path: PathBuf,
    pub root: PathBuf,
    pub raw: Value,
    pub comments: bool,
    pub backup: Option<PathBuf>,
    pub warned: bool,
    pub indent: Indent,
    pub stamp: Option<Stamp>,
    pub hash: Option<u64>,
}

pub struct Setting {
    pub m: usize,
    pub cf: usize,
    pub path: Box<[Seg]>,
    pub key: Box<str>,
    pub label: Box<str>,
    pub hay: Box<str>,
    pub value: Value,
    pub rec: Option<Value>,
    pub feature: Option<usize>,
    pub locked: bool,
    pub layout: bool,
    pub ignored: bool,
}

impl Setting {
    pub fn is_conflict(&self) -> bool {
        !self.ignored && self.rec.as_ref().is_some_and(|r| !same(&self.value, r))
    }

    pub fn shared(&self) -> bool {
        self.feature.is_some()
    }
}

pub struct ModInfo {
    pub name: String,
    pub search: String,
    pub files: Vec<usize>,
    pub errors: Vec<String>,
    pub settings: Range<usize>,
    pub shared: usize,
    pub installed: Option<String>,
    pub jar: Option<PathBuf>,
    pub latest: Option<(String, State)>,
    pub auto: bool,
    pub missing: bool,
    pub id: Option<String>,
    by_key: Vec<usize>,
}

impl ModInfo {
    fn new(name: &str, auto: bool) -> ModInfo {
        ModInfo { name: name.into(), search: name.to_lowercase(), files: Vec::new(), errors: Vec::new(), settings: 0..0, shared: 0,
                  installed: None, jar: None, latest: None, auto, missing: false, id: None, by_key: Vec::new() }
    }

    pub fn loaded(&self) -> bool {
        !self.files.is_empty()
    }
}

pub struct Feature {
    pub index: usize,
    pub area: String,
    pub area_index: usize,
    pub name: String,
    pub key: String,
    pub switches: IndexMap<String, Vec<usize>>,
    pub winner: Option<String>,
}

impl Feature {
    pub fn live(&self) -> bool {
        self.switches.len() > 1 && self.switches.values().any(|v| !v.is_empty())
    }

    /// The mods that can actually switch this feature. A mod with no on/off setting for it is in
    /// `switches` with an empty list, so it counts towards the feature being shared but is never a
    /// pick, which is what lets "Off in every mod" turn the feature off.
    pub fn pickable(&self) -> impl Iterator<Item = (&String, &Vec<usize>)> {
        self.switches.iter().filter(|(_, v)| !v.is_empty())
    }

    fn first_pickable(&self) -> Option<usize> {
        (0..self.switches.len()).find(|&i| self.switches.get_index(i).is_some_and(|(_, v)| !v.is_empty()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub by_mod: Vec<usize>,
    pub by_area: Vec<usize>,
    pub by_feature: Vec<usize>,
    pub shared: usize,
    pub unique: usize,
}

pub struct Workspace {
    pub set: Arc<FeatureSet>,
    pub folder: Option<PathBuf>,
    pub game_version: String,
    pub mods: IndexMap<String, ModInfo>,
    pub files: Vec<ConfigFile>,
    pub settings: Vec<Setting>,
    pub changed: BTreeMap<usize, Value>,
    pub priority: HashMap<String, String>,
    pub overrides: HashMap<String, String>,
    pub fallbacks: HashMap<String, String>,
    pub features: Vec<Feature>,
    pub choices: IndexMap<String, Vec<String>>,
    pub owner: HashMap<String, String>,
    pub shared: Vec<usize>,
    pub unique: Vec<usize>,
    pub unreadable: Vec<PathBuf>,
    ruled: Vec<usize>,
}

fn move_keys(features: &[Feature], areas: &[String], map: &mut HashMap<String, String>) {
    let keys: HashSet<&str> = features.iter().map(|f| f.key.as_str()).chain(areas.iter().map(String::as_str)).collect();
    let mut stale: Vec<String> = map.keys().filter(|k| !keys.contains(k.as_str())).cloned().collect();
    stale.sort();
    for old in stale {
        let moved = features
            .iter()
            .filter(|f| old.strip_suffix(f.name.as_str()).is_some_and(|area| area.len() > 1 && area.ends_with('/')))
            .max_by_key(|f| f.name.len());
        if let Some(f) = moved.filter(|f| !map.contains_key(&f.key)) {
            let value = map.remove(&old).expect("listed above");
            map.insert(f.key.clone(), value);
        }
    }
}

fn features_of(set: &FeatureSet) -> Vec<Feature> {
    set.features
        .iter()
        .enumerate()
        .map(|(i, f)| Feature { index: i, area: f.area.clone(), area_index: set.area_index(&f.area), name: f.name.clone(),
                                key: format!("{}/{}", f.area, f.name), switches: IndexMap::new(), winner: None })
        .collect()
}

pub fn expand_home(folder: &Path) -> PathBuf {
    let s = folder.to_string_lossy();
    if (s == "~" || s.starts_with("~/") || s.starts_with("~\\")) && let Some(h) = crate::prefs::home() {
        return h.join(s[1..].trim_start_matches(['/', '\\']));
    }
    folder.to_path_buf()
}

fn leaf(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

fn find_in(info: &ModInfo, settings: &[Setting], key: &str) -> Option<usize> {
    let start = info.by_key.partition_point(|&u| &*settings[u].key < key);
    let same = info.by_key[start..].iter().copied().take_while(|&u| &*settings[u].key == key);
    // A key that contains a dot can be one literal property or several nested ones. Prefer the
    // reading whose depth matches the number of dot-separated parts, so "gui.enabled" as a single
    // key never shadows {"gui": {"enabled": ...}} and the other way round.
    let depth = key.split('.').count();
    let mut first = None;
    for u in same {
        if first.is_none() {
            first = Some(u);
        }
        if settings[u].path.len() == depth {
            return Some(u);
        }
    }
    first
}

impl Workspace {
    pub fn new(set: Arc<FeatureSet>, priority: HashMap<String, String>, overrides: HashMap<String, String>,
               game_version: &str) -> Workspace {
        let features = features_of(&set);
        let mut ws = Workspace { set, folder: None, game_version: game_version.into(), mods: IndexMap::new(), files: Vec::new(),
                                 settings: Vec::new(), changed: BTreeMap::new(), priority, overrides, fallbacks: HashMap::new(), features,
                                 choices: IndexMap::new(), owner: HashMap::new(), shared: Vec::new(), unique: Vec::new(),
                                 unreadable: Vec::new(), ruled: Vec::new() };
        ws.move_overrides();
        ws
    }

    fn move_overrides(&mut self) {
        move_keys(&self.features, &self.set.areas, &mut self.overrides);
        move_keys(&self.features, &self.set.areas, &mut self.fallbacks);
    }

    pub fn picks(&self) -> (HashMap<String, String>, HashMap<String, String>, HashMap<String, String>) {
        (self.priority.clone(), self.overrides.clone(), self.fallbacks.clone())
    }

    pub fn set_picks(&mut self, priority: HashMap<String, String>, overrides: HashMap<String, String>, fallbacks: HashMap<String, String>) {
        self.priority = priority;
        self.overrides = overrides;
        self.fallbacks = fallbacks;
        self.move_overrides();
        self.recompute();
    }

    pub fn set_fallbacks(&mut self, fallbacks: HashMap<String, String>) {
        let (priority, overrides) = (std::mem::take(&mut self.priority), std::mem::take(&mut self.overrides));
        self.set_picks(priority, overrides, fallbacks);
    }

    pub fn load(&mut self, folder: &Path) -> Result<(), String> {
        let folder = expand_home(folder);
        if !folder.is_dir() {
            return Err(format!("Folder not found: {}", folder.display()));
        }
        let set = Arc::clone(&self.set);
        let jars = scan_mods(&mods_dir(&folder));
        let mut b = Building { root: folder.clone(), ..Building::default() };
        let known = set.mods.iter().map(|(name, spec)| Plan { name: name.clone(), prefixed: spec.dir.is_some(), paths: find_files(&folder, spec), found: None });
        b.add(&set, known.collect());
        for (name, (version, jar)) in installed_jars(&set, &jars) {
            if let Some(m) = b.mods.get_mut(&name) {
                m.installed = Some(version);
                m.jar = Some(jar);
            }
        }
        for (name, m) in b.mods.iter_mut() {
            m.missing = !jars.is_empty() && m.installed.is_none() && set.mods.get(name).is_some_and(|s| s.id.is_some());
        }
        let found = discover_mods(&folder, &b.claimed, &set, &jars);
        b.add(&set, found.into_iter().map(|(name, f)| Plan { name, prefixed: false, paths: f.paths, found: Some((f.id, f.version, f.jar)) }).collect());
        self.folder = Some(folder);
        self.mods = b.mods;
        self.files = b.files;
        self.settings = b.settings;
        self.unreadable = b.unreadable;
        self.changed.clear();
        self.ruled.clear();
        self.resolve_features();
        self.recompute();
        Ok(())
    }

    pub fn mod_name(&self, uid: usize) -> &str {
        &self.mods[self.settings[uid].m].name
    }

    pub fn find(&self, mod_name: &str, key: &str) -> Option<usize> {
        find_in(self.mods.get(mod_name)?, &self.settings, key)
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

    fn resolve_features(&mut self) {
        let mut by_leaf: HashMap<&str, HashMap<&str, Vec<usize>>> = HashMap::new();
        let mut all = Vec::with_capacity(self.features.len());
        for spec in &self.set.features {
            let mut switches = IndexMap::new();
            for (mod_name, sw) in &spec.mods {
                let Some(info) = self.mods.get(mod_name).filter(|m| m.loaded() && !m.missing) else { continue };
                if matches!(sw, SwitchSpec::NoSwitch) {
                    switches.insert(mod_name.clone(), Vec::new());
                    continue;
                }
                for keys in switch_names(sw, &self.game_version) {
                    let (mut found, mut seen) = (Vec::new(), HashSet::new());
                    for key in keys.iter() {
                        let hits: Vec<usize> = match key.strip_prefix('*') {
                            Some(tail) => {
                                let tail = tail.trim_start_matches(['*', '.']);
                                let leaves = by_leaf.entry(mod_name.as_str()).or_insert_with(|| {
                                    let mut d: HashMap<&str, Vec<usize>> = HashMap::new();
                                    for u in info.settings.clone() {
                                        d.entry(leaf(&self.settings[u].key)).or_default().push(u);
                                    }
                                    d
                                });
                                let dotted = format!(".{tail}");
                                leaves
                                    .get(leaf(tail))
                                    .map(|v| v.iter().copied().filter(|&u| &*self.settings[u].key == tail || self.settings[u].key.ends_with(&dotted)).collect())
                                    .unwrap_or_default()
                            }
                            None => self.find(mod_name, key).into_iter().collect(),
                        };
                        for u in hits {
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
            (s.rec, s.feature) = (None, None);
        }
        for m in self.mods.values_mut() {
            m.shared = 0;
        }
        let live = self.live_features(None);
        let mut choices: HashMap<&str, Vec<String>> = HashMap::new();
        for &fi in &live {
            let f = &self.features[fi];
            let pool = choices.entry(f.area.as_str()).or_default();
            for (m, _) in f.pickable() {
                if !pool.contains(m) {
                    pool.push(m.clone());
                }
            }
        }
        let choices: IndexMap<String, Vec<String>> =
            self.set.areas.iter().filter_map(|a| choices.remove(a.as_str()).map(|p| (a.clone(), p))).collect();
        let split: HashMap<&str, &str> = self.set.split_from.iter().map(|(new, old)| (new.as_str(), old.as_str())).collect();
        let mut owner: HashMap<String, String> = HashMap::new();
        for later in [false, true] {
            for (area, pool) in choices.iter().filter(|(a, _)| split.contains_key(a.as_str()) == later) {
                let usable = |w: &&String| pool.contains(*w);
                let follow = |old: &&str| self.priority.get(*old).filter(usable).or_else(|| owner.get(*old));
                let want = self
                    .priority
                    .get(area)
                    .filter(usable)
                    .or_else(|| self.fallbacks.get(area).filter(usable))
                    .or_else(|| split.get(area.as_str()).and_then(follow).filter(usable))
                    .cloned();
                owner.insert(area.clone(), want.unwrap_or_else(|| pool[0].clone()));
            }
        }
        self.choices = choices;
        self.owner = owner;

        let Workspace { features, settings, mods, overrides, fallbacks, owner, set, .. } = self;
        let (mut ruled, mut seen, mut order) = (Vec::new(), HashSet::new(), Vec::new());
        for f in features.iter_mut() {
            f.winner = None;
        }
        for fi in live {
            let f = &features[fi];
            let Some(owner) = owner.get(&f.area) else { continue };
            let pick = |m: &str| f.switches.get_index_of(m).filter(|&i| f.switches.get_index(i).is_some_and(|(_, v)| !v.is_empty()));
            let choice = overrides.get(&f.key).map(String::as_str);
            let winner = match choice {
                Some(OFF | LEAVE) => None,
                Some(ov) if pick(ov).is_some() => pick(ov),
                _ => Some(pick(owner).or_else(|| fallbacks.get(&f.key).and_then(|m| pick(m))).unwrap_or_else(|| f.first_pickable().unwrap_or(0))),
            };
            let leave = choice == Some(LEAVE);
            let ranked = winner.into_iter().chain((0..f.switches.len()).filter(|&i| f.switches.get_index(i).is_some_and(|(_, v)| !v.is_empty()) && Some(i) != winner));
            for (rank, i) in ranked.enumerate() {
                let (m, uids) = f.switches.get_index(i).expect("ranked from the switches");
                for (j, &u) in uids.iter().enumerate() {
                    if !seen.insert(u) {
                        continue;
                    }
                    let s = &mut settings[u];
                    s.rec = (!leave).then(|| Value::Bool(Some(i) == winner));
                    s.feature = Some(fi);
                    order.push(((f.area_index, fi, rank, j), u));
                    if let Some(info) = mods.get_mut(m) {
                        info.shared += 1;
                    }
                    ruled.push(u);
                }
            }
            let winner = winner.and_then(|i| f.switches.get_index(i)).map(|(m, _)| m.clone());
            features[fi].winner = winner;
        }
        for p in &set.preferred {
            let Some(info) = mods.get(&p.mod_name) else { continue };
            let Some(u) = find_in(info, settings, &p.key) else { continue };
            let s = &mut settings[u];
            if !s.shared() && !s.locked && s.value.is_boolean() == p.value.is_boolean() {
                s.rec = Some(p.value.clone());
                ruled.push(u);
            }
        }
        order.sort_unstable_by_key(|&(at, _)| at);
        self.shared = order.into_iter().map(|(_, u)| u).collect();
        self.unique = self.settings.iter().enumerate().filter(|(_, s)| !s.shared() && !s.layout).map(|(u, _)| u).collect();
        self.ruled = ruled;
    }

    pub fn follows<'a>(&'a self, feature: &'a Feature) -> Option<&'a str> {
        let owner = self.owner.get(&feature.area)?;
        let has = |m: &&String| feature.switches.get(m.as_str()).is_some_and(|v| !v.is_empty());
        Some(owner).filter(has).or_else(|| self.fallbacks.get(&feature.key).filter(has)).or_else(|| feature.pickable().next().map(|(m, _)| m)).map(String::as_str)
    }

    pub fn set_priority(&mut self, area: &str, mod_name: &str) {
        self.priority.insert(area.into(), mod_name.into());
        self.recompute();
    }

    pub fn pin_picks(&mut self) -> Vec<(String, String)> {
        let mut pinned = Vec::new();
        for (area, pool) in &self.choices {
            let Some(owner) = self.owner.get(area) else { continue };
            match self.priority.get(area) {
                None => pinned.push((area.clone(), owner.clone())),
                Some(pick) if !pool.contains(pick) => {
                    self.fallbacks.insert(area.clone(), owner.clone());
                }
                Some(_) => {}
            }
        }
        self.priority.extend(pinned.iter().cloned());
        for f in self.features.iter().filter(|f| f.live() && !self.overrides.contains_key(&f.key)) {
            let lacks = self.owner.get(&f.area).is_some_and(|m| f.switches.get(m.as_str()).is_none_or(Vec::is_empty));
            if let Some(w) = f.winner.as_ref().filter(|_| lacks) {
                self.fallbacks.insert(f.key.clone(), w.clone());
            }
        }
        pinned
    }

    pub fn set_override(&mut self, feature_key: &str, mod_name: Option<&str>) {
        match mod_name {
            None => self.overrides.remove(feature_key),
            Some(m) => self.overrides.insert(feature_key.into(), m.into()),
        };
        self.recompute();
    }

    /// Marks the settings whose `ignore_id` is in `ids` as ignored, so they stop counting as conflicts.
    pub fn set_ignored(&mut self, ids: &std::collections::HashSet<String>) {
        for u in 0..self.settings.len() {
            let s = &self.settings[u];
            let id = crate::prefs::ignore_id(&self.mods[s.m].name, &s.key);
            self.settings[u].ignored = ids.contains(&id);
        }
        self.recompute();
    }

    /// How many unsaved changes each dirty file holds, for the save preview.
    pub fn changed_per_file(&self) -> Vec<(usize, usize)> {
        let mut counts = vec![0usize; self.files.len()];
        for &u in self.changed.keys() {
            counts[self.settings[u].cf] += 1;
        }
        counts.iter().enumerate().filter(|(_, n)| **n > 0).map(|(f, n)| (f, *n)).collect()
    }

    pub fn conflicts(&self) -> Counts {
        let mut c = Counts { by_mod: vec![0; self.mods.len()], by_area: vec![0; self.set.areas.len()],
                             by_feature: vec![0; self.features.len()], shared: 0, unique: 0 };
        for &u in &self.ruled {
            let s = &self.settings[u];
            if !s.is_conflict() {
                continue;
            }
            c.by_mod[s.m] += 1;
            match s.feature {
                Some(fi) => {
                    c.by_area[self.features[fi].area_index] += 1;
                    c.by_feature[fi] += 1;
                    c.shared += 1;
                }
                None => c.unique += 1,
            }
        }
        c
    }

    pub fn set_value(&mut self, uid: usize, value: Value) -> Result<(), String> {
        let s = &self.settings[uid];
        if s.locked {
            return Err(format!("{} › {} is a debug setting, which can't be edited", self.mod_name(uid), s.key));
        }
        let node = node_mut(&mut self.files[s.cf].raw, &s.path).ok_or("the setting is no longer in its file")?;
        *node = value.clone();
        let s = &mut self.settings[uid];
        let old = std::mem::replace(&mut s.value, value);
        match self.changed.entry(uid) {
            Entry::Occupied(orig) => {
                if same(&s.value, orig.get()) {
                    orig.remove();
                }
            }
            Entry::Vacant(slot) => {
                if !same(&s.value, &old) {
                    slot.insert(old);
                }
            }
        }
        Ok(())
    }

    pub fn resolve(&mut self, area: Option<&str>, feature_key: Option<&str>) -> Vec<(usize, Value, Value)> {
        let mut done = Vec::new();
        for i in 0..self.ruled.len() {
            let u = self.ruled[i];
            let s = &self.settings[u];
            if !s.is_conflict() {
                continue;
            }
            let feature = s.feature.map(|fi| &self.features[fi]);
            if area.is_some_and(|a| feature.is_none_or(|f| f.area != a)) {
                continue;
            }
            if feature_key.is_some_and(|k| feature.is_none_or(|f| f.key != k)) {
                continue;
            }
            let (old, rec) = (s.value.clone(), s.rec.clone().expect("a conflict has a recommendation"));
            if self.set_value(u, rec.clone()).is_ok() {
                done.push((u, old, rec));
            }
        }
        done
    }

    pub fn restore_points(&self) -> Vec<RestorePoint> {
        let mut by_stamp: BTreeMap<String, Vec<(PathBuf, PathBuf)>> = BTreeMap::new();
        for path in self.files.iter().map(|f| &f.path).chain(&self.unreadable) {
            let mut taken = HashSet::new();
            for ((stamp, _), bak) in backups_of(path).into_iter().rev() {
                if taken.insert(stamp.clone()) {
                    by_stamp.entry(stamp).or_default().push((path.clone(), bak));
                }
            }
        }
        by_stamp.into_iter().rev().map(|(stamp, files)| RestorePoint { stamp, files, root: self.folder.clone().unwrap_or_default() }).collect()
    }

    pub fn dirty_files(&self) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for &u in self.changed.keys() {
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
        let folder = self.folder.clone().unwrap_or_default();
        for cf in self.dirty_files() {
            let file = &mut self.files[cf];
            let shown = file.path.strip_prefix(&folder).unwrap_or(&file.path).to_string_lossy().replace('\\', "/");
            if let Err(e) = write_one(file, &when) {
                errors.push(format!("{shown}: {e}"));
                continue;
            }
            let settings = &self.settings;
            self.changed.retain(|&u, _| settings[u].cf != cf);
            saved.push(shown);
        }
        (saved, errors)
    }
}

pub const KEEP_BACKUPS: usize = 5;

static BACKUP_STAMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{8}_\d{6})(?:_(\d+))?$").unwrap());

fn backups_of(path: &Path) -> Vec<((String, u64), PathBuf)> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let prefix = format!("{}.bak_", name.to_string_lossy());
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
    backups
}

fn prune_backups(path: &Path) {
    for (_, old) in backups_of(path).into_iter().skip(KEEP_BACKUPS) {
        let _ = std::fs::remove_file(old);
    }
}

pub(crate) fn backup(path: &Path, when: &str) -> Result<PathBuf, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut bak = path.with_file_name(format!("{name}.bak_{when}"));
    let mut n = 1;
    while bak.exists() {
        bak = path.with_file_name(format!("{name}.bak_{when}_{n}"));
        n += 1;
    }
    copy_with_times(path, &bak).map_err(|e| e.to_string())?;
    prune_backups(path);
    Ok(bak)
}

fn write_one(file: &mut ConfigFile, when: &str) -> Result<(), String> {
    if !inside(&file.root, &file.path) {
        return Err("it is a link that points outside the config folder, so it was left alone".into());
    }
    let (want_stamp, want_hash) = (file.stamp, file.hash);
    let root = file.root.clone();
    let unchanged = move |p: &Path| -> std::io::Result<()> {
        if !inside(&root, p) {
            return Err(std::io::Error::other("it is a link that points outside the config folder, so it was left alone"));
        }
        let changed = || {
            std::io::Error::other(
                "it was changed on disk after loading (is the game running?). Reload, then make the change again",
            )
        };
        if let Some(st) = want_stamp && stamp(p)? != st {
            return Err(changed());
        }
        if let Some(h) = want_hash && hash_of(p)? != h {
            return Err(changed());
        }
        Ok(())
    };
    unchanged(&file.path).map_err(|e| e.to_string())?;
    refuse_read_only(&file.path).map_err(|e| e.to_string())?;
    file.backup = Some(backup(&file.path, when)?);
    let text = to_json_text(&file.raw, &file.indent) + "\n";
    atomic_write_checked(&file.path, text.as_bytes(), unchanged).map_err(|e| e.to_string())?;
    file.stamp = stamp(&file.path).ok();
    file.hash = hash_of(&file.path).ok();
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestorePoint {
    pub stamp: String,
    pub files: Vec<(PathBuf, PathBuf)>,
    pub root: PathBuf,
}

impl RestorePoint {
    pub fn when(&self) -> String {
        chrono::NaiveDateTime::parse_from_str(&self.stamp, "%Y%m%d_%H%M%S")
            .map_or_else(|_| self.stamp.clone(), |t| t.format("%-d %b %Y, %H:%M").to_string())
    }

    pub fn restore(&self) -> Result<usize, String> {
        let when = chrono::Local::now().format("%Y%m%d_%H%M%S").to_string();
        let shown = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut data = Vec::with_capacity(self.files.len());
        for (path, from) in &self.files {
            if !inside(&self.root, path) {
                let why = if path.parent().is_some_and(|d| d.is_dir()) {
                    "it is a link that points outside the config folder"
                } else {
                    "its folder is no longer there"
                };
                return Err(format!("{}: {why}. Nothing was changed.", shown(path)));
            }
            refuse_read_only(path).map_err(|e| format!("{}: {e}. Nothing was changed.", shown(path)))?;
            data.push(std::fs::read(from).map_err(|e| format!("{}: {e}. Nothing was changed.", shown(path)))?);
        }
        for (done, ((path, _), bytes)) in self.files.iter().zip(data).enumerate() {
            let step = if path.exists() { backup(path, &when).map(|_| ()) } else { Ok(()) }
                .and_then(|()| atomic_write_bytes(path, &bytes).map_err(|e| e.to_string()));
            if let Err(e) = step {
                let kept = match done {
                    0 => "Nothing was changed.".to_string(),
                    n => format!("{} of {} were already put back.", n, self.files.len()),
                };
                return Err(format!("{}: {e}. {kept}", shown(path)));
            }
        }
        Ok(self.files.len())
    }
}

struct Plan {
    name: String,
    prefixed: bool,
    paths: Vec<PathBuf>,
    found: Option<(String, String, PathBuf)>,
}

struct Row {
    path: Box<[Seg]>,
    key: Box<str>,
    label: Box<str>,
    hay: Box<str>,
    value: Value,
    locked: bool,
    layout: bool,
}

struct Parsed {
    raw: Value,
    comments: bool,
    indent: Indent,
    stamp: Stamp,
    hash: u64,
    rows: Vec<Row>,
}

fn read_config(set: &FeatureSet, mod_name: &str, path: &Path, prefix: Option<String>) -> Result<Parsed, String> {
    let st = stamp(path).map_err(|e| e.to_string())?;
    if st.0 > MAX_FILE_BYTES {
        return Err("file is larger than 25 MB".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let hash = crate::fsutil::content_hash(&bytes);
    let text = crate::fsutil::text_of(bytes).map_err(|e| e.to_string())?;
    let (raw, comments) = parse_jsonc(&text)?;
    if !(raw.is_object() || raw.is_array()) {
        return Err("not a JSON object".into());
    }
    let given = set.labels.get(mod_name);
    let mut rows = Vec::new();
    for_each_leaf(&raw, prefix.as_deref(), |path, shown, value| {
        if path.is_empty() {
            return;
        }
        let key = shown.join(".");
        let label = make_label(given.and_then(|g| g.get(&key)), shown);
        let hay = format!("{label} {key}").to_lowercase();
        rows.push(Row { path: path.into(), locked: is_debug(shown), layout: is_layout(shown, value), key: key.into(), label: label.into(),
                        hay: hay.into(), value: value.clone() });
    });
    Ok(Parsed { indent: detect_indent(&text), raw, comments, stamp: st, hash, rows })
}

#[derive(Default)]
struct Building {
    mods: IndexMap<String, ModInfo>,
    files: Vec<ConfigFile>,
    settings: Vec<Setting>,
    claimed: HashSet<PathBuf>,
    unreadable: Vec<PathBuf>,
    root: PathBuf,
}

impl Building {
    fn add(&mut self, set: &FeatureSet, plans: Vec<Plan>) {
        let jobs: Vec<(usize, usize)> = plans.iter().enumerate().flat_map(|(p, plan)| (0..plan.paths.len()).map(move |f| (p, f))).collect();
        let mut parsed = par_map(&jobs, |&(p, f)| {
            let plan = &plans[p];
            let path = &plan.paths[f];
            let prefix = (plan.prefixed || plan.paths.len() > 1).then(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
            read_config(set, &plan.name, path, prefix)
        })
        .into_iter();
        for plan in plans {
            let m = self.mods.len();
            let mut info = ModInfo::new(&plan.name, plan.found.is_some());
            let start = self.settings.len();
            for path in plan.paths {
                let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let p = match parsed.next().expect("one result for every file") {
                    Ok(p) => p,
                    Err(e) => {
                        info.errors.push(format!("{file_name} ({e})"));
                        self.claimed.insert(path.clone());
                        self.unreadable.push(path);
                        continue;
                    }
                };
                let cf = self.files.len();
                self.settings.extend(p.rows.into_iter().map(|r| Setting {
                    m, cf, path: r.path, key: r.key, label: r.label, hay: r.hay, value: r.value, rec: None, feature: None,
                    locked: r.locked, layout: r.layout, ignored: false,
                }));
                self.files.push(ConfigFile { path: path.clone(), root: self.root.clone(), raw: p.raw, comments: p.comments, backup: None, warned: false,
                                             indent: p.indent, stamp: Some(p.stamp), hash: Some(p.hash) });
                info.files.push(cf);
                self.claimed.insert(path);
            }
            info.settings = start..self.settings.len();
            if let Some((id, version, jar)) = plan.found {
                if !info.loaded() {
                    continue;
                }
                info.id = Some(id);
                info.installed = Some(version);
                info.jar = Some(jar);
            }
            let mut by_key: Vec<usize> = info.settings.clone().collect();
            by_key.sort_by(|&a, &b| self.settings[a].key.cmp(&self.settings[b].key));
            info.by_key = by_key;
            self.mods.insert(plan.name, info);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_mods_sharing_a_map() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        (dir, ws)
    }

    #[test]
    fn ignored_settings_stop_counting_as_conflicts() {
        let (_dir, mut ws) = two_mods_sharing_a_map();
        let before = ws.conflicts().shared;
        assert!(before > 0, "both dungeon maps are on, so one is a conflict");
        let ids: std::collections::HashSet<String> = ws
            .settings
            .iter()
            .filter(|s| s.is_conflict())
            .map(|s| crate::prefs::ignore_id(&ws.mods[s.m].name, &s.key))
            .collect();
        ws.set_ignored(&ids);
        assert_eq!(ws.conflicts().shared, 0);
        assert!(ws.settings.iter().all(|s| !s.is_conflict()));
        ws.set_ignored(&std::collections::HashSet::new());
        assert_eq!(ws.conflicts().shared, before, "clearing the list brings the conflicts back");
    }

    #[test]
    fn counts_unsaved_changes_per_file() {
        let (_dir, mut ws) = two_mods_sharing_a_map();
        let done = ws.resolve(None, None);
        assert!(!done.is_empty());
        let per = ws.changed_per_file();
        assert_eq!(per.iter().map(|(_, n)| n).sum::<usize>(), ws.changed.len());
        assert!(per.iter().all(|(f, n)| *n > 0 && *f < ws.files.len()));
    }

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
        assert!(ws.conflicts().shared > 0, "both maps are on, so one of them should be a conflict");

        let mut smaller = (*set).clone();
        smaller.features.clear();
        ws.set_feature_set(Arc::new(smaller));
        assert!(ws.shared.is_empty());
        assert!(ws.settings.iter().all(|s| s.feature.is_none() && !s.shared()));
        assert!(ws.conflicts().by_feature.is_empty());
        assert_eq!(ws.conflicts().shared, 0);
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
    fn split_areas_follow_the_old_pick_even_when_it_left_the_old_area() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"),
                       r#"[{"name": "Render Optimizer", "enabled": true, "settings": {"Hide Explosion Particles": true}}]"#).unwrap();
        std::fs::create_dir_all(dir.path().join("NoFrills")).unwrap();
        std::fs::write(dir.path().join("NoFrills/Configuration.json"), r#"{"noRender": {"explosions": true}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::from([("Misc".to_string(), "Odin".to_string())]), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        assert!(!ws.choices.contains_key("Misc"));
        assert_eq!(ws.choices["Visuals"][0], "NoFrills");
        assert_eq!(ws.owner["Visuals"], "Odin");
        let f = ws.features.iter().find(|f| f.key == "Visuals/Hide explosion particles").unwrap();
        assert_eq!(f.winner.as_deref(), Some("Odin"));
        ws.set_priority("Visuals", "NoFrills");
        assert_eq!(ws.owner["Visuals"], "NoFrills");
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
        let u = ws.find("SkyHanni", "chat.peekChat").unwrap();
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

    #[test]
    fn settings_keep_their_order_and_can_be_found_by_key() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("firmament")).unwrap();
        std::fs::write(d.join("firmament/b.json"), r#"{"x": true, "y": 1}"#).unwrap();
        std::fs::write(d.join("firmament/a.json"), r#"{"x": false}"#).unwrap();
        std::fs::create_dir_all(d.join("odin")).unwrap();
        std::fs::write(d.join("odin/odin-config.json"), r#"[{"name": "Map", "enabled": true}, {"name": "Map", "enabled": false}]"#).unwrap();
        std::fs::write(d.join("skyblocker.json"), "{\"general\": {\"tabHud\": {\"tabHudEnabled\": true}},}").unwrap();
        std::fs::create_dir_all(d.join("skyhanni")).unwrap();
        std::fs::write(d.join("skyhanni/config.json"), "[1, 2").unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let load = || {
            let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
            ws.load(d).unwrap();
            ws
        };
        let ws = load();
        let rows: Vec<(&str, &str, bool)> = (0..ws.settings.len()).map(|u| (ws.mod_name(u), &*ws.settings[u].key, ws.settings[u].value == true)).collect();
        let by_mod: Vec<&str> = ws.mods.keys().map(String::as_str).collect();
        let ranks: Vec<usize> = rows.iter().map(|(m, _, _)| by_mod.iter().position(|n| n == m).unwrap()).collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "settings follow the order of the mods");
        let firmament: Vec<&str> = rows.iter().filter(|r| r.0 == "Firmament").map(|r| r.1).collect();
        assert_eq!(firmament, ["a.x", "b.x", "b.y"]);
        assert_eq!(ws.find("Odin", "Map.enabled").map(|u| ws.settings[u].value == true), Some(true));
        assert_eq!(ws.find("Skyblocker", "general.tabHud.tabHudEnabled").map(|u| ws.mod_name(u)), Some("Skyblocker"));
        assert_eq!(ws.find("Skyblocker", "general.tabHud"), None);
        assert_eq!(ws.find("Nobody", "x"), None);
        assert!(ws.mods["SkyHanni"].errors[0].starts_with("config.json ("), "{:?}", ws.mods["SkyHanni"].errors);
        assert!(!ws.files.iter().any(|f| f.comments));
        let again = load();
        let keys = |w: &Workspace| w.settings.iter().map(|s| (s.m, s.cf, s.key.clone())).collect::<Vec<_>>();
        assert_eq!(keys(&ws), keys(&again));
    }

    #[test]
    fn counts_conflicts_by_mod_area_and_feature() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::from([("Dungeons".into(), "Odin".into())]), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let c = ws.conflicts();
        let skyblocker = ws.mods.get_index_of("Skyblocker").unwrap();
        let dungeons = set.area_index("Dungeons");
        let map = ws.features.iter().position(|f| f.switches.len() == 2 && f.area == "Dungeons").unwrap();
        assert_eq!((c.by_mod[skyblocker], c.by_area[dungeons], c.by_feature[map], c.shared, c.unique), (1, 1, 1, 1, 0));
        assert_eq!(ws.features[map].winner.as_deref(), Some("Odin"));
        assert_eq!(ws.resolve(Some("Dungeons"), None).len(), 1);
        assert_eq!(ws.conflicts().shared, 0);
        let u = ws.changed.keys().copied().next().unwrap();
        assert_eq!(ws.changed[&u], Value::Bool(true));
        ws.set_value(u, Value::Bool(true)).unwrap();
        assert!(ws.changed.is_empty());
    }

    #[test]
    fn restores_files_as_they_were_before_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skyblocker.json");
        let original = r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#;
        std::fs::write(&path, original).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        assert!(ws.restore_points().is_empty());
        let u = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(u, Value::Bool(false)).unwrap();
        assert_eq!(ws.save().1, Vec::<String>::new());
        let points = ws.restore_points();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].files.len(), 1);
        assert_eq!(points[0].files[0].0, path);
        assert!(points[0].when().contains(' '));
        assert_eq!(points[0].restore(), Ok(1));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        ws.load(dir.path()).unwrap();
        assert_eq!(ws.settings[ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap()].value, Value::Bool(true));
    }

    #[test]
    fn restores_a_file_that_no_longer_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skyblocker.json");
        std::fs::write(&path, r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let u = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(u, Value::Bool(false)).unwrap();
        assert_eq!(ws.save().1, Vec::<String>::new());
        std::fs::write(&path, "{\"dungeons\": ").unwrap();
        ws.load(dir.path()).unwrap();
        assert!(ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").is_none());
        assert_eq!(ws.unreadable, vec![path.clone()]);
        let points = ws.restore_points();
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].restore(), Ok(1));
        ws.load(dir.path()).unwrap();
        assert!(ws.unreadable.is_empty());
        assert_eq!(ws.settings[ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap()].value, Value::Bool(true));
    }

    #[test]
    fn a_failed_restore_says_what_it_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skyblocker.json");
        std::fs::write(&path, "{}").unwrap();
        let point = RestorePoint { stamp: "20261214_120000".into(), files: vec![(path.clone(), dir.path().join("missing.bak"))], root: dir.path().to_path_buf() };
        let err = point.restore().unwrap_err();
        assert!(err.ends_with("Nothing was changed."), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
    }

    #[test]
    fn saved_areas_keep_their_mod_when_the_mod_list_changes_its_order() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}, "general": {"x": true}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut reordered = (*set).clone();
        for f in reordered.features.iter_mut().filter(|f| f.area == "Dungeons") {
            f.mods.reverse();
        }
        let reordered = Arc::new(reordered);
        let open = |set: &Arc<FeatureSet>, priority: HashMap<String, String>| {
            let mut ws = Workspace::new(Arc::clone(set), priority, HashMap::new(), &set.default_game_version);
            ws.load(dir.path()).unwrap();
            ws
        };
        let mut ws = open(&set, HashMap::new());
        let shown = ws.owner["Dungeons"].clone();
        assert_ne!(open(&reordered, HashMap::new()).owner["Dungeons"], shown, "the reordered list should recommend the other mod");
        assert!(ws.pin_picks().contains(&("Dungeons".to_string(), shown.clone())));
        assert!(ws.pin_picks().is_empty());
        assert_eq!(ws.resolve(Some("Dungeons"), None).len(), 1);
        assert_eq!(ws.save().1, Vec::<String>::new());
        let mut later = open(&reordered, ws.priority.clone());
        assert_eq!(later.owner["Dungeons"], shown);
        assert_eq!(later.conflicts().shared, 0);
        assert!(later.resolve(None, None).is_empty());
    }

    const TINY: &str = r#"{"format": 1, "revision": 1, "game_versions": ["26.2"], "default_game_version": "26.2", "areas": ["Misc", "Chat"], "preferred": [],
        "split_areas": {"Chat": "Misc"},
        "mods": {"Alpha": {"files": ["alpha.json"], "id": "alpha"}, "Beta": {"files": ["beta.json"], "id": "beta"}, "Gamma": {"files": ["gamma.json"], "id": "gamma"}},
        "features": [{"area": "Misc", "name": "One", "mods": {"Alpha": "one", "Beta": "one"}},
                     {"area": "Misc", "name": "Two", "mods": {"Beta": "two", "Gamma": "two"}},
                     {"area": "Chat", "name": "Three", "mods": {"Gamma": "three", "Beta": "three"}}]}"#;

    fn tiny(reversed: bool) -> Arc<FeatureSet> {
        let mut set = FeatureSet::parse(TINY, crate::features::Source::BuiltIn).unwrap();
        if reversed {
            set.features.iter_mut().for_each(|f| f.mods.reverse());
        }
        Arc::new(set)
    }

    fn tiny_folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for m in ["alpha", "beta", "gamma"] {
            std::fs::write(dir.path().join(format!("{m}.json")), r#"{"one": true, "two": true, "three": true}"#).unwrap();
        }
        dir
    }

    fn open_tiny(dir: &Path, set: Arc<FeatureSet>, priority: &HashMap<String, String>, fallbacks: &HashMap<String, String>) -> Workspace {
        let mut ws = Workspace::new(set, priority.clone(), HashMap::new(), "26.2");
        ws.set_fallbacks(fallbacks.clone());
        ws.load(dir).unwrap();
        ws
    }

    #[test]
    fn features_the_areas_mod_lacks_keep_their_mod_too() {
        let dir = tiny_folder();
        let open = |set: Arc<FeatureSet>, priority: &HashMap<String, String>, fallbacks: &HashMap<String, String>| open_tiny(dir.path(), set, priority, fallbacks);
        let none = HashMap::new();
        let mut ws = open(tiny(false), &none, &none);
        let two = |ws: &Workspace| ws.features.iter().find(|f| f.name == "Two").unwrap().winner.clone();
        assert_eq!((ws.owner["Misc"].as_str(), two(&ws).as_deref()), ("Alpha", Some("Beta")));
        assert_eq!(ws.pin_picks(), [("Misc".to_string(), "Alpha".to_string()), ("Chat".to_string(), "Gamma".to_string())]);
        assert_eq!(ws.fallbacks, HashMap::from([("Misc/Two".to_string(), "Beta".to_string())]));
        assert_eq!(ws.resolve(None, None).len(), 3);
        assert!(ws.save().1.is_empty());
        let unpinned = open(tiny(true), &none, &none);
        assert_eq!((unpinned.owner["Misc"].as_str(), unpinned.conflicts().shared), ("Beta", 4));
        let area_only = open(tiny(true), &ws.priority, &none);
        assert_eq!((area_only.owner["Misc"].as_str(), two(&area_only).as_deref(), area_only.conflicts().shared), ("Alpha", Some("Gamma"), 2));
        assert_eq!(area_only.owner["Chat"], "Gamma");
        let later = open(tiny(true), &ws.priority, &ws.fallbacks);
        assert_eq!((later.owner["Misc"].as_str(), two(&later).as_deref(), later.conflicts().shared), ("Alpha", Some("Beta"), 0));
        let mut overridden = open(tiny(true), &ws.priority, &ws.fallbacks);
        overridden.set_override("Misc/Two", Some("Gamma"));
        assert_eq!(two(&overridden).as_deref(), Some("Gamma"));
        let mut moved = HashMap::from([("Old area/Two".to_string(), "Beta".to_string())]);
        moved.insert("Misc/Gone".into(), "Gamma".into());
        let renamed = open(tiny(true), &ws.priority, &moved);
        assert_eq!(renamed.fallbacks.get("Misc/Two").map(String::as_str), Some("Beta"));
        assert_eq!(two(&renamed).as_deref(), Some("Beta"));
    }

    #[test]
    fn an_area_whose_saved_mod_left_keeps_the_mod_shown() {
        let dir = tiny_folder();
        let none = HashMap::new();
        let gone = HashMap::from([("Misc".to_string(), "Odin".to_string())]);
        let mut ws = open_tiny(dir.path(), tiny(false), &gone, &none);
        assert_eq!(ws.owner["Misc"], "Alpha");
        assert_eq!(ws.pin_picks(), [("Chat".to_string(), "Gamma".to_string())]);
        assert_eq!((ws.priority["Misc"].as_str(), ws.fallbacks.get("Misc").map(String::as_str)), ("Odin", Some("Alpha")));
        let later = open_tiny(dir.path(), tiny(true), &ws.priority, &ws.fallbacks);
        assert_eq!(later.owner["Misc"], "Alpha");
        let mut back = ws.priority.clone();
        back.insert("Misc".into(), "Beta".into());
        assert_eq!(open_tiny(dir.path(), tiny(true), &back, &ws.fallbacks).owner["Misc"], "Beta");
        let split = HashMap::from([("Misc".to_string(), "Beta".to_string()), ("Chat".to_string(), "Odin".to_string())]);
        assert_eq!(open_tiny(dir.path(), tiny(false), &split, &none).owner["Chat"], "Beta");
    }

    #[test]
    fn resolving_follows_feature_picks_and_preferred_values_but_not_debug_settings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"),
                       r#"{"dungeons": {"dungeonMap": {"enableMap": false}}, "quickNav": {"enableQuickNav": false}, "debug": {"debugMode": true}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::from([("Dungeons".into(), "Odin".into())]), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let map = ws.features.iter().find(|f| f.switches.len() == 2 && f.area == "Dungeons").unwrap().key.clone();
        let (sky, odin, nav, debug) = (ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap(), ws.find("Odin", "Dungeon Map.enabled").unwrap(),
                                       ws.find("Skyblocker", "quickNav.enableQuickNav").unwrap(), ws.find("Skyblocker", "debug.debugMode").unwrap());
        assert!(ws.settings[debug].locked);
        assert_eq!(ws.settings[nav].rec, Some(Value::Bool(true)));
        assert_eq!((ws.conflicts().shared, ws.conflicts().unique), (0, 1));
        ws.set_override(&map, Some("Skyblocker"));
        assert_eq!(ws.conflicts().shared, 2);
        assert_eq!(ws.resolve(Some("Dungeons"), None).len(), 2);
        assert_eq!((ws.settings[sky].value.clone(), ws.settings[odin].value.clone()), (Value::Bool(true), Value::Bool(false)));
        assert_eq!(ws.settings[nav].value, Value::Bool(false));
        ws.set_override(&map, Some(OFF));
        assert_eq!(ws.resolve(None, None).len(), 2);
        assert_eq!((ws.settings[sky].value.clone(), ws.settings[odin].value.clone(), ws.settings[nav].value.clone()),
                   (Value::Bool(false), Value::Bool(false), Value::Bool(true)));
        assert_eq!(ws.settings[debug].value, Value::Bool(true));
        assert!(ws.set_value(debug, Value::Bool(false)).unwrap_err().contains("debug setting"));
        ws.set_override(&map, None);
        assert_eq!(ws.features.iter().find(|f| f.key == map).unwrap().winner.as_deref(), Some("Odin"));
    }

    #[test]
    fn saving_stops_when_the_file_changed_after_loading() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skyblocker.json");
        std::fs::write(&path, r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let u = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(u, Value::Bool(false)).unwrap();
        let by_the_game = r#"{"dungeons": {"dungeonMap": {"enableMap": true, "scale": 2}}}"#;
        std::fs::write(&path, by_the_game).unwrap();
        let (saved, errors) = ws.save();
        assert!(saved.is_empty());
        assert!(errors[0].contains("changed on disk after loading"), "{errors:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), by_the_game);
        assert_eq!(ws.changed.len(), 1);
        ws.load(dir.path()).unwrap();
        let u = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(u, Value::Bool(false)).unwrap();
        assert_eq!(ws.save(), (vec!["skyblocker.json".to_string()], Vec::new()));
        let again = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(again, Value::Bool(true)).unwrap();
        assert_eq!(ws.save().1, Vec::<String>::new());
    }

    #[test]
    fn tells_which_mod_a_feature_uses_when_it_follows_the_area() {
        let dir = tiny_folder();
        let none = HashMap::new();
        let mut ws = open_tiny(dir.path(), tiny(false), &none, &none);
        let follows = |ws: &Workspace, name: &str| ws.follows(ws.features.iter().find(|f| f.name == name).unwrap()).map(str::to_string);
        assert_eq!(ws.owner["Misc"], "Alpha");
        assert_eq!((follows(&ws, "One").as_deref(), follows(&ws, "Two").as_deref()), (Some("Alpha"), Some("Beta")));
        ws.set_override("Misc/Two", Some(OFF));
        assert_eq!(ws.features.iter().find(|f| f.name == "Two").unwrap().winner, None);
        assert_eq!(follows(&ws, "Two").as_deref(), Some("Beta"));
        ws.set_override("Misc/Two", None);
        ws.set_fallbacks(HashMap::from([("Misc/Two".to_string(), "Gamma".to_string())]));
        assert_eq!(follows(&ws, "Two").as_deref(), Some("Gamma"));
        ws.set_priority("Misc", "Gamma");
        assert_eq!((follows(&ws, "One").as_deref(), follows(&ws, "Two").as_deref()), (Some("Alpha"), Some("Gamma")));
        for f in ws.features.iter().filter(|f| f.live()) {
            assert_eq!(ws.follows(f), f.winner.as_deref(), "{}", f.key);
        }
    }

    #[test]
    fn switching_picks_moves_the_ones_saved_under_an_old_area() {
        let dir = tiny_folder();
        let none = HashMap::new();
        let mut ws = open_tiny(dir.path(), tiny(false), &none, &none);
        let winner = |ws: &Workspace, name: &str| ws.features.iter().find(|f| f.name == name).unwrap().winner.clone();
        assert_eq!((ws.owner["Misc"].as_str(), winner(&ws, "One").as_deref(), winner(&ws, "Three").as_deref()), ("Alpha", Some("Alpha"), Some("Gamma")));
        let priority = HashMap::from([("Misc".to_string(), "Beta".to_string())]);
        let overrides = HashMap::from([("Old Area/One".to_string(), "Alpha".to_string()), ("Gone/Nothing".to_string(), "Beta".to_string())]);
        let fallbacks = HashMap::from([("Misc/Three".to_string(), "Beta".to_string())]);
        ws.set_picks(priority.clone(), overrides, fallbacks);
        assert_eq!(ws.overrides, HashMap::from([("Misc/One".to_string(), "Alpha".to_string()), ("Gone/Nothing".to_string(), "Beta".to_string())]));
        assert_eq!(ws.fallbacks, HashMap::from([("Chat/Three".to_string(), "Beta".to_string())]));
        assert_eq!((ws.owner["Misc"].as_str(), winner(&ws, "One").as_deref(), winner(&ws, "Two").as_deref()), ("Beta", Some("Alpha"), Some("Beta")));
        assert_eq!(ws.picks(), (priority.clone(), ws.overrides.clone(), ws.fallbacks.clone()));
        ws.set_fallbacks(HashMap::from([("Old/Two".to_string(), "Gamma".to_string())]));
        assert_eq!((ws.priority.clone(), ws.overrides.len(), ws.fallbacks.clone()), (priority, 2, HashMap::from([("Misc/Two".to_string(), "Gamma".to_string())])));
    }

    #[test]
    fn a_read_only_file_is_left_alone_without_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skyblocker.json");
        let original = r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#;
        std::fs::write(&path, original).unwrap();
        let earlier = dir.path().join("skyblocker.json.bak_20261201_101500");
        std::fs::write(&earlier, r#"{"dungeons": {"dungeonMap": {"enableMap": false}}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let u = ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap();
        ws.set_value(u, Value::Bool(false)).unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms.clone()).unwrap();
        let names = || {
            let mut all: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            all.sort();
            all
        };
        let (saved, errors) = ws.save();
        let restored = ws.restore_points()[0].restore();
        let left = names();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        for file in &left {
            let _ = std::fs::set_permissions(dir.path().join(file), perms.clone());
        }
        assert!(saved.is_empty());
        assert_eq!(errors, ["skyblocker.json: the file is read-only"]);
        assert_eq!(restored, Err("skyblocker.json: the file is read-only. Nothing was changed.".to_string()));
        assert_eq!(left, ["skyblocker.json", "skyblocker.json.bak_20261201_101500"]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert_eq!(ws.changed.len(), 1);
    }

    #[test]
    fn mods_missing_from_the_mods_folder_are_left_out() {
        let jar = |path: &Path, id: &str| {
            let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, format!(r#"{{"id": "{id}", "version": "1.0"}}"#).as_bytes()).unwrap();
            z.finish().unwrap();
        };
        let dir = tempfile::tempdir().unwrap();
        let (config, mods) = (dir.path().join("config"), dir.path().join("mods"));
        std::fs::create_dir_all(config.join("odin")).unwrap();
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(config.join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::write(config.join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let open = || {
            let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
            ws.load(&config).unwrap();
            ws
        };
        let ws = open();
        assert!(!ws.mods["Skyblocker"].missing);
        assert_eq!(ws.conflicts().shared, 1);
        jar(&mods.join("odin.jar"), "odin");
        jar(&mods.join("skyblocker.jar.disabled"), "skyblocker");
        let ws = open();
        assert!(ws.mods["Skyblocker"].missing && !ws.mods["Odin"].missing);
        assert_eq!(ws.conflicts().shared, 0);
        assert!(ws.shared.is_empty());
        assert!(ws.unique.contains(&ws.find("Skyblocker", "dungeons.dungeonMap.enableMap").unwrap()));
        jar(&mods.join("skyblocker.jar"), "skyblocker");
        let ws = open();
        assert!(!ws.mods["Skyblocker"].missing);
        assert_eq!(ws.conflicts().shared, 1);
    }

    #[test]
    fn a_feature_left_as_is_stays_shared_without_a_recommendation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"dungeons": {"dungeonMap": {"enableMap": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("odin")).unwrap();
        std::fs::write(dir.path().join("odin/odin-config.json"), r#"[{"name": "Dungeon Map", "enabled": true}]"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let map = ws.features.iter().position(|f| f.switches.len() == 2 && f.area == "Dungeons").unwrap();
        let key = ws.features[map].key.clone();
        ws.set_override(&key, Some(LEAVE));
        assert_eq!(ws.features[map].winner, None);
        assert_eq!(ws.shared.len(), 2);
        assert!(ws.shared.iter().all(|&u| ws.settings[u].shared() && ws.settings[u].rec.is_none()));
        assert_eq!(ws.conflicts().shared, 0);
        assert!(ws.resolve(None, None).is_empty());
        ws.set_override(&key, None);
        assert_eq!(ws.conflicts().shared, 1);
    }

    #[test]
    fn a_link_out_of_the_config_folder_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("notes.json");
        std::fs::write(&target, r#"{"keep": true}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("skyhanni")).unwrap();
        let link = dir.path().join("skyhanni/config.json");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&target, &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&target, &link);
        if made.is_err() {
            return;
        }
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        assert!(ws.find("SkyHanni", "chat.peekChat").is_none(), "the link was loaded");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), r#"{"keep": true}"#);
    }

    #[test]
    fn every_save_takes_its_own_backup() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("skyhanni")).unwrap();
        std::fs::write(d.join("skyhanni/config.json"), r#"{"chat": {"peekChat": 0}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(d).unwrap();
        let u = ws.find("SkyHanni", "chat.peekChat").unwrap();
        ws.set_value(u, serde_json::json!(3)).unwrap();
        assert!(ws.save().1.is_empty());
        ws.set_value(u, serde_json::json!(4)).unwrap();
        assert!(ws.save().1.is_empty());
        let backups: Vec<String> = std::fs::read_dir(d.join("skyhanni")).unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak_"))
            .collect();
        assert_eq!(backups.len(), 2, "{backups:?}");
        let contents: Vec<String> = std::fs::read_dir(d.join("skyhanni")).unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains(".bak_"))
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect();
        assert!(contents.iter().any(|c| c.contains("\"peekChat\":3")), "{contents:?}");
    }

    #[test]
    fn a_same_size_rewrite_on_disk_is_still_caught() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::create_dir_all(d.join("skyhanni")).unwrap();
        let path = d.join("skyhanni/config.json");
        std::fs::write(&path, r#"{"chat": {"peekChat": 0}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(d).unwrap();
        let u = ws.find("SkyHanni", "chat.peekChat").unwrap();
        ws.set_value(u, serde_json::json!(3)).unwrap();
        // Same length, and the timestamp is put back, so only the contents differ.
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, r#"{"chat": {"peekChat": 9}}"#).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(before).unwrap();
        let (saved, errors) = ws.save();
        assert!(saved.is_empty(), "{saved:?}");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("changed on disk"), "{errors:?}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"peekChat\": 9"));
    }

    #[test]
    fn a_mod_that_cannot_switch_a_feature_stays_out_of_the_pick_pool() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skyblocker.json"), r#"{"inventory": {"button": {"enabled": true}}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("firmament")).unwrap();
        std::fs::write(dir.path().join("firmament/config.json"), r#"{"inventory": {"buttons": true}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        for f in &ws.features {
        assert!(f.pickable().all(|(_, v)| !v.is_empty()), "{} kept an empty switch list", f.key);
        }
    }

    #[test]
    fn a_dotted_key_prefers_the_reading_that_matches_its_depth() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("skyhanni")).unwrap();
        std::fs::write(dir.path().join("skyhanni/config.json"), r#"{"gui.enabled": false, "gui": {"enabled": true}}"#).unwrap();
        let set = Arc::new(FeatureSet::builtin());
        let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), &set.default_game_version);
        ws.load(dir.path()).unwrap();
        let nested = ws.find("SkyHanni", "gui.enabled").unwrap();
        assert_eq!(ws.settings[nested].path.len(), 2);
        assert_eq!(ws.settings[nested].value, serde_json::json!(true));
    }

    #[test]
    fn a_mod_with_no_switch_is_never_followed_or_treated_as_having_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("alpha.json"), r#"{"one": true}"#).unwrap();
        std::fs::write(dir.path().join("beta.json"), r#"{"one": true, "two": true}"#).unwrap();
        std::fs::write(dir.path().join("gamma.json"), r#"{"two": true}"#).unwrap();
        let spec = r#"{"format": 1, "revision": 1, "game_versions": ["26.2"], "default_game_version": "26.2", "areas": ["Misc"], "preferred": [],
            "mods": {"Alpha": {"files": ["alpha.json"], "id": "alpha"}, "Beta": {"files": ["beta.json"], "id": "beta"}, "Gamma": {"files": ["gamma.json"], "id": "gamma"}},
            "features": [{"area": "Misc", "name": "One", "mods": {"Alpha": "one", "Beta": "one"}},
                         {"area": "Misc", "name": "Two", "mods": {"Alpha": null, "Beta": "two", "Gamma": "two"}}]}"#;
        let set = Arc::new(FeatureSet::parse(spec, crate::features::Source::BuiltIn).unwrap());
        let mut ws = Workspace::new(set, HashMap::from([("Misc".to_string(), "Alpha".to_string())]), HashMap::new(), "26.2");
        ws.load(dir.path()).unwrap();
        let two = ws.features.iter().find(|f| f.name == "Two").unwrap();
        assert_eq!(two.winner.as_deref(), Some("Beta"));
        assert_eq!(ws.follows(two), Some("Beta"));
        ws.pin_picks();
        assert_eq!(ws.fallbacks.get("Misc/Two").map(String::as_str), Some("Beta"));
    }
}
