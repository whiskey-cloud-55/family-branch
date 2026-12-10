//! A small vCard 3.0/4.0 reader, tuned for Apple Contacts exports.
//! Turns each card into a list of (kind, label, value) fields; anything it
//! doesn't use is reported by property name so the import can say what it skipped.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// One of the kinds in `people::KINDS`, e.g. "name.given", "phone".
    pub kind: &'static str,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Default, Clone)]
pub struct Card {
    pub uid: Option<String>,
    pub full_name: Option<String>,
    pub fields: Vec<Field>,
    /// Property names not imported (e.g. "PHOTO"), one entry per occurrence.
    pub skipped: Vec<String>,
}

impl Card {
    fn first(&self, kind: &str) -> Option<&str> {
        self.fields.iter().find(|f| f.kind == kind).map(|f| f.value.as_str())
    }

    /// FN, else given + family, else nickname, else email.
    pub fn display_name(&self) -> Option<String> {
        if let Some(fn_) = self.full_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return Some(fn_.to_string());
        }
        let joined = [self.first("name.given"), self.first("name.family")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !joined.is_empty() {
            return Some(joined);
        }
        self.first("name.nickname")
            .or_else(|| self.first("email"))
            .map(str::to_string)
    }
}

/// Undo line folding: a line starting with a space or tab continues the previous one.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    lines
}

