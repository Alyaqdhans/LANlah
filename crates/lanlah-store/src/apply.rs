//! Turns operations into the derived tables.
//!
//! Every rule here must give the same result regardless of the order in which
//! operations arrive. Competing changes are settled by timestamp (last writer
//! wins), and changes to a message that has not arrived yet are replayed from
//! the log once it does.

use std::collections::BTreeMap;
use std::sync::Arc;

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Message, Op, Timestamp};
use lanlah_wire::order::Right;
use rusqlite::{Connection, OptionalExtension, params};

use crate::charter::Refusal;
use crate::dates::{self, Date};
use crate::govern::{Deed, Group, Shift};
use crate::judge::Verdicts;
use crate::log::{self, Hole, Place, Stored, kind, peer_row};
use crate::{Change, Result, Scope, StoreError, files, groups, judge, keep, search};

/// What a newer version has sent, and nobody here could read yet. There is an index for this.
pub(crate) const UNREAD: &str = "kind IN (-2, -102)";

/// Whether an operation from another peer belongs into this database at all.
pub(crate) fn is_admissible(db: &Connection, scope: &Scope<'_>, op: &Op) -> Result<bool> {
    let (me, header) = (scope.me, op.header());
    let known: Option<(i64, Option<i64>)> = db
        .prepare_cached("SELECT n, peer FROM conversation WHERE id = ?1")?
        .query_row([header.conversation.as_bytes()], |row| row.try_into())
        .optional()?;
    if let Some(Body::GroupCreated { nonce, .. }) = op.body() {
        let genuine = header.conversation == ConversationId::group(header.author, nonce);
        return Ok(known.is_none() && genuine);
    }
    match known {
        Some((_, Some(peer))) => {
            Ok(header.author == me || log::known_peer(db, header.author)? == Some(peer))
        }
        Some((conversation, None)) => {
            let Some(author) = log::known_peer(db, header.author)? else {
                return Ok(false);
            };
            let was_member = db
                .prepare_cached("SELECT 1 FROM member WHERE conversation = ?1 AND peer = ?2")?
                .exists([conversation, author])?;
            Ok(was_member)
        }
        None if header.conversation == ConversationId::direct(me, header.author) => {
            let created = op.date().min(scope.now);
            create_direct(db, header.conversation, header.author, created)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Creates the row of a direct conversation if it does not exist.
pub(crate) fn create_direct(
    db: &Connection,
    id: ConversationId,
    peer: PeerId,
    time: Timestamp,
) -> Result<()> {
    let peer = peer_row(db, peer)?;
    // Whoever has another computer may have written to them there.
    db.prepare_cached(
        "INSERT INTO conversation (id, peer, created, claimed)
         SELECT ?1, ?2, ?3, CASE WHEN is_shared THEN -1 END FROM upkeep WHERE true
         ON CONFLICT (id) DO NOTHING",
    )?
    .execute(params![id.as_bytes(), peer, time.as_raw() as i64])?;
    Ok(())
}

/// What matters of an operation to find out whether its author could do that.
fn deed(op: &Op) -> Deed {
    let header = op.header();
    Deed {
        author: header.author,
        seq: header.seq,
        place: header.time,
        date: op.date(),
    }
}

/// Finds out where an operation belongs. The one that starts a group makes that place.
fn place_of(db: &Connection, op: &Op, date: Date) -> Result<Place> {
    let header = op.header();
    let author = peer_row(db, header.author)?;
    let time = header.time.as_raw() as i64;
    if let Some(Body::GroupCreated { name, emblem, .. }) = op.body() {
        db.execute(
            "INSERT INTO conversation (id, owner, name, emblem, look_time, look_by, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                header.conversation.as_bytes(),
                author,
                name,
                emblem,
                time,
                header.author.as_bytes(),
                date.time.as_raw() as i64,
            ],
        )?;
    }
    let conversation =
        log::conversation_row(db, header.conversation)?.ok_or(StoreError::NotMember)?;
    Ok(Place {
        conversation,
        author,
    })
}

/// Writes an operation down and applies it to the derived tables.
pub(crate) fn apply(db: &Connection, scope: &Scope<'_>, op: &Op) -> Result<Change> {
    let date = dates::find(db, scope, op)?;
    let place = place_of(db, op, date)?;
    let conversation = place.conversation;
    let before = scope.groups.get(db, conversation)?;
    let shift = match groups::act(op).filter(|_| before.is_some()) {
        Some(act) => Some(scope.groups.push(db, conversation, act)?),
        None => None,
    };
    let group = scope.groups.get(db, conversation)?;
    let group = group.as_deref();
    let (kind, mut refusal) = judge::judge(db, group, place, &deed(op), op.id(), op.body())?;
    if scope.is_own {
        if let (Some(group), Some(Body::Posted(_))) = (group, op.body()) {
            refusal = refusal.or(judge::too_soon(db, group, place, &deed(op))?);
        }
        if let Some(refusal) = refusal {
            return Err(match refusal {
                Refusal::Outside => StoreError::NotMember,
                _ => StoreError::NotAllowed(refusal),
            });
        }
    }
    let row = log::write(db, scope, place, op, kind, date)?;
    db.prepare_cached(
        "UPDATE conversation SET latest = MAX(latest, ?2), active = MAX(active, ?3) WHERE n = ?1",
    )?
    .execute(params![
        conversation,
        op.header().time.as_raw() as i64,
        date.time.as_raw() as i64,
    ])?;
    let says_when = op.date() < op.header().time && !date.is_guess;
    let has_new_dates = says_when && dates::narrow(db, conversation, op)?;
    let mut change = enact(db, scope.me, group, place, op, row, kind)?;
    change.has_new_dates = has_new_dates;
    if let (Some(shift), Some(group)) = (shift, group) {
        groups::note(db, conversation, group)?;
        let verdicts = judge::judge_again(db, group, conversation, &shift)?;
        change.has_shifted = verdicts.has_changed;
        change.revived = verdicts.with_files;
        // A vote can decide something about the people in the group.
        let before = before.as_deref().and_then(Group::charter);
        let is_same = |now: &Arc<_>| before.is_some_and(|before| Arc::ptr_eq(before, now));
        change.conversation_changed |= !group.charter().is_some_and(is_same);
    }
    Ok(change)
}

/// Applies operations that nobody here could read before, because they came from a newer
/// version than the one that was running then.
pub(crate) fn reconsider(db: &Connection, scope: &Scope<'_>) -> Result<()> {
    type Unread = (i64, Place, Stored);
    let unread: Vec<Unread> = db
        .prepare(&format!(
            "SELECT {}, op.n, op.conversation, op.author, conversation.id
             FROM op JOIN peer ON peer.n = op.author
             JOIN conversation ON conversation.n = op.conversation
             WHERE {UNREAD} ORDER BY op.time, op.id",
            Stored::COLUMNS
        ))?
        .query_map([], |row| {
            let stored = Stored::read(ConversationId::from_bytes(row.get(9)?), row)?;
            let place = Place {
                conversation: row.get(7)?,
                author: row.get(8)?,
            };
            Ok((row.get(6)?, place, stored))
        })?
        .collect::<Result<_, _>>()?;
    let mut read = Vec::new();
    for (row, place, stored) in unread {
        let Some(signed) = stored.signed()? else {
            continue;
        };
        let op = signed.trust()?;
        let Some(body) = op.body() else {
            continue;
        };
        let target = body.target().map(|id| *id.as_bytes());
        let date = (op.date() < op.header().time).then(|| op.date().as_raw() as i64);
        // From here on, groups know about it.
        db.execute(
            "UPDATE op SET kind = ?2, target = ?3, date = ?4 WHERE n = ?1",
            params![row, judge::kind_of(Some(body)), target, date],
        )?;
        read.push((row, place, op));
    }
    scope.groups.forget();
    let mut since: BTreeMap<i64, Timestamp> = BTreeMap::new();
    for (row, place, op) in read {
        let group = scope.groups.get(db, place.conversation)?;
        let group = group.as_deref();
        let (kind, _) = judge::judge(db, group, place, &deed(&op), op.id(), op.body())?;
        db.execute("UPDATE op SET kind = ?2 WHERE n = ?1", [row, kind])?;
        enact(db, scope.me, group, place, &op, row, kind)?;
        if op.body().is_some_and(Body::is_about_the_group) {
            since.entry(place.conversation).or_insert(op.header().time);
        }
    }
    // They say who could do what, and everything after them was judged without that.
    for (conversation, since) in since {
        if let Some(group) = scope.groups.get(db, conversation)? {
            groups::note(db, conversation, &group)?;
            judge::judge_again(db, &group, conversation, &Shift::from(since))?;
        }
    }
    Ok(())
}

/// Applies an operation that was written down to the derived tables.
fn enact(
    db: &Connection,
    me: PeerId,
    group: Option<&Group>,
    place: Place,
    op: &Op,
    row: i64,
    kind: i64,
) -> Result<Change> {
    let header = op.header();
    let conversation = place.conversation;
    let time = header.time.as_raw() as i64;
    let mut change = Change {
        conversation: header.conversation,
        entry: None,
        added: false,
        conversation_changed: false,
        has_files: false,
        has_new_dates: false,
        has_shifted: false,
        revived: Vec::new(),
    };
    let Some(body) = op.body() else {
        return Ok(change);
    };
    if let Body::Posted(message) = body {
        // Even if nobody gets to see it for now, they may be let in again.
        let text = searchable(message, &message.text);
        if !text.is_empty() {
            index(db, row, &text)?;
        }
        files::attach(db, row, message)?;
    }
    if kind::is_from_outside(kind) || kind == kind::IDLE {
        return Ok(change);
    }

    let is_proposal = matches!(body, Body::Proposed { .. } | Body::Suggested { .. });
    if is_proposal || matches!(body, Body::Posted(_) | Body::Called { .. }) {
        db.prepare_cached("UPDATE conversation SET hidden = 0 WHERE n = ?1")?
            .execute([conversation])?;
    }
    if header.author == me && (is_proposal || matches!(body, Body::Posted(_))) {
        // Writing in a conversation implies having read it.
        db.prepare_cached("UPDATE conversation SET read_up_to = MAX(read_up_to, ?2) WHERE n = ?1")?
            .execute(params![conversation, time])?;
    }
    match body {
        Body::Posted(message) => {
            replay(db, group, conversation, op.id())?;
            change.has_files = !message.attachments.is_empty();
        }
        Body::Edited { .. } | Body::Deleted { .. } | Body::Reacted { .. } | Body::Pinned { .. } => {
            let Some(target) = body.target() else {
                return Ok(change);
            };
            let is_deletion = matches!(body, Body::Deleted { .. });
            if modify(db, group, place, &deed(op), row, target, body)? {
                change.entry = Some(target);
                change.has_files = is_deletion;
            } else if is_deletion {
                forget_versions(db, group, conversation, target)?;
            }
            return Ok(change);
        }
        Body::Voted { target, .. } => {
            change.entry = Some(*target);
            return Ok(change);
        }
        Body::Moved { target, .. } => {
            let is_there = has_card(db, conversation, *target)?;
            change.entry = is_there.then_some(*target);
            return Ok(change);
        }
        Body::GroupCreated { .. }
        | Body::GroupChanged { .. }
        | Body::MembersAdded { .. }
        | Body::MemberRemoved { .. }
        | Body::Proposed { .. }
        | Body::Suggested { .. } => change.conversation_changed = true,
        Body::Ordered { .. } => {
            change.conversation_changed = true;
            if kind == kind::PASSING {
                // Nobody has to read about it.
                return Ok(change);
            }
        }
        Body::Called { .. } => {}
        // `Body` is open-ended; anything newer decodes to `None` above.
        _ => return Ok(change),
    }
    change.entry = Some(op.id());
    change.added = true;
    Ok(change)
}

/// Everything a message can be found by.
fn searchable(message: &Message, text: &str) -> String {
    let names = message.attachments.iter().map(|file| file.name.as_str());
    let all: Vec<&str> = std::iter::once(text).chain(names).collect();
    all.join("\n")
}

/// Puts a text into the index for searching.
fn index(db: &Connection, row: i64, text: &str) -> Result<()> {
    db.prepare_cached("INSERT INTO message_text (rowid, text) VALUES (?1, ?2)")?
        .execute(params![row, search::fold(text)])?;
    Ok(())
}

/// Takes a text out of the index.
pub(crate) fn unindex(db: &Connection, row: i64) -> Result<()> {
    db.prepare_cached("DELETE FROM message_text WHERE rowid = ?1")?
        .execute([row])?;
    db.prepare_cached("UPDATE upkeep SET remains = 1 WHERE remains <> 1")?
        .execute([])?;
    Ok(())
}

/// Applies changes to a message that have arrived ahead of it.
///
/// The plus sign keeps the database from looking for them among everything that belongs to
/// the conversation.
fn replay(db: &Connection, group: Option<&Group>, conversation: i64, target: OpId) -> Result<()> {
    for (row, author, op) in changes(db, conversation, target)? {
        let place = Place {
            conversation,
            author,
        };
        if let Some(body) = op.body() {
            modify(db, group, place, &deed(&op), row, target, body)?;
        }
    }
    Ok(())
}

/// Everything that changes a message and counts, oldest first: the row of each operation, and
/// that of its author.
fn changes(db: &Connection, conversation: i64, target: OpId) -> Result<Vec<(i64, i64, Op)>> {
    type Early = (i64, i64, Stored);
    let id: [u8; 16] = db
        .prepare_cached("SELECT id FROM conversation WHERE n = ?1")?
        .query_row([conversation], |row| row.get(0))?;
    let found: Vec<Early> = db
        .prepare_cached(&format!(
            "SELECT {}, op.n, op.author FROM op JOIN peer ON peer.n = op.author
             WHERE target = ?1 AND +conversation = ?2 AND kind IN (0, -4) ORDER BY time",
            Stored::COLUMNS
        ))?
        .query_map(params![target.as_bytes(), conversation], |row| {
            let stored = Stored::read(ConversationId::from_bytes(id), row)?;
            Ok((row.get(6)?, row.get(7)?, stored))
        })?
        .collect::<Result<_, _>>()?;
    let mut changes = Vec::with_capacity(found.len());
    for (row, author, stored) in found {
        // What has been deleted does not say anything any more.
        if let Some(signed) = stored.signed()? {
            changes.push((row, author, signed.trust()?));
        }
    }
    Ok(changes)
}

/// Whether somebody could delete what `author` has written.
pub(crate) fn may_delete(group: Option<&Group>, deed: &Deed, author: PeerId) -> bool {
    deed.author == author
        || group.is_some_and(|group| {
            let verdict = group.may_use(deed, Right::DeleteOthers, Some(author));
            verdict.is_ok()
        })
}

/// Works out once more what has happened to a message, because it turned out that somebody could
/// not do what they have done, or could after all. `is_changed` says that this was more than
/// deleting it. Adds whatever comes of that to the `verdicts`.
pub(crate) fn redo(
    db: &Connection,
    group: &Group,
    conversation: i64,
    message: OpId,
    is_changed: bool,
    verdicts: &mut Verdicts,
) -> Result<()> {
    let group = Some(group);
    let found: Option<(i64, [u8; 32], i64, bool, bool)> = db
        .prepare_cached(
            "SELECT op.n, peer.id, kind, signature = x'', COALESCE(deleted, 0)
             FROM op JOIN peer ON peer.n = op.author LEFT JOIN state ON state.message = op.n
             WHERE op.id = ?1 AND conversation = ?2",
        )?
        .query_row(params![message.as_bytes(), conversation], |row| {
            row.try_into()
        })
        .optional()?;
    let Some((row, author, kind, is_empty, was_deleted)) = found else {
        let deletions = deletions(db, conversation, message)?;
        let is_lost = |author| !deletions.iter().any(|deed| may_delete(group, deed, author));
        verdicts.has_changed |= bring_back(db, conversation, message, is_lost)?;
        return forget_versions(db, group, conversation, message);
    };
    if kind != kind::MESSAGE {
        return Ok(());
    }
    let author = PeerId::from_bytes(author);
    let deletions = deletions(db, conversation, message)?;
    let is_deleted = deletions.iter().any(|deed| may_delete(group, deed, author));
    if is_deleted == was_deleted && (is_deleted || !is_changed) {
        // If it has not counted for a while, its content is still here.
        return if is_deleted {
            forget_content(db, message)
        } else {
            Ok(())
        };
    }
    verdicts.has_changed = true;
    // The newest message of somebody is still here itself, but what others have done with its card
    // can be gone all the same.
    bring_back(db, conversation, message, |_| true)?;
    if is_empty {
        return Ok(());
    }
    unindex(db, row)?;
    for sql in [
        "DELETE FROM state WHERE message = ?1",
        "DELETE FROM reaction WHERE message = ?1",
    ] {
        db.prepare_cached(sql)?.execute([row])?;
    }
    let posted = posted(db, row)?.unwrap_or_default();
    let text = searchable(&posted, &posted.text);
    if !text.is_empty() {
        index(db, row, &text)?;
    }
    if was_deleted {
        files::attach(db, row, &posted)?;
        if !posted.attachments.is_empty() && !verdicts.with_files.contains(&message) {
            verdicts.with_files.push(message);
        }
    }
    replay(db, group, conversation, message)
}

/// Whoever has deleted a message was not allowed to do that, and its content is gone here, or that
/// of something about it. Others have heard of it in another order, so they still have it, and will
/// be asked for it. `is_lost` says whose operations that is about. Returns whether there are any.
fn bring_back(
    db: &Connection,
    conversation: i64,
    message: OpId,
    is_lost: impl Fn(PeerId) -> bool,
) -> Result<bool> {
    type Fields = (i64, i64, [u8; 32], i64, [u8; 16], i64);
    let mut gone: Vec<Fields> = db
        .prepare_cached(
            "SELECT op.n, author, peer.id, seq, op.id, time
             FROM op JOIN peer ON peer.n = op.author
             WHERE op.id IN (SELECT ?2 UNION ALL SELECT id FROM op WHERE target = ?2)
               AND conversation = ?1 AND signature = x''",
        )?
        .query_map(params![conversation, message.as_bytes()], |row| {
            row.try_into()
        })?
        .collect::<Result<_, _>>()?;
    gone.retain(|(_, _, peer, ..)| is_lost(PeerId::from_bytes(*peer)));
    let has_lost = !gone.is_empty();
    for (row, author, _, seq, id, time) in gone {
        keep::drop(db, row)?;
        let place = Place {
            conversation,
            author,
        };
        let hole = Hole {
            first: seq,
            last: seq,
            id: OpId::from_bytes(id),
            time,
            is_own: false,
        };
        log::dig(db, place, hole)?;
    }
    Ok(has_lost)
}

/// Makes sure that there is a place for what has happened to a message.
fn touch(db: &Connection, message: i64) -> Result<()> {
    db.prepare_cached("INSERT OR IGNORE INTO state (message) VALUES (?1)")?
        .execute([message])?;
    Ok(())
}

/// Applies a change to an existing message. `change` is the row of the operation that
/// changes it. Returns `false` when the message is unknown or the change has no effect.
fn modify(
    db: &Connection,
    group: Option<&Group>,
    place: Place,
    deed: &Deed,
    change: i64,
    target: OpId,
    body: &Body,
) -> Result<bool> {
    let found: Option<(i64, [u8; 32])> = db
        .prepare_cached(
            "SELECT op.n, peer.id FROM op JOIN peer ON peer.n = op.author
             LEFT JOIN state ON state.message = op.n
             WHERE op.id = ?1 AND op.conversation = ?2 AND op.kind = 1
               AND COALESCE(state.deleted, 0) = 0",
        )?
        .query_row(params![target.as_bytes(), place.conversation], |row| {
            row.try_into()
        })
        .optional()?;
    let Some((message, author)) = found else {
        return Ok(false);
    };
    let author = PeerId::from_bytes(author);
    let is_author = deed.author == author;
    let time = deed.place.as_raw() as i64;
    let changed = match body {
        Body::Edited { text, .. } if is_author => {
            touch(db, message)?;
            let changed = db
                .prepare_cached(
                    "UPDATE state SET edit = ?2, edited = ?3 WHERE message = ?1 AND edited < ?3",
                )?
                .execute([message, change, time])?;
            if changed > 0 {
                let posted = posted(db, message)?.unwrap_or_default();
                unindex(db, message)?;
                index(db, message, &searchable(&posted, text))?;
            }
            changed
        }
        Body::Deleted { .. } if may_delete(group, deed, author) => {
            touch(db, message)?;
            unindex(db, message)?;
            db.prepare_cached("DELETE FROM reaction WHERE message = ?1")?
                .execute([message])?;
            files::detach(db, message)?;
            db.prepare_cached(
                "UPDATE state SET deleted = 1, edit = NULL, edited = 0, pinned = 0
                 WHERE message = ?1",
            )?
            .execute([message])?;
            forget_content(db, target)?;
            1
        }
        Body::Reacted { emoji, on, .. } => db
            .prepare_cached(
                "INSERT INTO reaction (message, author, emoji, present, time)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (message, author, emoji) DO UPDATE
                     SET present = excluded.present, time = excluded.time
                     WHERE excluded.time > time",
            )?
            .execute(params![message, place.author, emoji, on, time])?,
        Body::Pinned { on, .. } => {
            touch(db, message)?;
            db.prepare_cached(
                "UPDATE state SET pinned = ?2, pin_time = ?3, pin_by = ?4
                 WHERE message = ?1 AND (pin_time, pin_by) < (?3, ?4)",
            )?
            .execute(params![message, on, time, deed.author.as_bytes()])?
        }
        _ => 0,
    };
    Ok(changed > 0)
}

/// Whether there is a message with a card that anybody could do something with.
fn has_card(db: &Connection, conversation: i64, message: OpId) -> Result<bool> {
    let found: Option<i64> = db
        .prepare_cached(
            "SELECT op.n FROM op LEFT JOIN state ON state.message = op.n
             WHERE op.id = ?1 AND op.conversation = ?2 AND op.kind = 1
               AND COALESCE(state.deleted, 0) = 0",
        )?
        .query_row(params![message.as_bytes(), conversation], |row| row.get(0))
        .optional()?;
    let Some(row) = found else {
        return Ok(false);
    };
    Ok(posted(db, row)?.is_some_and(|message| message.card.is_some()))
}

/// What somebody has written in the first place, unless it is gone.
pub(crate) fn posted(db: &Connection, message: i64) -> Result<Option<Message>> {
    let tail: Option<Vec<u8>> = db
        .prepare_cached("SELECT tail FROM op WHERE n = ?1")?
        .query_row([message], |row| row.get(0))
        .optional()?;
    Ok(match tail.as_deref().map(Body::read) {
        Some(Some(Body::Posted(message))) => Some(message),
        _ => None,
    })
}

/// Removes the content of a message that has been deleted, and of everything it said before.
/// Only the newest operation of everybody keeps it until the next one, because nothing else
/// proves yet that it has existed. The log may not know yet that it is the newest, so what counts
/// is whether there is one behind it.
pub(crate) fn forget_content(db: &Connection, message: OpId) -> Result<()> {
    db.prepare_cached(
        "UPDATE op SET tail = x'', signature = x''
         WHERE id IN (SELECT ?1 UNION ALL
                      SELECT id FROM op WHERE target = ?1 AND kind IN (-4, -9))
           AND EXISTS (SELECT 1 FROM log WHERE log.conversation = op.conversation
                       AND log.author = op.author AND log.seq > op.seq)",
    )?
    .execute([message.as_bytes()])?;
    // From now on, the message stands for them.
    db.prepare_cached(
        "DELETE FROM state WHERE message IN (SELECT n FROM op WHERE target = ?1 AND kind = -4)",
    )?
    .execute([message.as_bytes()])?;
    Ok(())
}

/// Whether a message that was here has been deleted. Nothing if it never was. That is only about
/// those that count: the others may do so one day, and somebody has to judge that.
fn deletion(db: &Connection, conversation: i64, message: OpId) -> Result<Option<bool>> {
    let is_deleted = db
        .prepare_cached(
            "SELECT kind = 1 AND COALESCE(deleted, 0)
             FROM op LEFT JOIN state ON state.message = op.n
             WHERE op.id = ?1 AND conversation = ?2",
        )?
        .query_row(params![message.as_bytes(), conversation], |row| row.get(0))
        .optional()?;
    Ok(is_deleted)
}

/// Whether a message was here and has been deleted.
pub(crate) fn is_deleted(db: &Connection, conversation: i64, message: OpId) -> Result<bool> {
    Ok(deletion(db, conversation, message)? == Some(true))
}

/// Everything that counts and says that a message is deleted, whoever could do that.
fn deletions(db: &Connection, conversation: i64, message: OpId) -> Result<Vec<Deed>> {
    let changes = changes(db, conversation, message)?;
    let deletions = changes
        .iter()
        .filter(|(_, _, op)| matches!(op.body(), Some(Body::Deleted { .. })));
    Ok(deletions.map(|(_, _, op)| deed(op)).collect())
}

/// Removes everything that a message said before, if it has been deleted. The message itself
/// may never have come here, because nobody had it any more. Then only the deletion and what
/// was changed about it at the same time are known.
pub(crate) fn forget_versions(
    db: &Connection,
    group: Option<&Group>,
    conversation: i64,
    message: OpId,
) -> Result<()> {
    match deletion(db, conversation, message)? {
        Some(true) => return forget_content(db, message),
        Some(false) => return Ok(()),
        None => {}
    }
    // Only its author can have changed it. If somebody says that it is deleted who could not do
    // that, nothing happens.
    let deletions = deletions(db, conversation, message)?;
    if deletions.is_empty() {
        return Ok(());
    }
    let versions: Vec<(i64, [u8; 32])> = db
        .prepare_cached(
            "SELECT op.n, peer.id FROM op JOIN peer ON peer.n = op.author
             WHERE target = ?1 AND +conversation = ?2 AND kind = -4 AND signature <> x''
               AND EXISTS (SELECT 1 FROM log WHERE log.conversation = op.conversation
                           AND log.author = op.author AND log.seq > op.seq)",
        )?
        .query_map(params![message.as_bytes(), conversation], |row| {
            row.try_into()
        })?
        .collect::<Result<_, _>>()?;
    for (row, author) in versions {
        let author = PeerId::from_bytes(author);
        if !deletions.iter().any(|deed| may_delete(group, deed, author)) {
            continue;
        }
        db.prepare_cached("INSERT OR REPLACE INTO state (message, deleted) VALUES (?1, 1)")?
            .execute([row])?;
        db.prepare_cached("UPDATE op SET tail = x'', signature = x'' WHERE n = ?1")?
            .execute([row])?;
    }
    Ok(())
}
