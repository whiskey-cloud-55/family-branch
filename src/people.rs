//! The people store: each Immich account's own people and their fields, with
//! privacy at two levels (docs/storage.md, "person.md"):
//! - a kind can be private for everyone in the owner's tree (e.g. every Birthday);
//! - a single field can be private for one person (e.g. only Grandma's address).
//! A field is private if either applies. Private fields are never shared.
//!
//! Stored as markdown files (see `store`). Writes hold the store's lock across
//! read-change-write; reads take a fresh look at the files every time, so edits
//! made in another editor show up straight away.

use crate::store::{self, Detail, Family, PersonDoc, Store};
use crate::vcard;
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub type Result<T> = store::Result<T>;

/// What a share can switch on or off as a group (docs/architecture.md, "Sharing").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Names,
    Relationships,
    ContactDetails,
}

pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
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
    /// Ids of the people this import created, in card order.
    pub added: Vec<String>,
}

/// A card's display name and the key that matches it to an earlier import: its vCard UID, else
/// its name. None if it has no usable name.
fn card_key(card: &vcard::Card) -> Option<(String, String)> {
    let display = card.display_name()?;
    let key = match &card.uid {
        Some(uid) => format!("uid:{uid}"),
        None => format!("fn:{}", display.to_lowercase()),
    };
    Some((display, key))
}

/// What importing one card would do, for the review step.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    /// Position in the uploaded cards.
    pub index: usize,
    /// None if the card has no usable name (it can't be imported).
    pub name: Option<String>,
    /// The name of the person it would update, if it matches someone already in the tree.
    pub existing: Option<String>,
    /// Which of phone, email, birthday and address the card has.
    pub has: Vec<&'static str>,
}

/// Describe each card against `owner`'s tree without changing anything.
pub fn plan_import(st: &Store, owner: &str, cards: &[vcard::Card]) -> Result<Vec<ImportRow>> {
    let fam = st.load(owner)?;
    Ok(cards
        .iter()
        .enumerate()
        .map(|(index, card)| {
            let keyed = card_key(card);
            let existing = keyed
                .as_ref()
                .and_then(|(_, key)| fam.people.values().find(|d| d.source.as_deref() == Some(key.as_str())))
                .map(|d| d.name.clone());
            let has = ["phone", "email", "birthday", "address"]
                .into_iter()
                .filter(|k| card.fields.iter().any(|f| f.kind == *k))
                .collect();
            ImportRow { index, name: keyed.map(|(n, _)| n), existing, has }
        })
        .collect())
}

/// Import cards into `owner`'s tree. A card matching an existing person (same vCard
/// UID, or same name when there's no UID) updates that person instead of adding a
/// duplicate: imported details are replaced by the card's, keeping "private" marks
/// on details that are still there; details typed in by the user are kept.
pub fn import_cards(st: &Store, owner: &str, cards: &[vcard::Card]) -> Result<ImportSummary> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    let mut sum = ImportSummary::default();
    let mut changed: BTreeSet<String> = BTreeSet::new();
    for card in cards {
        for s in &card.skipped {
            *sum.ignored.entry(s.clone()).or_default() += 1;
        }
        let Some((display, key)) = card_key(card) else {
            sum.skipped_cards += 1;
            continue;
        };
        let existing = fam.people.iter().find(|(_, d)| d.source.as_deref() == Some(key.as_str())).map(|(id, _)| id.clone());
        let id = match existing {
            Some(id) => {
                sum.updated += 1;
                id
            }
            None => {
                sum.created += 1;
                let id = store::new_person_id(|c| fam.people.contains_key(c));
                fam.people.insert(id.clone(), PersonDoc { source: Some(key), ..Default::default() });
                sum.added.push(id.clone());
                id
            }
        };
        let doc = fam.people.get_mut(&id).expect("just found or added");
        let keep_private: HashSet<(String, String, String)> = doc
            .details
            .iter()
            .filter(|d| d.private && !d.typed)
            .map(|d| (d.kind.clone(), d.label.clone(), d.value.clone()))
            .collect();
        let typed: Vec<Detail> = doc.details.drain(..).filter(|d| d.typed).collect();
        doc.details = card
            .fields
            .iter()
            .map(|f| Detail {
                kind: f.kind.to_string(),
                label: f.label.clone(),
                value: f.value.clone(),
                private: keep_private.contains(&(f.kind.to_string(), f.label.clone(), f.value.clone())),
                typed: false,
            })
            .chain(typed)
            .collect();
        doc.name = display;
        changed.insert(id);
    }
    for id in &changed {
        st.save_person(owner, id, &fam.people[id])?;
    }
    Ok(sum)
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldView {
    /// Position in the person's details (the address used by the edit routes).
    pub id: usize,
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
    pub id: String,
    pub display_name: String,
    /// The Immich person (face) this person is linked to.
    pub immich_person_id: Option<String>,
    /// The account owner: the root of their tree.
    pub is_self: bool,
    pub fields: Vec<FieldView>,
}

fn view(fam: &Family, id: &str, d: &PersonDoc) -> PersonView {
    let private_kinds: HashSet<&str> = fam.tree.private_kinds.iter().map(String::as_str).collect();
    PersonView {
        id: id.to_string(),
        display_name: d.name.clone(),
        immich_person_id: d.immich_person_id.clone().filter(|s| !s.is_empty()),
        is_self: d.me || fam.tree.root.as_deref() == Some(id),
        fields: d
            .details
            .iter()
            .enumerate()
            .map(|(i, f)| FieldView {
                id: i,
                kind: f.kind.clone(),
                label: f.label.clone(),
                value: f.value.clone(),
                private_here: f.private,
                private_everywhere: private_kinds.contains(f.kind.as_str()),
                manual: f.typed,
            })
            .collect(),
    }
}

