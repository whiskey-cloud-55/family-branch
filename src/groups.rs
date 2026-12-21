//! Sharing groups, like Google+ circles (docs/architecture.md, "Sharing";
//! storage in docs/storage.md). Each account keeps its groups in `groups.md` (see `store`). A member is
//! either an Immich account on this server, who signs in to see what's shared, or
//! a relative without one, who gets a private link (`db::create_share_link`).
//! Journal entries list the groups that can read them; none means only the owner.
//! A group can also see the whole tree and, separately, contact details
//! (`Access`); private fields are never shown to anyone but the owner.

use crate::journal::{self, EntryView};
use crate::people::{self, Category, FieldView, PersonView};
use crate::store::{self, EntryDoc, GroupDoc, MemberDoc, Result, Store};
use std::collections::HashSet;

const NAME_MAX: usize = 80;

fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_MAX).collect()
}

fn taken(groups: &[GroupDoc], id: &str) -> bool {
    groups.iter().any(|g| g.id == id || g.members.iter().any(|m| m.id == id))
}

pub fn list(st: &Store, owner: &str) -> Result<Vec<GroupDoc>> {
    Ok(st.load_groups(owner)?.groups)
}

/// A new, empty group. None if the name is blank.
pub fn create(st: &Store, owner: &str, name: &str) -> Result<Option<String>> {
    let name = tidy(name);
    if name.is_empty() {
        return Ok(None);
    }
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let id = store::new_person_id(|c| taken(&doc.groups, c));
    doc.groups.push(GroupDoc { id: id.clone(), name, ..Default::default() });
    st.save_groups(owner, &doc)?;
    Ok(Some(id))
}

pub fn rename(st: &Store, owner: &str, group: &str, name: &str) -> Result<bool> {
    let name = tidy(name);
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let Some(g) = doc.groups.iter_mut().find(|g| g.id == group) else { return Ok(false) };
    if name.is_empty() {
        return Ok(false);
    }
    g.name = name;
    st.save_groups(owner, &doc)?;
    Ok(true)
}

/// Remove a group. Returns its members (so their links can be turned off), or
/// None if there was no such group. Entries that listed it simply stop being
/// shared with it.
pub fn delete(st: &Store, owner: &str, group: &str) -> Result<Option<Vec<MemberDoc>>> {
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let Some(i) = doc.groups.iter().position(|g| g.id == group) else { return Ok(None) };
    let g = doc.groups.remove(i);
    st.save_groups(owner, &doc)?;
    Ok(Some(g.members))
}

#[derive(Debug, PartialEq)]
pub enum Added {
    /// The new member's id.
    Member(String),
    /// That Immich account is already in the group.
    Already,
    NoGroup,
    /// A blank name, or adding yourself.
    Invalid,
}

/// Add an Immich account (someone who has signed in to Family Branch).
pub fn add_user(st: &Store, owner: &str, group: &str, user_id: &str, name: &str) -> Result<Added> {
    if user_id == owner || !crate::immich::valid_id(user_id) {
        return Ok(Added::Invalid);
    }
    add(st, owner, group, MemberDoc { id: String::new(), name: tidy(name), user: Some(user_id.to_string()), person: None })
}

/// Add a relative without an account; they'll need a link.
pub fn add_relative(st: &Store, owner: &str, group: &str, name: &str) -> Result<Added> {
    add(st, owner, group, MemberDoc { id: String::new(), name: tidy(name), user: None, person: None })
}

fn add(st: &Store, owner: &str, group: &str, mut m: MemberDoc) -> Result<Added> {
    if m.name.is_empty() {
        return Ok(Added::Invalid);
    }
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let id = store::new_person_id(|c| taken(&doc.groups, c));
    let Some(g) = doc.groups.iter_mut().find(|g| g.id == group) else { return Ok(Added::NoGroup) };
    if m.user.is_some() && g.members.iter().any(|x| x.user == m.user) {
        return Ok(Added::Already);
    }
    m.id = id.clone();
    g.members.push(m);
    st.save_groups(owner, &doc)?;
    Ok(Added::Member(id))
}

/// Take someone out of a group. The removed member, if there was one.
pub fn remove_member(st: &Store, owner: &str, group: &str, member: &str) -> Result<Option<MemberDoc>> {
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let Some(g) = doc.groups.iter_mut().find(|g| g.id == group) else { return Ok(None) };
    let Some(i) = g.members.iter().position(|m| m.id == member) else { return Ok(None) };
    let m = g.members.remove(i);
    st.save_groups(owner, &doc)?;
    Ok(Some(m))
}

