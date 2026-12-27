use serde_json::Value;

use crate::jsonc::compact_preview;

const ACRONYMS: &[&str] = &["ui", "hud", "esp", "gui", "api", "fps", "hp", "xp", "id", "npc", "uuid", "url", "rgb",
                            "fov", "ah", "bz", "tps", "pvp", "bin"];
const MINOR: &[&str] = &["and", "or", "of", "the", "in", "on", "to", "for", "a", "an"];
const GENERIC: &[&str] = &["enabled", "enable", "toggle", "active", "state", "on", "value"];
const CONTAINERS: &[&str] = &["position", "pos", "offset", "color", "colour", "size", "scale"];

const DEBUG_WORDS: &[&str] = &["debug", "debugs", "debugging", "debugger", "dev", "devs", "developer", "developers",
                               "devmode", "devtool", "devtools"];
const DEBUG_FILLER: &[&str] = &["mode", "modes", "enabled", "enable", "toggle", "toggled", "on", "active", "value",
                                "show", "info", "log", "logs", "logging", "logger", "message", "messages", "output",
                                "print", "verbose", "tool", "tools", "option", "options", "setting", "settings",
                                "config", "feature", "features", "only"];

fn norm_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase).filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

pub fn norm(text: &str) -> String {
    norm_chars(text).collect()
}

fn is_any(word: &str, list: &[&str]) -> bool {
    list.iter().any(|x| word.eq_ignore_ascii_case(x))
}

fn contains_ci(text: &str, part: &str) -> bool {
    text.as_bytes().windows(part.len()).any(|w| w.eq_ignore_ascii_case(part.as_bytes()))
}

pub fn split_words(segment: &str) -> impl Iterator<Item = &str> {
    let lowd = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut chars = segment.char_indices().peekable();
    let (mut prev, mut start) = (' ', None);
    std::iter::from_fn(move || {
        while let Some((i, c)) = chars.next() {
            let p = std::mem::replace(&mut prev, c);
            if c == '_' || c == '-' || c.is_whitespace() {
                if let Some(s) = start.take() {
                    return Some(&segment[s..i]);
                }
                continue;
            }
            let Some(s) = start else {
                start = Some(i);
                continue;
            };
            let next_lower = chars.peek().is_some_and(|&(_, n)| n.is_ascii_lowercase());
            if (lowd(p) && c.is_ascii_uppercase()) || (p.is_ascii_uppercase() && c.is_ascii_uppercase() && next_lower) {
                start = Some(i);
                return Some(&segment[s..i]);
            }
        }
        start.take().map(|s| &segment[s..])
    })
}

fn is_upper(s: &str) -> bool {
    let mut cased = false;
    for c in s.chars() {
        if c.is_lowercase() {
            return false;
        }
        cased |= c.is_uppercase();
    }
    cased
}

fn push_words(out: &mut String, segment: &str) {
    let start = out.len();
    for w in split_words(segment) {
        let first = out.len() == start;
        if !first {
            out.push(' ');
        }
        if let Some(a) = ACRONYMS.iter().find(|a| w.eq_ignore_ascii_case(a)) {
            out.extend(a.chars().map(|c| c.to_ascii_uppercase()));
        } else if let Some(m) = MINOR.iter().find(|m| !first && w.eq_ignore_ascii_case(m)) {
            out.push_str(m);
        } else if is_upper(w) && w.chars().nth(1).is_some() {
            out.push_str(w);
        } else {
            let mut cs = w.chars();
            out.extend(cs.next().into_iter().flat_map(char::to_uppercase));
            out.push_str(cs.as_str());
        }
    }
    if out.len() == start {
        out.push_str(segment);
    }
}

pub fn words(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() + 8);
    push_words(&mut out, segment);
    out
}

pub fn make_label<S: AsRef<str>>(given: Option<&String>, segments: &[S]) -> String {
    if let Some(l) = given {
        return l.clone();
    }
    let n = segments.len();
    let seg = |back: usize| if n >= back { segments[n - back].as_ref() } else { "" };
    let (leaf, parent) = (seg(1), seg(2));
    if !parent.is_empty() && is_any(leaf, GENERIC) {
        return words(parent);
    }
    if parent.is_empty() || norm_chars(parent).eq(norm_chars(leaf)) {
        return words(leaf);
    }
    let mut out = String::with_capacity(seg(3).len() + parent.len() + leaf.len() + 16);
    if n > 2 && is_any(parent, CONTAINERS) {
        push_words(&mut out, seg(3));
        out.push_str(" › ");
    }
    push_words(&mut out, parent);
    out.push_str(" › ");
    push_words(&mut out, leaf);
    out
}

