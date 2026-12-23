use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::fsutil::{atomic_write, path_key, same_path};
use crate::launchers::{prism_data_dirs, PRISM, PRISM_CFGS};
use crate::qini;

#[derive(Clone, Debug, PartialEq)]
pub struct Hook {
    pub cfg: PathBuf,
    pub config: PathBuf,
    pub launcher: &'static str,
    pub on: bool,
    pub other_copy: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub before: BTreeMap<String, Option<String>>,
    pub after: BTreeMap<String, String>,
}

impl Change {
    pub fn to_json(&self) -> Value {
        json!({"before": self.before, "after": self.after})
    }

    pub fn from_json(v: &Value) -> Option<Change> {
        let before = v.get("before")?.as_object()?.iter().map(|(k, v)| (k.clone(), v.as_str().map(str::to_string))).collect();
        let after = v.get("after")?.as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
        Some(Change { before, after })
    }
}

struct Global {
    launcher: &'static str,
    text: String,
}

pub fn command(exe: &Path, config: &Path) -> String {
    format!("\"{}\" --apply \"{}\"", exe.display(), config.display())
}

/// The launcher may run this through a shell, where a percent sign still expands inside quotes.
/// Such a path is refused rather than silently changed.
fn unsafe_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.contains(['"', '$', '`']) || s.ends_with('\\') || (cfg!(windows) && s.contains(['%', '^', '!']))
}

pub fn is_ours(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if !trimmed.to_lowercase().contains(" --apply") {
        return false;
    }
    let Some(exe_path) = command_exe(trimmed) else {
        return false;
    };
    let name = exe_path.to_string_lossy().rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    let exe = std::env::current_exe().ok().and_then(|e| e.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    stem == "skyblockconfigmanager" || exe.is_some_and(|e| name == e)
}

pub fn command_exe(cmd: &str) -> Option<PathBuf> {
    let cmd = cmd.trim();
    let exe = match cmd.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.0,
        None => cmd.split_once(" --apply")?.0,
    };
    Some(PathBuf::from(exe.trim())).filter(|p| !p.as_os_str().is_empty())
}

fn get(text: &str, key: &str) -> Option<String> {
    qini::value(text, key).filter(|v| !v.trim().is_empty())
}

