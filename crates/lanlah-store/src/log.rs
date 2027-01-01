//! How the operations of a conversation hang together.
//!
//! Everybody's operations are numbered without a gap, and each of them names the one before
//! and the newest ones by others. This is where that is checked, and where it is noted what
//! is not here any more.

use std::collections::HashMap;

use lanlah_wire::control::{Head, Piece, State, Stretch};
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::{Signature, random_nonce};
use lanlah_wire::op::{Header, Known, Links, MAX_KNOWN, MAX_SEEN, Op, SignedOp, Timestamp};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::dates::Date;
use crate::{Access, Result, Scope, Store, StoreError};

/// What an operation is to the timeline.
pub(crate) mod kind {
    /// What is an entry of the timeline, in SQL.
    pub(crate) const SHOWN: &str = "(op.kind > 0 OR op.kind IN (-5, -6))";

    /// Changes something else.
    pub(crate) const CHANGE: i64 = 0;
    pub(crate) const MESSAGE: i64 = 1;
    /// Something that happened to a group. Never forgotten.
    pub(crate) const EVENT: i64 = 2;
    pub(crate) const MISSED_CALL: i64 = 3;
    pub(crate) const CALL: i64 = 4;
    /// Neither this nor what others think of it is ever forgotten.
    pub(crate) const PROPOSAL: i64 = 5;
    pub(crate) const VOTE: i64 = -1;
    /// From a newer version. Nobody here can say whether it may be forgotten.
    pub(crate) const UNKNOWN: i64 = -2;
    /// Should be gone, but nothing by the same author follows yet.
    pub(crate) const ANCHOR: i64 = -3;
    /// Another text for a message.
    pub(crate) const EDIT: i64 = -4;
    /// Somebody has decided something about the people in a group. This and a motion are shown as
    /// well. They are below zero because versions before 0.8.0 cannot read them and only leave
    /// alone what is.
    pub(crate) const ORDER: i64 = -5;
    /// A proposal to decide something like that.
    pub(crate) const MOTION: i64 = -6;
    /// It only held as long as a voice went on.
    pub(crate) const PASSING: i64 = -7;
    /// It is about a group, but has not changed anything there.
    pub(crate) const IDLE: i64 = -8;
    /// Something that somebody has done with a card.
    pub(crate) const MOVE: i64 = -9;
    /// Added to the kind of whatever does not count, for instance because its author was not a
    /// member then.
    pub(crate) const FROM_OUTSIDE: i64 = -100;

    pub(crate) const fn is_from_outside(kind: i64) -> bool {
        kind < FROM_OUTSIDE / 2
    }
}

/// Operations at the end of a chain that are described one by one.
const KNOTS: i64 = 36;
/// Numbers that are left out at least when the user may have used some of them on another
/// computer.
const LEAP: i64 = 10_000;
/// How many more it can be by chance, because the other computer may do the same. There are
/// more than enough: whoever does this every second does not run out of them in this century.
const CHANCE: i64 = 1 << 24;
/// How many more it can be because others say that they know that many. They could say
/// anything.
const MOST_KNOWN: i64 = 1_000_000;
/// What stands in for the operation before a leap. There never was one.
pub(crate) const LEFT_OUT: OpId = OpId::from_bytes(*b"lanlah: left out");

/// The number of the row in `op` among everything that its author has really done. That is
/// SQL, with [`LEFT_OUT`] at the end.
macro_rules! own_number {
    () => {
        "op.seq - (SELECT COALESCE(SUM(gone.last - gone.first + 1), 0) FROM gone
             WHERE gone.conversation = op.conversation AND gone.author = op.author
             AND gone.last < op.seq AND gone.id = x'6c616e6c61683a206c656674206f7574')"
    };
}
pub(crate) use own_number;

/// How far behind somebody can be who names an operation, in the units of a [`Timestamp`].
/// Usually they name the newest one, but they may have been away.
const AWAY: i64 = Timestamp::from_millis(7 * 24 * 60 * 60 * 1000).as_raw() as i64;

