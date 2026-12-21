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
-- Secret birthday-calendar links: one per person in an account's tree, so each
-- calendar names relationships from that person's side. Calendar apps fetch the
-- feed without a session, so the link itself is the key: only its SHA-256 is stored.
CREATE TABLE IF NOT EXISTS calendar_feed (
  token_hash TEXT PRIMARY KEY,
  immich_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  person_id TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (immich_user_id, person_id)
);
-- Private links for group members without an Immich account (groups.md names
-- them). One link per member; only its SHA-256 is stored.
CREATE TABLE IF NOT EXISTS share_link (
  token_hash TEXT PRIMARY KEY,
  immich_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  member_id TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (immich_user_id, member_id)
);
-- Birthday calendars for group members (groups with the calendar switch on).
-- viewer is u:<immich user id> for a member who signs in, m:<member id> for
-- a link-only one. Separate from share_link, so giving the calendar URL to a
-- calendar host never gives away the private link. Only the SHA-256 is stored.
CREATE TABLE IF NOT EXISTS group_feed (
  token_hash TEXT PRIMARY KEY,
  immich_user_id TEXT NOT NULL REFERENCES account(immich_user_id) ON DELETE CASCADE,
  viewer TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (immich_user_id, viewer)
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

/// A birthday-calendar link: whose tree, and whose point of view.
#[derive(Debug, Clone, PartialEq)]
pub struct Feed {
    pub account: Account,
    pub person_id: String,
}

/// A new secret calendar link for `person_id` in this account's tree (256 random
/// bits, hex), replacing any earlier link for that person, which stops working.
pub fn create_feed(c: &Connection, user_id: &str, person_id: &str) -> rusqlite::Result<String> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).expect("OS random number generator");
    let token = hex(&buf);
    c.execute(
        "INSERT INTO calendar_feed (token_hash, immich_user_id, person_id) VALUES (?1, ?2, ?3)
         ON CONFLICT(immich_user_id, person_id) DO UPDATE SET token_hash = excluded.token_hash, created_at = datetime('now')",
        params![hash_token(&token), user_id, person_id],
    )?;
    Ok(token)
}

/// Whose calendar this link is.
pub fn feed(c: &Connection, token: &str) -> rusqlite::Result<Option<Feed>> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    c.query_row(
        "SELECT a.immich_user_id, a.name, a.email, f.person_id
           FROM calendar_feed f JOIN account a ON a.immich_user_id = f.immich_user_id
          WHERE f.token_hash = ?1",
        params![hash_token(&token.to_ascii_lowercase())],
        |r| {
            Ok(Feed {
                account: Account { immich_user_id: r.get(0)?, name: r.get(1)?, email: r.get(2)? },
                person_id: r.get(3)?,
            })
        },
    )
    .optional()
}

/// This account's links: (person id, made at "YYYY-MM-DD HH:MM:SS" UTC).
pub fn feeds(c: &Connection, user_id: &str) -> rusqlite::Result<Vec<(String, String)>> {
    let mut st = c.prepare("SELECT person_id, created_at FROM calendar_feed WHERE immich_user_id = ?1 ORDER BY created_at")?;
    let rows = st.query_map(params![user_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

/// Turn off one person's link. Whether there was one.
pub fn delete_feed(c: &Connection, user_id: &str, person_id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM calendar_feed WHERE immich_user_id = ?1 AND person_id = ?2", params![user_id, person_id])? > 0)
}

/// Turn off every link of this account.
pub fn delete_feeds_for(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM calendar_feed WHERE immich_user_id = ?1", params![user_id])?;
    Ok(())
}

/// Everyone who has signed in to Family Branch, by name.
pub fn accounts(c: &Connection) -> rusqlite::Result<Vec<Account>> {
    let mut st = c.prepare("SELECT immich_user_id, name, email FROM account ORDER BY name COLLATE NOCASE, immich_user_id")?;
    let rows = st.query_map([], |r| Ok(Account { immich_user_id: r.get(0)?, name: r.get(1)?, email: r.get(2)? }))?;
    rows.collect()
}

pub fn account(c: &Connection, user_id: &str) -> rusqlite::Result<Option<Account>> {
    c.query_row(
        "SELECT immich_user_id, name, email FROM account WHERE immich_user_id = ?1",
        params![user_id],
        |r| Ok(Account { immich_user_id: r.get(0)?, name: r.get(1)?, email: r.get(2)? }),
    )
    .optional()
}

/// A new private link for a link-only group member, replacing any earlier one.
pub fn create_share_link(c: &Connection, user_id: &str, member_id: &str) -> rusqlite::Result<String> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).expect("OS random number generator");
    let token = hex(&buf);
    c.execute(
        "INSERT INTO share_link (token_hash, immich_user_id, member_id) VALUES (?1, ?2, ?3)
         ON CONFLICT(immich_user_id, member_id) DO UPDATE SET token_hash = excluded.token_hash, created_at = datetime('now')",
        params![hash_token(&token), user_id, member_id],
    )?;
    Ok(token)
}

/// Whose link this is: (the sharing account, member id).
pub fn share_link(c: &Connection, token: &str) -> rusqlite::Result<Option<(Account, String)>> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    c.query_row(
        "SELECT a.immich_user_id, a.name, a.email, l.member_id
           FROM share_link l JOIN account a ON a.immich_user_id = l.immich_user_id
          WHERE l.token_hash = ?1",
        params![hash_token(&token.to_ascii_lowercase())],
        |r| Ok((Account { immich_user_id: r.get(0)?, name: r.get(1)?, email: r.get(2)? }, r.get(3)?)),
    )
    .optional()
}

