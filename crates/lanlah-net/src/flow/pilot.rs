//! Decides how much a stream may send.
//!
//! A stream is encoded once for everybody who watches it, so it has to suit the
//! viewer with the least room. The connections say how much they can take, and
//! what has not left yet says whether that was too much.

use std::time::{Duration, Instant};

use super::Backlog;

/// How much of the room is used. The rest is for voices, for packets that have
/// to be sent again, and for pictures that turn out larger than planned.
const SHARE: f64 = 0.8;
const SHARE_CALM: f64 = 0.95;
/// What is waiting should have left after this many seconds.
const CATCH_UP: f64 = 0.25;
/// How much faster a stream may become in a second.
const CLIMB: f64 = 3.0;
/// How much slower it becomes at once at most.
const FALL: f64 = 0.5;
/// Bits per second below which nothing can be recognised any more. On a line that carries less,
/// there is a picture now and then.
const LEAST: f64 = 60_000.0;
/// Bits per second in the beginning, if nobody knows yet what the line can carry. The first
/// picture is a large one. If it is good as well, a slow line needs seconds for it. A coarse one
/// is there at once, and good after half a second.
const FIRST: f64 = 400_000.0;
/// The same for everybody nearby together. Any wireless network can carry that, and a few people
/// have good pictures at once. If a whole class watches, they get good within a second. With good
/// ones for all of them from the beginning, hardly any would arrive in that time.
const FIRST_NEARBY: f64 = 40e6;
/// Nobody waits for somebody who is this far behind, and perhaps they have to skip something.
const LATE: Duration = Duration::from_millis(500);

/// How the connection to somebody who watches is doing.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// How many bytes per second it can take.
    pub rate: f64,
    /// What has not left yet.
    pub backlog: Backlog,
    /// For how long they hold everything back. So much later may something arrive.
    pub wait: Duration,
}

impl View {
    /// Whether something has been waiting for a long time.
    #[must_use]
    pub fn is_late(&self) -> bool {
        self.backlog.age > LATE + self.wait
    }

    /// Whether they will not catch up. Everything that waits should be dropped then, and they
    /// need a `fresh` picture of about this many bytes that does not build on it. As long as
    /// not much more than that is waiting, the rest is there sooner. That may be a picture like
    /// that itself, which takes its time on a slow line.
    #[must_use]
    pub fn is_hopeless(&self, fresh: usize) -> bool {
        self.is_late() && self.backlog.bytes > fresh + fresh / 4
    }

    /// The same if the oldest one has to arrive in any case.
    pub(super) fn is_hopeless_after(&self, fresh: usize) -> bool {
        let rest = self.backlog.bytes.saturating_sub(self.backlog.first);
        self.is_late() && rest > fresh + fresh / 4
    }

    /// How many bits per second a stream could have for them if nothing was waiting.
    pub(super) fn capacity(&self) -> f64 {
        // Whoever waits does not notice when something is late, so less has to be left free.
        let wait = self.wait.as_secs_f64().min(1.0);
        8.0 * (SHARE + (SHARE_CALM - SHARE) * wait) * self.rate
    }

    /// How many bits per second a stream may have for them.
    pub(crate) fn room(&self) -> f64 {
        let catch_up = CATCH_UP + self.wait.as_secs_f64() / 2.0;
        self.capacity() - 8.0 * self.backlog.bytes as f64 / catch_up
    }
}

/// Bits per second with which a stream begins for so many viewers, if any of them `is_far` away or
/// all of them are nearby.
pub(super) fn first(count: usize, is_far: bool) -> f64 {
    if is_far {
        FIRST
    } else {
        FIRST_NEARBY / count.max(1) as f64
    }
}

/// Decides how much a stream may send.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pilot {
    rate: f64,
    updated: Option<Instant>,
}

impl Pilot {
    /// Bits per second that the stream may have at the moment.
    pub(crate) const fn rate(&self) -> f64 {
        self.rate
    }

    /// Looks at everybody who watches and returns how many bits per second the
    /// stream may have from now on, but not more than `most`. Everybody needs a certain share of
    /// them. It begins with no more than the [`first`] ones, because only pictures show what gets
    /// there.
    pub(crate) fn steer(
        &mut self,
        now: Instant,
        views: impl IntoIterator<Item = (View, f64)>,
        first: f64,
        most: f64,
    ) -> f64 {
        // Nobody can use more than the best one can take.
        let (mut best, mut room) = (0.0_f64, f64::INFINITY);
        for (view, share) in views {
            best = best.max(view.room());
            room = room.min(view.room() / share);
        }
        if room.is_finite() {
            room = room.min(best);
        }
        let most = if self.updated.is_none() {
            most.min(first)
        } else {
            most
        };
        self.go(now, room, most)
    }