/// Something about a chain that is not right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// The author has written two different operations with the same number. Either they
    /// use the same identity on two computers, or they told people different things.
    Split,
    /// The author claims to have written it before something that it already names.
    Backdated,
}

impl Doubt {
    const fn code(self) -> i64 {
        match self {
            Self::Split => 1,
            Self::Backdated => 2,
        }
    }

    const fn from_code(code: i64) -> Self {
        if code == 2 {
            Self::Backdated
        } else {
            Self::Split
        }
    }
}

/// A place where a chain does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flaw {
    /// Whose operation it is about.
    pub author: PeerId,
    /// Its number.
    pub seq: u64,
    /// What is wrong.
    pub doubt: Doubt,
    /// When that was noticed.
    pub time: Timestamp,
}

/// An operation at the end of a chain, and what it holds on to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Knot {
    /// Who wrote it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// Those that it names, as positions in [`Chain::newest`]. Whatever is older than all of
    /// them is left out.
    pub names: Vec<usize>,
}

/// How the chain of a conversation is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain {
    /// How many operations there have ever been.
    pub length: u64,
    /// How many of them are still here.
    pub kept: u64,
    /// How many of those do not name the ones before them, because they come from a version
    /// before 0.4.0.
    pub unlinked: u64,
    /// How many others have seen that have not arrived here.
    pub expected: u64,
    /// Where it does not hold.
    pub flaws: Vec<Flaw>,
    /// The same for everybody who has the same history.
    pub code: [u8; 8],
    /// Its end, oldest first.
    pub newest: Vec<Knot>,
}

/// The number of somebody, who is added if necessary.
pub(crate) fn peer_row(db: &Connection, id: PeerId) -> Result<i64> {
    if let Some(row) = known_peer(db, id)? {
        return Ok(row);
    }
    db.prepare_cached("INSERT INTO peer (id) VALUES (?1)")?
        .execute([id.as_bytes()])?;
    Ok(db.last_insert_rowid())
}

pub(crate) fn known_peer(db: &Connection, id: PeerId) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT n FROM peer WHERE id = ?1")?
        .query_row([id.as_bytes()], |row| row.get(0))
        .optional()?)
}

pub(crate) fn conversation_row(db: &Connection, id: ConversationId) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT n FROM conversation WHERE id = ?1")?
        .query_row([id.as_bytes()], |row| row.get(0))
        .optional()?)
}

/// Where an operation goes. All numbers are those of the database.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    pub(crate) conversation: i64,
    pub(crate) author: i64,
}

/// The newest operation of somebody.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tip {
    pub(crate) seq: i64,
    pub(crate) id: OpId,
    pub(crate) time: i64,
}

pub(crate) fn tip(db: &Connection, place: Place) -> Result<Option<Tip>> {
    Ok(db
        .prepare_cached("SELECT seq, id, time FROM log WHERE conversation = ?1 AND author = ?2")?
        .query_row([place.conversation, place.author], |row| {
            Ok(Tip {
                seq: row.get(0)?,
                id: OpId::from_bytes(row.get(1)?),
                time: row.get(2)?,
            })
        })
        .optional()?)
}

