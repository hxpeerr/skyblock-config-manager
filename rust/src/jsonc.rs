use std::io::{self, Write};

use serde::Serialize;
use serde_json::Value;

pub fn parse_jsonc(text: &str) -> Result<(Value, bool), String> {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Ok((v, false));
    }
    let (clean, found) = strip_comments(text);
    let clean = strip_trailing_commas(&quote_bare_keys(&clean));
    serde_json::from_str::<Value>(&clean).map(|v| (v, found)).map_err(|e| e.to_string())
}

fn quote_bare_keys(text: &str) -> String {
    let b = text.as_bytes();
    let starts = |c: u8| c.is_ascii_alphabetic() || c == b'_' || c == b'$';
    let continues = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    let mut out = String::with_capacity(text.len() + 64);
    let (mut i, mut last, mut prev) = (0, 0, 0u8);
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            i += string_len(b, i).unwrap_or(1);
            prev = b'"';
            continue;
        }
        if starts(c) && matches!(prev, b'{' | b',') {
            let mut end = i;
            while end < b.len() && continues(b[end]) {
                end += 1;
            }
            let mut k = end;
            while k < b.len() && b[k].is_ascii_whitespace() {
                k += 1;
            }
            if b.get(k) == Some(&b':') {
                out.push_str(&text[last..i]);
                out.push('"');
                out.push_str(&text[i..end]);
                out.push('"');
                last = end;
            }
            prev = b[end - 1];
            i = end;
            continue;
        }
        if !c.is_ascii_whitespace() {
            prev = c;
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    out
}

fn string_len(b: &[u8], start: usize) -> Option<usize> {
    let mut j = start + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1 - start),
            _ => j += 1,
        }
    }
    None
}

