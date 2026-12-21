//! The few Immich API calls the "Connect to Immich" flow needs.
//! Verified against Immich v3.4.2 with dev/check-immich-auth.sh (see docs/immich-api.md).

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde_json::json;
use std::fmt;

/// Name shown in the user's Immich settings under API Keys.
pub const KEY_NAME: &str = "Family Branch";

/// Read-only scopes. `person.read` covers people and face thumbnails;
/// photo thumbnails need `asset.view`. Never `all`.
pub const KEY_PERMISSIONS: &[&str] = &[
    "person.read",
    "face.read",
    "asset.read",
    "asset.view",
    "album.read",
];

#[derive(Debug)]
pub enum ImmichError {
    /// Immich rejected the email/password.
    BadCredentials,
    /// Couldn't reach Immich at all.
    Unreachable(String),
    /// Immich answered, but not as expected.
    Unexpected(u16, String),
}

impl fmt::Display for ImmichError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImmichError::BadCredentials => write!(f, "Immich rejected the credentials"),
            ImmichError::Unreachable(e) => write!(f, "Immich unreachable: {e}"),
            ImmichError::Unexpected(code, body) => {
                let body: String = body.chars().take(200).collect();
                write!(f, "unexpected Immich response {code}: {body}")
            }
        }
    }
}

fn unreachable(e: reqwest::Error) -> ImmichError {
    ImmichError::Unreachable(e.to_string())
}

async fn unexpected(r: reqwest::Response) -> ImmichError {
    let code = r.status().as_u16();
    ImmichError::Unexpected(code, r.text().await.unwrap_or_default())
}

/// A short-lived Immich session. Used once to create or revoke the key, then logged out.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Login {
    pub access_token: String,
    pub user_id: String,
    pub user_email: String,
    pub name: String,
}

pub async fn login(
    http: &Client,
    base: &str,
    email: &str,
    password: &str,
) -> Result<Login, ImmichError> {
    let r = http
        .post(format!("{base}/api/auth/login"))
        .json(&json!({ "email": email, "password": password }))
        .send()
        .await
        .map_err(unreachable)?;
    match r.status() {
        s if s.is_success() => r
            .json::<Login>()
            .await
            .map_err(|e| ImmichError::Unexpected(s.as_u16(), e.to_string())),
        // 401 = wrong password; 400 = malformed email etc.
        StatusCode::UNAUTHORIZED | StatusCode::BAD_REQUEST => Err(ImmichError::BadCredentials),
        _ => Err(unexpected(r).await),
    }
}

pub async fn logout(http: &Client, base: &str, token: &str) {
    // Best effort: the session only exists to create or revoke the key.
    let _ = http
        .post(format!("{base}/api/auth/logout"))
        .bearer_auth(token)
        .send()
        .await;
}

pub struct NewKey {
    pub id: String,
    pub secret: String,
}

#[derive(Deserialize)]
struct CreateKeyResponse {
    secret: String,
    id: Option<String>,
    #[serde(rename = "apiKey")]
    api_key: Option<IdOnly>,
}

#[derive(Deserialize)]
struct IdOnly {
    id: String,
}

/// Create the scoped "Family Branch" key for the signed-in user.
pub async fn create_key(http: &Client, base: &str, token: &str) -> Result<NewKey, ImmichError> {
    let r = http
        .post(format!("{base}/api/api-keys"))
        .bearer_auth(token)
        .json(&json!({ "name": KEY_NAME, "permissions": KEY_PERMISSIONS }))
        .send()
        .await
        .map_err(unreachable)?;
    if !r.status().is_success() {
        return Err(unexpected(r).await);
    }
    let code = r.status().as_u16();
    let body: CreateKeyResponse = r
        .json()
        .await
        .map_err(|e| ImmichError::Unexpected(code, e.to_string()))?;
    let id = body
        .id
        .or(body.api_key.map(|k| k.id))
        .ok_or_else(|| ImmichError::Unexpected(code, "no key id in response".into()))?;
    Ok(NewKey {
        id,
        secret: body.secret,
    })
}

/// Does this key still work? `false` if Immich says it was revoked.
pub async fn key_is_valid(http: &Client, base: &str, secret: &str) -> Result<bool, ImmichError> {
    let r = http
        .get(format!("{base}/api/api-keys/me"))
        .header("x-api-key", secret)
        .send()
        .await
        .map_err(unreachable)?;
    match r.status() {
        s if s.is_success() => Ok(true),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Ok(false),
        _ => Err(unexpected(r).await),
    }
}