/// A link-only member and their group.
pub fn find_member<'a>(groups: &'a [GroupDoc], member: &str) -> Option<(&'a GroupDoc, &'a MemberDoc)> {
    groups.iter().find_map(|g| g.members.iter().find(|m| m.id == member).map(|m| (g, m)))
}

/// Who is looking at someone else's tree.
#[derive(Debug, Clone, Copy)]
pub enum Viewer<'a> {
    /// A signed-in Immich account.
    User(&'a str),
    /// A link-only member, by member id.
    Member(&'a str),
}

/// The groups this viewer is in.
pub fn groups_of<'a>(groups: &'a [GroupDoc], viewer: Viewer) -> HashSet<&'a str> {
    groups
        .iter()
        .filter(|g| {
            g.members.iter().any(|m| match viewer {
                Viewer::User(u) => m.user.as_deref() == Some(u),
                Viewer::Member(id) => m.id == id && m.user.is_none(),
            })
        })
        .map(|g| g.id.as_str())
        .collect()
}

/// Whether an entry is shared with any of these groups.
pub fn shared_with_any(e: &EntryDoc, groups: &HashSet<&str>) -> bool {
    e.shared_with.iter().any(|g| groups.contains(g.as_str()))
}

/// The groups ticked on a form that exist, each once, in the owner's order.
pub fn audience(groups: &[GroupDoc], picked: &[String]) -> Vec<String> {
    groups.iter().filter(|g| picked.iter().any(|p| p == &g.id)).map(|g| g.id.clone()).collect()
}

/// Entries from one owner that this viewer may read, newest first.
pub fn visible(st: &Store, owner: &str, viewer: Viewer) -> Result<Vec<EntryView>> {
    let groups = list(st, owner)?;
    let mine = groups_of(&groups, viewer);
    if mine.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<EntryView> = journal::entries(st, owner, None)?.into_iter().filter(|e| shared_with_any(&e.doc, &mine)).collect();
    out.reverse();
    Ok(out)
}

/// Everything other accounts share with this signed-in user: (owner, entry), newest first.
pub fn shared_with_user(st: &Store, user: &str) -> Result<Vec<(String, EntryView)>> {
    let mut out = Vec::new();
    for owner in st.owners()? {
        if owner == user {
            continue;
        }
        for e in visible(st, &owner, Viewer::User(user))? {
            out.push((owner.clone(), e));
        }
    }
    out.sort_by(|a, b| b.1.doc.date.cmp(&a.1.doc.date).then(a.1.doc.title.cmp(&b.1.doc.title)).then(a.1.id.cmp(&b.1.id)));
    Ok(out)
}

/// Whether this viewer may see this Immich photo of the owner's: it must be in
/// an entry shared with them.
pub fn may_see_photo(st: &Store, owner: &str, viewer: Viewer, asset: &str) -> Result<bool> {
    Ok(visible(st, owner, viewer)?.iter().any(|e| e.doc.photos.iter().any(|p| p == asset)))
}

/// What a group sees besides the stories ticked for it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shares {
    pub tree: bool,
    pub details: bool,
    pub calendar: bool,
}

/// Switch the tree, contact details and birthday calendar on or off for a group.
/// False if there's no such group.
pub fn set_shares(st: &Store, owner: &str, group: &str, sh: Shares) -> Result<bool> {
    let _w = st.lock();
    let mut doc = st.load_groups(owner)?;
    let Some(g) = doc.groups.iter_mut().find(|g| g.id == group) else { return Ok(false) };
    g.tree = sh.tree;
    g.details = sh.details;
    g.calendar = sh.calendar;
    st.save_groups(owner, &doc)?;
    Ok(true)
}

/// What of an owner's people a viewer may see, from every group they're in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Access {
    /// Names, relationships and faces of everyone in the tree.
    pub tree: bool,
    /// Contact details (and names), without relationships or faces unless `tree`.
    pub details: bool,
    /// A birthday calendar to subscribe to (names and birthdays only).
    pub calendar: bool,
}

impl Access {
    /// Whether any of the owner's people pages are open to them.
    pub fn any(self) -> bool {
        self.tree || self.details
    }

    /// Whether anything besides stories is shared with them.
    pub fn anything(self) -> bool {
        self.any() || self.calendar
    }
}

