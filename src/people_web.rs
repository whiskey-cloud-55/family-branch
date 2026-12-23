//! People pages: import contacts, list people, mark fields private.
//! Every handler needs a session and only ever touches the signed-in account's tree.

use crate::{auth, db, immich, pages, people, tree, vcard, AppState};
use axum::{
    extract::{Multipart, Path, Query, RawQuery, State},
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
    /// Who the tree is centred on (default: you).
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

/// The vCards in every "file" part of an upload.
async fn read_cards(mp: &mut Multipart) -> Result<Vec<vcard::Card>, Response> {
    let mut cards = Vec::new();
    loop {
        match mp.next_field().await {
            Ok(Some(field)) => {
                if field.name() != Some("file") {
                    continue;
                }
                match field.bytes().await {
                    Ok(bytes) => cards.extend(vcard::parse(&String::from_utf8_lossy(&bytes))),
                    Err(e) => return Err((StatusCode::BAD_REQUEST, format!("Upload failed: {e}")).into_response()),
                }
            }
            Ok(None) => break,
            Err(e) => return Err((StatusCode::BAD_REQUEST, format!("Upload failed: {e}")).into_response()),
        }
    }
    Ok(cards)
}

/// Imports every contact in the upload at once. The People page now goes through the review
/// steps below instead; this stays for scripts and tests.
pub async fn import(State(s): State<AppState>, headers: HeaderMap, mut mp: Multipart) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let cards = match read_cards(&mut mp).await {
        Ok(c) => c,
        Err(r) => return r,
    };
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

/// An upload waiting for the user to pick who to import.
struct Pending {
    owner: String,
    cards: Vec<vcard::Card>,
    at: std::time::Instant,
}

const PENDING_TTL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Uploads between the review step and the confirm step, by token. Memory only: a restart means
/// uploading again. Photos are never kept (the parser drops them), so these stay small.
fn pending() -> &'static std::sync::Mutex<HashMap<String, Pending>> {
    static P: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Pending>>> = std::sync::OnceLock::new();
    P.get_or_init(Default::default)
}

/// Keep `cards` for `owner` (replacing their earlier upload) and return its token.
fn stash(owner: &str, cards: Vec<vcard::Card>) -> String {
    let mut buf = [0u8; 16];
    getrandom::getrandom(&mut buf).expect("system random");
    let token: String = buf.iter().map(|b| format!("{b:02x}")).collect();
    let mut p = pending().lock().unwrap_or_else(|e| e.into_inner());
    p.retain(|_, v| v.at.elapsed() < PENDING_TTL && v.owner != owner);
    p.insert(token.clone(), Pending { owner: owner.to_string(), cards, at: std::time::Instant::now() });
    token
}

fn pending_cards(owner: &str, token: &str) -> Option<Vec<vcard::Card>> {
    let p = pending().lock().unwrap_or_else(|e| e.into_inner());
    p.get(token).filter(|v| v.owner == owner && v.at.elapsed() < PENDING_TTL).map(|v| v.cards.clone())
}

/// Whose upload: the account, within this server's data folder. Tests run many servers in one
/// process with the same account ids; this keeps their uploads apart.
fn upload_owner(s: &AppState, owner: &str) -> String {
    format!("{:p}/{owner}", std::sync::Arc::as_ptr(&s.people))
}

fn pending_drop(token: &str) {
    pending().lock().unwrap_or_else(|e| e.into_inner()).remove(token);
}

/// Step 1: how to export, and where to upload.
pub async fn import_page(State(s): State<AppState>, headers: HeaderMap) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => Html(pages::import_page(&account_menu(&s, &a), None)).into_response(),
        Err(r) => r,
    }
}

/// Step 2: read the upload and show every contact with a tick box. Nothing is added yet.
pub async fn import_preview(State(s): State<AppState>, headers: HeaderMap, mut mp: Multipart) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    let menu = account_menu(&s, &a);
    let cards = match read_cards(&mut mp).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if cards.is_empty() {
        let msg = "No contacts found in that file. In Contacts, select people and choose File → Export → Export vCard.";
        return (StatusCode::BAD_REQUEST, Html(pages::import_page(&menu, Some(msg)))).into_response();
    }
    let rows = match people::plan_import(&s.people, owner, &cards) {
        Ok(r) => r,
        Err(e) => {
            warn!("planning import for {owner} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't read your people.").into_response();
        }
    };
    let token = stash(&upload_owner(&s, owner), cards);
    let view = pages::ImportReview { token: &token, rows: &rows, notice: None, ticked: None };
    Html(pages::import_review(&menu, &view)).into_response()
}

