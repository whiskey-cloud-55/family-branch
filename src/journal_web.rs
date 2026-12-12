//! Journal pages: each person's calendar of stories (`/people/<id>/journal`), a
//! day's entries, and the entry form with photos picked from the user's Immich
//! library and the groups that may read it (none: only the owner).
//! Every handler needs a session and only touches the signed-in account's tree.

use crate::{
    db, groups, immich, journal, pages, people,
    people_web::{account_menu, signed_in, user_key},
    store::EntryDoc,
    AppState,
};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use tracing::warn;

/// Photos offered from one day, and from a person's face.
const DAY_PHOTOS: usize = 300;
const PERSON_PHOTOS: usize = 60;

#[derive(Deserialize, Default)]
pub struct CalendarQuery {
    /// Month shown, `YYYY-MM`.
    pub m: Option<String>,
    /// Day selected, `YYYY-MM-DD`.
    pub d: Option<String>,
    /// Old `/journal?p=<person>` links.
    pub p: Option<String>,
}

fn failed(what: &str, e: impl std::fmt::Display) -> Response {
    warn!("{what}: {e}");
    (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load the journal.").into_response()
}

/// `GET /journal`: journals live on each person's page now. Old links land on
/// that person's journal (`p`), or your own.
pub async fn calendar(State(s): State<AppState>, headers: HeaderMap, Query(q): Query<CalendarQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let person = match q.p.filter(|p| crate::store::valid_person_id(p)) {
        Some(p) => p,
        None => match people::ensure_self(&s.people, &a.immich_user_id, &a.name) {
            Ok(me) => me,
            Err(e) => return failed("loading people", e),
        },
    };
    let mut to = format!("/people/{person}/journal");
    let mut sep = '?';
    for (k, v) in [("m", q.m), ("d", q.d)] {
        if let Some(v) = v.filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'-')) {
            to.push_str(&format!("{sep}{k}={v}"));
            sep = '&';
        }
    }
    Redirect::to(&to).into_response()
}

/// `GET /people/<id>/journal`: one person's calendar of stories.
pub async fn person_journal(State(s): State<AppState>, headers: HeaderMap, Path(pid): Path<String>, Query(q): Query<CalendarQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let owner = &a.immich_user_id;
    let person = match people::ensure_self(&s.people, owner, &a.name).and_then(|_| people::get_person(&s.people, owner, &pid)) {
        Ok(Some(p)) => p,
        Ok(None) => return (StatusCode::NOT_FOUND, "No such person.").into_response(),
        Err(e) => return failed("loading people", e),
    };
    let loaded = journal::entries(&s.people, owner, Some(&person.id)).and_then(|e| Ok((e, groups::list(&s.people, owner)?)));
    let (entries, gs) = match loaded {
        Ok(x) => x,
        Err(e) => return failed("loading the journal", e),
    };
    let today = journal::today();
    let asked_month = q.m.as_deref().and_then(journal::Month::parse);
    let selected = match q.d.as_deref().filter(|d| crate::store::valid_date(d)) {
        Some(d) if asked_month.is_none_or(|m| journal::Month::of(d) == Some(m)) => d.to_string(),
        _ => match asked_month {
            Some(m) if journal::Month::of(&today) != Some(m) => m.date(1),
            _ => today.clone(),
        },
    };
    let month = asked_month.or_else(|| journal::Month::of(&selected)).expect("selected is a valid date");
    let view = pages::JournalView { month, selected, today, person: &person, entries: &entries, groups: &gs, notice: None };
    Html(pages::journal_page(&account_menu(&s, &a), &view)).into_response()
}