pub fn access(groups: &[GroupDoc], viewer: Viewer) -> Access {
    let mine = groups_of(groups, viewer);
    let mut a = Access::default();
    for g in groups.iter().filter(|g| mine.contains(g.id.as_str())) {
        a.tree |= g.tree;
        a.details |= g.details;
        a.calendar |= g.calendar;
    }
    a
}

/// Who this viewer is in the owner's tree, as the owner set it on one of their
/// memberships in a group with the calendar on (the first one set wins).
pub fn calendar_person(groups: &[GroupDoc], viewer: Viewer) -> Option<String> {
    groups.iter().filter(|g| g.calendar).flat_map(|g| &g.members).find_map(|m| {
        let me = match viewer {
            Viewer::User(u) => m.user.as_deref() == Some(u),
            Viewer::Member(id) => m.id == id && m.user.is_none(),
        };
        me.then(|| m.person.clone()).flatten()
    })
}

/// Say who a member is in your tree (None: not in it). False if there's no such
/// member, or the person isn't in `owner`'s tree.
pub fn set_member_person(st: &Store, owner: &str, group: &str, member: &str, person: Option<&str>) -> Result<bool> {
    let _w = st.lock();
    if let Some(p) = person {
        if !st.load(owner)?.people.contains_key(p) {
            return Ok(false);
        }
    }
    let mut doc = st.load_groups(owner)?;
    let Some(m) = doc.groups.iter_mut().find(|g| g.id == group).and_then(|g| g.members.iter_mut().find(|m| m.id == member)) else {
        return Ok(false);
    };
    m.person = person.map(str::to_string);
    st.save_groups(owner, &doc)?;
    Ok(true)
}

pub fn access_to(st: &Store, owner: &str, viewer: Viewer) -> Result<Access> {
    Ok(access(&list(st, owner)?, viewer))
}

/// Whether a viewer may see this field: never a private one (checked first,
/// whatever the groups say), then by the field's kind.
pub fn may_see_field(f: &FieldView, a: Access) -> bool {
    if f.is_private() {
        return false;
    }
    match people::kind(&f.kind).map(|k| k.category) {
        Some(Category::Names) => a.any(),
        Some(Category::Relationships) => a.tree,
        Some(Category::ContactDetails) => a.details,
        None => false,
    }
}

/// The owner's people as this viewer may see them: nobody if nothing is shared;
/// private and unshared fields removed; no faces without the tree.
pub fn shared_people(st: &Store, owner: &str, a: Access) -> Result<Vec<PersonView>> {
    if !a.any() {
        return Ok(Vec::new());
    }
    let mut list = people::list_people(st, owner)?;
    for p in &mut list {
        p.fields.retain(|f| may_see_field(f, a));
        if !a.tree {
            p.immich_person_id = None;
        }
    }
    Ok(list)
}

