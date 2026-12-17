mod auth;
mod calendar;
mod calendar_web;
mod db;
mod groups;
mod groups_web;
mod immich;
mod journal;
mod journal_web;
mod keystore;
mod pages;
mod people;
mod people_web;
mod store;
mod tree;
mod vcard;

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    env,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;
use tracing::{info, warn};

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub http: reqwest::Client,
    pub immich_url: String,
    /// Development override only (`IMMICH_API_KEY`, read only with `FAMILY_BRANCH_DEV=1`):
    /// used when a user has no stored key. Empty on a real server.
    pub immich_api_key: String,
    pub keys: keystore::KeyStore,
    /// Each account's family tree, as markdown files.
    pub people: Arc<store::Store>,
    /// Add `Secure` to the session cookie (set when served over HTTPS).
    pub cookie_secure: bool,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(people_web::home))
        .route("/tree", get(people_web::tree_redirect))
        .route("/login", get(auth::login_page).post(auth::login_submit))
        .route("/logout", post(auth::logout))
        .route("/disconnect", get(auth::disconnect_page).post(auth::disconnect))
        .route("/people", get(people_web::list))
        .route("/people/{id}", get(people_web::person))
        .route("/people/{id}/immich", post(people_web::link_face))
        .route("/people/{id}/me", post(people_web::claim_me))
        .route("/people/{id}/immich/unlink", post(people_web::unlink_face))
        .route("/people/{id}/relationships", post(people_web::add_relationship))
        .route("/people/{id}/relatives/new", get(people_web::add_relative_page))
        .route("/people/{id}/relatives", post(people_web::add_relative))
        .route("/people/{id}/relationships/delete", post(people_web::delete_relationship))
        .route("/immich/people/{id}/thumbnail", get(people_web::face_thumbnail))
        // Whole address-book exports carry photos, so allow large uploads here only.
        .route("/import", post(people_web::import).layer(DefaultBodyLimit::max(64 * 1024 * 1024)))
        .route("/people/import", get(people_web::import_page))
        .route("/people/{id}/photos", get(people_web::photos))
        .route("/people/{id}/journal", get(journal_web::person_journal))
        .route("/people/import/preview", post(people_web::import_preview).layer(DefaultBodyLimit::max(64 * 1024 * 1024)))
        .route("/people/import/confirm", post(people_web::import_confirm))
        .route("/people/{id}/fields/{field}/private", post(people_web::toggle_field))
        .route("/people/{id}/fields/{field}/delete", post(people_web::delete_field))
        .route("/people/new", post(people_web::add_person))
        .route("/people/{id}/fields", post(people_web::add_field))
        .route("/privacy/{kind}", post(people_web::toggle_kind))
        .route("/journal", get(journal_web::calendar).post(journal_web::create))
        .route("/journal/new", get(journal_web::new_entry))
        .route("/journal/{person}/{entry}", post(journal_web::update))
        .route("/journal/{person}/{entry}/edit", get(journal_web::edit))
        .route("/journal/{person}/{entry}/delete", post(journal_web::delete))
        .route("/immich/assets/{id}/thumbnail", get(journal_web::asset_thumbnail))
        .route("/groups", get(groups_web::list).post(groups_web::create))
        .route("/groups/{group}/rename", post(groups_web::rename))
        .route("/groups/{group}/delete", post(groups_web::delete))
        .route("/groups/{group}/members", post(groups_web::add_member))
        .route("/groups/{group}/members/{member}/link", post(groups_web::new_link))
        .route("/groups/{group}/members/{member}/delete", post(groups_web::remove_member))
        .route("/shared", get(groups_web::shared))
        .route("/shared/{owner}/photos/{asset}", get(groups_web::shared_photo))
        .route("/s/{token}", get(groups_web::link_view))
        .route("/s/{token}/photos/{asset}", get(groups_web::link_photo))
        .route("/groups/{group}/shares", post(groups_web::set_shares))
        .route("/shared/{owner}/tree", get(groups_web::shared_tree))
        .route("/shared/{owner}/people", get(groups_web::shared_people))
        .route("/shared/{owner}/people/{id}", get(groups_web::shared_person))
        .route("/shared/{owner}/faces/{id}", get(groups_web::shared_face))
        .route("/s/{token}/tree", get(groups_web::link_tree))
        .route("/s/{token}/people", get(groups_web::link_people))
        .route("/s/{token}/people/{id}", get(groups_web::link_person))
        .route("/s/{token}/faces/{id}", get(groups_web::link_face))
        .route("/groups/{group}/members/{member}/person", post(groups_web::set_member_person))
        .route("/shared/{owner}/calendar", get(groups_web::shared_calendar).post(groups_web::shared_calendar_make))
        .route("/s/{token}/calendar", get(groups_web::link_calendar).post(groups_web::link_calendar_make))
        .route("/birthdays/{file}", get(groups_web::group_feed))
        .route("/calendar", get(calendar_web::settings))
        .route("/calendar/links", post(calendar_web::make_link))
        .route("/calendar/links/{person}/delete", post(calendar_web::delete_link))
        .route("/calendar/{file}", get(calendar_web::feed))
        .route("/health", get(health))
        .route("/immich/ping", get(immich_ping))
        .layer(middleware::from_fn(guard))
        .with_state(state)
}

