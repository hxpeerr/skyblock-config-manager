use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use scm::features::FeatureSet;
use scm::workspace::Workspace;
use serde_json::Value;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let kind = e.file_type().unwrap();
        let dest = to.join(e.file_name());
        if kind.is_dir() {
            copy_dir(&e.path(), &dest);
        } else if kind.is_file() {
            std::fs::copy(e.path(), &dest).unwrap();
        }
    }
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "string",
        Value::Array(_) => "list",
        Value::Object(_) => "object",
    }
}

fn values(ws: &Workspace) -> HashMap<(String, String), Value> {
    (0..ws.settings.len()).map(|u| ((ws.mod_name(u).to_string(), ws.settings[u].key.to_string()), ws.settings[u].value.clone())).collect()
}

#[test]
#[ignore]
fn resolving_and_saving_real_instances_sticks() {
    let list: Vec<PathBuf> = std::env::var_os("SCM_TEST_INSTANCES").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    assert!(!list.is_empty(), "set SCM_TEST_INSTANCES to one or more config folders, separated like PATH");
    let set = Arc::new(FeatureSet::builtin());
    for original in list {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("minecraft").join("config");
        copy_dir(&original, &config);
        if let Some(mods) = original.parent().map(|p| p.join("mods")).filter(|m| m.is_dir()) {
            copy_dir(&mods, &dir.path().join("minecraft").join("mods"));
        }
        for version in &set.game_versions {
            let at = format!("{} for {version}", original.display());
            let open = || {
                let mut ws = Workspace::new(Arc::clone(&set), HashMap::new(), HashMap::new(), version);
                ws.load(&config).unwrap();
                ws
            };
            let mut ws = open();
            let before = values(&ws);
            let bytes: HashMap<PathBuf, Vec<u8>> = ws.files.iter().map(|f| (f.path.clone(), std::fs::read(&f.path).unwrap())).collect();
            let done = ws.resolve(None, None);
            let changed: HashSet<(String, String)> = done.iter().map(|(u, _, _)| (ws.mod_name(*u).to_string(), ws.settings[*u].key.to_string())).collect();
            assert!(done.iter().all(|(u, _, _)| !ws.settings[*u].locked), "{at}: a debug setting was changed");
            let (saved, errors) = ws.save();
            assert!(errors.is_empty(), "{at}: {errors:?}");
            for f in ws.files.iter().filter(|f| f.backup.is_some()) {
                let backup = std::fs::read(f.backup.as_ref().unwrap()).unwrap();
                assert!(backup == bytes[&f.path], "{at}: the backup of {} isn't the original", f.path.display());
                let text = std::fs::read_to_string(&f.path).unwrap();
                assert!(serde_json::from_str::<Value>(&text).is_ok(), "{at}: {} isn't plain JSON after saving", f.path.display());
            }
            let mut again = open();
            let c = again.conflicts();
            assert_eq!((c.shared, c.unique), (0, 0), "{at}: conflicts are left after saving {saved:?}");
            assert!(again.resolve(None, None).is_empty(), "{at}");
            let after = values(&again);
            assert_eq!(after.len(), before.len(), "{at}: the number of settings changed");
            for (key, old) in &before {
                let new = after.get(key).unwrap_or_else(|| panic!("{at}: {key:?} is gone"));
                assert_eq!(kind(new), kind(old), "{at}: {key:?} changed type");
                assert!(changed.contains(key) || new == old, "{at}: {key:?} changed without being resolved");
            }
            let (saved, errors) = again.save();
            assert!(saved.is_empty() && errors.is_empty(), "{at}: saving with nothing changed wrote {saved:?} {errors:?}");
        }
    }
}
