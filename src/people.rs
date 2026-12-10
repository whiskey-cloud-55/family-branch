//! The people store: each Immich account's own people and their fields, with
//! privacy at two levels (README, "Private fields"):
//! - a kind can be private for everyone in the owner's tree (e.g. every Birthday);
//! - a single field can be private for one person (e.g. only Grandma's address).
//! A field is private if either applies. Private fields are never shared.

use crate::vcard;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashSet};

/// What a share can switch on or off as a group (README, "What a share includes").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Names,
    Relationships,
    ContactDetails,
}

pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    #[allow(dead_code)] // read by sharing (step 5) to apply a share's category switches
    pub category: Category,
}

/// Every field kind Family Branch stores. Unknown kinds are rejected.
pub const KINDS: &[Kind] = &[
    Kind { id: "name.prefix", label: "Prefix", category: Category::Names },
    Kind { id: "name.given", label: "First name", category: Category::Names },
    Kind { id: "name.middle", label: "Middle name", category: Category::Names },
    Kind { id: "name.family", label: "Last name", category: Category::Names },
    Kind { id: "name.suffix", label: "Suffix", category: Category::Names },
    Kind { id: "name.nickname", label: "Nickname", category: Category::Names },
    Kind { id: "related", label: "Related name", category: Category::Relationships },
    Kind { id: "birthday", label: "Birthday", category: Category::ContactDetails },
    Kind { id: "birthplace", label: "Place of birth", category: Category::ContactDetails },
    Kind { id: "death", label: "Date of death", category: Category::ContactDetails },
    Kind { id: "deathplace", label: "Place of death", category: Category::ContactDetails },
    Kind { id: "phone", label: "Phone", category: Category::ContactDetails },
    Kind { id: "email", label: "Email", category: Category::ContactDetails },
    Kind { id: "address", label: "Address", category: Category::ContactDetails },
    Kind { id: "org", label: "Organization", category: Category::ContactDetails },
    Kind { id: "title", label: "Job title", category: Category::ContactDetails },
    Kind { id: "url", label: "Website", category: Category::ContactDetails },
    Kind { id: "note", label: "Note", category: Category::ContactDetails },
    // A field the user names themselves; its label is the field's name.
    Kind { id: "custom", label: "Other", category: Category::ContactDetails },
];

pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

#[derive(Debug, Default, PartialEq)]
pub struct ImportSummary {
    pub created: usize,
    pub updated: usize,
    /// Cards with no usable name.
    pub skipped_cards: usize,
    /// Property name -> how many were not imported (e.g. "PHOTO" -> 3).
    pub ignored: BTreeMap<String, usize>,
}

/// Import cards into `owner`'s tree. A card matching an existing person (same vCard
/// UID, or same name when there's no UID) updates that person instead of adding a
/// duplicate, keeping any per-field "private" marks on fields that are still there.
pub fn import_cards(
    c: &mut Connection,
    owner: &str,
    cards: &[vcard::Card],
) -> rusqlite::Result<ImportSummary> {
    let tx = c.transaction()?;
    let mut sum = ImportSummary::default();
    for card in cards {
        for s in &card.skipped {
            *sum.ignored.entry(s.clone()).or_default() += 1;
        }
        let Some(display) = card.display_name() else {
            sum.skipped_cards += 1;
            continue;
        };
        let key = match &card.uid {
            Some(uid) => format!("uid:{uid}"),
            None => format!("fn:{}", display.to_lowercase()),
        };
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM person WHERE owner_user_id = ?1 AND source_key = ?2",
                params![owner, key],
                |r| r.get(0),
            )
            .optional()?;
        let (person_id, keep_private) = match existing {
            Some(id) => {
                let mut stmt = tx.prepare(
                    "SELECT kind, label, value FROM person_field WHERE person_id = ?1 AND private = 1",
                )?;
                let private: HashSet<(String, String, String)> = stmt
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<Result<_, _>>()?;
                drop(stmt);
                tx.execute("DELETE FROM person_field WHERE person_id = ?1 AND manual = 0", [id])?;
                tx.execute(
                    "UPDATE person SET display_name = ?1, updated_at = datetime('now') WHERE id = ?2",
                    params![display, id],
                )?;
                sum.updated += 1;
                (id, private)
            }
            None => {
                tx.execute(
                    "INSERT INTO person (owner_user_id, display_name, source_key) VALUES (?1, ?2, ?3)",
                    params![owner, display, key],
                )?;
                sum.created += 1;
                (tx.last_insert_rowid(), HashSet::new())
            }
        };
        for (pos, f) in card.fields.iter().enumerate() {
            let private = keep_private.contains(&(f.kind.to_string(), f.label.clone(), f.value.clone()));
            tx.execute(
                "INSERT INTO person_field (person_id, kind, label, value, position, private)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![person_id, f.kind, f.label, f.value, pos as i64, private],
            )?;
        }
    }
    tx.commit()?;
    Ok(sum)
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldView {
    pub id: i64,
    pub kind: String,
    pub label: String,
    pub value: String,
    /// Marked private on this person.
    pub private_here: bool,
    /// Its kind is marked private for everyone.
    pub private_everywhere: bool,
    /// Typed in by the user (kept on re-import, removable); otherwise imported.
    pub manual: bool,
}