async fn photo_choices(s: &AppState, a: &db::Account, person: &str, date: &str) -> pages::PhotoChoices {
    let Some(key) = user_key(s, a).filter(|_| !s.immich_url.is_empty()) else {
        return pages::PhotoChoices { day: Err("Not connected to Immich.".into()), person: None };
    };
    let day = if crate::store::valid_date(date) {
        immich::search_photos(&s.http, &s.immich_url, &key, immich::PhotoSearch::Day(date), DAY_PHOTOS).await.map_err(|e| {
            warn!("searching photos for a day failed: {e}");
            "Couldn't load photos from Immich.".to_string()
        })
    } else {
        Ok(Vec::new())
    };
    let linked = people::get_person(&s.people, &a.immich_user_id, person)
        .ok()
        .flatten()
        .and_then(|p| p.immich_person_id.map(|iid| (p.display_name, iid)));
    let person = match linked {
        Some((name, iid)) => Some((
            name,
            immich::search_photos(&s.http, &s.immich_url, &key, immich::PhotoSearch::Person(&iid), PERSON_PHOTOS)
                .await
                .map_err(|e| {
                    warn!("searching photos of a person failed: {e}");
                    "couldn't load them from Immich.".to_string()
                }),
        )),
        None => None,
    };
    pages::PhotoChoices { day, person }
}

async fn render_form(
    s: &AppState,
    a: &db::Account,
    editing: Option<(&str, &str)>,
    person: &str,
    doc: &EntryDoc,
    error: Option<&str>,
    status: StatusCode,
) -> Response {
    let everyone = match people::list_people(&s.people, &a.immich_user_id) {
        Ok(p) => p,
        Err(e) => return failed("loading people", e),
    };
    let gs = match groups::list(&s.people, &a.immich_user_id) {
        Ok(g) => g,
        Err(e) => return failed("loading groups", e),
    };
    let photos = photo_choices(s, a, person, &doc.date).await;
    let form = pages::EntryForm { editing, person, people: &everyone, doc, photos: &photos, groups: &gs, error };
    (status, Html(pages::entry_form(&account_menu(s, a), &form))).into_response()
}

#[derive(Deserialize, Default)]
pub struct NewQuery {
    pub d: Option<String>,
    pub p: Option<String>,
}

pub async fn new_entry(State(s): State<AppState>, headers: HeaderMap, Query(q): Query<NewQuery>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let me = match people::ensure_self(&s.people, &a.immich_user_id, &a.name) {
        Ok(me) => me,
        Err(e) => return failed("loading people", e),
    };
    let person = q.p.filter(|p| !p.is_empty()).unwrap_or(me);
    let today = journal::today();
    // Stories are about days that have happened: a future day becomes today.
    let date = q.d.filter(|d| crate::store::valid_date(d) && d.as_str() <= today.as_str()).unwrap_or(today);
    let doc = EntryDoc { date, ..Default::default() };
    render_form(&s, &a, None, &person, &doc, None, StatusCode::OK).await
}

/// The entry form's fields. `photo` and `group` repeat, so the form arrives as pairs.
struct Posted {
    person: String,
    date: String,
    title: String,
    story: String,
    photos: Vec<String>,
    groups: Vec<String>,
}

fn posted(pairs: Vec<(String, String)>) -> Posted {
    let mut p = Posted { person: String::new(), date: String::new(), title: String::new(), story: String::new(), photos: Vec::new(), groups: Vec::new() };
    for (k, v) in pairs {
        match k.as_str() {
            "person" => p.person = v,
            "date" => p.date = v,
            "title" => p.title = v,
            "story" => p.story = v,
            "photo" => p.photos.push(v),
            "group" => p.groups.push(v),
            _ => {}
        }
    }
    p
}

/// Back to the day in that person's journal.
fn saved(person: &str, doc: &EntryDoc, id: &str) -> Response {
    let m = &doc.date[..7];
    Redirect::to(&format!("/people/{person}/journal?m={m}&d={}#e-{id}", doc.date)).into_response()
}

/// What the user typed, kept when the form comes back with an error.
fn as_typed(p: &Posted) -> EntryDoc {
    EntryDoc { date: p.date.clone(), title: p.title.clone(), story: p.story.clone(), photos: p.photos.clone(), shared_with: p.groups.clone() }
}

/// The cleaned entry with the groups ticked that exist.
fn with_audience(s: &AppState, owner: &str, mut doc: EntryDoc, p: &Posted) -> crate::store::Result<EntryDoc> {
    doc.shared_with = groups::audience(&groups::list(&s.people, owner)?, &p.groups);
    Ok(doc)
}

