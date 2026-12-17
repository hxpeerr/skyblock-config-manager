#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn has_java() -> bool {
    ["java", "javac"].iter().all(|tool| Command::new(tool).arg("-version").output().is_ok_and(|o| o.status.success()))
}

fn game(dir: &Path, jar: &Path, game_dir: &Path, cwd: &Path) -> String {
    let out = Command::new("java")
        .arg(format!("-javaagent:{}", jar.display()))
        .args(["-cp", &dir.join("classes").to_string_lossy(), "Game", "--username", "a", "--gameDir"])
        .arg(game_dir)
        .args(["--assetsDir", "x"])
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_agent_runs_the_app_before_the_game() {
    if !has_java() {
        eprintln!("No java and javac here, so the agent wasn't tried.");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    std::fs::write(base.join("Game.java"), "public class Game { public static void main(String[] a) { System.out.println(\"game started\"); } }").unwrap();
    assert!(Command::new("javac").args(["-d", &base.join("classes").to_string_lossy()]).arg(base.join("Game.java")).status().unwrap().success());
    let log = base.join("calls.txt");
    let exe = base.join("app dir").join("SkyblockConfigManager");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, format!("#!/bin/sh\necho \"$@\" >> '{}'\necho applied\n", log.display())).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let instance = base.join("my instance").join("minecraft");
    std::fs::create_dir_all(instance.join("config")).unwrap();
    let jar = base.join("agent.jar");

    scm::agent::write(&jar, &exe, true).unwrap();
    let out = game(base, &jar, &instance, base);
    assert_eq!(out, "applied\ngame started\n");
    assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("--apply-at-launch {}\n", instance.join("config").display()));

    let out = game(base, &jar, Path::new("."), &instance);
    assert_eq!(out, "applied\ngame started\n");

    scm::agent::write(&jar, &exe, false).unwrap();
    assert_eq!(game(base, &jar, &instance, base), "game started\n");

    scm::agent::write(&jar, &base.join("moved"), true).unwrap();
    assert_eq!(game(base, &jar, &instance, base), "game started\n");
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 2);

    let other = base.join("other copy").join("SkyblockConfigManager");
    std::fs::create_dir_all(other.parent().unwrap()).unwrap();
    std::fs::write(&other, format!("#!/bin/sh\necho \"other $@\" >> '{}'\necho applied by the other copy\n", log.display())).unwrap();
    std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o755)).unwrap();
    scm::agent::write(&jar, &other, true).unwrap();
    assert_eq!(scm::agent::status(&jar, &exe).other_copy.as_deref(), Some(other.as_path()));
    assert_eq!(game(base, &jar, &instance, base), "applied by the other copy\ngame started\n");
    scm::agent::write(&jar, &exe, true).unwrap();
    assert_eq!(scm::agent::status(&jar, &exe), scm::agent::Status { on: true, other_copy: None });
    assert_eq!(game(base, &jar, &instance, base), "applied\ngame started\n");
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(calls.lines().filter(|l| l.starts_with("other --apply-at-launch ")).count(), 1);
    assert_eq!(calls.lines().count(), 4);
}
