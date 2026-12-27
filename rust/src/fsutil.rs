use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::features::ModSpec;

pub type Stamp = (u64, i128);

fn stamp_of(m: &fs::Metadata) -> io::Result<Stamp> {
    let ns = match m.modified()?.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    Ok((m.len(), ns))
}

pub fn stamp(p: &Path) -> io::Result<Stamp> {
    stamp_of(&fs::metadata(p)?)
}

pub fn entry_stamp(e: &fs::DirEntry) -> io::Result<Stamp> {
    if e.file_type()?.is_symlink() { stamp(&e.path()) } else { stamp_of(&e.metadata()?) }
}

pub fn read_text(p: &Path) -> io::Result<String> {
    text_of(fs::read(p)?)
}

pub fn text_of(bytes: Vec<u8>) -> io::Result<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("not UTF-8 text ({e})")))?;
    Ok(if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text })
}

pub fn refuse_read_only(path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(m) if m.permissions().readonly() => Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only")),
        _ => Ok(()),
    }
}

pub fn content_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

pub fn hash_of(p: &Path) -> io::Result<u64> {
    Ok(content_hash(&fs::read(p)?))
}

pub fn atomic_write(path: &Path, text: &str) -> io::Result<()> {
    atomic_write_bytes(path, text.as_bytes())
}

pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write_checked(path, bytes, |_| Ok(()))
}

/// Writes `bytes` over `path` atomically. `check` runs on the resolved path after the
/// replacement is written and synced but before it is renamed into place, so a file that
/// changed since it was read is caught with no window left between the check and the swap.
pub fn atomic_write_checked(path: &Path, bytes: &[u8], check: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let linked = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let path = if linked { fs::canonicalize(path)? } else { path.to_path_buf() };
    refuse_read_only(&path)?;
    let old = fs::metadata(&path).ok();
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tmp = tempfile::Builder::new().prefix(&format!("{name}.")).suffix(".tmp").tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    if let Some(m) = old {
        let _ = fs::set_permissions(tmp.path(), m.permissions());
    }
    check(&path)?;
    tmp.persist(&path).map_err(|e| e.error)?;
    Ok(())
}

pub fn copy_with_times(src: &Path, dst: &Path) -> io::Result<()> {
    let existed = fs::symlink_metadata(dst).is_ok();
    let copied = fs::copy(src, dst).and_then(|_| {
        let m = fs::metadata(src)?;
        let times = fs::FileTimes::new().set_accessed(m.accessed()?).set_modified(m.modified()?);
        fs::OpenOptions::new().write(true).open(dst)?.set_times(times)
    });
    if copied.is_err() && !existed && fs::remove_file(dst).is_err() {
        if let Ok(m) = fs::metadata(dst) {
            let mut p = m.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = fs::set_permissions(dst, p);
        }
        let _ = fs::remove_file(dst);
    }
    copied
}

pub fn sorted_entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut failed = None;
    for entry in fs::read_dir(dir)? {
        match entry {
            Ok(e) => out.push(e.path()),
            Err(e) => failed = Some(e),
        }
    }
    if out.is_empty() && let Some(e) = failed {
        return Err(e);
    }
    out.sort_by_cached_key(|p| sort_key(p));
    Ok(out)
}

