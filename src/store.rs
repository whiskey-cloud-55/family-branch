//! Plain-file storage for each account's family tree: markdown files with YAML
//! front matter, so the tree can be read and edited in any editor (e.g. Obsidian),
//! versioned with git and synced like any other folder. Layout (README "Storage"):
//!
//! ```text
//! <TREES_DIR>/<immich user id>/
//!   tree.md                     root person, private-for-everyone kinds; notes below
//!   people/<person id>/person.md  name, Immich face, parents/partners/siblings, details; notes below
//!   people/<person id>/journal/<entry id>.md  date, title, Immich photos, groups it's shared with; the story below
//!   groups.md                   sharing groups and their members (`groups`)
//! ```
//!
//! Person ids are Family Branch's own GUIDs, not Immich's: not everyone has a face
//! in Immich, and Immich ids change when faces are merged. No names in paths.
//! The id is the folder name. Only ids generated here or found on disk are ever
//! turned into paths, and both are checked by `valid_person_id`.

use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::BTreeMap,
    fmt, fs, io,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};
use tracing::warn;

#[derive(Debug)]
pub struct StoreError(pub String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        Self(e.to_string())
    }
}

impl From<serde_yaml::Error> for StoreError {
    fn from(e: serde_yaml::Error) -> Self {
        Self(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Accept any YAML scalar as text, so hand-edited values like `value: 9` or
/// `value: 2019-04-01` read back as strings.
fn scalar<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    use serde_yaml::Value;
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => serde_yaml::to_string(&other).unwrap_or_default().trim().to_string(),
    })
}

/// One detail about a person: a phone number, birthday, note...
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Detail {
    #[serde(deserialize_with = "scalar")]
    pub kind: String,
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, deserialize_with = "scalar")]
    pub value: String,
    /// Private for this person (never shared).
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Typed in by the user: kept when the contact is re-imported.
    #[serde(default, skip_serializing_if = "is_false")]
    pub typed: bool,
}

/// `people/<id>/person.md`.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct PersonDoc {
    #[serde(deserialize_with = "scalar")]
    pub name: String,
    /// The account owner's own person.
    #[serde(default, skip_serializing_if = "is_false")]
    pub me: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_person_id: Option<String>,
    /// Matches a re-imported contact: `uid:<vCard UID>` or `fn:<lower-cased name>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Person ids. Children are found from their parents lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parents: Vec<String>,
    /// Kept on both people; either side is enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partners: Vec<String>,
    /// Kept on both people; either side is enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub siblings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<Detail>,
    /// The markdown below the front matter, kept as written.
    #[serde(skip)]
    pub notes: String,
}

/// `tree.md`.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct TreeDoc {
    /// The owner's own person id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// Detail kinds hidden from everyone the tree is shared with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub private_kinds: Vec<String>,
    #[serde(skip)]
    pub notes: String,
}

/// `people/<id>/journal/<entry id>.md`: one story on one day.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct EntryDoc {
    /// The day it's about, `YYYY-MM-DD`.
    #[serde(deserialize_with = "scalar")]
    pub date: String,
    #[serde(default, deserialize_with = "scalar", skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Immich asset ids, in the order chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<String>,
    /// Ids of the groups that can read it (`groups.md`). Empty: only the owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_with: Vec<String>,
    /// The story: markdown below the front matter.
    #[serde(skip)]
    pub story: String,
}

/// `groups.md`: who the owner shares with, like Google+ circles.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct GroupsDoc {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GroupDoc>,
    #[serde(skip)]
    pub notes: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct GroupDoc {
    /// A GUID.
    #[serde(deserialize_with = "scalar")]
    pub id: String,
    #[serde(deserialize_with = "scalar")]
    pub name: String,
    /// The group sees the whole tree: names, relationships and faces.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tree: bool,
    /// The group sees contact details (phone, email, birthday…).
    #[serde(default, skip_serializing_if = "is_false")]
    pub details: bool,
    /// Members can subscribe to a birthday calendar.
    #[serde(default, skip_serializing_if = "is_false")]
    pub calendar: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<MemberDoc>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Someone in a group: an Immich account on this server (`user`), who signs in
/// to see what's shared, or a relative without one, who gets a private link
/// (its hash is in the database, never here).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct MemberDoc {
    /// A GUID.
    #[serde(deserialize_with = "scalar")]
    pub id: String,
    #[serde(deserialize_with = "scalar")]
    pub name: String,
    /// Their Immich user id; none for a link-only relative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// Who they are in the owner's tree (a person GUID), so their birthday
    /// calendar can say how everyone is related to them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
}

