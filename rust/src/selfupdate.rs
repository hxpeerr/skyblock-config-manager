use std::fs;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::updates::{agent_with, base, from_ureq, get_json, HttpError};
use crate::versions::newer;

pub const REPO: &str = "hxpeerr/skyblock-config-manager";
const APP: &str = "SkyblockConfigManager";
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// GitHub's `digest` for the asset, e.g. `sha256:...`. Checked before the file is run.
    pub digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub page: String,
    pub published: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }

    pub fn is_newer_than(&self, version: &str) -> bool {
        newer(&self.tag, version)
    }

    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 { 0.0 } else { self.done.load(Ordering::Relaxed) as f32 / total as f32 }
    }
}

pub fn release_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

pub fn support_request(name: &str, id: &str, version: &str, minecraft: &str, files: &[String]) -> String {
    let files: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
    let title = format!("Support {name}");
    let body = format!(
        "Please compare the settings of **{name}** with the other supported mods.\n\n- Mod id: `{id}`\n- Version: {version}\n- Minecraft: {minecraft}\n- Config files: {}\n- App version: {}\n",
        files.join(", "),
        crate::VERSION
    );
    format!("https://github.com/{REPO}/issues/new?title={}&body={}", percent(&title), percent(&body))
}

pub fn asset_name() -> &'static str {
    if cfg!(windows) {
        "SkyblockConfigManager.exe"
    } else if cfg!(target_os = "macos") {
        "SkyblockConfigManager-macOS.zip"
    } else {
        "SkyblockConfigManager-Linux.zip"
    }
}

pub fn parse_release(v: &Value) -> Result<Release, String> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let tag = text("tag_name");
    if tag.is_empty() {
        return Err("the release has no version tag".into());
    }
    let assets = v
        .get("assets")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a.get("name")?.as_str()?.to_string(),
                        size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                        url: a.get("browser_download_url")?.as_str()?.to_string(),
                        digest: a.get("digest").and_then(Value::as_str).map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        name: text("name"),
        notes: text("body").replace("\r\n", "\n"),
        page: if text("html_url").is_empty() { release_page() } else { text("html_url") },
        published: text("published_at").chars().take(10).collect(),
        tag,
        assets,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Heading,
    Bullet,
    Text,
    Gap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Plain,
    Strong,
    Code,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLine {
    pub block: Block,
    pub spans: Vec<(Span, String)>,
}

pub fn note_lines(notes: &str) -> Vec<NoteLine> {
    let mut out: Vec<NoteLine> = Vec::new();
    for raw in notes.split('\n') {
        let line = raw.trim();
        if line.starts_with("<!--") {
            continue;
        }
        let rule = line.len() >= 3 && ['-', '*', '_'].iter().any(|&r| line.chars().all(|c| c == r));
        if line.is_empty() || rule {
            if out.last().is_some_and(|l| l.block != Block::Gap) {
                out.push(NoteLine { block: Block::Gap, spans: Vec::new() });
            }
            continue;
        }
        let hashes = line.len() - line.trim_start_matches('#').len();
        let (block, text) = if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            (Block::Heading, line[hashes..].trim())
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|p| line.strip_prefix(p)) {
            (Block::Bullet, rest.trim())
        } else {
            (Block::Text, line)
        };
        out.push(NoteLine { block, spans: inline_spans(text) });
    }
    while out.last().is_some_and(|l| l.block == Block::Gap) {
        out.pop();
    }
    out
}

fn push_span(out: &mut Vec<(Span, String)>, span: Span, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some((last, joined)) if *last == span => joined.push_str(text),
        _ => out.push((span, text.to_string())),
    }
}

fn link(s: &str) -> Option<(&str, &str)> {
    if !s.starts_with('[') {
        return None;
    }
    let close = s.find("](")?;
    let end = close + 2 + s[close + 2..].find(')')?;
    Some((&s[1..close], &s[end + 1..]))
}

