//! "Connect to Immich": sign in with an Immich account, get a scoped key, keep a session.
//!
//! Sign-in flow (docs/architecture.md, "Accounts"):
//! 1. POST /login with the user's Immich email + password.
//! 2. Log in to Immich once, getting a short-lived session token and the user's id.
//! 3. If we hold a working key for that user, keep it; otherwise create a new scoped key.
//! 4. Log the Immich session out. The password is dropped; it is never stored or logged.
//! 5. Start a Family Branch session (HttpOnly cookie; only its hash is stored).

use crate::{
    db,
    immich::{self, ImmichError},
    keystore::StoredKey,
    pages, AppState,
};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    Form,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
use tracing::{info, warn};

pub const COOKIE: &str = "fb_session";
const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;

#[derive(Deserialize)]
pub struct Credentials {
    pub email: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct Password {
    pub password: String,
}

// ---- password attempts ----
// Sign-in and disconnect pass the password to Immich, so without a limit this
// page could be used to guess Immich passwords. Wrong passwords are counted per
// email and across all emails; past the limit, Immich isn't asked at all.

/// Wrong passwords allowed per email in `WINDOW`.
const MAX_PER_EMAIL: u32 = 5;
/// Wrong passwords allowed across all emails in `WINDOW` (slows guessing many accounts).
const MAX_OVERALL: u32 = 50;
const WINDOW: Duration = Duration::from_secs(15 * 60);

fn attempts() -> &'static Mutex<HashMap<String, (u32, Instant)>> {
    static A: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();
    A.get_or_init(Default::default)
}

/// Counters belong to one server (one database), so test servers don't share them.
fn attempt_keys(s: &AppState, email: &str) -> (String, String) {
    let scope = format!("{:p}", std::sync::Arc::as_ptr(&s.db));
    (format!("{scope}/{}", email.trim().to_lowercase()), format!("{scope}/*"))
}

/// Whether this email (or everyone) has had too many wrong passwords lately.
fn too_many_attempts(s: &AppState, email: &str) -> bool {
    let (one, all) = attempt_keys(s, email);
    let mut a = attempts().lock().unwrap_or_else(|e| e.into_inner());
    a.retain(|_, (_, since)| since.elapsed() < WINDOW);
    a.get(&one).is_some_and(|(n, _)| *n >= MAX_PER_EMAIL) || a.get(&all).is_some_and(|(n, _)| *n >= MAX_OVERALL)
}

fn wrong_password(s: &AppState, email: &str) {
    let (one, all) = attempt_keys(s, email);
    let mut a = attempts().lock().unwrap_or_else(|e| e.into_inner());
    for k in [one, all] {
        a.entry(k).or_insert((0, Instant::now())).0 += 1;
    }
}

fn right_password(s: &AppState, email: &str) {
    let (one, _) = attempt_keys(s, email);
    attempts().lock().unwrap_or_else(|e| e.into_inner()).remove(&one);
}

const TOO_MANY: &str = "Too many wrong passwords. Wait 15 minutes and try again.";

pub fn conn(s: &AppState) -> MutexGuard<'_, rusqlite::Connection> {
    s.db.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn session_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| {
            let (k, v) = pair.trim().split_once('=')?;
            (k == COOKIE && !v.is_empty()).then(|| v.to_string())
        })
        .next()
}

/// The signed-in account for this request, if any.
pub fn current_account(s: &AppState, headers: &HeaderMap) -> Option<db::Account> {
    let token = session_token(headers)?;
    db::session_account(&conn(s), &token).ok().flatten()
}