/// A real calendar day written as `YYYY-MM-DD`.
pub fn valid_date(d: &str) -> bool {
    let b = d.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| {
        let s = &d[r];
        if s.bytes().all(|c| c.is_ascii_digit()) { s.parse::<u32>().ok() } else { None }
    };
    match (num(0..4), num(5..7), num(8..10)) {
        (Some(y), Some(m), Some(day)) => (1..=12).contains(&m) && day >= 1 && day <= days_in_month(y as i32, m),
        _ => false,
    }
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Everything in one account's tree.
#[derive(Debug, Default, Clone)]
pub struct Family {
    pub tree: TreeDoc,
    pub people: BTreeMap<String, PersonDoc>,
}

pub fn valid_person_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && !id.starts_with('-')
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A random GUID (UUID v4), e.g. `3f2c9a1e-8b4d-4c6f-9a21-5d7e0b1c2f34`.
/// No names in ids or folder names.
pub fn new_person_id(taken: impl Fn(&str) -> bool) -> String {
    loop {
        let mut b = [0u8; 16];
        getrandom::getrandom(&mut b).expect("system random");
        b[6] = (b[6] & 0x0f) | 0x40; // version 4
        b[8] = (b[8] & 0x3f) | 0x80; // RFC 4122 variant
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let id = format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]);
        if !taken(&id) {
            return id;
        }
    }
}

/// A GUID in the usual 8-4-4-4-12 lowercase form.
pub fn is_guid(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
        })
}

/// Split `---\n<yaml>\n---\n<body>`. No front matter: everything is body.
fn split_front_matter(text: &str) -> (Option<&str>, &str) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = t.strip_prefix("---\n").or_else(|| t.strip_prefix("---\r\n")) else {
        return (None, t);
    };
    for end in ["\n---\n", "\n---\r\n"] {
        if let Some(i) = rest.find(end) {
            return (Some(&rest[..i + 1]), &rest[i + end.len()..]);
        }
    }
    match rest.strip_suffix("\n---").or_else(|| rest.strip_suffix("\n---\n")) {
        Some(yaml) => (Some(yaml), ""),
        None => (None, t),
    }
}

fn render(front: &impl Serialize, notes: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(front)?;
    let yaml = if yaml.trim() == "{}" { String::new() } else { yaml };
    let mut out = format!("---\n{yaml}---\n");
    if !notes.trim().is_empty() {
        out.push('\n');
        out.push_str(notes.trim_start_matches(['\n', '\r']));
        if !out.ends_with('\n') {
            out.push('\n');
        }
    }
    Ok(out)
}

fn parse<T: for<'de> Deserialize<'de> + Default>(text: &str) -> Result<(T, String)> {
    let (front, body) = split_front_matter(text);
    let doc = match front {
        Some(y) if !y.trim().is_empty() => serde_yaml::from_str(y)?,
        _ => T::default(),
    };
    Ok((doc, body.trim_start_matches(['\n', '\r']).to_string()))
}

