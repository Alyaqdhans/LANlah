//! Turns operations into the derived tables.
//!
//! Every rule here must give the same result regardless of the order in which
//! operations arrive. Competing changes are settled by timestamp (last writer
//! wins), and changes to a message that has not arrived yet are replayed from
//! the log once it does.

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Header, Message, Op, SignedOp, Timestamp};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::{Change, Result, StoreError, search};

/// Decodes an operation that was verified before it was stored.
pub(crate) fn decode(signed: &[u8]) -> Result<Op> {
    let signed: SignedOp = postcard::from_bytes(signed).map_err(|_rejected| StoreError::Damaged)?;
    Ok(signed.trust()?)
}

/// Whether an operation from another peer belongs into this database at all.
pub(crate) fn is_admissible(tx: &Transaction<'_>, me: PeerId, op: &Op) -> Result<bool> {
    let header = op.header();
    let known: Option<Option<[u8; 32]>> = tx
        .prepare_cached("SELECT peer FROM conversation WHERE id = ?1")?
        .query_row([header.conversation.as_bytes()], |row| row.get(0))
        .optional()?;
    if let Some(Body::GroupCreated { nonce, .. }) = op.body() {
        let genuine = header.conversation == ConversationId::group(header.author, nonce);
        return Ok(known.is_none() && genuine);
    }
    match known {
        Some(Some(peer)) => Ok(header.author == me || header.author.as_bytes() == &peer),
        Some(None) => {
            let was_member = tx
                .prepare_cached("SELECT 1 FROM member WHERE conversation = ?1 AND peer = ?2")?
                .exists(params![
                    header.conversation.as_bytes(),
                    header.author.as_bytes()
                ])?;
            Ok(was_member)
        }
        None if header.conversation == ConversationId::direct(me, header.author) => {
            create_direct(tx, header.conversation, header.author, header.time)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// Whether the author was a member when they wrote the operation.
pub(crate) fn may_act(tx: &Transaction<'_>, header: &Header) -> Result<bool> {
    let is_direct: bool = tx
        .prepare_cached("SELECT peer IS NOT NULL FROM conversation WHERE id = ?1")?
        .query_row([header.conversation.as_bytes()], |row| row.get(0))
        .optional()?
        .unwrap_or(false);
    if is_direct {
        return Ok(true);
    }
    let membership: Option<(bool, i64)> = tx
        .prepare_cached("SELECT present, time FROM member WHERE conversation = ?1 AND peer = ?2")?
        .query_row(
            params![header.conversation.as_bytes(), header.author.as_bytes()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(membership.is_some_and(|(present, since)| present || header.time.as_raw() as i64 <= since))
}

/// Creates the row of a direct conversation if it does not exist.
pub(crate) fn create_direct(
    tx: &Transaction<'_>,
    id: ConversationId,
    peer: PeerId,
    time: Timestamp,
) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO conversation (id, peer, created) VALUES (?1, ?2, ?3)
         ON CONFLICT (id) DO NOTHING",
    )?
    .execute(params![
        id.as_bytes(),
        peer.as_bytes(),
        time.as_raw() as i64
    ])?;
    Ok(())
}

/// Applies a freshly logged operation to the derived tables.
pub(crate) fn apply(tx: &Transaction<'_>, me: PeerId, op: &Op) -> Result<Change> {
    let header = op.header();
    let mut change = Change {
        conversation: header.conversation,
        entry: None,
        added: false,
        conversation_changed: false,
    };
    let Some(body) = op.body() else {
        return Ok(change);
    };
    let conversation = header.conversation.as_bytes();
    let time = header.time.as_raw() as i64;

    if let Body::GroupCreated {
        name,
        emblem,
        members,
        ..
    } = body
    {
        tx.execute(
            "INSERT INTO conversation (id, owner, name, emblem, look_time, look_by, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?2, ?5)",
            params![conversation, header.author.as_bytes(), name, emblem, time],
        )?;
        for peer in members.iter().chain([&header.author]) {
            set_member(tx, header, *peer, true)?;
        }
    } else if !may_act(tx, header)? {
        return Ok(change);
    }

    match body {
        Body::Posted(message) => {
            add_message(tx, op, message)?;
            tx.prepare_cached("UPDATE conversation SET hidden = 0 WHERE id = ?1")?
                .execute([conversation])?;
            if header.author == me {
                // Writing in a conversation implies having read it.
                tx.prepare_cached(
                    "UPDATE conversation SET read_up_to = MAX(read_up_to, ?2) WHERE id = ?1",
                )?
                .execute(params![conversation, time])?;
            }
            change.entry = Some(op.id());
            change.added = true;
            return Ok(change);
        }
        Body::Edited { .. } | Body::Deleted { .. } | Body::Reacted { .. } | Body::Pinned { .. } => {
            if let Some(target) = body.target()
                && modify(tx, header, target, body)?
            {
                change.entry = Some(target);
            }
            return Ok(change);
        }
        Body::GroupCreated { .. } => {}
        Body::GroupChanged { name, emblem } => {
            tx.prepare_cached(
                "UPDATE conversation SET name = COALESCE(?2, name), emblem = COALESCE(?3, emblem),
                     look_time = ?4, look_by = ?5
                 WHERE id = ?1 AND (look_time, look_by) < (?4, ?5) AND peer IS NULL",
            )?
            .execute(params![
                conversation,
                name,
                emblem,
                time,
                header.author.as_bytes()
            ])?;
        }
        Body::MembersAdded { peers } => {
            for peer in peers {
                set_member(tx, header, *peer, true)?;
            }
        }
        Body::MemberRemoved { peer } => {
            let allowed = *peer == header.author || is_owner(tx, header)?;
            if !allowed {
                return Ok(change);
            }
            set_member(tx, header, *peer, false)?;
        }
        Body::Called { .. } => {
            if add_call(tx, op, body)? {
                change.entry = Some(op.id());
                change.added = true;
            }
            return Ok(change);
        }
        // `Body` is open-ended; anything newer decodes to `None` above.
        _ => return Ok(change),
    }

    add_event(tx, op, body)?;
    change.entry = Some(op.id());
    change.added = true;
    change.conversation_changed = true;
    Ok(change)
}

fn is_owner(tx: &Transaction<'_>, header: &Header) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM conversation WHERE id = ?1 AND owner = ?2")?
        .exists(params![
            header.conversation.as_bytes(),
            header.author.as_bytes()
        ])?)
}

fn set_member(tx: &Transaction<'_>, header: &Header, peer: PeerId, present: bool) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO member (conversation, peer, present, time, changed_by)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (conversation, peer) DO UPDATE
             SET present = excluded.present, time = excluded.time, changed_by = excluded.changed_by
             WHERE (excluded.time, excluded.changed_by) > (time, changed_by)",
    )?
    .execute(params![
        header.conversation.as_bytes(),
        peer.as_bytes(),
        present,
        header.time.as_raw() as i64,
        header.author.as_bytes(),
    ])?;
    Ok(())
}

fn add_event(tx: &Transaction<'_>, op: &Op, body: &Body) -> Result<()> {
    let header = op.header();
    let event = postcard::to_stdvec(body).map_err(|_unrepresentable| StoreError::Damaged)?;
    tx.prepare_cached(
        "INSERT INTO message (id, conversation, author, time, event) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        op.id().as_bytes(),
        header.conversation.as_bytes(),
        header.author.as_bytes(),
        header.time.as_raw() as i64,
        event
    ])?;
    Ok(())
}

