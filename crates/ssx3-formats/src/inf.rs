//! EA's `.inf` configuration files (`DATA/CONFIG/*.INF`: `MUSIC.INF`,
//! `PLAYLIST.INF`, `MIX.INF`, `BANKS.INF`, `CROWD.INF`, `SPEECH.INF`). Spec:
//! `docs/formats/inf.md`.
//!
//! Plain text read by the game's one `.inf` reader (`0x2A7520`–`0x2A7E00`):
//! `[Section]` headers, then `KEY = value` lines, `#` comments. A value is a
//! quoted string or a number; a line without `=` is a switch. Keys compare
//! without case (`0x41A678`), and a key may repeat (`CATEGORY`, `SONG`).

/// One `[Section]` and its lines in file order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Section {
    pub name: String,
    /// `(key, value)`, the value without its quotes (empty for a switch).
    pub entries: Vec<(String, String)>,
}

impl Section {
    /// The first value under `key` (any case).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }

    /// Every value under `key`, in order.
    pub fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.entries.iter().filter(move |(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }

    /// A value read as an integer (leading digits, as `atoi`; 0 if none).
    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key).map(atoi)
    }

    /// A value read as a float (`atof`'s leading number; 0 if none).
    pub fn float(&self, key: &str) -> Option<f32> {
        self.get(key).map(atof)
    }
}

/// The leading integer of `s`, as C's `atoi` reads it.
pub fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (neg, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, d| (n * 10 + i64::from(d - b'0')).min(i64::from(u32::MAX)));
    (if neg { -n } else { n }) as i32
}

/// The leading number of `s`, as C's `atof` reads it.
pub fn atof(s: &str) -> f32 {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .take_while(|&(i, c)| c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+')))
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    s[..end].parse().unwrap_or(0.0)
}

/// Every section of a file, in order. Lines before the first header are
/// dropped.
pub fn parse(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest.split(']').next().unwrap_or(rest).trim();
            sections.push(Section { name: name.to_string(), entries: Vec::new() });
            continue;
        }
        let Some(section) = sections.last_mut() else { continue };
        let (key, value) = match line.split_once('=') {
            Some((k, v)) => (k.trim(), value_of(v.trim())),
            None => (line.split('#').next().unwrap_or(line).trim(), String::new()),
        };
        section.entries.push((key.to_string(), value));
    }
    sections
}

/// A value: what lies between the quotes, or the text up to a comment.
fn value_of(v: &str) -> String {
    if let Some(rest) = v.strip_prefix('"') {
        rest.split('"').next().unwrap_or(rest).to_string()
    } else {
        v.split('#').next().unwrap_or(v).trim().to_string()
    }
}

/// The section named `name` (exact, as the reader's section search).
pub fn section<'a>(sections: &'a [Section], name: &str) -> Option<&'a Section> {
    sections.iter().find(|s| s.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_keys_and_values() {
        let text = "# c\n[GLOBAL]\n    BASEPATH = \"|data\\audio\\\"\n\n[Deep]  \n  ADDTOFE = 1\n  TITLE = \"Deep End\"  # x\n  CATEGORY = 1\n  category = 2\n  BPM = 92.5\n  Quarter\n";
        let s = parse(text);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].get("basepath"), Some("|data\\audio\\"));
        let d = section(&s, "Deep").unwrap();
        assert_eq!((d.int("ADDTOFE"), d.get("TITLE"), d.float("BPM")), (Some(1), Some("Deep End"), Some(92.5)));
        assert_eq!(d.all("CATEGORY").collect::<Vec<_>>(), ["1", "2"]);
        assert_eq!(d.get("Quarter"), Some(""));
        assert_eq!((atoi("-12x"), atoi("x"), atof("3.5e")), (-12, 0, 3.5));
    }
}
