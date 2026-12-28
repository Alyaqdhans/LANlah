//! Keeps what is heard of a show together with what is seen.
//!
//! Pictures are a lot larger than pieces of sound, so they arrive later, and even more so when
//! people hand them to each other. Sometimes, they are even [held back](super::calm). The sound
//! waits for them.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How far everything looks back.
const WINDOW: Duration = Duration::from_secs(4);
/// How often something may change.
const PAUSE: Duration = Duration::from_millis(500);
/// Nobody notices when something is heard so many seconds before it is seen.
const UNNOTICED: f64 = 0.045;
/// The sound waits for so many seconds at most, in addition to those for which the pictures are
/// held back.
const MOST: f64 = 0.4;
/// It waits longer as soon as so many seconds are missing, and less if it is so many too long.
const SHORT: f64 = 0.015;
const LONG: f64 = 0.06;
/// The share of the pictures that should be there by the time their sound is played.
const MOSTLY: f64 = 0.9;
/// The times of the sound begin again after so many seconds.
const AGAIN: f64 = 4_294_967_296.0 / 48_000.0;

/// When something arrived, and how many seconds later than it was made. As the clocks of two
/// computers have nothing to do with each other, that only says something about two such numbers.
type Late = (Instant, f64);

/// How much later pictures arrive than the sound that belongs to them.
#[derive(Debug)]
pub(super) struct Lag {
    start: Instant,
    pictures: VecDeque<Late>,
    sounds: VecDeque<Late>,
    /// For how many seconds the pictures are held back.
    hold: f64,
    /// For how many seconds the sound waits, and when that was looked at last.
    wait: f64,
    looked: Instant,
}

/// Adds something that has just arrived, and forgets what is too old.
fn note(late: &mut VecDeque<Late>, now: Instant, start: Instant, made: f64) {
    let arrived = now.saturating_duration_since(start).as_secs_f64();
    late.push_back((now, arrived - made));
    let is_old = |time: Instant| now.saturating_duration_since(time) > WINDOW;
    while late.front().is_some_and(|(time, _)| is_old(*time)) {
        late.pop_front();
    }
}

/// How late so many of them are at most.
fn usual(late: &VecDeque<Late>, share: f64) -> Option<f64> {
    let mut late: Vec<f64> = late.iter().map(|(_, late)| *late).collect();
    late.sort_by(f64::total_cmp);
    let place = (late.len() as f64 * share) as usize;
    late.get(place.min(late.len().saturating_sub(1))).copied()
}

impl Lag {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            start: now,
            pictures: VecDeque::new(),
            sounds: VecDeque::new(),
            hold: 0.0,
            wait: 0.0,
            looked: now,
        }
    }

    /// A picture is there that was made at this time of the show.
    pub(super) fn picture(&mut self, now: Instant, made: Duration) {
        note(&mut self.pictures, now, self.start, made.as_secs_f64());
    }

    /// The same for a piece of sound. Its time is counted in samples.
    pub(super) fn sound(&mut self, now: Instant, samples: u32) {
        let made = f64::from(samples) / 48_000.0;
        note(&mut self.sounds, now, self.start, made);
    }

    /// From now on, the pictures are held back for so long.
    pub(super) fn set_hold(&mut self, hold: Duration) {
        self.hold = hold.as_secs_f64();
    }

    /// For how long the sound waits.
    pub(super) fn wait(&self) -> Duration {
        Duration::from_secs_f64(self.wait)
    }

    /// Finds out whether the sound should wait for another time from now on.
    pub(super) fn look(&mut self, now: Instant) -> Option<Duration> {
        if now.saturating_duration_since(self.looked) < PAUSE {
            return None;
        }
        self.looked = now;
        let (pictures, sounds) = (usual(&self.pictures, MOSTLY)?, usual(&self.sounds, 0.5)?);
        // Whatever is held back is seen when the quickest one would be seen, and so much later.
        let quickest = usual(&self.pictures, 0.0)?;
        let later = pictures.max(quickest + self.hold) - sounds;
        let later = later - AGAIN * (later / AGAIN).round();
        let wait = if later < UNNOTICED {
            0.0
        } else {
            later.min(MOST + self.hold)
        };
        if wait > self.wait + SHORT || wait < self.wait - LONG || wait == 0.0 && self.wait > 0.0 {
            self.wait = wait;
            return Some(self.wait());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets a show go on for so many seconds. Pictures need so many milliseconds, and sound 15.
    /// Returns every time that the sound was told to wait for.
    fn run(lag: &mut Lag, from: Instant, seconds: u32, late: impl Fn(u32) -> u64) -> Vec<u64> {
        let mut changes = Vec::new();
        for tick in 0..seconds * 50 {
            let made = Duration::from_millis(20) * tick;
            let at = |late| from + made + Duration::from_millis(late);
            let made = made + from.duration_since(lag.start);
            // The clock of the sound has begun again a moment ago.
            let samples = (made.as_secs_f64() * 48_000.0) as u32;
            lag.sound(at(15), samples.wrapping_add(u32::MAX / 2 + 1));
            lag.picture(at(late(tick)), made + Duration::from_secs_f64(AGAIN / 2.0));
            changes.extend(lag.look(at(15)).map(|wait| wait.as_millis() as u64));
        }
        changes
    }

    #[test]
    fn the_sound_waits_for_the_pictures() {
        let start = Instant::now();
        let mut lag = Lag::new(start);
        let later = |seconds| start + Duration::from_secs(seconds);
        // Nobody notices that.
        assert_eq!(run(&mut lag, start, 5, |_| 45), [0; 0]);
        // Some pictures are a lot later than others.
        let late = |tick| if tick % 20 == 0 { 300 } else { 95 };
        let changes = run(&mut lag, later(5), 10, late);
        assert!(changes.last().is_some_and(|wait| (75..85).contains(wait)));
        assert!(changes.len() < 3, "{changes:?}");
        // A little less does not matter.
        assert_eq!(run(&mut lag, later(15), 6, |_| 70), [0; 0]);
        assert!(lag.wait() > Duration::from_millis(70));
        assert_eq!(run(&mut lag, later(21), 6, |_| 30), [0]);
        // It is not held back for ever.
        let changes = run(&mut lag, later(27), 6, |_| 5000);
        assert_eq!(changes.last(), Some(&400));
        // When the pictures are held back, the sound is as well.
        lag.set_hold(Duration::from_millis(900));
        let changes = run(&mut lag, later(33), 12, |tick| {
            u64::from(tick % 3) * 40 + 25
        });
        assert_eq!(changes.last(), Some(&910));
        lag.set_hold(Duration::ZERO);
        assert!(run(&mut lag, later(45), 6, |_| 25).contains(&0));
    }
}
