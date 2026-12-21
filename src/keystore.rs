//! Per-user Immich keys, one file each, kept outside the main database so a
//! database export or backup never contains them. Files are 0600 in a 0700
//! directory. No encryption at rest: the decryption key would have to sit on
//! the same disk, so it would only look secure (GitHub issue #1).

use serde::{Deserialize, Serialize};
use std::{
    fmt, fs,
    io::{self, Write},
    path::PathBuf,
};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct StoredKey {
    /// Immich's id for the key, needed to revoke it.
    pub key_id: String,
    pub secret: String,
}

impl fmt::Debug for StoredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredKey")
            .field("key_id", &self.key_id)
            .field("secret", &"<redacted>")
            .finish()
    }
}

#[derive(Clone)]
pub struct KeyStore {
    dir: PathBuf,
}

/// Immich user ids are UUIDs. Anything else could escape the directory.
fn valid_user_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

impl KeyStore {
    pub fn new(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { dir })
    }

    fn path(&self, user_id: &str) -> io::Result<PathBuf> {
        if valid_user_id(user_id) {
            Ok(self.dir.join(format!("{user_id}.json")))
        } else {
            Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid user id"))
        }
    }

    pub fn get(&self, user_id: &str) -> io::Result<Option<StoredKey>> {
        match fs::read(self.path(user_id)?) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Write atomically: a 0600 temp file, then rename over the old one.
    pub fn put(&self, user_id: &str, key: &StoredKey) -> io::Result<()> {
        let path = self.path(user_id)?;
        let tmp = path.with_extension("json.tmp");
        let _ = fs::remove_file(&tmp);
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&serde_json::to_vec(key)?)?;
        f.sync_all()?;
        fs::rename(&tmp, &path)
    }

    pub fn remove(&self, user_id: &str) -> io::Result<()> {
        match fs::remove_file(self.path(user_id)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (KeyStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("fb-ks-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (KeyStore::new(dir.clone()).unwrap(), dir)
    }

    const USER: &str = "1111aaaa-2222-3333-4444-555566667777";

    #[test]
    fn put_get_remove_roundtrip_with_private_perms() {
        let (ks, dir) = store("roundtrip");
        assert_eq!(ks.get(USER).unwrap(), None);
        let k = StoredKey { key_id: "key-1".into(), secret: "s3cret".into() };
        ks.put(USER, &k).unwrap();
        assert_eq!(ks.get(USER).unwrap(), Some(k));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(dir.join(format!("{USER}.json"))), 0o600);
            assert_eq!(mode(dir.clone()), 0o700);
        }
        ks.remove(USER).unwrap();
        ks.remove(USER).unwrap(); // already gone is fine
        assert_eq!(ks.get(USER).unwrap(), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_ids_that_could_escape_the_directory() {
        let (ks, dir) = store("escape");
        let k = StoredKey { key_id: "x".into(), secret: "y".into() };
        for bad in ["../etc", "a/b", "", "abc.json", "ABCDEFGHIJ"] {
            assert!(ks.put(bad, &k).is_err(), "{bad} should be rejected");
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn debug_never_shows_the_secret() {
        let k = StoredKey { key_id: "key-1".into(), secret: "s3cret".into() };
        assert!(!format!("{k:?}").contains("s3cret"));
    }
}