/// Members of this account that have a link: member id -> made at (UTC).
pub fn share_links(c: &Connection, user_id: &str) -> rusqlite::Result<std::collections::HashMap<String, String>> {
    let mut st = c.prepare("SELECT member_id, created_at FROM share_link WHERE immich_user_id = ?1")?;
    let rows = st.query_map(params![user_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

pub fn delete_share_link(c: &Connection, user_id: &str, member_id: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM share_link WHERE immich_user_id = ?1 AND member_id = ?2", params![user_id, member_id])? > 0)
}

pub fn delete_share_links_for(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM share_link WHERE immich_user_id = ?1", params![user_id])?;
    c.execute("DELETE FROM group_feed WHERE immich_user_id = ?1", params![user_id])?;
    Ok(())
}

/// A new birthday-calendar link for a group member of `owner`'s, replacing any earlier one.
pub fn create_group_feed(c: &Connection, owner: &str, viewer: &str) -> rusqlite::Result<String> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).expect("OS random number generator");
    let token = hex(&buf);
    c.execute(
        "INSERT INTO group_feed (token_hash, immich_user_id, viewer) VALUES (?1, ?2, ?3)
         ON CONFLICT(immich_user_id, viewer) DO UPDATE SET token_hash = excluded.token_hash, created_at = datetime('now')",
        params![hash_token(&token), owner, viewer],
    )?;
    Ok(token)
}

/// Whose calendar link this is: (the sharing account, viewer).
pub fn group_feed(c: &Connection, token: &str) -> rusqlite::Result<Option<(Account, String)>> {
    if token.len() != 64 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    c.query_row(
        "SELECT a.immich_user_id, a.name, a.email, f.viewer
           FROM group_feed f JOIN account a ON a.immich_user_id = f.immich_user_id
          WHERE f.token_hash = ?1",
        params![hash_token(&token.to_ascii_lowercase())],
        |r| Ok((Account { immich_user_id: r.get(0)?, name: r.get(1)?, email: r.get(2)? }, r.get(3)?)),
    )
    .optional()
}

/// When this viewer's calendar link was made (UTC), if they have one.
pub fn group_feed_made(c: &Connection, owner: &str, viewer: &str) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT created_at FROM group_feed WHERE immich_user_id = ?1 AND viewer = ?2", params![owner, viewer], |r| r.get(0)).optional()
}

pub fn delete_group_feed(c: &Connection, owner: &str, viewer: &str) -> rusqlite::Result<bool> {
    Ok(c.execute("DELETE FROM group_feed WHERE immich_user_id = ?1 AND viewer = ?2", params![owner, viewer])? > 0)
}