/// Finds out behind which operation the user goes on. Usually that is their `newest` one.
///
/// They may also have written something on another computer that has not arrived here. Two
/// operations with the same number would look as if the user had told people different things,
/// and one of them would get lost. So until somebody has said how far they know the user, a
/// lot of numbers are left out. To everybody else, that looks like operations that nobody
/// keeps any more. If there are some after all, they take their places later.
pub(crate) fn leap(
    db: &Connection,
    place: Place,
    newest: Option<Tip>,
    time: Timestamp,
) -> Result<Option<Tip>> {
    let claimed: Option<i64> = db
        .prepare_cached("SELECT claimed FROM conversation WHERE n = ?1")?
        .query_row([place.conversation], |row| row.get(0))
        .optional()?
        .flatten();
    let Some(claimed) = claimed else {
        return Ok(newest);
    };
    db.prepare_cached("UPDATE conversation SET claimed = NULL WHERE n = ?1")?
        .execute([place.conversation])?;
    let own = newest.map_or(0, |tip| tip.seq);
    if (0..=own).contains(&claimed) {
        return Ok(newest);
    }
    let chance = u32::from_le_bytes(*random_nonce()?.first_chunk().unwrap_or(&[0; 4]));
    let known = (claimed - own).clamp(0, MOST_KNOWN);
    let hole = Hole {
        first: own + 1,
        last: own + LEAP + known + i64::from(chance) % CHANCE,
        id: LEFT_OUT,
        time: time.as_raw() as i64 - 1,
        is_own: false,
    };
    dig(db, place, hole)?;
    Ok(Some(Tip {
        seq: hole.last,
        id: hole.id,
        time: hole.time,
    }))
}

/// What a new operation by `author` has to name: the one `before` it, and what the author has
/// seen of others. If numbers were left out, it names the `newest` one as well.
pub(crate) fn links(
    db: &Connection,
    place: Place,
    newest: Option<Tip>,
    before: Option<Tip>,
) -> Result<Links> {
    let previous = before.map(|tip| tip.id);
    let own = newest.map(|tip| tip.id).filter(|id| Some(*id) != previous);
    let others: Vec<OpId> = db
        .prepare_cached(
            "SELECT id FROM log WHERE conversation = ?1 AND author <> ?2 AND is_named = 0
             ORDER BY time DESC LIMIT ?3",
        )?
        .query_map(
            params![place.conversation, place.author, MAX_SEEN as i64],
            |row| row.get(0).map(OpId::from_bytes),
        )?
        .collect::<Result<_, _>>()?;
    let seen = own.into_iter().chain(others).take(MAX_SEEN).collect();
    Ok(Links { previous, seen })
}

/// How much of everybody else is known here, whoever has written last at the beginning.
pub(crate) fn known(db: &Connection, place: Place) -> Result<Known> {
    let newest: Vec<(PeerId, u64)> = db
        .prepare_cached(
            "SELECT peer.id, seq FROM log JOIN peer ON peer.n = author
             WHERE conversation = ?1 AND author <> ?2 ORDER BY time DESC LIMIT ?3",
        )?
        .query_map(
            params![place.conversation, place.author, MAX_KNOWN as i64],
            |row| {
                Ok((
                    PeerId::from_bytes(row.get(0)?),
                    row.get::<_, i64>(1)? as u64,
                ))
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Known::new(newest))
}

/// Writes an operation down.
pub(crate) fn write(
    db: &Connection,
    scope: &Scope<'_>,
    place: Place,
    op: &Op,
    kind: i64,
    date: Date,
) -> Result<i64> {
    let header = op.header();
    let (tail, signature) = op.signed().parts()?;
    let target = op.body().and_then(lanlah_wire::op::Body::target);
    db.prepare_cached(
        "INSERT INTO op (id, conversation, author, seq, time, date, is_guess, kind, target,
                         is_linked, tail, signature, arrived, via)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
    )?
    .execute(params![
        op.id().as_bytes(),
        place.conversation,
        place.author,
        header.seq as i64,
        header.time.as_raw() as i64,
        (date.time != header.time).then_some(date.time.as_raw() as i64),
        date.is_guess,
        kind,
        target.map(|id| *id.as_bytes()),
        op.links().is_some(),
        tail,
        signature.as_bytes(),
        scope.via.is_some().then_some(scope.now.as_raw() as i64),
        scope.via.map(|via| peer_row(db, via)).transpose()?,
    ])?;
    Ok(db.last_insert_rowid())
}

