//! A copy of the database for another computer of the user.
//!
//! Whoever has two computers uses one of them at a time. What they have written on the other
//! one comes from those who have got it, and until somebody has said something about that,
//! nobody knows how much it is. See `leap` in log.rs for what follows from that.

use std::path::Path;

use lanlah_wire::clock::Clock;
use lanlah_wire::id::{OpId, PeerId};
use rusqlite::{Connection, OpenFlags};

use crate::groups::Groups;
use crate::keep::Tidying;
use crate::{PATIENCE, Result, SCHEMA_VERSION, Store, StoreError, Wishes, migrate};

/// Whether there is another computer, in the table `upkeep`.
const SHARED: i64 = 1;
const JUST_ARRIVED: i64 = 2;

/// What is in a database that comes from another computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brought {
    /// Private conversations and groups.
    pub conversations: u64,
    /// Messages in all of them.
    pub messages: u64,
}

fn open_to_read(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(PATIENCE)?;
    Ok(db)
}

/// Finds out at the start whether there is another computer. When everything has just come
/// from there, files have to be fetched again.
pub(crate) fn settle(db: &Connection, taken_over: &mut Vec<OpId>) -> Result<bool> {
    let shared: i64 = db.query_row("SELECT is_shared FROM upkeep", [], |row| row.get(0))?;
    if shared == 0 {
        return Ok(false);
    }
    // Others may know more about what the user has written than this computer.
    db.execute("UPDATE conversation SET claimed = -1", [])?;
    if shared == JUST_ARRIVED {
        *taken_over = migrate::with_files(db)?;
        db.execute("UPDATE upkeep SET is_shared = ?1", [SHARED])?;
    }
    Ok(true)
}

/// Writes a copy of any database, while somebody may be using it.
///
/// # Errors
///
/// Fails when it cannot be read, when there is something at `to` already, or when there is no
/// room for it.
pub fn duplicate(from: &Path, to: &Path) -> Result<()> {
    let db = open_to_read(from)?;
    let to = to.to_str().ok_or(StoreError::Damaged)?;
    db.execute("VACUUM INTO ?1", [to])?;
    Ok(())
}

impl Store {
    /// The user takes their identity to another computer. Whatever they write there arrives
    /// here as long as this goes on, but maybe not after the next start.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn share(&mut self) -> Result<()> {
        self.db
            .execute("UPDATE upkeep SET is_shared = ?1", [SHARED])?;
        self.is_shared = true;
        Ok(())
    }

    /// Writes a copy of the database at `from` for another computer, while somebody may be
    /// using it. What is only true here is left out: what this computer thinks of its clock,
    /// and where files are.
    ///
    /// # Errors
    ///
    /// Fails when it cannot be read, when there is something at `to` already, or when there is
    /// no room for it.
    pub fn copy(from: &Path, to: &Path) -> Result<()> {
        duplicate(from, to)?;
        let copy = Connection::open(to)?;
        copy.execute_batch(&format!(
            "BEGIN; DELETE FROM content; DELETE FROM clock;
             UPDATE upkeep SET believed = 0, doubted = NULL, is_shared = {JUST_ARRIVED};
             COMMIT;"
        ))?;
        Ok(())
    }

    /// Opens the database at `path` only to read it, while somebody else may write to it.
    ///
    /// # Errors
    ///
    /// Fails when it is not there, or not one of this version.
    pub fn read_only(path: &Path, me: PeerId) -> Result<Self> {
        let db = open_to_read(path)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version != SCHEMA_VERSION {
            return Err(StoreError::Damaged);
        }
        Ok(Self {
            db,
            me,
            wishes: Wishes::default(),
            clock: Clock::default(),
            groups: Groups::default(),
            tidying: Tidying::default(),
            taken_over: Vec::new(),
            is_shared: false,
        })
    }

    /// Makes sure that a database from another computer is whole, belongs to `me` and can be
    /// used here. Nothing in it changes.
    ///
    /// # Errors
    ///
    /// Fails when it is damaged, somebody else's, or belongs to a newer version.
    pub fn inspect(path: &Path, me: PeerId) -> Result<Brought> {
        let db = open_to_read(path)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(StoreError::TooNew);
        }
        let verdict: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        let is_own = db
            .prepare("SELECT 1 FROM peer WHERE id = ?1")?
            .exists([me.as_bytes()])?;
        if version != SCHEMA_VERSION || verdict != "ok" || !is_own {
            return Err(StoreError::Damaged);
        }
        let count = |sql| -> Result<u64> {
            let count: i64 = db.query_row(sql, [], |row| row.get(0))?;
            Ok(count as u64)
        };
        Ok(Brought {
            conversations: count("SELECT COUNT(*) FROM conversation WHERE hidden = 0")?,
            messages: count("SELECT COUNT(*) FROM op WHERE kind = 1")?,
        })
    }
}
