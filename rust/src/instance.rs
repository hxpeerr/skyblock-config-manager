use std::path::Path;

use serde_json::Value;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::fsutil::path_key;

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn version_text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

pub fn game_version(config_dir: &Path) -> Option<(String, &'static str)> {
    let game = config_dir.parent()?;
    if let Some(pack) = game.parent().and_then(|instance| read_json(&instance.join("mmc-pack.json"))) {
        let minecraft = pack
            .get("components")
            .and_then(Value::as_array)
            .and_then(|cs| cs.iter().find(|c| c.get("uid").and_then(Value::as_str) == Some("net.minecraft")));
        if let Some(v) = version_text(minecraft.and_then(|c| c.get("version"))) {
            return Some((v, "mmc-pack.json"));
        }
    }
    if let Some(info) = read_json(&game.join("minecraftinstance.json")) {
        let v = version_text(info.get("gameVersion"))
            .or_else(|| version_text(info.get("baseModLoader").and_then(|l| l.get("minecraftVersion"))));
        if let Some(v) = v {
            return Some((v, "minecraftinstance.json"));
        }
    }
    None
}

fn runs_in(cwd: Option<&Path>, args: &[String], game: &str) -> bool {
    cwd.is_some_and(|c| path_key(&c.to_string_lossy()) == game)
        || args.iter().map(|a| path_key(a)).any(|a| a == game || a.ends_with(&format!("={game}")))
}

pub fn game_running(config_dir: &Path) -> bool {
    let Some(game) = config_dir.parent() else { return false };
    let game = path_key(&game.to_string_lossy());
    let Ok(mut sys) = System::new() else { return false };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_cwd(UpdateKind::Always),
    );
    sys.processes().values().any(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        let args: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().into_owned()).collect();
        name.starts_with("java") && runs_in(p.cwd(), &args, &game)
    })
}

pub fn launcher_running() -> Option<&'static str> {
    let Ok(mut sys) = System::new() else { return None };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    sys.processes().values().find_map(|p| {
        let name = p.name().to_string_lossy().to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        [("prismlauncher", "Prism Launcher"), ("polymc", "PolyMC"), ("multimc", "MultiMC")].iter().find(|(n, _)| *n == name).map(|(_, l)| *l)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_from_launcher_files() {
        let dir = tempfile::tempdir().unwrap();
        let prism = dir.path().join("26.2 (fabric)");
        std::fs::create_dir_all(prism.join("minecraft/config")).unwrap();
        std::fs::write(prism.join("mmc-pack.json"), r#"{"components": [{"uid": "org.lwjgl3", "version": "3.4.1"},
            {"uid": "net.minecraft", "version": "26.2"}, {"uid": "net.fabricmc.fabric-loader", "version": "0.20.1"}]}"#).unwrap();
        assert_eq!(game_version(&prism.join("minecraft/config")), Some(("26.2".into(), "mmc-pack.json")));

        let curse = dir.path().join("Instances/New Minecraft");
        std::fs::create_dir_all(curse.join("config")).unwrap();
        std::fs::write(curse.join("minecraftinstance.json"), "\u{feff}{\"gameVersion\": \"26.3\", \"name\": \"New Minecraft\"}").unwrap();
        assert_eq!(game_version(&curse.join("config")), Some(("26.3".into(), "minecraftinstance.json")));

        let plain = dir.path().join(".minecraft");
        std::fs::create_dir_all(plain.join("config")).unwrap();
        assert_eq!(game_version(&plain.join("config")), None);
    }

    #[test]
    fn matches_the_game_folder() {
        let game = path_key("C:\\Games\\Prism\\instances\\26.2 (fabric)\\minecraft");
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(runs_in(Some(Path::new("C:\\Games\\Prism\\instances\\26.2 (fabric)\\minecraft\\")), &[], &game));
        assert!(runs_in(None, &args(&["javaw", "--gameDir", "C:/Games/Prism/instances/26.2 (fabric)/minecraft"]), &game));
        assert!(runs_in(None, &args(&["java", "-Dgame.dir=C:\\Games\\Prism\\instances\\26.2 (fabric)\\minecraft"]), &game));
        assert!(!runs_in(Some(Path::new("C:\\Games\\Prism\\instances\\26.2 (fabric)\\minecraft2")), &[], &game));
        assert!(!runs_in(None, &args(&["--gameDir", "C:/Games/Prism/instances/26.2 (fabric)/minecraft/saves"]), &game));
    }
}
