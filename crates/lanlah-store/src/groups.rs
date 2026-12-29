//! What groups have decided, as it is in the database.
//!
//! Finding out what holds in a group means going through everything that was ever decided there.
//! So it happens once, and what comes later is added to it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Op, Timestamp, Written};
use rusqlite::{Connection, OptionalExtension, params};

use crate::charter::Charter;
use crate::govern::{Act, Fate, Group, Shift};
use crate::log::{conversation_row, known_peer, peer_row};
use crate::{Result, Store};

/// Everything that is about who is in a group and what holds there, whether or not it counts.
/// There is an index for exactly this condition, see `add_indexes` in migrate.rs.
pub(crate) const GOVERNING: &str =
    "kind IN (2, 5, -1, -5, -6, -7, -8, -98, -95, -101, -105, -106, -107)";

/// All groups that were needed so far. Private conversations are noted as nothing.
#[derive(Debug, Default)]
pub(crate) struct Groups(RefCell<HashMap<i64, Option<Arc<Group>>>>);

impl Groups {
    /// A group, or nothing if it is a private conversation.
    pub(crate) fn get(&self, db: &Connection, conversation: i64) -> Result<Option<Arc<Group>>> {
        if let Some(known) = self.0.borrow().get(&conversation) {
            return Ok(known.clone());
        }
        let is_direct: bool = db
            .prepare_cached("SELECT peer IS NOT NULL FROM conversation WHERE n = ?1")?
            .query_row([conversation], |row| row.get(0))
            .optional()?
            .unwrap_or(false);
        let group = if is_direct {
            None
        } else {
            Some(Arc::new(Group::new(read(db, conversation)?)))
        };
        self.0.borrow_mut().insert(conversation, group.clone());
        Ok(group)
    }

    /// Something else has been decided in a group, which is about to be written down.
    pub(crate) fn push(&self, db: &Connection, conversation: i64, act: Act) -> Result<Shift> {
        self.get(db, conversation)?;
        let mut groups = self.0.borrow_mut();
        let Some(Some(group)) = groups.get_mut(&conversation) else {
            return Ok(Shift::default());
        };
        Ok(Arc::make_mut(group).push(act))
    }

    /// Forgets what holds, for instance because something else was written down in the end.
    pub(crate) fn forget(&self) {
        self.0.borrow_mut().clear();
    }
}

/// What matters of an operation about a group.
pub(crate) fn act(op: &Op) -> Option<Act> {
    let header = op.header();
    let body = op.body().filter(|body| body.is_about_the_group())?;
    Some(Act {
        id: op.id(),
        author: header.author,
        seq: header.seq,
        place: header.time,
        date: op.date(),
        known: op.known().cloned(),
        body: body.clone(),
    })
}

/// Reads everything that was ever decided in a group.
fn read(db: &Connection, conversation: i64) -> Result<Vec<Act>> {
    type Fields = ([u8; 16], [u8; 32], i64, i64, Vec<u8>);
    let all: Vec<Fields> = db
        .prepare_cached(&format!(
            "SELECT op.id, peer.id, seq, time, tail FROM op JOIN peer ON peer.n = op.author
             WHERE conversation = ?1 AND {GOVERNING}"
        ))?
        .query_map([conversation], |row| row.try_into())?
        .collect::<rusqlite::Result<_>>()?;
    let acts = all.into_iter().filter_map(|(id, author, seq, time, tail)| {
        let Written { body, date, known } = Written::read(&tail)?;
        let place = Timestamp::from_raw(time as u64);
        Some(Act {
            id: OpId::from_bytes(id),
            author: PeerId::from_bytes(author),
            seq: seq as u64,
            place,
            date: date.unwrap_or(place).min(place),
            known,
            body,
        })
    });
    Ok(acts.collect())
}

/// Writes down who is in a group and how it looks. Everything that only has to know that asks
/// the database.
pub(crate) fn note(db: &Connection, conversation: i64, group: &Group) -> Result<()> {
    for (peer, presence) in group.presences() {
        let peer = peer_row(db, peer)?;
        db.prepare_cached(
            "INSERT INTO member (conversation, peer, present, time, changed_by)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (conversation, peer) DO UPDATE
                 SET present = excluded.present, time = excluded.time,
                     changed_by = excluded.changed_by
                 WHERE present <> excluded.present OR time <> excluded.time
                     OR changed_by <> excluded.changed_by",
        )?
        .execute(params![
            conversation,
            peer,
            presence.is_present,
            presence.time.as_raw() as i64,
            presence.by.as_bytes(),
        ])?;
    }
    let (Some(charter), Some((time, by))) = (group.charter(), group.look()) else {
        return Ok(());
    };
    db.prepare_cached(
        "UPDATE conversation SET name = ?2, emblem = ?3, look_time = ?4, look_by = ?5
         WHERE n = ?1 AND (name <> ?2 OR emblem <> ?3 OR look_time <> ?4 OR look_by <> ?5)",
    )?
    .execute(params![
        conversation,
        charter.name,
        charter.emblem,
        time.as_raw() as i64,
        by.as_bytes(),
    ])?;
    Ok(())
}