fn strip_comments(text: &str) -> (String, bool) {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut last, mut found) = (0, 0, false);
    let blank = |out: &mut String, s: &str| out.extend(s.chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
    while i < b.len() {
        match b[i] {
            b'"' => match string_len(b, i) {
                Some(n) => i += n,
                None => i += 1,
            },
            b'/' if b.get(i + 1) == Some(&b'/') => {
                let end = text[i..].find('\n').map_or(b.len(), |n| i + n);
                out.push_str(&text[last..i]);
                blank(&mut out, &text[i..end]);
                found = true;
                i = end;
                last = end;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => match text[i + 2..].find("*/") {
                Some(n) => {
                    let end = i + 2 + n + 2;
                    out.push_str(&text[last..i]);
                    blank(&mut out, &text[i..end]);
                    found = true;
                    i = end;
                    last = end;
                }
                None => i += 1,
            },
            _ => i += 1,
        }
    }
    out.push_str(&text[last..]);
    (out, found)
}

fn strip_trailing_commas(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut last) = (0, 0);
    while i < b.len() {
        match b[i] {
            b'"' => match string_len(b, i) {
                Some(n) => i += n,
                None => i += 1,
            },
            b',' => {
                let rest = &text[i + 1..];
                let after = rest.trim_start_matches(char::is_whitespace);
                if after.starts_with('}') || after.starts_with(']') {
                    out.push_str(&text[last..i]);
                    out.push(' ');
                    i += 1;
                    last = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&text[last..]);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Indent {
    OneLine,
    Spaces(usize),
    Tab,
}

pub fn detect_indent(text: &str) -> Indent {
    let (clean, _) = strip_comments(text);
    let body = clean.trim();
    if !body.contains('\n') {
        return Indent::OneLine;
    }
    if !body.starts_with(['{', '[']) {
        return Indent::Spaces(2);
    }
    for line in body.lines().skip(1) {
        let content = line.trim_start_matches([' ', '\t']);
        if content.trim().is_empty() || content.starts_with(['}', ']']) {
            continue;
        }
        let ws = &line[..line.len() - content.len()];
        if ws.is_empty() {
            continue;
        }
        return if ws.contains('\t') { Indent::Tab } else { Indent::Spaces(ws.len()) };
    }
    Indent::Spaces(2)
}

pub fn to_json_text(v: &Value, indent: &Indent) -> String {
    let bytes = match indent {
        Indent::OneLine => serde_json::to_vec(v).expect("JSON values always serialize"),
        Indent::Tab => pretty(v, b"\t"),
        Indent::Spaces(n) => pretty(v, " ".repeat(*n).as_bytes()),
    };
    String::from_utf8(bytes).expect("serde_json writes UTF-8")
}

fn pretty(v: &Value, indent: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(indent));
    v.serialize(&mut ser).expect("JSON values always serialize");
    buf
}

pub fn compact_preview(v: &Value, limit: usize) -> (String, bool) {
    struct Capped {
        buf: Vec<u8>,
        cap: usize,
    }
    impl Write for Capped {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let room = self.cap.saturating_sub(self.buf.len());
            self.buf.extend_from_slice(&data[..data.len().min(room)]);
            if data.len() > room { Err(io::Error::other("full")) } else { Ok(data.len()) }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut w = Capped { buf: Vec::new(), cap: (limit + 1) * 4 };
    let cut = serde_json::to_writer(&mut w, v).is_err();
    let text = String::from_utf8_lossy(&w.buf).into_owned();
    (text, cut)
}

pub fn py_float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x.is_sign_negative() { "-inf".into() } else { "inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    let sci = format!("{x:e}");
    let (mant, exp) = sci.split_once('e').expect("{:e} always has an exponent");
    let exp: i32 = exp.parse().expect("exponent is a number");
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let decpt = exp + 1;
    let body = if decpt <= -4 || decpt > 16 {
        let mut m = digits[..1].to_string();
        if digits.len() > 1 {
            m.push('.');
            m.push_str(&digits[1..]);
        }
        let e = decpt - 1;
        format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
    } else if decpt <= 0 {
        format!("0.{}{digits}", "0".repeat((-decpt) as usize))
    } else if decpt as usize >= digits.len() {
        format!("{digits}{}.0", "0".repeat(decpt as usize - digits.len()))
    } else {
        format!("{}.{}", &digits[..decpt as usize], &digits[decpt as usize..])
    };
    if neg { format!("-{body}") } else { body }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_trailing_commas() {
        let (v, c) = parse_jsonc("{\n // a\n \"u\": \"https://x\", /* b */ \"l\": [1, 2,],\n}").unwrap();
        assert!(c);
        assert_eq!(v["u"], "https://x");
        assert_eq!(v["l"].as_array().unwrap().len(), 2);
        let (_, c) = parse_jsonc("{\"a\": 1}").unwrap();
        assert!(!c);
        let (v, c) = parse_jsonc("{\"a\": [1,],}").unwrap();
        assert!(!c);
        assert_eq!(v["a"][0], 1);
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }

        fn odd_text(&mut self, most: usize) -> String {
            const ODD: &[&str] = &["\"", "\\", "/", "*", "//", "/*", "*/", ",", ":", "{", "}", "[", "]", " ", "\n", "\t", "a", "_k", "$", "1", "-", ".", "e",
                                   "true", "null", "\u{e9}", "\u{65e5}\u{672c}", "\u{feff}", "'"];
            (0..self.below(most + 1)).map(|_| ODD[self.below(ODD.len())]).collect()
        }

        fn value(&mut self, depth: usize) -> Value {
            match self.below(if depth == 0 { 5 } else { 7 }) {
                0 => Value::Null,
                1 => Value::Bool(self.below(2) == 0),
                2 => Value::from(self.below(200_000) as i64 - 100_000),
                3 => serde_json::json!(self.below(1000) as f64 / 8.0),
                4 => Value::String(self.odd_text(5)),
                5 => Value::Array((0..self.below(4)).map(|_| self.value(depth - 1)).collect()),
                _ => Value::Object((0..self.below(4)).map(|_| (self.odd_text(3), self.value(depth - 1))).collect()),
            }
        }
    }

    #[test]
    fn odd_text_never_crashes_the_parser() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut parsed = 0;
        for _ in 0..40_000 {
            let text = rng.odd_text(40);
            parsed += usize::from(parse_jsonc(&text).is_ok());
            detect_indent(&text);
        }
        assert!(parsed > 100, "{parsed}");
    }

    #[test]
    fn plain_json_loads_unchanged_with_or_without_comments() {
        let mut rng = Rng(0x2545_F491_4F6C_DD1D);
        let bare = |line: &str| -> Option<String> {
            let body = line.trim_start();
            let (key, rest) = body.strip_prefix('"')?.split_once("\": ")?;
            let named = key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$') && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
            named.then(|| format!("{}{key}: {rest}", &line[..line.len() - body.len()]))
        };
        for round in 0..4_000 {
            let v = rng.value(3);
            let pretty = serde_json::to_string_pretty(&v).unwrap();
            assert_eq!(parse_jsonc(&serde_json::to_string(&v).unwrap()), Ok((v.clone(), false)), "round {round}");
            assert_eq!(parse_jsonc(&pretty), Ok((v.clone(), false)), "round {round}");

            let lines: Vec<&str> = pretty.lines().collect();
            let mut odd = String::from("// made by a mod, \"don't\" edit {a: 1,}\n");
            for (i, line) in lines.iter().enumerate() {
                let closes_next = lines.get(i + 1).is_some_and(|l| l.trim_start().starts_with(['}', ']']));
                let mut line = if rng.below(2) == 0 { bare(line).unwrap_or(line.to_string()) } else { line.to_string() };
                if closes_next && rng.below(2) == 0 {
                    line.push(',');
                }
                if rng.below(4) == 0 {
                    line.insert_str(line.len() - line.trim_start().len(), "/* a, b: [1,] \" */ ");
                }
                if rng.below(3) == 0 {
                    line.push_str(" // \"x\", {y: 1,} /* ");
                }
                odd.push_str(&line);
                odd.push('\n');
            }
            assert_eq!(parse_jsonc(&odd), Ok((v, true)), "round {round}:\n{odd}");
        }
    }

    #[test]
    fn json5_bare_keys() {
        let text = "{\n\tmodEnabled: true,\n\trouteType: \"ROUTE_FOW\",\n\t$x_1: [1, true, null, false],\n\tdisabledRooms: [],\n\
                    \tnested: {inner: \"a: b, c: d\", \"q\": 1, deeper : {k: {}}},\n\ttrue: \"key named true\",\n}";
        let (v, c) = parse_jsonc(text).unwrap();
        assert!(!c);
        assert_eq!(v["modEnabled"], true);
        assert_eq!(v["routeType"], "ROUTE_FOW");
        assert_eq!(v["$x_1"], serde_json::json!([1, true, null, false]));
        assert_eq!(v["nested"]["inner"], "a: b, c: d");
        assert_eq!(v["nested"]["q"], 1);
        assert!(v["nested"]["deeper"]["k"].is_object());
        assert_eq!(v["true"], "key named true");
        let (v, c) = parse_jsonc("{\n  // note {a: 1}\n  s: \"{x: 1}\", /* b: 2 */ t: false\n}").unwrap();
        assert!(c);
        assert_eq!(v, serde_json::json!({"s": "{x: 1}", "t": false}));
        assert!(parse_jsonc("{\n  modEnabled true\n}").is_err());
    }

    #[test]
    fn indents() {
        assert_eq!(detect_indent("{\"a\": 1}"), Indent::OneLine);
        assert_eq!(detect_indent("{\n    \"a\": 1\n}"), Indent::Spaces(4));
        assert_eq!(detect_indent("{\n\t\"a\": 1\n}"), Indent::Tab);
        assert_eq!(detect_indent("{ /* x */\n  \"a\": 1\n}"), Indent::Spaces(2));
        assert_eq!(detect_indent("{\n\n  \"a\": 1\n}"), Indent::Spaces(2));
        assert_eq!(detect_indent("{\r\n   \"a\": 1\r\n}"), Indent::Spaces(3));
        assert_eq!(detect_indent("{ // my settings\n    \"a\": 1\n}"), Indent::Spaces(4));
        assert_eq!(detect_indent("{\n\n    \"a\": 1\n}"), Indent::Spaces(4));
        assert_eq!(detect_indent("{ /* one\n two */\n    \"a\": 1\n}"), Indent::Spaces(4));
        assert_eq!(detect_indent("// header\n{\n\t\"a\": 1\n}"), Indent::Tab);
        assert_eq!(detect_indent("{\n// note\n    \"a\": \"//x\"\n}"), Indent::Spaces(4));
        assert_eq!(detect_indent("{\"u\": \"https://x\"} // done\n"), Indent::OneLine);
        assert_eq!(detect_indent("{\n}"), Indent::Spaces(2));
    }

    #[test]
    fn python_float_text() {
        for (x, want) in [(1.0, "1.0"), (0.1, "0.1"), (1e-5, "1e-05"), (1e20, "1e+20"), (1.5e20, "1.5e+20"),
                          (1e16, "1e+16"), (1e15, "1000000000000000.0"), (0.0001, "0.0001"), (-2.5, "-2.5"),
                          (123.456, "123.456"), (1.2345678901234568e17, "1.2345678901234568e+17"), (-0.0, "-0.0"),
                          (f64::NAN, "nan"), (f64::INFINITY, "inf"), (f64::NEG_INFINITY, "-inf")] {
            assert_eq!(py_float_repr(x), want);
        }
    }

    #[test]
    fn a_trailing_comma_leaves_a_space_behind() {
        assert_eq!(strip_trailing_commas("[1,]"), "[1 ]");
        assert_eq!(strip_trailing_commas("{\"a\": true,}"), "{\"a\": true }");
        assert_eq!(strip_trailing_commas("[1, 2]"), "[1, 2]");
        assert_eq!(parse_jsonc("[true,]").unwrap().0, serde_json::json!([true]));
        assert_eq!(parse_jsonc("{\"a\": null,}").unwrap().0, serde_json::json!({"a": null}));
    }

    #[test]
    fn keeps_numbers_keys_and_text_as_they_were_read() {
        let text = r#"{"z": 1.0, "a": 1E5, "g": 1.0E-4, "m": -0, "big": 12345678901234567890, "f": 0.30000000000000004, "s": 1.5e-7, "e": "\u0026a \u003d \u4e2d \"q\" \\", "z2": [], "o": {}}"#;
        let (v, comments) = parse_jsonc(text).unwrap();
        assert!(!comments);
        let out = to_json_text(&v, &Indent::OneLine);
        assert_eq!(out, r#"{"z":1.0,"a":1e+5,"g":1.0e-4,"m":-0,"big":12345678901234567890,"f":0.30000000000000004,"s":1.5e-7,"e":"&a = 中 \"q\" \\","z2":[],"o":{}}"#);
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), v);
        let (dup, _) = parse_jsonc(r#"{"a": 1, "b": 2, "a": 3}"#).unwrap();
        assert_eq!(to_json_text(&dup, &Indent::OneLine), r#"{"a":3,"b":2}"#);
    }

    #[test]
    fn writes_like_python() {
        let v: Value = serde_json::from_str(r#"{"a": [1, {"b": true}], "c": {}, "d": [], "e": "é\n"}"#).unwrap();
        assert_eq!(to_json_text(&v, &Indent::OneLine), r#"{"a":[1,{"b":true}],"c":{},"d":[],"e":"é\n"}"#);
        assert_eq!(to_json_text(&v, &Indent::Spaces(2)),
                   "{\n  \"a\": [\n    1,\n    {\n      \"b\": true\n    }\n  ],\n  \"c\": {},\n  \"d\": [],\n  \"e\": \"é\\n\"\n}");
    }
}