    /// The same if so many bits per second are possible.
    pub(crate) fn go(&mut self, now: Instant, room: f64, most: f64) -> f64 {
        let goal = room.min(most).max(LEAST);
        self.rate = match self.updated.replace(now) {
            // The connections already know roughly what to expect.
            None => goal,
            Some(before) => {
                let seconds = now.saturating_duration_since(before).as_secs_f64();
                let climbed = self.rate * (1.0 + CLIMB * seconds.min(1.0));
                goal.min(climbed).max(self.rate * FALL).min(most.max(LEAST))
            }
        };
        self.rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(megabits: f64, bytes: usize) -> View {
        View {
            rate: megabits * 1e6 / 8.0,
            backlog: Backlog {
                bytes,
                ..Backlog::default()
            },
            wait: Duration::ZERO,
        }
    }

    #[test]
    fn the_slowest_viewer_decides() {
        let now = Instant::now();
        let mut pilot = Pilot::default();
        let rate = pilot.steer(
            now,
            [(view(50.0, 0), 1.0), (view(10.0, 0), 1.0)],
            first(2, false),
            30e6,
        );
        assert!((rate - 8e6).abs() < 1.0, "{rate}");
        // Whoever needs less of it does not hold the others up.
        let views = [(view(20.0, 0), 1.0), (view(10.0, 0), 0.6)];
        let rate = Pilot::default().steer(now, views, first(2, false), 30e6);
        assert!((rate - 8e6 / 0.6).abs() < 1.0, "{rate}");
        let views = [(view(11.0, 0), 1.0), (view(10.0, 0), 0.6)];
        let rate = Pilot::default().steer(now, views, first(2, false), 30e6);
        assert!((rate - 8.8e6).abs() < 1.0, "{rate}");
        // Far away, nobody knows yet how much there is.
        let mut pilot = Pilot::default();
        let rate = pilot.steer(now, [(view(50.0, 0), 1.0)], first(1, true), 30e6);
        assert!((rate - FIRST).abs() < 1.0, "{rate}");
        let later = (1..=15).map(|step| now + Duration::from_millis(100) * step);
        let rates = later.map(|now| pilot.steer(now, [(view(50.0, 0), 1.0)], first(1, true), 30e6));
        assert!(rates.last().unwrap() > 10e6);
        // Nearby, it is good at once for a few. A whole class begins with less, but not for long.
        let class = |pilot: &mut Pilot, count: usize, now| {
            let views = std::iter::repeat_n((view(50.0, 0), 1.0), count);
            pilot.steer(now, views, first(count, false), 12e6)
        };
        let (mut few, mut many) = (Pilot::default(), Pilot::default());
        assert!((class(&mut few, 3, now) - 12e6).abs() < 1.0);
        assert!(class(&mut many, 39, now) < 1.1e6);
        let later = (1..=10).map(|step| now + Duration::from_millis(100) * step);
        let rates = later.map(|now| class(&mut many, 39, now));
        assert!((rates.last().unwrap() - 12e6).abs() < 1.0);
        // A wish of the user is never exceeded.
        let rate = Pilot::default().steer(now, [(view(50.0, 0), 1.0)], first(1, false), 6e6);
        assert!((rate - 6e6).abs() < 1.0, "{rate}");
    }

    #[test]
    fn it_climbs_slowly_and_falls_fast() {
        let start = Instant::now();
        let mut pilot = Pilot::default();
        pilot.steer(start, [(view(5.0, 0), 1.0)], first(1, false), 30e6);
        let soon = start + Duration::from_millis(100);
        let rate = pilot.steer(soon, [(view(100.0, 0), 1.0)], first(1, false), 30e6);
        assert!(rate > 5e6 && rate < 5.5e6, "{rate}");
        let rate = pilot.steer(soon, [(view(100.0, 5_000_000), 1.0)], first(1, false), 30e6);
        assert!(rate < 2.7e6, "{rate}");
        for _ in 0..20 {
            pilot.steer(soon, [(view(0.05, 0), 1.0)], first(1, false), 30e6);
        }
        let rate = pilot.steer(soon, [(view(0.05, 0), 1.0)], first(1, false), 30e6);
        assert!((rate - LEAST).abs() < 1.0, "{rate}");
    }
}
