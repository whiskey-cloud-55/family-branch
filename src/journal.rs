//! The journal: stories kept in each person's folder
//! (`people/<person id>/journal/<entry id>.md`, see `store`), shown on a calendar.

use crate::store::{self, EntryDoc, Result, Store};
use crate::tree;

/// An entry with who it's about.
#[derive(Debug, Clone, PartialEq)]
pub struct EntryView {
    pub person_id: String,
    pub person_name: String,
    pub id: String,
    pub doc: EntryDoc,
}

/// Every entry in the tree (or only one person's), oldest day first.
pub fn entries(st: &Store, owner: &str, only: Option<&str>) -> Result<Vec<EntryView>> {
    let fam = st.load(owner)?;
    let mut out = Vec::new();
    for (pid, p) in &fam.people {
        if only.is_some_and(|o| o != pid.as_str()) {
            continue;
        }
        for (id, doc) in st.load_journal(owner, pid)? {
            out.push(EntryView { person_id: pid.clone(), person_name: p.name.clone(), id, doc });
        }
    }
    out.sort_by(|a, b| {
        (a.doc.date.as_str(), a.person_name.as_str(), a.doc.title.as_str(), a.id.as_str())
            .cmp(&(b.doc.date.as_str(), b.person_name.as_str(), b.doc.title.as_str(), b.id.as_str()))
    });
    Ok(out)
}

pub fn get(st: &Store, owner: &str, person: &str, id: &str) -> Result<Option<EntryView>> {
    let fam = st.load(owner)?;
    let Some(p) = fam.people.get(person) else { return Ok(None) };
    Ok(st.get_entry(owner, person, id)?.map(|doc| EntryView {
        person_id: person.to_string(),
        person_name: p.name.clone(),
        id: id.to_string(),
        doc,
    }))
}

/// Why a form couldn't be saved.
#[derive(Debug, PartialEq)]
pub enum Invalid {
    NoDate,
    /// After `latest` (today): stories are about days that have happened.
    Future,
}

impl Invalid {
    pub fn message(&self) -> &'static str {
        match self {
            Invalid::NoDate => "Pick a day.",
            Invalid::Future => "Pick today or an earlier day.",
        }
    }
}

/// Tidy what came from a form: trimmed title, story with Unix line endings,
/// photos that look like Immich ids, each once. The day must be `latest` or earlier.
pub fn clean(date: &str, title: &str, story: &str, photos: &[String], latest: &str) -> std::result::Result<EntryDoc, Invalid> {
    let date = date.trim();
    if !store::valid_date(date) {
        return Err(Invalid::NoDate);
    }
    if date > latest {
        return Err(Invalid::Future);
    }
    let mut ph: Vec<String> = Vec::new();
    for p in photos {
        let p = p.trim();
        if crate::immich::valid_id(p) && !ph.iter().any(|x| x == p) {
            ph.push(p.to_string());
        }
    }
    Ok(EntryDoc {
        date: date.to_string(),
        title: title.trim().chars().take(200).collect(),
        photos: ph,
        shared_with: Vec::new(),
        story: story.replace("\r\n", "\n").trim().to_string(),
    })
}

/// A new entry about `person`. None if there's no such person.
pub fn create(st: &Store, owner: &str, person: &str, doc: &EntryDoc) -> Result<Option<String>> {
    let _w = st.lock();
    if !st.load(owner)?.people.contains_key(person) {
        return Ok(None);
    }
    let taken: Vec<String> = st.load_journal(owner, person)?.into_iter().map(|(id, _)| id).collect();
    let id = store::new_person_id(|c| taken.iter().any(|t| t == c));
    st.save_entry(owner, person, &id, doc)?;
    Ok(Some(id))
}

