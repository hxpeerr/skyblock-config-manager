use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use indexmap::IndexMap;
use regex_lite::Regex;
use serde_json::Value;

use crate::features::{FeatureSet, ModSpec};
use crate::fsutil::{entry_stamp, has_json_suffix, sorted_entries, Stamp};
use crate::par::par_map;
use crate::text::norm;
use crate::value::py_str;
use crate::AUTO_MAX_BYTES;

const HYPIXEL_APIS: &[&str] = &["hypixel-mod-api", "hm-api"];
const SKYBLOCK_LIBS: &[&str] = &["skyblock-api"];

#[derive(Clone, Debug, PartialEq)]
pub struct JarInfo {
    pub id: String,
    pub version: String,
    pub name: String,
    pub description: String,
    pub deps: HashSet<String>,
    pub bundled: Vec<String>,
    pub provides: Vec<String>,
}

pub type Jars = Vec<(Arc<JarInfo>, PathBuf)>;

type Cache = HashMap<PathBuf, (Stamp, Option<Arc<JarInfo>>)>;

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

/// A mod's metadata is a few kilobytes; anything past this is not a real `fabric.mod.json`.
const MAX_META_BYTES: u64 = 4 * 1024 * 1024;

fn text_of(meta: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    match meta.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::Bool(false)) => None,
        Some(v) => Some(py_str(v)),
    }
}

fn read_meta(jar: &Path) -> Option<JarInfo> {
    let mut z = zip::ZipArchive::new(BufReader::new(fs::File::open(jar).ok()?)).ok()?;
    let bundled = z
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("META-INF/jars/") && n.ends_with(".jar"))
        .map(|n| n.rsplit('/').next().unwrap_or(&n).to_lowercase())
        .collect();
    let mut raw = Vec::new();
    z.by_name("fabric.mod.json").ok()?.take(MAX_META_BYTES).read_to_end(&mut raw).ok()?;
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    let meta: Value = serde_json::from_slice(raw)
        .or_else(|_| serde_json::from_slice(&raw.iter().map(|&b| if b < 0x20 { b' ' } else { b }).collect::<Vec<u8>>()))
        .ok()?;
    let meta = meta.as_object()?;
    let mut deps = HashSet::new();
    for k in ["depends", "recommends"] {
        if let Some(Value::Object(m)) = meta.get(k) {
            deps.extend(m.keys().map(|d| d.to_lowercase()));
        }
    }
    let id = meta.get("id").map(py_str).unwrap_or_default();
    let provides = match meta.get("provides") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        _ => Vec::new(),
    };
    Some(JarInfo {
        version: text_of(meta, "version").unwrap_or_else(|| "?".into()),
        name: text_of(meta, "name").or_else(|| text_of(meta, "id")).unwrap_or_default(),
        description: text_of(meta, "description").unwrap_or_default(),
        id,
        deps,
        bundled,
        provides,
    })
}

fn jar_meta(jar: &Path, st: Stamp) -> Option<Arc<JarInfo>> {
    if let Some((s, info)) = CACHE.lock().unwrap().get(jar) && *s == st {
        return info.clone();
    }
    let info = read_meta(jar).map(Arc::new);
    CACHE.lock().unwrap().insert(jar.to_path_buf(), (st, info.clone()));
    info
}

pub fn mods_dir(config_dir: &Path) -> PathBuf {
    config_dir.parent().map(|p| p.join("mods")).unwrap_or_else(|| PathBuf::from("mods"))
}

pub fn scan_mods(mods_dir: &Path) -> Jars {
    let Ok(rd) = fs::read_dir(mods_dir) else { return Vec::new() };
    let mut jars: Vec<(PathBuf, Stamp)> = rd
        .filter_map(Result::ok)
        .filter(|e| Path::new(&e.file_name()).extension().is_some_and(|x| x.eq_ignore_ascii_case("jar")))
        .filter_map(|e| entry_stamp(&e).ok().map(|s| (e.path(), s)))
        .collect();
    jars.sort_by_key(|(_, s)| std::cmp::Reverse(s.1));
    par_map(&jars, |(p, s)| jar_meta(p, *s).map(|i| (i, p.clone()))).into_iter().flatten().collect()
}