pub fn is_debug_segment(segment: &str) -> bool {
    if !contains_ci(segment, "dev") && !contains_ci(segment, "debug") {
        return false;
    }
    let mut found = false;
    for w in split_words(segment) {
        let debug = is_any(w, DEBUG_WORDS);
        if !debug && !is_any(w, DEBUG_FILLER) {
            return false;
        }
        found |= debug;
    }
    found
}

pub fn is_debug<S: AsRef<str>>(segments: &[S]) -> bool {
    segments.iter().any(|s| is_debug_segment(s.as_ref()))
}

const PLACE_WORDS: &[&str] = &["position", "positions", "pos"];
const LAYOUT_WORDS: &[&str] = &["scale", "scaling", "anchor", "align", "alignment", "coords"];

pub fn is_layout<S: AsRef<str>>(segments: &[S], value: &Value) -> bool {
    let Some((leaf, parents)) = segments.split_last() else { return false };
    let leaf = leaf.as_ref();
    let has = |list: &[&str]| split_words(leaf).any(|w| is_any(w, list));
    let placed = || parents.iter().map(AsRef::as_ref).any(|p| contains_ci(p, "pos") && split_words(p).any(|w| is_any(w, PLACE_WORDS)));
    match value {
        _ if ["x", "y", "gridprecision"].iter().any(|t| norm_chars(leaf).eq(t.chars())) => true,
        Value::Bool(_) => placed() && has(&["center", "scale"]),
        _ if has(LAYOUT_WORDS) => true,
        Value::String(_) => placed() && has(PLACE_WORDS),
        _ => placed() && leaf.eq_ignore_ascii_case("z"),
    }
}

pub fn fmt(value: &Value, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    let text = match value {
        Value::Null => return "—".into(),
        Value::Bool(b) => return (if *b { "true" } else { "false" }).into(),
        Value::Array(_) | Value::Object(_) => compact_preview(value, limit).0,
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
    };
    if text.chars().count() <= limit {
        text
    } else {
        text.chars().take(limit - 1).chain(std::iter::once('…')).collect()
    }
}

pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn plural(n: usize, word: &str) -> String {
    format!("{} {word}{}", thousands(n), if n == 1 { "" } else { "s" })
}