/// Notes a call. Groups have none, only voices to join.
fn add_call(tx: &Transaction<'_>, op: &Op, body: &Body) -> Result<bool> {
    let is_direct = tx
        .prepare_cached("UPDATE conversation SET hidden = 0 WHERE id = ?1 AND peer IS NOT NULL")?
        .execute([op.header().conversation.as_bytes()])?
        > 0;
    if is_direct {
        add_event(tx, op, body)?;
    }
    Ok(is_direct)
}

fn add_message(tx: &Transaction<'_>, op: &Op, message: &Message) -> Result<()> {
    let header = op.header();
    let attachments = if message.attachments.is_empty() {
        None
    } else {
        let encoded = postcard::to_stdvec(&message.attachments);
        Some(encoded.map_err(|_unrepresentable| StoreError::Damaged)?)
    };
    tx.prepare_cached(
        "INSERT INTO message (id, conversation, author, time, text, reply_to, attachments)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        op.id().as_bytes(),
        header.conversation.as_bytes(),
        header.author.as_bytes(),
        header.time.as_raw() as i64,
        message.text,
        message.reply_to.map(|id| *id.as_bytes()),
        attachments,
    ])?;
    let row = tx.last_insert_rowid();
    let names = message.attachments.iter().map(|file| file.name.as_str());
    let searchable = std::iter::once(message.text.as_str())
        .chain(names)
        .collect::<Vec<_>>();
    index(tx, row, &searchable.join("\n"))?;

    // Changes to this message may have arrived ahead of it.
    let mut early = tx.prepare_cached("SELECT signed FROM op WHERE target = ?1 ORDER BY time")?;
    let early: Vec<Vec<u8>> = early
        .query_map([op.id().as_bytes()], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for signed in early {
        let op = decode(&signed)?;
        if let Some(body) = op.body()
            && let Some(target) = body.target()
            && may_act(tx, op.header())?
        {
            modify(tx, op.header(), target, body)?;
        }
    }
    Ok(())
}

