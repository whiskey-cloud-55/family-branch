//! People pages: import contacts, list people, mark fields private.
//! Every handler needs a session and only ever touches the signed-in account's tree.

use crate::{auth, db, immich, pages, people, tree, vcard, AppState};
use axum::{
    extract::{Multipart, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use std::collections::HashMap;
use tracing::{info, warn};

#[derive(Deserialize)]
pub struct Toggle {
    /// "1" = private, anything else = not private.
    pub private: String,
    /// "person" to return to the person page; otherwise the People page.
    #[serde(default)]
    pub from: String,
}

#[derive(Deserialize)]
pub struct LinkForm {
    pub immich_person_id: String,
}

#[derive(Deserialize)]
pub struct RelForm {
    pub relation: String,
    pub other: String,
}

/// The account menu in the top bar: the user's own face if they've linked it.
pub fn account_menu<'a>(s: &AppState, a: &'a db::Account) -> pages::AccountMenu<'a> {
    let face = {
        people::ensure_self(&s.people, &a.immich_user_id, &a.name)
            .and_then(|me| people::get_person(&s.people, &a.immich_user_id, &me))
            .ok()
            .flatten()
            .and_then(|p| p.immich_person_id)
    };
    pages::AccountMenu {
        account: a,
        connected: matches!(s.keys.get(&a.immich_user_id), Ok(Some(_))),
        face,
    }
}

pub(crate) fn signed_in(s: &AppState, headers: &HeaderMap) -> Result<db::Account, Response> {
    auth::current_account(s, headers).ok_or_else(|| Redirect::to("/login").into_response())
}

fn render(s: &AppState, a: &db::Account, notice: Option<&str>, status: StatusCode) -> Response {
    render_q(s, a, notice, status, "")
}

fn render_q(s: &AppState, a: &db::Account, notice: Option<&str>, status: StatusCode, q: &str) -> Response {
    match (
        people::list_people(&s.people, &a.immich_user_id),
        people::private_kinds(&s.people, &a.immich_user_id),
    ) {
        (Ok(list), Ok(kinds)) => {
            (status, Html(pages::people(&account_menu(s, a), &list, &kinds, notice, q))).into_response()
        }
        (Err(e), _) | (_, Err(e)) => {
            warn!("loading people for {} failed: {e}", a.immich_user_id);
            (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load people.").into_response()
        }
    }
}

#[derive(Deserialize, Default)]
pub struct Search {
    #[serde(default)]
    pub q: String,
}

#[derive(Deserialize, Default)]
pub struct TreeQuery {
    /// Selected person.
    pub p: Option<String>,
    /// Generations to show: 2, 3 or 4.
    pub g: Option<usize>,
}

pub async fn list(State(s): State<AppState>, headers: HeaderMap, Query(q): Query<Search>) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => render_q(&s, &a, None, StatusCode::OK, &q.q),
        Err(r) => r,
    }
}

