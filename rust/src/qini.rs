use std::fmt::Write;

pub fn unescape(raw: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut kept = 0;
    let mut chars = raw.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            kept = out.len();
        }
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => break,
            '\\' => match chars.next() {
                Some('a') => out.push('\u{7}'),
                Some('b') => out.push('\u{8}'),
                Some('f') => out.push('\u{c}'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('v') => out.push('\u{b}'),
                Some('0') => out.push('\0'),
                Some('x') => {
                    let mut code = 0u32;
                    while let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) {
                        code = code.saturating_mul(16).saturating_add(d);
                        chars.next();
                    }
                    out.extend(char::from_u32(code));
                }
                Some(other) => out.push(other),
                None => {}
            },
            _ => out.push(c),
        }
    }
    let end = out[kept..].trim_end().len() + kept;
    out.truncate(end);
    out
}

pub fn value(text: &str, key: &str) -> Option<String> {
    let mut general = true;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            general = line.eq_ignore_ascii_case("[General]");
        } else if general && let Some((k, v)) = line.split_once('=') && k.trim() == key {
            return Some(unescape(v));
        }
    }
    None
}

pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut hex_next = false;
    for c in value.chars() {
        if hex_next && c.is_ascii_hexdigit() {
            let _ = write!(out, "\\x{:x}", u32::from(c));
            continue;
        }
        hex_next = false;
        match c {
            '\0' => {
                out.push_str("\\0");
                hex_next = true;
            }
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{b}' => out.push_str("\\v"),
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if u32::from(c) <= 0x1f || c == '\u{7f}' => {
                let _ = write!(out, "\\x{:x}", u32::from(c));
                hex_next = true;
            }
            c => out.push(c),
        }
    }
    if value.contains([';', ',', '=']) || value.starts_with(' ') || value.ends_with(' ') { format!("\"{out}\"") } else { out }
}

fn is_general(line: &str) -> bool {
    line.trim_start_matches('\u{feff}').trim().eq_ignore_ascii_case("[General]")
}

pub fn set(text: &str, changes: &[(&str, Option<String>)]) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = lines.iter().position(|l| is_general(l));
    let start = header.map_or(0, |h| h + 1);
    let mut end = lines[start..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |i| start + i);
    for (key, new) in changes {
        let found = (start..end).find(|&i| lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == *key));
        match (found, new) {
            (Some(i), Some(v)) => lines[i] = format!("{key}={}", escape(v)),
            (Some(i), None) => {
                lines.remove(i);
                end -= 1;
            }
            (None, Some(v)) => {
                let mut at = end;
                while at > start && lines[at - 1].trim().is_empty() {
                    at -= 1;
                }
                lines.insert(at, format!("{key}={}", escape(v)));
                end += 1;
            }
            (None, None) => {}
        }
    }
    let mut out = lines.join(nl);
    if text.ends_with('\n') || text.is_empty() {
        out.push_str(nl);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_qsettings_values() {
        let text = "[General]\nConfigVersion=1.3\nname=\"Skyblock, dungeons\"\nnotes=a\\\\b \\\"quoted\\\" \\xe9t\\xe9 ; comment\nInstanceDir=D:/Games/instances\n\n[UI]\nname=other\n";
        assert_eq!(value(text, "name").as_deref(), Some("Skyblock, dungeons"));
        assert_eq!(value(text, "notes").as_deref(), Some("a\\b \"quoted\" été"));
        assert_eq!(value(text, "InstanceDir").as_deref(), Some("D:/Games/instances"));
        assert_eq!(value(text, "missing"), None);
        assert_eq!(value("name=top\n", "name").as_deref(), Some("top"));
        assert_eq!(value("name=\" spaced \" ; note\n", "name").as_deref(), Some(" spaced "));
    }

    #[test]
    fn writes_values_the_way_qsettings_reads_them() {
        for v in ["plain", "\"C:\\Program Files\\App\\app.exe\" --apply", "a;b, c=d", " padded ", "tab\there\0", "\u{1}9", "été 日本"] {
            assert_eq!(unescape(&escape(v)), v, "{v}");
        }
        assert_eq!(escape("\"C:\\x\\app.exe\" --apply"), "\\\"C:\\\\x\\\\app.exe\\\" --apply");
        assert_eq!(escape("a,b"), "\"a,b\"");
    }

    #[test]
    fn edits_only_the_general_section() {
        let text = "[General]\r\nConfigVersion=1.3\r\nOverrideCommands=false\r\nname=Skyblock\r\n\r\n[UI]\r\nmods_Page\\Columns=\"AA==\"\r\n";
        let out = set(text, &[("OverrideCommands", Some("true".into())), ("PreLaunchCommand", Some("\"C:\\a b\\x.exe\" --apply".into())), ("name", None)]);
        assert_eq!(out, "[General]\r\nConfigVersion=1.3\r\nOverrideCommands=true\r\nPreLaunchCommand=\\\"C:\\\\a b\\\\x.exe\\\" --apply\r\n\r\n[UI]\r\nmods_Page\\Columns=\"AA==\"\r\n");
        assert_eq!(value(&out, "PreLaunchCommand").as_deref(), Some("\"C:\\a b\\x.exe\" --apply"));
        assert_eq!(value(&out, "name"), None);
        assert_eq!(set("x=1\n[UI]\ny=2\n", &[("z", Some("3".into()))]), "x=1\nz=3\n[UI]\ny=2\n");
    }
}
