//! A birthday calendar (iCalendar, RFC 5545) that calendar apps can subscribe to:
//! one yearly all-day event per living person with a birthday, named from the
//! point of view of the person the link was made for ("Avery's birthday (your
//! niece or nephew)"). Birthdays marked
//! private are left out: a subscription hands the data to whoever hosts the
//! calendar (iCloud, Google), which counts as sharing.

use crate::people::PersonView;
use crate::tree;

/// One birthday that goes in the feed.
#[derive(Debug, Clone, PartialEq)]
pub struct Birthday {
    pub person_id: String,
    pub name: String,
    pub month: u32,
    pub day: u32,
    /// Birth year, if known.
    pub year: Option<i64>,
    /// How they relate to the calendar's person ("Child", "You"); None if not connected.
    pub relation: Option<String>,
}

/// Birthdays to publish: living people (no date of death), birthday not private,
/// a readable month and day.
/// `relations`: person id to relationship, from the calendar's person's side.
pub fn birthdays(people: &[PersonView], relations: &std::collections::HashMap<String, String>) -> Vec<Birthday> {
    let mut out: Vec<Birthday> = people
        .iter()
        .filter(|p| !p.fields.iter().any(|f| f.kind == "death" && !f.value.trim().is_empty()))
        .filter_map(|p| {
            let f = p.fields.iter().find(|f| f.kind == "birthday" && !f.is_private())?;
            let (month, day) = tree::month_day(&f.value)?;
            if day > crate::store::days_in_month(2000, month) {
                return None;
            }
            Some(Birthday {
                person_id: p.id.clone(),
                name: p.display_name.clone(),
                month,
                day,
                year: tree::year(&f.value).and_then(|y| y.parse().ok()),
                relation: relations.get(&p.id).cloned(),
            })
        })
        .collect();
    out.sort_by(|a, b| (a.month, a.day, &a.name).cmp(&(b.month, b.day, &b.name)));
    out
}

/// Escape text for an iCalendar value.
fn text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Fold a content line at 75 octets (never inside a UTF-8 character) and end it with CRLF.
fn line(out: &mut String, l: &str) {
    let mut width = 0;
    for c in l.chars() {
        let n = c.len_utf8();
        if width + n > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += n;
    }
    out.push_str("\r\n");
}

/// The whole calendar. `stamp` is the DTSTAMP, e.g. `20261211T120000Z`.
pub fn ics(calendar_name: &str, birthdays: &[Birthday], stamp: &str) -> String {
    let mut out = String::new();
    for l in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Family Branch//Birthdays//EN",
        "CALSCALE:GREGORIAN",
        "METHOD:PUBLISH",
        // Ask subscribers to check twice a day (most apps choose their own pace).
        "REFRESH-INTERVAL;VALUE=DURATION:PT12H",
        "X-PUBLISHED-TTL:PT12H",
    ] {
        line(&mut out, l);
    }
    line(&mut out, &format!("X-WR-CALNAME:{}", text(calendar_name)));
    for b in birthdays {
        // An unknown year starts in 2000 (a leap year, so 29 February works).
        let start = b.year.filter(|y| (1..=9999).contains(y)).unwrap_or(2000);
        let start = if b.month == 2 && b.day == 29 && !is_leap(start) { 2000 } else { start };
        let (y2, m2, d2) = tree::civil_from_days(tree::days_from_civil(start, b.month, b.day) + 1);
        line(&mut out, "BEGIN:VEVENT");
        line(&mut out, &format!("UID:{}-birthday@family-branch", b.person_id));
        line(&mut out, &format!("DTSTAMP:{stamp}"));
        line(&mut out, &format!("DTSTART;VALUE=DATE:{start:04}{:02}{:02}", b.month, b.day));
        line(&mut out, &format!("DTEND;VALUE=DATE:{y2:04}{m2:02}{d2:02}"));
        if b.month == 2 && b.day == 29 {
            // In other years, the last day of February.
            line(&mut out, "RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1");
        } else {
            line(&mut out, "RRULE:FREQ=YEARLY");
        }
        line(&mut out, &format!("SUMMARY:{}", text(&summary(b))));
        if let Some(y) = b.year {
            line(&mut out, &format!("DESCRIPTION:{}", text(&format!("Born {y}"))));
        }
        line(&mut out, "TRANSP:TRANSPARENT");
        line(&mut out, "END:VEVENT");
    }
    line(&mut out, "END:VCALENDAR");
    out
}

/// "Avery Example's birthday (your child)", or "Your birthday".
pub fn summary(b: &Birthday) -> String {
    match b.relation.as_deref() {
        Some("You") => "Your birthday".to_string(),
        Some(r) => format!("{}'s birthday (your {})", b.name, r.to_lowercase()),
        None => format!("{}'s birthday", b.name),
    }
}