/// Split on `sep` where it isn't backslash-escaped.
fn split_unescaped(s: &str, sep: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.last_mut().unwrap().push('\\');
            out.last_mut().unwrap().push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == sep {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    if escaped {
        out.last_mut().unwrap().push('\\');
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

struct Prop {
    group: Option<String>,
    name: String,
    /// Lower-cased TYPE values and bare parameters.
    types: Vec<String>,
    params: HashMap<String, String>,
    value: String,
}

fn parse_line(line: &str) -> Option<Prop> {
    // The first ':' outside double quotes ends the name/parameters.
    let mut in_quotes = false;
    let colon = line.char_indices().find_map(|(i, c)| match c {
        '"' => {
            in_quotes = !in_quotes;
            None
        }
        ':' if !in_quotes => Some(i),
        _ => None,
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = head.split(';');
    let full_name = parts.next()?;
    let (group, name) = match full_name.rsplit_once('.') {
        Some((g, n)) => (Some(g.to_string()), n),
        None => (None, full_name),
    };
    let mut types = Vec::new();
    let mut params = HashMap::new();
    for p in parts {
        match p.split_once('=') {
            Some((k, v)) => {
                let k = k.to_ascii_uppercase();
                let v = v.trim_matches('"');
                if k == "TYPE" {
                    types.extend(v.split(',').map(|t| t.to_ascii_lowercase()));
                } else {
                    params.insert(k, v.to_string());
                }
            }
            None => types.push(p.to_ascii_lowercase()), // vCard 2.1 bare types
        }
    }
    Some(Prop {
        group,
        name: name.to_ascii_uppercase(),
        types,
        params,
        value: value.to_string(),
    })
}

/// Apple wraps standard labels as `_$!<Mother>!$_`.
fn clean_label(s: &str) -> String {
    let s = s.trim();
    s.strip_prefix("_$!<")
        .and_then(|r| r.strip_suffix(">!$_"))
        .unwrap_or(s)
        .to_string()
}

fn label_from_types(types: &[String]) -> String {
    for (t, label) in [
        ("iphone", "iPhone"),
        ("cell", "mobile"),
        ("home", "home"),
        ("work", "work"),
        ("main", "main"),
        ("fax", "fax"),
        ("other", "other"),
    ] {
        if types.iter().any(|x| x == t) {
            return label.to_string();
        }
    }
    String::new()
}

/// "1990-04-01", "19900401" -> "1990-04-01"; "--0401", "--04-01" or Apple's
/// year-omitted 1604 -> "--04-01". Anything else is kept as given.
fn normalize_date(value: &str, params: &HashMap<String, String>) -> String {
    let v = value.trim();
    let date = v.split('T').next().unwrap_or(v);
    let digits: String = date.chars().filter(|c| c.is_ascii_digit()).collect();
    let omit_year = params.get("X-APPLE-OMIT-YEAR").map(String::as_str);
    if date.starts_with("--") && digits.len() == 4 {
        return format!("--{}-{}", &digits[..2], &digits[2..]);
    }
    if digits.len() == 8 && !date.starts_with("--") {
        let (y, m, d) = (&digits[..4], &digits[4..6], &digits[6..]);
        if omit_year == Some(y) {
            return format!("--{m}-{d}");
        }
        return format!("{y}-{m}-{d}");
    }
    v.to_string()
}

fn push(card: &mut Card, kind: &'static str, label: impl Into<String>, value: String) {
    let value = value.trim().to_string();
    if !value.is_empty() {
        card.fields.push(Field {
            kind,
            label: label.into(),
            value,
        });
    }
}

fn build_card(props: Vec<Prop>) -> Card {
    let mut card = Card::default();
    // Apple puts custom labels on a separate grouped line: itemN.X-ABLabel:...
    let group_labels: HashMap<String, String> = props
        .iter()
        .filter(|p| p.name == "X-ABLABEL")
        .filter_map(|p| Some((p.group.clone()?, clean_label(&unescape(&p.value)))))
        .collect();

    for p in props {
        if p
            .params
            .get("ENCODING")
            .is_some_and(|e| e.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
        {
            card.skipped.push(format!("{} (quoted-printable)", p.name));
            continue;
        }
        let label = p
            .group
            .as_ref()
            .and_then(|g| group_labels.get(g).cloned())
            .unwrap_or_else(|| label_from_types(&p.types));
        match p.name.as_str() {
            "BEGIN" | "END" | "VERSION" | "PRODID" | "X-ABLABEL" | "REV" => {}
            "UID" => card.uid = Some(unescape(&p.value).trim().to_string()).filter(|u| !u.is_empty()),
            "FN" => card.full_name = Some(unescape(&p.value)),
            "N" => {
                let parts: Vec<String> = split_unescaped(&p.value, ';').iter().map(|s| unescape(s)).collect();
                for (i, kind) in ["name.family", "name.given", "name.middle", "name.prefix", "name.suffix"]
                    .into_iter()
                    .enumerate()
                {
                    if let Some(v) = parts.get(i) {
                        push(&mut card, kind, "", v.clone());
                    }
                }
            }
            "NICKNAME" => push(&mut card, "name.nickname", "", unescape(&p.value)),
            "BDAY" => push(&mut card, "birthday", "", normalize_date(&p.value, &p.params)),
            "TEL" => push(&mut card, "phone", label, unescape(&p.value)),
            "EMAIL" => push(&mut card, "email", label, unescape(&p.value)),
            "URL" => push(&mut card, "url", label, unescape(&p.value)),
            "TITLE" => push(&mut card, "title", "", unescape(&p.value)),
            "NOTE" => push(&mut card, "note", "", unescape(&p.value)),
            "ORG" => {
                let org = split_unescaped(&p.value, ';')
                    .iter()
                    .map(|s| unescape(s).trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                push(&mut card, "org", "", org);
            }
            "ADR" => {
                // PO box; extended; street; city; region; postal code; country
                let adr = split_unescaped(&p.value, ';')
                    .iter()
                    .map(|s| unescape(s).replace('\n', ", ").trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                push(&mut card, "address", label, adr);
            }
            "X-ABRELATEDNAMES" | "RELATED" => push(&mut card, "related", label, unescape(&p.value)),
            other => card.skipped.push(other.to_string()),
        }
    }
    card
}

/// Parse every card in a .vcf file.
pub fn parse(text: &str) -> Vec<Card> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut cards = Vec::new();
    let mut current: Option<Vec<Prop>> = None;
    for line in unfold(text) {
        let Some(prop) = parse_line(&line) else { continue };
        match (prop.name.as_str(), prop.value.trim().to_ascii_uppercase().as_str()) {
            ("BEGIN", "VCARD") => current = Some(Vec::new()),
            ("END", "VCARD") => {
                if let Some(props) = current.take() {
                    cards.push(build_card(props));
                }
            }
            _ => {
                if let Some(props) = current.as_mut() {
                    props.push(prop);
                }
            }
        }
    }
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up contacts shaped like an Apple Contacts export (CRLF, folded photo,
    // grouped labels, related names). No real person's details.
    const SAMPLE: &str = "BEGIN:VCARD\r\n\
VERSION:3.0\r\n\
PRODID:-//Apple Inc.//macOS 27.2.1//EN\r\n\
N:Example;Avery;Jo;;\r\n\
FN:Avery Example\r\n\
NICKNAME:Ave\r\n\
EMAIL;type=INTERNET;type=pref:avery@example.com\r\n\
TEL;type=IPHONE;type=CELL;type=VOICE;type=pref:+1 (555) 010-0001\r\n\
item1.TEL:+1 555 010 0002\r\n\
item1.X-ABLabel:Grandma's\r\n\
item2.ADR;type=HOME;type=pref:;;12 Sample Street\\nUnit 3;Springfield;MO;63000;USA\r\n\
item3.X-ABRELATEDNAMES;type=pref:Morgan Example\r\n\
item3.X-ABLabel:_$!<Mother>!$_\r\n\
ORG:Example Co\\, Ltd;Research\r\n\
NOTE:Likes trains\\, and maps\r\n\
BDAY:2019-04-01\r\n\
PHOTO;ENCODING=b;type=JPEG:/9j/4AAQSkZJRgABAQAAAQABAAD\r\n\
\x20/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4n\r\n\
\x20ICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2Q==\r\n\
X-SOCIALPROFILE;type=twitter:https://example.com/avery\r\n\
END:VCARD\r\n\
BEGIN:VCARD\r\n\
VERSION:3.0\r\n\
N:Sample;Blake;;;\r\n\
UID:abc-123\r\n\
BDAY;X-APPLE-OMIT-YEAR=1604:1604-12-25\r\n\
END:VCARD\r\n";

    fn get<'a>(c: &'a Card, kind: &str) -> Vec<(&'a str, &'a str)> {
        c.fields
            .iter()
            .filter(|f| f.kind == kind)
            .map(|f| (f.label.as_str(), f.value.as_str()))
            .collect()
    }

    #[test]
    fn parses_an_apple_style_card() {
        let cards = parse(SAMPLE);
        assert_eq!(cards.len(), 2);
        let a = &cards[0];
        assert_eq!(a.display_name().as_deref(), Some("Avery Example"));
        assert_eq!(a.uid, None);
        assert_eq!(get(a, "name.family"), [("", "Example")]);
        assert_eq!(get(a, "name.given"), [("", "Avery")]);
        assert_eq!(get(a, "name.middle"), [("", "Jo")]);
        assert_eq!(get(a, "name.nickname"), [("", "Ave")]);
        assert_eq!(get(a, "email"), [("", "avery@example.com")]);
        assert_eq!(get(a, "phone"), [("iPhone", "+1 (555) 010-0001"), ("Grandma's", "+1 555 010 0002")]);
        assert_eq!(get(a, "address"), [("home", "12 Sample Street, Unit 3, Springfield, MO, 63000, USA")]);
        assert_eq!(get(a, "related"), [("Mother", "Morgan Example")]);
        assert_eq!(get(a, "org"), [("", "Example Co, Ltd, Research")]);
        assert_eq!(get(a, "note"), [("", "Likes trains, and maps")]);
        assert_eq!(get(a, "birthday"), [("", "2019-04-01")]);
        assert_eq!(a.skipped, ["PHOTO", "X-SOCIALPROFILE"]);
    }

    #[test]
    fn second_card_uses_name_parts_uid_and_no_year_birthday() {
        let b = &parse(SAMPLE)[1];
        assert_eq!(b.display_name().as_deref(), Some("Blake Sample"));
        assert_eq!(b.uid.as_deref(), Some("abc-123"));
        assert_eq!(get(b, "birthday"), [("", "--12-25")]);
    }

    #[test]
    fn dates_normalize() {
        let none = HashMap::new();
        assert_eq!(normalize_date("19900401", &none), "1990-04-01");
        assert_eq!(normalize_date("--0401", &none), "--04-01");
        assert_eq!(normalize_date("--04-01", &none), "--04-01");
        assert_eq!(normalize_date("1990-04-01T00:00:00Z", &none), "1990-04-01");
        assert_eq!(normalize_date("someday", &none), "someday");
    }

    #[test]
    fn junk_and_lf_only_input_dont_panic() {
        assert!(parse("").is_empty());
        assert!(parse("not a vcard\n:::\n").is_empty());
        let c = parse("BEGIN:VCARD\nFN:Lf Only\nEND:VCARD\n");
        assert_eq!(c[0].display_name().as_deref(), Some("Lf Only"));
        // A folded line continues the previous one (one leading space removed).
        let c = parse("BEGIN:VCARD\r\nFN:Long\r\n  Name\r\nEND:VCARD\r\n");
        assert_eq!(c[0].display_name().as_deref(), Some("Long Name"));
    }
}