/// Step 3: import only the ticked contacts, then say what happened.
pub async fn import_confirm(State(s): State<AppState>, headers: HeaderMap, Form(pairs): Form<Vec<(String, String)>>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    let menu = account_menu(&s, &a);
    let mut token = String::new();
    let mut picks: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for (k, v) in pairs {
        match k.as_str() {
            "token" => token = v,
            "pick" => {
                if let Ok(i) = v.parse::<usize>() {
                    picks.insert(i);
                }
            }
            _ => {}
        }
    }
    let Some(cards) = pending_cards(&upload_owner(&s, owner), &token) else {
        let msg = "That upload has expired. Choose the file again.";
        return (StatusCode::GONE, Html(pages::import_page(&menu, Some(msg)))).into_response();
    };
    let rows = match people::plan_import(&s.people, owner, &cards) {
        Ok(r) => r,
        Err(e) => {
            warn!("planning import for {owner} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't read your people.").into_response();
        }
    };
    // Only cards that exist and have a name can be imported.
    picks.retain(|i| rows.get(*i).is_some_and(|r| r.name.is_some()));
    if picks.is_empty() {
        let view = pages::ImportReview { token: &token, rows: &rows, notice: Some("Tick at least one person to import."), ticked: Some(&picks) };
        return (StatusCode::BAD_REQUEST, Html(pages::import_review(&menu, &view))).into_response();
    }
    let chosen: Vec<vcard::Card> = cards.into_iter().enumerate().filter(|(i, _)| picks.contains(i)).map(|(_, c)| c).collect();
    let sum = match people::import_cards(&s.people, owner, &chosen) {
        Ok(sum) => sum,
        Err(e) => {
            warn!("import for {owner} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "The import failed; nothing was changed.").into_response();
        }
    };
    pending_drop(&token);
    info!("user {owner} imported contacts: {} new, {} updated", sum.created, sum.updated);
    let list = people::list_people(&s.people, owner).unwrap_or_default();
    let added: Vec<(&str, &str)> = sum
        .added
        .iter()
        .take(10)
        .filter_map(|id| list.iter().find(|p| &p.id == id))
        .map(|p| (p.id.as_str(), p.display_name.as_str()))
        .collect();
    let view = pages::ImportDone {
        created: sum.created,
        updated: sum.updated,
        added,
        ignored: sum.ignored.iter().map(|(k, n)| (k.as_str(), *n)).collect(),
    };
    Html(pages::import_done(&menu, &view)).into_response()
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
    // The form only shows the label for Other; drop one typed before switching to another kind.
    let label = if f.kind == "custom" { f.label.as_str() } else { "" };
    let result = people::add_field(&s.people, &a.immich_user_id, &id, &f.kind, label, &f.value);
    match result {
        Ok(Some(fid)) if f.from == "person" => Redirect::to(&format!("/people/{id}#f-{id}-{fid}")).into_response(),
        Ok(Some(fid)) => Redirect::to(&format!("/people#f-{id}-{fid}")).into_response(),
        Ok(None) => {
            let msg = "Pick a kind of detail and enter a value. Other needs a label too.";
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

/// Home: the signed-in person's family tree, rooted at them (`?p=` centres it on
/// someone else, `?g=` sets the generations); each card opens that person's page.
/// Then "Around you": their closest
/// family, recent stories, faces to review and birthdays coming up.
pub async fn home(State(s): State<AppState>, headers: HeaderMap, Query(q): Query<TreeQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    // `ensure_self` returns whoever the account has claimed as "me" (see "This is me").
    let loaded = people::ensure_self(&s.people, owner, &a.name).and_then(|me| {
        Ok((me.clone(), people::list_people(&s.people, owner)?, people::relationships(&s.people, owner)?, crate::journal::entries(&s.people, owner, Some(&me))?))
    });
    let (me_id, list, rels, mut mine) = match loaded {
        Ok(x) => x,
        Err(e) => {
            warn!("loading home for {owner} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your tree.").into_response();
        }
    };
    let Some(me) = list.iter().find(|p| p.id == me_id) else {
        warn!("home for {owner}: self {me_id} missing from the people list");
        return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your tree.").into_response();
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
    // Entries come oldest first: newest three, newest first.
    mine.reverse();
    mine.truncate(3);
    let (y, m, d) = tree::today();
    let around = pages::HomeView {
        me,
        family: pages::immediate_family(&me_id, &list, &rels),
        recent: mine,
        today: format!("{y:04}-{m:02}-{d:02}"),
        others: list.len() > 1,
        suggestions,
        open_faces,
        faces_error,
        upcoming: pages::upcoming_birthdays(&list, (y, m, d), 60),
    };

    // Rooted at you, or at whoever `?p=` names (someone else's id falls back to you).
    let by_id: HashMap<String, &people::PersonView> = list.iter().map(|p| (p.id.clone(), p)).collect();
    let root = q.p.filter(|p| by_id.contains_key(p)).unwrap_or_else(|| me_id.clone());
    let ids: Vec<String> = list.iter().map(|p| p.id.clone()).collect();
    let t = tree::build(&root, &ids, &rels);
    let gens = q.g.unwrap_or(3).clamp(2, 4);
    let layout = tree::layout(&t, &rels, &tree::pick_generations(&t, gens));
    let view = pages::TreeView { tree: &t, layout: &layout, by_id: &by_id, rels: &rels, root, gens, shared: None, home: Some(&around) };
    Html(pages::tree_page(&account_menu(&s, &a), &view)).into_response()
}

/// `/tree` was the tree's own page before Home became the tree: keep old links working.
pub async fn tree_redirect(RawQuery(q): RawQuery) -> Response {
    match q.filter(|q| !q.is_empty()) {
        Some(q) => Redirect::to(&format!("/?{q}")).into_response(),
        None => Redirect::to("/").into_response(),
    }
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

#[derive(Deserialize, Default)]
pub struct PhotosQuery {
    pub n: Option<usize>,
}

/// Photos of one person, from the face they're linked to in Immich.
pub async fn photos(State(s): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PhotosQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let person = match people::get_person(&s.people, &a.immich_user_id, &id) {
        Ok(Some(p)) => p,
        Ok(None) => return (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Err(e) => {
            warn!("loading person {id} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load that person.").into_response();
        }
    };
    let step = pages::PHOTOS_STEP;
    let asked = (q.n.unwrap_or(step).clamp(step, pages::PHOTOS_MAX) / step).max(1) * step;
    let state = match (user_key(&s, &a).filter(|_| !s.immich_url.is_empty()), &person.immich_person_id) {
        (None, _) => pages::PhotosState::NoImmich,
        (Some(_), None) => pages::PhotosState::NotLinked,
        (Some(key), Some(iid)) => match immich::search_photos(&s.http, &s.immich_url, &key, immich::PhotoSearch::Person(iid), asked).await {
            Ok(list) => pages::PhotosState::Loaded(list),
            Err(e) => {
                warn!("loading photos of {id} failed: {e}");
                pages::PhotosState::Failed
            }
        },
    };
    let view = pages::PhotosView { person: &person, state, asked };
    Html(pages::photos_page(&account_menu(&s, &a), &view)).into_response()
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

#[derive(Deserialize)]
pub struct RelativeQuery {
    #[serde(rename = "as")]
    kind: Option<String>,
    q: Option<String>,
    /// The person just added, to confirm it.
    added: Option<String>,
}

#[derive(Deserialize)]
pub struct RelativeForm {
    #[serde(rename = "as", default)]
    kind: String,
    /// An existing person to link, or empty to make one from `name`.
    #[serde(default)]
    other: String,
    #[serde(default)]
    name: String,
}

/// "Add a relative" page for `id`: step 1 picks the kind, step 2 picks or creates the person.
async fn render_relative(
    s: &AppState,
    a: &db::Account,
    id: &str,
    kind: Option<&str>,
    q: &str,
    added: Option<&str>,
    notice: Option<&str>,
    status: StatusCode,
) -> Response {
    let owner = &a.immich_user_id;
    let loaded = people::ensure_self(&s.people, owner, &a.name)
        .and_then(|_| Ok((people::list_people(&s.people, owner)?, people::relationships(&s.people, owner)?)));
    let (list, rels) = match loaded {
        Ok(x) => x,
        Err(e) => {
            warn!("loading add-relative for {owner} failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your people.").into_response();
        }
    };
    let Some(anchor) = list.iter().find(|p| p.id == id) else {
        return (StatusCode::NOT_FOUND, "No such person.").into_response();
    };
    // Only the four known kinds; anything else shows step 1 again.
    let kind = kind.and_then(people::Relation::parse).map(people::Relation::phrase);
    // Anyone already linked to them, in any way, is left out: those pairs can't be linked twice.
    let linked: std::collections::HashSet<String> = rels.iter().filter_map(|r| r.from_side(id)).map(|(o, _)| o).collect();
    let needle = q.trim().to_lowercase();
    let mut matches: Vec<&people::PersonView> = list
        .iter()
        .filter(|p| p.id != id && !linked.contains(&p.id))
        .filter(|p| needle.is_empty() || p.display_name.to_lowercase().contains(&needle))
        .collect();
    matches.sort_by(|a, b| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
    let matched = matches.len();
    matches.truncate(pages::RELATIVE_CANDIDATES);
    // "Theo is now Tim's child." for the person just added.
    let added = added.and_then(|pid| list.iter().find(|p| p.id == pid)).map(|p| {
        let how = kind.unwrap_or("relative");
        format!("{} is now {}'s {how}.", p.display_name, anchor.display_name)
    });
    let view = pages::RelativeView { anchor, kind, q, candidates: matches, matched, added, notice };
    (status, Html(pages::add_relative_page(&account_menu(s, a), &view))).into_response()
}

pub async fn add_relative_page(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<RelativeQuery>,
) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => {
            render_relative(&s, &a, &id, q.kind.as_deref(), q.q.as_deref().unwrap_or(""), q.added.as_deref(), None, StatusCode::OK).await
        }
        Err(r) => r,
    }
}

/// Link an existing person, or a new one made from `name`, as `id`'s parent, partner, child or
/// sibling. "Who is Tim's parent?" means the chosen person is the parent: they are linked as
/// "`other` is the parent of `id`".
pub async fn add_relative(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<RelativeForm>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    let Some(relation) = people::Relation::parse(&f.kind) else {
        return render_relative(&s, &a, &id, None, "", None, Some("Pick how they're related first."), StatusCode::BAD_REQUEST).await;
    };
    let kind = relation.phrase();
    match people::get_person(&s.people, owner, &id) {
        Ok(Some(_)) => {}
        Ok(None) => return (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Err(e) => {
            warn!("add relative for {id} failed: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    let other = if !f.other.trim().is_empty() {
        f.other.trim().to_string()
    } else {
        match people::add_person(&s.people, owner, &f.name) {
            Ok(Some(new_id)) => new_id,
            Ok(None) => {
                return render_relative(&s, &a, &id, Some(kind), "", None, Some("Enter a name (up to 200 characters)."), StatusCode::BAD_REQUEST).await;
            }
            Err(e) => {
                warn!("adding a person for {id} failed: {e}");
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
        }
    };
    match people::add_relationship(&s.people, owner, &other, relation, &id) {
        Ok(people::RelResult::Added) | Ok(people::RelResult::AlreadyThere) => {
            Redirect::to(&format!("/people/{id}/relatives/new?as={kind}&added={other}")).into_response()
        }
        Ok(people::RelResult::Contradicts) => {
            let msg = "Those two are already linked in a way that conflicts (for example, a parent can't also be a partner). Remove that link first.";
            render_relative(&s, &a, &id, Some(kind), "", None, Some(msg), StatusCode::CONFLICT).await
        }
        Ok(people::RelResult::Invalid) => {
            render_relative(&s, &a, &id, Some(kind), "", None, Some("Pick someone from your tree."), StatusCode::BAD_REQUEST).await
        }
        Err(e) => {
            warn!("adding relative for {id} failed: {e}");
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
            Redirect::to("/").into_response()
        }
        Ok(people::SelfChange::Already) => Redirect::to("/").into_response(),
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
        let r = send(&env, page("/", Some(&env.tim))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Family tree") && body.contains("<b>Tim</b>") && body.contains("You"));
        assert!(body.contains("Your tree starts with you") && body.contains(r##"href="/people#add-people""##));
    }

    #[tokio::test]
    async fn adding_a_relationship_places_them_in_the_tree() {
        let env = setup("rel");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        // Before: not connected.
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains("Not connected to you yet"));
        assert!(body.contains("You have 1 person but none are connected yet"));
        let r = send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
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
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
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
        // Only Other has a label, and it needs one.
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.tim, "kind=custom&label=&value=9&from=person")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let r = send(&env, form(&format!("/people/{id}/fields"), &env.tim, "kind=custom&label=Shoe+size&value=9&from=person")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let p = people::get_person(&env.state.people, TIM, &id).unwrap().unwrap();
        let label = |kind: &str| p.fields.iter().find(|f| f.kind == kind).unwrap().label.clone();
        assert_eq!((label("phone").as_str(), label("custom").as_str()), ("", "Shoe size"));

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
        // Home is your tree, with "Around you" below it.
        assert!(body.contains("Family tree") && body.contains("Your tree starts with you") && body.contains("Around you"));
        assert!(!body.contains("Three ways in") && !body.contains("Open my profile"), "no big You card");
        assert!(body.contains("No relatives added yet") && body.contains("No stories about you yet"));
        assert!(body.contains("New story") && body.contains("Coming up"));
        assert!(!body.contains(r#"href="/tree""#) && !body.contains(">Tree</a>"), "no separate Tree link");
        // Avery's name matches an unlinked Immich face; the unnamed one is counted, the hidden one isn't.
        assert!(body.contains("Faces to review") && body.contains("/immich/people/aaaa-1111/thumbnail"));
        assert!(body.contains(&format!(r#"href="/people/{avery}#immich""#)));
        assert!(body.contains("1 other face in Immich isn&#39;t linked") || body.contains("1 other face in Immich isn't linked"));
        assert!(!body.contains("Hidden Face"));
        // Once linked, she is no longer suggested.
        send(&env, form(&format!("/people/{avery}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(!body.contains(&format!(r#"href="/people/{avery}#immich""#)));
        assert!(body.contains("No suggested matches"));
    }

    #[tokio::test]
    async fn home_centres_on_whoever_you_claim_as_you() {
        let env = setup("homeme");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-04&title=My+day"))).await;
        send(&env, form("/journal", &env.tim, &format!("person={avery}&date=2026-07-05&title=Her+day"))).await;
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"<a class="tcard root" href="/people/{me}""#)) && body.contains("Around you"));
        // Immediate family with how they relate to you; only your own stories.
        assert!(body.contains("Avery Example") && body.contains("Child · Born 2019"));
        assert!(body.contains("My day") && !body.contains("Her day"));
        assert!(body.contains(&format!("/people/{me}/journal?m=2026-07&amp;d=2026-07-04#e-")));
        // Claim Avery as you: Home is about her, and Tim is her parent.
        let r = send(&env, form(&format!("/people/{avery}/me"), &env.tim, "")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"<a class="tcard root" href="/people/{avery}""#)), "the tree centres on her");
        assert!(body.contains("Parent") && body.contains("Her day") && !body.contains("My day"));
    }

    #[tokio::test]
    async fn add_relative_picks_a_kind_then_a_person_or_a_new_name() {
        let env = setup("addrel");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        // Step 1 only: four kinds, no step 2 yet.
        let body = text(send(&env, page(&format!("/people/{me}/relatives/new"), Some(&env.tim))).await).await;
        assert!(body.contains("Add a relative") && body.contains("How are they related to Tim?"));
        for k in ["Parent", "Partner", "Child", "Sibling"] {
            assert!(body.contains(&format!("<b>{k}</b>")), "{k}");
        }
        assert!(!body.contains("Someone already in your tree"));
        // An unknown kind is ignored; a real one shows step 2 with Avery to choose.
        let body = text(send(&env, page(&format!("/people/{me}/relatives/new?as=cousin"), Some(&env.tim))).await).await;
        assert!(!body.contains("Someone already in your tree"));
        let body = text(send(&env, page(&format!("/people/{me}/relatives/new?as=child"), Some(&env.tim))).await).await;
        assert!(body.contains("Who is Tim's child?") && body.contains("Someone already in your tree"));
        assert!(body.contains(&format!(r#"name="other" value="{avery}""#)));
        // Search is escaped and narrows the list.
        let body = text(send(&env, page(&format!("/people/{me}/relatives/new?as=child&q=%3Cb%3E"), Some(&env.tim))).await).await;
        assert!(body.contains(r#"value="&lt;b&gt;""#) && body.contains("No one matches"));
        // Choose Avery as Tim's child: back to the page with a confirmation, and she is no longer offered.
        let r = send(&env, form(&format!("/people/{me}/relatives"), &env.tim, &format!("as=child&other={avery}"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&r), format!("/people/{me}/relatives/new?as=child&added={avery}"));
        let body = text(send(&env, page(&location(&r), Some(&env.tim))).await).await;
        assert!(body.contains("Avery Example is now Tim&#39;s child."));
        assert!(!body.contains(&format!(r#"name="other" value="{avery}""#)));
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains("is the <strong>child</strong> of"));
        // A new name makes a person and links them (Robin is Tim's partner).
        let r = send(&env, form(&format!("/people/{me}/relatives"), &env.tim, "as=partner&name=Robin+Sample")).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let robin = person_id(&env, TIM, "Robin Sample");
        assert_eq!(location(&r), format!("/people/{me}/relatives/new?as=partner&added={robin}"));
        let body = text(send(&env, page(&format!("/people/{me}"), Some(&env.tim))).await).await;
        assert!(body.contains("<strong>partner</strong>") && body.contains("Robin Sample"));
    }

    #[tokio::test]
    async fn add_relative_rejects_bad_input() {
        let env = setup("addrelbad");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        let url = format!("/people/{me}/relatives");
        assert_eq!(send(&env, form(&url, &env.tim, &format!("as=cousin&other={avery}"))).await.status(), StatusCode::BAD_REQUEST);
        let r = send(&env, form(&url, &env.tim, "as=parent&name=++")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert!(text(r).await.contains("Enter a name"));
        // Not someone in your tree, and not yourself.
        assert_eq!(send(&env, form(&url, &env.tim, "as=parent&other=nobody")).await.status(), StatusCode::BAD_REQUEST);
        assert_eq!(send(&env, form(&url, &env.tim, &format!("as=parent&other={me}"))).await.status(), StatusCode::BAD_REQUEST);
        // Already parent and child: can't also be partners.
        send(&env, form(&url, &env.tim, &format!("as=child&other={avery}"))).await;
        assert_eq!(send(&env, form(&url, &env.tim, &format!("as=partner&other={avery}"))).await.status(), StatusCode::CONFLICT);
        // Other people's trees and signed-out visitors don't get in.
        assert_eq!(send(&env, page(&format!("/people/{me}/relatives/new"), Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, form(&url, &env.other, "as=parent&name=Eve")).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(location(&send(&env, page(&format!("/people/{me}/relatives/new"), None)).await), "/login");
    }

    fn upload_to(uri: &str, cookie: &str, vcf: &str) -> Request<Body> {
        let body = format!(
            "--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"c.vcf\"\r\nContent-Type: text/vcard\r\n\r\n{vcf}\r\n--XyZ--\r\n"
        );
        Request::post(uri)
            .header(header::CONTENT_TYPE, "multipart/form-data; boundary=XyZ")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .unwrap()
    }

    fn token_in(body: &str) -> String {
        let after = body.split(r#"name="token" value=""#).nth(1).expect("review page carries a token");
        after.split('"').next().unwrap().to_string()
    }

    const ROBIN: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Robin Sample\r\nEMAIL:r@example.com\r\nEND:VCARD\r\n";
    const NAMELESS: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nTEL:+1 555 010 0002\r\nEND:VCARD\r\n";

    #[tokio::test]
    async fn import_reviews_first_then_adds_only_the_ticked() {
        let env = setup("importflow");
        // Step 1.
        let body = text(send(&env, page("/people/import", Some(&env.tim))).await).await;
        assert!(body.contains("Export a vCard file") && body.contains(r#"action="/people/import/preview""#));
        assert_eq!(location(&send(&env, page("/people/import", None)).await), "/login");
        // Step 2: everyone is listed and ticked (a short list), nothing is added.
        let r = send(&env, upload_to("/people/import/preview", &env.tim, &format!("{CARD}{ROBIN}{NAMELESS}"))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Choose who to bring in") && body.contains("2 contacts found: 2 new, 0 already in your tree."));
        assert!(body.contains("1 without a name"));
        assert_eq!(body.matches(" checked>").count(), 2);
        assert!(body.contains("Avery Example") && body.contains("Phone · Birthday") && body.contains("Robin Sample"));
        let token = token_in(&body);
        let all = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(!all.contains("Robin Sample") && !all.contains("Avery Example"), "nothing is added until you confirm");
        // Step 3: only Robin (index 1) is imported.
        let r = send(&env, form("/people/import/confirm", &env.tim, &format!("token={token}&pick=1&pick=2&pick=99"))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = text(r).await;
        assert!(body.contains("Contacts imported") && body.contains("<b>1</b><span>person added</span>") && body.contains("Robin Sample"));
        let all = text(send(&env, page("/people", Some(&env.tim))).await).await;
        assert!(all.contains("Robin Sample") && !all.contains("Avery Example"));
        // The upload is used up.
        let r = send(&env, form("/people/import/confirm", &env.tim, &format!("token={token}&pick=1"))).await;
        assert_eq!(r.status(), StatusCode::GONE);
        assert!(text(r).await.contains("expired"));
    }

    #[tokio::test]
    async fn import_review_marks_updates_and_needs_a_tick() {
        let env = setup("importtick");
        send(&env, upload(&env.tim, ROBIN)).await;
        let r = send(&env, upload_to("/people/import/preview", &env.tim, ROBIN)).await;
        let body = text(r).await;
        assert!(body.contains("1 contact found: 0 new, 1 already in your tree.") && body.contains("Updates existing"));
        let token = token_in(&body);
        // Nothing ticked: back to the list with a message, and the upload is kept.
        let r = send(&env, form("/people/import/confirm", &env.tim, &format!("token={token}"))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert!(text(r).await.contains("Tick at least one person"));
        // Someone else can't use your upload.
        let r = send(&env, form("/people/import/confirm", &env.other, &format!("token={token}&pick=0"))).await;
        assert_eq!(r.status(), StatusCode::GONE);
        let r = send(&env, form("/people/import/confirm", &env.tim, &format!("token={token}&pick=0"))).await;
        assert!(text(r).await.contains("<b>0</b><span>people added</span>"));
    }

    #[tokio::test]
    async fn a_big_address_book_starts_unticked_and_a_bad_file_is_refused() {
        let env = setup("importbig");
        let many: String = (0..41)
            .map(|i| format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Contact {i}\r\nEND:VCARD\r\n"))
            .collect();
        let body = text(send(&env, upload_to("/people/import/preview", &env.tim, &many)).await).await;
        assert!(body.contains("41 contacts found") && body.contains("That's a lot of people"));
        assert_eq!(body.matches(" checked>").count(), 0);
        let r = send(&env, upload_to("/people/import/preview", &env.tim, "not a vcard")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert!(text(r).await.contains("No contacts found"));
    }

    #[tokio::test]
    async fn my_profile_has_the_people_link_up_top_and_others_do_not() {
        let env = setup("profilenav");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        let mine = text(send(&env, page(&format!("/people/{me}"), Some(&env.tim))).await).await;
        assert!(mine.contains(r#"<nav class="subnav""#));
        assert!(mine.contains(&format!(r#"<a href="/people/{me}/journal">Journal</a>"#)));
        let hers = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(!hers.contains(r#"<nav class="subnav""#));
    }

    #[tokio::test]
    async fn photos_page_shows_a_linked_persons_photos_by_month() {
        let env = setup_with_immich("photospage").await;
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        // Not linked yet: asks to pick a face.
        let body = text(send(&env, page(&format!("/people/{avery}/photos"), Some(&env.tim))).await).await;
        assert!(body.contains("face first") && body.contains("Pick their face"));
        assert!(!text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await.contains("See their photos"));
        send(&env, form(&format!("/people/{avery}/immich"), &env.tim, "immich_person_id=aaaa-1111")).await;
        let body = text(send(&env, page(&format!("/people/{avery}/photos"), Some(&env.tim))).await).await;
        assert!(body.contains("Photos of Avery Example") && body.contains("1 photo."));
        assert!(body.contains("January 2025") && body.contains("/immich/assets/feed-0001/thumbnail?size=preview"));
        assert!(!body.contains("Show more"));
        assert!(text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await.contains(&format!("/people/{avery}/photos")));
        assert_eq!(send(&env, page("/people/nope/photos", Some(&env.tim))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(location(&send(&env, page(&format!("/people/{avery}/photos"), None)).await), "/login");
    }

    #[tokio::test]
    async fn photos_page_without_immich_says_so() {
        let env = setup("photosnone");
        send(&env, upload(&env.tim, CARD)).await;
        let avery = person_id(&env, TIM, "Avery Example");
        let body = text(send(&env, page(&format!("/people/{avery}/photos"), Some(&env.tim))).await).await;
        assert!(body.contains("Not connected to Immich"));
    }

    #[tokio::test]
    async fn home_without_immich_says_so() {
        let env = setup("homenoimmich");
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains("Not connected to Immich."));
        assert!(body.contains("Home</a>"));
    }

    #[tokio::test]
    async fn tree_cards_open_people_and_p_recentres_the_tree() {
        let env = setup("treepage");
        send(&env, upload(&env.tim, CARD)).await;
        let me = me_id(&env);
        let avery = person_id(&env, TIM, "Avery Example");
        send(&env, form(&format!("/people/{avery}/relationships"), &env.tim, &format!("relation=child&other={me}"))).await;
        // Default: centred on you; every card opens that person's page; no side panel.
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"<a class="tcard root" href="/people/{me}""#)));
        assert!(body.contains(&format!(r#"<a class="tcard" href="/people/{avery}""#)));
        assert!(!body.contains("Selected person") && !body.contains(">Selected<") && !body.contains("centred on"));
        // ?p= centres the tree on Avery, with labels from her side.
        let body = text(send(&env, page(&format!("/?p={avery}&g=2"), Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"<a class="tcard root" href="/people/{avery}""#)) && body.contains("centred on Avery Example"));
        assert!(body.contains("<b>Tim</b><span>Parent</span>") && body.contains("Born 2019"));
        assert!(body.contains(r#"class="on" aria-current="true">2 generations"#));
        // Each person page links back to the tree centred on them.
        let body = text(send(&env, page(&format!("/people/{avery}"), Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"href="/?p={avery}">Show in tree</a>"#)));
        // Old /tree links land on Home, keeping the selection.
        let r = send(&env, page(&format!("/tree?p={avery}&g=2"), Some(&env.tim))).await;
        assert_eq!(location(&r), format!("/?p={avery}&g=2"));
        assert_eq!(location(&send(&env, page("/tree", Some(&env.tim))).await), "/");
        // Someone else's id falls back to you.
        let body = text(send(&env, page("/?p=999999&g=9", Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"<a class="tcard root" href="/people/{me}""#)) && body.contains(r#"class="on" aria-current="true">4 generations"#));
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
        // The empty search offers to add that name as a new person (escaped).
        assert!(body.contains(r#"action="/people/new""#) && body.contains(r#"name="name" value="&lt;b&gt;""#));
    }

    // ------------------------------------------------------------ journal

    fn location(r: &Response) -> String {
        r.headers()[header::LOCATION].to_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn journal_entries_are_written_on_a_day_with_photos_from_that_day() {
        let env = setup_with_immich("journal").await;
        let me = me_id(&env);
        let day = format!("/people/{me}/journal?m=2026-07&d=2026-07-04");
        let body = text(send(&env, page(&day, Some(&env.tim))).await).await;
        assert!(body.contains("July 2026") && body.contains("July 4, 2026") && body.contains("No stories about Tim yet") && body.contains("Your journal"));
        assert!(body.contains("Write the first story") && body.contains(&format!(r#"href="/journal/new?d=2026-07-04&amp;p={me}""#)));

        // The form offers photos taken that day (local time), not the next day's.
        let body = text(send(&env, page("/journal/new?d=2026-07-04", Some(&env.tim))).await).await;
        assert!(body.contains(r#"value="0704-aaaa""#) && !body.contains("0705-bbbb"));
        assert!(body.contains(r#"value="2026-07-04""#));

        let r = send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-04&title=Fireworks&story=From+the+hill.%0D%0A%0D%0A%3Cb%3EBig%3C%2Fb%3E&photo=0704-aaaa&photo=..%2Fx"))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let loc = location(&r);
        assert!(loc.starts_with(&format!("/people/{me}/journal?m=2026-07&d=2026-07-04#e-")), "{loc}");
        let id = loc.rsplit("#e-").next().unwrap().to_string();
        let e = crate::journal::get(&env.state.people, TIM, &me, &id).unwrap().unwrap();
        assert_eq!(e.doc.photos, ["0704-aaaa"], "bad ids dropped");
        assert_eq!(e.doc.story, "From the hill.\n\n<b>Big</b>");

        let body = text(send(&env, page(&day, Some(&env.tim))).await).await;
        assert!(body.contains("Fireworks") && body.contains("<p>From the hill.</p>") && body.contains("Only you can see this."));
        assert!(body.contains("&lt;b&gt;Big") && !body.contains("<b>Big"), "stories are escaped");
        assert!(body.contains(r#"<span class="cnt">1</span>"#) && body.contains("/immich/assets/0704-aaaa/thumbnail"));
        // On the person page too.
        let body = text(send(&env, page(&format!("/people/{me}"), Some(&env.tim))).await).await;
        assert!(body.contains("Fireworks") && body.contains("New entry about Tim"));

        // Another account sees none of it and can't touch it.
        assert_eq!(send(&env, page(&day, Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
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
        assert_eq!(location(&r), format!("/people/{me}/journal?m=2026-07&d=2026-07-05#e-{id}"));
        let r = send(&env, form(&edit, &env.tim, &format!("person={me}&date=2026-02-30&title=x"))).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);

        let r = send(&env, form(&format!("{edit}/delete"), &env.tim, "")).await;
        assert_eq!(location(&r), format!("/people/{me}/journal?m=2026-07&d=2026-07-05"));
        assert!(crate::journal::entries(&env.state.people, TIM, None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn journal_offers_photos_of_a_linked_person_and_lives_on_each_person() {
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
        let mine = text(send(&env, page(&format!("/people/{me}/journal?m=2026-07&d=2026-07-04"), Some(&env.tim))).await).await;
        assert!(mine.contains("My day") && !mine.contains("Avery day") && mine.contains(r#"<span class="cnt">1</span>"#));
        let hers = text(send(&env, page(&format!("/people/{avery}/journal?m=2026-07&d=2026-07-04"), Some(&env.tim))).await).await;
        assert!(hers.contains("Avery day") && !hers.contains("My day") && hers.contains("Journal about Avery Example"));
        // Old /journal links land on that person's journal.
        let r = send(&env, page(&format!("/journal?m=2026-07&d=2026-07-04&p={avery}"), Some(&env.tim))).await;
        assert_eq!(location(&r), format!("/people/{avery}/journal?m=2026-07&d=2026-07-04"));
        assert_eq!(send(&env, page("/people/nobody/journal", Some(&env.tim))).await.status(), StatusCode::NOT_FOUND);
        // Unknown person: a form error, nothing written.
        let r = send(&env, form("/journal", &env.tim, "person=nobody&date=2026-07-04&title=x")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert_eq!(crate::journal::entries(&env.state.people, TIM, None).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn calendar_defaults_and_photo_thumbnails() {
        let env = setup_with_immich("jcal").await;
        let today = crate::journal::today();
        let me = me_id(&env);
        let j = format!("/people/{me}/journal");
        assert_eq!(location(&send(&env, page("/journal", Some(&env.tim))).await), j, "the old journal page is your own journal");
        let body = text(send(&env, page(&j, Some(&env.tim))).await).await;
        assert!(body.contains(&crate::journal::long_date(&today)) && body.contains("day today sel"));
        // Another month: its first day is selected. Junk falls back to today.
        let body = text(send(&env, page(&format!("{j}?m=1999-02"), Some(&env.tim))).await).await;
        assert!(body.contains("February 1, 1999"));
        let body = text(send(&env, page(&format!("{j}?m=x&d=2026-02-30"), Some(&env.tim))).await).await;
        assert!(body.contains(&crate::journal::long_date(&today)));
        assert_eq!(send(&env, page("/journal", None)).await.status(), StatusCode::SEE_OTHER);
        assert_eq!(send(&env, page(&j, None)).await.status(), StatusCode::SEE_OTHER);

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
        assert_eq!(location(&r), "/");
        let body = text(send(&env, page("/", Some(&env.tim))).await).await;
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
        let body = text(send(&env, page(&format!("/people/{avery}/journal?m={}&d={tomorrow}", &tomorrow[..7]), Some(&env.tim))).await).await;
        assert!(body.contains("This day hasn't happened yet.") && body.contains("day future"));
    }

    // ------------------------------------------------------------ groups

    #[tokio::test]
    async fn stories_are_shared_only_with_the_groups_ticked() {
        let env = setup_with_immich("groups").await;
        let me = me_id(&env);
        // Make a group; the other account and a relative without one join it.
        let r = send(&env, form("/groups", &env.tim, "name=Close+family")).await;
        let g = crate::groups::list(&env.state.people, TIM).unwrap()[0].id.clone();
        assert_eq!(location(&r), format!("/groups#g-{g}"));
        assert_eq!(send(&env, form("/groups", &env.tim, "name=+")).await.status(), StatusCode::BAD_REQUEST);
        let body = text(send(&env, page("/groups", Some(&env.tim))).await).await;
        assert!(body.contains("Close family") && body.contains(&format!(r#"<option value="{OTHER}">Other</option>"#)) && !body.contains("other@example.com"));
        assert!(!body.contains(&format!(r#"<option value="{TIM}">"#)), "you can't add yourself");
        send(&env, form(&format!("/groups/{g}/members"), &env.tim, &format!("user={OTHER}"))).await;
        let r = send(&env, form(&format!("/groups/{g}/members"), &env.tim, "name=Grandma")).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        let body = text(r).await;
        let at = body.find("/s/").expect("the new link is shown") + 3;
        let token = body[at..at + 64].to_string();
        assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
        let groups = crate::groups::list(&env.state.people, TIM).unwrap();
        assert_eq!(groups[0].members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Other", "Grandma"]);
        // Someone else can't touch Tim's groups.
        assert_eq!(send(&env, form(&format!("/groups/{g}/members"), &env.other, "name=Mallory")).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, form(&format!("/groups/{g}/delete"), &env.other, "")).await.status(), StatusCode::NOT_FOUND);

        // One private story and one shared with the group.
        let body = text(send(&env, page("/journal/new?d=2026-07-04", Some(&env.tim))).await).await;
        assert!(body.contains(&format!(r#"name="group" value="{g}""#)) && body.contains("Who can see this"));
        send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-04&title=Secret&photo=0704-aaaa"))).await;
        send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-05&title=Picnic&photo=0705-bbbb&group={g}&group=bogus"))).await;
        let shared = crate::journal::entries(&env.state.people, TIM, None).unwrap().into_iter().find(|e| e.doc.title == "Picnic").unwrap();
        assert_eq!(shared.doc.shared_with, [g.clone()], "unknown groups are dropped");
        let body = text(send(&env, page(&format!("/people/{me}/journal?m=2026-07&d=2026-07-05"), Some(&env.tim))).await).await;
        assert!(body.contains("Shared with Close family"));

        // The other account sees only the shared story, and only its photo.
        let body = text(send(&env, page("/shared", Some(&env.other))).await).await;
        assert!(body.contains("Picnic") && !body.contains("Secret") && body.contains("shared by Tim"));
        let r = send(&env, page(&format!("/shared/{TIM}/photos/0705-bbbb"), Some(&env.other))).await;
        assert_eq!(text(r).await, "thumbnail:0705-bbbb");
        assert_eq!(send(&env, page(&format!("/shared/{TIM}/photos/0704-aaaa"), Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page("/shared", None)).await.status(), StatusCode::SEE_OTHER);
        assert!(!text(send(&env, page("/shared", Some(&env.tim))).await).await.contains("Picnic"), "not 'shared with' yourself");

        // Grandma's link works without signing in, for the same story only.
        let r = send(&env, page(&format!("/s/{token}"), None)).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::REFERRER_POLICY], "same-origin");
        let body = text(r).await;
        assert!(body.contains("From Tim") && body.contains("For Grandma") && body.contains("Picnic") && !body.contains("Secret"));
        assert!(!body.contains("Sign out"), "no account menu");
        assert_eq!(text(send(&env, page(&format!("/s/{token}/photos/0705-bbbb?size=preview"), None)).await).await, "preview:0705-bbbb");
        assert_eq!(send(&env, page(&format!("/s/{token}/photos/0704-aaaa"), None)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&format!("/s/{}", "0".repeat(64)), None)).await.status(), StatusCode::NOT_FOUND);

        // Removing Grandma kills her link; deleting the group unshares the story.
        let grandma = groups[0].members[1].id.clone();
        send(&env, form(&format!("/groups/{g}/members/{grandma}/delete"), &env.tim, "")).await;
        assert_eq!(send(&env, page(&format!("/s/{token}"), None)).await.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("/groups/{g}/delete"), &env.tim, "")).await;
        assert_eq!(location(&r), "/groups");
        assert!(!text(send(&env, page("/shared", Some(&env.other))).await).await.contains("Picnic"));
    }

    #[tokio::test]
    async fn tree_and_details_are_shared_per_group() {
        let env = setup_with_immich("share-tree").await;
        let st = &env.state.people;
        let me = me_id(&env);
        let kid = people::add_person(st, TIM, "Kid Example").unwrap().unwrap();
        people::add_relationship(st, TIM, &kid, people::Relation::ChildOf, &me).unwrap();
        people::set_immich_person(st, TIM, &kid, Some("aaaa-1111")).unwrap();
        people::add_field(st, TIM, &kid, "phone", "", "+1 555 010 0003").unwrap();
        let secret = people::add_field(st, TIM, &kid, "email", "", "kid@example.com").unwrap().unwrap();
        people::set_field_private(st, TIM, &kid, secret, true).unwrap();

        send(&env, form("/groups", &env.tim, "name=Cousins")).await;
        let g = crate::groups::list(st, TIM).unwrap()[0].id.clone();
        send(&env, form(&format!("/groups/{g}/members"), &env.tim, &format!("user={OTHER}"))).await;
        let body = text(send(&env, form(&format!("/groups/{g}/members"), &env.tim, "name=Grandma")).await).await;
        let at = body.find("/s/").unwrap() + 3;
        let token = body[at..at + 64].to_string();

        // Nothing switched on yet: nothing to see.
        let tree = format!("/shared/{TIM}/tree");
        assert_eq!(send(&env, page(&tree, Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&format!("/s/{token}/tree"), None)).await.status(), StatusCode::NOT_FOUND);
        assert!(!text(send(&env, page("/shared", Some(&env.other))).await).await.contains("Family trees"));

        // The tree only: names, relationships and faces, but no contact details.
        let r = send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "tree=1")).await;
        assert_eq!(location(&r), format!("/groups#g-{g}"));
        assert_eq!(send(&env, form(&format!("/groups/{g}/shares"), &env.other, "tree=1&details=1")).await.status(), StatusCode::NOT_FOUND, "only the owner");
        let body = text(send(&env, page("/shared", Some(&env.other))).await).await;
        assert!(body.contains("Tim’s family") && body.contains(&format!(r#"href="{tree}""#)));
        let body = text(send(&env, page(&tree, Some(&env.other))).await).await;
        assert!(body.contains("Tim’s family tree") && body.contains("Kid Example") && body.contains(&format!("/shared/{TIM}/faces/{kid}")));
        assert!(!body.contains("aaaa-1111"), "Immich ids stay hidden");
        assert!(!body.contains("relatives/new"), "read-only");
        assert!(body.contains(r#"<div class="tcard"#) && !body.contains(&format!("/people/{kid}")), "plain cards, no person links");
        let person = format!("/shared/{TIM}/people/{kid}");
        let body = text(send(&env, page(&person, Some(&env.other))).await).await;
        assert!(body.contains("Kid Example is the <strong>child</strong>") && !body.contains("555 010") && !body.contains("kid@example.com"));
        assert_eq!(text(send(&env, page(&format!("/shared/{TIM}/faces/{kid}"), Some(&env.other))).await).await, "JPEG:aaaa-1111");
        assert_eq!(send(&env, page(&format!("/shared/{TIM}/faces/{me}"), Some(&env.other))).await.status(), StatusCode::NOT_FOUND, "no face linked");
        assert_eq!(send(&env, page(&format!("/shared/{OTHER}/tree"), Some(&env.tim))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&tree, None)).await.status(), StatusCode::SEE_OTHER);

        // Contact details too, but the private email never.
        send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "tree=1&details=1")).await;
        let body = text(send(&env, page(&person, Some(&env.other))).await).await;
        assert!(body.contains("+1 555 010 0003") && !body.contains("kid@example.com"));

        // Grandma's link: details without the tree means no faces or relationships.
        send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "details=1")).await;
        let body = text(send(&env, page(&format!("/s/{token}"), None)).await).await;
        assert!(body.contains(&format!("/s/{token}/people")) && !body.contains(&format!("/s/{token}/tree")));
        let r = send(&env, page(&format!("/s/{token}/tree"), None)).await;
        assert_eq!(location(&r), format!("/s/{token}/people"));
        let r = send(&env, page(&format!("/s/{token}/people/{kid}"), None)).await;
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        let body = text(r).await;
        assert!(body.contains("+1 555 010 0003") && !body.contains("kid@example.com") && !body.contains("Relationships") && !body.contains("Sign out"));
        assert_eq!(send(&env, page(&format!("/s/{token}/faces/{kid}"), None)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&format!("/s/{}/people", "0".repeat(64)), None)).await.status(), StatusCode::NOT_FOUND);

        // Tim disconnects (`auth::disconnect` deletes the account row): nothing stays shared.
        send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "tree=1&details=1")).await;
        send(&env, form("/journal", &env.tim, &format!("person={me}&date=2026-07-05&title=Picnic&photo=0705-bbbb&group={g}"))).await;
        let photo = format!("/shared/{TIM}/photos/0705-bbbb");
        let body = text(send(&env, page("/shared", Some(&env.other))).await).await;
        assert!(body.contains("Picnic") && body.contains("Tim’s family"));
        assert_eq!(send(&env, page(&photo, Some(&env.other))).await.status(), StatusCode::OK);
        db::delete_account(&auth::conn(&env.state), TIM).unwrap();
        let body = text(send(&env, page("/shared", Some(&env.other))).await).await;
        assert!(!body.contains("Picnic") && !body.contains("Tim’s family"));
        for gone in [tree.clone(), person.clone(), photo, format!("/shared/{TIM}/faces/{kid}"), format!("/shared/{TIM}/calendar"), format!("/s/{token}"), format!("/s/{token}/people")] {
            assert_eq!(send(&env, page(&gone, Some(&env.other))).await.status(), StatusCode::NOT_FOUND, "{gone}");
        }
        assert!(st.load_groups(TIM).unwrap().groups.len() == 1, "groups and tree files stay for reconnecting");
    }

    #[tokio::test]
    async fn groups_can_subscribe_to_birthdays_named_from_their_side() {
        let env = setup("group-cal");
        let st = &env.state.people;
        let me = me_id(&env);
        people::add_field(st, TIM, &me, "birthday", "", "1980-05-06").unwrap();
        let kid = people::add_person(st, TIM, "Kid Example").unwrap().unwrap();
        people::add_relationship(st, TIM, &kid, people::Relation::ChildOf, &me).unwrap();
        people::add_field(st, TIM, &kid, "birthday", "", "2019-04-01").unwrap();
        let sam = people::add_person(st, TIM, "Sam Example").unwrap().unwrap();
        let secret = people::add_field(st, TIM, &sam, "birthday", "", "1990-06-02").unwrap().unwrap();
        people::set_field_private(st, TIM, &sam, secret, true).unwrap();

        send(&env, form("/groups", &env.tim, "name=Family")).await;
        let g = crate::groups::list(st, TIM).unwrap()[0].id.clone();
        send(&env, form(&format!("/groups/{g}/members"), &env.tim, &format!("user={OTHER}"))).await;
        let body = text(send(&env, form(&format!("/groups/{g}/members"), &env.tim, "name=Grandma")).await).await;
        let at = body.find("/s/").unwrap() + 3;
        let token = body[at..at + 64].to_string();
        let grandma = crate::groups::list(st, TIM).unwrap()[0].members[1].id.clone();
        let feed_token = |body: &str| {
            let at = body.find("/birthdays/").expect("a calendar link is shown") + "/birthdays/".len();
            body[at..at + 64].to_string()
        };

        // Off by default.
        assert_eq!(send(&env, page(&format!("/s/{token}/calendar"), None)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&format!("/shared/{TIM}/calendar"), Some(&env.other))).await.status(), StatusCode::NOT_FOUND);
        let body = text(send(&env, page("/groups", Some(&env.tim))).await).await;
        assert!(body.contains("Birthday calendar") && !body.contains("In your tree"));

        // On, and Grandma placed in the tree as the child (an odd pick, but it shows the side).
        send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "calendar=1")).await;
        assert!(text(send(&env, page("/groups", Some(&env.tim))).await).await.contains("In your tree"));
        let r = send(&env, form(&format!("/groups/{g}/members/{grandma}/person"), &env.tim, &format!("person={kid}"))).await;
        assert_eq!(location(&r), format!("/groups#g-{g}"));
        assert_eq!(send(&env, form(&format!("/groups/{g}/members/{grandma}/person"), &env.other, &format!("person={kid}"))).await.status(), StatusCode::NOT_FOUND);

        // Her link page offers the calendar only; no people pages with just the calendar.
        let body = text(send(&env, page(&format!("/s/{token}"), None)).await).await;
        assert!(body.contains(&format!("/s/{token}/calendar")) && !body.contains(&format!("/s/{token}/people")));
        assert_eq!(send(&env, page(&format!("/s/{token}/people"), None)).await.status(), StatusCode::NOT_FOUND);
        let r = send(&env, form(&format!("/s/{token}/calendar"), "", "")).await;
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        let gcal = feed_token(&text(r).await);
        assert_ne!(gcal, token, "the calendar has its own secret");
        let r = send(&env, page(&format!("/birthdays/{gcal}.ics"), None)).await;
        assert_eq!(r.headers()[header::CONTENT_TYPE], "text/calendar; charset=utf-8");
        let ics = text(r).await;
        assert!(ics.contains("Tim's birthday (your parent)") && ics.contains("SUMMARY:Your birthday"), "{ics}");
        assert!(!ics.contains("Sam Example"), "private birthdays stay out");
        assert_eq!(send(&env, page(&format!("/birthdays/{token}.ics"), None)).await.status(), StatusCode::NOT_FOUND, "the private link is not a calendar");

        // The other account, not placed in the tree: plain names.
        let body = text(send(&env, page("/shared", Some(&env.other))).await).await;
        assert!(body.contains(&format!("/shared/{TIM}/calendar")));
        let ocal = feed_token(&text(send(&env, form(&format!("/shared/{TIM}/calendar"), &env.other, "")).await).await);
        let ics = text(send(&env, page(&format!("/birthdays/{ocal}.ics"), None)).await).await;
        assert!(ics.contains("SUMMARY:Tim's birthday") && ics.contains("SUMMARY:Kid Example's birthday") && !ics.contains("(your"));
        assert!(text(send(&env, page(&format!("/shared/{TIM}/calendar"), Some(&env.other))).await).await.contains("You made a calendar link"));

        // Switched off: both calendars stop.
        send(&env, form(&format!("/groups/{g}/shares"), &env.tim, "")).await;
        assert_eq!(send(&env, page(&format!("/birthdays/{gcal}.ics"), None)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, page(&format!("/birthdays/{ocal}.ics"), None)).await.status(), StatusCode::NOT_FOUND);
    }
}
