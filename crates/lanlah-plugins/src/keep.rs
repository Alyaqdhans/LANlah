//! Room of its own for a plugin, for whatever it wants to know the next time as well.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

/// The most that a plugin can keep, in bytes.
const ROOM: i64 = 10 << 20;
/// Longest key, in bytes.
const KEY: usize = 200;

/// Something could not be kept.
#[derive(Debug, thiserror::Error)]
pub(crate) enum KeepError {
    #[error("a key has between 1 and 200 bytes")]
    Key,
    #[error("there is no room left, a plugin has 10 MiB")]
    Full,
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
}

/// What a plugin keeps.
#[derive(Debug)]
pub(crate) struct Keep(Connection);

impl Keep {
    pub(crate) fn open(path: &Path) -> Result<Self, KeepError> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS keep (
                 key TEXT NOT NULL PRIMARY KEY, value BLOB NOT NULL
             ) STRICT, WITHOUT ROWID;",
        )?;
        Ok(Self(db))
    }

    pub(crate) fn get(&self, key: &str) -> Result<Option<Vec<u8>>, KeepError> {
        let value = self
            .0
            .prepare_cached("SELECT value FROM keep WHERE key = ?1")?
            .query_row([key], |row| row.get(0))
            .optional()?;
        Ok(value)
    }

    pub(crate) fn set(&self, key: &str, value: &[u8]) -> Result<(), KeepError> {
        if !(1..=KEY).contains(&key.len()) {
            return Err(KeepError::Key);
        }
        let others: i64 = self
            .0
            .prepare_cached(
                "SELECT COALESCE(SUM(length(CAST(key AS BLOB)) + length(value)), 0)
                 FROM keep WHERE key <> ?1",
            )?
            .query_row([key], |row| row.get(0))?;
        if others + (key.len() + value.len()) as i64 > ROOM {
            return Err(KeepError::Full);
        }
        self.0
            .prepare_cached("INSERT OR REPLACE INTO keep (key, value) VALUES (?1, ?2)")?
            .execute(params![key, value])?;
        Ok(())
    }

    pub(crate) fn remove(&self, key: &str) -> Result<(), KeepError> {
        self.0
            .prepare_cached("DELETE FROM keep WHERE key = ?1")?
            .execute([key])?;
        Ok(())
    }

    pub(crate) fn keys(&self, prefix: &str) -> Result<Vec<String>, KeepError> {
        // Without `LIKE`, because a prefix can contain what means something there.
        let mut statement = self.0.prepare_cached(
            "SELECT key FROM keep WHERE substr(key, 1, length(?1)) = ?1 ORDER BY key",
        )?;
        let keys = statement
            .query_map([prefix], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("keep.db");
        let keep = Keep::open(&path).unwrap();
        keep.set("score/a", b"1").unwrap();
        keep.set("score/ب", b"2").unwrap();
        keep.set("sc%", b"3").unwrap();
        keep.set("score/a", b"10").unwrap();
        drop(keep);
        let keep = Keep::open(&path).unwrap();
        assert_eq!(keep.get("score/a").unwrap().as_deref(), Some(&b"10"[..]));
        assert_eq!(keep.get("nothing").unwrap(), None);
        assert_eq!(keep.keys("score/").unwrap(), ["score/a", "score/ب"]);
        assert_eq!(keep.keys("sc%").unwrap(), ["sc%"]);
        assert_eq!(keep.keys("").unwrap().len(), 3);
        keep.remove("score/a").unwrap();
        assert_eq!(keep.get("score/a").unwrap(), None);
    }

    #[test]
    fn nobody_fills_the_disk() {
        let folder = tempfile::tempdir().unwrap();
        let keep = Keep::open(&folder.path().join("keep.db")).unwrap();
        let large = vec![7; 6 << 20];
        keep.set("a", &large).unwrap();
        assert!(matches!(keep.set("b", &large), Err(KeepError::Full)));
        // It can take the place of what is there already.
        keep.set("a", &large).unwrap();
        assert!(matches!(keep.set("", b"x"), Err(KeepError::Key)));
        assert!(matches!(
            keep.set(&"k".repeat(300), b"x"),
            Err(KeepError::Key)
        ));
    }
}
