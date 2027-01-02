//! What is kept, for how long, and how much room it takes.

use std::collections::BTreeMap;
use std::time::Duration;

use lanlah_wire::id::{ConversationId, OpId};
use lanlah_wire::op::{Rule, Timestamp};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};

use crate::groups::Groups;
use crate::log::{self, Hole, Place, kind};
use crate::{Outcome, Result, Store, StoreError, apply, files};

/// For how long messages are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Keep {
    /// For so many days.
    Days(u32),
    /// Until somebody deletes them.
    Forever,
}

impl Keep {
    /// What happens if nobody decides anything.
    pub const USUAL: Self = Self::Days(365);

    /// The oldest time that is kept.
    #[must_use]
    pub fn horizon(self, now: Timestamp) -> Timestamp {
        match self {
            Self::Days(days) => {
                let days = Duration::from_hours(24) * days;
                Timestamp::from_millis(now.as_millis().saturating_sub(days.as_millis() as u64))
            }
            Self::Forever => Timestamp::default(),
        }
    }

    /// As it is in the database.
    pub(crate) fn code(self) -> i64 {
        match self {
            Self::Days(days) => i64::from(days.max(1)),
            Self::Forever => 0,
        }
    }

    pub(crate) fn from_code(code: i64) -> Self {
        match u32::try_from(code) {
            Ok(days) if days > 0 => Self::Days(days),
            _ => Self::Forever,
        }
    }

    /// What a group has agreed on.
    pub(crate) fn from_rule(rule: Rule) -> Option<Self> {
        match rule {
            Rule::Keep(Some(days)) => Some(Self::Days(days)),
            Rule::Keep(None) => Some(Self::Forever),
            _ => None,
        }
    }
}

/// So many messages of every conversation stay, however old they are. Otherwise nothing would be
/// left of one in which nobody has written for a long time.
pub const LAST: usize = 200;

/// What the user wants for all conversations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wishes {
    /// For how long messages are kept. Without a choice, every group decides that for itself.
    pub keep: Option<Keep>,
    /// Whether the [last](LAST) ones stay. A group can still decide that they do not.
    pub keep_last: bool,
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            keep: None,
            keep_last: true,
        }
    }
}

/// What is too old to stay in a conversation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Limit {
    /// Whatever was written before this time,
    date: Timestamp,
    /// as long as it stands before this place. The last messages begin there.
    place: Timestamp,
}

impl Limit {
    /// The last messages go as well.
    pub(crate) fn by_age(date: Timestamp) -> Self {
        Self {
            date,
            // The database cannot count any further.
            place: Timestamp::from_raw(i64::MAX as u64),
        }
    }

    /// Whether something is too old.
    pub(crate) fn is_over(self, date: Timestamp, place: Timestamp) -> bool {
        date < self.date && place < self.place
    }

    /// Both of them, as the database knows them.
    pub(crate) const fn raw(self) -> (i64, i64) {
        (self.date.as_raw() as i64, self.place.as_raw() as i64)
    }
}

/// How far tidying up has come.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Tidying {
    /// Nothing is being done.
    #[default]
    Nothing,
    /// What was deleted leaves the index for searching.
    Index,
    /// Room that is not needed any more goes back to the disk.
    File,
}

/// What [`Store::prune`] has done.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pruned {
    /// Conversations that have lost something.
    pub conversations: Vec<ConversationId>,
    /// How many operations are gone.
    pub count: usize,
    /// Whether there may be more.
    pub is_unfinished: bool,
}

/// How much room a conversation takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// The conversation.
    pub conversation: ConversationId,
    /// How many messages there are.
    pub messages: u64,
    /// About how many bytes everything that was written takes.
    pub bytes: u64,
    /// How many bytes the files take that are on this computer. One that was also sent
    /// somewhere else counts in both places.
    pub files: u64,
    /// When the oldest message was written.
    pub since: Option<Timestamp>,
    /// For how long messages are kept.
    pub keep: Keep,
    /// Whether the members can vote on something at the moment.
    pub has_vote: bool,
}

/// A conversation, how many operations and messages it has, how many bytes are in them, and
/// when the first message was written.
type Counted = (i64, i64, i64, i64, Option<i64>);

/// Pages of the database that are tidied up at once.
const PAGES: i64 = 250;
/// If the clock has gone on for longer than this since anybody has looked at it, it may be
/// wrong.
const LEAP: Duration = Duration::from_hours(7 * 24);
/// It is believed again when it has been going on like that for so long.
const CALM: Duration = Duration::from_hours(2 * 24);

