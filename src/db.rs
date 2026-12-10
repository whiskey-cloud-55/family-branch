use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const SCHEMA: &str = "
-- One row per Immich account that has connected. Its key lives in the key store, not here.
CREATE TABLE IF NOT EXISTS account (
  immich_user_id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  email TEXT NOT NULL,
  connected_at TEXT NOT NULL DEFAULT (datetime('now'))
);
-- Browser sessions. Only a SHA-256 of the cookie value is stored.
CREATE TABLE IF NOT EXISTS session (
  token_hash TEXT PRIMARY KEY,
  immich_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS person (
  id INTEGER PRIMARY KEY,
  display_name TEXT NOT NULL,
  immich_person_id TEXT UNIQUE,
  contact_json TEXT NOT NULL DEFAULT '{}'
);
CREATE TABLE IF NOT EXISTS relationship (
  id INTEGER PRIMARY KEY,
  person_a INTEGER NOT NULL REFERENCES person(id),
  person_b INTEGER NOT NULL REFERENCES person(id),
  kind TEXT NOT NULL  -- parent, spouse, sibling, ...
);
CREATE TABLE IF NOT EXISTS journal_entry (
  id INTEGER PRIMARY KEY,
  entry_date TEXT NOT NULL,
  body_md TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS journal_person (
  entry_id INTEGER NOT NULL REFERENCES journal_entry(id),
  person_id INTEGER NOT NULL REFERENCES person(id)
);
";

pub fn open(path: &str) -> rusqlite::Result<Connection> {
    if let Some(dir) = Path::new(path).parent() {
        if !dir.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(dir);
        }
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub immich_user_id: String,
    pub name: String,
    pub email: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

pub fn upsert_account(c: &Connection, user_id: &str, name: &str, email: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO account (immich_user_id, name, email) VALUES (?1, ?2, ?3)
         ON CONFLICT(immich_user_id) DO UPDATE SET name = excluded.name, email = excluded.email",
        params![user_id, name, email],
    )?;
    Ok(())
}

/// Start a session and return the cookie value (256 random bits, hex).
pub fn create_session(c: &Connection, user_id: &str, ttl_secs: i64) -> rusqlite::Result<String> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).expect("OS random number generator");
    let token = hex(&buf);
    c.execute("DELETE FROM session WHERE expires_at <= ?1", params![now()])?;
    c.execute(
        "INSERT INTO session (token_hash, immich_user_id, expires_at) VALUES (?1, ?2, ?3)",
        params![hash_token(&token), user_id, now() + ttl_secs],
    )?;
    Ok(token)
}

pub fn session_account(c: &Connection, token: &str) -> rusqlite::Result<Option<Account>> {
    c.query_row(
        "SELECT a.immich_user_id, a.name, a.email
           FROM session s JOIN account a ON a.immich_user_id = s.immich_user_id
          WHERE s.token_hash = ?1 AND s.expires_at > ?2",
        params![hash_token(token), now()],
        |r| {
            Ok(Account {
                immich_user_id: r.get(0)?,
                name: r.get(1)?,
                email: r.get(2)?,
            })
        },
    )
    .optional()
}

pub fn delete_session(c: &Connection, token: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM session WHERE token_hash = ?1", params![hash_token(token)])?;
    Ok(())
}

pub fn delete_sessions_for(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM session WHERE immich_user_id = ?1", params![user_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_creates_and_is_idempotent() {
        let dir = std::env::temp_dir().join(format!("fb-test-{}", std::process::id()));
        let path = dir.join("t.db");
        let p = path.to_str().unwrap();
        open(p).unwrap();
        let c = open(p).unwrap();
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('person','relationship','journal_entry','journal_person')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    const USER: &str = "1111aaaa-2222-3333-4444-555566667777";

    fn mem() -> Connection {
        let c = open(":memory:").unwrap();
        upsert_account(&c, USER, "Tim", "tim@example.com").unwrap();
        c
    }

    #[test]
    fn session_roundtrip_and_only_hash_is_stored() {
        let c = mem();
        let t = create_session(&c, USER, 60).unwrap();
        assert_eq!(t.len(), 64);
        assert_eq!(session_account(&c, &t).unwrap().unwrap().name, "Tim");
        assert_eq!(session_account(&c, "nope").unwrap(), None);
        let stored: String = c.query_row("SELECT token_hash FROM session", [], |r| r.get(0)).unwrap();
        assert_ne!(stored, t);
        delete_session(&c, &t).unwrap();
        assert_eq!(session_account(&c, &t).unwrap(), None);
    }

    #[test]
    fn expired_sessions_dont_count() {
        let c = mem();
        let t = create_session(&c, USER, -1).unwrap();
        assert_eq!(session_account(&c, &t).unwrap(), None);
    }

    #[test]
    fn tokens_are_unique_and_sessions_end_per_user() {
        let c = mem();
        let a = create_session(&c, USER, 60).unwrap();
        let b = create_session(&c, USER, 60).unwrap();
        assert_ne!(a, b);
        delete_sessions_for(&c, USER).unwrap();
        assert_eq!(session_account(&c, &a).unwrap(), None);
        assert_eq!(session_account(&c, &b).unwrap(), None);
    }
}