/// All of `owner`'s people with their fields, as the owner sees them (nothing hidden;
/// each field says whether it's private). The owner's own person comes first.
pub fn list_people(st: &Store, owner: &str) -> Result<Vec<PersonView>> {
    let fam = st.load(owner)?;
    let mut list: Vec<PersonView> = fam.people.iter().map(|(id, d)| view(&fam, id, d)).collect();
    list.sort_by(|a, b| {
        (!a.is_self, a.display_name.to_lowercase(), &a.id).cmp(&(!b.is_self, b.display_name.to_lowercase(), &b.id))
    });
    Ok(list)
}

/// One of `owner`'s people, or None if it isn't theirs.
pub fn get_person(st: &Store, owner: &str, id: &str) -> Result<Option<PersonView>> {
    let fam = st.load(owner)?;
    Ok(fam.people.get(id).map(|d| view(&fam, id, d)))
}

/// Change one person under the write lock. None if they aren't `owner`'s.
fn with_person<T>(st: &Store, owner: &str, id: &str, f: impl FnOnce(&mut PersonDoc) -> Option<T>) -> Result<Option<T>> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    let Some(doc) = fam.people.get_mut(id) else { return Ok(None) };
    let out = f(doc);
    if out.is_some() {
        st.save_person(owner, id, doc)?;
    }
    Ok(out)
}

/// Add a detail typed in by the user. Returns its position, or None if the person
/// isn't `owner`'s, the kind is unknown, or the value is empty.
pub fn add_field(st: &Store, owner: &str, person: &str, kind_id: &str, label: &str, value: &str) -> Result<Option<usize>> {
    let value = value.trim();
    let custom_unnamed = kind_id == "custom" && label.trim().is_empty();
    if kind(kind_id).is_none() || custom_unnamed || value.is_empty() || value.len() > 4000 || label.len() > 100 {
        return Ok(None);
    }
    with_person(st, owner, person, |d| {
        d.details.push(Detail {
            kind: kind_id.to_string(),
            label: label.trim().to_string(),
            value: value.to_string(),
            private: false,
            typed: true,
        });
        Some(d.details.len() - 1)
    })
}

/// Remove a detail the user typed in (imported ones come from the contact card).
pub fn delete_field(st: &Store, owner: &str, person: &str, field: usize) -> Result<bool> {
    Ok(with_person(st, owner, person, |d| {
        (d.details.get(field)?.typed).then(|| {
            d.details.remove(field);
        })
    })?
    .is_some())
}

/// Mark one field private (or not). Returns false if the field isn't `owner`'s.
pub fn set_field_private(st: &Store, owner: &str, person: &str, field: usize, private: bool) -> Result<bool> {
    Ok(with_person(st, owner, person, |d| {
        d.details.get_mut(field).map(|f| f.private = private)
    })?
    .is_some())
}

/// Mark a kind private for everyone in `owner`'s tree (or not). Returns false for an unknown kind.
pub fn set_kind_private(st: &Store, owner: &str, kind_id: &str, private: bool) -> Result<bool> {
    if kind(kind_id).is_none() {
        return Ok(false);
    }
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    let kinds = &mut fam.tree.private_kinds;
    kinds.retain(|k| k != kind_id);
    if private {
        kinds.push(kind_id.to_string());
        kinds.sort();
    }
    st.save_tree(owner, &fam.tree)?;
    Ok(true)
}

pub fn private_kinds(st: &Store, owner: &str) -> Result<HashSet<String>> {
    Ok(st.load(owner)?.tree.private_kinds.into_iter().collect())
}

fn self_id(fam: &Family) -> Option<String> {
    fam.tree
        .root
        .clone()
        .filter(|r| fam.people.contains_key(r))
        .or_else(|| fam.people.iter().find(|(_, d)| d.me).map(|(id, _)| id.clone()))
}

/// The owner's own person (the root of their tree), created on first use.
pub fn ensure_self(st: &Store, owner: &str, name: &str) -> Result<String> {
    if let Some(id) = self_id(&st.load(owner)?) {
        return Ok(id);
    }
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    let id = match self_id(&fam) {
        Some(id) => id,
        None => {
            let id = store::new_person_id(|c| fam.people.contains_key(c));
            let doc = PersonDoc { name: name.to_string(), me: true, ..Default::default() };
            st.save_person(owner, &id, &doc)?;
            id
        }
    };
    if fam.tree.root.as_deref() != Some(id.as_str()) {
        fam.tree.root = Some(id.clone());
        st.save_tree(owner, &fam.tree)?;
    }
    Ok(id)
}

/// What `set_self` did.
#[derive(Debug, PartialEq)]
pub enum SelfChange {
    /// No such person.
    Unknown,
    /// They were already you.
    Already,
    /// Now you. `removed_placeholder`: the empty "you" made at first sign-in was removed.
    Claimed { removed_placeholder: bool },
}

