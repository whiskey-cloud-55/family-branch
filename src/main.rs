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
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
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
use tracing::info;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub http: reqwest::Client,
    pub immich_url: String,
    /// Dev/advanced override only; normally each user's key comes from the key store.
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
        .with_state(state)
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
        immich_api_key: env::var("IMMICH_API_KEY").unwrap_or_default(),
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