fn index(tx: &Transaction<'_>, row: i64, text: &str) -> Result<()> {
    tx.prepare_cached("DELETE FROM message_text WHERE rowid = ?1")?
        .execute([row])?;
    if !text.is_empty() {
        tx.prepare_cached("INSERT INTO message_text (rowid, text) VALUES (?1, ?2)")?
            .execute(params![row, search::fold(text)])?;
    }
    Ok(())
}

/// Applies a change to an existing message. Returns `false` when the message is
/// unknown or the change has no effect.
fn modify(tx: &Transaction<'_>, header: &Header, target: OpId, body: &Body) -> Result<bool> {
    let found: Option<(i64, [u8; 32])> = tx
        .prepare_cached(
            "SELECT n, author FROM message
             WHERE id = ?1 AND conversation = ?2 AND event IS NULL AND deleted = 0",
        )?
        .query_row(
            params![target.as_bytes(), header.conversation.as_bytes()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((row, author)) = found else {
        return Ok(false);
    };
    let is_author = header.author.as_bytes() == &author;
    let time = header.time.as_raw() as i64;
    let changed = match body {
        Body::Edited { text, .. } if is_author => {
            let changed = tx
                .prepare_cached(
                    "UPDATE message SET text = ?2, edited = ?3 WHERE n = ?1 AND edited < ?3",
                )?
                .execute(params![row, text, time])?;
            if changed > 0 {
                index(tx, row, text)?;
            }
            changed
        }
        Body::Deleted { .. } if is_author || is_owner(tx, header)? => {
            index(tx, row, "")?;
            tx.prepare_cached("DELETE FROM reaction WHERE message = ?1")?
                .execute([target.as_bytes()])?;
            tx.prepare_cached(
                "UPDATE message SET deleted = 1, text = '', attachments = NULL, reply_to = NULL,
                     pinned = 0
                 WHERE n = ?1",
            )?
            .execute([row])?
        }
        Body::Reacted { emoji, on, .. } => tx
            .prepare_cached(
                "INSERT INTO reaction (message, author, emoji, present, time)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (message, author, emoji) DO UPDATE
                     SET present = excluded.present, time = excluded.time
                     WHERE excluded.time > time",
            )?
            .execute(params![
                target.as_bytes(),
                header.author.as_bytes(),
                emoji,
                on,
                time
            ])?,
        Body::Pinned { on, .. } => tx
            .prepare_cached(
                "UPDATE message SET pinned = ?2, pin_time = ?3, pin_by = ?4
                 WHERE n = ?1 AND (pin_time, pin_by) < (?3, ?4)",
            )?
            .execute(params![row, on, time, header.author.as_bytes()])?,
        _ => 0,
    };
    Ok(changed > 0)
}