fn inline_spans(text: &str) -> Vec<(Span, String)> {
    let mut out = Vec::new();
    let mut strong = false;
    let mut rest = text;
    while !rest.is_empty() {
        let plain = if strong { Span::Strong } else { Span::Plain };
        if let Some(r) = rest.strip_prefix("**") {
            strong = !strong;
            rest = r;
            continue;
        }
        if let Some(r) = rest.strip_prefix('`') && let Some(end) = r.find('`') {
            push_span(&mut out, Span::Code, &r[..end]);
            rest = &r[end + 1..];
            continue;
        }
        if let Some((label, after)) = link(rest) {
            push_span(&mut out, plain, label);
            rest = after;
            continue;
        }
        let n = rest.char_indices().skip(1).find(|&(_, c)| matches!(c, '*' | '`' | '[')).map_or(rest.len(), |(i, _)| i);
        push_span(&mut out, plain, &rest[..n]);
        rest = &rest[n..];
    }
    out
}

pub fn latest_release() -> Result<Release, String> {
    let url = format!("{}/repos/{REPO}/releases/latest", base("SCM_RELEASES_API", "https://api.github.com"));
    match get_json(&url) {
        Ok(v) => parse_release(&v),
        Err(HttpError::Status(404)) => Err("there's no release yet".into()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn download(asset: &Asset, dest: &Path, progress: &Progress) -> Result<(), String> {
    progress.total.store(asset.size, Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let mut resp = agent_with(Duration::from_secs(900)).get(&asset.url).call().map_err(|e| from_ureq(e).to_string())?;
    let mut reader = resp.body_mut().with_config().limit(MAX_DOWNLOAD).reader();
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress.done.store(done, Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    if asset.size > 0 && done != asset.size {
        let _ = fs::remove_file(dest);
        return Err(format!("the download stopped early ({done} of {} bytes)", asset.size));
    }
    verify_digest(asset, dest)
}

/// Refuses a download GitHub lists no checksum for, and one that doesn't match it.
fn verify_digest(asset: &Asset, dest: &Path) -> Result<(), String> {
    let Some(digest) = &asset.digest else {
        let _ = fs::remove_file(dest);
        return Err("GitHub doesn't list a checksum for this download, so it wasn't used".into());
    };
    let expected = digest.strip_prefix("sha256:").unwrap_or(digest);
    let actual = match sha256_file(dest) {
        Ok(a) => a,
        Err(e) => {
            let _ = fs::remove_file(dest);
            return Err(e.to_string());
        }
    };
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_file(dest);
        return Err("the download doesn't match the checksum GitHub lists for it, so it wasn't used".into());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension().is_some_and(|e| e == "app");
    is_bundle.then(|| bundle.to_path_buf())
}

pub fn check_runs(binary: &Path, version: &str) -> Result<(), String> {
    let fail = |why: String| format!("the new version doesn't run on this system ({why})");
    let mut child = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| fail(e.to_string()))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().map_err(|e| fail(e.to_string()))?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(fail("it didn't answer".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().map_err(|e| fail(e.to_string()))?;
    let printed = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && printed == version {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let why = match stderr.lines().map(str::trim).find(|l| !l.is_empty()) {
        Some(line) => line.to_string(),
        None if out.status.success() => format!("it says it's version {printed}"),
        None => out.status.to_string(),
    };
    Err(fail(why))
}

const MACHINE: u16 = if cfg!(target_arch = "aarch64") { 0xaa64 } else if cfg!(target_arch = "x86") { 0x14c } else { 0x8664 };

fn pe_machine(head: &[u8]) -> Option<u16> {
    let at = |i: usize, n: usize| head.get(i..i + n);
    if at(0, 2)? != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(at(0x3c, 4)?.try_into().ok()?) as usize;
    if at(pe, 4)? != b"PE\0\0" {
        return None;
    }
    Some(u16::from_le_bytes(at(pe + 4, 2)?.try_into().ok()?))
}

fn check_windows_app(path: &Path) -> Result<(), String> {
    let mut head = Vec::new();
    fs::File::open(path).and_then(|f| f.take(4096).read_to_end(&mut head)).map_err(|e| e.to_string())?;
    match pe_machine(&head) {
        Some(MACHINE) => Ok(()),
        Some(_) => Err("the download is a Windows app for another kind of processor".into()),
        None => Err("the download isn't a Windows app".into()),
    }
}

pub fn install(downloaded: &Path, exe: &Path, version: &str) -> Result<PathBuf, String> {
    let check = |binary: &Path| check_runs(binary, version);
    if cfg!(windows) {
        check_windows_app(downloaded)?;
        check(downloaded)?;
        replace_exe(downloaded, exe)
    } else if let Some(bundle) = bundle_of(exe).filter(|_| cfg!(target_os = "macos")) {
        replace_bundle_contents(downloaded, &bundle, check)
    } else {
        replace_binary_from_zip(downloaded, exe, check)
    }
}

pub fn old_exe(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".old");
    exe.with_file_name(name)
}

pub fn replace_exe(new: &Path, exe: &Path) -> Result<PathBuf, String> {
    let old = old_exe(exe);
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(|e| format!("couldn't move the running app aside: {e}"))?;
    if let Err(e) = fs::rename(new, exe).or_else(|_| fs::copy(new, exe).map(|_| ())) {
        let _ = fs::rename(&old, exe);
        return Err(format!("couldn't put the new version in place: {e}"));
    }
    let _ = fs::remove_file(new);
    Ok(exe.to_path_buf())
}

type ZipEntry = (String, Vec<u8>, Option<u32>);

fn zip_entry_bytes(zip_path: &Path, wanted: impl Fn(&str) -> bool) -> Result<Vec<ZipEntry>, String> {
    let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| format!("the download isn't a valid zip: {e}"))?;
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.replace('\\', "/");
        if entry.is_dir() || !wanted(&name) || name.split('/').any(|p| p == "..") {
            continue;
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        out.push((name, data, entry.unix_mode()));
    }
    Ok(out)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o0777));
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

pub fn replace_binary_from_zip(zip_path: &Path, exe: &Path, check: impl Fn(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
    let entries = zip_entry_bytes(zip_path, |n| n.rsplit('/').next() == Some(APP))?;
    let (_, data, mode) = entries.into_iter().next().ok_or("the download doesn't contain the app")?;
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = exe.with_file_name(name);
    fs::write(&new, &data).map_err(|e| e.to_string())?;
    set_mode(&new, mode.unwrap_or(0o755) | 0o755);
    if let Err(e) = check(&new) {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    fs::rename(&new, exe).map_err(|e| {
        let _ = fs::remove_file(&new);
        format!("couldn't put the new version in place: {e}")
    })?;
    let _ = fs::remove_file(zip_path);
    Ok(exe.to_path_buf())
}

pub fn replace_bundle_contents(zip_path: &Path, bundle: &Path, check: impl Fn(&Path) -> Result<(), String>) -> Result<PathBuf, String> {
    let entries = zip_entry_bytes(zip_path, |n| n.split('/').nth(1) == Some("Contents") && n.split('/').next().is_some_and(|b| b.ends_with(".app")))?;
    if !entries.iter().any(|(n, _, _)| n.ends_with(&format!("/Contents/MacOS/{APP}"))) {
        return Err("the download doesn't contain the app".into());
    }
    let contents = bundle.join("Contents");
    let staged = bundle.join("Contents.new");
    let old = bundle.join("Contents.old");
    let _ = fs::remove_dir_all(&staged);
    let _ = fs::remove_dir_all(&old);
    for (name, data, mode) in &entries {
        let rel: PathBuf = name.split('/').skip(2).collect();
        let path = staged.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&path, data).map_err(|e| e.to_string())?;
        if let Some(m) = mode {
            set_mode(&path, *m);
        }
    }
    if let Err(e) = check(&staged.join("MacOS").join(APP)) {
        let _ = fs::remove_dir_all(&staged);
        return Err(e);
    }
    fs::rename(&contents, &old).map_err(|e| format!("couldn't move the running app aside: {e}"))?;
    if let Err(e) = fs::rename(&staged, &contents) {
        let _ = fs::rename(&old, &contents);
        return Err(format!("couldn't put the new version in place: {e}"));
    }
    let _ = fs::remove_dir_all(&old);
    let _ = fs::remove_file(zip_path);
    Ok(bundle.to_path_buf())
}

pub fn download_path(exe: &Path) -> PathBuf {
    if cfg!(windows) {
        exe.with_file_name(format!("{APP}.new.exe"))
    } else {
        exe.with_file_name(format!("{}.download", asset_name()))
    }
}

pub fn cleanup(exe: &Path) {
    let _ = fs::remove_file(download_path(exe));
    if let Some(bundle) = bundle_of(exe) {
        let _ = fs::remove_dir_all(bundle.join("Contents.old"));
        let _ = fs::remove_dir_all(bundle.join("Contents.new"));
    }
    let old = old_exe(exe);
    for _ in 0..40 {
        if !old.exists() || fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

pub fn restart(target: &Path) -> std::io::Result<()> {
    if target.extension().is_some_and(|e| e == "app") {
        std::process::Command::new("open").arg("-n").arg(target).spawn()?;
    } else {
        let mut cmd = std::process::Command::new(target);
        if let Ok(dir) = std::env::current_dir() {
            cmd.current_dir(dir);
        }
        cmd.spawn()?;
    }
    Ok(())
}

pub fn open_in_browser(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let result = if cfg!(windows) {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    let _ = result;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_digest_github_lists_for_an_asset() {
        let v = json!({"tag_name": "v1.2.3", "assets": [
            {"name": "a.zip", "size": 3, "browser_download_url": "https://x/a.zip", "digest": "sha256:abc"},
            {"name": "b.zip", "size": 3, "browser_download_url": "https://x/b.zip"}
        ]});
        let r = parse_release(&v).unwrap();
        assert_eq!(r.asset("a.zip").unwrap().digest.as_deref(), Some("sha256:abc"));
        assert_eq!(r.asset("b.zip").unwrap().digest, None);
    }

    #[test]
    fn a_download_without_a_checksum_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        std::fs::write(&p, b"abc").unwrap();
        let asset = Asset { name: "x".into(), size: 3, url: "https://x".into(), digest: None };
        assert!(verify_digest(&asset, &p).is_err());
        assert!(!p.exists(), "the file was kept");
    }

    #[test]
    fn a_download_that_does_not_match_its_checksum_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        std::fs::write(&p, b"abc").unwrap();
        let bad = Asset { name: "x".into(), size: 3, url: "https://x".into(), digest: Some("sha256:00".into()) };
        assert!(verify_digest(&bad, &p).is_err());
        assert!(!p.exists(), "the file was kept");
        std::fs::write(&p, b"abc").unwrap();
        let good = Asset {
            name: "x".into(),
            size: 3,
            url: "https://x".into(),
            digest: Some("sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into()),
        };
        assert!(verify_digest(&good, &p).is_ok());
    }

    #[test]
    fn hashes_a_downloaded_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn builds_a_support_request_link() {
        let url = support_request("Fish & Chips", "fishchips", "1.2.0+26.2", "26.2", &["fishchips/config.json".into()]);
        let (base, query) = url.split_once('?').unwrap();
        assert_eq!(base, format!("https://github.com/{REPO}/issues/new"));
        assert!(query.starts_with("title=Support%20Fish%20%26%20Chips&body=Please%20compare"));
        assert!(query.contains("%60fishchips%2Fconfig.json%60"));
        assert!(query.contains("1.2.0%2B26.2"));
        assert!(query.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~%=&".contains(c)));
    }

    fn zip_with(path: &Path, files: &[(&str, &[u8], u32)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data, mode) in files {
            let opts = zip::write::SimpleFileOptions::default().unix_permissions(*mode);
            z.start_file(*name, opts).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn reads_a_release() {
        let r = parse_release(&json!({"tag_name": "v4.1.0", "name": "v4.1.0", "body": "a\r\nb", "html_url": "https://x/r",
            "published_at": "2026-11-20T10:00:00Z", "assets": [{"name": "SkyblockConfigManager.exe", "size": 3,
            "browser_download_url": "https://x/a.exe"}, {"name": "broken"}]})).unwrap();
        assert_eq!(r.version(), "4.1.0");
        assert_eq!(r.notes, "a\nb");
        assert_eq!(r.published, "2026-11-20");
        assert_eq!(r.assets.len(), 1);
        assert!(r.is_newer_than("4.0.2"));
        assert!(!r.is_newer_than("4.1.0"));
        assert!(parse_release(&json!({"name": "x"})).is_err());
    }

    #[test]
    fn swaps_an_exe_and_keeps_the_old_one_aside() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("SkyblockConfigManager.exe");
        let new = dir.path().join("download.tmp");
        fs::write(&exe, b"old").unwrap();
        fs::write(&new, b"new").unwrap();
        replace_exe(&new, &exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(old_exe(&exe)).unwrap(), b"old");
        fs::write(download_path(&exe), b"partial").unwrap();
        cleanup(&exe);
        assert!(!old_exe(&exe).exists());
        assert!(!download_path(&exe).exists());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
    }

    #[test]
    fn reads_release_notes() {
        let notes = "<!-- made by GitHub -->\n## What's Changed\r\n* **Bold** and `code` by [someone](https://x)\n\n\n---\nPlain ** text\n\n";
        let line = |block, spans: &[(Span, &str)]| NoteLine { block, spans: spans.iter().map(|&(s, t)| (s, t.to_string())).collect() };
        assert_eq!(note_lines(notes), vec![
            line(Block::Heading, &[(Span::Plain, "What's Changed")]),
            line(Block::Bullet, &[(Span::Strong, "Bold"), (Span::Plain, " and "), (Span::Code, "code"), (Span::Plain, " by someone")]),
            line(Block::Gap, &[]),
            line(Block::Text, &[(Span::Plain, "Plain "), (Span::Strong, " text")]),
        ]);
        assert!(note_lines("\n \n").is_empty());
    }

    #[test]
    fn replaces_a_binary_from_the_linux_zip() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("SkyblockConfigManager");
        let zip_path = dir.path().join("download.zip");
        fs::write(&exe, b"old").unwrap();
        zip_with(&zip_path, &[("SkyblockConfigManager", b"new", 0o755)]);
        replace_binary_from_zip(&zip_path, &exe, |_| Ok(())).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&exe).unwrap().permissions().mode() & 0o111, 0o111);
        }
        let bad = dir.path().join("bad.zip");
        zip_with(&bad, &[("readme.txt", b"x", 0o644)]);
        assert!(replace_binary_from_zip(&bad, &exe, |_| Ok(())).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        let newer = dir.path().join("newer.zip");
        zip_with(&newer, &[("SkyblockConfigManager", b"newer", 0o755)]);
        let err = replace_binary_from_zip(&newer, &exe, |_| Err("it doesn't start".into())).unwrap_err();
        assert_eq!(err, "it doesn't start");
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert!(!dir.path().join("SkyblockConfigManager.new").exists());
    }

    #[test]
    fn swaps_the_contents_of_a_mac_app() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("SkyblockConfigManager.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/SkyblockConfigManager"), b"old").unwrap();
        fs::write(bundle.join("Contents/Info.plist"), b"old plist").unwrap();
        let exe = bundle.join("Contents/MacOS/SkyblockConfigManager");
        assert_eq!(bundle_of(&exe), Some(bundle.clone()));
        let zip_path = dir.path().join("mac.zip");
        zip_with(&zip_path, &[("SkyblockConfigManager.app/Contents/Info.plist", b"new plist", 0o644),
                              ("SkyblockConfigManager.app/Contents/MacOS/SkyblockConfigManager", b"new", 0o755),
                              ("SkyblockConfigManager.app/Contents/Resources/icon.icns", b"icon", 0o644)]);
        let checked = std::cell::RefCell::new(None);
        let refuse = |p: &Path| {
            *checked.borrow_mut() = Some(fs::read(p).unwrap());
            Err("it doesn't start".to_string())
        };
        assert!(replace_bundle_contents(&zip_path, &bundle, refuse).is_err());
        assert_eq!(checked.borrow().as_deref(), Some(&b"new"[..]));
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert!(!bundle.join("Contents.new").exists());
        replace_bundle_contents(&zip_path, &bundle, |_| Ok(())).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(bundle.join("Contents/Info.plist")).unwrap(), b"new plist");
        assert!(bundle.join("Contents/Resources/icon.icns").exists());
        assert!(!bundle.join("Contents.old").exists());
    }

    #[test]
    fn knows_a_windows_app_for_this_processor_before_running_it() {
        let mut head = vec![0u8; 512];
        head[..2].copy_from_slice(b"MZ");
        head[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        head[0x80..0x84].copy_from_slice(b"PE\0\0");
        head[0x84..0x86].copy_from_slice(&MACHINE.to_le_bytes());
        assert_eq!(pe_machine(&head), Some(MACHINE));
        head[0x84..0x86].copy_from_slice(&0x1c0u16.to_le_bytes());
        assert_eq!(pe_machine(&head), Some(0x1c0));
        head[0x3c..0x40].copy_from_slice(&0x1000u32.to_le_bytes());
        assert_eq!(pe_machine(&head), None);
        assert_eq!(pe_machine(b"MZ"), None);
        assert_eq!(pe_machine(b"<!DOCTYPE html><html>Not Found</html>"), None);
        let dir = tempfile::tempdir().unwrap();
        let html = dir.path().join("page.exe");
        fs::write(&html, "<html>rate limited</html>").unwrap();
        assert_eq!(check_windows_app(&html), Err("the download isn't a Windows app".into()));
        if cfg!(windows) {
            assert_eq!(check_windows_app(&std::env::current_exe().unwrap()), Ok(()));
            let exe = dir.path().join("SkyblockConfigManager.exe");
            fs::write(&exe, b"old").unwrap();
            assert_eq!(install(&html, &exe, "9.9.9"), Err("the download isn't a Windows app".into()));
            assert_eq!(fs::read(&exe).unwrap(), b"old");
        }
    }

    #[cfg(unix)]
    #[test]
    fn runs_the_new_version_before_using_it() {
        let dir = tempfile::tempdir().unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            set_mode(&path, 0o755);
            path
        };
        assert_eq!(check_runs(&script("good", "echo 9.9.9"), "9.9.9"), Ok(()));
        let wrong = check_runs(&script("wrong", "echo 1.0.0"), "9.9.9").unwrap_err();
        assert!(wrong.contains("it says it's version 1.0.0"), "{wrong}");
        let broken = check_runs(&script("broken", "echo \"version GLIBC_2.43 not found\" >&2; exit 1"), "9.9.9").unwrap_err();
        assert!(broken.starts_with("the new version doesn't run on this system") && broken.contains("GLIBC_2.43"), "{broken}");
        assert!(check_runs(&dir.path().join("missing"), "9.9.9").is_err());
        let perm_file = dir.path().join("perm");
        fs::write(&perm_file, b"").unwrap();
        set_mode(&perm_file, 0o4755);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&perm_file).unwrap().permissions().mode() & 0o7777, 0o0755);
    }
}