/// Relationships from `viewer`'s side, from the tree.
pub fn relations_from(viewer: &str, people: &[PersonView], rels: &[crate::people::RelationshipRow]) -> std::collections::HashMap<String, String> {
    let ids: Vec<String> = people.iter().map(|p| p.id.clone()).collect();
    tree::build(viewer, &ids, rels)
        .rows
        .into_iter()
        .flat_map(|(_, row)| row)
        .map(|n| (n.person_id, n.relation))
        .collect()
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Now as an iCalendar UTC timestamp.
pub fn stamp_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d) = tree::civil_from_days(secs.div_euclid(86400));
    let t = secs.rem_euclid(86400);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", t / 3600, t / 60 % 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::FieldView;

    fn field(kind: &str, value: &str, private: bool) -> FieldView {
        FieldView {
            id: 0,
            kind: kind.into(),
            label: String::new(),
            value: value.into(),
            private_here: private,
            private_everywhere: false,
            manual: true,
        }
    }

    fn person(id: &str, name: &str, fields: Vec<FieldView>) -> PersonView {
        PersonView { id: id.into(), display_name: name.into(), immich_person_id: None, is_self: false, fields }
    }

    #[test]
    fn only_living_people_with_shareable_birthdays() {
        let people = vec![
            person("a", "Avery Example", vec![field("birthday", "2019-04-01", false)]),
            person("b", "Blake Example", vec![field("birthday", "--12-25", false)]),
            person("c", "Casey Example", vec![field("birthday", "1990-06-02", true)]),
            person("d", "Dana Example", vec![field("birthday", "1941-03-03", false), field("death", "2016-01-01", false)]),
            person("e", "Eli Example", vec![field("phone", "555", false)]),
            person("f", "Finn Example", vec![field("birthday", "sometime", false)]),
        ];
        let rel: std::collections::HashMap<String, String> = [("a".to_string(), "Child".to_string())].into();
        let b = birthdays(&people, &rel);
        assert_eq!(b[0].relation.as_deref(), Some("Child"));
        assert_eq!(b[1].relation, None);
        assert_eq!(b.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Avery Example", "Blake Example"]);
        assert_eq!((b[0].month, b[0].day, b[0].year), (4, 1, Some(2019)));
        assert_eq!(b[1].year, None);
    }

    #[test]
    fn calendar_is_valid_ical() {
        let b = vec![
            Birthday { person_id: "p1".into(), name: "Avery, the; Example".into(), month: 4, day: 1, year: Some(2019), relation: None },
            Birthday { person_id: "p2".into(), name: "Blake Example".into(), month: 12, day: 31, year: None, relation: Some("Aunt or uncle".into()) },
            Birthday { person_id: "p3".into(), name: "Leap Example".into(), month: 2, day: 29, year: Some(2001), relation: Some("You".into()) },
        ];
        let cal = ics("Family birthdays", &b, "20261211T120000Z");
        assert!(cal.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n") && cal.ends_with("END:VCALENDAR\r\n"));
        assert!(!cal.replace("\r\n", "").contains('\n'), "CRLF line endings only");
        assert!(cal.contains("SUMMARY:Avery\\, the\\; Example's birthday\r\n"));
        assert!(cal.contains("DTSTART;VALUE=DATE:20190401\r\nDTEND;VALUE=DATE:20190402\r\nRRULE:FREQ=YEARLY\r\n"));
        assert!(cal.contains("DESCRIPTION:Born 2019\r\n"));
        assert!(cal.contains("SUMMARY:Blake Example's birthday (your aunt or uncle)\r\n"));
        assert!(cal.contains("SUMMARY:Your birthday\r\n"));
        assert!(cal.contains("DTSTART;VALUE=DATE:20001231\r\nDTEND;VALUE=DATE:20010101\r\n"), "year unknown, crosses the year");
        assert!(cal.contains("DTSTART;VALUE=DATE:20000229\r\nDTEND;VALUE=DATE:20000301\r\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1\r\n"));
        assert_eq!(cal.matches("BEGIN:VEVENT").count(), 3);
        assert!(cal.contains("UID:p1-birthday@family-branch\r\n"));
        for l in cal.split("\r\n") {
            assert!(l.len() <= 75, "folded: {l}");
        }
    }

    #[test]
    fn long_lines_fold_without_splitting_characters() {
        let mut out = String::new();
        let long = format!("SUMMARY:{}", "é".repeat(60));
        line(&mut out, &long);
        assert!(out.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(out.replace("\r\n ", "").trim_end(), long);
        assert!(stamp_now().ends_with('Z') && stamp_now().len() == 16);
    }

    #[test]
    fn relationships_are_named_from_the_calendars_person() {
        use crate::people::RelationshipRow;
        let people = vec![
            person("me", "Tim", vec![field("birthday", "1980-05-05", false)]),
            person("kid", "Avery Example", vec![field("birthday", "2019-04-01", false)]),
            person("far", "Unlinked Example", vec![field("birthday", "2000-01-01", false)]),
        ];
        let rels = vec![RelationshipRow { person_a: "me".into(), person_b: "kid".into(), kind: "parent".into() }];
        let mine = birthdays(&people, &relations_from("me", &people, &rels));
        let s: Vec<String> = mine.iter().map(summary).collect();
        assert_eq!(s, ["Unlinked Example's birthday", "Avery Example's birthday (your child)", "Your birthday"]);
        let theirs = birthdays(&people, &relations_from("kid", &people, &rels));
        assert!(theirs.iter().map(summary).any(|x| x == "Tim's birthday (your parent)"));
    }
}