/// Every request: refuse form posts sent from another site (cross-site request
/// forgery; the SameSite cookie alone still lets other apps on the same host
/// post here), and give every response the security headers.
async fn guard(req: Request, next: Next) -> Response {
    if !matches!(*req.method(), Method::GET | Method::HEAD) && !same_origin(req.headers()) {
        // Not the path: it can hold a private link's token.
        warn!("refused a {} sent from another site", req.method());
        return (StatusCode::FORBIDDEN, "Refused: this form was sent from another site.").into_response();
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    for (name, value) in [
        // Inline scripts and styles are ours; nothing loads from anywhere else.
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        ),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Pages that set their own (stricter) policy keep it.
        (header::REFERRER_POLICY, "same-origin"),
    ] {
        h.entry(name).or_insert(HeaderValue::from_static(value));
    }
    r
}

/// Whether a post came from this site: its Origin (or, failing that, Referer)
/// names the host it was sent to. Requests with neither aren't from a browser
/// form (scripts, health checks) and are let through; `Origin: null` is not.
fn same_origin(h: &HeaderMap) -> bool {
    let Some(from) = h.get(header::ORIGIN).or_else(|| h.get(header::REFERER)) else { return true };
    let Some((_, rest)) = from.to_str().ok().and_then(|f| f.split_once("://")) else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let matches = |name: &str| h.get(name).and_then(|v| v.to_str().ok()).is_some_and(|v| v.eq_ignore_ascii_case(host));
    !host.is_empty() && (matches("host") || matches("x-forwarded-host"))
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

/// Checks Immich with the signed-in user's key (or the IMMICH_API_KEY override).
/// Uses /api-keys/me, which any key may call: it reports the key's name and
/// permissions (never its secret). /server/about would need `server.about`,
/// which the scoped key deliberately lacks.
async fn immich_ping(State(s): State<AppState>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    if s.immich_url.is_empty() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "IMMICH_URL is not set" })),
        );
    }
    let key = auth::current_account(&s, &headers)
        .and_then(|a| s.keys.get(&a.immich_user_id).ok().flatten())
        .map(|k| k.secret)
        .unwrap_or_else(|| s.immich_api_key.clone());
    let url = format!("{}/api/api-keys/me", s.immich_url);
    match s
        .http
        .get(&url)
        .header("x-api-key", &key)
        .send()
        .await
    {
        Ok(r) => {
            let status = r.status();
            let body = if status.is_success() {
                r.json::<Value>().await.unwrap_or(Value::Null)
            } else {
                Value::String(r.text().await.unwrap_or_default())
            };
            (StatusCode::OK, Json(json!({ "status": status.as_u16(), "body": body })))
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("immich unreachable: {e}") })),
        ),
    }
}

/// `family-branch healthcheck` — used by the container HEALTHCHECK (no curl in the image).
async fn healthcheck(port: &str) -> i32 {
    let url = format!("http://127.0.0.1:{port}/health");
    match reqwest::Client::new()
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => 0,
        _ => 1,
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}

