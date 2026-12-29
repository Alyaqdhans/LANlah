//! When something was written.
//!
//! Every operation has a place in its conversation, which is behind everything that its author
//! had seen. That place looks like a time, and usually it is the one at which it was written.
//! If the clock of somebody is ahead, though, all others have to go behind that, and stay
//! there until the time has come. So the order is always right, but the times would not be.
//!
//! That is why an operation can say in addition when it was written. Whoever has a wrong clock
//! says something wrong there as well. Whatever comes from the future has been written before
//! it arrived, and before anything that follows it.

use lanlah_wire::clock::DRIFT;
use lanlah_wire::id::ConversationId;
use lanlah_wire::op::{Op, Timestamp};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, Scope, Store};

/// When an operation was written, as far as anybody can tell.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Date {
    pub(crate) time: Timestamp,
    /// Whether its author said something that cannot be. Then it was written at this time or
    /// before.
    pub(crate) is_guess: bool,
}

/// What is known about the clock of this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockNote {
    /// What time it was when this was noted.
    pub time: Timestamp,
    /// How many milliseconds have to be added to what the computer says.
    pub shift: i64,
    /// Whether the clock of the computer itself has agreed with those of others.
    pub is_proven: bool,
}

impl Scope<'_> {
    /// Whether nobody can have written something at this time yet. As long as nobody knows
    /// what time it is, everything can be right.
    pub(crate) fn is_to_come(&self, time: Timestamp) -> bool {
        self.is_sure && time.since(self.now) > DRIFT
    }
}

/// Finds out when an operation was written that is about to be applied.
pub(crate) fn find(db: &Connection, scope: &Scope<'_>, op: &Op) -> Result<Date> {
    let said = op.date();
    if !scope.is_to_come(said) {
        return Ok(Date {
            time: said,
            is_guess: false,
        });
    }
    let next: Option<i64> = db
        .prepare_cached(
            "SELECT COALESCE(op.date, op.time) FROM op
             JOIN conversation ON conversation.n = op.conversation
             WHERE conversation.id = ?1 AND op.time > ?2 ORDER BY op.time LIMIT 1",
        )?
        .query_row(
            params![
                op.header().conversation.as_bytes(),
                op.header().time.as_raw() as i64
            ],
            |row| row.get(0),
        )
        .optional()?;
    let next = next.map_or(scope.now, |next| Timestamp::from_raw(next as u64));
    Ok(Date {
        time: next.min(scope.now),
        is_guess: true,
    })
}

/// An operation has arrived that knows when it was written, although its place says something
/// else. Whatever stands before it cannot have been written later. Returns whether that is
/// news about anything.
pub(crate) fn narrow(db: &Connection, conversation: i64, op: &Op) -> Result<bool> {
    let (place, date) = (op.header().time.as_raw() as i64, op.date().as_raw() as i64);
    let first: Option<i64> = db
        .prepare_cached(
            "SELECT time FROM op WHERE conversation = ?1 AND is_guess = 1 AND time < ?2
                 AND date > ?3
             ORDER BY time LIMIT 1",
        )?
        .query_row([conversation, place, date], |row| row.get(0))
        .optional()?;
    let Some(first) = first else {
        return Ok(false);
    };
    // Nor was it written before what comes first. That way, nobody can make others believe
    // that something is old enough to be forgotten.
    let before: Option<i64> = db
        .prepare_cached(
            "SELECT COALESCE(date, time) FROM op WHERE conversation = ?1 AND time < ?2
             ORDER BY time DESC LIMIT 1",
        )?
        .query_row([conversation, first], |row| row.get(0))
        .optional()?;
    db.prepare_cached(
        "UPDATE op SET date = ?3 WHERE conversation = ?1 AND is_guess = 1 AND time < ?2
             AND date > ?3",
    )?
    .execute([conversation, place, date.max(before.unwrap_or(0))])?;
    Ok(true)
}

impl Store {
    /// Puts right what seems to come from the future. That is only possible once it is known
    /// what time it is, and has to happen again whenever something new is found out about that.
    /// Returns the conversations in which something has changed.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn correct_dates(&mut self) -> Result<Vec<ConversationId>> {
        if !self.clock.is_sure() {
            return Ok(Vec::new());
        }
        let time = self.clock.now();
        let now = time.as_raw() as i64;
        let limit = time.shifted(DRIFT.as_millis() as i64).as_raw() as i64;
        let tx = self.db.transaction()?;
        let ahead: Vec<(i64, [u8; 16])> = tx
            .prepare_cached(
                "SELECT n, id FROM conversation WHERE MAX(latest, active, created) > ?1",
            )?
            .query_map([limit], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let mut corrected = Vec::new();
        for (conversation, id) in ahead {
            let ops: Vec<(i64, i64)> = tx
                .prepare_cached(
                    "SELECT n, COALESCE(date, time) FROM op WHERE conversation = ?1 AND time > ?2
                     ORDER BY time DESC",
                )?
                .query_map([conversation, limit], |row| row.try_into())?
                .collect::<Result<_, _>>()?;
            let mut next = now;
            let mut has_changed = false;
            for (op, date) in ops {
                if date > limit {
                    tx.prepare_cached("UPDATE op SET date = ?2, is_guess = 1 WHERE n = ?1")?
                        .execute([op, next])?;
                    has_changed = true;
                } else {
                    next = next.min(date);
                }
            }
            tx.prepare_cached(
                "UPDATE conversation SET active = MIN(active, ?2), created = MIN(created, ?2)
                 WHERE n = ?1",
            )?
            .execute([conversation, now])?;
            if has_changed {
                corrected.push(ConversationId::from_bytes(id));
            }
        }
        tx.commit()?;
        Ok(corrected)
    }

    /// What was noted about the clock of this computer.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn clock_note(&self) -> Result<Option<ClockNote>> {
        Ok(self
            .db
            .query_row("SELECT time, shift, is_proven FROM clock", [], |row| {
                Ok(ClockNote {
                    time: Timestamp::from_raw(row.get::<_, i64>(0)? as u64),
                    shift: row.get(1)?,
                    is_proven: row.get(2)?,
                })
            })
            .optional()?)
    }

    /// Notes what is known about the clock of this computer, or that nothing is.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn note_clock(&mut self, note: Option<ClockNote>) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM clock", [])?;
        if let Some(note) = note {
            tx.execute(
                "INSERT INTO clock (time, shift, is_proven) VALUES (?1, ?2, ?3)",
                params![note.time.as_raw() as i64, note.shift, note.is_proven],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