/// Bytes that a message takes besides its content: columns, indexes and what makes it
/// possible to search for it. This is an average.
const OVERHEAD: u64 = 240;

/// For how long messages of a conversation are kept, by what counts first: the choice of the
/// user for this conversation, the one for all of them, what the group has agreed on, and
/// otherwise a year.
pub(crate) fn keep(
    db: &Connection,
    groups: &Groups,
    conversation: i64,
    wishes: Wishes,
) -> Result<Keep> {
    let own: Option<i64> = db
        .prepare_cached("SELECT keep FROM conversation WHERE n = ?1")?
        .query_row([conversation], |row| row.get(0))
        .optional()?
        .flatten();
    if let Some(keep) = own.map(Keep::from_code).or(wishes.keep) {
        return Ok(keep);
    }
    let group = groups.get(db, conversation)?;
    let keep = group.and_then(|group| group.rules().keep);
    Ok(keep.unwrap_or(Keep::USUAL))
}

/// What is too old to stay in a conversation at the moment.
pub(crate) fn too_old(
    db: &Connection,
    groups: &Groups,
    conversation: i64,
    wishes: Wishes,
    now: Timestamp,
) -> Result<Limit> {
    let limit = Limit::by_age(keep(db, groups, conversation, wishes)?.horizon(now));
    if !wishes.keep_last || limit.date == Timestamp::default() {
        return Ok(limit);
    }
    let group = groups.get(db, conversation)?;
    if group.and_then(|group| group.rules().last) == Some(false) {
        return Ok(limit);
    }
    // Only those count that somebody can see. Whatever was done with them comes after them.
    let first: Option<i64> = db
        .prepare_cached(
            "SELECT op.time FROM op LEFT JOIN state ON message = op.n
             WHERE conversation = ?1 AND kind = ?2 AND COALESCE(deleted, 0) = 0
             ORDER BY op.time DESC LIMIT 1 OFFSET ?3",
        )?
        .query_row(
            params![conversation, kind::MESSAGE, LAST as i64 - 1],
            |row| row.get(0),
        )
        .optional()?;
    // As long as there are not that many, all of them stay.
    let place = Timestamp::from_raw(first.unwrap_or_default() as u64);
    Ok(Limit { place, ..limit })
}

/// Whether the clock of this computer is good enough to decide what is too old. Some people
/// set it years ahead for a while, for instance because of a game, and whatever was forgotten
/// then would be lost.
fn is_believable(db: &Connection, now: Timestamp) -> Result<bool> {
    let (believed, doubted): (i64, Option<i64>) = db
        .prepare_cached("SELECT believed, doubted FROM upkeep")?
        .query_row([], |row| row.try_into())?;
    let time = |raw: i64| Timestamp::from_raw(raw as u64);
    // Going back is no reason to worry, because less is too old then.
    let has_leapt = believed > 0 && now.since(time(believed)) > LEAP;
    let since = doubted.map(time).filter(|since| *since <= now);
    let is_calm = since.is_some_and(|since| now.since(since) >= CALM);
    let is_believable = !has_leapt || is_calm;
    let (believed, doubted) = if is_believable {
        (now.as_raw() as i64, None)
    } else {
        (believed, Some(since.unwrap_or(now).as_raw() as i64))
    };
    db.prepare_cached("UPDATE upkeep SET believed = ?1, doubted = ?2")?
        .execute(params![believed, doubted])?;
    Ok(is_believable)
}

/// Removes an operation together with everything that is derived from it.
pub(crate) fn drop(db: &Connection, row: i64) -> Result<()> {
    forget_view(db, row)?;
    db.prepare_cached("DELETE FROM op WHERE n = ?1")?
        .execute([row])?;
    Ok(())
}

/// Removes everything that is derived from a message.
fn forget_view(db: &Connection, row: i64) -> Result<()> {
    apply::unindex(db, row)?;
    db.prepare_cached("DELETE FROM state WHERE message = ?1")?
        .execute([row])?;
    db.prepare_cached("DELETE FROM reaction WHERE message = ?1")?
        .execute([row])?;
    files::detach(db, row)
}

/// What can be forgotten once it is old enough. Whatever says who is in a group and what its
/// rules are stays, and so do pinned messages with everything about them. What does not count
/// goes in any case.
const FORGETTABLE: &str = "(kind < -50 OR kind IN (0, 1, 3, 4, -4, -7, -9)
    AND NOT EXISTS (SELECT 1 FROM state WHERE message = op.n AND pinned = 1)
    AND (target IS NULL OR NOT EXISTS (
        SELECT 1 FROM op AS other JOIN state ON message = other.n
        WHERE other.id = op.target AND other.kind = 1 AND pinned = 1)))";