/// Change an entry, possibly moving it to another person's journal.
/// False if the entry or the new person doesn't exist.
pub fn update(st: &Store, owner: &str, person: &str, id: &str, to: &str, doc: &EntryDoc) -> Result<bool> {
    let _w = st.lock();
    if st.get_entry(owner, person, id)?.is_none() || !st.load(owner)?.people.contains_key(to) {
        return Ok(false);
    }
    st.save_entry(owner, to, id, doc)?;
    if to != person {
        st.delete_entry(owner, person, id)?;
    }
    Ok(true)
}

pub fn delete(st: &Store, owner: &str, person: &str, id: &str) -> Result<bool> {
    let _w = st.lock();
    st.delete_entry(owner, person, id)
}

/// Today as `YYYY-MM-DD` (UTC).
pub fn today() -> String {
    let (y, m, d) = tree::today();
    format!("{y:04}-{m:02}-{d:02}")
}

/// "December 7, 2026".
pub fn long_date(date: &str) -> String {
    if !store::valid_date(date) {
        return date.to_string();
    }
    let m: u32 = date[5..7].parse().unwrap_or(1);
    let d: u32 = date[8..10].parse().unwrap_or(1);
    format!("{} {d}, {}", MONTHS[(m - 1) as usize], &date[..4])
}

/// "Monday".
pub fn weekday_name(date: &str) -> &'static str {
    if !store::valid_date(date) {
        return "";
    }
    let n = tree::days_from_civil(date[..4].parse().unwrap_or(1970), date[5..7].parse().unwrap_or(1), date[8..10].parse().unwrap_or(1));
    ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"][(n + 4).rem_euclid(7) as usize]
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/// One calendar month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Month {
    pub year: i64,
    pub month: u32,
}

impl Month {
    /// "2026-12".
    pub fn parse(s: &str) -> Option<Month> {
        let (y, m) = s.split_once('-')?;
        if y.len() != 4 || m.len() != 2 || !y.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let (year, month) = (y.parse().ok()?, m.parse().ok()?);
        ((1..=12).contains(&month) && year >= 1).then_some(Month { year, month })
    }

    /// The month a `YYYY-MM-DD` date is in.
    pub fn of(date: &str) -> Option<Month> {
        store::valid_date(date).then(|| Month::parse(&date[..7])).flatten()
    }