pub async fn create(State(s): State<AppState>, headers: HeaderMap, Form(pairs): Form<Vec<(String, String)>>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let p = posted(pairs);
    let doc = match journal::clean(&p.date, &p.title, &p.story, &p.photos, &journal::today()) {
        Ok(d) => d,
        Err(why) => return render_form(&s, &a, None, &p.person, &as_typed(&p), Some(why.message()), StatusCode::BAD_REQUEST).await,
    };
    let doc = match with_audience(&s, &a.immich_user_id, doc, &p) {
        Ok(d) => d,
        Err(e) => return failed("loading groups", e),
    };
    match journal::create(&s.people, &a.immich_user_id, &p.person, &doc) {
        Ok(Some(id)) => saved(&p.person, &doc, &id),
        Ok(None) => render_form(&s, &a, None, &p.person, &doc, Some("Pick who it's about."), StatusCode::BAD_REQUEST).await,
        Err(e) => failed("saving a journal entry", e),
    }
}

pub async fn edit(State(s): State<AppState>, headers: HeaderMap, Path((pid, id)): Path<(String, String)>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match journal::get(&s.people, &a.immich_user_id, &pid, &id) {
        Ok(Some(e)) => render_form(&s, &a, Some((pid.as_str(), id.as_str())), &pid, &e.doc, None, StatusCode::OK).await,
        Ok(None) => (StatusCode::NOT_FOUND, "No such entry.").into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "No such entry.").into_response(),
    }
}

pub async fn update(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((pid, id)): Path<(String, String)>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let p = posted(pairs);
    let doc = match journal::clean(&p.date, &p.title, &p.story, &p.photos, &journal::today()) {
        Ok(d) => d,
        Err(why) => {
            let editing = Some((pid.as_str(), id.as_str()));
            return render_form(&s, &a, editing, &p.person, &as_typed(&p), Some(why.message()), StatusCode::BAD_REQUEST).await;
        }
    };
    let doc = match with_audience(&s, &a.immich_user_id, doc, &p) {
        Ok(d) => d,
        Err(e) => return failed("loading groups", e),
    };
    match journal::update(&s.people, &a.immich_user_id, &pid, &id, &p.person, &doc) {
        Ok(true) => saved(&p.person, &doc, &id),
        Ok(false) => (StatusCode::NOT_FOUND, "No such entry or person.").into_response(),
        Err(e) => {
            warn!("updating journal entry failed: {e}");
            (StatusCode::NOT_FOUND, "No such entry.").into_response()
        }
    }
}

pub async fn delete(State(s): State<AppState>, headers: HeaderMap, Path((pid, id)): Path<(String, String)>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    let date = journal::get(&s.people, &a.immich_user_id, &pid, &id).ok().flatten().map(|e| e.doc.date);
    match (date, journal::delete(&s.people, &a.immich_user_id, &pid, &id)) {
        (Some(d), Ok(true)) => Redirect::to(&format!("/people/{pid}/journal?m={}&d={d}", &d[..7])).into_response(),
        (_, Err(e)) => {
            warn!("deleting journal entry failed: {e}");
            (StatusCode::NOT_FOUND, "No such entry.").into_response()
        }
        _ => (StatusCode::NOT_FOUND, "No such entry.").into_response(),
    }
}

#[derive(Deserialize, Default)]
pub struct ThumbQuery {
    /// "preview" for the large version.
    pub size: Option<String>,
}

/// Photo thumbnails, fetched with the user's own key (the browser never sees it),
/// so only photos in the user's own library come back.
pub async fn asset_thumbnail(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<ThumbQuery>,
) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    if !immich::valid_id(&id) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(key) = user_key(&s, &a) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let large = q.size.as_deref() == Some("preview");
    match immich::asset_thumbnail(&s.http, &s.immich_url, &key, &id, large).await {
        Ok((ct, bytes)) => {
            let ct = if ct.starts_with("image/") { ct } else { "image/jpeg".to_string() };
            ([(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "private, max-age=86400".to_string())], bytes).into_response()
        }
        Err(e) => {
            warn!("photo thumbnail {id} failed: {e}");
            StatusCode::NOT_FOUND.into_response()
        }
    }
}