/// What is forgotten of a conversation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Old {
    /// Whatever is too old.
    pub(crate) limit: Limit,
    /// Whatever stands here or before, no matter when it was written.
    pub(crate) up_to: Timestamp,
}

impl Old {
    fn is_nothing(self) -> bool {
        let Limit { date, place } = self.limit;
        date.min(place).max(self.up_to) == Timestamp::default()
    }
}

/// Forgets up to `limit` operations of a conversation that are old, and says how many.
pub(crate) fn forget(db: &Connection, conversation: i64, old: Old, limit: usize) -> Result<usize> {
    type Fields = (i64, i64, i64, [u8; 16], i64);
    let (date, last) = old.limit.raw();
    // Nothing is written later than its place says.
    let place = date.min(last).max(old.up_to.as_raw() as i64 + 1);
    // The newest one of everybody has to stay, or nothing would prove how many there were.
    // Nobody gets to see it any more. A cross join keeps the database from starting with the
    // operations, of which there are many more.
    let anchors: Vec<i64> = db
        .prepare_cached(&format!(
            "SELECT op.n FROM log CROSS JOIN op USING (conversation, author, seq)
             WHERE conversation = ?1 AND (op.time < ?2 OR (op.date < ?3 AND op.time < ?4))
               AND {FORGETTABLE}"
        ))?
        .query_map([conversation, place, date, last], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for row in &anchors {
        forget_view(db, *row)?;
        db.prepare_cached("UPDATE op SET kind = ?2 WHERE n = ?1")?
            .execute([*row, kind::ANCHOR])?;
    }

    let find = |condition: &str, values: &[i64]| -> Result<Vec<Fields>> {
        Ok(db
            .prepare_cached(&format!(
                "SELECT n, author, seq, id, time FROM op
                 WHERE conversation = ?1 AND {FORGETTABLE}
                   AND NOT EXISTS (SELECT 1 FROM log WHERE log.conversation = op.conversation
                                   AND log.author = op.author AND log.seq = op.seq)
                   AND {condition}"
            ))?
            .query_map(params_from_iter(values), |row| row.try_into())?
            .collect::<Result<_, _>>()?)
    };
    // As one condition, this would mean that everything has to be looked at.
    let mut old = find(
        "time < ?2 ORDER BY time LIMIT ?3",
        &[conversation, place, limit as i64],
    )?;
    let left = limit.saturating_sub(old.len()) as i64;
    old.extend(find(
        "date < ?2 AND time >= ?3 AND time < ?4 ORDER BY date LIMIT ?5",
        &[conversation, date, place, last, left],
    )?);
    // What belongs together becomes a single hole.
    old.sort_unstable_by_key(|(_, author, seq, ..)| (*author, *seq));
    let mut open: Option<(i64, Hole)> = None;
    for (row, author, seq, id, time) in &old {
        drop(db, *row)?;
        let hole = Hole {
            first: *seq,
            last: *seq,
            id: OpId::from_bytes(*id),
            time: *time,
            is_own: true,
        };
        match &mut open {
            Some((same, stretch)) if same == author && stretch.last + 1 == *seq => {
                *stretch = Hole {
                    first: stretch.first,
                    ..hole
                };
            }
            _ => {
                if let Some((author, done)) = open.replace((*author, hole)) {
                    log::dig(
                        db,
                        Place {
                            conversation,
                            author,
                        },
                        done,
                    )?;
                }
            }
        }
    }
    if let Some((author, done)) = open {
        let place = Place {
            conversation,
            author,
        };
        log::dig(db, place, done)?;
    }
    Ok(old.len() + anchors.len())
}

impl Store {
    /// Says what the user wants for all conversations.
    pub const fn set_wishes(&mut self, wishes: Wishes) {
        self.wishes = wishes;
    }

    /// What is too old to stay in a conversation.
    pub(crate) fn limit(&self, conversation: i64) -> Result<Limit> {
        let now = self.clock.now();
        too_old(&self.db, &self.groups, conversation, self.wishes, now)
    }

    /// For how long messages of a conversation are kept at the moment.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn keep(&self, conversation: ConversationId) -> Result<Keep> {
        match log::conversation_row(&self.db, conversation)? {
            Some(row) => keep(&self.db, &self.groups, row, self.wishes),
            None => Ok(self.wishes.keep.unwrap_or(Keep::USUAL)),
        }
    }

    /// The choice of the user for a single conversation.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn own_keep(&self, conversation: ConversationId) -> Result<Option<Keep>> {
        let keep: Option<Option<i64>> = self
            .db
            .prepare_cached("SELECT keep FROM conversation WHERE id = ?1")?
            .query_row([conversation.as_bytes()], |row| row.get(0))
            .optional()?;
        Ok(keep.flatten().map(Keep::from_code))
    }

    /// Decides how long messages of a single conversation are kept, or leaves that to the
    /// usual rules.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn set_own_keep(&mut self, conversation: ConversationId, keep: Option<Keep>) -> Result<()> {
        self.db.execute(
            "UPDATE conversation SET keep = ?2 WHERE id = ?1",
            params![conversation.as_bytes(), keep.map(Keep::code)],
        )?;
        Ok(())
    }

    /// Forgets what is older than it has to be, at most `limit` operations at once so that
    /// nobody has to wait for long. If the clock has just leapt ahead, that waits until it has
    /// been going on like that for some days.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn prune(&mut self, now: Timestamp, limit: usize) -> Result<Pruned> {
        let wishes = self.wishes;
        let tx = self.db.transaction()?;
        let all: Vec<(i64, [u8; 16], i64)> = tx
            .prepare_cached("SELECT n, id, cleared FROM conversation")?
            .query_map([], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let mut pruned = Pruned::default();
        if !is_believable(&tx, now)? {
            tracing::warn!("the clock has leapt ahead, so nothing is forgotten for now");
            tx.commit()?;
            return Ok(pruned);
        }
        for (row, id, cleared) in all {
            let left = limit.saturating_sub(pruned.count);
            if left == 0 {
                break;
            }
            let old = Old {
                limit: too_old(&tx, &self.groups, row, wishes, now)?,
                // What has been cleared does not come back either.
                up_to: Timestamp::from_raw(cleared as u64),
            };
            if old.is_nothing() {
                continue;
            }
            let count = forget(&tx, row, old, left)?;
            if count > 0 {
                pruned.count += count;
                pruned.conversations.push(ConversationId::from_bytes(id));
            }
        }
        tx.commit()?;
        pruned.is_unfinished = pruned.count >= limit;
        Ok(pruned)
    }

    /// Clears a conversation on this device. Unless it is a group of the user, it is also
    /// hidden until something new happens in it. Other members keep their copies.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn clear(&mut self, conversation: ConversationId) -> Result<()> {
        let tx = self.db.transaction()?;
        let found: Option<(i64, i64)> = tx
            .prepare_cached("SELECT n, latest FROM conversation WHERE id = ?1")?
            .query_row([conversation.as_bytes()], |row| row.try_into())
            .optional()?;
        let Some((row, latest)) = found else {
            return Ok(());
        };
        tx.execute(
            "UPDATE state SET pinned = 0
             WHERE message IN (SELECT n FROM op WHERE conversation = ?1)",
            [row],
        )?;
        let old = Old {
            limit: Limit::default(),
            up_to: Timestamp::from_raw(latest as u64),
        };
        forget(&tx, row, old, usize::MAX >> 1)?;
        tx.execute(
            "UPDATE conversation SET cleared = latest, read_up_to = latest,
                 hidden = peer IS NOT NULL OR NOT EXISTS (
                     SELECT 1 FROM member WHERE conversation = ?1 AND present = 1
                         AND peer = (SELECT n FROM peer WHERE id = ?2))
             WHERE n = ?1",
            params![row, self.me.as_bytes()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// How much room a single conversation takes.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn usage_of(&self, conversation: ConversationId) -> Result<Option<Usage>> {
        let Some(row) = log::conversation_row(&self.db, conversation)? else {
            return Ok(None);
        };
        let fields = self
            .db
            .prepare_cached(
                "SELECT conversation, COUNT(*), COALESCE(SUM(kind = 1), 0),
                        COALESCE(SUM(LENGTH(tail)), 0),
                        MIN(CASE WHEN kind = 1 THEN COALESCE(date, time) END)
                 FROM op WHERE conversation = ?1 GROUP BY conversation",
            )?
            .query_row([row], |row| row.try_into())
            .optional()?;
        let fields = fields.unwrap_or((row, 0, 0, 0, None));
        Ok(Some(self.describe(conversation, fields)?))
    }

    fn describe(&self, conversation: ConversationId, counted: Counted) -> Result<Usage> {
        let (row, count, messages, bytes, since) = counted;
        let is_open = |_, outcome| outcome == Outcome::Open;
        let group = self.groups.get(&self.db, row)?;
        let now = self.clock.now();
        let has_vote = group.is_some_and(|group| !group.proposals(now, is_open).is_empty());
        let files: i64 = self
            .db
            .prepare_cached(
                "SELECT COALESCE(SUM(COALESCE(picked_size, size)), 0) FROM content
                 WHERE place <> 0 AND (bookmark IS NULL OR is_settled = 1)
                 AND hash IN (SELECT hash FROM attachment JOIN op ON op.n = message
                              WHERE op.conversation = ?1)",
            )?
            .query_row([row], |row| row.get(0))?;
        Ok(Usage {
            conversation,
            messages: messages as u64,
            bytes: bytes as u64 + count as u64 * OVERHEAD,
            files: files as u64,
            since: since.map(|time| Timestamp::from_raw(time as u64)),
            keep: keep(&self.db, &self.groups, row, self.wishes)?,
            has_vote,
        })
    }

    /// How much room every conversation takes, the largest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn usage(&self) -> Result<Vec<Usage>> {
        let rows: Vec<Counted> = self
            .db
            .prepare_cached(
                "SELECT conversation, COUNT(*), SUM(kind = 1), SUM(LENGTH(tail)),
                        MIN(CASE WHEN kind = 1 THEN COALESCE(date, time) END)
                 FROM op GROUP BY conversation",
            )?
            .query_map([], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let ids: BTreeMap<i64, [u8; 16]> = self
            .db
            .prepare_cached("SELECT n, id FROM conversation")?
            .query_map([], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let usage = rows.into_iter().map(|counted| {
            let id = ids.get(&counted.0).ok_or(StoreError::Damaged)?;
            self.describe(ConversationId::from_bytes(*id), counted)
        });
        let mut usage: Vec<Usage> = usage.collect::<Result<_>>()?;
        usage.sort_by_key(|usage| std::cmp::Reverse(usage.bytes + usage.files));
        Ok(usage)
    }

    /// Bytes that the database takes on the disk, without what is about to be written.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn size(&self) -> Result<u64> {
        let pages: i64 = self
            .db
            .pragma_query_value(None, "page_count", |row| row.get(0))?;
        let page: i64 = self
            .db
            .pragma_query_value(None, "page_size", |row| row.get(0))?;
        Ok(pages as u64 * page as u64)
    }

    /// Removes what is left of deleted messages in the index for searching, and gives room that
    /// is not needed any more back to the disk. That happens a little at a time, so that
    /// nobody has to wait for long. Returns whether there is more to do.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn shrink(&mut self) -> Result<bool> {
        let free = |db: &Connection| -> Result<i64> {
            Ok(db.pragma_query_value(None, "freelist_count", |row| row.get(0))?)
        };
        match self.tidying {
            Tidying::Nothing => {
                let has_remains: bool =
                    self.db
                        .query_row("SELECT remains <> 0 FROM upkeep", [], |row| row.get(0))?;
                if has_remains {
                    self.db.execute("UPDATE upkeep SET remains = 2", [])?;
                    // With a negative number, everything there is takes part.
                    self.merge(-PAGES)?;
                    self.tidying = Tidying::Index;
                } else if free(&self.db)? > PAGES {
                    self.tidying = Tidying::File;
                } else {
                    return Ok(false);
                }
            }
            Tidying::Index => {
                if !self.merge(PAGES)? {
                    // Unless something was deleted in the meantime.
                    self.db
                        .execute("UPDATE upkeep SET remains = 0 WHERE remains = 2", [])?;
                    self.tidying = Tidying::File;
                }
            }
            Tidying::File if free(&self.db)? > 0 => {
                let sql = format!("PRAGMA incremental_vacuum({PAGES})");
                // Every step gives back a single page.
                let mut statement = self.db.prepare(&sql)?;
                let mut pages = statement.query([])?;
                while pages.next()?.is_some() {}
            }
            Tidying::File => {
                // In memory, there is nothing to write back.
                let _ = self
                    .db
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_row| Ok(()));
                self.tidying = Tidying::Nothing;
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Puts parts of the index for searching together, about so many pages at once. Returns
    /// whether there was something to do.
    fn merge(&self, pages: i64) -> Result<bool> {
        let total = || -> Result<i64> {
            Ok(self
                .db
                .query_row("SELECT total_changes()", [], |row| row.get(0))?)
        };
        let before = total()?;
        self.db.execute(
            "INSERT INTO message_text (message_text, rank) VALUES ('merge', ?1)",
            [pages],
        )?;
        // That is how the documentation of FTS5 says it can be told.
        Ok(total()? - before >= 2)
    }
}
