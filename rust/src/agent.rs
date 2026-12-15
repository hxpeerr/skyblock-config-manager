use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;

use crate::fsutil::{atomic_write_bytes, path_key};
use crate::prefs;

const CLASS: &[u8] = include_bytes!("../assets/agent/Agent.class");
const STATE: &str = "scm-agent.txt";
const MANIFEST: &str = "Manifest-Version: 1.0\r\nPremain-Class: scm.Agent\r\n\r\n";
const FILE: &str = ".skyblock_config_manager.agent.jar";

pub fn jar() -> Option<PathBuf> {
    prefs::home().map(|h| h.join(FILE))
}

pub fn argument(jar: &Path) -> String {
    let arg = format!("-javaagent:{}", jar.display());
    if arg.contains(' ') { format!("\"{arg}\"") } else { arg }
}

pub fn build(exe: &Path, on: bool) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let state = format!("{}\n{}\n", if on { "on" } else { "off" }, exe.display());
    for (name, bytes) in [("META-INF/MANIFEST.MF", MANIFEST.as_bytes()), ("scm/Agent.class", CLASS), (STATE, state.as_bytes())] {
        z.start_file(name, opts).expect("writing to memory can't fail");
        z.write_all(bytes).expect("writing to memory can't fail");
    }
    z.finish().expect("writing to memory can't fail").into_inner()
}

pub fn write(jar: &Path, exe: &Path, on: bool) -> Result<(), String> {
    atomic_write_bytes(jar, &build(exe, on)).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Couldn't write {}. If Minecraft is running, close it and try again. ({e})", jar.display()),
        _ => format!("Couldn't write {}: {e}", jar.display()),
    })
}

pub fn read(jar: &Path) -> Option<(bool, PathBuf)> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(jar).ok()?).ok()?;
    let mut text = String::new();
    z.by_name(STATE).ok()?.read_to_string(&mut text).ok()?;
    let mut lines = text.lines();
    let on = lines.next()? == "on";
    Some((on, PathBuf::from(lines.next()?)))
}

pub fn is_on(jar: &Path, exe: &Path) -> bool {
    read(jar).is_some_and(|(on, at)| on && path_key(&at.to_string_lossy()) == path_key(&exe.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_jar_that_knows_the_app_and_its_state() {
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("agent.jar");
        let exe = dir.path().join("My Apps").join("SkyblockConfigManager.exe");
        assert!(!is_on(&jar, &exe));
        write(&jar, &exe, true).unwrap();
        assert_eq!(read(&jar), Some((true, exe.clone())));
        assert!(is_on(&jar, &exe));
        assert!(!is_on(&jar, &dir.path().join("other.exe")));
        let mut z = zip::ZipArchive::new(std::fs::File::open(&jar).unwrap()).unwrap();
        let mut manifest = String::new();
        z.by_name("META-INF/MANIFEST.MF").unwrap().read_to_string(&mut manifest).unwrap();
        assert!(manifest.contains("Premain-Class: scm.Agent\r\n"));
        assert_eq!(z.by_name("scm/Agent.class").unwrap().size() as usize, CLASS.len());
        drop(z);
        write(&jar, &exe, false).unwrap();
        assert_eq!(read(&jar), Some((false, exe)));
    }

    #[test]
    fn quotes_the_argument_only_when_needed() {
        assert_eq!(argument(Path::new("/home/alex/a.jar")), "-javaagent:/home/alex/a.jar");
        assert_eq!(argument(Path::new("/home/alex smith/a.jar")), "\"-javaagent:/home/alex smith/a.jar\"");
    }

    #[test]
    fn carries_a_compiled_agent() {
        assert_eq!(&CLASS[..4], &[0xCA, 0xFE, 0xBA, 0xBE]);
        assert!(CLASS.windows(9).any(|w| w == b"scm/Agent"), "assets/agent/Agent.class isn't the compiled agent");
        assert!(CLASS.windows(7).any(|w| w == b"premain"), "assets/agent/Agent.class has no premain");
    }
}
