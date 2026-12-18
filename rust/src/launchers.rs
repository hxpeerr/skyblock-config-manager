use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;

use crate::features::FeatureSet;
use crate::fsutil::{find_files, path_key, sorted_entries};
use crate::prefs::home;
use crate::qini;

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub name: String,
    pub launcher: &'static str,
    pub config: PathBuf,
    pub played: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folders {
    pub recent: Vec<Instance>,
    pub found: Vec<Instance>,
}

#[derive(Clone, Copy)]
enum Layout {
    Prism,
    Instances,
    Folders(&'static str),
    Game,
}

pub(crate) const PRISM: &str = "Prism Launcher";
const CURSEFORGE: &str = "CurseForge";
const OFFICIAL: &str = "Minecraft Launcher";
pub(crate) const PRISM_CFGS: [(&str, &str); 3] = [("prismlauncher.cfg", PRISM), ("polymc.cfg", "PolyMC"), ("multimc.cfg", "MultiMC")];
const NAME_FILES: [(&str, &str); 3] = [("minecraftinstance.json", "/name"), ("instance.json", "/name"), ("profile.json", "/metadata/name")];

fn sub(base: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(base.to_path_buf(), |p, c| p.join(c))
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn prism_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("instance.cfg")).ok()?;
    Some(qini::value(&text, "name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| file_name(dir)))
}

fn json_name(dir: &Path) -> Option<String> {
    NAME_FILES.iter().find_map(|(file, pointer)| {
        let text = std::fs::read_to_string(dir.join(file)).ok()?;
        let data: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        data.pointer(pointer)?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    })
}

pub fn folder_name(config: &Path) -> String {
    let game = config.parent().unwrap_or(config);
    let parent = game.parent();
    let named = match file_name(game).as_str() {
        "minecraft" => parent.and_then(prism_name).or_else(|| parent.map(file_name).filter(|n| n != "Application Support")),
        ".minecraft" => parent.and_then(prism_name),
        "instance" => parent.and_then(json_name),
        _ => json_name(game),
    };
    named.unwrap_or_else(|| file_name(game))
}

fn played(game: &Path) -> u64 {
    std::fs::metadata(sub(game, "logs/latest.log"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from).into_iter().collect();
    if let Some(h) = home() {
        dirs.push(sub(&h, "Library/Application Support"));
        dirs.push(std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map_or_else(|| sub(&h, ".local/share"), PathBuf::from));
    }
    dirs
}

pub(crate) fn prism_data_dirs() -> Vec<(&'static str, PathBuf)> {
    let mut out: Vec<(&'static str, PathBuf)> = data_dirs().into_iter().flat_map(|d| [(PRISM, d.join("PrismLauncher")), ("PolyMC", d.join("PolyMC"))]).collect();
    out.extend(home().map(|h| (PRISM, sub(&h, ".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"))));
    out
}

fn roots(hints: &[PathBuf]) -> Vec<(&'static str, Layout, PathBuf)> {
    let mut out: Vec<(&'static str, Layout, PathBuf)> = prism_data_dirs().into_iter().map(|(l, d)| (l, Layout::Prism, d)).collect();
    for d in data_dirs() {
        out.extend([
            ("Modrinth App", Layout::Folders("config"), sub(&d, "ModrinthApp/profiles")),
            ("Modrinth App", Layout::Folders("config"), sub(&d, "com.modrinth.theseus/profiles")),
            ("GDLauncher", Layout::Folders("config"), sub(&d, "gdlauncher_next/instances")),
            ("GDLauncher", Layout::Folders("instance/config"), sub(&d, "gdlauncher_carbon/data/instances")),
            ("ATLauncher", Layout::Folders("config"), sub(&d, "ATLauncher/instances")),
            (OFFICIAL, Layout::Game, d.join(".minecraft")),
        ]);
    }
    if let Some(h) = home() {
        out.extend([
            (CURSEFORGE, Layout::Folders("config"), sub(&h, "curseforge/minecraft/Instances")),
            (CURSEFORGE, Layout::Folders("config"), sub(&h, "Documents/curseforge/minecraft/Instances")),
            (OFFICIAL, Layout::Game, h.join(".minecraft")),
            (OFFICIAL, Layout::Game, sub(&h, "Library/Application Support/minecraft")),
        ]);
    }
    out.extend(hint_roots(hints));
    out
}

fn hint_roots(hints: &[PathBuf]) -> Vec<(&'static str, Layout, PathBuf)> {
    let mut out = Vec::new();
    for config in hints {
        let Some(game) = config.parent() else { continue };
        if let Some(inst) = game.parent().filter(|i| i.join("instance.cfg").is_file()) && let Some(dir) = inst.parent() {
            let launcher = dir.parent().and_then(|d| PRISM_CFGS.iter().find(|(f, _)| d.join(f).is_file())).map_or(PRISM, |(_, l)| *l);
            out.push((launcher, Layout::Instances, dir.to_path_buf()));
        } else if game.join("minecraftinstance.json").is_file() && let Some(dir) = game.parent() {
            out.push((CURSEFORGE, Layout::Folders("config"), dir.to_path_buf()));
        }
    }
    out
}

fn prism_dir(data: &Path, label: &'static str) -> Option<(PathBuf, &'static str)> {
    let found = PRISM_CFGS.iter().find_map(|(file, l)| std::fs::read_to_string(data.join(file)).ok().map(|text| (text, *l)));
    let (dir, launcher) = match found {
        Some((text, l)) => (qini::value(&text, "InstanceDir").filter(|d| !d.trim().is_empty()).unwrap_or_else(|| "instances".into()), l),
        None => ("instances".into(), label),
    };
    let dir = data.join(dir.trim());
    dir.is_dir().then_some((dir, launcher))
}

fn children(dir: &Path) -> impl Iterator<Item = PathBuf> {
    sorted_entries(dir).unwrap_or_default().into_iter().filter(|p| p.is_dir())
}

fn prism_instances(dir: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    children(dir).filter_map(|inst| {
        let name = prism_name(&inst)?;
        let game = ["minecraft", ".minecraft"].iter().map(|g| inst.join(g)).find(|g| g.is_dir())?;
        Some((name, game.join("config")))
    })
}

fn specific(config: &Path, file: &Path) -> bool {
    let rel = file.strip_prefix(config).unwrap_or(file);
    let stem = rel.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    rel.components().count() > 1 || !matches!(stem.as_str(), "config" | "configuration" | "configurations")
}

pub(crate) fn supported(config: &Path, set: &FeatureSet) -> bool {
    config.is_dir() && set.mods.values().any(|spec| find_files(config, spec).iter().any(|f| specific(config, f)))
}

pub fn find_instances(set: &FeatureSet, hints: &[PathBuf]) -> Vec<Instance> {
    scan(roots(hints), set)
}

fn scan(roots: Vec<(&'static str, Layout, PathBuf)>, set: &FeatureSet) -> Vec<Instance> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (label, layout, root) in roots {
        let (launcher, found): (&'static str, Vec<(String, PathBuf)>) = match layout {
            Layout::Game => (label, vec![(file_name(&root), root.join("config"))]),
            Layout::Prism => match prism_dir(&root, label) {
                Some((dir, l)) => (l, prism_instances(&dir).collect()),
                None => continue,
            },
            Layout::Instances => (label, prism_instances(&root).collect()),
            Layout::Folders(rel) => {
                (label, children(&root).map(|dir| (json_name(&dir).unwrap_or_else(|| file_name(&dir)), sub(&dir, rel))).collect())
            }
        };
        for (name, config) in found {
            if seen.insert(path_key(&config.to_string_lossy())) && supported(&config, set) {
                let played = played(config.parent().unwrap_or(&config));
                out.push(Instance { name, launcher, config, played });
            }
        }
    }
    out.sort_by(|a, b| b.played.cmp(&a.played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

pub fn folders(set: &FeatureSet, recent: &[PathBuf]) -> Folders {
    merge(find_instances(set, recent), recent)
}

fn merge(mut found: Vec<Instance>, recent: &[PathBuf]) -> Folders {
    let recent = recent
        .iter()
        .filter(|p| p.is_dir())
        .map(|p| {
            let key = path_key(&p.to_string_lossy());
            match found.iter().position(|i| path_key(&i.config.to_string_lossy()) == key) {
                Some(i) => found.remove(i),
                None => Instance { name: folder_name(p), launcher: "", config: p.clone(), played: played(p.parent().unwrap_or(p)) },
            }
        })
        .collect();
    Folders { recent, found }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn finds_instances_of_each_launcher() {
        let set = FeatureSet::builtin();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let prism = root.join("PrismLauncher");
        write(&prism.join("prismlauncher.cfg"), "[General]\nInstanceDir=custom\n");
        write(&prism.join("custom/26.2 (fabric)/instance.cfg"), "[General]\nname=Skyblock\n");
        write(&prism.join("custom/26.2 (fabric)/minecraft/config/skyblocker.json"), "{}");
        write(&prism.join("custom/vanilla/instance.cfg"), "[General]\nname=Vanilla\n");
        write(&prism.join("custom/vanilla/.minecraft/config/sodium-options.json"), "{}");
        write(&prism.join("custom/vanilla/.minecraft/config/config.json"), "{}");
        let curse = root.join("curseforge/minecraft/Instances");
        write(&curse.join("Pack/minecraftinstance.json"), "{\"name\": \"My Pack\"}");
        write(&curse.join("Pack/config/skyhanni/config.json"), "{}");
        write(&curse.join("Pack/logs/latest.log"), "");
        let modrinth = root.join("ModrinthApp/profiles");
        write(&modrinth.join("Fishing/config/odin/odin-config.json"), "[]");
        let names = |found: &[Instance]| found.iter().map(|i| (i.launcher, i.name.clone())).collect::<Vec<_>>();
        let roots = vec![
            (PRISM, Layout::Prism, prism.clone()),
            (CURSEFORGE, Layout::Folders("config"), curse.clone()),
            ("Modrinth App", Layout::Folders("config"), modrinth.clone()),
            (CURSEFORGE, Layout::Folders("config"), curse.clone()),
        ];
        let found = scan(roots, &set);
        let mut sorted = names(&found);
        sorted.sort();
        assert_eq!(sorted, [(CURSEFORGE, "My Pack".to_string()), ("Modrinth App", "Fishing".into()), (PRISM, "Skyblock".into())]);
        assert_eq!(folder_name(&prism.join("custom/26.2 (fabric)/minecraft/config")), "Skyblock");
        assert_eq!(folder_name(&curse.join("Pack/config")), "My Pack");
        assert_eq!(folder_name(&root.join(".minecraft/config")), ".minecraft");
        assert_eq!(folder_name(&root.join("Skyblock copy/minecraft/config")), "Skyblock copy");
        assert_eq!(folder_name(&root.join("Library/Application Support/minecraft/config")), "minecraft");

        let hints = [prism.join("custom/26.2 (fabric)/minecraft/config"), curse.join("Pack/config")];
        let mut hinted = names(&scan(hint_roots(&hints), &set));
        hinted.sort();
        assert_eq!(hinted, [(CURSEFORGE, "My Pack".to_string()), (PRISM, "Skyblock".into())]);

        let f = merge(found, &[curse.join("Pack/config"), root.join("gone/config")]);
        assert_eq!(names(&f.recent), [(CURSEFORGE, "My Pack".to_string())]);
        assert_eq!(f.found.len(), 2);
        assert!(f.found.iter().all(|i| i.name != "My Pack"));
    }

    #[test]
    fn finds_instances_in_other_layouts_newest_played_first() {
        let set = FeatureSet::builtin();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let elsewhere = root.join("D/Games/MMC instances");
        let multimc = root.join("MultiMC");
        write(&multimc.join("multimc.cfg"), &format!("InstanceDir={}\n", qini::escape(&elsewhere.to_string_lossy())));
        write(&elsewhere.join("Dungeons/instance.cfg"), "InstanceType=OneSix\nname=Dungeons \n");
        write(&elsewhere.join("Dungeons/.minecraft/config/odin/odin-config.json"), "[]");
        write(&elsewhere.join("no cfg/.minecraft/config/odin/odin-config.json"), "[]");
        write(&elsewhere.join("Dungeons/.minecraft/logs/latest.log"), "");
        let gd = root.join("gdlauncher_carbon/data/instances");
        write(&gd.join("abc123/instance.json"), r#"{"name": "Carbon Pack"}"#);
        write(&gd.join("abc123/instance/config/skyhanni/config.json"), "{}");
        let at = root.join("ATLauncher/instances");
        write(&at.join("SkyblockPack/instance.json"), r#"{"id": "26.2", "launcher": {"name": "Skyblock Pack"}}"#);
        write(&at.join("SkyblockPack/config/skyblocker.json"), "{}");
        let official = root.join(".minecraft");
        write(&official.join("config/skyblocker.json"), "{}");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        write(&official.join("logs/latest.log"), "");
        std::fs::File::options().write(true).open(official.join("logs/latest.log")).unwrap().set_modified(old).unwrap();
        let roots = vec![
            (PRISM, Layout::Prism, multimc.clone()),
            ("GDLauncher", Layout::Folders("instance/config"), gd.clone()),
            ("ATLauncher", Layout::Folders("config"), at.clone()),
            (OFFICIAL, Layout::Game, official.clone()),
            (PRISM, Layout::Prism, root.join("nothing here")),
        ];
        let found: Vec<(&str, String)> = scan(roots, &set).iter().map(|i| (i.launcher, i.name.clone())).collect();
        assert_eq!(found, [("MultiMC", "Dungeons".to_string()), (OFFICIAL, ".minecraft".into()), ("GDLauncher", "Carbon Pack".into()), ("ATLauncher", "SkyblockPack".into())]);
        assert_eq!(folder_name(&gd.join("abc123/instance/config")), "Carbon Pack");
        assert_eq!(folder_name(&elsewhere.join("Dungeons/.minecraft/config")), "Dungeons");
    }
}
