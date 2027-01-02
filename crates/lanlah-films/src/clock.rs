//! What time it is in a film.

use std::time::{Duration, Instant};

/// If the sound says something else than the clock by more than this, the clock is set anew.
/// Otherwise it only goes a little faster or slower, and nobody sees that.
const LEAP: i64 = 80_000;
/// Which part of a difference is made up for at once.
const PART: i64 = 20;
/// The sound is heard in blocks of ten milliseconds. Whoever has not heard a new one for this long
/// hears nothing any more.
pub(crate) const SILENT: Duration = Duration::from_millis(60);

/// A clock that can stand still. Times are in microseconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    /// What it has said at some moment, and when that was, if it is running.
    said: i64,
    since: Option<Instant>,
}

impl Clock {
    /// One that stands at a time.
    pub(crate) const fn at(time: i64) -> Self {
        Self {
            said: time,
            since: None,
        }
    }

    pub(crate) fn now(&self, now: Instant) -> i64 {
        let passed = self
            .since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        self.said + passed.as_micros() as i64
    }

    pub(crate) const fn is_running(&self) -> bool {
        self.since.is_some()
    }

    pub(crate) fn run(&mut self, now: Instant) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }

    pub(crate) fn stop(&mut self, now: Instant) {
        *self = Self::at(self.now(now));
    }

    /// The sound has come so far. Pictures have to follow that, because everybody notices when
    /// sound is stretched, and nobody when a picture is a few milliseconds late.
    pub(crate) fn follow(&mut self, now: Instant, heard: i64) {
        if !self.is_running() {
            return;
        }
        let own = self.now(now);
        let difference = heard - own;
        let said = if difference.abs() > LEAP {
            heard
        } else {
            own + difference / PART
        };
        *self = Self {
            said,
            since: Some(now),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn it_stands_still_and_goes_on() {
        let start = Instant::now();
        let mut clock = Clock::at(5_000);
        assert_eq!(clock.now(after(start, 100)), 5_000);
        clock.run(start);
        // To start it again changes nothing.
        clock.run(after(start, 50));
        assert_eq!(clock.now(after(start, 100)), 105_000);
        clock.stop(after(start, 200));
        assert_eq!(clock.now(after(start, 900)), 205_000);
    }

    #[test]
    fn it_follows_the_sound_without_a_leap() {
        let start = Instant::now();
        let mut clock = Clock::at(0);
        clock.run(start);
        // The sound is 30 ms behind, and its blocks come unevenly.
        let mut before = 0;
        for step in 1..400_u64 {
            let now = after(start, step * 10);
            let uneven = if step % 3 == 0 { 4_000 } else { 0 };
            clock.follow(now, step as i64 * 10_000 - 30_000 - uneven);
            let said = clock.now(now);
            assert!(said > before, "it never goes back");
            assert!(said - before < 12_000, "and never leaps");
            before = said;
        }
        assert!((before - 3_990_000 + 31_300).abs() < 2_000, "{before}");
        // Far away from it, it does.
        clock.follow(after(start, 4_000), 9_000_000);
        assert_eq!(clock.now(after(start, 4_000)), 9_000_000);
    }
}
