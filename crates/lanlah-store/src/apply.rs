//! Turns operations into the derived tables.
//!
//! Every rule here must give the same result regardless of the order in which
//! operations arrive. Competing changes are settled by timestamp (last writer
//! wins), and changes to a message that has not arrived yet are replayed from
//! the log once it does.

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Header, Message, Op, Timestamp};
use rusqlite::{Connection, OptionalExtension, params};

use crate::dates::{self, Date};
use crate::log::{self, Place, Stored, kind, peer_row};
use crate::{Change, Result, Scope, StoreError, files, search};

/// Whether an operation from another peer belongs into this database at all.
pub(crate) fn is_admissible(db: &Connection, scope: &Scope, op: &Op) -> Result<bool> {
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

/// Whether the author was a member when they wrote the operation.
pub(crate) fn may_act(db: &Connection, place: Place, time: Timestamp) -> Result<bool> {
    let is_direct: bool = db
        .prepare_cached("SELECT peer IS NOT NULL FROM conversation WHERE n = ?1")?
        .query_row([place.conversation], |row| row.get(0))
        .optional()?
        .unwrap_or(false);
    if is_direct {
        return Ok(true);
    }
    let membership: Option<(bool, i64)> = db
        .prepare_cached("SELECT present, time FROM member WHERE conversation = ?1 AND peer = ?2")?
        .query_row([place.conversation, place.author], |row| row.try_into())
        .optional()?;
    Ok(membership.is_some_and(|(present, since)| present || time.as_raw() as i64 <= since))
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

/// What an operation is to the timeline.
const fn kind_of(body: Option<&Body>) -> i64 {
    match body {
        None => kind::UNKNOWN,
        Some(Body::Posted(_)) => kind::MESSAGE,
        Some(Body::Called { seconds: None }) => kind::MISSED_CALL,
        Some(Body::Called { seconds: Some(_) }) => kind::CALL,
        Some(Body::Voted { .. }) => kind::VOTE,
        Some(Body::Edited { .. }) => kind::EDIT,
        Some(Body::Proposed { .. }) => kind::PROPOSAL,
        Some(body) if body.is_about_the_group() => kind::EVENT,
        Some(_) => kind::CHANGE,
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
    let place = Place {
        conversation,
        author,
    };
    if let Some(Body::GroupCreated { members, .. }) = op.body() {
        for peer in members.iter().chain([&header.author]) {
            set_member(db, place, header, *peer, true)?;
        }
    }
    Ok(place)
}

/// What an operation is to the timeline, given what its author was allowed to do.
fn judge(db: &Connection, place: Place, op: &Op) -> Result<i64> {
    let header = op.header();
    let is_direct: bool = db
        .prepare_cached("SELECT peer IS NOT NULL FROM conversation WHERE n = ?1")?
        .query_row([place.conversation], |row| row.get(0))?;
    let kind = kind_of(op.body());
    // Groups have no calls, only voices to join, and private conversations no rules.
    let is_out_of_place = match op.body() {
        Some(Body::Called { .. }) => !is_direct,
        Some(body) => is_direct && body.is_about_the_group(),
        None => false,
    };
    let is_void = match op.body() {
        Some(Body::MemberRemoved { peer }) => *peer != header.author && !is_owner(db, place)?,
        _ => false,
    };
    if is_out_of_place || is_void || !may_act(db, place, header.time)? {
        return Ok(kind + kind::FROM_OUTSIDE);
    }
    Ok(kind)
}

/// Writes an operation down and applies it to the derived tables.
pub(crate) fn apply(db: &Connection, scope: &Scope, op: &Op) -> Result<Change> {
    let date = dates::find(db, scope, op)?;
    let place = place_of(db, op, date)?;
    let kind = judge(db, place, op)?;
    let row = log::write(db, scope, place, op, kind, date)?;
    db.prepare_cached(
        "UPDATE conversation SET latest = MAX(latest, ?2), active = MAX(active, ?3) WHERE n = ?1",
    )?
    .execute(params![
        place.conversation,
        op.header().time.as_raw() as i64,
        date.time.as_raw() as i64,
    ])?;
    let says_when = op.date() < op.header().time && !date.is_guess;
    let has_new_dates = says_when && dates::narrow(db, place.conversation, op)?;
    let change = enact(db, scope.me, place, op, row, kind)?;
    Ok(Change {
        has_new_dates,
        ..change
    })
}

/// Applies operations that nobody here could read before, because they came from a newer
/// version than the one that was running then.
pub(crate) fn reconsider(db: &Connection, me: PeerId) -> Result<()> {
    type Unread = (i64, Place, Stored);
    let unread: Vec<Unread> = db
        .prepare(&format!(
            "SELECT {}, op.n, op.conversation, op.author, conversation.id
             FROM op JOIN peer ON peer.n = op.author
             JOIN conversation ON conversation.n = op.conversation
             WHERE kind IN (?1, ?1 + ?2) ORDER BY op.time, op.id",
            Stored::COLUMNS
        ))?
        .query_map([kind::UNKNOWN, kind::FROM_OUTSIDE], |row| {
            let stored = Stored::read(ConversationId::from_bytes(row.get(9)?), row)?;
            let place = Place {
                conversation: row.get(7)?,
                author: row.get(8)?,
            };
            Ok((row.get(6)?, place, stored))
        })?
        .collect::<Result<_, _>>()?;
    for (row, place, stored) in unread {
        let Some(signed) = stored.signed()? else {
            continue;
        };
        let op = signed.trust()?;
        let Some(body) = op.body() else {
            continue;
        };
        let kind = judge(db, place, &op)?;
        let target = body.target().map(|id| *id.as_bytes());
        let date = (op.date() < op.header().time).then(|| op.date().as_raw() as i64);
        db.execute(
            "UPDATE op SET kind = ?2, target = ?3, date = ?4 WHERE n = ?1",
            params![row, kind, target, date],
        )?;
        enact(db, me, place, &op, row, kind)?;
    }
    Ok(())
}

/// Applies an operation that was written down to the derived tables.
fn enact(
    db: &Connection,
    me: PeerId,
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
    if kind::is_from_outside(kind) {
        return Ok(change);
    }

    if matches!(
        body,
        Body::Posted(_) | Body::Called { .. } | Body::Proposed { .. }
    ) {
        db.prepare_cached("UPDATE conversation SET hidden = 0 WHERE n = ?1")?
            .execute([conversation])?;
    }
    if header.author == me && matches!(body, Body::Posted(_) | Body::Proposed { .. }) {
        // Writing in a conversation implies having read it.
        db.prepare_cached("UPDATE conversation SET read_up_to = MAX(read_up_to, ?2) WHERE n = ?1")?
            .execute(params![conversation, time])?;
    }
    match body {
        Body::Posted(message) => {
            replay(db, conversation, op.id())?;
            change.has_files = !message.attachments.is_empty();
        }
        Body::Edited { .. } | Body::Deleted { .. } | Body::Reacted { .. } | Body::Pinned { .. } => {
            let Some(target) = body.target() else {
                return Ok(change);
            };
            let is_deletion = matches!(body, Body::Deleted { .. });
            if modify(db, place, header, row, target, body)? {
                change.entry = Some(target);
                change.has_files = is_deletion;
            } else if is_deletion {
                forget_versions(db, conversation, target)?;
            }
            return Ok(change);
        }
        Body::Voted { target, .. } => {
            change.entry = Some(*target);
            return Ok(change);
        }
        Body::GroupCreated { .. } | Body::Proposed { .. } => change.conversation_changed = true,
        Body::GroupChanged { name, emblem } => {
            db.prepare_cached(
                "UPDATE conversation SET name = COALESCE(?2, name), emblem = COALESCE(?3, emblem),
                     look_time = ?4, look_by = ?5
                 WHERE n = ?1 AND (look_time, look_by) < (?4, ?5)",
            )?
            .execute(params![
                conversation,
                name,
                emblem,
                time,
                header.author.as_bytes()
            ])?;
            change.conversation_changed = true;
        }
        Body::MembersAdded { peers } => {
            for peer in peers {
                set_member(db, place, header, *peer, true)?;
            }
            change.conversation_changed = true;
        }
        Body::MemberRemoved { peer } => {
            set_member(db, place, header, *peer, false)?;
            change.conversation_changed = true;
        }
        Body::Called { .. } => {}
        // `Body` is open-ended; anything newer decodes to `None` above.
        _ => return Ok(change),
    }
    change.entry = Some(op.id());
    change.added = true;
    Ok(change)
}

fn is_owner(db: &Connection, place: Place) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT 1 FROM conversation WHERE n = ?1 AND owner = ?2")?
        .exists([place.conversation, place.author])?)
}

fn set_member(
    db: &Connection,
    place: Place,
    header: &Header,
    peer: PeerId,
    present: bool,
) -> Result<()> {
    let peer = peer_row(db, peer)?;
    let time = header.time.as_raw() as i64;
    let changed = db
        .prepare_cached(
            "INSERT INTO member (conversation, peer, present, time, changed_by)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (conversation, peer) DO UPDATE
                 SET present = excluded.present, time = excluded.time,
                     changed_by = excluded.changed_by
                 WHERE (excluded.time, excluded.changed_by) > (time, changed_by)",
        )?
        .execute(params![
            place.conversation,
            peer,
            present,
            time,
            header.author.as_bytes(),
        ])?;
    if changed == 0 {
        return Ok(());
    }
    // What they have written in the meantime may have arrived ahead of this.
    let outside = kind::MESSAGE + kind::FROM_OUTSIDE;
    let (from, to, after) = if present {
        (outside, kind::MESSAGE, 0)
    } else {
        (kind::MESSAGE, outside, time)
    };
    db.prepare_cached(
        "UPDATE op SET kind = ?4
         WHERE conversation = ?1 AND author = ?2 AND kind = ?3 AND time > ?5",
    )?
    .execute([place.conversation, peer, from, to, after])?;
    Ok(())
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
fn replay(db: &Connection, conversation: i64, target: OpId) -> Result<()> {
    type Early = (i64, i64, Stored);
    let id: [u8; 16] = db
        .prepare_cached("SELECT id FROM conversation WHERE n = ?1")?
        .query_row([conversation], |row| row.get(0))?;
    let early: Vec<Early> = db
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
    for (row, author, stored) in early {
        let Some(signed) = stored.signed()? else {
            continue;
        };
        let op = signed.trust()?;
        let place = Place {
            conversation,
            author,
        };
        if let Some(body) = op.body() {
            modify(db, place, op.header(), row, target, body)?;
        }
    }
    Ok(())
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
    place: Place,
    header: &Header,
    change: i64,
    target: OpId,
    body: &Body,
) -> Result<bool> {
    let found: Option<(i64, i64)> = db
        .prepare_cached(
            "SELECT op.n, op.author FROM op LEFT JOIN state ON state.message = op.n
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
    let is_author = place.author == author;
    let time = header.time.as_raw() as i64;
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
        Body::Deleted { .. } if is_author || is_owner(db, place)? => {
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
            .execute(params![message, on, time, header.author.as_bytes()])?
        }
        _ => 0,
    };
    Ok(changed > 0)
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
/// proves yet that it has existed.
pub(crate) fn forget_content(db: &Connection, message: OpId) -> Result<()> {
    db.prepare_cached(
        "UPDATE op SET tail = x'', signature = x''
         WHERE id IN (SELECT ?1 UNION ALL SELECT id FROM op WHERE target = ?1 AND kind = -4)
           AND NOT EXISTS (SELECT 1 FROM log WHERE log.id = op.id
                           AND log.conversation = op.conversation AND log.author = op.author)",
    )?
    .execute([message.as_bytes()])?;
    // From now on, the message stands for them.
    db.prepare_cached(
        "DELETE FROM state WHERE message IN (SELECT n FROM op WHERE target = ?1 AND kind = -4)",
    )?
    .execute([message.as_bytes()])?;
    Ok(())
}

/// Removes everything that a message said before, if it has been deleted. The message itself
/// may never have come here, because nobody had it any more. Then only the deletion and what
/// was changed about it at the same time are known.
pub(crate) fn forget_versions(db: &Connection, conversation: i64, message: OpId) -> Result<()> {
    let is_deleted: Option<bool> = db
        .prepare_cached(
            "SELECT COALESCE(deleted, 0) FROM op LEFT JOIN state ON state.message = op.n
             WHERE op.id = ?1 AND conversation = ?2",
        )?
        .query_row(params![message.as_bytes(), conversation], |row| row.get(0))
        .optional()?;
    match is_deleted {
        Some(true) => return forget_content(db, message),
        Some(false) => return Ok(()),
        None => {}
    }
    let changes: Vec<(i64, Vec<u8>)> = db
        .prepare_cached(
            "SELECT author, tail FROM op WHERE target = ?1 AND +conversation = ?2 AND kind = 0",
        )?
        .query_map(params![message.as_bytes(), conversation], |row| {
            row.try_into()
        })?
        .collect::<Result<_, _>>()?;
    for (author, tail) in changes {
        if !matches!(Body::read(&tail), Some(Body::Deleted { .. })) {
            continue;
        }
        // Only its author can have changed it, and only they and the owner of the group can have
        // deleted it. If somebody else says so, nothing happens.
        let place = Place {
            conversation,
            author,
        };
        let may_be_by = if is_owner(db, place)? {
            None
        } else {
            Some(author)
        };
        let versions = "target = ?1 AND +conversation = ?2 AND kind = -4 AND signature <> x''
            AND (?3 IS NULL OR author = ?3)
            AND NOT EXISTS (SELECT 1 FROM log WHERE log.id = op.id
                            AND log.conversation = op.conversation AND log.author = op.author)";
        let which = params![message.as_bytes(), conversation, may_be_by];
        db.prepare_cached(&format!(
            "INSERT OR REPLACE INTO state (message, deleted) SELECT n, 1 FROM op WHERE {versions}"
        ))?
        .execute(which)?;
        db.prepare_cached(&format!(
            "UPDATE op SET tail = x'', signature = x'' WHERE {versions}"
        ))?
        .execute(which)?;
    }
    Ok(())
}
