//! What has happened on a connection lately, second by second.
//!
//! It is written down as packets come and go. That costs next to nothing, and whoever looks
//! later still sees what was before.

use std::collections::VecDeque;
use std::iter::Sum;
use std::ops::{Add, AddAssign};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Seconds that are remembered.
const MEMORY: usize = 300;
/// Seconds over which the traffic is averaged.
const RECENT: usize = 3;
/// Trips that seem to take less than this are mistakes of the clock.
const LEAST: Duration = Duration::from_micros(1);

/// Bytes, by what they are for. Without what packets need besides their content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// Voices and the sound of shows.
    pub sound: u64,
    /// Pictures of shows.
    pub pictures: u64,
    /// Everything that is written.
    pub messages: u64,
    /// Files.
    pub files: u64,
    /// What is handed on for others. Nobody knows what it is.
    pub passed: u64,
}

impl Traffic {
    /// All of them.
    #[must_use]
    pub const fn sum(&self) -> u64 {
        self.sound + self.pictures + self.messages + self.files + self.passed
    }
}

impl Add for Traffic {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            sound: self.sound + rhs.sound,
            pictures: self.pictures + rhs.pictures,
            messages: self.messages + rhs.messages,
            files: self.files + rhs.files,
            passed: self.passed + rhs.passed,
        }
    }
}

impl AddAssign for Traffic {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sum for Traffic {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        iter.fold(Self::default(), Self::add)
    }
}

/// What happened in one second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Second {
    /// Trips there and back that ended in it, and how long all of them took together.
    trips: u32,
    time: Duration,
    /// How long the slowest one took.
    worst: Duration,
    /// Bytes that have arrived on the other side.
    delivered: u64,
    /// Bytes that got lost.
    lost: u64,
    /// What was sent.
    pub up: Traffic,
    /// What was received.
    pub down: Traffic,
}

impl Second {
    /// One in which packets took `usual` there and back, the slowest one `worst`, and in which
    /// so many bytes were delivered and lost.
    #[must_use]
    pub fn measured(usual: Duration, worst: Duration, delivered: u64, lost: u64) -> Self {
        Self {
            trips: 1,
            time: usual,
            worst,
            delivered,
            lost,
            ..Self::default()
        }
    }

    /// How long a packet took there and back on average. Nothing if there was none.
    #[must_use]
    pub fn round_trip(&self) -> Option<Duration> {
        (self.trips > 0).then(|| self.time / self.trips)
    }

    /// How long the slowest packet took there and back.
    #[must_use]
    pub const fn worst(&self) -> Duration {
        self.worst
    }

    /// Share of everything sent that got lost, from 0 to 1.
    #[must_use]
    pub fn loss(&self) -> f64 {
        self.lost as f64 / (self.lost + self.delivered).max(1) as f64
    }
}

/// The last seconds of a connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Past {
    /// The oldest one first. The last one is not over yet.
    pub seconds: Vec<Second>,
    /// How much of the last one has passed, from 0 to 1.
    pub passed: f32,
}

/// The last seconds of a connection in a few numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    /// How long a packet takes there and back at the moment. Nothing if that is not known.
    pub now: Option<Duration>,
    /// How long it took on average.
    pub average: Duration,
    /// How far that was off on average.
    pub variation: Duration,
    /// The shortest average of a second.
    pub best: Duration,
    /// How long the slowest packet took.
    pub worst: Duration,
    /// Share of everything sent that got lost, from 0 to 1.
    pub loss: f64,
    /// Bytes per second that are sent at the moment.
    pub up: Traffic,
    /// Bytes per second that are received at the moment.
    pub down: Traffic,
}

