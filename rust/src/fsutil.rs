use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::features::ModSpec;

pub type Stamp = (u64, u128);

fn stamp_of(m: &fs::Metadata) -> io::Result<Stamp> {
    let ns = m.modified()?.duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Ok((m.len(), ns))
}

pub fn stamp(p: &Path) -> io::Result<Stamp> {
    stamp_of(&fs::metadata(p)?)
}

pub fn entry_stamp(e: &fs::DirEntry) -> io::Result<Stamp> {
    if e.file_type()?.is_symlink() { stamp(&e.path()) } else { stamp_of(&e.metadata()?) }
}

pub fn read_text(p: &Path) -> io::Result<String> {
    let bytes = fs::read(p)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("not UTF-8 text ({e})")))?;
    Ok(if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text })
}

pub fn atomic_write(path: &Path, text: &str) -> io::Result<()> {
    atomic_write_bytes(path, text.as_bytes())
}

pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tmp = tempfile::Builder::new().prefix(&format!("{name}.")).suffix(".tmp").tempfile_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    if let Ok(m) = fs::metadata(path) {
        let _ = fs::set_permissions(tmp.path(), m.permissions());
    }
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn copy_with_times(src: &Path, dst: &Path) -> io::Result<()> {
    fs::copy(src, dst)?;
    let m = fs::metadata(src)?;
    let times = fs::FileTimes::new().set_accessed(m.accessed()?).set_modified(m.modified()?);
    fs::OpenOptions::new().write(true).open(dst)?.set_times(times)
}

pub fn sorted_entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    out.sort_by_cached_key(|p| sort_key(p));
    Ok(out)
}

fn sort_key(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

pub fn path_key(path: &str) -> String {
    let s = path.replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s.to_string() }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    if path_key(&a.to_string_lossy()) == path_key(&b.to_string_lossy()) {
        return true;
    }
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

pub fn has_json_suffix(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).is_some_and(|e| e == "json" || e == "jsonc")
}

pub fn find_files(folder: &Path, spec: &ModSpec) -> Vec<PathBuf> {
    if let Some(d) = &spec.dir {
        let found: Vec<PathBuf> = sorted_entries(&folder.join(d))
            .unwrap_or_default()
            .into_iter()
            .filter(|p| has_json_suffix(p) && p.is_file())
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    for rel in &spec.files {
        let p = folder.join(rel);
        if p.is_file() {
            return vec![p];
        }
    }
    Vec::new()
}