fn summary_text(sum: &people::ImportSummary) -> String {
    let mut out = format!("Imported {} new and updated {}.", sum.created, sum.updated);
    if sum.skipped_cards > 0 {
        out.push_str(&format!(" {} contact(s) had no name and were skipped.", sum.skipped_cards));
    }
    if !sum.ignored.is_empty() {
        let list = sum
            .ignored
            .iter()
            .map(|(k, n)| format!("{k} ×{n}"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(" Not imported: {list}."));
        if sum.ignored.contains_key("PHOTO") {
            out.push_str(" (Photos will come from the faces Immich recognises.)");
        }
    }
    out
}

pub async fn import(State(s): State<AppState>, headers: HeaderMap, mut mp: Multipart) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let mut cards = Vec::new();
    loop {
        match mp.next_field().await {
            Ok(Some(field)) => {
                if field.name() != Some("file") {
                    continue;
                }
                match field.bytes().await {
                    Ok(bytes) => cards.extend(vcard::parse(&String::from_utf8_lossy(&bytes))),
                    Err(e) => return (StatusCode::BAD_REQUEST, format!("Upload failed: {e}")).into_response(),
                }
            }
            Ok(None) => break,
            Err(e) => return (StatusCode::BAD_REQUEST, format!("Upload failed: {e}")).into_response(),
        }
    }
    if cards.is_empty() {
        return render(
            &s,
            &a,
            Some("No contacts found. In Contacts, select people and choose File → Export → Export vCard."),
            StatusCode::BAD_REQUEST,
        );
    }
    let result = people::import_cards(&s.people, &a.immich_user_id, &cards);
    match result {
        Ok(sum) => {
            info!(
                "user {} imported contacts: {} new, {} updated",
                a.immich_user_id, sum.created, sum.updated
            );
            render(&s, &a, Some(&summary_text(&sum)), StatusCode::OK)
        }
        Err(e) => {
            warn!("import for {} failed: {e}", a.immich_user_id);
            render(&s, &a, Some("The import failed; nothing was changed."), StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub async fn toggle_field(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((pid, field_id)): Path<(String, usize)>,
    Form(t): Form<Toggle>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let changed = people::set_field_private(&s.people, &a.immich_user_id, &pid, field_id, t.private == "1");
    match changed {
        Ok(true) if t.from == "person" => Redirect::to(&format!("/people/{pid}#f-{pid}-{field_id}")).into_response(),
        Ok(true) => Redirect::to(&format!("/people#f-{pid}-{field_id}")).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("toggling field {field_id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn toggle_kind(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(kind): Path<String>,
    Form(t): Form<Toggle>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let changed = people::set_kind_private(&s.people, &a.immich_user_id, &kind, t.private == "1");
    match changed {
        Ok(true) => Redirect::to("/people#private-for-everyone").into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("toggling kind {kind} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct NewPerson {
    pub name: String,
}

#[derive(Deserialize)]
pub struct NewField {
    pub kind: String,
    #[serde(default)]
    pub label: String,
    pub value: String,
    /// "person" to return to the person page; otherwise the People page.
    #[serde(default)]
    pub from: String,
}

pub async fn add_person(State(s): State<AppState>, headers: HeaderMap, Form(f): Form<NewPerson>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let result = people::add_person(&s.people, &a.immich_user_id, &f.name);
    match result {
        Ok(Some(id)) => Redirect::to(&format!("/people/{id}")).into_response(),
        Ok(None) => render(&s, &a, Some("Enter a name (up to 200 characters)."), StatusCode::BAD_REQUEST),
        Err(e) => {
            warn!("adding a person failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn add_field(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<NewField>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let result = people::add_field(&s.people, &a.immich_user_id, &id, &f.kind, &f.label, &f.value);
    match result {
        Ok(Some(fid)) if f.from == "person" => Redirect::to(&format!("/people/{id}#f-{id}-{fid}")).into_response(),
        Ok(Some(fid)) => Redirect::to(&format!("/people#f-{id}-{fid}")).into_response(),
        Ok(None) => {
            let msg = "Pick a kind of detail and enter a value.";
            if f.from == "person" {
                render_person(&s, &a, &id, Some(msg), StatusCode::BAD_REQUEST).await
            } else {
                render(&s, &a, Some(msg), StatusCode::BAD_REQUEST)
            }
        }
        Err(e) => {
            warn!("adding a detail to {id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn delete_field(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((pid, fid)): Path<(String, usize)>,
    Form(t): Form<FromPage>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let result = people::delete_field(&s.people, &a.immich_user_id, &pid, fid);
    match result {
        Ok(true) if t.from == "person" => Redirect::to(&format!("/people/{pid}#details")).into_response(),
        Ok(true) => Redirect::to(&format!("/people#p-{pid}")).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("deleting detail {fid} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct FromPage {
    #[serde(default)]
    pub from: String,
}

/// The key Family Branch holds for this user (or the dev override).
pub(crate) fn user_key(s: &AppState, a: &db::Account) -> Option<String> {
    match s.keys.get(&a.immich_user_id) {
        Ok(Some(k)) => Some(k.secret),
        _ => Some(s.immich_api_key.clone()).filter(|k| !k.is_empty()),
    }
}

/// Home: what Family Branch is, faces to review and birthdays coming up.
pub async fn home(State(s): State<AppState>, headers: HeaderMap) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let list = match people::ensure_self(&s.people, &a.immich_user_id, &a.name)
        .and_then(|_| people::list_people(&s.people, &a.immich_user_id))
    {
        Ok(l) => l,
        Err(e) => {
            warn!("loading home for {} failed: {e}", a.immich_user_id);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your people.").into_response();
        }
    };
    let faces = match user_key(&s, &a) {
        Some(k) if !s.immich_url.is_empty() => immich::list_people(&s.http, &s.immich_url, &k).await.map_err(|e| {
            warn!("listing Immich people for home failed: {e}");
            "Couldn't load faces from Immich. If you revoked Family Branch's key, sign out and in again.".to_string()
        }),
        _ => Err("Not connected to Immich.".to_string()),
    };
    let (suggestions, open_faces, faces_error) = match &faces {
        Ok(f) => {
            let (sug, open) = pages::face_suggestions(&list, f);
            (sug, open, None)
        }
        Err(e) => (Vec::new(), 0, Some(e.clone())),
    };
    let view = pages::HomeView {
        suggestions,
        open_faces,
        faces_error,
        upcoming: pages::upcoming_birthdays(&list, tree::today(), 60),
    };
    Html(pages::home_page(&account_menu(&s, &a), &view)).into_response()
}

/// The signed-in user's family tree, rooted at them.
pub async fn tree_page(State(s): State<AppState>, headers: HeaderMap, Query(q): Query<TreeQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let loaded = people::ensure_self(&s.people, &a.immich_user_id, &a.name).and_then(|me| {
        Ok((me, people::list_people(&s.people, &a.immich_user_id)?, people::relationships(&s.people, &a.immich_user_id)?))
    });
    let (me, list, rels) = match loaded {
        Ok(x) => x,
        Err(e) => {
            warn!("loading tree for {} failed: {e}", a.immich_user_id);
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your tree.").into_response();
        }
    };
    let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
    let t = tree::build(&me, &ids, &rels);
    let by_id: HashMap<String, &people::PersonView> = list.iter().map(|p| (p.id.clone(), p)).collect();
    let gens = q.g.unwrap_or(3).clamp(2, 4);
    let layout = tree::layout(&t, &rels, &tree::pick_generations(&t, gens));
    let selected = q.p.filter(|p| by_id.contains_key(p)).unwrap_or(me);
    let view = pages::TreeView { tree: &t, layout: &layout, by_id: &by_id, rels: &rels, selected, gens };
    Html(pages::tree_page(&account_menu(&s, &a), &view)).into_response()
}

async fn render_person(
    s: &AppState,
    a: &db::Account,
    id: &str,
    notice: Option<&str>,
    status: StatusCode,
) -> Response {
    let st = &s.people;
    let owner = &a.immich_user_id;
    let loaded = people::ensure_self(st, owner, &a.name).and_then(|_| {
        Ok((
            people::get_person(st, owner, id)?,
            people::list_people(st, owner)?,
            people::relationships(st, owner)?,
            crate::journal::entries(st, owner, Some(id))?,
        ))
    });
    let (person, everyone, rels, entries) = match loaded {
        Ok((Some(p), e, r, j)) => (p, e, r, j),
        Ok((None, _, _, _)) => return (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Err(e) => {
            warn!("loading person {id} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load that person.").into_response();
        }
    };
    let faces = match user_key(s, a) {
        Some(k) if !s.immich_url.is_empty() => immich::list_people(&s.http, &s.immich_url, &k)
            .await
            .map_err(|e| {
                warn!("listing Immich people failed: {e}");
                "Couldn't load faces from Immich. If you revoked Family Branch's key, sign out and in again.".to_string()
            }),
        _ => Err("Not connected to Immich.".to_string()),
    };
    let names: HashMap<String, &str> = everyone.iter().map(|p| (p.id.clone(), p.display_name.as_str())).collect();
    (status, Html(pages::person(&account_menu(s, a), &person, &everyone, &names, &rels, &faces, &entries, notice))).into_response()
}

pub async fn person(State(s): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => render_person(&s, &a, &id, None, StatusCode::OK).await,
        Err(r) => r,
    }
}

pub async fn link_face(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<LinkForm>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let iid = f.immich_person_id.trim().to_string();
    if !immich::valid_id(&iid) {
        return render_person(&s, &a, &id, Some("That isn't an Immich person id."), StatusCode::BAD_REQUEST).await;
    }
    // Only faces from the user's own library.
    let known = match user_key(&s, &a) {
        Some(k) => immich::list_people(&s.http, &s.immich_url, &k)
            .await
            .map(|list| list.iter().any(|p| p.id == iid))
            .unwrap_or(false),
        None => false,
    };
    if !known {
        return render_person(&s, &a, &id, Some("That face isn't in your Immich library."), StatusCode::BAD_REQUEST).await;
    }
    let result = people::set_immich_person(&s.people, &a.immich_user_id, &id, Some(&iid));
    match result {
        Ok(people::LinkResult::Linked) => Redirect::to(&format!("/people/{id}")).into_response(),
        Ok(people::LinkResult::NotFound) => (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Ok(people::LinkResult::AlreadyLinked(name)) => {
            let msg = format!("That face is already linked to {name}. Unlink it there first.");
            render_person(&s, &a, &id, Some(&msg), StatusCode::CONFLICT).await
        }
        Err(e) => {
            warn!("linking person {id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn unlink_face(State(s): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let result = people::set_immich_person(&s.people, &a.immich_user_id, &id, None);
    match result {
        Ok(people::LinkResult::Linked) => Redirect::to(&format!("/people/{id}")).into_response(),
        Ok(_) => (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Err(e) => {
            warn!("unlinking person {id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn add_relationship(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<RelForm>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let Some(relation) = people::Relation::parse(&f.relation) else {
        return render_person(&s, &a, &id, Some("Pick parent, child, partner or sibling."), StatusCode::BAD_REQUEST).await;
    };
    let result = people::add_relationship(&s.people, &a.immich_user_id, &id, relation, &f.other);
    match result {
        Ok(people::RelResult::Added) | Ok(people::RelResult::AlreadyThere) => {
            Redirect::to(&format!("/people/{id}#relationships")).into_response()
        }
        Ok(people::RelResult::Contradicts) => {
            render_person(
                &s,
                &a,
                &id,
                Some("Those two are already linked in a way that conflicts (e.g. parent and child can't also be partners). Remove that link first."),
                StatusCode::CONFLICT,
            )
            .await
        }
        Ok(people::RelResult::Invalid) => {
            render_person(&s, &a, &id, Some("Pick someone else from your tree."), StatusCode::BAD_REQUEST).await
        }
        Err(e) => {
            warn!("adding relationship for {id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

pub async fn delete_relationship(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<RelForm>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let Some(relation) = people::Relation::parse(&f.relation) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let result = people::delete_relationship(&s.people, &a.immich_user_id, &id, relation, &f.other);
    match result {
        Ok(true) => Redirect::to(&format!("/people/{id}#relationships")).into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("deleting a relationship of {id} failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// "This is me": centre the tree on this person.
pub async fn claim_me(State(s): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match people::set_self(&s.people, &a.immich_user_id, &id) {
        Ok(people::SelfChange::Unknown) => StatusCode::NOT_FOUND.into_response(),
        Ok(people::SelfChange::Claimed { removed_placeholder }) => {
            info!("{} claimed a new self (placeholder removed: {removed_placeholder})", a.immich_user_id);
            Redirect::to("/tree").into_response()
        }
        Ok(people::SelfChange::Already) => Redirect::to("/tree").into_response(),
        Err(e) => {
            warn!("claiming self failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Face thumbnails, fetched with the user's own key (the browser never sees it).
pub async fn face_thumbnail(State(s): State<AppState>, headers: HeaderMap, Path(pid): Path<String>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    if !immich::valid_id(&pid) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(key) = user_key(&s, &a) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match immich::person_thumbnail(&s.http, &s.immich_url, &key, &pid).await {
        Ok((ct, bytes)) => {
            let ct = if ct.starts_with("image/") { ct } else { "image/jpeg".to_string() };
            (
                [
                    (axum::http::header::CONTENT_TYPE, ct),
                    (axum::http::header::CACHE_CONTROL, "private, max-age=86400".to_string()),
                ],
                bytes,
            )
                .into_response()
        }
        Err(e) => {
            warn!("thumbnail {pid} failed: {e}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keystore::KeyStore, router};
    use axum::{body::Body, http::{header, Request}, Router};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const OTHER: &str = "2222bbbb-0000-0000-0000-000000000002";
    const CARD: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Example;Avery;;;\r\nFN:Avery Example\r\n\
BDAY:2019-04-01\r\nTEL;type=CELL:+1 555 010 0001\r\nPHOTO;ENCODING=b:abc\r\nEND:VCARD\r\n";

    struct Env {
        app: Router,
        state: AppState,
        tim: String,
        other: String,
    }

    fn setup(name: &str) -> Env {
        let dir = std::env::temp_dir().join(format!("fb-pw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = AppState {
            db: Arc::new(Mutex::new(db::open(":memory:").unwrap())),
            http: reqwest::Client::new(),
            immich_url: String::new(),
            immich_api_key: String::new(),
            keys: KeyStore::new(dir.join("keys")).unwrap(),
            people: Arc::new(crate::store::Store::new(dir.join("trees")).unwrap()),
            cookie_secure: false,
        };
        let (tim, other) = {
            let c = auth::conn(&state);
            db::upsert_account(&c, TIM, "Tim", "tim@example.com").unwrap();
            db::upsert_account(&c, OTHER, "Other", "other@example.com").unwrap();
            (
                format!("fb_session={}", db::create_session(&c, TIM, 60).unwrap()),
                format!("fb_session={}", db::create_session(&c, OTHER, 60).unwrap()),
            )
        };
        Env { app: router(state.clone()), state, tim, other }
    }

    async fn send(env: &Env, req: Request<Body>) -> Response {
        env.app.clone().oneshot(req).await.unwrap()
    }

    fn upload(cookie: &str, vcf: &str) -> Request<Body> {
        let body = format!(
            "--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"c.vcf\"\r\n\
Content-Type: text/vcard\r\n\r\n{vcf}\r\n--XyZ--\r\n"
        );
        Request::post("/import")
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=XyZ")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .unwrap()
    }

    fn form(uri: &str, cookie: &str, body: &str) -> Request<Body> {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn page(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::get(uri);
        if let Some(c) = cookie {
            b = b.header(header::COOKIE, c);
        }
        b.body(Body::empty()).unwrap()
    }

    async fn text(r: Response) -> String {
        String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 22).await.unwrap().to_vec()).unwrap()
    }

    /// "/people/<pid>/fields/<n>" for the first detail of this kind (anyone's).
    fn first_field_id(env: &Env, owner: &str, kind: &str) -> String {
        people::list_people(&env.state.people, owner)
            .unwrap()
            .iter()
            .find_map(|p| p.fields.iter().find(|f| f.kind == kind).map(|f| format!("/people/{}/fields/{}", p.id, f.id)))
            .unwrap()
    }

    #[tokio::test]
    async fn people_pages_need_a_session() {
        let env = setup("nosession");
        for req in [page("/people", None), form("/privacy/birthday", "fb_session=nope", "private=1")] {
            let r = send(&env, req).await;
            assert_eq!(r.status(), StatusCode::SEE_OTHER);
            assert_eq!(r.headers()[header::LOCATION], "/login");
        }
    }

    #[tokio::test]
    async fn upload_imports_and_lists_with_a_summary() {
        let env = setup("upload");
        let r = send(&env, upload(&env.tim, CARD)).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Imported 1 new and updated 0."));
        assert!(body.contains("PHOTO ×1"));
        assert!(body.contains("Avery Example") && body.contains("2019-04-01"));
        // Only Tim's tree got it.
        let other = text(send(&env, page("/people", Some(&env.other))).await).await;
        assert!(!other.contains("Avery Example"));
    }

    #[tokio::test]
    async fn an_upload_with_no_cards_is_refused() {
        let env = setup("empty");
        let r = send(&env, upload(&env.tim, "just some text")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn names_in_contacts_are_escaped() {
        let env = setup("xss");
        send(&env, upload(&env.tim, &CARD.replace("FN:Avery Example", "FN:<script>alert(1)</script>"))).await;
        let body = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(!body.contains("<script>alert"));
        assert!(body.contains("&lt;script&gt;"));
    }

    #[tokio::test]
    async fn field_toggle_only_works_for_the_owner() {
        let env = setup("field");
        send(&env, upload(&env.tim, CARD)).await;
        let id = first_field_id(&env, TIM, "phone");
        let r = send(&env, form(&format!("{id}/private"), &env.other, "private=1")).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("{id}/private"), &env.tim, "private=1")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let list = people::list_people(&env.state.people, TIM).unwrap();
        assert!(list.iter().flat_map(|p| &p.fields).find(|f| f.kind == "phone").unwrap().private_here);
    }

    #[tokio::test]
    async fn kind_toggle_marks_private_for_everyone_and_rejects_unknown_kinds() {
        let env = setup("kind");
        send(&env, upload(&env.tim, CARD)).await;
        let r = send(&env, form("/privacy/birthday", &env.tim, "private=1")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let body = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(body.contains("Private for everyone"));
        assert!(people::private_kinds(&env.state.people, TIM).unwrap().contains("birthday"));
        let r = send(&env, form("/privacy/shoe-size", &env.tim, "private=1")).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    fn person_id(env: &Env, owner: &str, name: &str) -> String {
        people::list_people(&env.state.people, owner).unwrap().into_iter().find(|p| p.display_name == name).unwrap().id
    }

    fn me_id(env: &Env) -> String {
        people::ensure_self(&env.state.people, TIM, "Tim").unwrap()
    }

    #[tokio::test]
    async fn tree_shows_a_tree_rooted_at_me() {
        let env = setup("home");
        let r = send(&env, page("/tree", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Family tree") && body.contains("<b>Tim</b>") && body.contains("You"));
        assert!(body.contains("Your tree starts with you"));
    }

    #[tokio::test]
    async fn adding_a_relationship_places_them_in_the_tree() {
        let env = setup("rel");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        // Before: not connected.
        let body = text(send(&env, page("/tree", Some(&env.tim))).await).await;
        assert!(body.contains("Not connected to you yet"));
        let r = send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let body = text(send(&env, page("/tree", Some(&env.tim))).await).await;
        // Her card shows her birth year (her contact has a birthday).
        assert!(body.contains("<b>Avery Example</b><span>Born 2019</span>"));
        assert!(body.contains(r#"class="ln""#), "connecting lines are drawn");
        assert!(!body.contains("Not connected to you yet"));
        // The person page says it from their side, and the link can be removed.
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains("is the <strong>child</strong> of"));
        let r = send(&env, form(&format!("/people/{avery}/relationships/delete"), &env.tim, &format!("relation=child&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert!(people::relationships(&env.state.people, TIM).unwrap().is_empty());
    }

    #[tokio::test]
    async fn relationship_rules_are_enforced_through_the_page() {
        let env = setup("relrules");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        let r = send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=partner&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::CONFLICT);
        let r = send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=cousin&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        // Another account can't touch Tim's people or links.
        let r = send(&env, page(&format!("/people/{avery}"), Some(&env.other))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("/people/{avery}/relationships"), &env.other, &format!("relation=child&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert_eq!(people::relationships(&env.state.people, OTHER).unwrap().len(), 0);
        let r = send(&env, form(&format!("/people/{avery}/relationships/delete"), &env.other, &format!("relation=child&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert_eq!(people::relationships(&env.state.people, TIM).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn privacy_toggle_from_a_person_page_returns_there() {
        let env = setup("back");
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let id = first_field_id(&env, TIM, "phone");
        let r = send(&env, form(&format!("{id}/private"), &env.tim, "private=1&from=person")).await;
        let n = id.rsplit('/').next().unwrap();
        assert_eq!(r.headers()[header::LOCATION], format!("/people/{avery}#f-{avery}-{n}").as_str());
    }

    // ---- with a fake Immich serving people and thumbnails ----
    async fn setup_with_immich(name: &str) -> Env {
        use axum::routing::get;
        let fake = Router::new()
            .route(
                "/api/people",
                get(|h: HeaderMap| async move {
                    assert_eq!(h.get("x-api-key").unwrap(), "k");
                    axum::Json(serde_json::json!({
                        "people": [
                            { "id": "aaaa-1111", "name": "Avery Example", "isHidden": false },
                            { "id": "cccc-3333", "name": "", "isHidden": false },
                            { "id": "dddd-4444", "name": "Hidden Face", "isHidden": true }
                        ],
                        "hasNextPage": false
                    }))
                }),
            )
            .route(
                "/api/people/{id}/thumbnail",
                get(|Path(id): Path<String>| async move {
                    ([(axum::http::header::CONTENT_TYPE, "image/jpeg")], format!("JPEG:{id}"))
                }),
            )
            .route(
                "/api/search/metadata",
                axum::routing::post(|axum::Json(q): axum::Json<serde_json::Value>| async move {
                    let item = |id: &str, when: &str| serde_json::json!({ "id": id, "localDateTime": when, "type": "IMAGE" });
                    let items = if q.get("personIds").is_some() {
                        assert_eq!(q["personIds"][0], "aaaa-1111");
                        vec![item("feed-0001", "2025-01-01T09:00:00.000Z")]
                    } else {
                        // Asked for the day either side, in UTC.
                        assert_eq!(q["takenAfter"], "2026-07-03T00:00:00.000Z");
                        assert_eq!(q["takenBefore"], "2026-07-06T00:00:00.000Z");
                        vec![item("0704-aaaa", "2026-07-04T21:30:00.000Z"), item("0705-bbbb", "2026-07-05T00:30:00.000Z")]
                    };
                    axum::Json(serde_json::json!({ "assets": { "total": items.len(), "count": items.len(), "items": items, "nextPage": null } }))
                }),
            )
            .route(
                "/api/assets/{id}/thumbnail",
                get(|Path(id): Path<String>, Query(q): Query<HashMap<String, String>>| async move {
                    ([(axum::http::header::CONTENT_TYPE, "image/webp")], format!("{}:{id}", q.get("size").cloned().unwrap_or_default()))
                }),
            );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, fake).await.unwrap() });
        let mut env = setup(name);
        env.state.immich_url = format!("http://{addr}");
        env.state.immich_api_key = "k".into();
        env.app = router(env.state.clone());
        env
    }

    #[tokio::test]
    async fn person_page_suggests_the_matching_face_and_links_it() {
        let env = setup_with_immich("link").await;
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains("Suggested"));
        assert!(body.contains("Unnamed"));
        assert!(!body.contains("Hidden Face"), "hidden Immich people aren't offered");
        let r = send(&env, form(&format!("/people/{avery}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let p = people::get_person(&env.state.people, TIM, &avery).unwrap().unwrap();
        assert_eq!(p.immich_person_id.as_deref(), Some("aaaa-1111"));
        // Shown in the tree (unconnected section) with the face thumbnail.
        let body = text(send(&env, page("/tree", Some(&env.tim))).await).await;
        assert!(body.contains("/immich/people/aaaa-1111/thumbnail"));
        // The same face can't be linked to a second person.
        let me = me_id(&env);
        let r = send(&env, form(&format!("/people/{me}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        assert_eq!(r.status(), StatusCode::CONFLICT);
        // Unlink.
        let r = send(&env, form(&format!("/people/{avery}/immich/unlink"), &env.tim, "")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert_eq!(people::get_person(&env.state.people, TIM, &avery).unwrap().unwrap().immich_person_id, None);
    }

    #[tokio::test]
    async fn only_faces_from_the_users_library_can_be_linked() {
        let env = setup_with_immich("badlink").await;
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        for bad in ["bbbb-2222", "../users", "dddd-4444"] {
            let r = send(&env, form(&format!("/people/{avery}/immich"), &env.tim, &format!("immich_person_id={bad}"))).await;
            assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{bad}");
        }
    }

    #[tokio::test]
    async fn thumbnails_are_proxied_with_the_users_key_and_ids_are_checked() {
        let env = setup_with_immich("thumb").await;
        let r = send(&env, page("/immich/people/aaaa-1111/thumbnail", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/jpeg");
        assert!(r.headers()[header::CACHE_CONTROL].to_str().unwrap().starts_with("private"));
        assert_eq!(text(r).await, "JPEG:aaaa-1111");
        let r = send(&env, page("/immich/people/..%2Fusers/thumbnail", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let r = send(&env, page("/immich/people/aaaa-1111/thumbnail", None)).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn people_can_be_added_by_hand_and_given_details() {
        let env = setup("byhand");
        let body = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(body.contains("Or add someone by hand"));
        let r = send(&env, form("/people/new", &env.tim, "name=Robin+Example")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let id = person_id(&env, TIM, "Robin Example");
        assert_eq!(r.headers()[header::LOCATION], format!("/people/{id}").as_str());
        let r = send(&env, form("/people/new", &env.tim, "name=+++")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);

        // From the person page.
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.tim, "kind=birthday&label=&value=1990-02-03&from=person")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert!(r.headers()[header::LOCATION].to_str().unwrap().starts_with(&format!("/people/{id}#f")));
        // From the People page.
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.tim, "kind=phone&label=Work&value=555-0100&from=people")).await;
        assert!(r.headers()[header::LOCATION].to_str().unwrap().starts_with("/people#f"));
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.tim, "kind=bogus&value=x&from=people")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let body = text(send(&env, page(&format!("/people/{id}"), Some(&env.tim))).await).await;
        assert!(body.contains("1990-02-03") && body.contains("555-0100") && body.contains("Add detail"));

        // Another account can't add to or remove from Tim's people.
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.other, "kind=note&value=x")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let fid = first_field_id(&env, TIM, "phone");
        let r = send(&env, form(&format!("{fid}/delete"), &env.other, "from=people")).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("{fid}/delete"), &env.tim, "from=person")).await;
        assert_eq!(r.headers()[header::LOCATION], format!("/people/{id}#details").as_str());
        let p = people::get_person(&env.state.people, TIM, &id).unwrap().unwrap();
        assert!(p.fields.iter().all(|f| f.kind != "phone"));
    }

    #[tokio::test]
    async fn imported_details_have_no_remove_button() {
        let env = setup("noremove");
        send(&env, upload(&env.tim, CARD)).await;
        let body = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(!body.contains("/delete\""), "only typed-in details can be removed");
    }

    #[tokio::test]
    async fn home_suggests_faces_and_links_to_the_tree() {
        let env = setup_with_immich("homepage").await;
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let r = send(&env, page("/", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Your family, rooted in your photos."));
        assert!(body.contains(r#"href="/tree""#) && body.contains("Coming up"));
        // Avery's name matches an unlinked Immich face; the unnamed one is counted, the hidden one isn't.
        assert!(body.contains("Faces to review") && body.contains("/immich/people/aaaa-1111/thumbnail"));
        assert!(body.contains(&format!(r#"href="/people/{avery}#immich""#)));
        assert!(body.contains("1 other face in Immich isn&#39;t linked") || body.contains("1 other face in Immich isn't linked"));
        assert!(!body.contains("Hidden Face"));
        // Once linked, she is no longer suggested.
        send(&env, form(&format!("/people/{avery}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(!body.contains(&format!(r#"href="/people/{avery}#immich""#)));
        assert!(body.contains("No suggested matches right now"));
    }

    #[tokio::test]
    async fn home_without_immich_says_so() {
        let env = setup("homenoimmich");
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains("Not connected to Immich."));
        assert!(body.contains("Home</a>"));
    }

    #[tokio::test]
    async fn tree_page_selects_people_and_switches_generations() {
        let env = setup("treepage");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        // Default: you are selected; the panel lists your child.
        let body = text(send(&env, page("/tree", Some(&env.tim))).await).await;
        assert!(body.contains(r#"aria-label="Selected person""#) && body.contains("<h2>Tim</h2>"));
        assert!(body.contains("Children") && body.contains(&format!(r#"href="/tree?p={avery}&amp;g=3""#)));
        // Select Avery: shows her dates and her parent.
        let body = text(send(&env, page(&format!("/tree?p={avery}&g=2"), Some(&env.tim))).await).await;
        assert!(body.contains("<h2>Avery Example</h2>") && body.contains("Born 2019") && body.contains("Parents"));
        assert!(body.contains(r#"class="on" aria-current="true">2 generations"#));
        // Someone else's id falls back to you.
        let body = text(send(&env, page("/tree?p=999999&g=9", Some(&env.tim))).await).await;
        assert!(body.contains("<h2>Tim</h2>") && body.contains(r#"class="on" aria-current="true">4 generations"#));
    }

    #[tokio::test]
    async fn people_search_filters_by_name() {
        let env = setup("search");
        send(&env, upload(&env.tim, CARD)).await;
        send(&env, form("/people/new", &env.tim, "name=Robin+Sample")).await;
        let body = text(send(&env, page("/people?q=robin", Some(&env.tim))).await).await;
        assert!(body.contains("Robin Sample") && !body.contains("Avery Example"));
        assert!(body.contains("Show everyone"));
        let body = text(send(&env, page("/people?q=%3Cb%3E", Some(&env.tim))).await).await;
        assert!(body.contains("No one matches") && body.contains("&lt;b&gt;"));
    }

    // ------------------------------------------------------------ journal

    fn location(r: &Response) -> String {
        r.headers()[header::LOCATION].to_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn journal_entries_are_written_on_a_day_with_photos_from_that_day() {
        let env = setup_with_immich("journal").await;
        let me = me_id(&env);
        let body = text(send(&env, page("/journal?m=2026-07&d=2026-07-04", Some(&env.tim))).await).await;
        assert!(body.contains("July 2026") && body.contains("July 4, 2026") && body.contains("Nothing written for this day yet"));
        assert!(body.contains(r#"href="/journal/new?d=2026-07-04""#));

        // The form offers photos taken that day (local time), not the next day's.
        let body = text(send(&env, page("/journal/new?d=2026-07-04", Some(&env.tim))).await).await;
        assert!(body.contains(r#"value="0704-aaaa""#) && !body.contains("0705-bbbb"));
        assert!(body.contains(r#"value="2026-07-04""#));

        let r = send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-04&title=Fireworks&story=From+the+hill.%0D%0A%0D%0A%3Cb%3EBig%3C%2Fb%3E&photo=0704-aaaa&photo=..%2Fx"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let loc = location(&r);
        assert!(loc.starts_with("/journal?m=2026-07&d=2026-07-04#e-"), "{loc}");
        let id = loc.rsplit("#e-").next().unwrap().to_string();
        let e = crate::journal::get(&env.state.people, TIM, &me, &id).unwrap().unwrap();
        assert_eq!(e.doc.photos, ["0704-aaaa"], "bad ids dropped");
        assert_eq!(e.doc.story, "From the hill.\n\n<b>Big</b>");

        let body = text(send(&env, page("/journal?m=2026-07&d=2026-07-04", Some(&env.tim))).await).await;
        assert!(body.contains("Fireworks") && body.contains("<p>From the hill.</p>"));
        assert!(body.contains("&lt;b&gt;Big") && !body.contains("<b>Big"), "stories are escaped");
        assert!(body.contains(r#"<span class="cnt">1</span>"#) && body.contains("/immich/assets/0704-aaaa/thumbnail"));
        // On the person page too.
        let body = text(send(&env, page(&format!("/people/{me}"), Some(&env.tim))).await).await;
        assert!(body.contains("Fireworks") && body.contains("New entry about Tim"));

        // Another account sees none of it and can't touch it.
        let body = text(send(&env, page("/journal?m=2026-07&d=2026-07-04", Some(&env.other))).await).await;
        assert!(!body.contains("Fireworks"));
        let edit = format!("/journal/{me}/{id}");
        assert_eq!(send(&env, page(&format!("{edit}/edit"), Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&edit, &env.other, &format!("person={me}&date=2026-07-04&title=Mine"))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, form(&format!("{edit}/delete"), &env.other, "")).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(crate::journal::get(&env.state.people, TIM, &me, &id).unwrap().unwrap().doc.title, "Fireworks");

        // Edit: the chosen photo stays ticked; move the day.
        let body = text(send(&env, page(&format!("{edit}/edit"), Some(&env.tim))).await).await;
        assert!(body.contains(r#"value="0704-aaaa" checked"#) && body.contains("Delete this entry"));
        let r = send(&env, form(&edit, &env.tim, &format!("person={me}&date=2026-07-05&title=Fireworks+2"))).await;
        assert_eq!(location(&r), format!("/journal?m=2026-07&d=2026-07-05#e-{id}"));
        let r = send(&env, form(&edit, &env.tim, &format!("person={me}&date=2026-02-30&title=x"))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);

        let r = send(&env, form(&format!("{edit}/delete"), &env.tim, "")).await;
        assert_eq!(location(&r), "/journal?m=2026-07&d=2026-07-05");
        assert!(crate::journal::entries(&env.state.people, TIM, None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn journal_offers_photos_of_a_linked_person_and_filters_by_person() {
        let env = setup_with_immich("jperson").await;
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let me = me_id(&env);
        send(&env, form(&format!("/people/{avery}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        let body = text(send(&env, page(&format!("/journal/new?d=2026-07-04&p={avery}"), Some(&env.tim))).await).await;
        assert!(body.contains("Photos with Avery Example") && body.contains(r#"value="feed-0001""#));
        assert!(body.contains(&format!(r#"<option value="{avery}" selected>"#)));
        send(&env, form("/journal", &env.tim, &format!("person={avery}&date=2026-07-04&title=Avery+day"))).await;
        send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-04&title=My+day"))).await;
        let all = text(send(&env, page("/journal?m=2026-07&d=2026-07-04", Some(&env.tim))).await).await;
        assert!(all.contains("Avery day") && all.contains("My day") && all.contains(r#"<span class="cnt">2</span>"#));
        let only = text(send(&env, page(&format!("/journal?m=2026-07&d=2026-07-04&p={avery}"), Some(&env.tim))).await).await;
        assert!(only.contains("Avery day") && !only.contains("My day") && only.contains("Stories about Avery Example"));
        // Unknown person: a form error, nothing written.
        let r = send(&env, form("/journal", &env.tim, "person=nobody&date=2026-07-04&title=x")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert_eq!(crate::journal::entries(&env.state.people, TIM, None).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn calendar_defaults_and_photo_thumbnails() {
        let env = setup_with_immich("jcal").await;
        let today = crate::journal::today();
        let body = text(send(&env, page("/journal", Some(&env.tim))).await).await;
        assert!(body.contains(&crate::journal::long_date(&today)) && body.contains("day today sel"));
        // Another month: its first day is selected. Junk falls back to today.
        let body = text(send(&env, page("/journal?m=1999-02", Some(&env.tim))).await).await;
        assert!(body.contains("February 1, 1999"));
        let body = text(send(&env, page("/journal?m=x&d=2026-02-30", Some(&env.tim))).await).await;
        assert!(body.contains(&crate::journal::long_date(&today)));
        assert_eq!(send(&env, page("/journal", None)).await.status(), StatusCode::SEE_OTHER);

        let r = send(&env, page("/immich/assets/0704-aaaa/thumbnail", Some(&env.tim))).await;
        assert_eq!(r.headers()[header::CONTENT_TYPE], "image/webp");
        assert_eq!(text(r).await, "thumbnail:0704-aaaa");
        let r = send(&env, page("/immich/assets/0704-aaaa/thumbnail?size=preview", Some(&env.tim))).await;
        assert_eq!(text(r).await, "preview:0704-aaaa");
        let r = send(&env, page("/immich/assets/..%2Fusers/thumbnail", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page("/immich/assets/0704-aaaa/thumbnail", None)).await.status(), StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn this_is_me_recentres_the_tree_and_future_days_are_refused() {
        let env = setup("claimme");
        let placeholder = me_id(&env);
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"action="/people/{avery}/me""#)));
        assert_eq!(send(&env, form(&format!("/people/{avery}/me"), &env.other, "")).await.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("/people/{avery}/me"), &env.tim, "")).await;
        assert_eq!(location(&r), "/tree");
        let body = text(send(&env, page("/tree", Some(&env.tim))).await).await;
        assert!(body.contains("1 person in your tree"), "the empty placeholder is gone");
        assert!(people::get_person(&env.state.people, TIM, &placeholder).unwrap().is_none());
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains("(you)") && !body.contains(&format!(r#"action="/people/{avery}/me""#)));

        // Journal: no stories about days that haven't happened.
        let tomorrow = {
            let t = crate::journal::today();
            let n = crate::tree::days_from_civil(t[..4].parse().unwrap(), t[5..7].parse().unwrap(), t[8..10].parse().unwrap());
            let (y, m, d) = crate::tree::civil_from_days(n + 1);
            format!("{y:04}-{m:02}-{d:02}")
        };
        let r = send(&env, form("/journal", &env.tim, &format!("person={avery}&date={tomorrow}&title=Soon"))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert!(text(r).await.contains("Pick today or an earlier day."));
        let body = text(send(&env, page(&format!("/journal/new?d={tomorrow}"), Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"value="{}""#, crate::journal::today())), "a future day becomes today");
        assert!(body.contains(&format!(r#"max="{}""#, crate::journal::today())));
        let body = text(send(&env, page(&format!("/journal?m={}&d={tomorrow}", &tomorrow[..7]), Some(&env.tim))).await).await;
        assert!(body.contains("This day hasn't happened yet.") && body.contains("day future"));
    }
}