impl Past {
    /// Sums up the last `count` seconds.
    #[must_use]
    pub fn summary(&self, count: usize) -> Summary {
        let seconds = &self.seconds[self.seconds.len().saturating_sub(count)..];
        let trips: Vec<Duration> = seconds.iter().filter_map(Second::round_trip).collect();
        let mean = |values: &[Duration]| {
            values.iter().sum::<Duration>() / u32::try_from(values.len()).map_or(1, |n| n.max(1))
        };
        let average = mean(&trips);
        let distances: Vec<_> = trips.iter().map(|trip| trip.abs_diff(average)).collect();
        let total = |bytes: fn(&Second) -> u64| seconds.iter().map(bytes).sum::<u64>();
        let (lost, delivered) = (
            total(|second| second.lost),
            total(|second| second.delivered),
        );

        // The one that is not over yet would make it look like less.
        let whole = seconds.split_last().map_or(&[][..], |(_, whole)| whole);
        let recent = &whole[whole.len().saturating_sub(RECENT)..];
        let rate = |traffic: fn(&Second) -> Traffic| {
            let sum: Traffic = recent.iter().map(traffic).sum();
            let count = recent.len().max(1) as u64;
            Traffic {
                sound: sum.sound / count,
                pictures: sum.pictures / count,
                messages: sum.messages / count,
                files: sum.files / count,
                passed: sum.passed / count,
            }
        };
        Summary {
            now: trips.last().copied(),
            average,
            variation: mean(&distances),
            best: trips.iter().min().copied().unwrap_or_default(),
            worst: seconds.iter().map(Second::worst).max().unwrap_or_default(),
            loss: lost as f64 / (lost + delivered).max(1) as f64,
            up: rate(|second| second.up),
            down: rate(|second| second.down),
        }
    }
}

/// Which way something goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    Up,
    Down,
}

#[derive(Debug)]
struct State {
    /// When the current second began.
    since: Instant,
    /// The oldest one first, the current one last.
    seconds: VecDeque<Second>,
}

impl State {
    /// Goes on to the current second.
    fn go_on(&mut self, now: Instant) {
        let passed = now.saturating_duration_since(self.since).as_secs();
        self.since += Duration::from_secs(passed);
        for _ in 0..passed.min(MEMORY as u64) {
            if self.seconds.len() == MEMORY {
                self.seconds.pop_front();
            }
            self.seconds.push_back(Second::default());
        }
    }
}

/// Remembers the last five minutes of a connection.
#[derive(Debug, Default)]
pub struct Record(Mutex<Option<State>>);

impl Record {
    /// Begins with some seconds that have been imagined, for tests and pictures.
    #[must_use]
    pub fn imagined(seconds: impl IntoIterator<Item = Second>) -> Self {
        Self(Mutex::new(Some(State {
            since: Instant::now(),
            seconds: seconds.into_iter().collect(),
        })))
    }

    fn with<T>(&self, now: Instant, run: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let state = state.get_or_insert_with(|| State {
            since: now,
            seconds: VecDeque::from([Second::default()]),
        });
        state.go_on(now);
        run(state)
    }

    fn note(&self, now: Instant, change: impl FnOnce(&mut Second)) {
        self.with(now, |state| {
            if let Some(second) = state.seconds.back_mut() {
                change(second);
            }
        });
    }

    /// A packet has arrived. `usual` is how long packets take there and back lately, `worst`
    /// how long this one took if that is longer.
    pub(crate) fn arrive(&self, now: Instant, usual: Duration, worst: Duration, bytes: u64) {
        self.note(now, |second| {
            second.delivered += bytes;
            if usual > LEAST {
                second.trips += 1;
                second.time += usual;
                second.worst = second.worst.max(worst);
            }
        });
    }

    /// Something got lost.
    pub(crate) fn lose(&self, now: Instant, bytes: u64) {
        self.note(now, |second| second.lost += bytes);
    }

    /// Something was sent or received.
    pub(crate) fn pass(&self, way: Way, traffic: Traffic) {
        self.note(Instant::now(), |second| match way {
            Way::Up => second.up += traffic,
            Way::Down => second.down += traffic,
        });
    }

    /// The last five minutes, or less if the connection is younger.
    #[must_use]
    pub fn read(&self) -> Past {
        self.read_at(Instant::now())
    }

