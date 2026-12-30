//! Whether an operation counts, given what its author was allowed to do.
//!
//! That is decided when it arrives. If something arrives later that changes who was allowed to
//! do what, everything it could be about is judged once more.

use std::collections::BTreeMap;

use lanlah_wire::id::{OpId, PeerId};
use lanlah_wire::op::{Body, Message, Timestamp, Written};
use lanlah_wire::order::{Order, Right, Rights};
use rusqlite::{Connection, OptionalExtension, params};

use crate::charter::Refusal;
use crate::govern::{Deed, Fate, Group, Shift};
use crate::log::{Place, kind};
use crate::{Result, apply};

/// What an operation is to the timeline, if it counts.
pub(crate) fn kind_of(body: Option<&Body>) -> i64 {
    match body {
        None => kind::UNKNOWN,
        Some(Body::Posted(_)) => kind::MESSAGE,
        Some(Body::Called { seconds: None }) => kind::MISSED_CALL,
        Some(Body::Called { seconds: Some(_) }) => kind::CALL,
        Some(Body::Voted { .. }) => kind::VOTE,
        Some(Body::Edited { .. }) => kind::EDIT,
        Some(Body::Moved { .. }) => kind::MOVE,
        Some(Body::Proposed { .. }) => kind::PROPOSAL,
        Some(Body::Suggested { .. }) => kind::MOTION,
        Some(Body::Ordered { orders }) if orders.iter().all(Order::is_passing) => kind::PASSING,
        Some(Body::Ordered { .. }) => kind::ORDER,
        Some(body) if body.is_about_the_group() => kind::EVENT,
        Some(_) => kind::CHANGE,
    }
}

/// Whether the user has to wait before they can write the next message, because their role is not
/// supposed to write that often.
///
/// Everybody makes sure of that on their own computer. Others could not tell for certain,
/// because the message before may have been deleted by the time they hear of this one.
pub(crate) fn too_soon(
    db: &Connection,
    group: &Group,
    place: Place,
    deed: &Deed,
) -> Result<Option<Refusal>> {
    let (pause, _) = group.limits_at(deed.author, deed.place);
    if pause == 0 {
        return Ok(None);
    }
    let last: Option<i64> = db
        .prepare_cached(
            "SELECT COALESCE(date, time) FROM op
             WHERE conversation = ?1 AND author = ?2 AND seq < ?3 AND kind = 1
             ORDER BY seq DESC LIMIT 1",
        )?
        .query_row(
            params![place.conversation, place.author, deed.seq as i64],
            |row| row.get(0),
        )
        .optional()?;
    let last = last.map(|time| Timestamp::from_raw(time as u64));
    let passed = last.map_or(u64::MAX, |last| deed.date.since(last).as_secs());
    let is_early = passed < pause.into();
    Ok(is_early.then(|| Refusal::TooSoon(pause - passed as u32)))
}

/// Whether the files of a message are larger than the role of its author allows.
fn too_large(group: &Group, deed: &Deed, message: &Message) -> Option<Refusal> {
    let (_, size) = group.limits_at(deed.author, deed.place);
    let is_large = |bytes: u64| size > 0 && bytes > u64::from(size) << 20;
    let mut files = message.attachments.iter();
    let is_any = files.any(|file| is_large(file.size));
    is_any.then_some(Refusal::TooLarge(size))
}

/// Why something in a group does not count, if it does not.
fn refusal(
    db: &Connection,
    group: &Group,
    place: Place,
    deed: &Deed,
    id: OpId,
    body: Option<&Body>,
) -> Result<Option<Refusal>> {
    let needs = match body {
        Some(body) if body.is_about_the_group() => {
            return Ok(match group.fate(id) {
                Some(Fate::Done | Fate::Idle) => None,
                Some(Fate::Refused(refusal)) => Some(refusal),
                Some(Fate::Overruled) | None => Some(Refusal::Overruled),
            });
        }
        Some(Body::Posted(message)) => {
            let write = Rights::from(Right::Write);
            let refusal = too_large(group, deed, message);
            if refusal.is_some() {
                return Ok(refusal);
            }
            let mut needs = write;
            if !message.attachments.is_empty() {
                needs = needs.with(Right::SendFiles.into());
            }
            if message.card.is_some() {
                needs = needs.with(Right::Plugins.into());
            }
            needs
        }
        Some(Body::Edited { .. }) => Right::Write.into(),
        // Whoever may only listen can still answer a question on a card.
        Some(Body::Reacted { on: true, .. } | Body::Moved { .. }) => Right::React.into(),
        Some(Body::Pinned { .. }) => return Ok(group.may_use(deed, Right::Pin, None).err()),
        // Nobody rings there, so nobody can miss it. Versions before 1.0.1 have no calls in groups.
        Some(Body::Called { seconds: None }) => return Ok(Some(Refusal::Pointless)),
        Some(Body::Called { seconds: Some(_) }) => Right::Join.into(),
        Some(Body::Deleted { target }) => {
            // If the message has not arrived yet, nobody knows whose it is.
            let author: Option<[u8; 32]> = db
                .prepare_cached(
                    "SELECT peer.id FROM op JOIN peer ON peer.n = op.author
                     WHERE op.id = ?1 AND conversation = ?2",
                )?
                .query_row(params![target.as_bytes(), place.conversation], |row| {
                    row.get(0)
                })
                .optional()?;
            let author = author.map(PeerId::from_bytes);
            if let Some(author) = author.filter(|author| *author != deed.author) {
                return Ok(group.may_use(deed, Right::DeleteOthers, Some(author)).err());
            }
            Rights::NONE
        }
        // It only has to come from a member, also if nobody here knows what it is.
        _ => Rights::NONE,
    };
    Ok(group.may_say(deed, needs).err())
}