fn cookie(value: &str, max_age: i64, secure: bool) -> String {
    format!(
        "{COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    )
}

fn redirect_with_cookie(to: &str, set_cookie: String) -> Response {
    (
        StatusCode::SEE_OTHER,
        [(header::SET_COOKIE, set_cookie), (header::LOCATION, to.to_string())],
    )
        .into_response()
}

fn login_page_with(status: StatusCode, error: &str, email: &str) -> Response {
    (status, Html(pages::login(Some(error), email))).into_response()
}

pub async fn login_page(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if current_account(&s, &headers).is_some() {
        return Redirect::to("/").into_response();
    }
    Html(pages::login(None, "")).into_response()
}

pub async fn login_submit(State(s): State<AppState>, Form(c): Form<Credentials>) -> Response {
    let email = c.email.trim().to_string();
    if s.immich_url.is_empty() {
        return login_page_with(
            StatusCode::SERVICE_UNAVAILABLE,
            "Family Branch isn't configured yet: IMMICH_URL is not set.",
            &email,
        );
    }
    if too_many_attempts(&s, &email) {
        warn!("sign-in refused: too many wrong passwords");
        return login_page_with(StatusCode::TOO_MANY_REQUESTS, TOO_MANY, &email);
    }
    let login = match immich::login(&s.http, &s.immich_url, &email, &c.password).await {
        Ok(l) => {
            right_password(&s, &email);
            l
        }
        Err(ImmichError::BadCredentials) => {
            wrong_password(&s, &email);
            return login_page_with(
                StatusCode::UNAUTHORIZED,
                "Immich didn't accept that email and password.",
                &email,
            )
        }
        Err(e) => {
            warn!("Immich login failed: {e}");
            return login_page_with(
                StatusCode::BAD_GATEWAY,
                "Couldn't reach Immich. Try again in a moment.",
                &email,
            );
        }
    };
    drop(c); // the password is not needed past this point

    let keyed = ensure_key(&s, &login).await;
    immich::logout(&s.http, &s.immich_url, &login.access_token).await;
    if let Err(e) = keyed {
        warn!("setting up the Immich key for user {} failed: {e}", login.user_id);
        return login_page_with(
            StatusCode::BAD_GATEWAY,
            "Signed in to Immich, but couldn't set up Family Branch's key. Check the server log.",
            &email,
        );
    }

    let started = {
        let c = conn(&s);
        db::upsert_account(&c, &login.user_id, &login.name, &login.user_email)
            .and_then(|_| db::create_session(&c, &login.user_id, SESSION_TTL_SECS))
    };
    match started {
        Ok(token) => {
            info!("user {} signed in", login.user_id);
            redirect_with_cookie("/", cookie(&token, SESSION_TTL_SECS, s.cookie_secure))
        }
        Err(e) => {
            warn!("couldn't start a session: {e}");
            login_page_with(StatusCode::INTERNAL_SERVER_ERROR, "Couldn't start a session.", &email)
        }
    }
}

/// Keep a working stored key, or create (and store) a new scoped one.
async fn ensure_key(s: &AppState, login: &immich::Login) -> Result<(), String> {
    if let Some(existing) = s.keys.get(&login.user_id).map_err(|e| e.to_string())? {
        if immich::key_is_valid(&s.http, &s.immich_url, &existing.secret)
            .await
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        info!("stored key for user {} was revoked; creating a new one", login.user_id);
    }
    let new = immich::create_key(&s.http, &s.immich_url, &login.access_token)
        .await
        .map_err(|e| e.to_string())?;
    let stored = StoredKey {
        key_id: new.id.clone(),
        secret: new.secret,
    };
    if let Err(e) = s.keys.put(&login.user_id, &stored) {
        // Don't leave an unusable key behind in Immich.
        let _ = immich::delete_key(&s.http, &s.immich_url, &login.access_token, &new.id).await;
        return Err(format!("couldn't save the key: {e}"));
    }
    info!("created Immich key {} for user {}", new.id, login.user_id);
    Ok(())
}

pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = session_token(&headers) {
        let _ = db::delete_session(&conn(&s), &token);
    }
    redirect_with_cookie("/login", cookie("", 0, s.cookie_secure))
}

/// The confirm page for disconnecting (asks for the Immich password).
pub async fn disconnect_page(State(s): State<AppState>, headers: HeaderMap) -> Response {
    match current_account(&s, &headers) {
        Some(a) => Html(pages::disconnect(&crate::people_web::account_menu(&s, &a), None)).into_response(),
        None => Redirect::to("/login").into_response(),
    }
}