/// Ties an operation that has just been written down to those it names, and notes what does
/// not fit.
pub(crate) fn tie(
    db: &Connection,
    place: Place,
    op: &Op,
    before: Option<Tip>,
    now: Timestamp,
) -> Result<()> {
    let header = op.header();
    let time = header.time.as_raw() as i64;
    let is_expected = db
        .prepare_cached("DELETE FROM expected WHERE conversation = ?1 AND id = ?2")?
        .execute(params![place.conversation, op.id().as_bytes()])?
        > 0;
    let is_newest = before.is_none_or(|before| before.seq < header.seq as i64);
    if is_newest {
        db.prepare_cached(
            "INSERT INTO log (conversation, author, seq, id, time, is_named)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (conversation, author) DO UPDATE SET seq = excluded.seq,
                 id = excluded.id, time = excluded.time, is_named = excluded.is_named",
        )?
        .execute(params![
            place.conversation,
            place.author,
            header.seq as i64,
            op.id().as_bytes(),
            time,
            is_expected,
        ])?;
    }
    let Some(links) = op.links() else {
        return Ok(());
    };
    // The one with the number before, unless this fills a hole.
    let previous = before.filter(|before| before.seq + 1 == header.seq as i64);
    if let Some(previous) = previous {
        if links.previous != Some(previous.id) {
            doubt(db, place, header.seq, Doubt::Split, now)?;
        }
        if previous.time >= time {
            doubt(db, place, header.seq, Doubt::Backdated, now)?;
        }
    }
    for id in &links.seen {
        let known: Option<i64> = db
            .prepare_cached("SELECT time FROM op WHERE id = ?1 AND conversation = ?2")?
            .query_row(params![id.as_bytes(), place.conversation], |row| row.get(0))
            .optional()?;
        if let Some(seen) = known {
            if seen >= time {
                doubt(db, place, header.seq, Doubt::Backdated, now)?;
            }
            db.prepare_cached("UPDATE log SET is_named = 1 WHERE conversation = ?1 AND id = ?2")?
                .execute(params![place.conversation, id.as_bytes()])?;
            continue;
        }
        // It is on its way, unless it can be one of those that are gone.
        let may_be_gone = db
            .prepare_cached("SELECT 1 FROM gone WHERE conversation = ?1 AND time >= ?2")?
            .exists([place.conversation, time - AWAY])?;
        if !may_be_gone {
            db.prepare_cached(
                "INSERT OR IGNORE INTO expected (conversation, id, time) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![place.conversation, id.as_bytes(), time])?;
        }
    }
    Ok(())
}

/// Notes that something is not right.
pub(crate) fn doubt(
    db: &Connection,
    place: Place,
    seq: u64,
    doubt: Doubt,
    now: Timestamp,
) -> Result<()> {
    db.prepare_cached(
        "INSERT OR IGNORE INTO flaw (conversation, author, seq, kind, time)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![
        place.conversation,
        place.author,
        seq as i64,
        doubt.code(),
        now.as_raw() as i64,
    ])?;
    Ok(())
}

/// Numbers whose operations are not here any more.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hole {
    pub(crate) first: i64,
    pub(crate) last: i64,
    /// Fingerprint and time of the last one.
    pub(crate) id: OpId,
    pub(crate) time: i64,
    /// Whether they were dropped here.
    pub(crate) is_own: bool,
}

impl Hole {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            first: row.get(0)?,
            last: row.get(1)?,
            id: OpId::from_bytes(row.get(2)?),
            time: row.get(3)?,
            is_own: row.get(4)?,
        })
    }
}

/// The hole that a number is in.
pub(crate) fn hole_at(db: &Connection, place: Place, seq: i64) -> Result<Option<Hole>> {
    let before = db
        .prepare_cached(
            "SELECT first, last, id, time, is_own FROM gone
             WHERE conversation = ?1 AND author = ?2 AND first <= ?3
             ORDER BY first DESC LIMIT 1",
        )?
        .query_row([place.conversation, place.author, seq], Hole::read)
        .optional()?;
    Ok(before.filter(|hole| hole.last >= seq))
}