/// What an operation is to the timeline, and why it does not count, if it does not.
pub(crate) fn judge(
    db: &Connection,
    group: Option<&Group>,
    place: Place,
    deed: &Deed,
    id: OpId,
    body: Option<&Body>,
) -> Result<(i64, Option<Refusal>)> {
    let refusal = match group {
        Some(group) => refusal(db, group, place, deed, id, body)?,
        // Private conversations have no rules.
        None if body.is_some_and(Body::is_about_the_group) => Some(Refusal::Pointless),
        None => None,
    };
    let is_idle = group.is_some_and(|group| group.fate(id) == Some(Fate::Idle));
    let kind = if is_idle { kind::IDLE } else { kind_of(body) };
    Ok(match refusal {
        Some(_) => (kind + kind::FROM_OUTSIDE, refusal),
        None => (kind, None),
    })
}

/// What came of judging something again.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdicts {
    /// Whether anything is different from before.
    pub(crate) has_changed: bool,
    /// Messages that came with files and count again, or are not deleted any more.
    pub(crate) with_files: Vec<OpId>,
}

/// An operation that is judged again.
struct Case {
    row: i64,
    id: OpId,
    place: Place,
    deed: Deed,
    kind: i64,
    body: Body,
}

fn find(db: &Connection, conversation: i64, shift: &Shift) -> Result<Vec<Case>> {
    type Fields = (i64, [u8; 16], i64, [u8; 32], i64, i64, i64, Vec<u8>);
    let mut found: Vec<Fields> = Vec::new();
    let mut add = |condition: &str, values: &[&dyn rusqlite::ToSql]| -> Result<()> {
        // What should be gone already has nothing to say any more.
        let sql = format!(
            "SELECT op.n, op.id, op.author, peer.id, seq, time, kind, tail
             FROM op JOIN peer ON peer.n = op.author
             WHERE conversation = ?1 AND kind <> -3 AND {condition}"
        );
        let mut statement = db.prepare_cached(&sql)?;
        for fields in statement.query_map(values, |row| row.try_into())? {
            found.push(fields?);
        }
        Ok(())
    };
    if let Some(from) = shift.from {
        add("time >= ?2", &[&conversation, &(from.as_raw() as i64)])?;
    }
    for suspect in &shift.suspects {
        add(
            "peer.id = ?2 AND seq > ?3 AND time > ?4 AND time < ?5",
            &[
                &conversation,
                &suspect.peer.as_bytes(),
                &(suspect.after as i64),
                &(suspect.since.as_raw() as i64),
                &shift.from.map_or(i64::MAX, |from| from.as_raw() as i64),
            ],
        )?;
    }
    // Somebody can be among them for two reasons.
    found.sort_unstable_by_key(|(row, .., time, _, _)| (*time, *row));
    found.dedup_by_key(|(row, ..)| *row);
    let cases = found
        .into_iter()
        .filter_map(|(row, id, author, peer, seq, time, kind, tail)| {
            // Nor has what has been deleted.
            let Written { body, date, .. } = Written::read(&tail)?;
            let place = Timestamp::from_raw(time as u64);
            Some(Case {
                row,
                id: OpId::from_bytes(id),
                place: Place {
                    conversation,
                    author,
                },
                deed: Deed {
                    author: PeerId::from_bytes(peer),
                    seq: seq as u64,
                    place,
                    date: date.unwrap_or(place).min(place),
                },
                kind,
                body,
            })
        });
    Ok(cases.collect())
}

/// Judges everything again that something new could be about.
pub(crate) fn judge_again(
    db: &Connection,
    group: &Group,
    conversation: i64,
    shift: &Shift,
) -> Result<Verdicts> {
    let mut verdicts = Verdicts::default();
    // Messages that something has happened to, and whether that is more than that somebody has
    // deleted them.
    let mut touched: BTreeMap<OpId, bool> = BTreeMap::new();
    for case in find(db, conversation, shift)? {
        let (kind, _) = judge(
            db,
            Some(group),
            case.place,
            &case.deed,
            case.id,
            Some(&case.body),
        )?;
        let is_different = kind != case.kind;
        if is_different {
            db.prepare_cached("UPDATE op SET kind = ?2 WHERE n = ?1")?
                .execute([case.row, kind])?;
            verdicts.has_changed = true;
        }
        match &case.body {
            Body::Posted(message) if is_different && kind == kind::MESSAGE => {
                touched.insert(case.id, true);
                if !message.attachments.is_empty() {
                    verdicts.with_files.push(case.id);
                }
            }
            // Even if this is as before, whoever has deleted something may not have been allowed
            // to do that with a message by somebody else.
            Body::Deleted { target } => {
                touched.entry(*target).or_default();
            }
            body if is_different && !body.is_about_the_group() => {
                touched.extend(body.target().map(|target| (target, true)));
            }
            _ => {}
        }
    }
    for (message, is_changed) in touched {
        apply::redo(db, group, conversation, message, is_changed, &mut verdicts)?;
    }
    Ok(verdicts)
}