pub fn is_jar_of(spec: &ModSpec, info: &JarInfo) -> bool {
    spec.id.as_deref().is_some_and(|id| info.id == id || info.provides.iter().any(|p| p == id)) || spec.old_ids.contains(&info.id)
}

pub fn installed_jars(set: &FeatureSet, jars: &Jars) -> IndexMap<String, (String, PathBuf)> {
    let mut found = IndexMap::new();
    for (info, jar) in jars {
        for (name, spec) in &set.mods {
            if is_jar_of(spec, info) {
                found.entry(name.clone()).or_insert_with(|| (info.version.clone(), jar.clone()));
            }
        }
    }
    found
}

pub fn is_skyblock_mod(info: &JarInfo) -> bool {
    let text = format!("{} {} {}", info.id, info.name, info.description).to_lowercase();
    let uses = |ids: &[&str]| ids.iter().any(|i| info.deps.contains(*i) || info.bundled.iter().any(|b| b.starts_with(i)));
    let skyblock = text.contains("skyblock") || text.contains("sky block");
    (skyblock && (text.contains("hypixel") || uses(HYPIXEL_APIS))) || uses(SKYBLOCK_LIBS)
}

#[derive(Clone, Debug)]
pub struct FoundMod {
    pub paths: Vec<PathBuf>,
    pub id: String,
    pub jar: PathBuf,
    pub version: String,
}

static SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)cache|backup|\.bak").unwrap());