/// "This is me": make `person` the owner's own person, the root of their tree.
/// The previous one stays as an ordinary person, unless it's the empty
/// placeholder created at first sign-in (no details, links, notes, relationships
/// or journal), which is removed so you don't appear twice.
pub fn set_self(st: &Store, owner: &str, person: &str) -> Result<SelfChange> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    if !fam.people.contains_key(person) {
        return Ok(SelfChange::Unknown);
    }
    let previous = self_id(&fam);
    if previous.as_deref() == Some(person) && fam.people[person].me {
        return Ok(SelfChange::Already);
    }
    let others: Vec<String> = fam.people.iter().filter(|(id, d)| d.me && id.as_str() != person).map(|(id, _)| id.clone()).collect();
    for id in &others {
        let d = fam.people.get_mut(id).expect("listed");
        d.me = false;
        st.save_person(owner, id, d)?;
    }
    let d = fam.people.get_mut(person).expect("checked");
    d.me = true;
    st.save_person(owner, person, d)?;
    fam.tree.root = Some(person.to_string());
    st.save_tree(owner, &fam.tree)?;

    let mut removed_placeholder = false;
    if let Some(old) = previous.filter(|o| o != person) {
        let d = &fam.people[&old];
        let mentioned = fam.people.values().any(|o| o.parents.contains(&old) || o.partners.contains(&old) || o.siblings.contains(&old));
        let empty = d.immich_person_id.is_none()
            && d.source.is_none()
            && d.details.is_empty()
            && d.notes.trim().is_empty()
            && d.parents.is_empty()
            && d.partners.is_empty()
            && d.siblings.is_empty()
            && !mentioned
            && st.load_journal(owner, &old)?.is_empty();
        if empty {
            st.delete_person_folder(owner, &old)?;
            removed_placeholder = true;
        }
    }
    Ok(SelfChange::Claimed { removed_placeholder })
}

/// A typed name as details: "Robin" is a first name; the last of several words is the last name
/// and any in between are middle names. Only a starting point: each can be removed.
fn name_details(name: &str) -> Vec<Detail> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let (given, middle, family) = match words[..] {
        [] => return Vec::new(),
        [only] => (only, String::new(), ""),
        [first, ref middle @ .., last] => (first, middle.join(" "), last),
    };
    [("name.given", given), ("name.middle", middle.as_str()), ("name.family", family)]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(kind, value)| Detail { kind: kind.to_string(), value: value.to_string(), typed: true, ..Default::default() })
        .collect()
}

/// Add a person by hand (no contact card), with their name filled in as details. Returns None for an empty or overlong name.
pub fn add_person(st: &Store, owner: &str, name: &str) -> Result<Option<String>> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.len() > 200 {
        return Ok(None);
    }
    let _w = st.lock();
    let fam = st.load(owner)?;
    let id = store::new_person_id(|c| fam.people.contains_key(c));
    st.save_person(owner, &id, &PersonDoc { details: name_details(&name), name, ..Default::default() })?;
    Ok(Some(id))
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
pub fn set_immich_person(st: &Store, owner: &str, person: &str, immich_person_id: Option<&str>) -> Result<LinkResult> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    if let Some(iid) = immich_person_id {
        let taken = fam
            .people
            .iter()
            .find(|(id, d)| id.as_str() != person && d.immich_person_id.as_deref() == Some(iid));
        if let Some((_, d)) = taken {
            return Ok(LinkResult::AlreadyLinked(d.name.clone()));
        }
    }
    let Some(doc) = fam.people.get_mut(person) else { return Ok(LinkResult::NotFound) };
    doc.immich_person_id = immich_person_id.map(str::to_string);
    st.save_person(owner, person, doc)?;
    Ok(LinkResult::Linked)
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

    /// The row this would be: (person_a, person_b, kind).
    fn row(self, this: &str, other: &str) -> (String, String, &'static str) {
        let (lo, hi) = if this <= other { (this, other) } else { (other, this) };
        match self {
            Self::ParentOf => (this.into(), other.into(), "parent"),
            Self::ChildOf => (other.into(), this.into(), "parent"),
            Self::PartnerOf => (lo.into(), hi.into(), "partner"),
            Self::SiblingOf => (lo.into(), hi.into(), "sibling"),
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

/// One relationship, as read from the files: `parent` (person_a is a parent of
/// person_b), or `partner` / `sibling` (person_a < person_b).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RelationshipRow {
    pub person_a: String,
    pub person_b: String,
    pub kind: String,
}

impl RelationshipRow {
    /// For a row involving `who`: the other person and how `who` relates to them.
    pub fn from_side(&self, who: &str) -> Option<(String, Relation)> {
        let (other, mine) = if self.person_a == who {
            (&self.person_b, true)
        } else if self.person_b == who {
            (&self.person_a, false)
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
        Some((other.clone(), rel))
    }
}

/// Every relationship in the tree. Links to people who aren't there (e.g. a
/// hand-edited file naming a removed person) are ignored.
fn rows(fam: &Family) -> Vec<RelationshipRow> {
    let mut out = BTreeSet::new();
    for (id, d) in &fam.people {
        let known = |o: &String| o != id && fam.people.contains_key(o);
        for p in d.parents.iter().filter(|o| known(*o)) {
            out.insert(RelationshipRow { person_a: p.clone(), person_b: id.clone(), kind: "parent".into() });
        }
        for (list, kind) in [(&d.partners, "partner"), (&d.siblings, "sibling")] {
            for o in list.iter().filter(|o| known(*o)) {
                let (a, b) = if id < o { (id, o) } else { (o, id) };
                out.insert(RelationshipRow { person_a: a.clone(), person_b: b.clone(), kind: kind.into() });
            }
        }
    }
    out.into_iter().collect()
}

pub fn relationships(st: &Store, owner: &str) -> Result<Vec<RelationshipRow>> {
    Ok(rows(&st.load(owner)?))
}

fn push_unique(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|x| x == id) {
        list.push(id.to_string());
    }
}

pub fn add_relationship(st: &Store, owner: &str, this: &str, relation: Relation, other: &str) -> Result<RelResult> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    if this == other || !fam.people.contains_key(this) || !fam.people.contains_key(other) {
        return Ok(RelResult::Invalid);
    }
    let (a, b, kind) = relation.row(this, other);
    let existing: Vec<RelationshipRow> = rows(&fam)
        .into_iter()
        .filter(|r| (r.person_a == a && r.person_b == b) || (r.person_a == b && r.person_b == a))
        .collect();
    if existing.iter().any(|r| r.person_a == a && r.person_b == b && r.kind == kind) {
        return Ok(RelResult::AlreadyThere);
    }
    // Two people are either parent/child or (partner and/or sibling), never both.
    if existing.iter().any(|r| r.kind == "parent" || kind == "parent") {
        return Ok(RelResult::Contradicts);
    }
    match relation {
        Relation::ParentOf => push_unique(&mut fam.people.get_mut(other).unwrap().parents, this),
        Relation::ChildOf => push_unique(&mut fam.people.get_mut(this).unwrap().parents, other),
        Relation::PartnerOf => {
            push_unique(&mut fam.people.get_mut(this).unwrap().partners, other);
            push_unique(&mut fam.people.get_mut(other).unwrap().partners, this);
        }
        Relation::SiblingOf => {
            push_unique(&mut fam.people.get_mut(this).unwrap().siblings, other);
            push_unique(&mut fam.people.get_mut(other).unwrap().siblings, this);
        }
    }
    st.save_person(owner, this, &fam.people[this])?;
    st.save_person(owner, other, &fam.people[other])?;
    Ok(RelResult::Added)
}