fn global(inst: &Path, extra: &[(&'static str, PathBuf)]) -> Option<Global> {
    let instances = path_key(&inst.parent()?.to_string_lossy());
    let near = inst.parent().and_then(Path::parent).map(|d| (PRISM, d.to_path_buf()));
    near.into_iter().chain(extra.iter().cloned()).find_map(|(_, data)| {
        let (file, launcher) = PRISM_CFGS.iter().find(|(f, _)| data.join(f).is_file())?;
        let text = std::fs::read_to_string(data.join(file)).ok()?;
        let dir = get(&text, "InstanceDir").unwrap_or_else(|| "instances".into());
        (path_key(&data.join(dir.trim()).to_string_lossy()) == instances).then_some(Global { launcher, text })
    })
}

pub fn find(config: &Path) -> Option<Hook> {
    find_with(config, &prism_data_dirs(), std::env::current_exe().ok().as_deref())
}

fn find_with(config: &Path, extra: &[(&'static str, PathBuf)], exe: Option<&Path>) -> Option<Hook> {
    let inst = config.parent()?.parent()?;
    if path_key(&inst.to_string_lossy()).contains("/.var/app/") {
        return None;
    }
    let cfg = inst.join("instance.cfg");
    let text = std::fs::read_to_string(&cfg).ok()?;
    let launcher = global(inst, extra).map_or(PRISM, |g| g.launcher);
    let ours = get(&text, "PreLaunchCommand").filter(|c| is_ours(c));
    let on = qini::value(&text, "OverrideCommands").as_deref() == Some("true") && ours.is_some();
    let other_copy = ours.filter(|_| on).and_then(|c| command_exe(&c)).filter(|at| exe.is_some_and(|e| !same_path(at, e)));
    Some(Hook { on, other_copy, cfg, config: config.to_path_buf(), launcher })
}

fn read(cfg: &Path) -> Result<String, String> {
    std::fs::read_to_string(cfg).map_err(|e| format!("Couldn't read {}: {e}", cfg.display()))
}

fn write(cfg: &Path, text: &str, changes: &[(&str, Option<String>)]) -> Result<(), String> {
    let new = qini::set(text, changes);
    if new == text {
        return Ok(());
    }
    crate::workspace::backup(cfg, &chrono::Local::now().format("%Y%m%d_%H%M%S").to_string())?;
    atomic_write(cfg, &new).map_err(|e| format!("Couldn't save {}: {e}", cfg.display()))
}

pub fn install(hook: &Hook, exe: &Path) -> Result<Change, String> {
    install_with(hook, exe, &prism_data_dirs())
}

fn install_with(hook: &Hook, exe: &Path, extra: &[(&'static str, PathBuf)]) -> Result<Change, String> {
    let text = read(&hook.cfg)?;
    let cmd = command(exe, &hook.config);
    if unsafe_path(exe) || unsafe_path(&hook.config) {
        return Err(format!(
            "The app's path or the config folder has a character the launcher would change when it runs the command (a quote, a dollar sign, a backtick, or on Windows a percent sign, a caret or an exclamation mark). Move the app to a folder without one, then try again.\n\n{cmd}"
        ));
    }
    let by_hand = format!("You can add it yourself in {}: Edit instance › Settings › Custom commands › Pre-launch command:\n\n{cmd}", hook.launcher);
    let inst = hook.cfg.parent().unwrap_or(Path::new(""));
    let Some(global) = global(inst, extra) else {
        return Err(format!("Couldn't find {}'s own settings for this instance, so the app can't check its custom commands. {by_hand}", hook.launcher));
    };
    if let Some(theirs) = get(&global.text, "PreLaunchCommand").filter(|c| !is_ours(c)) {
        return Err(format!("{} already runs a pre-launch command for every instance:\n\n{theirs}\n\nThe app doesn't replace it. {by_hand}", global.launcher));
    }
    let overriding = qini::value(&text, "OverrideCommands").as_deref() == Some("true");
    if overriding && let Some(theirs) = get(&text, "PreLaunchCommand").filter(|c| !is_ours(c)) {
        return Err(format!("This instance already has its own pre-launch command:\n\n{theirs}\n\nThe app doesn't replace it. {by_hand}"));
    }
    let mut after = BTreeMap::from([("OverrideCommands".to_string(), "true".to_string()), ("PreLaunchCommand".to_string(), cmd)]);
    if !overriding {
        for key in ["WrapperCommand", "PostExitCommand"] {
            after.insert(key.to_string(), qini::value(&global.text, key).unwrap_or_default());
        }
    }
    let before = after.keys().map(|k| (k.clone(), qini::value(&text, k))).collect();
    let changes: Vec<(&str, Option<String>)> = after.iter().map(|(k, v)| (k.as_str(), Some(v.clone()))).collect();
    write(&hook.cfg, &text, &changes)?;
    Ok(Change { before, after })
}

pub fn remove(hook: &Hook, change: Option<&Change>) -> Result<(), String> {
    remove_with(hook, change, &prism_data_dirs())
}

fn remove_with(hook: &Hook, change: Option<&Change>, extra: &[(&'static str, PathBuf)]) -> Result<(), String> {
    let text = read(&hook.cfg)?;
    if !get(&text, "PreLaunchCommand").is_some_and(|c| is_ours(&c)) {
        return Ok(());
    }
    let mut changes: Vec<(&str, Option<String>)> = Vec::new();
    if let Some(c) = change {
        for (key, before) in &c.before {
            if key != "PreLaunchCommand" && qini::value(&text, key).as_ref() == c.after.get(key) {
                changes.push((key.as_str(), before.clone()));
            }
        }
    }
    let before = change.and_then(|c| c.before.get("PreLaunchCommand").cloned().flatten()).filter(|v| !is_ours(v));
    changes.push(("PreLaunchCommand", before));
    if change.is_none() && qini::value(&text, "OverrideCommands").as_deref() == Some("true") {
        let inst = hook.cfg.parent().unwrap_or(Path::new(""));
        let copied = global(inst, extra).is_some_and(|g| {
            ["WrapperCommand", "PostExitCommand"].iter().all(|k| qini::value(&text, k).is_some_and(|v| v == qini::value(&g.text, k).unwrap_or_default()))
        });
        if copied {
            changes.push(("OverrideCommands", Some("false".to_string())));
        }
    }
    write(&hook.cfg, &text, &changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(global: &str, instance: &str) -> (tempfile::TempDir, PathBuf, Vec<(&'static str, PathBuf)>) {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("PrismLauncher");
        let inst = data.join("instances").join("26.2 (fabric)");
        std::fs::create_dir_all(inst.join("minecraft").join("config")).unwrap();
        std::fs::write(data.join("prismlauncher.cfg"), global).unwrap();
        std::fs::write(inst.join("instance.cfg"), instance).unwrap();
        let config = inst.join("minecraft").join("config");
        (dir, config, Vec::new())
    }

    #[test]
    fn a_path_the_shell_would_change_is_refused() {
        assert_eq!(unsafe_path(Path::new("C:\\100%\\app.exe")), cfg!(windows));
        assert_eq!(unsafe_path(Path::new("C:\\a^b\\app.exe")), cfg!(windows));
        assert!(unsafe_path(Path::new("/home/u/$git/app")));
        assert!(unsafe_path(Path::new("/home/u/a`b/app")));
        assert!(unsafe_path(Path::new("C:\\a\\b\\")));
        assert!(!unsafe_path(Path::new("C:\\Games\\Skyblock tools\\app.exe")));
    }

    #[test]
    fn adds_and_removes_the_pre_launch_command() {
        let original = "[General]\r\nConfigVersion=1.3\r\nOverrideCommands=false\r\nname=26.2 (fabric)\r\n\r\n[UI]\r\nx=1\r\n";
        let (_dir, config, extra) = setup("[General]\r\nWrapperCommand=\"gamemoderun, now\"\r\n", original);
        let exe = Path::new("C:\\Games\\Skyblock tools\\SkyblockConfigManager.exe");
        let hook = find_with(&config, &extra, None).unwrap();
        assert!(!hook.on);
        let change = install_with(&hook, exe, &extra).unwrap();
        let text = std::fs::read_to_string(&hook.cfg).unwrap();
        assert!(text.contains("\r\nOverrideCommands=true\r\n"));
        let expected = format!("\"C:\\Games\\Skyblock tools\\SkyblockConfigManager.exe\" --apply \"{}\"", config.display());
        assert_eq!(qini::value(&text, "PreLaunchCommand"), Some(expected));
        assert_eq!(qini::value(&text, "WrapperCommand").as_deref(), Some("gamemoderun, now"));
        assert_eq!(qini::value(&text, "PostExitCommand").as_deref(), Some(""));
        assert!(text.ends_with("[UI]\r\nx=1\r\n"));
        assert!(find_with(&config, &extra, None).unwrap().on);
        let saved = Change::from_json(&change.to_json()).unwrap();
        assert_eq!(saved, change);
        remove_with(&hook, Some(&saved), &extra).unwrap();
        assert_eq!(std::fs::read_to_string(&hook.cfg).unwrap(), original);
        assert!(!find_with(&config, &extra, None).unwrap().on);
    }

    #[test]
    fn keeps_commands_that_are_not_its_own() {
        let (_dir, config, extra) = setup("[General]\nPreLaunchCommand=sync.sh\n", "[General]\nOverrideCommands=false\n");
        let hook = find_with(&config, &extra, None).unwrap();
        assert!(install_with(&hook, Path::new("/opt/SkyblockConfigManager"), &extra).unwrap_err().contains("sync.sh"));
        let (_dir, config, extra) = setup("[General]\n", "[General]\nOverrideCommands=true\nPreLaunchCommand=backup.cmd\n");
        let hook = find_with(&config, &extra, None).unwrap();
        assert!(install_with(&hook, Path::new("/opt/SkyblockConfigManager"), &extra).unwrap_err().contains("backup.cmd"));
        remove_with(&hook, None, &extra).unwrap();
        assert!(std::fs::read_to_string(&hook.cfg).unwrap().contains("PreLaunchCommand=backup.cmd"));

        let (_dir, config, extra) = setup("[General]\n", "[General]\nOverrideCommands=true\nPreLaunchCommand=\n");
        let hook = find_with(&config, &extra, None).unwrap();
        let change = install_with(&hook, Path::new("/opt/SkyblockConfigManager"), &extra).unwrap();
        assert!(!change.after.contains_key("WrapperCommand"));
        remove_with(&hook, None, &extra).unwrap();
        let text = std::fs::read_to_string(&hook.cfg).unwrap();
        assert_eq!(text, "[General]\nOverrideCommands=true\n");
    }

    #[test]
    fn switching_off_without_a_record_stops_overriding_the_launcher() {
        let original = "[General]\nOverrideCommands=false\n";
        let (_dir, config, extra) = setup("[General]\nWrapperCommand=gamemoderun\n", original);
        let hook = find_with(&config, &extra, None).unwrap();
        install_with(&hook, Path::new("/opt/SkyblockConfigManager"), &extra).unwrap();
        assert!(find_with(&config, &extra, None).unwrap().on);
        remove_with(&hook, None, &extra).unwrap();
        let text = std::fs::read_to_string(&hook.cfg).unwrap();
        assert_eq!(qini::value(&text, "OverrideCommands").as_deref(), Some("false"));
        assert_eq!(qini::value(&text, "PreLaunchCommand"), None);
        assert!(!find_with(&config, &extra, None).unwrap().on);
    }

    #[test]
    fn knows_its_command_with_or_without_a_folder() {
        assert!(is_ours("\"C:\\Tools\\SkyblockConfigManager.exe\" --apply"));
        assert!(is_ours(&command(Path::new("/opt/SkyblockConfigManager"), Path::new("/home/me/.local/share/PrismLauncher/instances/a b/minecraft/config"))));
        assert!(!is_ours("backup.cmd --apply"));
        assert!(!is_ours("\"C:\\Games\\App\\other.exe\" --apply"));
        assert!(!is_ours("--apply \"D:\\mc\\config\""));
    }

    #[test]
    fn reads_which_copy_of_the_app_a_command_runs() {
        let at = |cmd: &str| command_exe(cmd).map(|p| p.to_string_lossy().into_owned());
        let exe = Path::new("C:\\My Tools\\SkyblockConfigManager.exe");
        assert_eq!(at(&command(exe, Path::new("D:\\mc\\config"))).as_deref(), Some("C:\\My Tools\\SkyblockConfigManager.exe"));
        assert_eq!(at("\"C:\\Tools\\SkyblockConfigManager.exe\" --apply").as_deref(), Some("C:\\Tools\\SkyblockConfigManager.exe"));
        assert_eq!(at("/opt/scm/SkyblockConfigManager --apply").as_deref(), Some("/opt/scm/SkyblockConfigManager"));
        assert_eq!(at("\"C:\\Tools\\SkyblockConfigManager.exe --apply"), None);
        assert_eq!(at("--apply"), None);
    }

    #[test]
    fn notices_a_command_from_another_copy_and_replaces_it() {
        let (_dir, config, extra) = setup("[General]\n", "[General]\nOverrideCommands=false\n");
        let old = Path::new("C:\\Downloads\\Old copy\\SkyblockConfigManager.exe");
        let this = Path::new("C:\\Tools\\SkyblockConfigManager.exe");
        let hook = find_with(&config, &extra, Some(this)).unwrap();
        assert_eq!((hook.on, &hook.other_copy), (false, &None));
        install_with(&hook, old, &extra).unwrap();
        let hook = find_with(&config, &extra, Some(this)).unwrap();
        assert!(hook.on);
        assert_eq!(hook.other_copy.as_deref(), Some(old));
        assert_eq!(find_with(&config, &extra, Some(Path::new("C:/Downloads/Old copy/SkyblockConfigManager.exe"))).unwrap().other_copy, None);
        install_with(&hook, this, &extra).unwrap();
        let hook = find_with(&config, &extra, Some(this)).unwrap();
        assert_eq!((hook.on, hook.other_copy), (true, None));
        let text = std::fs::read_to_string(&hook.cfg).unwrap();
        assert_eq!(qini::value(&text, "PreLaunchCommand"), Some(command(this, &config)));

        for cmd in ["\"C:\\Old\\SkyblockConfigManager.exe\" --apply", "C:\\Old\\SkyblockConfigManager.exe --apply"] {
            std::fs::write(&hook.cfg, format!("[General]\nOverrideCommands=true\nPreLaunchCommand={}\n", qini::escape(cmd))).unwrap();
            let found = find_with(&config, &extra, Some(this)).unwrap();
            assert!(found.on, "{cmd}");
            assert_eq!(found.other_copy.as_deref(), Some(Path::new("C:\\Old\\SkyblockConfigManager.exe")), "{cmd}");
        }
        std::fs::write(&hook.cfg, format!("[General]\nOverrideCommands=false\nPreLaunchCommand={}\n", qini::escape("\"C:\\Old\\SkyblockConfigManager.exe\" --apply"))).unwrap();
        assert_eq!(find_with(&config, &extra, Some(this)).unwrap().other_copy, None);
    }
}
