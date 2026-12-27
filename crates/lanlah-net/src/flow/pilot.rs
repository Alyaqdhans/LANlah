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
/// What is waiting should have left after this many seconds.
const CATCH_UP: f64 = 0.25;
/// How much faster a stream may become in a second.
const CLIMB: f64 = 3.0;
/// How much slower it becomes at once at most.
const FALL: f64 = 0.5;
/// Bits per second below which nothing can be recognised any more.
const LEAST: f64 = 200_000.0;
/// Somebody who is this far behind has to skip something.
const HOPELESS: Duration = Duration::from_millis(500);

/// How the connection to somebody who watches is doing.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// How many bytes per second it can take.
    pub rate: f64,
    /// What has not left yet.
    pub backlog: Backlog,
}

impl View {
    /// Whether they will not catch up. Everything that waits should be dropped,
    /// and they need a picture that does not build on any other.
    #[must_use]
    pub fn is_hopeless(&self) -> bool {
        self.backlog.age > HOPELESS
    }

    /// How many bits per second a stream may have for them.
    fn room(&self) -> f64 {
        8.0 * (SHARE * self.rate - self.backlog.bytes as f64 / CATCH_UP)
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
    /// stream may have from now on, but not more than `most`.
    pub(crate) fn steer(
        &mut self,
        now: Instant,
        views: impl IntoIterator<Item = View>,
        most: f64,
    ) -> f64 {
        let room = views
            .into_iter()
            .map(|view| view.room())
            .fold(f64::INFINITY, f64::min);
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
                age: Duration::ZERO,
            },
        }
    }

    #[test]
    fn the_slowest_viewer_decides() {
        let now = Instant::now();
        let mut pilot = Pilot::default();
        let rate = pilot.steer(now, [view(50.0, 0), view(10.0, 0)], 30e6);
        assert!((rate - 8e6).abs() < 1.0, "{rate}");
        // A wish of the user is never exceeded.
        let rate = Pilot::default().steer(now, [view(50.0, 0)], 6e6);
        assert!((rate - 6e6).abs() < 1.0, "{rate}");
    }

    #[test]
    fn it_climbs_slowly_and_falls_fast() {
        let start = Instant::now();
        let mut pilot = Pilot::default();
        pilot.steer(start, [view(5.0, 0)], 30e6);
        let soon = start + Duration::from_millis(100);
        let rate = pilot.steer(soon, [view(100.0, 0)], 30e6);
        assert!(rate > 5e6 && rate < 5.5e6, "{rate}");
        let rate = pilot.steer(soon, [view(100.0, 5_000_000)], 30e6);
        assert!(rate < 2.7e6, "{rate}");
        for _ in 0..20 {
            pilot.steer(soon, [view(0.1, 0)], 30e6);
        }
        let rate = pilot.steer(soon, [view(0.1, 0)], 30e6);
        assert!((rate - LEAST).abs() < 1.0, "{rate}");
    }
}
