use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::jsonc::parse_jsonc;
use crate::versions::vtuple;

pub const FORMAT: u64 = 1;
pub const BUILTIN: &str = include_str!("../../features.jsonc");

#[derive(Clone, Debug, PartialEq)]
pub enum Keys {
    One(String),
    Many(Vec<String>),
}

impl Keys {
    pub fn iter(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Keys::One(k) => Box::new(std::iter::once(k.as_str())),
            Keys::Many(ks) => Box::new(ks.iter().map(String::as_str)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SwitchSpec {
    NoSwitch,
    Keys(Keys),
    ByVersion(Vec<(String, Keys)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModSpec {
    pub files: Vec<String>,
    pub dir: Option<String>,
    pub id: Option<String>,
    pub old_ids: Vec<String>,
    pub slug: Option<String>,
    pub curseforge: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureSpec {
    pub area: String,
    pub name: String,
    pub mods: Vec<(String, SwitchSpec)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferred {
    pub mod_name: String,
    pub key: String,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    BuiltIn,
    Downloaded(PathBuf),
    UserFile(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureSet {
    pub revision: u64,
    pub game_versions: Vec<String>,
    pub default_game_version: String,
    pub mods: IndexMap<String, ModSpec>,
    pub areas: Vec<String>,
    pub split_from: Vec<(String, String)>,
    pub features: Vec<FeatureSpec>,
    pub preferred: Vec<Preferred>,
    pub labels: HashMap<String, HashMap<String, String>>,
    pub source: Source,
}

impl FeatureSet {
    pub fn builtin() -> FeatureSet {
        FeatureSet::parse(BUILTIN, Source::BuiltIn).expect("the built-in features.jsonc is valid")
    }

    pub fn parse(text: &str, source: Source) -> Result<FeatureSet, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (value, _) = parse_jsonc(text)?;
        let root = value.as_object().ok_or("the file isn't a JSON object")?;

        let format = uint(root.get("format"), "format")?;
        if format > FORMAT {
            return Err(format!("it's format {format}, which needs a newer version of the app"));
        }
        let revision = uint(root.get("revision"), "revision")?;

        let game_versions = strings(root.get("game_versions"), "game_versions")?;
        if game_versions.is_empty() {
            return Err("game_versions is empty".into());
        }
        let default_game_version = string(root.get("default_game_version"), "default_game_version")?;
        if !game_versions.contains(&default_game_version) {
            return Err("default_game_version isn't one of game_versions".into());
        }

        let mut mods = IndexMap::new();
        for (name, spec) in object(root.get("mods"), "mods")? {
            let at = format!("mods.{name}");
            let spec = spec.as_object().ok_or(format!("{at} isn't an object"))?;
            let files = match spec.get("files") {
                None => Vec::new(),
                v => strings(v, &format!("{at}.files"))?,
            };
            for f in &files {
                safe_path(f, &format!("{at}.files"))?;
            }
            let dir = optional_string(spec.get("dir"), &format!("{at}.dir"))?;
            if let Some(d) = &dir {
                safe_path(d, &format!("{at}.dir"))?;
            }
            let curseforge = match spec.get("curseforge") {
                None | Some(Value::Null) => None,
                v => Some(uint(v, &format!("{at}.curseforge"))?),
            };
            mods.insert(
                name.clone(),
                ModSpec {
                    files,
                    dir,
                    id: optional_string(spec.get("id"), &format!("{at}.id"))?,
                    old_ids: match spec.get("old_ids") {
                        None => Vec::new(),
                        v => strings(v, &format!("{at}.old_ids"))?,
                    },
                    slug: optional_string(spec.get("slug"), &format!("{at}.slug"))?.map(|s| safe_slug(&s, &format!("{at}.slug"))).transpose()?,
                    curseforge,
                },
            );
        }

        let areas = strings(root.get("areas"), "areas")?;
        if areas.is_empty() || areas.iter().collect::<HashSet<_>>().len() != areas.len() {
            return Err("areas is empty or lists an area twice".into());
        }
        let mut split_from = Vec::new();
        if let Some(v) = root.get("split_areas") {
            for (new, old) in object(Some(v), "split_areas")? {
                if !areas.contains(new) {
                    return Err(format!("split_areas.{new} isn't one of the areas"));
                }
                split_from.push((new.clone(), string(Some(old), &format!("split_areas.{new}"))?));
            }
        }

        let mut features = Vec::new();
        for (i, f) in array(root.get("features"), "features")?.iter().enumerate() {
            let at = format!("features[{i}]");
            let f = f.as_object().ok_or(format!("{at} isn't an object"))?;
            let area = string(f.get("area"), &format!("{at}.area"))?;
            if !areas.contains(&area) {
                return Err(format!("{at}.area \"{area}\" isn't one of the areas"));
            }
            let name = string(f.get("name"), &format!("{at}.name"))?;
            let mut specs = Vec::new();
            for (mod_name, spec) in object(f.get("mods"), &format!("{at}.mods"))? {
                if !mods.contains_key(mod_name) {
                    return Err(format!("{at}.mods.{mod_name} isn't one of the mods"));
                }
                specs.push((mod_name.clone(), switch_spec(spec, &format!("{at}.mods.{mod_name}"))?));
            }
            features.push(FeatureSpec { area, name, mods: specs });
        }

        let mut preferred = Vec::new();
        for (i, p) in array(root.get("preferred"), "preferred")?.iter().enumerate() {
            let at = format!("preferred[{i}]");
            let p = p.as_object().ok_or(format!("{at} isn't an object"))?;
            preferred.push(Preferred {
                mod_name: string(p.get("mod"), &format!("{at}.mod"))?,
                key: string(p.get("key"), &format!("{at}.key"))?,
                value: p.get("value").cloned().ok_or(format!("{at}.value is missing"))?,
            });
        }

        let mut labels: HashMap<String, HashMap<String, String>> = HashMap::new();
        if let Some(v) = root.get("labels") {
            for (mod_name, keys) in object(Some(v), "labels")? {
                for (key, label) in object(Some(keys), &format!("labels.{mod_name}"))? {
                    let label = label.as_str().ok_or(format!("labels.{mod_name}.{key} isn't a string"))?;
                    labels.entry(mod_name.clone()).or_default().insert(key.clone(), label.to_string());
                }
            }
        }

        Ok(FeatureSet {
            revision,
            game_versions,
            default_game_version,
            mods,
            areas,
            split_from,
            features,
            preferred,
            labels,
            source,
        })
    }

    pub fn closest_version(&self, version: &str) -> &str {
        let lead: String = version.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let wanted = vtuple(&lead);
        if wanted.is_empty() {
            return &self.default_game_version;
        }
        let covered = || self.game_versions.iter().map(|g| (vtuple(g), g));
        let below = covered().filter(|(key, _)| *key <= wanted).max_by(|a, b| a.0.cmp(&b.0));
        below.or_else(|| covered().min_by(|a, b| a.0.cmp(&b.0))).map_or(self.default_game_version.as_str(), |(_, g)| g.as_str())
    }

    pub fn area_index(&self, area: &str) -> usize {
        self.areas.iter().position(|a| a == area).unwrap_or(self.areas.len())
    }

    pub fn describe(&self) -> String {
        match &self.source {
            Source::BuiltIn => format!("the built-in mod list (revision {})", self.revision),
            Source::Downloaded(_) => format!("the downloaded mod list (revision {})", self.revision),
            Source::UserFile(p) => format!("your mod list at {} (revision {})", p.display(), self.revision),
        }
    }
}

pub fn choose(user_file: Option<&Path>, cache_file: Option<&Path>) -> (FeatureSet, Vec<String>) {
    let mut notes = Vec::new();
    if user_file.is_none()
        && let Some(path) = crate::prefs::portable_features_file().filter(|p| p.is_file())
    {
        notes.push(format!("Ignored {}: set SCM_PORTABLE_FEATURES to any value to use it.", path.display()));
    }
    if let Some(path) = user_file.filter(|p| p.is_file()) {
        match read(path, Source::UserFile(path.to_path_buf())) {
            Ok(set) => return (set, notes),
            Err(e) => notes.push(format!("Ignored {}: {e}", path.display())),
        }
    }
    let builtin = FeatureSet::builtin();
    if let Some(path) = cache_file.filter(|p| p.is_file()) {
        match read(path, Source::Downloaded(path.to_path_buf())) {
            Ok(set) if set.revision > builtin.revision => return (set, notes),
            Ok(_) => {}
            Err(e) => notes.push(format!("Ignored the downloaded mod list ({e}).")),
        }
    }
    (builtin, notes)
}

pub fn read(path: &Path, source: Source) -> Result<FeatureSet, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    FeatureSet::parse(&text, source)
}

fn switch_spec(v: &Value, at: &str) -> Result<SwitchSpec, String> {
    match v {
        Value::Null => Ok(SwitchSpec::NoSwitch),
        Value::Object(by_version) => {
            if by_version.is_empty() {
                return Err(format!("{at} is empty"));
            }
            let mut out = Vec::new();
            for (version, keys) in by_version {
                out.push((version.clone(), keys_of(keys, &format!("{at}.{version}"))?));
            }
            Ok(SwitchSpec::ByVersion(out))
        }
        other => Ok(SwitchSpec::Keys(keys_of(other, at)?)),
    }
}

fn keys_of(v: &Value, at: &str) -> Result<Keys, String> {
    match v {
        Value::String(s) if !s.is_empty() => Ok(Keys::One(s.clone())),
        Value::Array(items) if !items.is_empty() => {
            let ks = strings(Some(v), at)?;
            if ks.iter().any(String::is_empty) || ks.len() != items.len() {
                return Err(format!("{at} has an empty key"));
            }
            Ok(Keys::Many(ks))
        }
        _ => Err(format!("{at} must be a key, a list of keys, an object of versions, or null")),
    }
}

fn safe_slug(s: &str, at: &str) -> Result<String, String> {
    let ok = !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if ok { Ok(s.to_string()) } else { Err(format!("{at}: \"{s}\" isn't a Modrinth slug")) }
}

fn safe_path(p: &str, at: &str) -> Result<(), String> {
    let path = Path::new(p);
    let ok = !p.is_empty()
        && !p.contains(':')
        && path.components().all(|c| matches!(c, Component::Normal(_)));
    if ok { Ok(()) } else { Err(format!("{at}: \"{p}\" isn't a path inside the config folder")) }
}

fn uint(v: Option<&Value>, at: &str) -> Result<u64, String> {
    v.and_then(Value::as_u64).ok_or(format!("{at} must be a whole number"))
}

fn string(v: Option<&Value>, at: &str) -> Result<String, String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Ok(s.clone()),
        _ => Err(format!("{at} must be text")),
    }
}

fn optional_string(v: Option<&Value>, at: &str) -> Result<Option<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(format!("{at} must be text")),
    }
}

fn strings(v: Option<&Value>, at: &str) -> Result<Vec<String>, String> {
    array(v, at)?
        .iter()
        .map(|x| x.as_str().map(str::to_string).ok_or(format!("{at} must be a list of text")))
        .collect()
}

fn array<'a>(v: Option<&'a Value>, at: &str) -> Result<&'a Vec<Value>, String> {
    v.and_then(Value::as_array).ok_or(format!("{at} must be a list"))
}

fn object<'a>(v: Option<&'a Value>, at: &str) -> Result<&'a Map<String, Value>, String> {
    v.and_then(Value::as_object).ok_or(format!("{at} must be an object"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_that_is_not_a_modrinth_slug_is_refused() {
        let text = r#"{"format": 1, "revision": 1, "game_versions": ["1.21.5"], "default_game_version": "1.21.5",
            "areas": ["Misc"], "mods": {"Bad": {"files": ["bad.json"], "slug": "../evil?x=1"}},
            "features": [{"area": "Misc", "name": "One", "mods": {"Bad": "on"}}]}"#;
        let err = FeatureSet::parse(text, Source::BuiltIn).unwrap_err();
        assert!(err.contains("isn't a Modrinth slug"), "{err}");
    }

    #[test]
    fn a_switch_for_a_mod_that_is_not_listed_is_refused() {
        let text = r#"{"format": 1, "revision": 1, "game_versions": ["1.21.5"], "default_game_version": "1.21.5",
            "areas": ["Misc"], "mods": {"Bad": {"files": ["bad.json"]}},
            "features": [{"area": "Misc", "name": "One", "mods": {"Nope": "on"}}]}"#;
        assert_eq!(FeatureSet::parse(text, Source::BuiltIn).unwrap_err(), "features[0].mods.Nope isn't one of the mods");
    }

    #[test]
    fn builtin_is_valid() {
        let set = FeatureSet::builtin();
        assert!(set.features.len() >= 213);
        assert!(set.areas.len() >= 16);
        assert!(set.mods.len() >= 12);
        assert!(set.game_versions.contains(&set.default_game_version));
        let order: Vec<_> = set.game_versions.iter().map(|v| vtuple(v)).collect();
        assert!(order.windows(2).all(|w| w[0] > w[1]), "game_versions must go from newest to oldest");
    }

    #[test]
    fn picks_the_closest_minecraft_version_it_covers() {
        let versions = ["26.4.1", "26.4", "26.1.2", "26.1", "1.21.11", "1.21.10", "1.21.8", "1.21.5"];
        let set = FeatureSet { game_versions: versions.map(String::from).to_vec(), default_game_version: "26.1.2".into(), ..FeatureSet::builtin() };
        let cases = [("26.4", "26.4"), ("1.21.11", "1.21.11"), ("1.21.9", "1.21.8"), ("27.1", "26.4.1"), ("1.20.4", "1.21.5"), ("26.1.1", "26.1"), ("26.2", "26.1.2"),
                     ("1.21", "1.21.5"), ("1.21.9-rc1", "1.21.8"), ("26.1-snapshot-3", "26.1"), (" 26.4.1 ", "26.4.1"), ("unknown", "26.1.2"), ("", "26.1.2")];
        for (runs, uses) in cases {
            assert_eq!(set.closest_version(runs), uses, "{runs}");
        }
        let builtin = FeatureSet::builtin();
        for v in &builtin.game_versions {
            assert_eq!(builtin.closest_version(v), v);
        }
    }

    #[test]
    fn rejects_paths_outside_the_config_folder() {
        for bad in ["../evil.json", "/etc/x.json", "a/../../b.json", "C:x.json", ""] {
            let text = BUILTIN.replacen("\"NoFrills/Configuration.json\"", &serde_json::to_string(bad).unwrap(), 1);
            assert!(FeatureSet::parse(&text, Source::BuiltIn).is_err(), "{bad} was accepted");
        }
    }

    #[test]
    fn reads_the_ids_mods_had_before() {
        let set = FeatureSet::builtin();
        assert_eq!(set.mods["Odin"].old_ids, ["odin-fabric"]);
        assert!(set.mods["Skyblocker"].old_ids.is_empty());
        let text = BUILTIN.replacen("\"old_ids\": [\"odin-fabric\"]", "\"old_ids\": \"odin-fabric\"", 1);
        assert_eq!(FeatureSet::parse(&text, Source::BuiltIn).unwrap_err(), "mods.Odin.old_ids must be a list");
    }

    #[test]
    fn rejects_a_newer_format() {
        let text = BUILTIN.replacen("\"format\": 1", "\"format\": 2", 1);
        assert!(FeatureSet::parse(&text, Source::BuiltIn).unwrap_err().contains("newer version"));
    }

    #[test]
    fn rejects_unknown_areas() {
        let text = BUILTIN.replacen("{\"area\": \"Dungeons\"", "{\"area\": \"Nowhere\"", 1);
        assert!(FeatureSet::parse(&text, Source::BuiltIn).is_err());
    }
    #[test]
    fn split_areas_name_real_areas() {
        let set = FeatureSet::builtin();
        assert!(set.split_from.iter().any(|(new, old)| new == "Chat" && old == "Misc"));
        let text = BUILTIN.replacen("\"split_areas\": {\"Floor 7\"", "\"split_areas\": {\"Floor 8\"", 1);
        assert!(FeatureSet::parse(&text, Source::BuiltIn).unwrap_err().contains("Floor 8"));
        let text = BUILTIN.replacen("\"split_areas\": {", "\"unused\": {", 1);
        assert!(FeatureSet::parse(&text, Source::BuiltIn).unwrap().split_from.is_empty());
    }
}
