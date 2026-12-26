//! What time it is, and what follows if the clock of somebody is wrong.

use std::collections::HashSet;
use std::time::Duration;

use lanlah_store::StoreError;
use lanlah_wire::clock::DRIFT;
use lanlah_wire::id::PeerId;
use lanlah_wire::op::Timestamp;
use tokio::time::Instant;

use super::Actor;
use crate::{Event, Notice};

/// How often the clock is looked at while nothing else happens.
const WATCH_EVERY: Duration = Duration::from_secs(10);
/// If the clock of somebody is off by this much more or less than before, in milliseconds,
/// the interface hears about it.
const NEWS: u64 = 1_000;
/// If two clocks disagree, somebody who can decide that may only be about to connect.
const WAIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 15 });

/// What the user has been told about clocks.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// How far their own one is ahead.
    own: Option<i64>,
    /// Whose clock says something else without anybody knowing who is right.
    others: HashSet<PeerId>,
    /// When there will be somebody to tell the user about.
    due: Option<Instant>,
}

impl Told {
    /// When something has to be told that nobody could decide until then.
    pub(super) const fn wake(&self) -> Option<Instant> {
        self.due
    }
}

impl Actor {
    /// Goes on with what was known about the clock when LANlah was closed.
    pub(super) fn correct_first(&mut self) -> Result<(), StoreError> {
        // That does not have to be told again.
        self.told.own = (self.clock.shift() != 0).then(|| -self.clock.shift());
        self.store.correct_dates().map(drop)
    }

    /// Looks whether somebody has set the clock of this computer.
    pub(super) fn watch_clock(&mut self) -> Result<(), StoreError> {
        let now = Instant::now();
        self.watch = now + WATCH_EVERY;
        let has_leapt = self.clocks.look();
        if has_leapt || self.told.due.is_some_and(|due| due <= now) {
            self.settle(has_leapt)?;
        }
        Ok(())
    }

    /// Whoever has just become part of something that the user takes part in counts as well.
    pub(super) fn consider_clocks(&mut self) -> Result<(), StoreError> {
        if self.clock.is_sure() || self.clocks.others().next().is_none() {
            return Ok(());
        }
        self.settle_clock()
    }

    /// Finds out what time it is, and puts everything right that depends on it. Only people
    /// count with whom the user has something to do.
    pub(super) fn settle_clock(&mut self) -> Result<(), StoreError> {
        self.settle(false)
    }

    fn settle(&mut self, has_leapt: bool) -> Result<(), StoreError> {
        let state = |actor: &Self| (actor.clock.shift(), actor.clock.is_sure());
        let (before, was_proven) = (state(self), self.clocks.is_proven());
        let mut counted = HashSet::new();
        for (peer, _) in self.clocks.others() {
            if !self.store.shared_with(peer)?.is_empty() {
                counted.insert(peer);
            }
        }
        self.clocks.judge(|peer| counted.contains(&peer));
        if !self.settings.network.common_time {
            // Then the user knows best.
            self.clock.set(0, true);
        }
        if has_leapt || self.clocks.is_proven() != was_proven {
            self.tell_everybody(&self.clocks.own());
        }
        if state(self) != before {
            tracing::info!(
                shift = self.clock.shift(),
                is_sure = self.clock.is_sure(),
                "the clock was judged"
            );
            self.store.note_clock(self.clocks.note())?;
            self.correct_dates()?;
        }
        self.warn_of_clocks(&counted);
        self.show_clocks();
        Ok(())
    }

    /// Whatever seems to come from the future was written by somebody whose clock is wrong.
    fn correct_dates(&mut self) -> Result<(), StoreError> {
        for conversation in self.store.correct_dates()? {
            self.show_conversation(conversation)?;
            self.emit(Event::Reload(conversation));
        }
        Ok(())
    }

    /// Tells the user if their clock is wrong, or if somebody's is and nobody knows whose.
    fn warn_of_clocks(&mut self, counted: &HashSet<PeerId>) {
        let is_near = |ahead: i64| ahead.unsigned_abs() <= DRIFT.as_millis() as u64;
        let ahead = -self.clock.shift();
        let others: Vec<(PeerId, i64)> = self.clocks.others().collect();
        let mut others = others
            .into_iter()
            .filter(|(peer, _)| counted.contains(peer));
        if self.clock.is_sure() {
            self.told.others.clear();
            self.told.due = None;
            if ahead == 0 {
                self.told.own = None;
            } else if !self.told.own.is_some_and(|told| is_near(told - ahead))
                && others.any(|(_, ahead)| is_near(ahead))
            {
                self.told.own = Some(ahead);
                self.emit(Event::Notice(Notice::ClockWrong(ahead)));
            }
            return;
        }
        let is_news =
            |(peer, ahead): &(PeerId, i64)| !is_near(*ahead) && !self.told.others.contains(peer);
        let news: Vec<(PeerId, i64)> = others.filter(is_news).collect();
        if news.is_empty() {
            self.told.due = None;
            return;
        }
        let now = Instant::now();
        if *self.told.due.get_or_insert(now + WAIT) > now {
            return;
        }
        self.told.due = None;
        for (peer, ahead) in news {
            self.told.others.insert(peer);
            self.emit(Event::Notice(Notice::ClocksDiffer(peer, ahead)));
        }
    }

    /// Tells the interface how far everybody's clock is ahead.
    fn show_clocks(&mut self) {
        let others: Vec<(PeerId, i64)> = self.clocks.others().collect();
        for (peer, ahead) in others {
            let person = self.person(peer);
            let is_known = person
                .ahead
                .is_some_and(|known| known.abs_diff(ahead) < NEWS);
            if !is_known {
                person.ahead = Some(ahead);
                self.show_person(peer);
            }
        }
    }

    /// The time that decides what is old enough to be forgotten. If the clock of this computer
    /// and those of others disagree, nobody may lose anything because of it.
    pub(super) fn earliest_now(&self) -> Timestamp {
        self.clock.now().min(self.clock.own())
    }
}