fn private_dir(path: &std::path::Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Write via a temporary file and rename, so readers never see half a file.
fn write_atomic(path: &std::path::Path, contents: &str) -> io::Result<()> {
    use std::io::Write;
    let dir = path.parent().expect("file in a folder");
    private_dir(dir)?;
    let mut b = [0u8; 6];
    getrandom::getrandom(&mut b).expect("system random");
    let tmp = dir.join(format!(".{}.tmp", b.iter().map(|x| format!("{x:02x}")).collect::<String>()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| {
        let mut f = opts.open(&tmp)?;
        f.write_all(contents.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub struct Store {
    root: PathBuf,
    /// Held across a read-change-write, so two requests can't lose each other's edits.
    write: Mutex<()>,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        private_dir(&root)?;
        Ok(Self { root, write: Mutex::new(()) })
    }

    fn owner_dir(&self, owner: &str) -> Result<PathBuf> {
        if !crate::immich::valid_id(owner) {
            return Err(StoreError(format!("invalid account id {owner:?}")));
        }
        Ok(self.root.join(owner))
    }

    /// Whether this account has a tree folder yet.
    pub fn exists(&self, owner: &str) -> bool {
        self.owner_dir(owner).map(|d| d.is_dir()).unwrap_or(false)
    }

    pub fn lock(&self) -> MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Read the whole tree. A person file that doesn't parse is skipped (and
    /// logged) rather than breaking the tree.
    pub fn load(&self, owner: &str) -> Result<Family> {
        let dir = self.owner_dir(owner)?;
        let mut fam = Family::default();
        match fs::read_to_string(dir.join("tree.md")) {
            Ok(text) => {
                let (doc, notes): (TreeDoc, String) = parse(&text)?;
                fam.tree = TreeDoc { notes, ..doc };
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let people = match fs::read_dir(dir.join("people")) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(fam),
            Err(e) => return Err(e.into()),
        };
        for entry in people {
            let entry = entry?;
            let Some(id) = entry.file_name().to_str().map(str::to_string) else { continue };
            if !valid_person_id(&id) || !entry.path().is_dir() {
                continue;
            }
            let text = match fs::read_to_string(entry.path().join("person.md")) {
                Ok(t) => t,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e.into()),
            };
            match parse::<PersonDoc>(&text) {
                Ok((doc, notes)) => {
                    fam.people.insert(id, PersonDoc { notes, ..doc });
                }
                Err(e) => warn!("skipping {owner}/people/{id}/person.md: {e}"),
            }
        }
        Ok(fam)
    }

    pub fn save_tree(&self, owner: &str, doc: &TreeDoc) -> Result<()> {
        let path = self.owner_dir(owner)?.join("tree.md");
        write_atomic(&path, &render(doc, &doc.notes)?)?;
        Ok(())
    }

    /// Write a whole new tree at once: into a staging folder, then renamed into
    /// place, so a failure part-way leaves no half-written tree behind.
    pub fn create_family(&self, owner: &str, fam: &Family) -> Result<()> {
        let dest = self.owner_dir(owner)?;
        if dest.exists() {
            return Err(StoreError(format!("a tree for {owner} already exists")));
        }
        let staged = self.stage(owner, fam)?;
        fs::rename(&staged, &dest)?;
        self.clean_staging();
        Ok(())
    }

    /// Swap an existing tree for a new version in one step (e.g. renaming every
    /// person id). Everything else in a person's folder (journal, files) moves
    /// along: `renamed` maps old person ids to new ones (unlisted ids keep theirs).
    /// The old folder is removed only after the new one is in place.
    pub fn replace_family(&self, owner: &str, fam: &Family, renamed: &std::collections::HashMap<String, String>) -> Result<()> {
        let dest = self.owner_dir(owner)?;
        let staged = self.stage(owner, fam)?;
        if let Ok(rd) = fs::read_dir(dest.join("people")) {
            for person in rd.flatten() {
                let old_id = person.file_name().to_string_lossy().into_owned();
                let new_id = renamed.get(&old_id).cloned().unwrap_or(old_id);
                if !fam.people.contains_key(&new_id) || !person.path().is_dir() {
                    continue;
                }
                for item in fs::read_dir(person.path())?.flatten() {
                    if item.file_name() != "person.md" {
                        fs::rename(item.path(), staged.join("people").join(&new_id).join(item.file_name()))?;
                    }
                }
            }
        }
        // Everything else in the tree folder (groups.md, files added by hand) stays.
        if let Ok(rd) = fs::read_dir(&dest) {
            for item in rd.flatten() {
                let n = item.file_name();
                if n != "tree.md" && n != "people" && !staged.join(&n).exists() {
                    fs::rename(item.path(), staged.join(&n))?;
                }
            }
        }
        let old = self.root.join(format!(".{owner}.old"));
        let _ = fs::remove_dir_all(&old);
        fs::rename(&dest, &old)?;
        if let Err(e) = fs::rename(&staged, &dest) {
            let _ = fs::rename(&old, &dest);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&old);
        self.clean_staging();
        Ok(())
    }

    fn stage(&self, owner: &str, fam: &Family) -> Result<PathBuf> {
        let staging = Store::new(self.root.join(".staging"))?;
        let _ = fs::remove_dir_all(staging.root.join(owner));
        for (id, d) in &fam.people {
            staging.save_person(owner, id, d)?;
        }
        staging.save_tree(owner, &fam.tree)?;
        Ok(staging.root.join(owner))
    }

    fn clean_staging(&self) {
        let _ = fs::remove_dir(self.root.join(".staging")); // only if empty
    }

    /// Accounts that have a tree folder.
    pub fn owners(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if crate::immich::valid_id(&name) && self.root.join(&name).is_dir() {
                out.push(name);
            }
        }
        out.sort();
        Ok(out)
    }

    /// The owner's groups; none if there's no `groups.md` yet. Groups or members
    /// without a GUID id are skipped (and logged).
    pub fn load_groups(&self, owner: &str) -> Result<GroupsDoc> {
        let path = self.owner_dir(owner)?.join("groups.md");
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(GroupsDoc::default()),
            Err(e) => return Err(e.into()),
        };
        let (mut doc, notes): (GroupsDoc, String) = parse(&text)?;
        doc.notes = notes;
        doc.groups.retain(|g| {
            let ok = is_guid(&g.id);
            if !ok {
                warn!("skipping group {:?} in {owner}/groups.md: id is not a GUID", g.name);
            }
            ok
        });
        for g in &mut doc.groups {
            g.members.retain(|m| is_guid(&m.id) && m.user.as_deref().is_none_or(crate::immich::valid_id));
            for m in &mut g.members {
                if m.person.as_deref().is_some_and(|p| !valid_person_id(p)) {
                    m.person = None;
                }
            }
        }
        Ok(doc)
    }

    pub fn save_groups(&self, owner: &str, doc: &GroupsDoc) -> Result<()> {
        let path = self.owner_dir(owner)?.join("groups.md");
        write_atomic(&path, &render(doc, &doc.notes)?)?;
        Ok(())
    }

    fn journal_dir(&self, owner: &str, person: &str) -> Result<PathBuf> {
        if !valid_person_id(person) {
            return Err(StoreError(format!("invalid person id {person:?}")));
        }
        Ok(self.owner_dir(owner)?.join("people").join(person).join("journal"))
    }

    /// One person's journal: (entry id, entry), newest day first. Files that
    /// don't parse or have no valid date are skipped (and logged).
    pub fn load_journal(&self, owner: &str, person: &str) -> Result<Vec<(String, EntryDoc)>> {
        let dir = self.journal_dir(owner, person)?;
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let mut out = Vec::new();
        for f in rd {
            let f = f?;
            let name = f.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".md") else { continue };
            if !is_guid(id) {
                continue;
            }
            let text = fs::read_to_string(f.path())?;
            match parse::<EntryDoc>(&text) {
                Ok((doc, story)) if valid_date(&doc.date) => {
                    out.push((id.to_string(), EntryDoc { story: story.trim_end().to_string(), ..doc }))
                }
                Ok(_) => warn!("skipping journal entry {person}/{name}: no valid date"),
                Err(e) => warn!("skipping journal entry {person}/{name}: {e}"),
            }
        }
        out.sort_by(|a, b| b.1.date.cmp(&a.1.date).then(a.1.title.cmp(&b.1.title)).then(a.0.cmp(&b.0)));
        Ok(out)
    }

    pub fn get_entry(&self, owner: &str, person: &str, id: &str) -> Result<Option<EntryDoc>> {
        Ok(self.load_journal(owner, person)?.into_iter().find(|(e, _)| e == id).map(|(_, d)| d))
    }

    pub fn save_entry(&self, owner: &str, person: &str, id: &str, doc: &EntryDoc) -> Result<()> {
        if !is_guid(id) || !valid_date(&doc.date) {
            return Err(StoreError(format!("invalid journal entry {id:?} / {:?}", doc.date)));
        }
        let path = self.journal_dir(owner, person)?.join(format!("{id}.md"));
        write_atomic(&path, &render(doc, &doc.story)?)?;
        Ok(())
    }

    /// Whether there was such an entry.
    pub fn delete_entry(&self, owner: &str, person: &str, id: &str) -> Result<bool> {
        if !is_guid(id) {
            return Ok(false);
        }
        match fs::remove_file(self.journal_dir(owner, person)?.join(format!("{id}.md"))) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Remove a person's whole folder. Only for the empty placeholder made at
    /// first sign-in (see `people::set_self`).
    pub fn delete_person_folder(&self, owner: &str, id: &str) -> Result<()> {
        if !valid_person_id(id) {
            return Err(StoreError(format!("invalid person id {id:?}")));
        }
        fs::remove_dir_all(self.owner_dir(owner)?.join("people").join(id))?;
        Ok(())
    }

    pub fn save_person(&self, owner: &str, id: &str, doc: &PersonDoc) -> Result<()> {
        if !valid_person_id(id) {
            return Err(StoreError(format!("invalid person id {id:?}")));
        }
        let path = self.owner_dir(owner)?.join("people").join(id).join("person.md");
        write_atomic(&path, &render(doc, &doc.notes)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";

    pub fn temp_store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("fb-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        Store::new(dir).unwrap()
    }

    #[test]
    fn journal_entries_round_trip_and_skip_bad_files() {
        let st = temp_store("journal");
        let p = new_person_id(|_| false);
        assert!(st.load_journal(TIM, &p).unwrap().is_empty());
        let a = new_person_id(|_| false);
        let b = new_person_id(|_| false);
        let g = new_person_id(|_| false);
        let doc = EntryDoc { date: "2026-07-04".into(), title: "Fireworks".into(), photos: vec!["0d1c-aa".into()], shared_with: vec![g], story: "We watched from the hill.".into() };
        st.save_entry(TIM, &p, &a, &doc).unwrap();
        st.save_entry(TIM, &p, &b, &EntryDoc { date: "2026-12-25".into(), ..Default::default() }).unwrap();
        let dir = st.journal_dir(TIM, &p).unwrap();
        fs::write(dir.join(format!("{}.md", new_person_id(|_| false))), "---\ndate: someday\n---\nx").unwrap();
        fs::write(dir.join("notes.md"), "---\ndate: 2026-01-01\n---\n").unwrap();
        let j = st.load_journal(TIM, &p).unwrap();
        assert_eq!(j.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), [b.as_str(), a.as_str()], "newest first, bad files skipped");
        assert_eq!(st.get_entry(TIM, &p, &a).unwrap().unwrap(), doc);
        assert!(fs::read_to_string(dir.join(format!("{a}.md"))).unwrap().starts_with("---\ndate: 2026-07-04\ntitle: Fireworks\n"));
        assert!(st.save_entry(TIM, &p, "../x", &doc).is_err());
        assert!(st.save_entry(TIM, &p, &a, &EntryDoc { date: "2026-02-30".into(), ..Default::default() }).is_err());
        assert!(st.delete_entry(TIM, &p, &a).unwrap());
        assert!(!st.delete_entry(TIM, &p, &a).unwrap());
        assert!(st.load_journal(TIM, "../x").is_err());
    }

    #[test]
    fn groups_round_trip_and_survive_replacing_the_tree() {
        let st = temp_store("groups");
        assert!(st.load_groups(TIM).unwrap().groups.is_empty());
        let me = new_person_id(|_| false);
        st.save_person(TIM, &me, &PersonDoc { name: "Me".into(), ..Default::default() }).unwrap();
        let doc = GroupsDoc {
            groups: vec![GroupDoc {
                id: new_person_id(|_| false),
                name: "Close family".into(),
                tree: true,
                details: false,
                calendar: true,
                members: vec![
                    MemberDoc { id: new_person_id(|_| false), name: "Avery".into(), user: Some("2222bbbb-0000-0000-0000-000000000002".into()), person: None },
                    MemberDoc { id: new_person_id(|_| false), name: "Grandma".into(), user: None, person: Some(me.clone()) },
                ],
            }],
            notes: "Kept by hand.\n".into(),
        };
        st.save_groups(TIM, &doc).unwrap();
        assert_eq!(st.load_groups(TIM).unwrap(), doc);
        let fam = st.load(TIM).unwrap();
        st.replace_family(TIM, &fam, &Default::default()).unwrap();
        assert_eq!(st.load_groups(TIM).unwrap(), doc, "groups.md is kept when the tree is rewritten");
        // Hand-edited oddities are dropped, not trusted.
        let dir = st.root.join(TIM);
        fs::write(dir.join("groups.md"), "---\ngroups:\n  - id: ../x\n    name: Bad\n  - id: 3f2c9a1e-8b4d-4c6f-9a21-5d7e0b1c2f34\n    name: Ok\n    members:\n      - id: nope\n        name: X\n---\n").unwrap();
        let g = st.load_groups(TIM).unwrap();
        assert_eq!(g.groups.len(), 1);
        assert!(g.groups[0].members.is_empty());
    }

    #[test]
    fn dates_are_checked() {
        for ok in ["2026-01-31", "2024-02-29", "1900-12-01"] {
            assert!(valid_date(ok), "{ok}");
        }
        for bad in ["2026-02-29", "2026-13-01", "2026-1-01", "26-01-01", "2026-01-00", "2026/01/01", "２０２６-01-01"] {
            assert!(!valid_date(bad), "{bad}");
        }
    }

    #[test]
    fn ids_are_guids_and_safe() {
        let id = new_person_id(|_| false);
        assert!(is_guid(&id) && valid_person_id(&id), "{id}");
        assert_eq!(&id[14..15], "4", "version 4");
        assert_ne!(new_person_id(|_| false), id);
        assert!(!is_guid("avery-example-7f3a") && !is_guid("3F2C9A1E-8B4D-4C6F-9A21-5D7E0B1C2F34"));
        for bad in ["", "../x", "A-b", "-x", "a/b", "a.b", &"a".repeat(81)] {
            assert!(!valid_person_id(bad), "{bad}");
        }
    }

    #[test]
    fn people_round_trip_through_markdown_with_notes() {
        let st = temp_store("roundtrip");
        let doc = PersonDoc {
            name: "Avery Example".into(),
            immich_person_id: Some("aaaa-1111".into()),
            parents: vec!["tim-0001".into()],
            details: vec![
                Detail { kind: "birthday".into(), value: "2019-04-01".into(), private: true, ..Default::default() },
                Detail { kind: "note".into(), value: "yes".into(), typed: true, ..Default::default() },
            ],
            notes: "# Avery\n\nLoves trains.\n".into(),
            ..Default::default()
        };
        st.save_person(TIM, "avery-example-0a0b", &doc).unwrap();
        let fam = st.load(TIM).unwrap();
        assert_eq!(fam.people["avery-example-0a0b"], doc);
        let text = fs::read_to_string(st.root.join(TIM).join("people/avery-example-0a0b/person.md")).unwrap();
        assert!(text.starts_with("---\nname: Avery Example\n"), "{text}");
        assert!(text.ends_with("---\n\n# Avery\n\nLoves trains.\n"), "{text}");
        assert!(!text.contains("typed: false") && !text.contains("label:"), "defaults are left out");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let p = st.root.join(TIM).join("people/avery-example-0a0b/person.md");
            assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn hand_edited_files_are_read_leniently() {
        let st = temp_store("hand");
        let dir = st.root.join(TIM).join("people");
        fs::create_dir_all(dir.join("grandma-0001")).unwrap();
        fs::write(
            dir.join("grandma-0001/person.md"),
            "---\nname: Grandma\ndetails:\n  - kind: custom\n    label: Shoe size\n    value: 9\n  - kind: birthday\n    value: 1931-05-06\n---\nShe grew up by the sea.\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("broken-0002")).unwrap();
        fs::write(dir.join("broken-0002/person.md"), "---\nname: [unclosed\n---\n").unwrap();
        fs::create_dir_all(dir.join("Not Valid")).unwrap();
        fs::write(dir.join("Not Valid/person.md"), "---\nname: X\n---\n").unwrap();
        let fam = st.load(TIM).unwrap();
        assert_eq!(fam.people.len(), 1, "broken and oddly named folders are skipped");
        let g = &fam.people["grandma-0001"];
        assert_eq!(g.details[0].value, "9");
        assert_eq!(g.details[1].value, "1931-05-06");
        assert_eq!(g.notes, "She grew up by the sea.\n");
    }

    #[test]
    fn tree_file_and_missing_folders() {
        let st = temp_store("tree");
        assert!(!st.exists(TIM));
        assert!(st.load(TIM).unwrap().people.is_empty());
        let doc = TreeDoc { root: Some("tim-0001".into()), private_kinds: vec!["birthday".into()], notes: String::new() };
        st.save_tree(TIM, &doc).unwrap();
        assert!(st.exists(TIM));
        assert_eq!(st.load(TIM).unwrap().tree, doc);
        assert!(st.load("../etc").is_err());
        assert!(st.save_person(TIM, "../../x", &PersonDoc::default()).is_err());
    }
}