    fn read_at(&self, now: Instant) -> Past {
        self.with(now, |state| Past {
            seconds: state.seconds.iter().copied().collect(),
            passed: now
                .saturating_duration_since(state.since)
                .as_secs_f32()
                .min(1.0),
        })
    }
}

/// Some sound.
pub(crate) fn sound(bytes: usize) -> Traffic {
    Traffic {
        sound: bytes as u64,
        ..Traffic::default()
    }
}

/// A piece of a picture.
pub(crate) fn pictures(bytes: usize) -> Traffic {
    Traffic {
        pictures: bytes as u64,
        ..Traffic::default()
    }
}

/// Something that was written.
pub(crate) fn messages(bytes: usize) -> Traffic {
    Traffic {
        messages: bytes as u64,
        ..Traffic::default()
    }
}

/// A piece of a file.
pub(crate) fn files(bytes: usize) -> Traffic {
    Traffic {
        files: bytes as u64,
        ..Traffic::default()
    }
}

/// Something that is handed on for others.
pub(crate) fn passed(bytes: usize) -> Traffic {
    Traffic {
        passed: bytes as u64,
        ..Traffic::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn every_second_has_its_own_numbers() {
        let (record, start) = (Record::default(), Instant::now());
        record.arrive(start, ms(20), ms(30), 1000);
        record.arrive(start + ms(500), ms(40), ms(90), 1000);
        record.lose(start + ms(900), 500);
        // Nothing happens for a while.
        record.arrive(start + ms(3100), ms(10), ms(10), 1000);
        let past = record.read_at(start + ms(3250));
        let trips: Vec<_> = past.seconds.iter().map(Second::round_trip).collect();
        assert_eq!(trips, [Some(ms(30)), None, None, Some(ms(10))]);
        assert_eq!(past.seconds[0].worst(), ms(90));
        assert!((past.seconds[0].loss() - 0.2).abs() < 1e-9);
        assert!((past.passed - 0.25).abs() < 0.01, "{}", past.passed);
    }

    #[test]
    fn only_the_last_minutes_are_remembered() {
        let (record, start) = (Record::default(), Instant::now());
        for second in 0..400 {
            let now = start + ms(1000 * second);
            record.arrive(now, ms(second + 1), ms(second + 1), 1);
        }
        let past = record.read_at(start + ms(399_000));
        assert_eq!(past.seconds.len(), MEMORY);
        assert_eq!(past.seconds[0].round_trip(), Some(ms(101)));
        // After a night, nothing of it is left, and that does not take long.
        let past = record.read_at(start + Duration::from_secs(1 << 40));
        assert!(
            past.seconds
                .iter()
                .all(|second| *second == Second::default())
        );
    }

    #[test]
    fn a_summary_leaves_out_what_is_not_known() {
        assert_eq!(Past::default().summary(60), Summary::default());
        let (record, start) = (Record::default(), Instant::now());
        for (second, trip) in [(0, 500), (10, 20), (11, 40), (13, 30)] {
            record.arrive(start + ms(1000 * second), ms(trip), ms(2 * trip), 900);
        }
        record.lose(start + ms(13_500), 300);
        let summary = record.read_at(start + ms(13_900)).summary(10);
        assert_eq!(summary.now, Some(ms(30)));
        assert_eq!(summary.average, ms(30));
        assert_eq!((summary.best, summary.worst), (ms(20), ms(80)));
        assert_eq!(summary.variation, ms(20) / 3);
        assert!((summary.loss - 0.1).abs() < 1e-9);
    }

    #[test]
    fn traffic_is_averaged_over_whole_seconds() {
        let record = Record::default();
        let start = Instant::now();
        for second in 0..5 {
            record.note(start + ms(1000 * second), |now| {
                now.up += pictures(3000) + sound(300);
                now.down += messages(60);
            });
        }
        // Little has happened in the current second.
        record.note(start + ms(5010), |now| now.up += pictures(1));
        let summary = record.read_at(start + ms(5020)).summary(60);
        assert_eq!(summary.up, pictures(3000) + sound(300));
        assert_eq!(summary.up.sum(), 3300);
        assert_eq!(summary.down, messages(60));
    }
}