/// Forget a disconnected account. Its sessions and links go with it (ON DELETE
/// CASCADE), and everything that looks up a sharer by account (`/shared`, shared
/// trees, calendars) stops finding it. Its tree files stay; signing in again
/// re-creates the row.
pub fn delete_account(c: &Connection, user_id: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM account WHERE immich_user_id = ?1", params![user_id])?;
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
    fn calendar_links_are_hashed_per_person_and_replaceable() {
        let c = open(":memory:").unwrap();
        upsert_account(&c, "u1", "Tim", "t@example.com").unwrap();
        upsert_account(&c, "u2", "Other", "o@example.com").unwrap();
        assert!(feeds(&c, "u1").unwrap().is_empty());
        let me = create_feed(&c, "u1", "p-me").unwrap();
        let mom = create_feed(&c, "u1", "p-mom").unwrap();
        create_feed(&c, "u2", "p-me").unwrap();
        assert_eq!(me.len(), 64);
        let f = feed(&c, &mom).unwrap().unwrap();
        assert_eq!((f.account.immich_user_id.as_str(), f.person_id.as_str()), ("u1", "p-mom"));
        assert_eq!(feed(&c, &me.to_uppercase()).unwrap().unwrap().person_id, "p-me");
        let stored: Vec<String> = c.prepare("SELECT token_hash FROM calendar_feed").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(!stored.contains(&me), "only hashes are stored");
        assert_eq!(feeds(&c, "u1").unwrap().len(), 2);
        let me2 = create_feed(&c, "u1", "p-me").unwrap();
        assert!(feed(&c, &me).unwrap().is_none(), "the old link stops working");
        assert!(feed(&c, &me2).unwrap().is_some());
        assert_eq!(feeds(&c, "u1").unwrap().len(), 2);
        assert!(feed(&c, "short").unwrap().is_none());
        assert!(delete_feed(&c, "u1", "p-mom").unwrap());
        assert!(!delete_feed(&c, "u2", "p-mom").unwrap());
        assert!(feed(&c, &mom).unwrap().is_none());
        delete_feeds_for(&c, "u1").unwrap();
        assert!(feed(&c, &me2).unwrap().is_none());
        assert_eq!(feeds(&c, "u2").unwrap().len(), 1);
    }

    #[test]
    fn share_links_are_hashed_per_member() {
        let c = open(":memory:").unwrap();
        upsert_account(&c, "u1", "Tim", "t@example.com").unwrap();
        upsert_account(&c, "u2", "avery", "a@example.com").unwrap();
        assert_eq!(accounts(&c).unwrap().iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["avery", "Tim"]);
        assert_eq!(account(&c, "u2").unwrap().unwrap().email, "a@example.com");
        let g = create_share_link(&c, "u1", "m-grandma").unwrap();
        let (who, member) = share_link(&c, &g).unwrap().unwrap();
        assert_eq!((who.immich_user_id.as_str(), member.as_str()), ("u1", "m-grandma"));
        let stored: String = c.query_row("SELECT token_hash FROM share_link", [], |r| r.get(0)).unwrap();
        assert_ne!(stored, g);
        assert!(share_links(&c, "u1").unwrap().contains_key("m-grandma"));
        let g2 = create_share_link(&c, "u1", "m-grandma").unwrap();
        assert!(share_link(&c, &g).unwrap().is_none(), "a new link replaces the old one");
        assert!(delete_share_link(&c, "u1", "m-grandma").unwrap());
        assert!(share_link(&c, &g2).unwrap().is_none());
        let g3 = create_share_link(&c, "u1", "m-x").unwrap();
        let cal = create_group_feed(&c, "u1", "m:m-x").unwrap();
        assert_ne!(cal, g3);
        assert_eq!(group_feed(&c, &cal).unwrap().unwrap().1, "m:m-x");
        assert!(group_feed(&c, &g3).unwrap().is_none(), "a private link is not a calendar link");
        assert!(group_feed_made(&c, "u1", "m:m-x").unwrap().is_some());
        let cal2 = create_group_feed(&c, "u1", "m:m-x").unwrap();
        assert!(group_feed(&c, &cal).unwrap().is_none(), "a new calendar link replaces the old one");
        assert!(delete_group_feed(&c, "u1", "m:m-x").unwrap());
        assert!(group_feed(&c, &cal2).unwrap().is_none());
        let cal3 = create_group_feed(&c, "u1", "u:u2").unwrap();
        delete_share_links_for(&c, "u1").unwrap();
        assert!(share_link(&c, &g3).unwrap().is_none());
        assert!(group_feed(&c, &cal3).unwrap().is_none(), "disconnecting turns calendars off too");
    }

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
