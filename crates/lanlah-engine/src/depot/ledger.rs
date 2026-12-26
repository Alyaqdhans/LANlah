//! Notes what moves between this computer and others, for whoever wants to watch.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lanlah_wire::id::PeerId;
use tokio::time::Instant;

use super::{SMOOTH, TELL};
use crate::event::Handover;

/// Which way something goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Course {
    /// From somebody to this computer.
    Here,
    /// From this computer to somebody.
    There,
}

/// What goes between this computer and one person in one direction.
#[derive(Debug, Default)]
struct Account {
    /// Bytes so far.
    bytes: u64,
    /// What is on its way, by the number of the question.
    rows: BTreeMap<u64, Range<u64>>,
    /// Bytes that had come at some time, for the speed.
    before: Option<(Instant, u64)>,
    speed: f64,
}

impl Account {
    /// Looks how fast it goes. When nobody has watched for a while, it takes a moment to
    /// find out.
    fn measure(&mut self, now: Instant) {
        let (since, before) = *self.before.get_or_insert((now, self.bytes));
        let time = now.duration_since(since);
        if time < TELL / 2 {
            return;
        }
        self.before = Some((now, self.bytes));
        if time > SMOOTH {
            self.speed = 0.0;
            return;
        }
        let speed = (self.bytes - before) as f64 / time.as_secs_f64();
        self.speed = if self.speed == 0.0 {
            speed
        } else if self.rows.is_empty() && speed == 0.0 {
            // It is over, and does not have to fade away.
            0.0
        } else {
            let share = time.as_secs_f64() / SMOOTH.as_secs_f64();
            self.speed + (speed - self.speed) * share
        };
    }

    /// Everything about it. Rows that belong together become one.
    fn read(&self) -> Handover {
        let mut rows: Vec<Range<u64>> = self.rows.values().cloned().collect();
        rows.retain(|row| !row.is_empty());
        rows.sort_unstable_by_key(|row| row.start);
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(rows.len());
        for row in rows {
            match merged.last_mut() {
                Some((first, count)) if *first + *count >= row.start => {
                    *count = (*count).max(row.end - *first);
                }
                _ => merged.push((row.start, row.end - row.start)),
            }
        }
        Handover {
            bytes: self.bytes,
            speed: self.speed as u64,
            rows: merged,
        }
    }
}

#[derive(Debug, Default)]
struct Book {
    accounts: HashMap<(PeerId, Course), Account>,
    /// The number of the next row.
    number: u64,
    /// Since when the file is being fetched, and for how long it was before.
    since: Option<Instant>,
    spent: Duration,
}

/// What has moved of one file since LANlah was started.
#[derive(Debug, Default)]
pub(crate) struct Ledger(Mutex<Book>);

impl Ledger {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that parts are on their way for as long as the passage exists.
    pub(crate) fn note(
        self: &Arc<Self>,
        peer: PeerId,
        course: Course,
        parts: Range<u64>,
    ) -> Passage {
        let mut book = self.book();
        let number = book.number;
        book.number += 1;
        let account = book.accounts.entry((peer, course)).or_default();
        account.rows.insert(number, parts);
        drop(book);
        Passage {
            ledger: Arc::clone(self),
            key: (peer, course),
            number,
        }
    }

    /// The file is being fetched from now on, or not any more.
    pub(crate) fn fetch(&self, is_fetched: bool) {
        let mut book = self.book();
        if is_fetched {
            book.since.get_or_insert_with(Instant::now);
        } else if let Some(since) = book.since.take() {
            book.spent += since.elapsed();
        }
    }

    /// For how long the file has been fetched.
    pub(crate) fn spent(&self) -> Duration {
        let book = self.book();
        let since = book.since.map_or(Duration::ZERO, |since| since.elapsed());
        book.spent + since
    }

    /// Whether anything moves at the moment.
    pub(crate) fn is_busy(&self) -> bool {
        let book = self.book();
        let mut accounts = book.accounts.values();
        book.since.is_some() || accounts.any(|a| !a.rows.is_empty() || a.speed > 0.0)
    }

    /// Looks how fast everything goes. Do this a few times a second while somebody watches.
    pub(crate) fn measure(&self) {
        let now = Instant::now();
        let mut book = self.book();
        book.accounts.values_mut().for_each(|a| a.measure(now));
    }

    /// Everybody something has come from or gone to.
    pub(crate) fn people(&self) -> Vec<PeerId> {
        self.book().accounts.keys().map(|(peer, _)| *peer).collect()
    }

    /// What has come from somebody, or gone to them.
    pub(crate) fn read(&self, peer: PeerId, course: Course) -> Handover {
        let book = self.book();
        let account = book.accounts.get(&(peer, course));
        account.map(Account::read).unwrap_or_default()
    }
}

/// Parts on their way.
#[derive(Debug)]
pub(crate) struct Passage {
    ledger: Arc<Ledger>,
    key: (PeerId, Course),
    number: u64,
}

impl Passage {
    fn with(&self, change: impl FnOnce(&mut Account)) {
        if let Some(account) = self.ledger.book().accounts.get_mut(&self.key) {
            change(account);
        }
    }

    /// So many bytes have made it.
    pub(crate) fn add(&self, bytes: usize) {
        self.with(|account| account.bytes += bytes as u64);
    }

    /// The first part that was still on its way has made it completely.
    pub(crate) fn arrived(&self) {
        self.with(|account| {
            if let Some(row) = account.rows.get_mut(&self.number) {
                row.start = (row.start + 1).min(row.end);
            }
        });
    }
}

impl Drop for Passage {
    fn drop(&mut self) {
        self.with(|account| {
            account.rows.remove(&self.number);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANNA: PeerId = PeerId::from_bytes([1; 32]);
    const PETER: PeerId = PeerId::from_bytes([2; 32]);

    #[tokio::test(start_paused = true)]
    async fn it_knows_what_moves_and_how_fast() {
        let ledger = Arc::new(Ledger::default());
        assert!(!ledger.is_busy());
        ledger.fetch(true);
        let first = ledger.note(ANNA, Course::Here, 10..14);
        let second = ledger.note(ANNA, Course::Here, 14..20);
        let there = ledger.note(PETER, Course::There, 3..4);
        assert_eq!(ledger.read(ANNA, Course::Here).rows, [(10, 10)]);
        assert_eq!(ledger.read(ANNA, Course::There), Handover::default());
        ledger.measure();
        for _ in 0..8 {
            tokio::time::sleep(TELL).await;
            first.add(1000);
            ledger.measure();
        }
        first.arrived();
        let gives = ledger.read(ANNA, Course::Here);
        assert_eq!(gives.rows, [(11, 9)]);
        assert_eq!(gives.bytes, 8000);
        assert!((3900..=4100).contains(&gives.speed), "{}", gives.speed);
        drop(first);
        assert_eq!(ledger.read(ANNA, Course::Here).rows, [(14, 6)]);
        drop((second, there));
        tokio::time::sleep(TELL).await;
        ledger.measure();
        ledger.fetch(false);
        assert!(!ledger.is_busy(), "nothing moves any more");
        assert_eq!(ledger.spent(), 9 * TELL);
        // What has moved while nobody watched says nothing about the speed.
        let again = ledger.note(ANNA, Course::Here, 0..1);
        again.add(1_000_000);
        tokio::time::sleep(Duration::from_secs(60)).await;
        ledger.measure();
        assert_eq!(ledger.read(ANNA, Course::Here).speed, 0);
        assert_eq!(ledger.spent(), 9 * TELL);
    }
}