/// Owners who share their tree, contact details or birthday calendar with this signed-in user.
pub fn people_shared_with_user(st: &Store, user: &str) -> Result<Vec<(String, Access)>> {
    let mut out = Vec::new();
    for owner in st.owners()? {
        if owner == user {
            continue;
        }
        let a = access_to(st, &owner, Viewer::User(user))?;
        if a.anything() {
            out.push((owner, a));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::PersonDoc;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const AVERY: &str = "2222bbbb-0000-0000-0000-000000000002";
    const BLAKE: &str = "3333cccc-0000-0000-0000-000000000003";

    fn setup(name: &str) -> (Store, String) {
        let dir = std::env::temp_dir().join(format!("fb-groups-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let st = Store::new(dir).unwrap();
        let p = store::new_person_id(|_| false);
        st.save_person(TIM, &p, &PersonDoc { name: "Kid Example".into(), ..Default::default() }).unwrap();
        (st, p)
    }

    fn entry(st: &Store, person: &str, date: &str, title: &str, shared: &[&str], photos: &[&str]) {
        let doc = EntryDoc {
            date: date.into(),
            title: title.into(),
            shared_with: shared.iter().map(|s| s.to_string()).collect(),
            photos: photos.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        journal::create(st, TIM, person, &doc).unwrap().unwrap();
    }

    #[test]
    fn groups_are_made_named_and_filled() {
        let (st, _) = setup("crud");
        assert_eq!(create(&st, TIM, "   ").unwrap(), None);
        let close = create(&st, TIM, "  Close   family ").unwrap().unwrap();
        assert_eq!(list(&st, TIM).unwrap()[0].name, "Close family");
        assert!(rename(&st, TIM, &close, "Close family & friends").unwrap());
        assert!(!rename(&st, TIM, &close, " ").unwrap());
        assert!(!rename(&st, TIM, "nope", "x").unwrap());

        let Added::Member(a) = add_user(&st, TIM, &close, AVERY, "Avery").unwrap() else { panic!() };
        assert_eq!(add_user(&st, TIM, &close, AVERY, "Avery").unwrap(), Added::Already);
        assert_eq!(add_user(&st, TIM, &close, TIM, "Me").unwrap(), Added::Invalid, "not yourself");
        assert_eq!(add_relative(&st, TIM, &close, "").unwrap(), Added::Invalid);
        assert_eq!(add_relative(&st, TIM, "nope", "Grandma").unwrap(), Added::NoGroup);
        let Added::Member(g) = add_relative(&st, TIM, &close, "Grandma").unwrap() else { panic!() };
        let groups = list(&st, TIM).unwrap();
        assert_eq!(find_member(&groups, &g).unwrap().1.name, "Grandma");
        assert_eq!(groups[0].members.len(), 2);

        assert_eq!(remove_member(&st, TIM, &close, &a).unwrap().unwrap().user.as_deref(), Some(AVERY));
        assert!(remove_member(&st, TIM, &close, &a).unwrap().is_none());
        let gone = delete(&st, TIM, &close).unwrap().unwrap();
        assert_eq!(gone.len(), 1);
        assert!(delete(&st, TIM, &close).unwrap().is_none());
        assert!(list(&st, TIM).unwrap().is_empty());
    }

    #[test]
    fn entries_are_only_seen_by_their_groups() {
        let (st, kid) = setup("see");
        let close = create(&st, TIM, "Close family").unwrap().unwrap();
        let cousins = create(&st, TIM, "Cousins").unwrap().unwrap();
        add_user(&st, TIM, &close, AVERY, "Avery").unwrap();
        let Added::Member(grandma) = add_relative(&st, TIM, &cousins, "Grandma").unwrap() else { panic!() };
        entry(&st, &kid, "2026-07-04", "Private", &[], &["p-private"]);
        entry(&st, &kid, "2026-07-05", "For close family", &[&close], &["p-close"]);
        entry(&st, &kid, "2026-07-06", "For cousins", &[&cousins], &[]);
        entry(&st, &kid, "2026-07-07", "For both", &[&close, &cousins, "deleted-group"], &[]);

        let titles = |v: Vec<EntryView>| v.into_iter().map(|e| e.doc.title).collect::<Vec<_>>();
        assert_eq!(titles(visible(&st, TIM, Viewer::User(AVERY)).unwrap()), ["For both", "For close family"]);
        assert_eq!(titles(visible(&st, TIM, Viewer::Member(&grandma)).unwrap()), ["For both", "For cousins"]);
        assert!(visible(&st, TIM, Viewer::User(BLAKE)).unwrap().is_empty(), "not in any group");
        // A user id can't pose as a link member, or the other way round.
        assert!(visible(&st, TIM, Viewer::Member(AVERY)).unwrap().is_empty());
        assert!(visible(&st, TIM, Viewer::User(&grandma)).unwrap().is_empty());

        let shared = shared_with_user(&st, AVERY).unwrap();
        assert_eq!(shared.iter().map(|(o, e)| (o.as_str(), e.doc.title.as_str())).collect::<Vec<_>>(), [(TIM, "For both"), (TIM, "For close family")]);
        assert!(shared_with_user(&st, TIM).unwrap().is_empty(), "your own entries aren't 'shared with you'");

        assert!(may_see_photo(&st, TIM, Viewer::User(AVERY), "p-close").unwrap());
        assert!(!may_see_photo(&st, TIM, Viewer::User(AVERY), "p-private").unwrap());
        assert!(!may_see_photo(&st, TIM, Viewer::Member(&grandma), "p-close").unwrap());

        let groups = list(&st, TIM).unwrap();
        assert_eq!(audience(&groups, &[cousins.clone(), "bogus".into(), close.clone(), cousins.clone()]), [close, cousins]);
    }
    #[test]
    fn tree_and_details_are_shared_per_group_and_private_fields_never() {
        let (st, kid) = setup("tree");
        let add = |kind: &str, value: &str| people::add_field(&st, TIM, &kid, kind, "", value).unwrap().unwrap();
        add("name.given", "Kid");
        add("phone", "+1 555 010 0002");
        let secret = add("email", "kid@example.com");
        add("birthday", "2019-04-01");
        add("related", "Example Parent");
        people::set_field_private(&st, TIM, &kid, secret, true).unwrap();
        people::set_kind_private(&st, TIM, "birthday", true).unwrap();
        people::set_immich_person(&st, TIM, &kid, Some("5555eeee-0000-0000-0000-000000000005")).unwrap();

        let cousins = create(&st, TIM, "Cousins").unwrap().unwrap();
        let close = create(&st, TIM, "Close family").unwrap().unwrap();
        add_user(&st, TIM, &cousins, AVERY, "Avery").unwrap();
        let Added::Member(grandma) = add_relative(&st, TIM, &close, "Grandma").unwrap() else { panic!() };
        assert_eq!(access_to(&st, TIM, Viewer::User(AVERY)).unwrap(), Access::default(), "nothing until a switch is on");
        assert!(shared_people(&st, TIM, Access::default()).unwrap().is_empty());
        assert!(people_shared_with_user(&st, AVERY).unwrap().is_empty());

        let on = |tree, details, calendar| Shares { tree, details, calendar };
        assert!(set_shares(&st, TIM, &cousins, on(true, false, false)).unwrap());
        assert!(set_shares(&st, TIM, &close, on(false, true, false)).unwrap());
        assert!(!set_shares(&st, TIM, "nope", on(true, true, true)).unwrap());
        let kinds = |a: Access| {
            let list = shared_people(&st, TIM, a).unwrap();
            let p = list.into_iter().find(|p| p.id == kid).unwrap();
            (p.fields.into_iter().map(|f| f.kind).collect::<Vec<_>>(), p.immich_person_id.is_some())
        };
        let tree = access_to(&st, TIM, Viewer::User(AVERY)).unwrap();
        assert_eq!(tree, Access { tree: true, details: false, calendar: false });
        assert_eq!(kinds(tree), (vec!["name.given".to_string(), "related".into()], true));
        let details = access_to(&st, TIM, Viewer::Member(&grandma)).unwrap();
        assert_eq!(details, Access { tree: false, details: true, calendar: false });
        assert_eq!(kinds(details), (vec!["name.given".to_string(), "phone".into()], false), "no faces or relationships without the tree");
        let both = Access { tree: true, details: true, calendar: false };
        assert_eq!(kinds(both).0, ["name.given", "phone", "related"], "the private email and the private-everywhere birthday stay hidden");
        assert_eq!(people_shared_with_user(&st, AVERY).unwrap(), [(TIM.to_string(), tree)]);
        assert!(people_shared_with_user(&st, TIM).unwrap().is_empty());

        // The calendar alone still counts as shared; and each member can be placed in the tree.
        set_shares(&st, TIM, &cousins, on(false, false, true)).unwrap();
        let cal = access_to(&st, TIM, Viewer::User(AVERY)).unwrap();
        assert!(cal.calendar && !cal.any() && cal.anything());
        assert!(shared_people(&st, TIM, cal).unwrap().is_empty(), "no people pages with only the calendar");
        assert_eq!(people_shared_with_user(&st, AVERY).unwrap(), [(TIM.to_string(), cal)]);
        let groups = list(&st, TIM).unwrap();
        let avery = groups.iter().find(|g| g.id == cousins).unwrap().members[0].id.clone();
        assert_eq!(calendar_person(&groups, Viewer::User(AVERY)), None);
        assert!(set_member_person(&st, TIM, &cousins, &avery, Some(&kid)).unwrap());
        assert!(!set_member_person(&st, TIM, &cousins, &avery, Some("5555eeee-0000-0000-0000-000000000009")).unwrap(), "not in the tree");
        assert!(!set_member_person(&st, TIM, &close, &avery, None).unwrap(), "wrong group");
        let groups = list(&st, TIM).unwrap();
        assert_eq!(calendar_person(&groups, Viewer::User(AVERY)).as_deref(), Some(kid.as_str()));
        assert_eq!(calendar_person(&groups, Viewer::Member(&grandma)), None, "Close family has no calendar");
        set_shares(&st, TIM, &cousins, on(false, false, false)).unwrap();
        assert_eq!(calendar_person(&list(&st, TIM).unwrap(), Viewer::User(AVERY)), None);
    }
}
