//! Groups pages: make groups and fill them, the "Shared with you" page for
//! signed-in members, and the private-link page for relatives without an
//! account. Photos in shared stories are fetched with the sharer's own Immich
//! key, and only for photos that are in a story shared with the viewer.

use crate::{
    auth, calendar_web::base_url,
    db,
    groups::{self, Added, Viewer},
    immich,
    pages::{self, esc},
    people_web::{account_menu, signed_in},
    store::GroupDoc,
    AppState,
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
/// referrers and search engines.
fn secret_headers(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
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
    let groups = match groups::list(&s.people, owner) {
        Ok(g) => g,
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
<p>Send this to {who}. It opens the stories you share with {group}, without an account. Copy it now: for safety it's only shown once. Making a new link for {who} turns this one off.</p>
<p class="secret">{url}</p><label>Copy<input readonly value="{url}" onclick="this.select()"></label>
<p class="muted">Anyone with the link can read those stories, so send it only to {who}. They have to be able to reach this server (on a Tailscale-only server: a device in your tailnet).</p></section>"#,
                who = esc(f.member),
                group = esc(f.group),
                url = esc(&url),
            )
        }
        None => String::new(),
    };

    let mut boxes = String::new();
    for g in &groups {
        boxes.push_str(&group_box(g, &accounts, owner, &links));
    }
    if groups.is_empty() {
        boxes = format!(r#"<section class="box">{}</section>"#, pages::no_groups());
    }
    let body = format!(
        r#"<h1>Groups</h1>
<p class="subtitle">Share stories with the people in a group, like circles. A story stays yours alone until you tick a group on it.</p>
{fresh}{err}
<section class="box" id="new-group"><h2>New group</h2><form method="post" action="/groups" style="max-width:520px"><label>Name<input name="name" maxlength="80" placeholder="Close family" required></label><button type="submit">Make group</button></form></section>
{boxes}
<p class="muted">Private details stay private whatever the groups say. Sharing the tree and contact details with groups comes later; for now groups share journal stories.</p>"#,
        err = error.map(|e| format!(r#"<p class="err" role="alert">{}</p>"#, esc(e))).unwrap_or_default(),
    );
    (status, Html(pages::shell(&account_menu(s, a), "", true, &body))).into_response()
}

fn group_box(g: &GroupDoc, accounts: &[db::Account], owner: &str, links: &HashMap<String, String>) -> String {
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
        rows.push_str(&format!(
            r#"<li><span class="grow"><b>{name}</b><br><span class="muted">{kind}</span></span>{link_btn}<form class="inline" method="post" action="/groups/{gid}/members/{mid}/delete"><button type="submit">Remove</button></form></li>"#,
            name = esc(&m.name),
            kind = esc(&kind),
        ));
    }
    let members = if rows.is_empty() { r#"<p class="muted">No one in this group yet.</p>"#.to_string() } else { format!(r#"<ul class="members">{rows}</ul>"#) };
    let options: String = accounts
        .iter()
        .filter(|a| a.immich_user_id != owner && !g.members.iter().any(|m| m.user.as_deref() == Some(a.immich_user_id.as_str())))
        .map(|a| format!(r#"<option value="{id}">{n} ({e})</option>"#, id = esc(&a.immich_user_id), n = esc(&a.name), e = esc(&a.email)))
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
    format!(
        r#"<section class="box" id="g-{gid}"><div class="box-head"><h2>{name}</h2><span class="muted">{count}</span></div>{members}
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

/// Turn off the private links of members who are gone.
fn drop_links(s: &AppState, owner: &str, members: &[crate::store::MemberDoc]) {
    let c = auth::conn(s);
    for m in members.iter().filter(|m| m.user.is_none()) {
        if let Err(e) = db::delete_share_link(&c, owner, &m.id) {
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
    let items = match groups::shared_with_user(&s.people, &a.immich_user_id) {
        Ok(i) => i,
        Err(e) => return failed("loading shared stories", e),
    };
    let mut names: HashMap<String, String> = HashMap::new();
    let mut list = String::new();
    for (owner, e) in &items {
        if !names.contains_key(owner) {
            let n = db::account(&auth::conn(&s), owner).ok().flatten().map(|x| x.name).unwrap_or_else(|| "someone".into());
            names.insert(owner.clone(), n);
        }
        list.push_str(&pages::shared_entry(e, &names[owner], &format!("/shared/{owner}/photos")));
    }
    if list.is_empty() {
        list = format!(r#"<section class="box">{}</section>"#, pages::nothing_shared());
    } else {
        list = format!(r#"<section class="box">{list}</section>"#);
    }
    let body = format!(
        r#"<h1>Shared with you</h1><p class="subtitle">Stories your family shared with a group you're in, newest first. To share your own, tick a group on a story.</p><p><a class="btn outline small" href="/groups">Manage groups</a></p>{list}"#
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
    // The sharer's own key (or the dev-only IMMICH_API_KEY override, as for their own pages).
    let key = s.keys.get(owner).ok().flatten().map(|k| k.secret).or_else(|| Some(s.immich_api_key.clone()).filter(|k| !k.is_empty()));
    let Some(key) = key else {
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
    let entries = match groups::visible(&s.people, &owner.immich_user_id, Viewer::Member(&member)) {
        Ok(e) => e,
        Err(e) => return failed("loading shared stories", e),
    };
    let list: String = entries.iter().map(|e| pages::shared_entry(e, &owner.name, &format!("/s/{token}/photos"))).collect();
    let list = if list.is_empty() {
        format!(r#"<p class="muted">{} hasn't shared any stories with you yet. Keep this link: new ones show up here.</p>"#, esc(&owner.name))
    } else {
        list
    };
    let body = format!(
        r#"<h1>Stories from {from}</h1><p class="subtitle">For {who}. This page is private: keep the link to yourself.</p><section class="box">{list}</section>"#,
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
