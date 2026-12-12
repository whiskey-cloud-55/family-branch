//! Sharing groups, like Google+ circles (README "Accounts, keys and sharing" →
//! Groups). Each account keeps its groups in `groups.md` (see `store`). A member is
//! either an Immich account on this server, who signs in to see what's shared, or
//! a relative without one, who gets a private link (`db::create_share_link`).
//! Journal entries list the groups that can read them; none means only the owner.

use crate::journal::{self, EntryView};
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
    doc.groups.push(GroupDoc { id: id.clone(), name, members: Vec::new() });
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
    add(st, owner, group, MemberDoc { id: String::new(), name: tidy(name), user: Some(user_id.to_string()) })
}

/// Add a relative without an account; they'll need a link.
pub fn add_relative(st: &Store, owner: &str, group: &str, name: &str) -> Result<Added> {
    add(st, owner, group, MemberDoc { id: String::new(), name: tidy(name), user: None })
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
}