/// Something that was decided in a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decree {
    /// Its identifier.
    pub id: OpId,
    /// Who has decided it, or has voted on it.
    pub author: PeerId,
    /// Its number among everything that its author has done in this conversation.
    pub seq: u64,
    /// Where it stands in the conversation.
    pub place: Timestamp,
    /// When.
    pub time: Timestamp,
    /// What it does.
    pub body: Body,
    /// Whether that counts.
    pub effect: Effect,
}

/// Whether something that was decided counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// It does.
    Counts,
    /// Its author was not allowed to do that.
    NotAllowed,
    /// Somebody has taken the power for it away from its author, and did not know about it.
    Overruled,
}

impl Decree {
    fn new(act: &Act, group: &Group) -> Self {
        Self {
            id: act.id,
            author: act.author,
            seq: act.seq,
            place: act.place,
            time: act.date,
            body: act.body.clone(),
            effect: match group.fate(act.id) {
                Some(Fate::Done | Fate::Idle) => Effect::Counts,
                Some(Fate::Overruled) => Effect::Overruled,
                Some(Fate::Refused(_)) | None => Effect::NotAllowed,
            },
        }
    }
}

impl Store {
    /// Forgets what was found out about groups, because somebody else writes into the same
    /// database.
    pub fn forget_groups(&self) {
        self.groups.forget();
    }

    /// A group, or nothing if it is a private conversation or does not exist.
    pub(crate) fn group(&self, conversation: ConversationId) -> Result<Option<Arc<Group>>> {
        match conversation_row(&self.db, conversation)? {
            Some(row) => self.groups.get(&self.db, row),
            None => Ok(None),
        }
    }

    /// All groups, whether or not the user is still a member.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn groups(&self) -> Result<Vec<ConversationId>> {
        let groups = self
            .db
            .prepare_cached("SELECT id FROM conversation WHERE peer IS NULL")?
            .query_map([], |row| row.get(0).map(ConversationId::from_bytes))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(groups)
    }

    /// Who may do what in a group at the moment. Private conversations have nothing like that.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn charter(&self, conversation: ConversationId) -> Result<Option<Arc<Charter>>> {
        let group = self.group(conversation)?;
        Ok(group.and_then(|group| group.charter().cloned()))
    }

    /// Everything that was ever decided about the people in a group, newest first. What people
    /// have voted on stands among the [proposals](Self::proposals).
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn decrees(&self, conversation: ConversationId) -> Result<Vec<Decree>> {
        let Some(group) = self.group(conversation)? else {
            return Ok(Vec::new());
        };
        let is_vote = |body: &Body| {
            matches!(
                body,
                Body::Voted { .. } | Body::Proposed { .. } | Body::Suggested { .. }
            )
        };
        let is_wanted = |act: &&Act| !is_vote(&act.body) && group.fate(act.id) != Some(Fate::Idle);
        let decided = group.acts().iter().rev().filter(is_wanted);
        Ok(decided.map(|act| Decree::new(act, &group)).collect())
    }

    /// What does not count because the user took a power away from somebody, and had not heard
    /// of it yet. They can say that it holds after all.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn overruled(&self, conversation: ConversationId) -> Result<Vec<Decree>> {
        let Some(group) = self.group(conversation)? else {
            return Ok(Vec::new());
        };
        let overruled = group.overruled_by(self.me);
        Ok(overruled.map(|act| Decree::new(act, &group)).collect())
    }

    /// When an owner of a group has written something there for the last time.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn owners_heard(&self, conversation: ConversationId) -> Result<Option<Timestamp>> {
        let owners = self.charter(conversation)?;
        let owners = owners.map_or_default(|charter| charter.owners());
        let row = conversation_row(&self.db, conversation)?;
        let mut latest: Option<i64> = None;
        for owner in owners {
            let last = self
                .db
                .prepare_cached(
                    "SELECT COALESCE(date, time) FROM op
                     WHERE conversation = ?1 AND author = ?2 ORDER BY seq DESC LIMIT 1",
                )?
                .query_row(params![row, known_peer(&self.db, owner)?], |row| row.get(0))
                .optional()?;
            latest = latest.max(last);
        }
        Ok(latest.map(|latest| Timestamp::from_raw(latest as u64)))
    }
}