/// Revoke the key in Immich (needs the password: the scoped key can't delete keys),
/// delete it here, end all of the user's sessions, and forget the account, which
/// turns off everything shared from it (`db::delete_account`). The tree files stay.
pub async fn disconnect(
    State(s): State<AppState>,
    headers: HeaderMap,
    Form(p): Form<Password>,
) -> Response {
    let Some(account) = current_account(&s, &headers) else {
        return Redirect::to("/login").into_response();
    };
    let home_with = |status: StatusCode, msg: &str| {
        let menu = crate::people_web::account_menu(&s, &account);
        (status, Html(pages::disconnect(&menu, Some(msg)))).into_response()
    };

    if too_many_attempts(&s, &account.email) {
        return home_with(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let login = match immich::login(&s.http, &s.immich_url, &account.email, &p.password).await {
        Ok(l) if l.user_id == account.immich_user_id => {
            right_password(&s, &account.email);
            l
        }
        Ok(l) => {
            immich::logout(&s.http, &s.immich_url, &l.access_token).await;
            return home_with(StatusCode::FORBIDDEN, "That signed in to a different Immich account. Nothing was changed.");
        }
        Err(ImmichError::BadCredentials) => {
            wrong_password(&s, &account.email);
            return home_with(StatusCode::UNAUTHORIZED, "Immich didn't accept that password. Nothing was changed.")
        }
        Err(e) => {
            warn!("Immich login for disconnect failed: {e}");
            return home_with(StatusCode::BAD_GATEWAY, "Couldn't reach Immich. Nothing was changed.");
        }
    };
    drop(p);

    let revoked = match s.keys.get(&account.immich_user_id) {
        Ok(Some(k)) => immich::delete_key(&s.http, &s.immich_url, &login.access_token, &k.key_id)
            .await
            .map_err(|e| e.to_string()),
        Ok(None) => Ok(()),
        Err(e) => Err(e.to_string()),
    };
    immich::logout(&s.http, &s.immich_url, &login.access_token).await;
    if let Err(e) = revoked {
        warn!("revoking key for user {} failed: {e}", account.immich_user_id);
        return home_with(
            StatusCode::BAD_GATEWAY,
            "Couldn't revoke the key in Immich, so nothing was removed. Check the server log.",
        );
    }

    if let Err(e) = s.keys.remove(&account.immich_user_id) {
        warn!("deleting stored key for user {} failed: {e}", account.immich_user_id);
    }
    let _ = db::delete_sessions_for(&conn(&s), &account.immich_user_id);
    let _ = db::delete_feeds_for(&conn(&s), &account.immich_user_id);
    let _ = db::delete_share_links_for(&conn(&s), &account.immich_user_id);
    if let Err(e) = db::delete_account(&conn(&s), &account.immich_user_id) {
        warn!("forgetting account {} failed: {e}", account.immich_user_id);
    }
    info!("user {} disconnected", account.immich_user_id);
    redirect_with_cookie("/login", cookie("", 0, s.cookie_secure))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keystore::KeyStore, router};
    use axum::{
        body::Body,
        extract::Path,
        http::Request,
        routing::{delete, get, post},
        Json, Router,
    };
    use serde_json::{json, Value};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    };
    use tower::ServiceExt;

    const USER: &str = "1111aaaa-2222-3333-4444-555566667777";
    const GOOD: &str = "email=tim%40example.com&password=right";

    // ---- a fake Immich with just the endpoints the flow uses ----
    #[derive(Default)]
    struct Fake {
        creates: usize,
        logouts: usize,
        deleted: Vec<String>,
        valid: Vec<(String, String)>, // (key id, secret)
        perms: Vec<String>,
    }
    type F = Arc<Mutex<Fake>>;

    fn bearer_ok(h: &HeaderMap) -> bool {
        h.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer sess-1")
    }

    async fn fake_login(Json(b): Json<Value>) -> (StatusCode, Json<Value>) {
        if b["email"] == "tim@example.com" && b["password"] == "right" {
            (
                StatusCode::CREATED,
                Json(json!({ "accessToken": "sess-1", "userId": USER, "userEmail": "tim@example.com", "name": "Tim", "isAdmin": true })),
            )
        } else {
            (StatusCode::UNAUTHORIZED, Json(json!({ "message": "Incorrect email or password" })))
        }
    }

    async fn fake_logout(State(f): State<F>) -> StatusCode {
        f.lock().unwrap().logouts += 1;
        StatusCode::OK
    }

    async fn fake_create(State(f): State<F>, h: HeaderMap, Json(b): Json<Value>) -> (StatusCode, Json<Value>) {
        if !bearer_ok(&h) {
            return (StatusCode::UNAUTHORIZED, Json(json!({})));
        }
        let mut f = f.lock().unwrap();
        f.creates += 1;
        let (id, secret) = (format!("key-{}", f.creates), format!("secret-{}", f.creates));
        assert_eq!(b["name"], "Family Branch");
        f.perms = b["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap().to_string())
            .collect();
        f.valid.push((id.clone(), secret.clone()));
        (
            StatusCode::CREATED,
            Json(json!({ "secret": secret, "apiKey": { "id": id, "name": "Family Branch" } })),
        )
    }

    async fn fake_me(State(f): State<F>, h: HeaderMap) -> StatusCode {
        let k = h.get("x-api-key").and_then(|v| v.to_str().ok()).unwrap_or("");
        if f.lock().unwrap().valid.iter().any(|(_, s)| s == k) {
            StatusCode::OK
        } else {
            StatusCode::UNAUTHORIZED
        }
    }

    async fn fake_delete(State(f): State<F>, h: HeaderMap, Path(id): Path<String>) -> StatusCode {
        if !bearer_ok(&h) {
            return StatusCode::UNAUTHORIZED;
        }
        let mut f = f.lock().unwrap();
        f.valid.retain(|(i, _)| i != &id);
        f.deleted.push(id);
        StatusCode::NO_CONTENT
    }

    struct Env {
        app: Router,
        db: Arc<Mutex<rusqlite::Connection>>,
        fake: F,
        keys_dir: std::path::PathBuf,
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.keys_dir);
        }
    }

    async fn setup() -> Env {
        let fake: F = Default::default();
        let immich = Router::new()
            .route("/api/auth/login", post(fake_login))
            .route("/api/auth/logout", post(fake_logout))
            .route("/api/api-keys", post(fake_create))
            .route("/api/api-keys/me", get(fake_me))
            .route("/api/api-keys/{id}", delete(fake_delete))
            .with_state(fake.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, immich).await.unwrap() });

        static N: AtomicUsize = AtomicUsize::new(0);
        let keys_dir = std::env::temp_dir().join(format!(
            "fb-auth-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let state = AppState {
            db: Arc::new(Mutex::new(db::open(":memory:").unwrap())),
            http: reqwest::Client::new(),
            immich_url: format!("http://{addr}"),
            immich_api_key: String::new(),
            keys: KeyStore::new(keys_dir.clone()).unwrap(),
            people: Arc::new(crate::store::Store::new(keys_dir.join("trees")).unwrap()),
            cookie_secure: false,
        };
        Env { db: state.db.clone(), app: router(state), fake, keys_dir }
    }

    async fn send(env: &Env, req: Request<Body>) -> Response {
        env.app.clone().oneshot(req).await.unwrap()
    }

    fn post_form(uri: &str, body: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::post(uri).header("content-type", "application/x-www-form-urlencoded");
        if let Some(c) = cookie {
            b = b.header("cookie", c);
        }
        b.body(Body::from(body.to_string())).unwrap()
    }

    fn get_page(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::get(uri);
        if let Some(c) = cookie {
            b = b.header("cookie", c);
        }
        b.body(Body::empty()).unwrap()
    }

    fn location(r: &Response) -> &str {
        r.headers()[header::LOCATION].to_str().unwrap()
    }

    async fn text(r: Response) -> String {
        String::from_utf8(axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap()
    }

    /// Signs in and returns the "fb_session=..." cookie pair.
    async fn sign_in(env: &Env) -> String {
        let r = send(env, post_form("/login", GOOD, None)).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&r), "/");
        let set = r.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Lax"));
        set.split(';').next().unwrap().to_string()
    }

    fn key_file(env: &Env) -> std::path::PathBuf {
        env.keys_dir.join(format!("{USER}.json"))
    }

    #[tokio::test]
    async fn sign_in_creates_scoped_key_stores_it_privately_and_logs_immich_out() {
        let env = setup().await;
        let cookie = sign_in(&env).await;
        {
            let f = env.fake.lock().unwrap();
            assert_eq!(f.creates, 1);
            assert_eq!(f.perms, immich::KEY_PERMISSIONS);
            assert_eq!(f.logouts, 1, "the Immich session must be discarded");
        }
        let stored = std::fs::read_to_string(key_file(&env)).unwrap();
        assert!(stored.contains("secret-1") && stored.contains("key-1"));
        assert!(!stored.contains("right"), "the password must never be stored");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(key_file(&env)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let r = send(&env, get_page("/", Some(&cookie))).await;
        assert_eq!(r.status(), StatusCode::OK);
        let page = text(r).await;
        assert!(page.contains("Tim") && page.contains("tim@example.com") && page.contains("Connected to Immich"));
        // Account actions live in the top-right menu, not on the page body.
        assert!(page.contains(r#"<details class="account">"#));
        assert!(page.contains(r#"action="/logout""#) && page.contains(r#"href="/disconnect""#));
        assert!(!page.contains(r#"name="password""#), "no password box on the home page");
        let r = send(&env, get_page("/disconnect", Some(&cookie))).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert!(text(r).await.contains(r#"name="password""#));
    }

    #[tokio::test]
    async fn wrong_password_gets_no_session_and_no_key() {
        let env = setup().await;
        let r = send(&env, post_form("/login", "email=tim%40example.com&password=wrong", None)).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        assert!(r.headers().get(header::SET_COOKIE).is_none());
        assert!(text(r).await.contains("didn&#39;t accept"));
        assert_eq!(env.fake.lock().unwrap().creates, 0);
        assert!(!key_file(&env).exists());
    }

    #[tokio::test]
    async fn too_many_wrong_passwords_stop_asking_immich() {
        let env = setup().await;
        for _ in 0..MAX_PER_EMAIL {
            let r = send(&env, post_form("/login", "email=tim%40example.com&password=wrong", None)).await;
            assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        }
        // Even the right password is refused for a while, for that email (any case)...
        let r = send(&env, post_form("/login", "email=TIM%40example.com&password=right", None)).await;
        assert_eq!(r.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(r.headers().get(header::SET_COOKIE).is_none());
        assert!(text(r).await.contains("Too many wrong passwords"));
        // ...but not for anyone else.
        let r = send(&env, post_form("/login", "email=other%40example.com&password=x", None)).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn signing_in_again_reuses_the_working_key() {
        let env = setup().await;
        sign_in(&env).await;
        sign_in(&env).await;
        let f = env.fake.lock().unwrap();
        assert_eq!(f.creates, 1);
        assert_eq!(f.logouts, 2);
    }

    #[tokio::test]
    async fn a_key_revoked_in_immich_is_replaced_on_next_sign_in() {
        let env = setup().await;
        sign_in(&env).await;
        env.fake.lock().unwrap().valid.clear(); // user revoked it in Immich
        sign_in(&env).await;
        assert_eq!(env.fake.lock().unwrap().creates, 2);
        assert!(std::fs::read_to_string(key_file(&env)).unwrap().contains("secret-2"));
    }

    #[tokio::test]
    async fn pages_need_a_session() {
        let env = setup().await;
        let r = send(&env, get_page("/", None)).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&r), "/login");
        let r = send(&env, get_page("/", Some("fb_session=forged"))).await;
        assert_eq!(location(&r), "/login");
    }

    #[tokio::test]
    async fn sign_out_ends_the_session_but_keeps_the_key() {
        let env = setup().await;
        let cookie = sign_in(&env).await;
        let r = send(&env, post_form("/logout", "", Some(&cookie))).await;
        assert_eq!(location(&r), "/login");
        assert!(r.headers()[header::SET_COOKIE].to_str().unwrap().contains("Max-Age=0"));
        let r = send(&env, get_page("/", Some(&cookie))).await;
        assert_eq!(location(&r), "/login");
        assert!(key_file(&env).exists());
    }

    #[tokio::test]
    async fn disconnect_revokes_the_key_in_immich_and_deletes_it_here() {
        let env = setup().await;
        let cookie = sign_in(&env).await;
        let r = send(&env, post_form("/disconnect", "password=right", Some(&cookie))).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&r), "/login");
        {
            let f = env.fake.lock().unwrap();
            assert_eq!(f.deleted, vec!["key-1".to_string()]);
            assert_eq!(f.logouts, 2);
        }
        assert!(!key_file(&env).exists());
        assert_eq!(db::account(&env.db.lock().unwrap(), USER).unwrap(), None, "account forgotten, so nothing stays shared");
        let r = send(&env, get_page("/", Some(&cookie))).await;
        assert_eq!(location(&r), "/login");
    }

    #[tokio::test]
    async fn disconnect_with_wrong_password_changes_nothing() {
        let env = setup().await;
        let cookie = sign_in(&env).await;
        let r = send(&env, post_form("/disconnect", "password=wrong", Some(&cookie))).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        assert!(text(r).await.contains("Nothing was changed"));
        assert!(env.fake.lock().unwrap().deleted.is_empty());
        assert!(key_file(&env).exists());
        let r = send(&env, get_page("/", Some(&cookie))).await;
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[test]
    fn reads_the_session_cookie_among_others() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; fb_session=abc; b=2".parse().unwrap());
        assert_eq!(session_token(&h).as_deref(), Some("abc"));
        h.insert(header::COOKIE, "fb_session=".parse().unwrap());
        assert_eq!(session_token(&h), None);
    }
}