pub fn ago(then: u64, now: u64) -> String {
    let secs = now.saturating_sub(then);
    let (n, unit) = match secs {
        0..60 => return "just now".into(),
        60..3600 => (secs / 60, "minute"),
        3600..86_400 => (secs / 3600, "hour"),
        86_400..172_800 => return "yesterday".into(),
        172_800..1_209_600 => (secs / 86_400, "day"),
        1_209_600..5_184_000 => (secs / 604_800, "week"),
        5_184_000..63_072_000 => (secs / 2_592_000, "month"),
        _ => (secs / 31_536_000, "year"),
    };
    format!("{} ago", plural(n as usize, unit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(words("enableTeleportOverlays"), "Enable Teleport Overlays");
        assert_eq!(words("etherwarp-overlay"), "Etherwarp Overlay");
        assert_eq!(words("DUNGEONS_MAP_DISPLAY"), "DUNGEONS MAP DISPLAY");
        assert_eq!(words("hideGuiInDebugMenu"), "Hide GUI in Debug Menu");
        assert_eq!(words("HTMLParser"), "HTML Parser");
        let seg = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(make_label(None, &seg(&["dungeonMap", "enabled"])), "Dungeon Map");
        assert_eq!(make_label(None, &seg(&["map", "position", "x"])), "Map › Position › X");
        assert_eq!(make_label(None, &seg(&["gui", "hideGuiInDebugMenu"])), "GUI › Hide GUI in Debug Menu");
        assert_eq!(make_label(Some(&"Given".to_string()), &seg(&["a", "b"])), "Given");
    }

    #[test]
    fn debug_rule() {
        for s in ["dev", "debug", "devTool", "debugMode", "DEVELOPER_MODE", "Developer Message", "debugOnlyMessages"] {
            assert!(is_debug_segment(s), "{s}");
        }
        for s in ["hideGuiInDebugMenu", "debugHud", "extraDebugInfo", "developer-capes", "Dev Size", "device", "mode"] {
            assert!(!is_debug_segment(s), "{s}");
        }
    }

    #[test]
    fn layout_rule() {
        let layout = |path: &[&str], v: Value| is_layout(&path.iter().map(|x| x.to_string()).collect::<Vec<_>>(), &v);
        assert!(layout(&["gui", "titlePosition", "x"], serde_json::json!(485)));
        assert!(layout(&["fishing", "bobberTimer", "pos", "centerX"], Value::Bool(false)));
        assert!(layout(&["mining", "corpseTracker", "position", "ignoreCustomScale"], Value::Bool(false)));
        assert!(layout(&["Kuudra Info", "settings", "Health Display", "scale"], serde_json::json!(1.0)));
        assert!(layout(&["dungeons", "dungeonMap", "mapScaling"], serde_json::json!(1.0)));
        assert!(layout(&["features", "HEALTH_BAR", "guiScale"], serde_json::json!(4.5)));
        assert!(layout(&["features", "HEALTH_BAR", "anchorPoint"], serde_json::json!("BOTTOM_MIDDLE")));
        assert!(layout(&["features", "HEALTH_BAR", "coords"], serde_json::json!([0.1, 0.2])));
        assert!(layout(&["inventory", "itemPickupLog", "alignment"], serde_json::json!("TOP")));
        assert!(layout(&["uiAndVisuals", "bars", "barPositions", "healthBarPosition"], serde_json::json!("LAYER1")));
        assert!(layout(&["uiAndVisuals", "itemPosition", "z"], serde_json::json!(0)));
        assert!(layout(&["fpsElement", "gridPrecision"], serde_json::json!(5)));
        assert!(!layout(&["uiAndVisuals", "itemPosition", "cancelEquipAnimation"], Value::Bool(false)));
        assert!(!layout(&["inventory", "helper", "harp", "guiScale"], Value::Bool(true)));
        assert!(!layout(&["Arrows Device", "settings", "Marked Position"], serde_json::json!("#55FFFF7F")));
        assert!(!layout(&["saveCursorPositionFilterMode"], serde_json::json!("ALL")));
        assert!(!layout(&["hoppityEventStats", "530", "finalLeaderboardPosition", "position"], serde_json::json!(-1)));
        assert!(!layout(&["Arrow Align", "enabled"], Value::Bool(true)));
        assert!(!layout(&["dungeons", "devices", "solveArrowAlign"], Value::Bool(true)));
    }

    #[test]
    fn counts() {
        assert_eq!(plural(1, "mod"), "1 mod");
        assert_eq!(plural(1832, "setting"), "1,832 settings");
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!([and_list(&[]), and_list(&["Odin"]), and_list(&["Odin", "SkyHanni"]), and_list(&["Odin", "SkyHanni", "Skyblocker"])],
                   ["", "Odin", "Odin and SkyHanni", "Odin, SkyHanni and Skyblocker"]);
        let now = 2_000_000_000;
        let ago = |secs: u64| ago(now - secs, now);
        assert_eq!([ago(0), ago(3599), ago(7300), ago(90_000), ago(3 * 86_400), ago(20 * 86_400), ago(90 * 86_400), ago(800 * 86_400)],
                   ["just now", "59 minutes ago", "2 hours ago", "yesterday", "3 days ago", "2 weeks ago", "3 months ago", "2 years ago"]);
    }

    #[test]
    fn previews() {
        assert_eq!(fmt(&Value::Null, 80), "—");
        assert_eq!(fmt(&serde_json::json!("x".repeat(100)), 10), format!("{}…", "x".repeat(9)));
        assert_eq!(fmt(&serde_json::json!([1, 2]), 80), "[1,2]");
        assert_eq!(fmt(&serde_json::json!("x".repeat(100)), 0), "");
        assert_eq!(fmt(&Value::Null, 0), "");
        assert_eq!(fmt(&serde_json::json!(true), 0), "");
        assert_eq!(fmt(&serde_json::json!("x"), 1), "x");
    }
}
