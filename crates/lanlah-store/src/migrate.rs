//! Brings the database of an older version up to date.

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Op, SignedOp, Timestamp};
use rusqlite::{Connection, params};

use crate::groups::{GOVERNING, Groups};
use crate::log::{self, kind};
use crate::{
    Inserted, Keep, Result, SCHEMA_VERSION, Scope, StoreError, Wishes, apply, files, insert, keep,
};

/// A private conversation: its identifier, the other person, and since when it exists.
type Direct = ([u8; 16], [u8; 32], i64);
/// What only this user knows of a conversation: its identifier, how far they have read,
/// whether it is muted or hidden, and what they have cleared.
type Own = ([u8; 16], i64, bool, bool, i64);

/// What versions after 0.5.0 also want to know: tables and columns.
const NEW: [(&str, &str, &str); 10] = [
    // 0.6.0
    ("op", "arrived", "INTEGER"),
    ("op", "via", "INTEGER"),
    ("conversation", "claimed", "INTEGER"),
    ("upkeep", "is_shared", "INTEGER NOT NULL DEFAULT 0"),
    // 0.7.0
    ("content", "picked", "BLOB"),
    ("content", "picked_size", "INTEGER"),
    ("content", "is_settled", "INTEGER NOT NULL DEFAULT 0"),
    // 1.0.0
    ("peer", "nameplate", "BLOB"),
    // 1.1.0
    ("upkeep", TRAILERS, "INTEGER NOT NULL DEFAULT 1"),
    ("peer", "tint", "INTEGER"),
];
/// Whether the trailers of films are known.
const TRAILERS: &str = "has_trailers";

/// Adds what later versions also want to know. Earlier ones do not look at it, so they can
/// still use the database.
pub(crate) fn add_columns(db: &mut Connection) -> Result<()> {
    let tx = db.transaction()?;
    let mut is_older = false;
    for (table, column, kind) in NEW {
        let is_there = tx
            .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2")?
            .exists([table, column])?;
        if !is_there {
            tx.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"))?;
            is_older = true;
            if column == TRAILERS {
                find_trailers(&tx)?;
            }
        }
    }
    if is_older {
        forget_leftovers(&tx)?;
    }
    // 0.8.0. Versions before that keep them up to date without knowing what they are for.
    let is_there = tx
        .prepare("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = 'op_governing'")?
        .exists([])?;
    if !is_there {
        tx.execute_batch(&format!(
            "CREATE INDEX op_governing ON op (conversation, time) WHERE {GOVERNING};
             CREATE INDEX op_unread ON op (conversation) WHERE {};",
            apply::UNREAD
        ))?;
    }
    // 1.1.0. Files that were here and had to make room for others, so that messages can say so.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS dropped (hash BLOB NOT NULL PRIMARY KEY)
         STRICT, WITHOUT ROWID;",
    )?;
    tx.commit()?;
    Ok(())
}

/// A scope for what happens before anything else.
fn scope(me: PeerId, groups: &Groups) -> Scope<'_> {
    Scope {
        me,
        groups,
        is_own: false,
        // Nothing is too old here. What is gets forgotten later, as always.
        wishes: Wishes {
            keep: Some(Keep::Forever),
            ..Wishes::default()
        },
        now: Timestamp::now(),
        is_sure: false,
        via: None,
    }
}

/// Reads what an older version could not read yet, because it came from people with a newer one.
pub(crate) fn read_more(db: &mut Connection, me: PeerId) -> Result<()> {
    let is_any = db
        .prepare(&format!("SELECT 1 FROM op WHERE {}", apply::UNREAD))?
        .exists([])?;
    if is_any {
        let tx = db.transaction()?;
        apply::reconsider(&tx, &scope(me, &Groups::default()))?;
        tx.commit()?;
    }
    Ok(())
}

/// Version 1.0.0 let users open a conversation with themselves. It goes away, unless they have
/// written something in it that is still there.
pub(crate) fn forget_monologue(db: &mut Connection, me: PeerId) -> Result<()> {
    let Some(row) = log::conversation_row(db, ConversationId::direct(me, me))? else {
        return Ok(());
    };
    let has_messages = db
        .prepare(
            "SELECT 1 FROM op LEFT JOIN state ON state.message = op.n
             WHERE conversation = ?1 AND kind = ?2 AND NOT COALESCE(deleted, 0)",
        )?
        .exists([row, kind::MESSAGE])?;
    if has_messages {
        return Ok(());
    }
    let tx = db.transaction()?;
    let all: Vec<i64> = tx
        .prepare("SELECT n FROM op WHERE conversation = ?1")?
        .query_map([row], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for one in all {
        keep::drop(&tx, one)?;
    }
    for table in ["log", "gone", "expected", "flaw"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE conversation = ?1"),
            [row],
        )?;
    }
    tx.execute("DELETE FROM conversation WHERE n = ?1", [row])?;
    tx.commit()?;
    Ok(())
}

/// Versions before 1.1.0 took films for files, and did not know that something else comes with them.
fn find_trailers(db: &Connection) -> Result<()> {
    let mut messages = db.prepare(
        "SELECT op.n, tail FROM op JOIN attachment ON attachment.message = op.n
         WHERE kind = 1 AND position = 0",
    )?;
    let mut rows = messages.query([])?;
    while let Some(row) = rows.next()? {
        let tail: Vec<u8> = row.get(1)?;
        if let Some(Body::Posted(message)) = Body::read(&tail)
            && message.attachments.iter().any(|file| file.film.is_some())
        {
            files::attach(db, row.get(0)?, &message)?;
        }
    }
    Ok(())
}