/// `IMMICH_API_KEY`, but only on a development server (`FAMILY_BRANCH_DEV=1`).
/// On a real server it would hand one person's library to anyone without a key.
fn dev_key() -> String {
    let key = env::var("IMMICH_API_KEY").unwrap_or_default();
    let dev = matches!(env::var("FAMILY_BRANCH_DEV").as_deref(), Ok("1" | "true"));
    if !key.is_empty() && !dev {
        warn!("IMMICH_API_KEY is set but ignored: it's a development override. Set FAMILY_BRANCH_DEV=1 to use it on a test server.");
        return String::new();
    }
    if !key.is_empty() {
        warn!("development mode: IMMICH_API_KEY is used for anyone without their own key. Never do this on a real server.");
    }
    key
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "family_branch=info".into()),
        )
        .init();

    let bind = env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8000".into());

    if env::args().nth(1).as_deref() == Some("healthcheck") {
        let port = bind.rsplit(':').next().unwrap_or("8000");
        std::process::exit(healthcheck(port).await);
    }

    let db_path = env::var("DB_PATH").unwrap_or_else(|_| "/data/family-branch.db".into());
    let conn = db::open(&db_path).expect("failed to open database");
    let keys_dir = env::var("KEYS_DIR").unwrap_or_else(|_| {
        let parent = Path::new(&db_path).parent().unwrap_or(Path::new(""));
        parent.join("keys").to_string_lossy().into_owned()
    });
    let keys = keystore::KeyStore::new(&keys_dir).expect("failed to open key store");
    let trees_dir = env::var("TREES_DIR").unwrap_or_else(|_| {
        let parent = Path::new(&db_path).parent().unwrap_or(Path::new(""));
        parent.join("trees").to_string_lossy().into_owned()
    });
    let people = store::Store::new(&trees_dir).expect("failed to open trees folder");
    // One-time move of people from the old SQLite tables into markdown files.
    let moved = people::move_from_sqlite(&conn, &people).expect("moving people into markdown failed");
    if moved > 0 {
        info!("moved {moved} people from the database into {trees_dir}");
    }
    let renamed = people::upgrade_ids_to_guids(&people).expect("renaming people to GUIDs failed");
    if renamed > 0 {
        info!("gave {renamed} people GUID ids (no names in folder names)");
    }
    if db::retire_people_tables(&conn, &db_path).expect("retiring old people tables failed") {
        info!("old people tables removed; previous database kept as {db_path}.before-markdown");
    }

    let state = AppState {
        db: Arc::new(Mutex::new(conn)),
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("http client"),
        immich_url: env::var("IMMICH_URL").unwrap_or_default().trim_end_matches('/').to_string(),
        immich_api_key: dev_key(),
        keys,
        people: Arc::new(people),
        cookie_secure: matches!(env::var("COOKIE_SECURE").as_deref(), Ok("1" | "true")),
    };

    let listener = TcpListener::bind(&bind).await.expect("bind");
    info!("listening on {bind}, db at {db_path}, keys in {keys_dir}, trees in {trees_dir}");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn state(immich_url: &str) -> AppState {
        AppState {
            db: Arc::new(Mutex::new(rusqlite::Connection::open_in_memory().unwrap())),
            http: reqwest::Client::new(),
            immich_url: immich_url.into(),
            immich_api_key: "k".into(),
            keys: keystore::KeyStore::new(
                std::env::temp_dir().join(format!("fb-main-{}", std::process::id())),
            )
            .unwrap(),
            people: Arc::new(store::Store::new(std::env::temp_dir().join(format!("fb-main-trees-{}", std::process::id()))).unwrap()),
            cookie_secure: false,
        }
    }

    async fn get_json(app: Router, uri: &str) -> (StatusCode, Value) {
        let r = app.oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap();
        let st = r.status();
        let bytes = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        (st, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn health_ok() {
        let (st, v) = get_json(router(state("")), "/health").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v, json!({ "ok": true }));
    }

    fn post_from(uri: &str, host: &str, origin: Option<&str>, referer: Option<&str>) -> Request<Body> {
        let mut b = Request::post(uri).header("host", host);
        if let Some(o) = origin {
            b = b.header("origin", o);
        }
        if let Some(r) = referer {
            b = b.header("referer", r);
        }
        b.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn posts_from_other_sites_are_refused_and_pages_get_security_headers() {
        let app = router(state(""));
        let status = |req: Request<Body>| {
            let app = app.clone();
            async move { app.oneshot(req).await.unwrap().status() }
        };
        // /logout answers 303 when a post gets through.
        assert_eq!(status(post_from("/logout", "fb.example:8099", Some("http://fb.example:8099"), None)).await, StatusCode::SEE_OTHER);
        assert_eq!(status(post_from("/logout", "fb.example:8099", None, Some("http://fb.example:8099/groups"))).await, StatusCode::SEE_OTHER);
        assert_eq!(status(post_from("/logout", "fb.example:8099", None, None)).await, StatusCode::SEE_OTHER, "not a browser form");
        assert_eq!(status(post_from("/logout", "fb.example:8099", Some("http://fb.example:2283"), None)).await, StatusCode::FORBIDDEN, "another app on the same host");
        assert_eq!(status(post_from("/logout", "fb.example:8099", Some("https://evil.example"), None)).await, StatusCode::FORBIDDEN);
        assert_eq!(status(post_from("/logout", "fb.example:8099", Some("null"), None)).await, StatusCode::FORBIDDEN);
        assert_eq!(status(post_from("/logout", "fb.example:8099", None, Some("http://evil.example/x"))).await, StatusCode::FORBIDDEN);
        let mut proxied = post_from("/logout", "127.0.0.1:8000", Some("https://fb.example"), None);
        proxied.headers_mut().insert("x-forwarded-host", HeaderValue::from_static("fb.example"));
        assert_eq!(status(proxied).await, StatusCode::SEE_OTHER, "behind a proxy");

        let r = app.clone().oneshot(Request::get("/health").body(Body::empty()).unwrap()).await.unwrap();
        let h = r.headers();
        assert!(h[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("frame-ancestors 'none'"));
        assert_eq!(h[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(h[header::REFERRER_POLICY], "same-origin");
    }

    #[tokio::test]
    async fn ping_without_url_is_503() {
        let (st, _) = get_json(router(state("")), "/immich/ping").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn ping_proxies_immich() {
        // Tiny fake Immich
        let fake = Router::new().route(
            "/api/api-keys/me",
            get(|h: axum::http::HeaderMap| async move {
                assert_eq!(h.get("x-api-key").unwrap(), "k");
                Json(json!({ "name": "Family Branch", "permissions": ["person.read"] }))
            }),
        );
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, fake).await.unwrap() });
        let (st, v) = get_json(router(state(&format!("http://{addr}"))), "/immich/ping").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["status"], 200);
        assert_eq!(v["body"]["name"], "Family Branch");
    }
}