/// Notes that operations are gone. Holes of the same kind next to each other become one.
pub(crate) fn dig(db: &Connection, place: Place, mut hole: Hole) -> Result<()> {
    if let Some(before) = hole_at(db, place, hole.first - 1)?
        && before.is_own == hole.is_own
    {
        fill(db, place, before)?;
        hole.first = before.first;
    }
    if let Some(after) = hole_at(db, place, hole.last + 1)?
        && after.is_own == hole.is_own
    {
        fill(db, place, after)?;
        hole = Hole {
            first: hole.first,
            ..after
        };
    }
    // Others may have named one of them, and nobody can say which.
    db.prepare_cached("DELETE FROM expected WHERE conversation = ?1 AND time <= ?2")?
        .execute([place.conversation, hole.time + AWAY])?;
    db.prepare_cached(
        "INSERT INTO gone (conversation, author, first, last, id, time, is_own)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        place.conversation,
        place.author,
        hole.first,
        hole.last,
        hole.id.as_bytes(),
        hole.time,
        hole.is_own,
    ])?;
    Ok(())
}

/// Forgets a hole.
pub(crate) fn fill(db: &Connection, place: Place, hole: Hole) -> Result<()> {
    db.prepare_cached("DELETE FROM gone WHERE conversation = ?1 AND author = ?2 AND first = ?3")?
        .execute(params![place.conversation, place.author, hole.first])?;
    Ok(())
}

/// An operation has turned up that is in a hole. What is left are the parts next to it.
pub(crate) fn split(db: &Connection, place: Place, hole: Hole, op: &Op) -> Result<()> {
    let seq = op.header().seq as i64;
    fill(db, place, hole)?;
    if hole.first < seq {
        let previous = op.links().and_then(|links| links.previous);
        let before = Hole {
            last: seq - 1,
            id: previous.unwrap_or(OpId::from_bytes([0; 16])),
            time: op.header().time.as_raw() as i64 - 1,
            ..hole
        };
        dig(db, place, before)?;
    }
    if seq < hole.last {
        let after = Hole {
            first: seq + 1,
            ..hole
        };
        dig(db, place, after)?;
    }
    Ok(())
}

/// A row of the log as it was signed. Nothing if its content has been deleted.
pub(crate) struct Stored {
    pub(crate) id: OpId,
    pub(crate) header: Header,
    pub(crate) tail: Vec<u8>,
    pub(crate) signature: Vec<u8>,
}

impl Stored {
    /// Columns that [`Stored::read`] needs, of the tables `op` and `peer`.
    pub(crate) const COLUMNS: &str = "op.id, peer.id, op.seq, op.time, op.tail, op.signature";

    pub(crate) fn read(conversation: ConversationId, row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: OpId::from_bytes(row.get(0)?),
            header: Header {
                conversation,
                author: PeerId::from_bytes(row.get(1)?),
                seq: row.get::<_, i64>(2)? as u64,
                time: Timestamp::from_raw(row.get::<_, i64>(3)? as u64),
            },
            tail: row.get(4)?,
            signature: row.get(5)?,
        })
    }

    pub(crate) fn signed(&self) -> Result<Option<SignedOp>> {
        if self.signature.is_empty() {
            return Ok(None);
        }
        let signature = Signature::from_slice(&self.signature).ok_or(StoreError::Damaged)?;
        let op = SignedOp::assemble(&self.header, &self.tail, signature)?;
        Ok(Some(op))
    }
}

