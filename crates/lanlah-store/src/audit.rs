//! Goes through a whole conversation and checks everything again.

use std::collections::{HashMap, HashSet};

use lanlah_wire::id::{ConversationId, OpId};
use lanlah_wire::op::{Op, SignedOp, Timestamp, verify_all};

use crate::log::{self, Hole, LEFT_OUT, Place, Stored};
use crate::{Result, Store};

/// Operations that are read and checked at once.
const PART: i64 = 2000;

/// What came of checking a conversation from its beginning to its end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Audit {
    /// Operations that are here.
    pub checked: u64,
    /// Operations that are not here any more, because they were too old or were deleted.
    pub gone: u64,
    /// Operations that their author has not signed like that.
    pub forged: u64,
    /// Numbers that are missing without a reason.
    pub missing: u64,
    /// Operations that name another one as the one before them than the one that is there.
    pub broken: u64,
}

impl Audit {
    /// Whether everything is as it should be.
    #[must_use]
    pub const fn is_whole(&self) -> bool {
        self.forged == 0 && self.missing == 0 && self.broken == 0
    }
}

/// What is known about numbers whose operations are not here.
#[derive(Debug, Default)]
struct Dug {
    /// Operations that nobody keeps any more.
    gone: i64,
    /// Numbers that their author has never used, as far as anybody knows.
    left_out: i64,
    /// The fingerprint of the last one.
    end: Option<OpId>,
}

/// Whether an operation names the one before it, if that is known.
fn fits(op: &Op, before: Option<OpId>) -> bool {
    match (op.links(), before) {
        (Some(links), Some(before)) => links.previous == Some(before),
        // Versions before 0.4.0 did not name anything.
        _ => true,
    }
}

impl Store {
    /// Checks every signature and every link of a conversation. For a long one, that takes a
    /// few seconds, so it should not happen where somebody waits for it.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn audit(&self, conversation: ConversationId) -> Result<Audit> {
        let mut audit = Audit::default();
        let Some(row) = log::conversation_row(&self.db, conversation)? else {
            return Ok(audit);
        };
        let authors: Vec<(i64, i64)> = self
            .db
            .prepare_cached("SELECT author, seq FROM log WHERE conversation = ?1")?
            .query_map([row], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let mut times: HashMap<OpId, Timestamp> = HashMap::new();
        let mut named: Vec<(OpId, Timestamp)> = Vec::new();
        for (author, newest) in authors {
            let place = Place {
                conversation: row,
                author,
            };
            let mut statement = self.db.prepare_cached(&format!(
                "SELECT {} FROM op JOIN peer ON peer.n = op.author
                 WHERE conversation = ?1 AND author = ?2 AND seq > ?3 ORDER BY seq LIMIT ?4",
                Stored::COLUMNS
            ))?;
            // The number and fingerprint of the one before.
            let mut before: (i64, Option<OpId>) = (0, None);
            loop {
                let rows: Vec<Stored> = statement
                    .query_map([row, author, before.0, PART], |row| {
                        Stored::read(conversation, row)
                    })?
                    .collect::<Result<_, _>>()?;
                if rows.is_empty() {
                    break;
                }
                // Those without a content cannot be checked.
                let signed: Vec<Option<SignedOp>> =
                    rows.iter().map(Stored::signed).collect::<Result<_>>()?;
                let is_there: Vec<bool> = signed.iter().map(Option::is_some).collect();
                let mut checked = verify_all(signed.into_iter().flatten().collect()).into_iter();
                for (stored, is_there) in rows.iter().zip(is_there) {
                    let seq = stored.header.seq as i64;
                    if seq != before.0 + 1 {
                        let dug = self.dug(place, before.0 + 1, seq - 1)?;
                        audit.gone += dug.gone as u64;
                        audit.missing += (seq - before.0 - 1 - dug.gone - dug.left_out) as u64;
                        before.1 = dug.end;
                    }
                    if is_there {
                        let op = checked.next().and_then(Result::ok);
                        match op.filter(|op| op.id() == stored.id) {
                            Some(op) => {
                                audit.checked += 1;
                                audit.broken += u64::from(!fits(&op, before.1));
                                let seen = op.links().into_iter().flat_map(|links| &links.seen);
                                named.extend(seen.map(|id| (*id, op.header().time)));
                            }
                            None => audit.forged += 1,
                        }
                    } else {
                        audit.gone += 1;
                    }
                    times.insert(stored.id, stored.header.time);
                    before = (seq, Some(stored.id));
                }
            }
            audit.missing += (newest - before.0).max(0) as u64;
        }
        // Whatever somebody had seen must be older than what they wrote then.
        let backdated: HashSet<OpId> = named
            .into_iter()
            .filter(|(id, time)| times.get(id).is_some_and(|seen| seen >= time))
            .map(|(id, _)| id)
            .collect();
        audit.broken += backdated.len() as u64;
        Ok(audit)
    }

    /// What is known about these numbers.
    fn dug(&self, place: Place, first: i64, last: i64) -> Result<Dug> {
        let mut dug = Dug::default();
        let mut next = first;
        while next <= last {
            let Some(Hole {
                last: until, id, ..
            }) = log::hole_at(&self.db, place, next)?
            else {
                next += 1;
                dug.end = None;
                continue;
            };
            let count = until.min(last) - next + 1;
            if id == LEFT_OUT {
                dug.left_out += count;
            } else {
                dug.gone += count;
            }
            next = until + 1;
            dug.end = (id != OpId::from_bytes([0; 16])).then_some(id);
        }
        Ok(dug)
    }
}