/// Revoke a key. Needs a session token: the scoped key itself can't delete keys.
/// A key that's already gone counts as revoked.
pub async fn delete_key(http: &Client, base: &str, token: &str, id: &str) -> Result<(), ImmichError> {
    let r = http
        .delete(format!("{base}/api/api-keys/{id}"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(unreachable)?;
    match r.status() {
        s if s.is_success() => Ok(()),
        StatusCode::NOT_FOUND => Ok(()),
        _ => Err(unexpected(r).await),
    }
}

/// Immich ids are UUIDs. Checked before an id goes into an Immich URL, so a
/// crafted id can't reach a different endpoint.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// A person (a recognised face) in the user's Immich library.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImmichPerson {
    pub id: String,
    /// Empty until someone names the face in Immich.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_hidden: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PeoplePage {
    people: Vec<ImmichPerson>,
    #[serde(default)]
    has_next_page: bool,
}

/// Every non-hidden person in the user's library (needs `person.read`).
pub async fn list_people(http: &Client, base: &str, key: &str) -> Result<Vec<ImmichPerson>, ImmichError> {
    let mut all = Vec::new();
    for page in 1..=100 {
        let r = http
            .get(format!("{base}/api/people"))
            .header("x-api-key", key)
            .query(&[("page", page), ("size", 500)])
            .send()
            .await
            .map_err(unreachable)?;
        if !r.status().is_success() {
            return Err(unexpected(r).await);
        }
        let code = r.status().as_u16();
        let p: PeoplePage = r
            .json()
            .await
            .map_err(|e| ImmichError::Unexpected(code, e.to_string()))?;
        all.extend(p.people.into_iter().filter(|p| !p.is_hidden));
        if !p.has_next_page {
            break;
        }
    }
    Ok(all)
}

/// A person's face thumbnail: (content type, bytes). Needs `person.read`.
pub async fn person_thumbnail(
    http: &Client,
    base: &str,
    key: &str,
    person_id: &str,
) -> Result<(String, Vec<u8>), ImmichError> {
    if !valid_id(person_id) {
        return Err(ImmichError::Unexpected(400, "invalid person id".into()));
    }
    let r = http
        .get(format!("{base}/api/people/{person_id}/thumbnail"))
        .header("x-api-key", key)
        .send()
        .await
        .map_err(unreachable)?;
    if !r.status().is_success() {
        return Err(unexpected(r).await);
    }
    let ct = r
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = r.bytes().await.map_err(unreachable)?;
    Ok((ct, bytes.to_vec()))
}

/// A photo or video in the user's library.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    /// When it was taken, in the camera's local time (written with a `Z`, but local).
    #[serde(default)]
    pub local_date_time: String,
    #[serde(rename = "type", default)]
    pub kind: String,
}

impl Asset {
    /// `YYYY-MM-DD` it was taken on, local time.
    pub fn day(&self) -> &str {
        self.local_date_time.get(..10).unwrap_or("")
    }
}

#[derive(Deserialize)]
struct SearchResult {
    assets: SearchPage,
}

#[derive(Deserialize)]
struct SearchPage {
    items: Vec<Asset>,
}

/// Which photos to offer when picking.
pub enum PhotoSearch<'a> {
    /// Taken on this day (`YYYY-MM-DD`, local time).
    Day(&'a str),
    /// With this Immich person in them, newest first.
    Person(&'a str),
}

/// Search the user's photos (needs `asset.read`). At most `limit`.
pub async fn search_photos(
    http: &Client,
    base: &str,
    key: &str,
    search: PhotoSearch<'_>,
    limit: usize,
) -> Result<Vec<Asset>, ImmichError> {
    let body = match &search {
        PhotoSearch::Day(day) => {
            // Immich filters on UTC; local days can be up to a day off either way,
            // so ask for three days and keep the ones whose local date matches.
            let (y, m, d) = (day[..4].parse().unwrap_or(0), day[5..7].parse().unwrap_or(1), day[8..10].parse().unwrap_or(1));
            let n = crate::tree::days_from_civil(y, m, d);
            let iso = |n: i64| {
                let (y, m, d) = crate::tree::civil_from_days(n);
                format!("{y:04}-{m:02}-{d:02}T00:00:00.000Z")
            };
            json!({ "takenAfter": iso(n - 1), "takenBefore": iso(n + 2), "size": 1000, "order": "asc" })
        }
        PhotoSearch::Person(id) => {
            if !valid_id(id) {
                return Err(ImmichError::Unexpected(400, "invalid person id".into()));
            }
            json!({ "personIds": [id], "size": limit.min(1000), "order": "desc" })
        }
    };
    let r = http
        .post(format!("{base}/api/search/metadata"))
        .header("x-api-key", key)
        .json(&body)
        .send()
        .await
        .map_err(unreachable)?;
    if !r.status().is_success() {
        return Err(unexpected(r).await);
    }
    let code = r.status().as_u16();
    let page: SearchResult = r.json().await.map_err(|e| ImmichError::Unexpected(code, e.to_string()))?;
    let mut items = page.assets.items;
    if let PhotoSearch::Day(day) = search {
        items.retain(|a| a.day() == day);
    }
    items.truncate(limit);
    Ok(items)
}

/// A photo's thumbnail (small) or preview (large): (content type, bytes).
/// Needs `asset.view`. Immich only serves the key owner's own photos.
pub async fn asset_thumbnail(
    http: &Client,
    base: &str,
    key: &str,
    asset_id: &str,
    large: bool,
) -> Result<(String, Vec<u8>), ImmichError> {
    if !valid_id(asset_id) {
        return Err(ImmichError::Unexpected(400, "invalid asset id".into()));
    }
    let r = http
        .get(format!("{base}/api/assets/{asset_id}/thumbnail"))
        .header("x-api-key", key)
        .query(&[("size", if large { "preview" } else { "thumbnail" })])
        .send()
        .await
        .map_err(unreachable)?;
    if !r.status().is_success() {
        return Err(unexpected(r).await);
    }
    let ct = r
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();
    let bytes = r.bytes().await.map_err(unreachable)?;
    Ok((ct, bytes.to_vec()))
}
