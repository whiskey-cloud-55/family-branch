//! Birthday calendar links: a page to make and turn off links, and the feed that
//! calendar apps fetch. Each link belongs to one person in the tree, and the feed
//! names everyone's relationship from that person's side.
//!
//! The feed has no session (calendar apps can't sign in): the secret link is the
//! key. Only its hash is stored, so a link is shown once, when it's made.

use crate::{
    auth, db,
    calendar,
    pages::{self, esc},
    people,
    people_web::{account_menu, signed_in},
    AppState,
};
use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use std::collections::HashMap;
use tracing::{info, warn};

/// The server's address as the browser used it, for building links.
pub(crate) fn base_url(s: &AppState, headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .filter(|h| !h.is_empty() && h.len() <= 255 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b)))
        .unwrap_or("localhost");
    format!("{}://{host}", if s.cookie_secure { "https" } else { "http" })
}

fn page(s: &AppState, a: &db::Account, headers: &HeaderMap, made: Option<(&str, &str)>, status: StatusCode) -> Response {
    let owner = &a.immich_user_id;
    let loaded = people::ensure_self(&s.people, owner, &a.name).and_then(|me| Ok((me, people::list_people(&s.people, owner)?)));
    let (me, everyone) = match loaded {
        Ok(x) => x,
        Err(e) => {
            warn!("loading people for calendars failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your people.").into_response();
        }
    };
    let links = match db::feeds(&auth::conn(s), owner) {
        Ok(l) => l,
        Err(e) => {
            warn!("listing calendar links failed: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Couldn't load your calendar links.").into_response();
        }
    };
    let names: HashMap<&str, &str> = everyone.iter().map(|p| (p.id.as_str(), p.display_name.as_str())).collect();
    let base = base_url(s, headers);

    // A link that was just made: shown this once.
    let fresh = match made {
        Some((pid, token)) => {
            let https = format!("{base}/calendar/{token}.ics");
            let webcal = https.replacen("https://", "webcal://", 1).replacen("http://", "webcal://", 1);
            let who = names.get(pid).copied().unwrap_or("them");
            format!(
                r#"<section class="box" style="border:2px solid #2F6FB0"><h2>Calendar link for {who}</h2>
<p>Copy it now: for safety it's only shown once. Making a new link for {who} later turns this one off.</p>
<label>Link<input readonly value="{https}" onclick="this.select()"></label>
<p><a class="btn" href="{webcal}">Add to Apple Calendar</a></p>
<p class="muted">Google Calendar: Other calendars → From URL, paste the link. Outlook: Add calendar → Subscribe from web.</p></section>"#,
                who = esc(who),
                https = esc(&https),
                webcal = esc(&webcal),
            )
        }
        None => String::new(),
    };

    let mut rows = String::new();
    for (pid, created) in &links {
        let who = names.get(pid.as_str()).copied();
        rows.push_str(&format!(
            r#"<tr><td>{who}</td><td class="muted">Made {when} UTC</td><td><form class="inline" method="post" action="/calendar/links"><input type="hidden" name="person" value="{pid}"><button type="submit">Make a new link</button></form> <form class="inline" method="post" action="/calendar/links/{pid}/delete"><button type="submit">Turn off</button></form></td></tr>"#,
            who = match who {
                Some(n) if *pid == me => format!("{} (you)", esc(n)),
                Some(n) => esc(n),
                None => r#"<span class="muted">Someone no longer in your tree</span>"#.to_string(),
            },
            when = esc(created.get(..16).unwrap_or(created)),
            pid = esc(pid),
        ));
    }
    let list = if rows.is_empty() {
        r#"<p class="muted">No calendar links yet.</p>"#.to_string()
    } else {
        format!("<table>{rows}</table>")
    };

    let options: String = everyone
        .iter()
        .map(|p| {
            format!(
                r#"<option value="{id}"{sel}>{n}{you}</option>"#,
                id = esc(&p.id),
                sel = if p.id == me { " selected" } else { "" },
                n = esc(&p.display_name),
                you = if p.is_self { " (you)" } else { "" },
            )
        })
        .collect();

    let body = format!(
        r#"<h1>Birthday calendars</h1>
<p class="subtitle">Everyone's birthdays in your calendar app, each one saying how they're related to you.</p>
{fresh}
<section class="box"><h2>Make a calendar link</h2>
<p>Make one for yourself, or for someone in your tree to put in their own calendar: theirs will say “Tim's birthday (your child)” from their side.</p>
<form method="post" action="/calendar/links" style="max-width:520px"><label>Whose calendar<select name="person">{options}</select></label><button type="submit">Make link</button></form>
<p class="muted">What's in it: birthdays of living people. Birthdays marked private are left out, and so is everything else about them. Anyone with the link can see those names and birthdays, so share it like a key. The calendar app has to reach this server: on a Tailscale-only server, that works for Apple Calendar on a device in your tailnet, but not for Google Calendar or a calendar synced through iCloud, which fetch from their own servers.</p></section>
<section class="box"><h2>Your links</h2>{list}</section>"#
    );
    (status, Html(pages::shell(&account_menu(s, a), "", true, &body))).into_response()
}