    pub fn key(&self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    pub fn name(&self) -> String {
        format!("{} {}", MONTHS[(self.month - 1) as usize], self.year)
    }

    pub fn date(&self, day: u32) -> String {
        format!("{:04}-{:02}-{day:02}", self.year, self.month)
    }

    pub fn prev(&self) -> Month {
        if self.month == 1 { Month { year: self.year - 1, month: 12 } } else { Month { month: self.month - 1, ..*self } }
    }

    pub fn next(&self) -> Month {
        if self.month == 12 { Month { year: self.year + 1, month: 1 } } else { Month { month: self.month + 1, ..*self } }
    }

    /// Weeks from Sunday to Saturday; None for days outside the month.
    pub fn weeks(&self) -> Vec<[Option<u32>; 7]> {
        let first = tree::days_from_civil(self.year, self.month, 1);
        let lead = (first + 4).rem_euclid(7) as usize; // 1970-01-01 was a Thursday
        let days = store::days_in_month(self.year as i32, self.month);
        let mut weeks = Vec::new();
        let mut week = [None; 7];
        for day in 1..=days {
            let col = (lead + day as usize - 1) % 7;
            week[col] = Some(day);
            if col == 6 {
                weeks.push(week);
                week = [None; 7];
            }
        }
        if week.iter().any(Option::is_some) {
            weeks.push(week);
        }
        weeks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::PersonDoc;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const LATEST: &str = "2026-12-31";

    fn setup(name: &str) -> (Store, String, String) {
        let dir = std::env::temp_dir().join(format!("fb-journal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let st = Store::new(dir).unwrap();
        let (a, b) = (store::new_person_id(|_| false), store::new_person_id(|_| false));
        st.save_person(TIM, &a, &PersonDoc { name: "Avery Example".into(), ..Default::default() }).unwrap();
        st.save_person(TIM, &b, &PersonDoc { name: "Blake Example".into(), ..Default::default() }).unwrap();
        (st, a, b)
    }

    #[test]
    fn months_lay_out_from_sunday() {
        let dec = Month::parse("2026-12").unwrap();
        let w = dec.weeks();
        // 1 December 2026 is a Tuesday.
        assert_eq!(w[0], [None, None, Some(1), Some(2), Some(3), Some(4), Some(5)]);
        assert_eq!(w.len(), 5);
        assert_eq!(w[4], [Some(27), Some(28), Some(29), Some(30), Some(31), None, None]);
        // February 2026 starts on a Sunday and fills exactly four weeks.
        assert_eq!(Month::parse("2026-02").unwrap().weeks().len(), 4);
        assert_eq!(dec.next(), Month { year: 2027, month: 1 });
        assert_eq!(Month { year: 2027, month: 1 }.prev(), dec);
        assert_eq!(dec.name(), "December 2026");
        assert_eq!(Month::of("2026-12-07"), Some(dec));
        for bad in ["2026-13", "2026-1", "26-12", "x", "0000-01"] {
            assert_eq!(Month::parse(bad), None, "{bad}");
        }
        assert_eq!(long_date("2026-12-07"), "December 7, 2026");
        assert_eq!(weekday_name("2026-12-07"), "Monday");
    }

    #[test]
    fn form_input_is_tidied() {
        let photos = vec!["aa11-bb".into(), " aa11-bb ".into(), "../etc".into(), "cc22".into()];
        let d = clean(" 2026-07-04 ", "  Fireworks  ", "Line one\r\nLine two\r\n\r\n", &photos, LATEST).unwrap();
        assert_eq!(d.date, "2026-07-04");
        assert_eq!(d.title, "Fireworks");
        assert_eq!(d.story, "Line one\nLine two");
        assert_eq!(d.photos, ["aa11-bb", "cc22"]);
        assert_eq!(clean("2026-02-30", "", "", &[], LATEST), Err(Invalid::NoDate));
        assert_eq!(clean("2026-12-12", "", "", &[], "2026-12-11"), Err(Invalid::Future));
        assert!(clean("2026-12-11", "", "", &[], "2026-12-11").is_ok(), "today is fine");
    }

    #[test]
    fn entries_are_kept_per_person_and_can_move() {
        let (st, a, b) = setup("crud");
        let doc = clean("2026-07-04", "Fireworks", "From the hill.", &[], LATEST).unwrap();
        let id = create(&st, TIM, &a, &doc).unwrap().unwrap();
        create(&st, TIM, &b, &clean("2026-01-02", "New year", "", &[], LATEST).unwrap()).unwrap().unwrap();
        assert_eq!(create(&st, TIM, &store::new_person_id(|_| false), &doc).unwrap(), None, "unknown person");

        let all = entries(&st, TIM, None).unwrap();
        assert_eq!(all.iter().map(|e| e.doc.title.as_str()).collect::<Vec<_>>(), ["New year", "Fireworks"]);
        assert_eq!(entries(&st, TIM, Some(&a)).unwrap().len(), 1);
        assert_eq!(get(&st, TIM, &a, &id).unwrap().unwrap().person_name, "Avery Example");

        let edited = clean("2026-07-05", "Fireworks, day two", "Rain.", &[], LATEST).unwrap();
        assert!(update(&st, TIM, &a, &id, &b, &edited).unwrap());
        assert!(get(&st, TIM, &a, &id).unwrap().is_none(), "moved out of Avery's journal");
        assert_eq!(get(&st, TIM, &b, &id).unwrap().unwrap().doc, edited);
        assert!(!update(&st, TIM, &a, &id, &b, &edited).unwrap(), "no longer there");

        assert!(delete(&st, TIM, &b, &id).unwrap());
        assert_eq!(entries(&st, TIM, None).unwrap().len(), 1);
        // Another account sees nothing.
        assert!(entries(&st, "2222bbbb-0000-0000-0000-000000000002", None).unwrap().is_empty());
    }
}