pub fn discover_mods(config_dir: &Path, claimed: &HashSet<PathBuf>, set: &FeatureSet, jars: &Jars) -> IndexMap<String, FoundMod> {
    let mut found = IndexMap::new();
    let Ok(entries) = sorted_entries(config_dir) else { return found };
    let mut known: HashSet<String> = HashSet::new();
    let mut taken: HashSet<String> = set.mods.keys().cloned().collect();
    let mut given: HashSet<PathBuf> = HashSet::new();
    for (info, jar) in jars {
        if known.contains(&info.id) || set.mods.values().any(|s| is_jar_of(s, info)) || !is_skyblock_mod(info) {
            continue;
        }
        known.insert(info.id.clone());
        let names: HashSet<String> = [norm(&info.id), norm(&info.name)].into_iter().filter(|n| !n.is_empty()).collect();
        let mut wanted = names.clone();
        for n in &names {
            for suffix in ["config", "client", "settings"] {
                wanted.insert(format!("{n}{suffix}"));
            }
        }
        let mut paths = Vec::new();
        for entry in &entries {
            let file_name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let is_file = entry.is_file();
            let base = if is_file { file_name.split('.').next().unwrap_or("").to_string() } else { file_name };
            if !wanted.contains(&norm(&base)) {
                continue;
            }
            let inside = if entry.is_dir() {
                match sorted_entries(entry) {
                    Ok(v) => v,
                    Err(_) => continue,
                }
            } else {
                vec![entry.clone()]
            };
            for path in inside {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if path.is_file()
                    && has_json_suffix(&path)
                    && !claimed.contains(&path)
                    && !given.contains(&path)
                    && !SKIP.is_match(&name)
                    && fs::metadata(&path).is_ok_and(|m| m.len() <= AUTO_MAX_BYTES)
                {
                    paths.push(path);
                }
            }
        }
        if !paths.is_empty() {
            let mut name = if info.name.is_empty() { info.id.clone() } else { info.name.clone() };
            while taken.contains(&name) {
                name.push_str(" (found)");
            }
            taken.insert(name.clone());
            given.extend(paths.iter().cloned());
            found.insert(name, FoundMod { paths, id: info.id.clone(), jar: jar.clone(), version: info.version.clone() });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{Duration, SystemTime};

    fn jar(path: &Path, meta: &[u8], nested: &[&str], age: u64) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("fabric.mod.json", opts).unwrap();
        z.write_all(meta).unwrap();
        for n in nested {
            z.start_file(format!("META-INF/jars/{n}"), opts).unwrap();
        }
        z.finish().unwrap();
        let when = SystemTime::now() - Duration::from_secs(age);
        fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
    }

    #[test]
    fn reads_what_the_mod_jars_say_about_themselves() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        jar(&mods.join("skyhanni-9.8.0.jar"), b"\xef\xbb\xbf{\"id\": \"skyhanni\", \"version\": \"9.8.0\", \"name\": \"SkyHanni\"}", &[], 50);
        jar(&mods.join("helper.JAR"), br#"{"id": "helper", "name": "", "version": false, "description": "Hypixel SkyBlock helper", "depends": {"Hypixel-Mod-API": "*"}}"#,
            &["skyblock-api-1.0.jar", "nested/other.txt"], 40);
        jar(&mods.join("odin.jar.disabled"), br#"{"id": "odin", "version": "1"}"#, &[], 30);
        jar(&mods.join("bad-meta.jar"), b"{\"id\": ", &[], 20);
        fs::write(mods.join("not-a-zip.jar"), b"hello").unwrap();
        let jars = scan_mods(&mods);
        let ids: Vec<&str> = jars.iter().map(|(i, _)| i.id.as_str()).collect();
        assert_eq!(ids, ["helper", "skyhanni"]);
        let helper = &jars[0].0;
        assert_eq!((helper.name.as_str(), helper.version.as_str()), ("helper", "?"));
        assert!(helper.deps.contains("hypixel-mod-api"));
        assert_eq!(helper.bundled, ["skyblock-api-1.0.jar"]);
        assert!(is_skyblock_mod(helper));
        assert_eq!(jars[1].0.name, "SkyHanni");
        assert!(scan_mods(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn knows_mods_by_their_old_ids_and_by_what_their_jars_provide() {
        let dir = tempfile::tempdir().unwrap();
        let (config, mods) = (dir.path().join("config"), dir.path().join("mods"));
        fs::create_dir_all(config.join("nobaaddons")).unwrap();
        fs::create_dir_all(&mods).unwrap();
        fs::write(config.join("nobaaddons/config.json"), "{}").unwrap();
        fs::write(config.join("skyblocker-fork.json"), "{}").unwrap();
        fs::write(config.join("sbo-kotlin.json"), "{}").unwrap();
        let skyblock = r#""description": "A Hypixel SkyBlock mod", "depends": {"hypixel-mod-api": "*"}"#;
        jar(&mods.join("odin.jar"), br#"{"id": "odin-fabric", "version": "0.0.4"}"#, &[], 40);
        jar(&mods.join("sbo.jar"), format!(r#"{{"id": "sbo-kotlin", "version": "0.2.0", {skyblock}}}"#).as_bytes(), &[], 30);
        jar(&mods.join("fork.jar"), format!(r#"{{"id": "skyblocker-fork", "name": "Skyblocker Fork", "version": "5.0", "provides": ["skyblocker"], {skyblock}}}"#).as_bytes(), &[], 20);
        jar(&mods.join("noba.jar"), format!(r#"{{"id": "nobaaddons", "name": "NoBaAddons", "version": "1.0.0-Beta.11", {skyblock}}}"#).as_bytes(), &[], 10);
        jar(&mods.join("hanni.jar"), b"{\"id\": \"skyhanni\", \"version\": \"4.0\", \"description\": \"one line\nand\tanother\"}", &[], 5);
        let set = FeatureSet::builtin();
        let jars = scan_mods(&mods);
        let mut found: Vec<(String, String)> = installed_jars(&set, &jars).into_iter().map(|(n, (v, _))| (n, v)).collect();
        found.sort();
        assert_eq!(found, [("Odin", "0.0.4"), ("SBO", "0.2.0"), ("SkyHanni", "4.0"), ("Skyblocker", "5.0")].map(|(n, v)| (n.to_string(), v.to_string())));
        let discovered = discover_mods(&config, &HashSet::new(), &set, &jars);
        assert_eq!(discovered.keys().collect::<Vec<_>>(), ["NoBaAddons"]);
        assert_eq!(discovered["NoBaAddons"].paths, [config.join("nobaaddons").join("config.json")]);
    }

    #[test]
    fn the_newest_jar_of_a_mod_counts() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        jar(&mods.join("skyhanni-old.jar"), br#"{"id": "skyhanni", "version": "9.7.0"}"#, &[], 3600);
        jar(&mods.join("skyhanni-new.jar"), br#"{"id": "skyhanni", "version": "9.8.0"}"#, &[], 60);
        let set = FeatureSet::builtin();
        let found = installed_jars(&set, &scan_mods(&mods));
        assert_eq!(found["SkyHanni"], ("9.8.0".to_string(), mods.join("skyhanni-new.jar")));
    }

    #[test]
    fn finds_the_settings_of_skyblock_mods_it_doesnt_know() {
        let dir = tempfile::tempdir().unwrap();
        let (config, mods) = (dir.path().join("config"), dir.path().join("mods"));
        fs::create_dir_all(config.join("newmod")).unwrap();
        fs::create_dir_all(&mods).unwrap();
        jar(&mods.join("newmod.jar"), br#"{"id": "newmod", "name": "SkyHanni", "description": "Hypixel SkyBlock things"}"#, &[], 10);
        jar(&mods.join("plain.jar"), br#"{"id": "plain", "name": "Plain", "description": "Not for one game"}"#, &[], 20);
        for f in ["newmod/config.json", "newmod/cache.json", "newmod/notes.txt", "newmod-client.json", "newmodconfig.json5", "plain.json"] {
            fs::write(config.join(f), "{}").unwrap();
        }
        fs::write(config.join("newmod").join("big.json"), vec![b' '; (AUTO_MAX_BYTES + 1) as usize]).unwrap();
        let claimed = HashSet::from([config.join("newmodconfig.json5")]);
        let found = discover_mods(&config, &claimed, &FeatureSet::builtin(), &scan_mods(&mods));
        assert_eq!(found.keys().collect::<Vec<_>>(), ["SkyHanni (found)"]);
        let names: Vec<String> = found[0].paths.iter().map(|p| p.strip_prefix(&config).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(names, ["newmod/config.json", "newmod-client.json"]);
        assert_eq!((found[0].id.as_str(), found[0].version.as_str()), ("newmod", "?"));
    }

    #[test]
    fn a_config_file_goes_to_only_one_mod_it_doesnt_know() {
        let dir = tempfile::tempdir().unwrap();
        let (config, mods) = (dir.path().join("config"), dir.path().join("mods"));
        fs::create_dir_all(config.join("seatweaks")).unwrap();
        fs::create_dir_all(&mods).unwrap();
        let skyblock = r#""description": "A Hypixel SkyBlock mod""#;
        jar(&mods.join("seatweaks.jar"), format!(r#"{{"id": "seatweaks", "name": "Sea Tweaks", "version": "2.0", {skyblock}}}"#).as_bytes(), &[], 10);
        jar(&mods.join("fork.jar"), format!(r#"{{"id": "sea-tweaks-fork", "name": "Sea Tweaks", "version": "2.1", {skyblock}}}"#).as_bytes(), &[], 20);
        for f in ["seatweaks/config.json", "seatweaks.json", "sea-tweaks-fork.json"] {
            fs::write(config.join(f), "{}").unwrap();
        }
        let found = discover_mods(&config, &HashSet::new(), &FeatureSet::builtin(), &scan_mods(&mods));
        let files = |m: &FoundMod| m.paths.iter().map(|p| p.strip_prefix(&config).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        assert_eq!(found.keys().collect::<Vec<_>>(), ["Sea Tweaks", "Sea Tweaks (found)"]);
        assert_eq!(files(&found[0]), ["seatweaks/config.json", "seatweaks.json"]);
        assert_eq!(files(&found[1]), ["sea-tweaks-fork.json"]);
        let mut all: Vec<&PathBuf> = found.values().flat_map(|m| &m.paths).collect();
        let total = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), total, "a file was given to two mods");
    }
}
