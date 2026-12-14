use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;

const FORMAT: u64 = 1;
static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/descriptions.deflate"));

#[derive(Debug, Default, PartialEq, Deserialize)]
pub struct Descriptions {
    #[serde(default)]
    format: u64,
    #[serde(default)]
    pub updated: String,
    #[serde(default)]
    mods: HashMap<Box<str>, HashMap<Box<str>, Box<str>>>,
}

impl Descriptions {
    pub fn parse(text: &str) -> Result<Descriptions, String> {
        let found: Descriptions = serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).map_err(|e| e.to_string())?;
        if found.format > FORMAT {
            return Err(format!("it's format {}, which needs a newer version of the app", found.format));
        }
        Ok(found)
    }

    pub fn builtin() -> Descriptions {
        let mut text = String::new();
        flate2::read::DeflateDecoder::new(PACKED).read_to_string(&mut text).expect("the built-in descriptions unpack");
        Descriptions::parse(&text).expect("the built-in descriptions.json is valid")
    }

    pub fn get(&self, mod_name: &str, key: &str) -> Option<&str> {
        let texts = self.mods.get(mod_name)?;
        let mut rest = key;
        loop {
            if let Some(text) = texts.get(rest) {
                return Some(text);
            }
            match rest.split_once('.') {
                Some((_, tail)) if tail.contains('.') => rest = tail,
                _ => return None,
            }
        }
    }

    pub fn len(&self) -> usize {
        self.mods.values().map(HashMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.mods.values().all(HashMap::is_empty)
    }
}

pub fn read(path: &Path) -> Result<Descriptions, String> {
    Descriptions::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

pub fn choose(cache: Option<&Path>) -> Descriptions {
    let builtin = Descriptions::builtin();
    match cache.map(read) {
        Some(Ok(found)) if found.updated >= builtin.updated => found,
        _ => builtin,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_description_by_key_or_by_how_the_key_ends() {
        let d = Descriptions::parse(
            r#"{"format": 1, "updated": "2026-12-14", "mods": {"Odin": {"Spirit Bear.enabled": "Shows the bear.", "Map.enabled": "Map."},
                "SkyHanni": {"enabled": "Turns everything on."}}}"#,
        )
        .unwrap();
        assert_eq!(d.get("Odin", "Spirit Bear.enabled"), Some("Shows the bear."));
        assert_eq!(d.get("Odin", "Spirit Bear.settings.Spirit Bear.enabled"), Some("Shows the bear."));
        assert_eq!(d.get("Odin", "Other.enabled"), None);
        assert_eq!(d.get("SkyHanni", "enabled"), Some("Turns everything on."));
        assert_eq!(d.get("SkyHanni", "dungeon.enabled"), None);
        assert_eq!(d.get("Feesh", "enabled"), None);
        assert_eq!(d.len(), 3);
        assert!(Descriptions::parse(r#"{"format": 2, "updated": "2026-12-14", "mods": {}}"#).is_err());
        assert!(Descriptions::parse("\u{feff}{\"format\": 1}").unwrap().is_empty());
    }

    #[test]
    fn prefers_a_downloaded_copy_only_when_it_is_as_new() {
        let builtin = Descriptions::builtin();
        assert!(!builtin.is_empty());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("descriptions.json");
        assert_eq!(choose(Some(&path)), builtin);
        std::fs::write(&path, r#"{"format": 1, "updated": "2000-01-01", "mods": {"Odin": {"a.b": "c"}}}"#).unwrap();
        assert_eq!(choose(Some(&path)), builtin);
        std::fs::write(&path, r#"{"format": 1, "updated": "9999-01-01", "mods": {"Odin": {"a.b": "c"}}}"#).unwrap();
        assert_eq!(choose(Some(&path)).get("Odin", "a.b"), Some("c"));
        std::fs::write(&path, "{").unwrap();
        assert_eq!(choose(Some(&path)), builtin);
    }
}