impl Store {
    /// The newest operation of everybody in a conversation, as far as somebody may know.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn state(&self, conversation: ConversationId, access: Access) -> Result<State> {
        let head = |row: &Row<'_>| {
            Ok(Head {
                author: PeerId::from_bytes(row.get(0)?),
                seq: row.get::<_, i64>(1)? as u64,
                id: OpId::from_bytes(row.get(2)?),
            })
        };
        let row = conversation_row(&self.db, conversation)?;
        let heads = match (row, access) {
            (None, _) | (_, Access::Nothing) => Vec::new(),
            (Some(row), Access::Full) => self
                .db
                .prepare_cached(
                    "SELECT peer.id, seq, log.id FROM log JOIN peer ON peer.n = author
                     WHERE conversation = ?1 ORDER BY author",
                )?
                .query_map([row], head)?
                .collect::<Result<_, _>>()?,
            (Some(row), Access::Until(end)) => self
                .db
                .prepare_cached(
                    "SELECT peer.id, MAX(seq), op.id FROM op JOIN peer ON peer.n = author
                     WHERE conversation = ?1 AND time <= ?2 GROUP BY author",
                )?
                .query_map(params![row, end.as_raw() as i64], head)?
                .collect::<Result<_, _>>()?,
        };
        Ok(State {
            conversation,
            heads,
        })
    }

    /// What this side lacks compared to somebody else.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written, which happens if somebody turns out to
    /// have told people different things.
    pub fn lacking(&mut self, theirs: &State) -> Result<Vec<Stretch>> {
        let Some(row) = conversation_row(&self.db, theirs.conversation)? else {
            // Everything.
            let heads = theirs.heads.iter().filter(|head| head.seq > 0);
            let all = heads.map(|head| Stretch {
                author: head.author,
                first: 1,
                last: head.seq,
            });
            return Ok(all.collect());
        };
        // They know the user up to there.
        let me = theirs.heads.iter().find(|head| head.author == self.me);
        let known = me.map_or(0, |head| i64::try_from(head.seq).unwrap_or(i64::MAX));
        self.db
            .prepare_cached(
                "UPDATE conversation SET claimed = MAX(claimed, ?2)
                 WHERE n = ?1 AND claimed IS NOT NULL",
            )?
            .execute([row, known])?;
        let mut lacking = Vec::new();
        for head in &theirs.heads {
            let author = known_peer(&self.db, head.author)?;
            let place = author.map(|author| Place {
                conversation: row,
                author,
            });
            let own = match place {
                Some(place) => tip(&self.db, place)?,
                None => None,
            };
            let own_seq = own.map_or(0, |tip| tip.seq as u64);
            if head.seq > own_seq {
                lacking.push(Stretch {
                    author: head.author,
                    first: own_seq + 1,
                    last: head.seq,
                });
            }
            let Some(place) = place else {
                continue;
            };
            let same: Option<[u8; 16]> = self
                .db
                .prepare_cached(
                    "SELECT id FROM op WHERE conversation = ?1 AND author = ?2 AND seq = ?3",
                )?
                .query_row(params![row, place.author, head.seq as i64], |row| {
                    row.get(0)
                })
                .optional()?;
            if same.is_some_and(|id| id != *head.id.as_bytes()) {
                doubt(&self.db, place, head.seq, Doubt::Split, self.clock.now())?;
            }
        }
        Ok(lacking)
    }

    /// Operations that somebody did not have any more when they were asked. Somebody else
    /// may still have them, and they are not too old for this side.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn holes(&self, conversation: ConversationId) -> Result<Vec<Stretch>> {
        let Some(row) = conversation_row(&self.db, conversation)? else {
            return Ok(Vec::new());
        };
        // What is right behind such a hole says whether it is worth asking for. There is nothing if
        // it was the newest one that nobody could delete after all.
        let (date, place) = self.limit(row)?.raw();
        let holes = self
            .db
            .prepare_cached(
                "SELECT peer.id, first, last FROM gone
                 JOIN peer ON peer.n = gone.author JOIN log USING (conversation, author)
                 LEFT JOIN op ON op.conversation = gone.conversation AND op.author = gone.author
                   AND op.seq = last + 1
                 WHERE gone.conversation = ?1 AND is_own = 0
                   AND (op.n IS NOT NULL OR log.seq = last)
                   AND (COALESCE(op.date, op.time, gone.time) >= ?2
                        OR COALESCE(op.time, gone.time) >= ?3)",
            )?
            .query_map(params![row, date, place], |row| {
                Ok(Stretch {
                    author: PeerId::from_bytes(row.get(0)?),
                    first: row.get::<_, i64>(1)? as u64,
                    last: row.get::<_, i64>(2)? as u64,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(holes)
    }

    /// Operations that somebody has asked for, at most `limit` of them. They are ordered so
    /// that applying them one by one never meets an operation whose author has not been
    /// introduced yet.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn collect(
        &self,
        conversation: ConversationId,
        stretches: &[Stretch],
        access: Access,
        limit: usize,
    ) -> Result<Vec<Piece>> {
        let Some(row) = conversation_row(&self.db, conversation)? else {
            return Ok(Vec::new());
        };
        let mut found: Vec<((Timestamp, PeerId, u64), Piece)> = Vec::new();
        for stretch in stretches {
            let Some(author) = known_peer(&self.db, stretch.author)? else {
                continue;
            };
            let place = Place {
                conversation: row,
                author,
            };
            let bound = |seq: u64| i64::try_from(seq).unwrap_or(i64::MAX);
            // Whatever is gone at the end is proven by the operation behind it.
            let rows: Vec<Stored> = self
                .db
                .prepare_cached(&format!(
                    "SELECT {} FROM op JOIN peer ON peer.n = op.author
                     WHERE conversation = ?1 AND author = ?2 AND seq >= ?3 AND seq <= COALESCE(
                         (SELECT MIN(seq) FROM op WHERE conversation = ?1 AND author = ?2
                              AND seq >= ?4 AND signature <> x''), ?4)
                     ORDER BY seq LIMIT ?5",
                    Stored::COLUMNS
                ))?
                .query_map(
                    params![
                        row,
                        author,
                        bound(stretch.first),
                        bound(stretch.last),
                        limit as i64
                    ],
                    |row| Stored::read(conversation, row),
                )?
                .collect::<Result<_, _>>()?;
            let mut next = stretch.first;
            // The last one that has been deleted.
            let mut deleted: Option<(u64, OpId, Timestamp)> = None;
            for stored in rows {
                let header = stored.header;
                if !access.covers(header.time) {
                    break;
                }
                let Some(signed) = stored.signed()? else {
                    deleted = Some((header.seq, stored.id, header.time));
                    continue;
                };
                if header.seq > next {
                    let end = match deleted.filter(|(seq, ..)| *seq + 1 == header.seq) {
                        Some((_, id, time)) => Some((id, time)),
                        None => hole_at(&self.db, place, header.seq as i64 - 1)?
                            .map(|hole| (hole.id, Timestamp::from_raw(hole.time as u64))),
                    };
                    let Some((id, time)) = end else {
                        // Never happens. Whoever asked finds somebody else.
                        break;
                    };
                    let stretch = Stretch {
                        author: header.author,
                        first: next,
                        last: header.seq - 1,
                    };
                    let key = (header.time, header.author, header.seq - 1);
                    found.push((key, Piece::Gone { stretch, id, time }));
                }
                next = header.seq + 1;
                found.push(((header.time, header.author, header.seq), Piece::Op(signed)));
            }
        }
        found.sort_by_key(|(key, _)| *key);
        found.truncate(limit);
        Ok(found.into_iter().map(|(_, piece)| piece).collect())
    }

    /// How the chain of a conversation is doing.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn chain(&self, conversation: ConversationId) -> Result<Option<Chain>> {
        let Some(row) = conversation_row(&self.db, conversation)? else {
            return Ok(None);
        };
        let count = |sql: &str| -> Result<u64> {
            let count: i64 = self
                .db
                .prepare_cached(sql)?
                .query_row([row], |row| row.get(0))?;
            Ok(count as u64)
        };
        let flaws = self
            .db
            .prepare_cached(
                "SELECT peer.id, seq, kind, time FROM flaw JOIN peer ON peer.n = author
                 WHERE conversation = ?1 ORDER BY time DESC, seq DESC LIMIT 100",
            )?
            .query_map([row], |row| {
                Ok(Flaw {
                    author: PeerId::from_bytes(row.get(0)?),
                    seq: row.get::<_, i64>(1)? as u64,
                    doubt: Doubt::from_code(row.get(2)?),
                    time: Timestamp::from_raw(row.get::<_, i64>(3)? as u64),
                })
            })?
            .collect::<Result<_, _>>()?;
        let left_out = self
            .db
            .prepare_cached(
                "SELECT COALESCE(SUM(last - first + 1), 0) FROM gone
                 WHERE conversation = ?1 AND id = ?2",
            )?
            .query_row(params![row, LEFT_OUT.as_bytes()], |row| {
                row.get::<_, i64>(0)
            })?;
        Ok(Some(Chain {
            length: count("SELECT COALESCE(SUM(seq), 0) FROM log WHERE conversation = ?1")?
                .saturating_sub(left_out as u64),
            // Counting what has been deleted is a lot faster than looking at everything.
            kept: count("SELECT COUNT(*) FROM op INDEXED BY op_by_author WHERE conversation = ?1")?
                - count(
                    "SELECT COUNT(*) FROM state JOIN op ON op.n = message
                     WHERE deleted = 1 AND conversation = ?1 AND signature = x''",
                )?
                - count(
                    "SELECT COUNT(*) FROM state JOIN op AS target ON target.n = message
                     JOIN op ON op.target = target.id
                     WHERE deleted = 1 AND op.conversation = ?1 AND op.signature = x''",
                )?,
            unlinked: count("SELECT COUNT(*) FROM op WHERE conversation = ?1 AND is_linked = 0")?,
            expected: count("SELECT COUNT(*) FROM expected WHERE conversation = ?1")?,
            flaws,
            code: self.state(conversation, Access::Full)?.code(),
            newest: self.newest_knots(row)?,
        }))
    }

    /// The newest operations with what they name.
    fn newest_knots(&self, conversation: i64) -> Result<Vec<Knot>> {
        type Fields = ([u8; 16], [u8; 32], i64, i64, bool, Vec<u8>);
        let mut ops: Vec<Fields> = self
            .db
            .prepare_cached(
                "SELECT op.id, peer.id, seq, time, is_linked, tail
                 FROM op JOIN peer ON peer.n = op.author
                 WHERE conversation = ?1 ORDER BY time DESC, op.id DESC LIMIT ?2",
            )?
            .query_map([conversation, KNOTS], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        ops.reverse();
        let places: HashMap<[u8; 16], usize> = ops
            .iter()
            .zip(0..)
            .map(|((id, ..), at)| (*id, at))
            .collect();
        let numbers: HashMap<([u8; 32], i64), usize> = ops
            .iter()
            .zip(0..)
            .map(|((_, author, seq, ..), at)| ((*author, *seq), at))
            .collect();
        let knots = ops.iter().map(|(_, author, seq, time, is_linked, tail)| {
            let links = Links::read(tail).filter(|_| *is_linked);
            let mut names: Vec<usize> = links
                .iter()
                .flat_map(Links::all)
                .filter_map(|id| places.get(id.as_bytes()).copied())
                .collect();
            if links.is_none() {
                // Whatever has been deleted still follows the one before it.
                names.extend(numbers.get(&(*author, seq - 1)));
            }
            Knot {
                author: PeerId::from_bytes(*author),
                time: Timestamp::from_raw(*time as u64),
                names,
            }
        });
        Ok(knots.collect())
    }
}