pub async fn settings(State(s): State<AppState>, headers: HeaderMap) -> Response {
    match signed_in(&s, &headers) {
        Ok(a) => page(&s, &a, &headers, None, StatusCode::OK),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
pub struct MakeLink {
    pub person: String,
}

pub async fn make_link(State(s): State<AppState>, headers: HeaderMap, Form(f): Form<MakeLink>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    // Only people in the signed-in account's own tree.
    match people::get_person(&s.people, &a.immich_user_id, &f.person) {
        Ok(Some(_)) => {}
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    let token = match db::create_feed(&auth::conn(&s), &a.immich_user_id, &f.person) {
        Ok(t) => t,
        Err(e) => {
            warn!("making a calendar link failed: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    info!("{} made a birthday calendar link", a.immich_user_id);
    let mut r = page(&s, &a, &headers, Some((&f.person, &token)), StatusCode::OK);
    // The secret is in this page: don't keep it in caches.
    r.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    r
}

pub async fn delete_link(State(s): State<AppState>, headers: HeaderMap, Path(person): Path<String>) -> Response {
    let a = match signed_in(&s, &headers) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match db::delete_feed(&auth::conn(&s), &a.immich_user_id, &person) {
        Ok(true) => Redirect::to("/calendar").into_response(),
        Ok(false) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("turning off a calendar link failed: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `GET /calendar/<token>.ics`: the feed itself. No session; the link is the key.
pub async fn feed(State(s): State<AppState>, Path(file): Path<String>) -> Response {
    let Some(token) = file.strip_suffix(".ics") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let found = db::feed(&auth::conn(&s), token);
    let f = match found {
        Ok(Some(f)) => f,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => {
            warn!("looking up a calendar link failed: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let owner = &f.account.immich_user_id;
    let loaded = people::list_people(&s.people, owner).and_then(|p| Ok((p, people::relationships(&s.people, owner)?)));
    let (everyone, rels) = match loaded {
        Ok(x) => x,
        Err(e) => {
            warn!("loading people for a calendar feed failed: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    // The link's person was removed from the tree: nothing to show from their side.
    let Some(viewer) = everyone.iter().find(|p| p.id == f.person_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let relations = calendar::relations_from(&viewer.id, &everyone, &rels);
    let name = if viewer.is_self { "Family birthdays".to_string() } else { format!("Family birthdays for {}", viewer.display_name) };
    let body = calendar::ics(&name, &calendar::birthdays(&everyone, &relations), &calendar::stamp_now());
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keystore::KeyStore, router};
    use axum::{body::Body, http::Request};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    const TIM: &str = "1111aaaa-0000-0000-0000-000000000001";
    const OTHER: &str = "2222bbbb-0000-0000-0000-000000000002";

    struct Env {
        state: AppState,
        tim: String,
        other: String,
    }

    fn setup(name: &str) -> Env {
        let dir = std::env::temp_dir().join(format!("fb-cal-{name}-{}", std::process::id()));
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
        Env { state, tim, other }
    }

    async fn send(env: &Env, req: Request<Body>) -> Response {
        router(env.state.clone()).oneshot(req).await.unwrap()
    }

    fn post(uri: &str, cookie: &str, body: &str) -> Request<Body> {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .header(header::HOST, "fb.example.ts.net:8099")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::get(uri).header(header::HOST, "fb.example.ts.net:8099");
        if let Some(c) = cookie {
            b = b.header(header::COOKIE, c);
        }
        b.body(Body::empty()).unwrap()
    }

    async fn text(r: Response) -> String {
        String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 22).await.unwrap().to_vec()).unwrap()
    }

    fn token_in(page: &str) -> String {
        let i = page.find("/calendar/").and_then(|i| page[i..].find(".ics").map(|j| (i, j))).map(|(i, j)| &page[i + 10..i + j]);
        let mut t = i.unwrap().to_string();
        while t.contains('/') {
            t = t.split_once('/').unwrap().1.to_string();
        }
        t
    }

    #[tokio::test]
    async fn each_link_names_relationships_from_its_persons_side() {
        let env = setup("feed");
        let st = &env.state.people;
        let me = people::ensure_self(st, TIM, "Tim").unwrap();
        people::add_field(st, TIM, &me, "birthday", "", "1980-05-05").unwrap();
        let kid = people::add_person(st, TIM, "Avery Example").unwrap().unwrap();
        people::add_field(st, TIM, &kid, "birthday", "", "2019-04-01").unwrap();
        people::add_relationship(st, TIM, &me, people::Relation::ParentOf, &kid).unwrap();
        let secret = people::add_person(st, TIM, "Casey Example").unwrap().unwrap();
        let idx = people::add_field(st, TIM, &secret, "birthday", "", "1990-06-02").unwrap().unwrap();
        people::set_field_private(st, TIM, &secret, idx, true).unwrap();

        let body = text(send(&env, get("/calendar", Some(&env.tim))).await).await;
        assert!(body.contains("No calendar links yet") && body.contains("Birthday calendars"));
        assert_eq!(send(&env, get("/calendar", None)).await.status(), StatusCode::SEE_OTHER);

        // Mine.
        let r = send(&env, post("/calendar/links", &env.tim, &format!("person={me}"))).await;
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-store");
        let page = text(r).await;
        assert!(page.contains("http://fb.example.ts.net:8099/calendar/") && page.contains("webcal://fb.example.ts.net:8099/calendar/"));
        let mine = token_in(&page);
        let r = send(&env, get(&format!("/calendar/{mine}.ics"), None)).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert!(r.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/calendar"));
        let cal = text(r).await;
        assert!(cal.contains("SUMMARY:Avery Example's birthday (your child)\r\n"), "{cal}");
        assert!(cal.contains("SUMMARY:Your birthday\r\n") && cal.contains("X-WR-CALNAME:Family birthdays\r\n"));
        assert!(!cal.contains("Casey"), "private birthdays stay out");

        // Avery's: from their side.
        let page = text(send(&env, post("/calendar/links", &env.tim, &format!("person={kid}"))).await).await;
        let theirs = token_in(&page);
        let cal = text(send(&env, get(&format!("/calendar/{theirs}.ics"), None)).await).await;
        assert!(cal.contains("SUMMARY:Tim's birthday (your parent)\r\n") && cal.contains("for Avery Example"));

        // The page lists both, never shows the secret again.
        let body = text(send(&env, get("/calendar", Some(&env.tim))).await).await;
        assert!(body.contains("Tim (you)") && body.contains("Avery Example") && !body.contains(&mine));

        // Other accounts can't make or turn off links for Tim's people.
        assert_eq!(send(&env, post("/calendar/links", &env.other, &format!("person={kid}"))).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, post(&format!("/calendar/links/{kid}/delete"), &env.other, "")).await.status(), StatusCode::NOT_FOUND);

        // A new link turns the old one off; turning off works.
        let page = text(send(&env, post("/calendar/links", &env.tim, &format!("person={me}"))).await).await;
        let mine2 = token_in(&page);
        assert_eq!(send(&env, get(&format!("/calendar/{mine}.ics"), None)).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(send(&env, get(&format!("/calendar/{mine2}.ics"), None)).await.status(), StatusCode::OK);
        let r = send(&env, post(&format!("/calendar/links/{kid}/delete"), &env.tim, "")).await;
        assert_eq!(r.headers()[header::LOCATION], "/calendar");
        assert_eq!(send(&env, get(&format!("/calendar/{theirs}.ics"), None)).await.status(), StatusCode::NOT_FOUND);
        for bad in ["/calendar/nope.ics", "/calendar/abc", &format!("/calendar/{}.ics", "0".repeat(64))] {
            assert_eq!(send(&env, get(bad, None)).await.status(), StatusCode::NOT_FOUND, "{bad}");
        }
    }
}
