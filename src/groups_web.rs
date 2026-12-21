//! Groups pages: make groups and fill them, the "Shared with you" page for
//! signed-in members, and the private-link page for relatives without an
//! account. Photos in shared stories are fetched with the sharer's own Immich
//! key, and only for photos that are in a story shared with the viewer.
//! A group can also see the sharer's tree and contact details (read-only pages
//! under `/shared/<owner>/` and `/s/<token>/`); faces there are fetched by
//! Family Branch person id, only for people in that shared tree.

use crate::{
    auth, calendar_web::base_url,
    db,
    groups::{self, Added, Viewer},
    immich,
    pages::{self, esc},
    people,
    people_web::{account_menu, signed_in, TreeQuery},
    store::GroupDoc,
    tree, AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use std::collections::HashMap;
use tracing::{info, warn};

fn failed(what: &str, e: impl std::fmt::Display) -> Response {
    warn!("{what}: {e}");
    (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong. Check the server log.").into_response()
}

/// A secret is on this page, or it was opened with one: keep it out of caches,
/// other sites' referrers and search engines.
fn secret_headers(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // Same-origin, not no-referrer: the link never leaves this site, and the page's
    // own forms still send their Origin (no-referrer makes it "null", which `guard` refuses).
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    r
}

/// A link that was just made, shown once: (who, which group, token).
struct Fresh<'a> {
    member: &'a str,
    group: &'a str,
    token: &'a str,
}

fn page(s: &AppState, a: &db::Account, headers: &HeaderMap, fresh: Option<Fresh>, error: Option<&str>, status: StatusCode) -> Response {
    let owner = &a.immich_user_id;
    let (groups, everyone) = match groups::list(&s.people, owner).and_then(|g| Ok((g, people::list_people(&s.people, owner)?))) {
        Ok(x) => x,
        Err(e) => return failed("loading groups", e),
    };
    let (accounts, links) = {
        let c = auth::conn(s);
        match db::accounts(&c).and_then(|ac| Ok((ac, db::share_links(&c, owner)?))) {
            Ok(x) => x,
            Err(e) => return failed("loading accounts for groups", e),
        }
    };

    let fresh = match fresh {
        Some(f) => {
            let url = format!("{}/s/{}", base_url(s, headers), f.token);
            format!(
                r#"<section class="box" style="border:2px solid #2F6FB0"><h2>Private link for {who}</h2>
<p>Send this to {who}. It opens what you share with {group}, without an account. Copy it now: for safety it's only shown once. Making a new link for {who} turns this one off.</p>
<p class="secret">{url}</p><label>Copy<input readonly value="{url}" onclick="this.select()"></label>
<p class="muted">Anyone with the link can see what {group} sees, so send it only to {who}. They have to be able to reach this server (on a Tailscale-only server: a device in your tailnet).</p></section>"#,
                who = esc(f.member),
                group = esc(f.group),
                url = esc(&url),
            )
        }
        None => String::new(),
    };

    let mut boxes = String::new();
    for g in &groups {
        boxes.push_str(&group_box(g, &accounts, owner, &links, &everyone));
    }
    if groups.is_empty() {
        boxes = pages::no_groups();
    }
    let body = format!(
        r#"<h1>Groups</h1>
<p class="subtitle">Share with the people in a group, like circles. Each group can see your family tree, contact details and birthday calendar if you switch them on, and the stories you tick for it. A story stays yours alone until you tick a group on it.</p>
{fresh}{err}
<section class="box" id="new-group"><h2>New group</h2><form method="post" action="/groups" style="max-width:520px"><label>Name<input name="name" maxlength="80" placeholder="Close family" required></label><button type="submit">Make group</button></form></section>
{boxes}
<p class="muted">Details you've marked private stay private whatever the groups say.</p>"#,
        err = error.map(|e| format!(r#"<p class="err" role="alert">{}</p>"#, esc(e))).unwrap_or_default(),
    );
    (status, Html(pages::shell(&account_menu(s, a), "", true, &body))).into_response()
}

fn group_box(g: &GroupDoc, accounts: &[db::Account], owner: &str, links: &HashMap<String, String>, everyone: &[people::PersonView]) -> String {
    let gid = esc(&g.id);
    let mut rows = String::new();
    for m in &g.members {
        let mid = esc(&m.id);
        let (kind, link_btn) = match &m.user {
            Some(_) => ("Immich account · signs in to see what's shared".to_string(), String::new()),
            None => (
                match links.get(&m.id) {
                    Some(made) => format!("Private link, made {} UTC", made.get(..16).unwrap_or(made)),
                    None => "No link yet: make one to share with them".to_string(),
                },
                format!(r#"<form class="inline" method="post" action="/groups/{gid}/members/{mid}/link"><button type="submit" class="outline">New link</button></form>"#),
            ),
        };
        // With the calendar on: who they are in your tree, so it names everyone from their side.
        let who = if g.calendar {
            let opts: String = everyone
                .iter()
                .map(|p| {
                    format!(
                        r#"<option value="{id}"{sel}>{n}</option>"#,
                        id = esc(&p.id),
                        sel = if m.person.as_deref() == Some(p.id.as_str()) { " selected" } else { "" },
                        n = esc(&p.display_name),
                    )
                })
                .collect();
            format!(
                r#"<form class="inline" method="post" action="/groups/{gid}/members/{mid}/person"><label>In your tree<select name="person" onchange="this.form.submit()"><option value="">Not in my tree</option>{opts}</select></label><noscript><button type="submit">Save</button></noscript></form>"#
            )
        } else {
            String::new()
        };
        rows.push_str(&format!(
            r#"<li><span class="grow"><b>{name}</b><br><span class="muted">{kind}</span>{who}</span><div class="mctl">{link_btn}<form class="inline" method="post" action="/groups/{gid}/members/{mid}/delete"><button type="submit">Remove</button></form></div></li>"#,
            name = esc(&m.name),
            kind = esc(&kind),
        ));
    }
    let members = if rows.is_empty() { r#"<p class="muted">No one in this group yet.</p>"#.to_string() } else { format!(r#"<ul class="members">{rows}</ul>"#) };
    let options: String = accounts
        .iter()
        .filter(|a| a.immich_user_id != owner && !g.members.iter().any(|m| m.user.as_deref() == Some(a.immich_user_id.as_str())))
        // Names only: every signed-in user can open this page, so it mustn't list everyone's email.
        .map(|a| format!(r#"<option value="{id}">{n}</option>"#, id = esc(&a.immich_user_id), n = esc(&a.name)))
        .collect();
    let add_user = if options.is_empty() {
        r#"<p class="muted">Family with their own Immich account on this server show up here once they've signed in to Family Branch.</p>"#.to_string()
    } else {
        format!(r#"<form method="post" action="/groups/{gid}/members"><label>Someone with an Immich account here<select name="user">{options}</select></label><button type="submit">Add</button></form>"#)
    };
    let count = match g.members.len() {
        1 => "1 person".to_string(),
        n => format!("{n} people"),
    };
    let checked = |on: bool| if on { " checked" } else { "" };
    let shares = format!(
        r#"<form method="post" action="/groups/{gid}/shares" class="shares"><p style="margin:0 0 6px"><b>What this group sees</b></p>
<label class="check"><input type="checkbox" name="tree" value="1"{t}> Family tree <span class="muted">names, relationships and faces of everyone in your tree</span></label>
<label class="check"><input type="checkbox" name="details" value="1"{d}> Contact details <span class="muted">phone, email, address, birthday and the rest</span></label>
<label class="check"><input type="checkbox" name="calendar" value="1"{c}> Birthday calendar <span class="muted">Members can subscribe to a calendar of your family's birthdays.</span></label>
<p class="muted" style="margin:6px 0">Plus any story you tick this group on.</p><button type="submit" class="outline">Save</button></form>"#,
        t = checked(g.tree),
        d = checked(g.details),
        c = checked(g.calendar),
    );
    format!(
        r#"<section class="box" id="g-{gid}"><div class="box-head"><h2>{name}</h2><span class="muted">{count}</span></div>{shares}{members}
<details class="add"><summary>Add someone</summary>{add_user}
<form method="post" action="/groups/{gid}/members"><label>A relative without an account<input name="name" maxlength="80" placeholder="Grandma"></label><button type="submit">Add and make their link</button></form></details>
<details class="add"><summary>Rename or delete</summary>
<form method="post" action="/groups/{gid}/rename"><label>Name<input name="name" maxlength="80" value="{name}" required></label><button type="submit">Rename</button></form>
<form method="post" action="/groups/{gid}/delete" onsubmit="return confirm('Delete this group? Stories shared with it go back to being private, and its private links stop working.')"><button type="submit" class="outline">Delete group</button></form></details></section>"#,
        name = esc(&g.name),
    )
}

pub async fn list(State(s): State<AppState>, headers: HeaderMap) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => page(&s, &a, &headers, None, None, StatusCode::OK),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
pub struct NameForm {
    #[serde(default)]
    pub name: String,
}

pub async fn create(State(s): State<AppState>, headers: HeaderMap, Form(f): Form<NameForm>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match groups::create(&s.people, &a.immich_user_id, &f.name) {
        Ok(Some(id)) => Redirect::to(&format!("/groups#g-{id}")).into_response(),
        Ok(None) => page(&s, &a, &headers, None, Some("Give the group a name."), StatusCode::BAD_REQUEST),
        Err(e) => failed("making a group", e),
    }
}

pub async fn rename(State(s): State<AppState>, headers: HeaderMap, Path(g): Path<String>, Form(f): Form<NameForm>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match groups::rename(&s.people, &a.immich_user_id, &g, &f.name) {
        Ok(true) => Redirect::to(&format!("/groups#g-{g}")).into_response(),
        Ok(false) => page(&s, &a, &headers, None, Some("Couldn't rename that group: give it a name."), StatusCode::BAD_REQUEST),
        Err(e) => failed("renaming a group", e),
    }
}

/// Turn off the private links (and calendar links) of members who are gone.
fn drop_links(s: &AppState, owner: &str, members: &[crate::store::MemberDoc]) {
    let c = auth::conn(s);
    for m in members.iter().filter(|m| m.user.is_none()) {
        if let Err(e) = db::delete_share_link(&c, owner, &m.id).and_then(|_| db::delete_group_feed(&c, owner, &format!("m:{}", m.id))) {
            warn!("turning off a share link failed: {e}");
        }
    }
}

pub async fn delete(State(s): State<AppState>, headers: HeaderMap, Path(g): Path<String>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match groups::delete(&s.people, &a.immich_user_id, &g) {
        Ok(Some(members)) => {
            drop_links(&s, &a.immich_user_id, &members);
            Redirect::to("/groups").into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed("deleting a group", e),
    }
}

#[derive(Deserialize)]
pub struct MemberForm {
    /// An Immich user id (someone who has signed in here)…
    #[serde(default)]
    pub user: String,
    /// …or the name of a relative without an account.
    #[serde(default)]
    pub name: String,
}

/// Make (or replace) a member's private link and show it once.
fn show_new_link(s: &AppState, a: &db::Account, headers: &HeaderMap, group: &str, member: &str) -> Response {
    let gs = match groups::list(&s.people, &a.immich_user_id) {
        Ok(g) => g,
        Err(e) => return failed("loading groups", e),
    };
    let Some((g, m)) = groups::find_member(&gs, member).filter(|(g, m)| g.id == group && m.user.is_none()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = match db::create_share_link(&auth::conn(s), &a.immich_user_id, member) {
        Ok(t) => t,
        Err(e) => return failed("making a share link", e),
    };
    info!("{} made a private link for a group member", a.immich_user_id);
    secret_headers(page(s, a, headers, Some(Fresh { member: &m.name, group: &g.name, token: &token }), None, StatusCode::OK))
}

pub async fn add_member(State(s): State<AppState>, headers: HeaderMap, Path(g): Path<String>, Form(f): Form<MemberForm>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    let user = f.user.trim();
    if !user.is_empty() {
        // Only accounts that have signed in here, by their current name.
        let found = db::account(&auth::conn(&s), user);
        let who = match found {
            Ok(Some(w)) => w,
            Ok(None) => return page(&s, &a, &headers, None, Some("That account hasn't signed in to Family Branch."), StatusCode::BAD_REQUEST),
            Err(e) => return failed("looking up an account", e),
        };
        return match groups::add_user(&s.people, owner, &g, &who.immich_user_id, &who.name) {
            Ok(Added::Member(_) | Added::Already) => Redirect::to(&format!("/groups#g-{g}")).into_response(),
            Ok(Added::NoGroup) => StatusCode::NOT_FOUND.into_response(),
            Ok(Added::Invalid) => page(&s, &a, &headers, None, Some("You're already in all your own groups."), StatusCode::BAD_REQUEST),
            Err(e) => failed("adding a group member", e),
        };
    }
    match groups::add_relative(&s.people, owner, &g, &f.name) {
        Ok(Added::Member(m)) => show_new_link(&s, &a, &headers, &g, &m),
        Ok(Added::NoGroup) => StatusCode::NOT_FOUND.into_response(),
        Ok(Added::Invalid | Added::Already) => page(&s, &a, &headers, None, Some("Pick someone, or type the relative's name."), StatusCode::BAD_REQUEST),
        Err(e) => failed("adding a group member", e),
    }
}

pub async fn new_link(State(s): State<AppState>, headers: HeaderMap, Path((g, m)): Path<(String, String)>) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => show_new_link(&s, &a, &headers, &g, &m),
        Err(r) => r,
    }
}

pub async fn remove_member(State(s): State<AppState>, headers: HeaderMap, Path((g, m)): Path<(String, String)>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match groups::remove_member(&s.people, &a.immich_user_id, &g, &m) {
        Ok(Some(gone)) => {
            drop_links(&s, &a.immich_user_id, &[gone]);
            Redirect::to(&format!("/groups#g-{g}")).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed("removing a group member", e),
    }
}

// ------------------------------------------------------------ reading what's shared

/// `GET /shared`: stories other accounts shared with a group you're in.
pub async fn shared(State(s): State<AppState>, headers: HeaderMap) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let loaded = groups::shared_with_user(&s.people, &a.immich_user_id)
        .and_then(|i| Ok((i, groups::people_shared_with_user(&s.people, &a.immich_user_id)?)));
    let (items, trees) = match loaded {
        Ok(x) => x,
        Err(e) => return failed("loading what's shared", e),
    };
    // Only sharers still connected: disconnecting deletes the account row.
    let mut names: HashMap<String, String> = HashMap::new();
    {
        let c = auth::conn(&s);
        for owner in trees.iter().map(|(o, _)| o).chain(items.iter().map(|(o, _)| o)) {
            if !names.contains_key(owner) {
                if let Ok(Some(sharer)) = db::account(&c, owner) {
                    names.insert(owner.clone(), sharer.name);
                }
            }
        }
    }
    let mut families = String::new();
    for (owner, access) in trees.iter().filter(|(o, _)| names.contains_key(o)) {
        families.push_str(&format!(
            r#"<div class="hrow"><div class="grow"><b>{who}’s family</b></div>{btns}</div>"#,
            who = esc(&names[owner]),
            btns = share_buttons(&format!("/shared/{owner}"), *access),
        ));
    }
    let mut list = String::new();
    for (owner, e) in items.iter().filter(|(o, _)| names.contains_key(o)) {
        list.push_str(&pages::shared_entry(e, &names[owner], &format!("/shared/{owner}/photos")));
    }
    if list.is_empty() && families.is_empty() {
        list = pages::nothing_shared();
    } else if !list.is_empty() {
        list = format!(r#"<section class="box"><h2>Stories</h2>{list}</section>"#);
    }
    if !families.is_empty() {
        families = format!(r#"<section class="box"><h2>Family trees</h2>{families}</section>"#);
    }
    let body = format!(
        r#"<h1>Shared with you</h1><p class="subtitle">What your family shared with a group you're in: their trees and details, and stories newest first. To share your own, set up a group.</p><p><a class="btn outline small" href="/groups">Manage groups</a></p>{families}{list}"#
    );
    Html(pages::shell(&account_menu(&s, &a), "shared", true, &body)).into_response()
}

#[derive(Deserialize, Default)]
pub struct ThumbQuery {
    pub size: Option<String>,
}

/// A photo from `owner`'s library, with their key, once `may_see_photo` has said yes.
async fn owner_photo(s: &AppState, owner: &str, viewer: Viewer<'_>, asset: &str, large: bool) -> Response {
    if !immich::valid_id(owner) || !immich::valid_id(asset) || s.immich_url.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match groups::may_see_photo(&s.people, owner, viewer, asset) {
        Ok(true) => {}
        Ok(false) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return failed("checking a shared photo", e),
    }
    let Some(key) = owner_key(s, owner) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match immich::asset_thumbnail(&s.http, &s.immich_url, &key, asset, large).await {
        Ok((ct, bytes)) => {
            let ct = if ct.starts_with("image/") { ct } else { "image/jpeg".to_string() };
            ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "private, max-age=86400".to_string())], bytes).into_response()
        }
        Err(e) => {
            warn!("shared photo {asset} failed: {e}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

pub async fn shared_photo(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((owner, asset)): Path<(String, String)>,
    Query(q): Query<ThumbQuery>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    // A sharer who disconnected has no account row: nothing of theirs is shown.
    if !matches!(db::account(&auth::conn(&s), &owner), Ok(Some(_))) {
        return StatusCode::NOT_FOUND.into_response();
    }
    owner_photo(&s, &owner, Viewer::User(&a.immich_user_id), &asset, q.size.as_deref() == Some("preview")).await
}

/// Who a private link belongs to: (sharer, member id), or a 404 response.
fn link_member(s: &AppState, token: &str) -> Result<(db::Account, String), Response> {
    let found = db::share_link(&auth::conn(s), token);
    match found {
        Ok(Some(x)) => Ok(x),
        Ok(None) => Err(StatusCode::NOT_FOUND.into_response()),
        Err(e) => Err(failed("looking up a share link", e)),
    }
}

/// `GET /s/<token>`: what's shared with a relative without an account. No session; the link is the key.
pub async fn link_view(State(s): State<AppState>, Path(token): Path<String>) -> Response {
    let (owner, member) = match link_member(&s, &token) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let gs = match groups::list(&s.people, &owner.immich_user_id) {
        Ok(g) => g,
        Err(e) => return failed("loading groups", e),
    };
    // Removed from their group since: the link is dead.
    let Some((_, m)) = groups::find_member(&gs, &member).filter(|(_, m)| m.user.is_none()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let loaded = groups::visible(&s.people, &owner.immich_user_id, Viewer::Member(&member))
        .map(|e| (e, groups::access(&gs, Viewer::Member(&member))));
    let (entries, access) = match loaded {
        Ok(x) => x,
        Err(e) => return failed("loading shared stories", e),
    };
    let list: String = entries.iter().map(|e| pages::shared_entry(e, &owner.name, &format!("/s/{token}/photos"))).collect();
    let list = if list.is_empty() {
        format!(r#"<p class="muted">{} hasn't shared any stories with you yet. Keep this link: new ones show up here.</p>"#, esc(&owner.name))
    } else {
        list
    };
    let family = if access.anything() {
        format!(r#"<section class="box"><h2>The family</h2><p>{}</p></section>"#, share_buttons(&format!("/s/{token}"), access))
    } else {
        String::new()
    };
    let body = format!(
        r#"<h1>From {from}</h1><p class="subtitle">For {who}. This page is private: keep the link to yourself.</p>{family}<section class="box"><h2>Stories</h2>{list}</section>"#,
        from = esc(&owner.name),
        who = esc(&m.name),
    );
    secret_headers(Html(pages::bare(&body)).into_response())
}

pub async fn link_photo(State(s): State<AppState>, Path((token, asset)): Path<(String, String)>, Query(q): Query<ThumbQuery>) -> Response {
    let (owner, member) = match link_member(&s, &token) {
        Ok(x) => x,
        Err(r) => return r,
    };
    let mut r = owner_photo(&s, &owner.immich_user_id, Viewer::Member(&member), &asset, q.size.as_deref() == Some("preview")).await;
    r.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    r
}

// ------------------------------------------------------------ shared trees and people

/// Someone looking at another account's shared people: a signed-in member
/// (`/shared/<owner>/…`) or a relative with a private link (`/s/<token>/…`).
struct Visit {
    owner: db::Account,
    /// The signed-in viewer; None for a private link.
    account: Option<db::Account>,
    /// The link member's id, for a private link.
    member: Option<String>,
    base: String,
    access: groups::Access,
}

impl Visit {
    fn page(&self, s: &AppState, render: impl FnOnce(Option<&pages::AccountMenu>, &pages::SharedTree) -> String) -> Response {
        let sh = pages::SharedTree { base: &self.base, from: &self.owner.name };
        let menu = self.account.as_ref().map(|a| account_menu(s, a));
        let r = Html(render(menu.as_ref(), &sh)).into_response();
        self.wrap(r)
    }

    /// Pages opened with a private link carry the secret in their address.
    fn wrap(&self, r: Response) -> Response {
        if self.member.is_some() { secret_headers(r) } else { r }
    }
}

fn visit_user(s: &AppState, headers: &HeaderMap, owner: &str, need: fn(groups::Access) -> bool) -> Result<Visit, Response> {
    let a = signed_in(s, headers)?;
    if !immich::valid_id(owner) || owner == a.immich_user_id {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let found = db::account(&auth::conn(s), owner);
    let o = match found {
        Ok(Some(o)) => o,
        Ok(None) => return Err(StatusCode::NOT_FOUND.into_response()),
        Err(e) => return Err(failed("looking up a sharer", e)),
    };
    let access = groups::access_to(&s.people, owner, Viewer::User(&a.immich_user_id)).map_err(|e| failed("checking shared access", e))?;
    if !need(access) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    Ok(Visit { base: format!("/shared/{owner}"), owner: o, account: Some(a), member: None, access })
}

fn visit_link(s: &AppState, token: &str, need: fn(groups::Access) -> bool) -> Result<Visit, Response> {
    let (owner, member) = link_member(s, token)?;
    // Removed from every group since, or nothing shared: nothing to see.
    let access = groups::access_to(&s.people, &owner.immich_user_id, Viewer::Member(&member)).map_err(|e| failed("checking shared access", e))?;
    if !need(access) {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    Ok(Visit { base: format!("/s/{token}"), owner, account: None, member: Some(member), access })
}

fn shared_list(s: &AppState, v: &Visit) -> Result<Vec<people::PersonView>, Response> {
    groups::shared_people(&s.people, &v.owner.immich_user_id, v.access).map_err(|e| failed("loading shared people", e))
}

fn tree_view(s: &AppState, v: Visit, q: TreeQuery) -> Response {
    if !v.access.tree {
        return Redirect::to(&format!("{}/people", v.base)).into_response();
    }
    let list = match shared_list(s, &v) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let rels = match people::relationships(&s.people, &v.owner.immich_user_id) {
        Ok(r) => r,
        Err(e) => return failed("loading shared relationships", e),
    };
    // The tree hangs from the sharer's own person; without one, there's only a list.
    let Some(root) = list.iter().find(|p| p.is_self).map(|p| p.id.clone()) else {
        return Redirect::to(&format!("{}/people", v.base)).into_response();
    };
    let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
    let t = tree::build(&root, &ids, &rels);
    let by_id: HashMap<String, &people::PersonView> = list.iter().map(|p| (p.id.clone(), p)).collect();
    let gens = q.g.unwrap_or(3).clamp(2, 4);
    let layout = tree::layout(&t, &rels, &tree::pick_generations(&t, gens));
    v.page(s, |menu, sh| {
        let view = pages::TreeView {
            tree: &t,
            layout: &layout,
            by_id: &by_id,
            rels: &rels,
            root,
            gens,
            shared: Some(pages::SharedTree { base: sh.base, from: sh.from }),
            home: None,
        };
        pages::shared_tree_page(menu, &view)
    })
}

fn people_view(s: &AppState, v: Visit) -> Response {
    let list = match shared_list(s, &v) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let tree = v.access.tree;
    v.page(s, |menu, sh| pages::shared_people_page(menu, sh, &list, tree))
}

fn person_view(s: &AppState, v: Visit, id: &str) -> Response {
    let list = match shared_list(s, &v) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let Some(p) = list.iter().find(|p| p.id == id) else {
        return v.wrap(StatusCode::NOT_FOUND.into_response());
    };
    let rels = if v.access.tree {
        match people::relationships(&s.people, &v.owner.immich_user_id) {
            Ok(r) => r,
            Err(e) => return failed("loading shared relationships", e),
        }
    } else {
        Vec::new()
    };
    let names: HashMap<String, &str> = list.iter().map(|p| (p.id.clone(), p.display_name.as_str())).collect();
    let tree = v.access.tree;
    v.page(s, |menu, sh| pages::shared_person(menu, sh, p, &names, &rels, tree))
}

/// The sharer's Immich key (or the dev-only `IMMICH_API_KEY` override, as for their own pages).
fn owner_key(s: &AppState, owner: &str) -> Option<String> {
    s.keys.get(owner).ok().flatten().map(|k| k.secret).or_else(|| Some(s.immich_api_key.clone()).filter(|k| !k.is_empty()))
}

/// A face in a shared tree, by Family Branch person id: only for someone in the
/// shared tree who is linked to an Immich face, fetched with the sharer's key.
async fn face_view(s: &AppState, v: Visit, id: &str) -> Response {
    let r = face_inner(s, &v, id).await;
    let mut r = v.wrap(r);
    r.headers_mut().insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    r
}

async fn face_inner(s: &AppState, v: &Visit, id: &str) -> Response {
    if !v.access.tree || s.immich_url.is_empty() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let list = match shared_list(s, v) {
        Ok(l) => l,
        Err(r) => return r,
    };
    let Some(iid) = list.iter().find(|p| p.id == id).and_then(|p| p.immich_person_id.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(key) = owner_key(s, &v.owner.immich_user_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match immich::person_thumbnail(&s.http, &s.immich_url, &key, &iid).await {
        Ok((ct, bytes)) => {
            let ct = if ct.starts_with("image/") { ct } else { "image/jpeg".to_string() };
            ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "private, max-age=86400".to_string())], bytes).into_response()
        }
        Err(e) => {
            warn!("shared face {id} failed: {e}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

pub async fn shared_tree(State(s): State<AppState>, headers: HeaderMap, Path(owner): Path<String>, Query(q): Query<TreeQuery>) -> Response {
    match visit_user(&s, &headers, &owner, groups::Access::any) {
        Ok(v) => tree_view(&s, v, q),
        Err(r) => r,
    }
}

pub async fn shared_people(State(s): State<AppState>, headers: HeaderMap, Path(owner): Path<String>) -> Response {
    match visit_user(&s, &headers, &owner, groups::Access::any) {
        Ok(v) => people_view(&s, v),
        Err(r) => r,
    }
}

pub async fn shared_person(State(s): State<AppState>, headers: HeaderMap, Path((owner, id)): Path<(String, String)>) -> Response {
    match visit_user(&s, &headers, &owner, groups::Access::any) {
        Ok(v) => person_view(&s, v, &id),
        Err(r) => r,
    }
}

pub async fn shared_face(State(s): State<AppState>, headers: HeaderMap, Path((owner, id)): Path<(String, String)>) -> Response {
    match visit_user(&s, &headers, &owner, groups::Access::any) {
        Ok(v) => face_view(&s, v, &id).await,
        Err(r) => r,
    }
}

pub async fn link_tree(State(s): State<AppState>, Path(token): Path<String>, Query(q): Query<TreeQuery>) -> Response {
    match visit_link(&s, &token, groups::Access::any) {
        Ok(v) => tree_view(&s, v, q),
        Err(r) => r,
    }
}

pub async fn link_people(State(s): State<AppState>, Path(token): Path<String>) -> Response {
    match visit_link(&s, &token, groups::Access::any) {
        Ok(v) => people_view(&s, v),
        Err(r) => r,
    }
}

pub async fn link_person(State(s): State<AppState>, Path((token, id)): Path<(String, String)>) -> Response {
    match visit_link(&s, &token, groups::Access::any) {
        Ok(v) => person_view(&s, v, &id),
        Err(r) => r,
    }
}

pub async fn link_face(State(s): State<AppState>, Path((token, id)): Path<(String, String)>) -> Response {
    match visit_link(&s, &token, groups::Access::any) {
        Ok(v) => face_view(&s, v, &id).await,
        Err(r) => r,
    }
}

/// Buttons to someone's shared tree and people, for the Shared page and a private link's page.
fn share_buttons(base: &str, a: groups::Access) -> String {
    let mut out = String::new();
    if a.tree {
        out.push_str(&format!(r#"<a class="btn small" href="{}/tree">Family tree</a> "#, esc(base)));
    }
    if a.any() {
        out.push_str(&format!(
            r#"<a class="btn small outline" href="{}/people">{}</a> "#,
            esc(base),
            if a.details { "People and contact details" } else { "People" }
        ));
    }
    if a.calendar {
        out.push_str(&format!(r#"<a class="btn small outline" href="{}/calendar">Birthday calendar</a>"#, esc(base)));
    }
    out
}

#[derive(Deserialize)]
pub struct SharesForm {
    #[serde(default)]
    pub tree: Option<String>,
    #[serde(default)]
    pub details: Option<String>,
    #[serde(default)]
    pub calendar: Option<String>,
}

/// `POST /groups/<group>/shares`: what the group sees besides the stories ticked for it.
pub async fn set_shares(State(s): State<AppState>, headers: HeaderMap, Path(g): Path<String>, Form(f): Form<SharesForm>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let sh = groups::Shares { tree: f.tree.is_some(), details: f.details.is_some(), calendar: f.calendar.is_some() };
    match groups::set_shares(&s.people, &a.immich_user_id, &g, sh) {
        Ok(true) => Redirect::to(&format!("/groups#g-{g}")).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed("changing what a group sees", e),
    }
}

#[derive(Deserialize)]
pub struct PersonForm {
    #[serde(default)]
    pub person: String,
}

/// `POST /groups/<group>/members/<member>/person`: who a member is in your tree,
/// so their birthday calendar names everyone from their side.
pub async fn set_member_person(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((g, m)): Path<(String, String)>,
    Form(f): Form<PersonForm>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let person = Some(f.person.trim()).filter(|p| !p.is_empty());
    match groups::set_member_person(&s.people, &a.immich_user_id, &g, &m, person) {
        Ok(true) => Redirect::to(&format!("/groups#g-{g}")).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => failed("placing a group member in the tree", e),
    }
}

// ------------------------------------------------------------ group birthday calendars

impl Visit {
    /// How `group_feed` names this viewer.
    fn feed_key(&self) -> String {
        match (&self.account, &self.member) {
            (Some(a), _) => format!("u:{}", a.immich_user_id),
            (None, Some(m)) => format!("m:{m}"),
            (None, None) => String::new(),
        }
    }
}

/// The calendar page for a member: what it is, and a button that makes (or
/// replaces) their own calendar link, shown once.
fn calendar_page(s: &AppState, headers: &HeaderMap, v: &Visit, make: bool) -> Response {
    let owner = &v.owner.immich_user_id;
    let key = v.feed_key();
    let c = auth::conn(s);
    let made = if make {
        match db::create_group_feed(&c, owner, &key) {
            Ok(t) => Some(t),
            Err(e) => return failed("making a group calendar link", e),
        }
    } else {
        None
    };
    let existing = match db::group_feed_made(&c, owner, &key) {
        Ok(x) => x,
        Err(e) => return failed("looking up a group calendar link", e),
    };
    drop(c);
    let fresh = match &made {
        Some(token) => {
            let https = format!("{}/birthdays/{token}.ics", base_url(s, headers));
            let webcal = https.replacen("https://", "webcal://", 1).replacen("http://", "webcal://", 1);
            format!(
                r#"<section class="box" style="border:2px solid #2F6FB0"><h2>Your calendar link</h2>
<p>Copy it now: for safety it's only shown once. Making a new one later turns this one off.</p>
<label>Link<input readonly value="{https}" onclick="this.select()"></label>
<p><a class="btn" href="{webcal}">Add to Apple Calendar</a></p>
<p class="muted">Google Calendar: Other calendars → From URL, paste the link. Outlook: Add calendar → Subscribe from web.</p></section>"#,
                https = esc(&https),
                webcal = esc(&webcal),
            )
        }
        None => String::new(),
    };
    let status = match (&made, &existing) {
        (Some(_), _) => String::new(),
        (None, Some(when)) => format!(r#"<p class="muted">You made a calendar link on {} UTC. Lost it? Make a new one: the old one stops working.</p>"#, esc(when.get(..16).unwrap_or(when))),
        (None, None) => String::new(),
    };
    let action = format!("{}/calendar", v.base);
    let label = if existing.is_some() && made.is_none() { "Make a new calendar link" } else { "Make my calendar link" };
    let back = if v.member.is_some() { format!(r#"<p style="margin:0"><a href="{}">← Back</a></p>"#, esc(&v.base)) } else { r#"<p style="margin:0"><a href="/shared">← Shared</a></p>"#.to_string() };
    let r = v.page(s, |menu, sh| {
        let body = format!(
            r#"{back}<h1>{from}’s family birthdays</h1>
<p class="subtitle">Subscribe in your calendar app and everyone’s birthdays show up there, kept up to date. {from} can say who you are in the family, and then each one says how they’re related to you.</p>
{fresh}
<section class="box">{status}<form method="post" action="{action}"><button type="submit">{label}</button></form>
<p class="muted">What's in it: names and birthdays of living people, nothing else. Anyone with the link can see them, so keep it to yourself. The calendar app has to reach this server: on a Tailscale-only server, that works for Apple Calendar on a device in the tailnet, but not for Google Calendar or a calendar synced through iCloud.</p></section>"#,
            from = esc(sh.from),
            action = esc(&action),
        );
        match menu {
            Some(m) => pages::shell(m, "shared", true, &body),
            None => pages::bare(&body),
        }
    });
    // A fresh link is on the page: keep it out of caches either way.
    if made.is_some() { secret_headers(r) } else { r }
}

fn need_calendar(a: groups::Access) -> bool {
    a.calendar
}

pub async fn shared_calendar(State(s): State<AppState>, headers: HeaderMap, Path(owner): Path<String>) -> Response {
    match visit_user(&s, &headers, &owner, need_calendar) {
        Ok(v) => calendar_page(&s, &headers, &v, false),
        Err(r) => r,
    }
}

pub async fn shared_calendar_make(State(s): State<AppState>, headers: HeaderMap, Path(owner): Path<String>) -> Response {
    match visit_user(&s, &headers, &owner, need_calendar) {
        Ok(v) => calendar_page(&s, &headers, &v, true),
        Err(r) => r,
    }
}

pub async fn link_calendar(State(s): State<AppState>, headers: HeaderMap, Path(token): Path<String>) -> Response {
    match visit_link(&s, &token, need_calendar) {
        Ok(v) => calendar_page(&s, &headers, &v, false),
        Err(r) => r,
    }
}

pub async fn link_calendar_make(State(s): State<AppState>, headers: HeaderMap, Path(token): Path<String>) -> Response {
    match visit_link(&s, &token, need_calendar) {
        Ok(v) => calendar_page(&s, &headers, &v, true),
        Err(r) => r,
    }
}

/// `GET /birthdays/<token>.ics`: a group member's birthday calendar. No session;
/// the link is the key. It stops working as soon as they're no longer in a group
/// with the calendar on. Birthdays marked private are left out (`calendar::birthdays`).
pub async fn group_feed(State(s): State<AppState>, Path(file): Path<String>) -> Response {
    let Some(token) = file.strip_suffix(".ics") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let found = db::group_feed(&auth::conn(&s), token);
    let (owner, key) = match found {
        Ok(Some(x)) => x,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return failed("looking up a group calendar link", e),
    };
    let viewer = match key.split_once(':') {
        Some(("u", id)) => Viewer::User(id),
        Some(("m", id)) => Viewer::Member(id),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let o = &owner.immich_user_id;
    let loaded = groups::list(&s.people, o).and_then(|g| Ok((g, people::list_people(&s.people, o)?, people::relationships(&s.people, o)?)));
    let (gs, everyone, rels) = match loaded {
        Ok(x) => x,
        Err(e) => return failed("loading a group calendar", e),
    };
    if !groups::access(&gs, viewer).calendar {
        return StatusCode::NOT_FOUND.into_response();
    }
    // Named from their side if the owner placed them in the tree; otherwise plain names.
    let relations = match groups::calendar_person(&gs, viewer).filter(|p| everyone.iter().any(|x| &x.id == p)) {
        Some(p) => crate::calendar::relations_from(&p, &everyone, &rels),
        None => HashMap::new(),
    };
    let name = format!("{}’s family birthdays", owner.name);
    let body = crate::calendar::ics(&name, &crate::calendar::birthdays(&everyone, &relations), &crate::calendar::stamp_now());
    (
        [
            (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=3600"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"birthdays.ics\""),
        ],
        body,
    )
        .into_response()
}