/// Remove "`this` is the `relation` of `other`". Returns false if there was no such link.
pub fn delete_relationship(st: &Store, owner: &str, this: &str, relation: Relation, other: &str) -> Result<bool> {
    let _w = st.lock();
    let mut fam = st.load(owner)?;
    if !fam.people.contains_key(this) || !fam.people.contains_key(other) {
        return Ok(false);
    }
    #[derive(Clone, Copy)]
    enum List {
        Parents,
        Partners,
        Siblings,
    }
    // Remove `id` from `holder`'s list; true if it was there.
    let mut drop_from = |holder: &str, list: List, id: &str| {
        let d = fam.people.get_mut(holder).unwrap();
        let l = match list {
            List::Parents => &mut d.parents,
            List::Partners => &mut d.partners,
            List::Siblings => &mut d.siblings,
        };
        let before = l.len();
        l.retain(|x| x != id);
        l.len() != before
    };
    let removed = match relation {
        Relation::ParentOf => drop_from(other, List::Parents, this),
        Relation::ChildOf => drop_from(this, List::Parents, other),
        Relation::PartnerOf => drop_from(this, List::Partners, other) | drop_from(other, List::Partners, this),
        Relation::SiblingOf => drop_from(this, List::Siblings, other) | drop_from(other, List::Siblings, this),
    };
    if removed {
        st.save_person(owner, this, &fam.people[this])?;
        st.save_person(owner, other, &fam.people[other])?;
    }
    Ok(removed)
}

/// Give every person whose id isn't a GUID (early trees used name-based ids like
/// `avery-example-7f3a`) a new GUID, rewriting every link to them. Runs at start;
/// each tree is swapped in one step. Returns how many people were renamed.
pub fn upgrade_ids_to_guids(st: &Store) -> Result<usize> {
    let _w = st.lock();
    let mut renamed = 0;
    for owner in st.owners()? {
        let fam = st.load(&owner)?;
        if fam.people.keys().all(|id| store::is_guid(id)) {
            continue;
        }
        let mut new_ids: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        for id in fam.people.keys() {
            if !store::is_guid(id) {
                let fresh = store::new_person_id(|c| fam.people.contains_key(c) || new_ids.values().any(|v| v == c));
                new_ids.insert(id.clone(), fresh);
            }
        }
        let map = |id: &String| new_ids.get(id).cloned().unwrap_or_else(|| id.clone());
        let mut out = Family { tree: fam.tree.clone(), people: Default::default() };
        out.tree.root = fam.tree.root.as_ref().map(map);
        for (id, d) in &fam.people {
            let mut d = d.clone();
            for list in [&mut d.parents, &mut d.partners, &mut d.siblings] {
                *list = list.iter().map(map).collect();
            }
            out.people.insert(map(id), d);
        }
        st.replace_family(&owner, &out, &new_ids)?;
        renamed += new_ids.len();
    }
    Ok(renamed)
}