fn sort_key(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

pub fn path_key(path: &str) -> String {
    let s = path.replace('\\', "/");
    let trailing = s.ends_with('/');
    let trimmed = s.trim_end_matches('/');
    let s = if trailing && (trimmed.is_empty() || trimmed.ends_with(':')) { format!("{trimmed}/") } else { trimmed.to_string() };
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if path_key(&a.to_string_lossy()) == path_key(&b.to_string_lossy()) {
        return true;
    }
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// True when `path`, with every symlink resolved, still sits inside `root`. A config file that is a
/// link pointing out of the config folder is refused, so a folder from an untrusted source can't make
/// the app write over a file somewhere else.
pub fn inside(root: &Path, path: &Path) -> bool {
    let Ok(root) = fs::canonicalize(root) else { return false };
    let resolved = match fs::canonicalize(path) {
        Ok(p) => p,
        // A file that isn't there yet (restoring one that was deleted) is judged by its folder.
        Err(_) => match (path.parent(), path.file_name()) {
            (Some(dir), Some(name)) => match fs::canonicalize(dir) {
                Ok(d) => d.join(name),
                Err(_) => return false,
            },
            _ => return false,
        },
    };
    resolved.starts_with(&root)
}

pub fn has_json_suffix(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| e == "json" || e == "jsonc")
}

pub fn find_files(folder: &Path, spec: &ModSpec) -> Vec<PathBuf> {
    if let Some(d) = &spec.dir {
        let found: Vec<PathBuf> = sorted_entries(&folder.join(d))
            .unwrap_or_default()
            .into_iter()
            .filter(|p| has_json_suffix(p) && p.is_file() && inside(folder, p))
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    for rel in &spec.files {
        let p = folder.join(rel);
        if p.is_file() && inside(folder, &p) {
            return vec![p];
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(files: &[&str], dir: Option<&str>) -> ModSpec {
        ModSpec { files: files.iter().map(|s| s.to_string()).collect(), dir: dir.map(str::to_string), id: None, old_ids: Vec::new(), slug: None, curseforge: None }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        out.sort();
        out
    }

    #[test]
    fn replaces_files_whole_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        atomic_write(&path, "{\"a\": 1}").unwrap();
        atomic_write(&path, "{}").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        assert_eq!(names(dir.path()), ["config.json"]);
        assert!(atomic_write(&dir.path().join("missing").join("x.json"), "{}").is_err());
    }

    #[test]
    fn leaves_read_only_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "{}").unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms.clone()).unwrap();
        let err = atomic_write(&path, "{\"a\": 1}").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("read-only"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
        assert_eq!(names(dir.path()), ["config.json"]);
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&path, perms).unwrap();
    }

    #[test]
    fn writes_through_a_symlink_to_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("shared").join("skyblocker.json");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "{}").unwrap();
        let link = dir.path().join("skyblocker.json");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&target, &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&target, &link);
        if made.is_err() {
            return;
        }
        atomic_write(&link, "{\"a\": 1}").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "{\"a\": 1}");
        assert_eq!(names(&dir.path().join("shared")), ["skyblocker.json"]);
    }

    #[test]
    fn reads_text_with_a_byte_order_mark_and_any_line_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        fs::write(&path, b"\xef\xbb\xbf{\r\n  \"a\": 1,\r  \"b\": \"\xc3\xa9\"\n}").unwrap();
        assert_eq!(read_text(&path).unwrap(), "{\n  \"a\": 1,\n  \"b\": \"\u{e9}\"\n}");
        fs::write(&path, b"{\"a\": \"\xff\"}").unwrap();
        let err = read_text(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().starts_with("not UTF-8 text"), "{err}");
    }

    #[test]
    fn copies_keep_the_time_they_were_changed() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("a.json"), dir.path().join("a.json.bak"));
        fs::write(&src, "{}").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::options().write(true).open(&src).unwrap().set_modified(old).unwrap();
        copy_with_times(&src, &dst).unwrap();
        assert_eq!(fs::metadata(&dst).unwrap().modified().unwrap(), old);
        assert_eq!(stamp(&src).unwrap(), stamp(&dst).unwrap());
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("a.json"), dir.path().join("a.json.bak"));
        fs::write(&src, "{}").unwrap();
        let mut perms = fs::metadata(&src).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&src, perms.clone()).unwrap();
        let copied = copy_with_times(&src, &dst);
        let left = names(dir.path());
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        for file in &left {
            let _ = fs::set_permissions(dir.path().join(file), perms.clone());
        }
        assert!(copied.is_err() || !cfg!(windows), "{copied:?}");
        assert_eq!(left.len(), if copied.is_ok() { 2 } else { 1 }, "{left:?}");
        assert!(copy_with_times(&dir.path().join("missing.json"), &dst).is_err());
    }

    #[test]
    fn finds_config_files_in_a_folder_or_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fs::create_dir_all(d.join("firmament").join("nested")).unwrap();
        for f in ["b.json", "A.JSON", "c.jsonc", "notes.txt", "nested/d.json"] {
            fs::write(d.join("firmament").join(f), "{}").unwrap();
        }
        let found: Vec<String> = find_files(d, &spec(&["firmament.json"], Some("firmament"))).iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        if cfg!(windows) {
            assert_eq!(found, ["A.JSON", "b.json", "c.jsonc"]);
        } else {
            assert_eq!(found.len(), 3);
        }
        fs::write(d.join("second.json"), "{}").unwrap();
        assert_eq!(find_files(d, &spec(&["first.json", "second.json"], Some("empty"))), [d.join("second.json")]);
        fs::write(d.join("first.json"), "{}").unwrap();
        assert_eq!(find_files(d, &spec(&["first.json", "second.json"], None)), [d.join("first.json")]);
        assert!(find_files(d, &spec(&["none.json"], None)).is_empty());
    }

    #[test]
    fn tells_when_two_paths_are_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("SkyblockConfigManager.exe");
        fs::write(&file, "").unwrap();
        assert!(same_path(&file, &dir.path().join(".").join("SkyblockConfigManager.exe")));
        assert!(same_path(Path::new("C:\\Tools\\app.exe"), Path::new("C:/Tools/app.exe/")));
        assert!(!same_path(&file, &dir.path().join("other.exe")));
        assert!(!same_path(Path::new("/a/app"), Path::new("/b/app")));
    }

    #[test]
    fn a_folder_key_keeps_the_slash_that_means_the_root() {
        assert_eq!(path_key("/"), "/");
        assert_eq!(path_key("//"), "/");
        assert_eq!(path_key("/a/b/"), "/a/b");
        assert_eq!(path_key("/a/b"), "/a/b");
        if cfg!(windows) {
            assert_eq!(path_key("C:\\"), "c:/");
            assert_eq!(path_key("C:/Users/"), "c:/users");
        }
    }

    #[test]
    fn a_time_before_1970_is_not_mistaken_for_the_epoch() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.json"), dir.path().join("b.json"));
        fs::write(&a, "{}").unwrap();
        fs::write(&b, "{}").unwrap();
        let at = |secs: u64| std::time::UNIX_EPOCH - std::time::Duration::from_secs(secs);
        for (path, when) in [(&a, at(86_400)), (&b, at(172_800))] {
            if fs::File::options().write(true).open(path).unwrap().set_modified(when).is_err() {
                return;
            }
        }
        let (_, first) = stamp(&a).unwrap();
        let (_, second) = stamp(&b).unwrap();
        assert!(first < 0, "a pre-epoch time must sort before the epoch: {first}");
        assert_ne!(first, second, "two different pre-epoch times must not collapse into one");
        assert!(first < 0 && second < 0, "both must sort before the epoch: {first} {second}");
    }

    #[test]
    fn a_copy_that_fails_leaves_a_file_it_did_not_make_alone() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("a.json.bak_20260101_000000");
        fs::write(&dst, "PRECIOUS").unwrap();
        assert!(copy_with_times(&dir.path().join("missing.json"), &dst).is_err());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "PRECIOUS");
    }
}