impl FieldView {
    pub fn is_private(&self) -> bool {
        self.private_here || self.private_everywhere
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PersonView {
    pub id: i64,
    pub display_name: String,
    /// The Immich person (face) this person is linked to.
    pub immich_person_id: Option<String>,
    /// The account owner: the root of their tree.
    pub is_self: bool,
    pub fields: Vec<FieldView>,
}

/// All of `owner`'s people with their fields, as the owner sees them (nothing hidden;
/// each field says whether it's private). The owner's own person comes first.
pub fn list_people(c: &Connection, owner: &str) -> rusqlite::Result<Vec<PersonView>> {
    query_people(c, owner, None)
}

/// One of `owner`'s people, or None if it isn't theirs.
pub fn get_person(c: &Connection, owner: &str, id: i64) -> rusqlite::Result<Option<PersonView>> {
    Ok(query_people(c, owner, Some(id))?.into_iter().next())
}

fn query_people(c: &Connection, owner: &str, only: Option<i64>) -> rusqlite::Result<Vec<PersonView>> {
    let mut stmt = c.prepare(
        "SELECT p.id, p.display_name, p.immich_person_id, p.is_self,
                f.id, f.kind, f.label, f.value, f.private, pk.kind IS NOT NULL, f.manual
           FROM person p
           LEFT JOIN person_field f ON f.person_id = p.id
           LEFT JOIN private_kind pk ON pk.owner_user_id = p.owner_user_id AND pk.kind = f.kind
          WHERE p.owner_user_id = ?1 AND (?2 IS NULL OR p.id = ?2)
          ORDER BY p.is_self DESC, p.display_name COLLATE NOCASE, p.id, f.position",
    )?;
    let mut rows = stmt.query(params![owner, only])?;
    let mut people: Vec<PersonView> = Vec::new();
    while let Some(r) = rows.next()? {
        let pid: i64 = r.get(0)?;
        if people.last().map(|p| p.id) != Some(pid) {
            people.push(PersonView {
                id: pid,
                display_name: r.get(1)?,
                immich_person_id: r.get(2)?,
                is_self: r.get(3)?,
                fields: Vec::new(),
            });
        }
        if let Some(fid) = r.get::<_, Option<i64>>(4)? {
            people.last_mut().unwrap().fields.push(FieldView {
                id: fid,
                kind: r.get(5)?,
                label: r.get(6)?,
                value: r.get(7)?,
                private_here: r.get(8)?,
                private_everywhere: r.get(9)?,
                manual: r.get(10)?,
            });
        }
    }
    Ok(people)
}

/// Add a detail typed in by the user. Returns the new field's id, or None if the
/// person isn't `owner`'s, the kind is unknown, or the value is empty.
pub fn add_field(
    c: &Connection,
    owner: &str,
    person_id: i64,
    kind_id: &str,
    label: &str,
    value: &str,
) -> rusqlite::Result<Option<i64>> {
    let value = value.trim();
    let custom_unnamed = kind_id == "custom" && label.trim().is_empty();
    if kind(kind_id).is_none() || custom_unnamed || value.is_empty() || value.len() > 4000 || label.len() > 100 {
        return Ok(None);
    }
    let n = c.execute(
        "INSERT INTO person_field (person_id, kind, label, value, position, private, manual)
         SELECT p.id, ?3, ?4, ?5,
                1000 + (SELECT count(*) FROM person_field WHERE person_id = p.id), 0, 1
           FROM person p WHERE p.id = ?2 AND p.owner_user_id = ?1",
        params![owner, person_id, kind_id, label.trim(), value],
    )?;
    if n == 1 {
        c.execute("UPDATE person SET updated_at = datetime('now') WHERE id = ?1", [person_id])?;
        Ok(Some(c.last_insert_rowid()))
    } else {
        Ok(None)
    }
}

/// Remove a detail the user typed in (imported ones come from the contact card).
/// Returns the person it belonged to, or None if it isn't `owner`'s manual field.
pub fn delete_field(c: &Connection, owner: &str, field_id: i64) -> rusqlite::Result<Option<i64>> {
    let person: Option<i64> = c
        .query_row(
            "SELECT f.person_id FROM person_field f JOIN person p ON p.id = f.person_id
              WHERE f.id = ?1 AND f.manual = 1 AND p.owner_user_id = ?2",
            params![field_id, owner],
            |r| r.get(0),
        )
        .optional()?;
    if person.is_some() {
        c.execute("DELETE FROM person_field WHERE id = ?1", [field_id])?;
    }
    Ok(person)
}

/// Mark one field private (or not). Returns false if the field isn't `owner`'s.
pub fn set_field_private(c: &Connection, owner: &str, field_id: i64, private: bool) -> rusqlite::Result<bool> {
    let n = c.execute(
        "UPDATE person_field SET private = ?1
          WHERE id = ?2 AND person_id IN (SELECT id FROM person WHERE owner_user_id = ?3)",
        params![private, field_id, owner],
    )?;
    Ok(n == 1)
}

/// Mark a kind private for everyone in `owner`'s tree (or not). Returns false for an unknown kind.
pub fn set_kind_private(c: &Connection, owner: &str, kind_id: &str, private: bool) -> rusqlite::Result<bool> {
    if kind(kind_id).is_none() {
        return Ok(false);
    }
    if private {
        c.execute(
            "INSERT OR IGNORE INTO private_kind (owner_user_id, kind) VALUES (?1, ?2)",
            params![owner, kind_id],
        )?;
    } else {
        c.execute(
            "DELETE FROM private_kind WHERE owner_user_id = ?1 AND kind = ?2",
            params![owner, kind_id],
        )?;
    }
    Ok(true)
}

pub fn private_kinds(c: &Connection, owner: &str) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = c.prepare("SELECT kind FROM private_kind WHERE owner_user_id = ?1")?;
    let kinds = stmt.query_map([owner], |r| r.get(0))?.collect();
    kinds
}

pub fn count_people(c: &Connection, owner: &str) -> rusqlite::Result<i64> {
    c.query_row("SELECT count(*) FROM person WHERE owner_user_id = ?1", [owner], |r| r.get(0))
}

/// The owner's own person (the root of their tree), created on first use.
pub fn ensure_self(c: &Connection, owner: &str, name: &str) -> rusqlite::Result<i64> {
    if let Some(id) = c
        .query_row(
            "SELECT id FROM person WHERE owner_user_id = ?1 AND is_self = 1",
            [owner],
            |r| r.get(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    c.execute(
        "INSERT INTO person (owner_user_id, display_name, source_key, is_self) VALUES (?1, ?2, 'self', 1)",
        params![owner, name],
    )?;
    Ok(c.last_insert_rowid())
}

/// Add a person by hand (no contact card). Returns None for an empty or overlong name.
pub fn add_person(c: &Connection, owner: &str, name: &str) -> rusqlite::Result<Option<i64>> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 200 {
        return Ok(None);
    }
    c.execute(
        "INSERT INTO person (owner_user_id, display_name) VALUES (?1, ?2)",
        params![owner, name],
    )?;
    Ok(Some(c.last_insert_rowid()))
}

#[derive(Debug, PartialEq)]
pub enum LinkResult {
    Linked,
    /// The person isn't the owner's.
    NotFound,
    /// Another of the owner's people already has that Immich person (their name).
    AlreadyLinked(String),
}

/// Link a person to an Immich person (a face), or unlink with `None`.
pub fn set_immich_person(
    c: &Connection,
    owner: &str,
    person_id: i64,
    immich_person_id: Option<&str>,
) -> rusqlite::Result<LinkResult> {
    if let Some(iid) = immich_person_id {
        let taken: Option<String> = c
            .query_row(
                "SELECT display_name FROM person WHERE owner_user_id = ?1 AND immich_person_id = ?2 AND id != ?3",
                params![owner, iid, person_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(name) = taken {
            return Ok(LinkResult::AlreadyLinked(name));
        }
    }
    let n = c.execute(
        "UPDATE person SET immich_person_id = ?1, updated_at = datetime('now') WHERE id = ?2 AND owner_user_id = ?3",
        params![immich_person_id, person_id, owner],
    )?;
    Ok(if n == 1 { LinkResult::Linked } else { LinkResult::NotFound })
}

/// How `this` person relates to `other`, from `this` person's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    ParentOf,
    ChildOf,
    PartnerOf,
    SiblingOf,
}

impl Relation {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "parent" => Some(Self::ParentOf),
            "child" => Some(Self::ChildOf),
            "partner" => Some(Self::PartnerOf),
            "sibling" => Some(Self::SiblingOf),
            _ => None,
        }
    }

    /// "is the parent of", etc.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::ParentOf => "parent",
            Self::ChildOf => "child",
            Self::PartnerOf => "partner",
            Self::SiblingOf => "sibling",
        }
    }

    /// The stored row: (person_a, person_b, kind).
    fn row(self, this: i64, other: i64) -> (i64, i64, &'static str) {
        match self {
            Self::ParentOf => (this, other, "parent"),
            Self::ChildOf => (other, this, "parent"),
            Self::PartnerOf => (this.min(other), this.max(other), "partner"),
            Self::SiblingOf => (this.min(other), this.max(other), "sibling"),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum RelResult {
    Added,
    AlreadyThere,
    /// A person isn't the owner's, or both sides are the same person.
    Invalid,
    /// Would make two people each other's parent, or parent and partner/sibling at once.
    Contradicts,
}

pub fn add_relationship(
    c: &Connection,
    owner: &str,
    this: i64,
    relation: Relation,
    other: i64,
) -> rusqlite::Result<RelResult> {
    if this == other {
        return Ok(RelResult::Invalid);
    }
    let owned: i64 = c.query_row(
        "SELECT count(*) FROM person WHERE owner_user_id = ?1 AND id IN (?2, ?3)",
        params![owner, this, other],
        |r| r.get(0),
    )?;
    if owned != 2 {
        return Ok(RelResult::Invalid);
    }
    let (a, b, kind) = relation.row(this, other);
    // Any existing link between the two, in either direction.
    let existing: Vec<(i64, i64, String)> = {
        let mut stmt = c.prepare(
            "SELECT person_a, person_b, kind FROM relationship
              WHERE owner_user_id = ?1 AND ((person_a = ?2 AND person_b = ?3) OR (person_a = ?3 AND person_b = ?2))",
        )?;
        let rows = stmt
            .query_map(params![owner, a, b], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    if existing.iter().any(|(ea, eb, ek)| (*ea, *eb, ek.as_str()) == (a, b, kind)) {
        return Ok(RelResult::AlreadyThere);
    }
    // Two people are either parent/child or (partner and/or sibling), never both.
    let contradicts = existing.iter().any(|(_, _, ek)| ek == "parent" || kind == "parent");
    if contradicts {
        return Ok(RelResult::Contradicts);
    }
    c.execute(
        "INSERT INTO relationship (owner_user_id, person_a, person_b, kind) VALUES (?1, ?2, ?3, ?4)",
        params![owner, a, b, kind],
    )?;
    Ok(RelResult::Added)
}

pub fn delete_relationship(c: &Connection, owner: &str, rel_id: i64) -> rusqlite::Result<bool> {
    Ok(c.execute(
        "DELETE FROM relationship WHERE id = ?1 AND owner_user_id = ?2",
        params![rel_id, owner],
    )? == 1)
}

#[derive(Debug, Clone, PartialEq)]
pub struct RelationshipRow {
    pub id: i64,
    pub person_a: i64,
    pub person_b: i64,
    pub kind: String,
}

impl RelationshipRow {
    /// For a row involving `who`: the other person and how `who` relates to them.
    pub fn from_side(&self, who: i64) -> Option<(i64, Relation)> {
        let (other, mine) = if self.person_a == who {
            (self.person_b, true)
        } else if self.person_b == who {
            (self.person_a, false)
        } else {
            return None;
        };
        let rel = match (self.kind.as_str(), mine) {
            ("parent", true) => Relation::ParentOf,
            ("parent", false) => Relation::ChildOf,
            ("partner", _) => Relation::PartnerOf,
            ("sibling", _) => Relation::SiblingOf,
            _ => return None,
        };
        Some((other, rel))
    }
}

pub fn relationships(c: &Connection, owner: &str) -> rusqlite::Result<Vec<RelationshipRow>> {
    let mut stmt = c.prepare(
        "SELECT id, person_a, person_b, kind FROM relationship WHERE owner_user_id = ?1 ORDER BY id",
    )?;
    let rows = stmt
        .query_map([owner], |r| {
            Ok(RelationshipRow {
                id: r.get(0)?,
                person_a: r.get(1)?,
                person_b: r.get(2)?,
                kind: r.get(3)?,
            })
        })?
        .collect();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const OTHER: &str = "2222bbbb-0000-0000-0000-000000000002";

    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Example;Avery;;;\r\nFN:Avery Example\r\n\
BDAY:2019-04-01\r\nTEL;type=CELL:+1 555 010 0001\r\nEMAIL;type=HOME:avery@example.com\r\nEND:VCARD\r\n";

    fn setup() -> Connection {
        let c = db::open(":memory:").unwrap();
        db::upsert_account(&c, TIM, "Tim", "tim@example.com").unwrap();
        db::upsert_account(&c, OTHER, "Other", "other@example.com").unwrap();
        c
    }

    fn field<'a>(p: &'a PersonView, kind: &str) -> &'a FieldView {
        p.fields.iter().find(|f| f.kind == kind).unwrap()
    }

    #[test]
    fn every_kind_the_parser_emits_is_known() {
        for k in ["name.given", "name.family", "name.middle", "name.prefix", "name.suffix", "name.nickname",
                  "related", "birthday", "phone", "email", "address", "org", "title", "url", "note"] {
            assert!(kind(k).is_some(), "{k} missing from KINDS");
        }
    }

    #[test]
    fn import_creates_then_updates_without_duplicating() {
        let mut c = setup();
        let s = import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        assert_eq!((s.created, s.updated), (1, 0));
        let s = import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        assert_eq!((s.created, s.updated), (0, 1));
        let people = list_people(&c, TIM).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].display_name, "Avery Example");
        assert_eq!(field(&people[0], "birthday").value, "2019-04-01");
        assert_eq!(field(&people[0], "phone").label, "mobile");
    }

    #[test]
    fn private_for_one_person_survives_reimport() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let phone = field(&list_people(&c, TIM).unwrap()[0], "phone").id;
        assert!(set_field_private(&c, TIM, phone, true).unwrap());
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let p = &list_people(&c, TIM).unwrap()[0];
        assert!(field(p, "phone").private_here);
        assert!(field(p, "phone").is_private());
        assert!(!field(p, "email").is_private());
    }

    #[test]
    fn private_for_everyone_covers_every_person_of_that_kind() {
        let mut c = setup();
        let two = format!("{}{}", CARD, CARD.replace("Avery", "Blake"));
        import_cards(&mut c, TIM, &vcard::parse(&two)).unwrap();
        assert!(set_kind_private(&c, TIM, "birthday", true).unwrap());
        for p in list_people(&c, TIM).unwrap() {
            assert!(field(&p, "birthday").private_everywhere, "{}", p.display_name);
            assert!(field(&p, "birthday").is_private());
            assert!(!field(&p, "phone").is_private());
        }
        assert!(private_kinds(&c, TIM).unwrap().contains("birthday"));
        set_kind_private(&c, TIM, "birthday", false).unwrap();
        assert!(list_people(&c, TIM).unwrap().iter().all(|p| !field(p, "birthday").is_private()));
        assert!(!set_kind_private(&c, TIM, "shoe size", true).unwrap(), "unknown kinds are refused");
    }

    #[test]
    fn owners_never_see_or_change_each_others_people() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        assert!(list_people(&c, OTHER).unwrap().is_empty());
        assert_eq!(count_people(&c, OTHER).unwrap(), 0);
        let phone = field(&list_people(&c, TIM).unwrap()[0], "phone").id;
        assert!(!set_field_private(&c, OTHER, phone, true).unwrap());
        assert!(!field(&list_people(&c, TIM).unwrap()[0], "phone").private_here);
        // Private-for-everyone is per owner, too.
        set_kind_private(&c, OTHER, "phone", true).unwrap();
        assert!(!field(&list_people(&c, TIM).unwrap()[0], "phone").is_private());
        // The same card imported by another owner is a separate person.
        import_cards(&mut c, OTHER, &vcard::parse(CARD)).unwrap();
        assert_eq!(count_people(&c, TIM).unwrap(), 1);
        assert_eq!(count_people(&c, OTHER).unwrap(), 1);
    }

    #[test]
    fn summary_counts_skipped_properties_and_nameless_cards() {
        let mut c = setup();
        let text = format!(
            "{}BEGIN:VCARD\r\nVERSION:3.0\r\nPHOTO;ENCODING=b:abc\r\nEND:VCARD\r\n",
            CARD.replace("END:VCARD", "PHOTO;ENCODING=b;type=JPEG:abc\r\nEND:VCARD")
        );
        let s = import_cards(&mut c, TIM, &vcard::parse(&text)).unwrap();
        assert_eq!(s.created, 1);
        assert_eq!(s.skipped_cards, 1);
        assert_eq!(s.ignored.get("PHOTO"), Some(&2));
    }

    #[test]
    fn deleting_an_account_removes_its_people() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        c.execute("DELETE FROM account WHERE immich_user_id = ?1", [TIM]).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM person_field", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn v0_database_with_empty_placeholder_tables_migrates() {
        let path = std::env::temp_dir().join(format!("fb-mig-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(
                "CREATE TABLE person (id INTEGER PRIMARY KEY, display_name TEXT NOT NULL,
                   immich_person_id TEXT UNIQUE, contact_json TEXT NOT NULL DEFAULT '{}');
                 CREATE TABLE relationship (id INTEGER PRIMARY KEY, person_a INTEGER, person_b INTEGER, kind TEXT);",
            )
            .unwrap();
        }
        let c = db::open(path.to_str().unwrap()).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 3);
        let has_owner: i64 = c
            .query_row("SELECT count(*) FROM pragma_table_info('person') WHERE name = 'owner_user_id'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(has_owner, 1);
        drop(c);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v0_database_with_data_is_not_dropped() {
        let path = std::env::temp_dir().join(format!("fb-mig-data-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(
                "CREATE TABLE person (id INTEGER PRIMARY KEY, display_name TEXT NOT NULL);
                 INSERT INTO person (display_name) VALUES ('Someone');",
            )
            .unwrap();
        }
        assert!(db::open(path.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn self_person_is_created_once_and_listed_first() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&c, TIM, "Tim").unwrap();
        assert_eq!(ensure_self(&c, TIM, "Tim").unwrap(), me);
        let people = list_people(&c, TIM).unwrap();
        assert!(people[0].is_self && people[0].id == me);
        assert_eq!(get_person(&c, OTHER, me).unwrap(), None);
    }

    #[test]
    fn immich_links_are_unique_per_owner() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&c, TIM, "Tim").unwrap();
        let avery = list_people(&c, TIM).unwrap()[1].id;
        assert_eq!(set_immich_person(&c, TIM, avery, Some("face-1")).unwrap(), LinkResult::Linked);
        assert_eq!(
            set_immich_person(&c, TIM, me, Some("face-1")).unwrap(),
            LinkResult::AlreadyLinked("Avery Example".into())
        );
        assert_eq!(set_immich_person(&c, OTHER, avery, Some("face-2")).unwrap(), LinkResult::NotFound);
        assert_eq!(get_person(&c, TIM, avery).unwrap().unwrap().immich_person_id.as_deref(), Some("face-1"));
        set_immich_person(&c, TIM, avery, None).unwrap();
        assert_eq!(get_person(&c, TIM, avery).unwrap().unwrap().immich_person_id, None);
    }

    #[test]
    fn relationships_are_stored_once_and_read_from_either_side() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&c, TIM, "Tim").unwrap();
        let kid = list_people(&c, TIM).unwrap()[1].id;
        assert_eq!(add_relationship(&c, TIM, kid, Relation::ChildOf, me).unwrap(), RelResult::Added);
        // The same fact from the other side is already there.
        assert_eq!(add_relationship(&c, TIM, me, Relation::ParentOf, kid).unwrap(), RelResult::AlreadyThere);
        // Can't also be the child's child, partner or sibling.
        assert_eq!(add_relationship(&c, TIM, me, Relation::ChildOf, kid).unwrap(), RelResult::Contradicts);
        assert_eq!(add_relationship(&c, TIM, me, Relation::PartnerOf, kid).unwrap(), RelResult::Contradicts);
        assert_eq!(add_relationship(&c, TIM, me, Relation::SiblingOf, me).unwrap(), RelResult::Invalid);
        assert_eq!(add_relationship(&c, OTHER, me, Relation::ParentOf, kid).unwrap(), RelResult::Invalid);
        let rels = relationships(&c, TIM).unwrap();
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].from_side(me), Some((kid, Relation::ParentOf)));
        assert_eq!(rels[0].from_side(kid), Some((me, Relation::ChildOf)));
        assert!(relationships(&c, OTHER).unwrap().is_empty());
        assert!(!delete_relationship(&c, OTHER, rels[0].id).unwrap());
        assert!(delete_relationship(&c, TIM, rels[0].id).unwrap());
        assert!(relationships(&c, TIM).unwrap().is_empty());
    }

    #[test]
    fn people_can_be_added_by_hand() {
        let c = setup();
        let id = add_person(&c, TIM, "  Robin   Example ").unwrap().unwrap();
        assert_eq!(get_person(&c, TIM, id).unwrap().unwrap().display_name, "Robin Example");
        // Two hand-added people may share a name (no contact card to match on).
        assert!(add_person(&c, TIM, "Robin Example").unwrap().is_some());
        assert_eq!(add_person(&c, TIM, "   ").unwrap(), None);
        assert!(get_person(&c, OTHER, id).unwrap().is_none());
    }

    #[test]
    fn typed_in_details_survive_reimport_and_only_they_can_be_removed() {
        let mut c = setup();
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let p = list_people(&c, TIM).unwrap().into_iter().find(|p| !p.is_self).unwrap();
        let imported = p.fields[0].id;
        let added = add_field(&c, TIM, p.id, "note", "", " Loves trains ").unwrap().unwrap();
        assert_eq!(add_field(&c, TIM, p.id, "shoe-size", "", "9").unwrap(), None, "unknown kind");
        assert_eq!(add_field(&c, TIM, p.id, "custom", " ", "9").unwrap(), None, "Other needs a name");
        assert!(add_field(&c, TIM, p.id, "custom", "Shoe size", "9").unwrap().is_some());
        assert!(add_field(&c, TIM, p.id, "death", "", "2016-03-04").unwrap().is_some());
        assert_eq!(add_field(&c, TIM, p.id, "note", "", "  ").unwrap(), None, "empty value");
        assert_eq!(add_field(&c, OTHER, p.id, "note", "", "x").unwrap(), None, "not their person");
        import_cards(&mut c, TIM, &vcard::parse(CARD)).unwrap();
        let p = get_person(&c, TIM, p.id).unwrap().unwrap();
        let f = p.fields.iter().find(|f| f.id == added).expect("kept on re-import");
        assert_eq!((f.value.as_str(), f.manual), ("Loves trains", true));
        let first_typed = p.fields.iter().position(|f| f.manual).unwrap();
        assert!(p.fields[first_typed..].iter().all(|f| f.manual), "typed-in details come after imported ones");
        assert_eq!(p.fields[first_typed].id, added);
        assert_eq!(delete_field(&c, OTHER, added).unwrap(), None);
        assert_eq!(delete_field(&c, TIM, imported).unwrap(), None, "imported details come from the card");
        assert_eq!(delete_field(&c, TIM, added).unwrap(), Some(p.id));
        assert!(get_person(&c, TIM, p.id).unwrap().unwrap().fields.iter().all(|f| f.id != added));
    }
}