/// One-time move from the old SQLite tables (schema v3) into markdown files, for
/// every account whose tree folder doesn't exist yet. Returns people written.
pub fn move_from_sqlite(c: &rusqlite::Connection, st: &Store) -> Result<usize> {
    let sql = |e: rusqlite::Error| store::StoreError(format!("reading old people tables: {e}"));
    let has_people: i64 = c
        .query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'person'", [], |r| r.get(0))
        .map_err(sql)?;
    if has_people == 0 {
        return Ok(0);
    }
    let owners: Vec<String> = {
        let mut stmt = c.prepare("SELECT DISTINCT owner_user_id FROM person").map_err(sql)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(sql)?.collect::<std::result::Result<_, _>>().map_err(sql)?;
        rows
    };
    let mut written = 0;
    for owner in owners {
        if st.exists(&owner) {
            continue;
        }
        let mut fam = Family::default();
        let mut ids: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
        let mut stmt = c
            .prepare("SELECT id, display_name, immich_person_id, source_key, is_self FROM person WHERE owner_user_id = ?1 ORDER BY id")
            .map_err(sql)?;
        let people: Vec<(i64, String, Option<String>, Option<String>, bool)> = stmt
            .query_map([&owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(sql)?
            .collect::<std::result::Result<_, _>>()
            .map_err(sql)?;
        for (old, name, iid, source, is_self) in people {
            let id = store::new_person_id(|x| fam.people.contains_key(x));
            let source = source.filter(|s| s != "self");
            fam.people.insert(id.clone(), PersonDoc { name, me: is_self, immich_person_id: iid, source, ..Default::default() });
            if is_self {
                fam.tree.root = Some(id.clone());
            }
            ids.insert(old, id);
        }
        let mut stmt = c
            .prepare(
                "SELECT f.person_id, f.kind, f.label, f.value, f.private, f.manual FROM person_field f
                   JOIN person p ON p.id = f.person_id WHERE p.owner_user_id = ?1 ORDER BY f.person_id, f.position, f.id",
            )
            .map_err(sql)?;
        let fields: Vec<(i64, String, String, String, bool, bool)> = stmt
            .query_map([&owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .map_err(sql)?
            .collect::<std::result::Result<_, _>>()
            .map_err(sql)?;
        for (pid, kind, label, value, private, typed) in fields {
            if let Some(d) = ids.get(&pid).and_then(|id| fam.people.get_mut(id)) {
                d.details.push(Detail { kind, label, value, private, typed });
            }
        }
        let mut stmt = c
            .prepare("SELECT person_a, person_b, kind FROM relationship WHERE owner_user_id = ?1 ORDER BY id")
            .map_err(sql)?;
        let rels: Vec<(i64, i64, String)> = stmt
            .query_map([&owner], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(sql)?
            .collect::<std::result::Result<_, _>>()
            .map_err(sql)?;
        for (a, b, kind) in rels {
            let (Some(a), Some(b)) = (ids.get(&a).cloned(), ids.get(&b).cloned()) else { continue };
            match kind.as_str() {
                "parent" => push_unique(&mut fam.people.get_mut(&b).unwrap().parents, &a),
                "partner" | "sibling" => {
                    for (x, y) in [(&a, &b), (&b, &a)] {
                        let d = fam.people.get_mut(x).unwrap();
                        push_unique(if kind == "partner" { &mut d.partners } else { &mut d.siblings }, y);
                    }
                }
                _ => {}
            }
        }
        let mut stmt = c.prepare("SELECT kind FROM private_kind WHERE owner_user_id = ?1 ORDER BY kind").map_err(sql)?;
        fam.tree.private_kinds = stmt
            .query_map([&owner], |r| r.get(0))
            .map_err(sql)?
            .collect::<std::result::Result<_, _>>()
            .map_err(sql)?;
        st.create_family(&owner, &fam)?;
        written += fam.people.len();
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use rusqlite::Connection;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const OTHER: &str = "2222bbbb-0000-0000-0000-000000000002";

    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Example;Avery;;;\r\nFN:Avery Example\r\n\
BDAY:2019-04-01\r\nTEL;type=CELL:+1 555 010 0001\r\nEMAIL;type=HOME:avery@example.com\r\nEND:VCARD\r\n";

    fn setup(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("fb-people-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::new(dir).unwrap()
    }

    fn field<'a>(p: &'a PersonView, kind: &str) -> &'a FieldView {
        p.fields.iter().find(|f| f.kind == kind).unwrap()
    }

    fn avery(st: &Store, owner: &str) -> PersonView {
        list_people(st, owner).unwrap().into_iter().find(|p| p.display_name == "Avery Example").unwrap()
    }

    #[test]
    fn every_kind_the_parser_emits_is_known() {
        for k in ["name.given", "name.family", "name.middle", "name.prefix", "name.suffix", "name.nickname",
                  "related", "birthday", "phone", "email", "address", "org", "title", "url", "note"] {
            assert!(kind(k).is_some(), "{k} missing from KINDS");
        }
    }

    #[test]
    fn plan_import_describes_cards_without_changing_anything() {
        let st = setup("plan");
        let first = import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        assert_eq!(first.added.len(), 1);
        let robin = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Robin Sample\r\nEMAIL:r@example.com\r\nEND:VCARD\r\n";
        let nameless = "BEGIN:VCARD\r\nVERSION:3.0\r\nTEL:+1 555 010 0002\r\nEND:VCARD\r\n";
        let cards = vcard::parse(&format!("{CARD}{robin}{nameless}"));
        let rows = plan_import(&st, TIM, &cards).unwrap();
        assert_eq!(rows.len(), 3);
        // Avery is already there (updates her); the card lists what it holds.
        assert_eq!((rows[0].name.as_deref(), rows[0].existing.as_deref()), (Some("Avery Example"), Some("Avery Example")));
        assert_eq!(rows[0].has, ["phone", "email", "birthday"]);
        // Robin is new, a card with no name can't be imported.
        assert_eq!((rows[1].name.as_deref(), rows[1].existing.as_deref(), rows[1].has.as_slice()), (Some("Robin Sample"), None, ["email"].as_slice()));
        assert_eq!(rows[2].name, None);
        assert_eq!(rows.iter().map(|r| r.index).collect::<Vec<_>>(), [0, 1, 2]);
        // Nothing changed, and the created id is the real person.
        let people = list_people(&st, TIM).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].id, first.added[0]);
    }

    #[test]
    fn import_creates_then_updates_without_duplicating() {
        let st = setup("import");
        let s = import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        assert_eq!((s.created, s.updated), (1, 0));
        let s = import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        assert_eq!((s.created, s.updated), (0, 1));
        let people = list_people(&st, TIM).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].display_name, "Avery Example");
        assert!(store::is_guid(&people[0].id));
        assert_eq!(field(&people[0], "birthday").value, "2019-04-01");
        assert_eq!(field(&people[0], "phone").label, "mobile");
    }

    #[test]
    fn private_for_one_person_survives_reimport() {
        let st = setup("private1");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let p = avery(&st, TIM);
        assert!(set_field_private(&st, TIM, &p.id, field(&p, "phone").id, true).unwrap());
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let p = avery(&st, TIM);
        assert!(field(&p, "phone").private_here);
        assert!(field(&p, "phone").is_private());
        assert!(!field(&p, "email").is_private());
    }

    #[test]
    fn private_for_everyone_covers_every_person_of_that_kind() {
        let st = setup("privateall");
        let two = format!("{}{}", CARD, CARD.replace("Avery", "Blake"));
        import_cards(&st, TIM, &vcard::parse(&two)).unwrap();
        assert!(set_kind_private(&st, TIM, "birthday", true).unwrap());
        for p in list_people(&st, TIM).unwrap() {
            assert!(field(&p, "birthday").private_everywhere, "{}", p.display_name);
            assert!(field(&p, "birthday").is_private());
            assert!(!field(&p, "phone").is_private());
        }
        assert!(private_kinds(&st, TIM).unwrap().contains("birthday"));
        set_kind_private(&st, TIM, "birthday", false).unwrap();
        assert!(list_people(&st, TIM).unwrap().iter().all(|p| !field(p, "birthday").is_private()));
        assert!(!set_kind_private(&st, TIM, "shoe size", true).unwrap(), "unknown kinds are refused");
    }

    #[test]
    fn owners_never_see_or_change_each_others_people() {
        let st = setup("owners");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        assert!(list_people(&st, OTHER).unwrap().is_empty());
        let p = avery(&st, TIM);
        assert!(!set_field_private(&st, OTHER, &p.id, field(&p, "phone").id, true).unwrap());
        assert!(!field(&avery(&st, TIM), "phone").private_here);
        // Private-for-everyone is per owner, too.
        set_kind_private(&st, OTHER, "phone", true).unwrap();
        assert!(!field(&avery(&st, TIM), "phone").is_private());
        // The same card imported by another owner is a separate person.
        import_cards(&st, OTHER, &vcard::parse(CARD)).unwrap();
        assert_eq!(list_people(&st, TIM).unwrap().len(), 1);
        assert_eq!(list_people(&st, OTHER).unwrap().len(), 1);
    }

    #[test]
    fn summary_counts_skipped_properties_and_nameless_cards() {
        let st = setup("summary");
        let text = format!(
            "{}BEGIN:VCARD\r\nVERSION:3.0\r\nPHOTO;ENCODING=b:abc\r\nEND:VCARD\r\n",
            CARD.replace("END:VCARD", "PHOTO;ENCODING=b;type=JPEG:abc\r\nEND:VCARD")
        );
        let s = import_cards(&st, TIM, &vcard::parse(&text)).unwrap();
        assert_eq!(s.created, 1);
        assert_eq!(s.skipped_cards, 1);
        assert_eq!(s.ignored.get("PHOTO"), Some(&2));
    }

    #[test]
    fn self_person_is_created_once_and_listed_first() {
        let st = setup("self");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&st, TIM, "Tim").unwrap();
        assert_eq!(ensure_self(&st, TIM, "Tim").unwrap(), me);
        let people = list_people(&st, TIM).unwrap();
        assert!(people[0].is_self && people[0].id == me);
        assert_eq!(get_person(&st, OTHER, &me).unwrap(), None);
    }

    #[test]
    fn immich_links_are_unique_per_owner() {
        let st = setup("links");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&st, TIM, "Tim").unwrap();
        let avery = avery(&st, TIM).id;
        assert_eq!(set_immich_person(&st, TIM, &avery, Some("face-1")).unwrap(), LinkResult::Linked);
        assert_eq!(
            set_immich_person(&st, TIM, &me, Some("face-1")).unwrap(),
            LinkResult::AlreadyLinked("Avery Example".into())
        );
        assert_eq!(set_immich_person(&st, OTHER, &avery, Some("face-2")).unwrap(), LinkResult::NotFound);
        assert_eq!(get_person(&st, TIM, &avery).unwrap().unwrap().immich_person_id.as_deref(), Some("face-1"));
        set_immich_person(&st, TIM, &avery, None).unwrap();
        assert_eq!(get_person(&st, TIM, &avery).unwrap().unwrap().immich_person_id, None);
    }

    #[test]
    fn relationships_are_stored_once_and_read_from_either_side() {
        let st = setup("rels");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let me = ensure_self(&st, TIM, "Tim").unwrap();
        let kid = avery(&st, TIM).id;
        assert_eq!(add_relationship(&st, TIM, &kid, Relation::ChildOf, &me).unwrap(), RelResult::Added);
        // The same fact from the other side is already there.
        assert_eq!(add_relationship(&st, TIM, &me, Relation::ParentOf, &kid).unwrap(), RelResult::AlreadyThere);
        // Can't also be the child's child, partner or sibling.
        assert_eq!(add_relationship(&st, TIM, &me, Relation::ChildOf, &kid).unwrap(), RelResult::Contradicts);
        assert_eq!(add_relationship(&st, TIM, &me, Relation::PartnerOf, &kid).unwrap(), RelResult::Contradicts);
        assert_eq!(add_relationship(&st, TIM, &me, Relation::SiblingOf, &me).unwrap(), RelResult::Invalid);
        assert_eq!(add_relationship(&st, OTHER, &me, Relation::ParentOf, &kid).unwrap(), RelResult::Invalid);
        let rels = relationships(&st, TIM).unwrap();
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].from_side(&me), Some((kid.clone(), Relation::ParentOf)));
        assert_eq!(rels[0].from_side(&kid), Some((me.clone(), Relation::ChildOf)));
        // Stored in the child's file.
        assert_eq!(st.load(TIM).unwrap().people[&kid].parents, [me.clone()]);
        assert!(relationships(&st, OTHER).unwrap().is_empty());
        assert!(!delete_relationship(&st, OTHER, &me, Relation::ParentOf, &kid).unwrap());
        assert!(delete_relationship(&st, TIM, &me, Relation::ParentOf, &kid).unwrap());
        assert!(relationships(&st, TIM).unwrap().is_empty());
    }

    #[test]
    fn partners_count_from_either_file() {
        let st = setup("partners");
        let a = add_person(&st, TIM, "Sam Sample").unwrap().unwrap();
        let b = add_person(&st, TIM, "Jo Sample").unwrap().unwrap();
        assert_eq!(add_relationship(&st, TIM, &a, Relation::PartnerOf, &b).unwrap(), RelResult::Added);
        let fam = st.load(TIM).unwrap();
        assert_eq!(fam.people[&a].partners, [b.clone()]);
        assert_eq!(fam.people[&b].partners, [a.clone()]);
        // A hand edit that removes one side still leaves them partners.
        let mut doc = fam.people[&b].clone();
        doc.partners.clear();
        st.save_person(TIM, &b, &doc).unwrap();
        assert_eq!(relationships(&st, TIM).unwrap().len(), 1);
        assert!(delete_relationship(&st, TIM, &b, Relation::PartnerOf, &a).unwrap());
        assert!(relationships(&st, TIM).unwrap().is_empty());
    }

    #[test]
    fn people_can_be_added_by_hand() {
        let st = setup("byhand");
        let id = add_person(&st, TIM, "  Robin   Example ").unwrap().unwrap();
        assert_eq!(get_person(&st, TIM, &id).unwrap().unwrap().display_name, "Robin Example");
        // Their name is filled in as details they can change.
        let names = |typed: &str| {
            let id = add_person(&st, TIM, typed).unwrap().unwrap();
            let p = get_person(&st, TIM, &id).unwrap().unwrap();
            assert!(p.fields.iter().all(|f| f.manual));
            p.fields.into_iter().map(|f| (f.kind, f.value)).collect::<Vec<_>>()
        };
        let pair = |kind: &str, value: &str| (kind.to_string(), value.to_string());
        assert_eq!(names("Genevieve"), [pair("name.given", "Genevieve")]);
        assert_eq!(names("Robin Sample"), [pair("name.given", "Robin"), pair("name.family", "Sample")]);
        assert_eq!(names("Avery Lee Ann Sample"), [pair("name.given", "Avery"), pair("name.middle", "Lee Ann"), pair("name.family", "Sample")]);
        // Two hand-added people may share a name (no contact card to match on).
        let id2 = add_person(&st, TIM, "Robin Example").unwrap().unwrap();
        assert_ne!(id, id2);
        assert_eq!(add_person(&st, TIM, "   ").unwrap(), None);
        assert!(get_person(&st, OTHER, &id).unwrap().is_none());
    }

    #[test]
    fn typed_in_details_survive_reimport_and_only_they_can_be_removed() {
        let st = setup("typed");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let p = avery(&st, TIM);
        let added = add_field(&st, TIM, &p.id, "note", "", " Loves trains ").unwrap().unwrap();
        assert_eq!(add_field(&st, TIM, &p.id, "shoe-size", "", "9").unwrap(), None, "unknown kind");
        assert_eq!(add_field(&st, TIM, &p.id, "custom", " ", "9").unwrap(), None, "Other needs a name");
        assert!(add_field(&st, TIM, &p.id, "custom", "Shoe size", "9").unwrap().is_some());
        assert!(add_field(&st, TIM, &p.id, "death", "", "2016-03-04").unwrap().is_some());
        assert_eq!(add_field(&st, TIM, &p.id, "note", "", "  ").unwrap(), None, "empty value");
        assert_eq!(add_field(&st, OTHER, &p.id, "note", "", "x").unwrap(), None, "not their person");
        import_cards(&st, TIM, &vcard::parse(CARD)).unwrap();
        let p = avery(&st, TIM);
        let first_typed = p.fields.iter().position(|f| f.manual).unwrap();
        assert!(p.fields[first_typed..].iter().all(|f| f.manual), "typed-in details come after imported ones");
        assert_eq!((p.fields[first_typed].value.as_str(), first_typed), ("Loves trains", added));
        assert!(!delete_field(&st, OTHER, &p.id, added).unwrap());
        assert!(!delete_field(&st, TIM, &p.id, 0).unwrap(), "imported details come from the card");
        assert!(delete_field(&st, TIM, &p.id, added).unwrap());
        assert!(avery(&st, TIM).fields.iter().all(|f| f.value != "Loves trains"));
    }

    #[test]
    fn old_sqlite_people_move_into_markdown() {
        let st = setup("move");
        let c = db::open(":memory:").unwrap();
        db::upsert_account(&c, TIM, "Tim", "tim@example.com").unwrap();
        c.execute_batch(&format!(
            "INSERT INTO person (id, owner_user_id, display_name, source_key, is_self) VALUES (1, '{TIM}', 'Tim', 'self', 1);
             INSERT INTO person (id, owner_user_id, display_name, immich_person_id, source_key) VALUES (2, '{TIM}', 'Avery Example', 'aaaa-1111', 'uid:x');
             INSERT INTO person_field (person_id, kind, label, value, position, private, manual) VALUES (2, 'birthday', '', '2019-04-01', 0, 1, 0);
             INSERT INTO person_field (person_id, kind, label, value, position, private, manual) VALUES (2, 'note', '', 'Hi', 1000, 0, 1);
             INSERT INTO relationship (owner_user_id, person_a, person_b, kind) VALUES ('{TIM}', 1, 2, 'parent');
             INSERT INTO private_kind (owner_user_id, kind) VALUES ('{TIM}', 'phone');"
        ))
        .unwrap();
        assert_eq!(move_from_sqlite(&c, &st).unwrap(), 2);
        let me = ensure_self(&st, TIM, "Tim").unwrap();
        assert!(store::is_guid(&me));
        let a = avery(&st, TIM);
        assert_eq!(a.immich_person_id.as_deref(), Some("aaaa-1111"));
        assert!(field(&a, "birthday").private_here && field(&a, "note").manual);
        assert_eq!(relationships(&st, TIM).unwrap()[0].from_side(&me), Some((a.id.clone(), Relation::ParentOf)));
        assert!(private_kinds(&st, TIM).unwrap().contains("phone"));
        // Never twice: the tree folder exists now.
        assert_eq!(move_from_sqlite(&c, &st).unwrap(), 0);
        // Re-importing the contact still matches the moved person.
        assert_eq!(import_cards(&st, TIM, &vcard::parse(&CARD.replace("END:VCARD", "UID:x\r\nEND:VCARD"))).unwrap().updated, 1);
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
    fn name_based_ids_are_renamed_to_guids_keeping_links_and_notes() {
        let st = setup("guids");
        let mut fam = Family::default();
        fam.tree.root = Some("tim-0001".into());
        fam.people.insert("tim-0001".into(), PersonDoc { name: "Tim".into(), me: true, ..Default::default() });
        fam.people.insert(
            "avery-example-0a0b".into(),
            PersonDoc { name: "Avery Example".into(), parents: vec!["tim-0001".into()], notes: "Loves trains.\n".into(), ..Default::default() },
        );
        st.create_family(TIM, &fam).unwrap();
        let story = store::EntryDoc { date: "2026-07-04".into(), story: "Fireworks.".into(), ..Default::default() };
        let entry = store::new_person_id(|_| false);
        st.save_entry(TIM, "avery-example-0a0b", &entry, &story).unwrap();
        assert_eq!(upgrade_ids_to_guids(&st).unwrap(), 2);
        assert_eq!(upgrade_ids_to_guids(&st).unwrap(), 0, "only once");
        let fam = st.load(TIM).unwrap();
        assert!(fam.people.keys().all(|id| store::is_guid(id)));
        let me = ensure_self(&st, TIM, "Tim").unwrap();
        assert_eq!(fam.tree.root.as_deref(), Some(me.as_str()));
        let a = avery(&st, TIM);
        assert_eq!(fam.people[&a.id].parents, [me.clone()]);
        assert_eq!(fam.people[&a.id].notes, "Loves trains.\n");
        assert_eq!(relationships(&st, TIM).unwrap().len(), 1);
        assert_eq!(st.get_entry(TIM, &a.id, &entry).unwrap(), Some(story), "journal moves with the person");
    }

    #[test]
    fn claiming_me_moves_the_root_and_drops_an_empty_placeholder() {
        let st = setup("claim");
        let placeholder = ensure_self(&st, TIM, "Tim").unwrap();
        import_cards(&st, TIM, &crate::vcard::parse(CARD)).unwrap();
        let a = avery(&st, TIM);
        assert_eq!(set_self(&st, TIM, "nobody").unwrap(), SelfChange::Unknown);
        assert_eq!(set_self(&st, TIM, &a.id).unwrap(), SelfChange::Claimed { removed_placeholder: true });
        assert_eq!(ensure_self(&st, TIM, "Tim").unwrap(), a.id, "no new placeholder");
        let list = list_people(&st, TIM).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_self);
        assert!(get_person(&st, TIM, &placeholder).unwrap().is_none());
        assert_eq!(set_self(&st, TIM, &a.id).unwrap(), SelfChange::Already);

        // Someone with anything in their file stays, as an ordinary person.
        let other = add_person(&st, TIM, "Blake Example").unwrap().unwrap();
        assert_eq!(set_self(&st, TIM, &other).unwrap(), SelfChange::Claimed { removed_placeholder: false });
        let list = list_people(&st, TIM).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list.iter().filter(|p| p.is_self).map(|p| p.id.as_str()).collect::<Vec<_>>(), [other.as_str()]);
    }
}
