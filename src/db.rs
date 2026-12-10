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
    migrate(&conn)?;
    Ok(conn)
}

/// People data, version 1: every person belongs to one Immich account (the tree's owner).
const PEOPLE_V1: &str = "
CREATE TABLE person (
  id INTEGER PRIMARY KEY,
  owner_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  display_name TEXT NOT NULL,
  immich_person_id TEXT,
  -- Matches a re-imported contact to this row: 'uid:<vCard UID>' or 'fn:<lower-cased name>'.
  source_key TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (owner_user_id, immich_person_id),
  UNIQUE (owner_user_id, source_key)
);
-- One row per value: name parts, birthday, each phone/email/address, related names...
CREATE TABLE person_field (
  id INTEGER PRIMARY KEY,
  person_id INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  label TEXT NOT NULL DEFAULT '',
  value TEXT NOT NULL,
  position INTEGER NOT NULL DEFAULT 0,
  private INTEGER NOT NULL DEFAULT 0  -- private for this person only
);
CREATE INDEX person_field_person ON person_field(person_id);
-- A field kind the owner marked private for everyone in their tree (e.g. every birthday).
CREATE TABLE private_kind (
  owner_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  PRIMARY KEY (owner_user_id, kind)
);
CREATE TABLE relationship (
  id INTEGER PRIMARY KEY,
  owner_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  person_a INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  person_b INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE,
  kind TEXT NOT NULL  -- parent, spouse, sibling, ...
);
CREATE TABLE journal_entry (
  id INTEGER PRIMARY KEY,
  owner_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  entry_date TEXT NOT NULL,
  body_md TEXT NOT NULL
);
CREATE TABLE journal_person (
  entry_id INTEGER NOT NULL REFERENCES journal_entry(id) ON DELETE CASCADE,
  person_id INTEGER NOT NULL REFERENCES person(id) ON DELETE CASCADE
);
";

fn table_rows(c: &Connection, table: &str) -> rusqlite::Result<i64> {
    let exists: i64 = c.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [table],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Ok(0);
    }
    c.query_row(&format!("SELECT count(*) FROM \"{table}\""), [], |r| r.get(0))
}

/// Schema versions live in `PRAGMA user_version`.
fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        // Version 0 had placeholder people tables with no owner. Nothing ever wrote to
        // them, so they are replaced. Refuse rather than drop anything that has data.
        for t in ["person", "relationship", "journal_entry", "journal_person"] {
            if table_rows(c, t)? > 0 {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(1),
                    Some(format!("migration to v1: table {t} unexpectedly has data; not dropping it")),
                ));
            }
        }
        c.execute_batch(&format!(
            "BEGIN;
             DROP TABLE IF EXISTS journal_person;
             DROP TABLE IF EXISTS journal_entry;
             DROP TABLE IF EXISTS relationship;
             DROP TABLE IF EXISTS person;
             {people}
             PRAGMA user_version = 1;
             COMMIT;",
            people = PEOPLE_V1
        ))?;
    }
    if version < 2 {
        // v2: the account owner is a person in their own tree (the root), and a
        // relationship can't be recorded twice. relationship kinds: 'parent'
        // (person_a is a parent of person_b), 'partner' and 'sibling' (stored with
        // person_a < person_b).
        c.execute_batch(
            "BEGIN;
             ALTER TABLE person ADD COLUMN is_self INTEGER NOT NULL DEFAULT 0;
             CREATE UNIQUE INDEX person_one_self ON person(owner_user_id) WHERE is_self = 1;
             CREATE UNIQUE INDEX relationship_unique ON relationship(owner_user_id, person_a, person_b, kind);
             PRAGMA user_version = 2;
             COMMIT;",
        )?;
    }
    if version < 3 {
        // v3: details typed in by the user (manual = 1) survive re-importing the
        // contact; imported details are replaced by the new card.
        c.execute_batch(
            "BEGIN;
             ALTER TABLE person_field ADD COLUMN manual INTEGER NOT NULL DEFAULT 0;
             PRAGMA user_version = 3;
             COMMIT;",
        )?;
    }
    Ok(())
}

/// Step 4 (2026-12-10): people live in markdown files now (`store`). Once
/// `people::move_from_sqlite` has copied them out, drop the old tables. A copy of
/// the database as it was is kept beside it as `<db>.before-markdown`.
pub fn retire_people_tables(c: &Connection, db_path: &str) -> rusqlite::Result<bool> {
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version != 3 {
        return Ok(false);
    }
    let backup = format!("{db_path}.before-markdown");
    if db_path != ":memory:" && !Path::new(&backup).exists() && table_rows(c, "person")? > 0 {
        c.execute("VACUUM INTO ?1", [&backup])?;
    }
    c.execute_batch(
        "BEGIN;
         DROP TABLE IF EXISTS journal_person;
         DROP TABLE IF EXISTS journal_entry;
         DROP TABLE IF EXISTS relationship;
         DROP TABLE IF EXISTS person_field;
         DROP TABLE IF EXISTS private_kind;
         DROP TABLE IF EXISTS person;
         PRAGMA user_version = 4;
         COMMIT;",
    )?;
    Ok(true)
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