/// Versions before 0.7.0 could keep something that a message had said although it was
/// deleted, see [`apply::forget_versions`].
fn forget_leftovers(db: &Connection) -> Result<()> {
    let changed: Vec<(i64, [u8; 16])> = db
        .prepare(
            "SELECT DISTINCT conversation, target FROM op
             WHERE target IS NOT NULL AND kind = ?1 AND signature <> x''",
        )?
        .query_map([kind::EDIT], |row| row.try_into())?
        .collect::<Result<_, _>>()?;
    let groups = Groups::default();
    for (conversation, message) in changed {
        let group = groups.get(db, conversation)?;
        apply::forget_versions(
            db,
            group.as_deref(),
            conversation,
            OpId::from_bytes(message),
        )?;
    }
    Ok(())
}

/// Messages that came with files. None of those can be here yet.
pub(crate) fn with_files(db: &Connection) -> Result<Vec<OpId>> {
    Ok(db
        .prepare(
            "SELECT DISTINCT op.id FROM attachment JOIN op ON op.n = message WHERE kind = 1
             ORDER BY op.time",
        )?
        .query_map([], |row| row.get(0).map(OpId::from_bytes))?
        .collect::<Result<_, _>>()?)
}

/// Version 2 knew nothing about files. Messages that had some may be there already, and are
/// returned.
pub(crate) fn from_2(db: &mut Connection, me: PeerId) -> Result<Vec<OpId>> {
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("schema3.sql"))?;
    {
        let mut messages = tx.prepare("SELECT n, tail FROM op WHERE kind IN (1, -99)")?;
        let mut rows = messages.query([])?;
        while let Some(row) = rows.next()? {
            let tail: Vec<u8> = row.get(1)?;
            if let Some(Body::Posted(message)) = Body::read(&tail) {
                files::attach(&tx, row.get(0)?, &message)?;
            }
        }
    }
    apply::reconsider(&tx, &scope(me, &Groups::default()))?;
    let messages = with_files(&tx)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    Ok(messages)
}

/// Version 1 kept every operation twice and referred to everything by its full identifier.
/// Nothing of it is changed in place: all operations go through the front door again. Returns
/// messages that came with files.
pub(crate) fn from_1(db: &mut Connection, me: PeerId) -> Result<Vec<OpId>> {
    let tx = db.transaction()?;
    tx.execute_batch(
        "DROP INDEX op_by_time; DROP INDEX op_by_target; DROP INDEX message_by_time;
         ALTER TABLE op RENAME TO old_op;
         ALTER TABLE conversation RENAME TO old_conversation;
         ALTER TABLE peer RENAME TO old_peer;
         DROP TABLE member; DROP TABLE message; DROP TABLE reaction; DROP TABLE message_text;",
    )?;
    tx.execute_batch(include_str!("schema.sql"))?;
    tx.execute_batch(
        "INSERT INTO peer (id, profile, preferences, last_seen, address)
         SELECT id, profile, preferences, last_seen, address FROM old_peer;",
    )?;

    // Private conversations can exist before anybody has said anything.
    let direct: Vec<Direct> = tx
        .prepare("SELECT id, peer, created FROM old_conversation WHERE peer IS NOT NULL")?
        .query_map([], |row| row.try_into())?
        .collect::<Result<_, _>>()?;
    for (id, peer, created) in direct {
        let created = Timestamp::from_raw(created as u64);
        let id = ConversationId::from_bytes(id);
        apply::create_direct(&tx, id, PeerId::from_bytes(peer), created)?;
    }

    let groups = Groups::default();
    let scope = scope(me, &groups);
    let mut lost = 0;
    {
        let mut ops = tx.prepare("SELECT signed FROM old_op ORDER BY time, author, seq")?;
        let mut rows = ops.query([])?;
        while let Some(row) = rows.next()? {
            let signed: Vec<u8> = row.get(0)?;
            let op: Result<Op> = postcard::from_bytes::<SignedOp>(&signed)
                .map_err(|_rejected| StoreError::Damaged)
                .and_then(|signed| Ok(signed.trust()?));
            let outcome = match op {
                Ok(op) => insert(&tx, &scope, &op, None)?,
                Err(_damaged) => Inserted::Refused,
            };
            lost += usize::from(!matches!(outcome, Inserted::Applied(_)));
        }
    }
    if lost > 0 {
        // Others still have them, and will hand them over.
        tracing::warn!(lost, "some messages could not be taken over");
    }

    let own: Vec<Own> = tx
        .prepare("SELECT id, read_up_to, muted, hidden, cleared FROM old_conversation")?
        .query_map([], |row| row.try_into())?
        .collect::<Result<_, _>>()?;
    for (id, read_up_to, muted, hidden, cleared) in own {
        tx.execute(
            "UPDATE conversation SET read_up_to = ?2, muted = ?3, hidden = ?4, cleared = ?5
             WHERE id = ?1",
            params![id, read_up_to, muted, hidden, cleared],
        )?;
    }
    let messages = with_files(&tx)?;
    tx.execute_batch("DROP TABLE old_op; DROP TABLE old_conversation; DROP TABLE old_peer;")?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    tx.commit()?;
    // From now on, the file can become smaller. That takes a complete copy once, for which
    // there may be no room. Everything else is done, so it works without that as well.
    db.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    if let Err(error) = db.execute_batch("VACUUM") {
        tracing::warn!(%error, "the database stays as large as it is");
    }
    Ok(messages)
}
