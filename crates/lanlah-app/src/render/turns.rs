//! Lets every window have its turn.
//!
//! All windows are drawn one after another, and all of them are asked when a show has a
//! new picture. When that happens while one is still being drawn, some systems go on
//! with the same window right away, and the others are never drawn. So there is a short
//! rest after a window that was overtaken like that, in which the others are served.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The share of the time that drawing took is also that of the rest after it.
const REST: u32 = 4;
/// The shortest and the longest rest.
const RESTS: [Duration; 2] = [Duration::from_millis(1), Duration::from_millis(50)];
/// Something must have gone wrong when nothing happens for this long.
const PATIENCE: Duration = Duration::from_millis(500);

static TURNS: Mutex<Turns> = Mutex::new(Turns::Quiet);
/// How often a show had a new picture, and how often anything else has changed.
static CALLS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Wakes everybody after a rest.
static ALARM: OnceLock<Sender<Duration>> = OnceLock::new();

/// What a window knows about all of this.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Calls([u64; 2]);

impl Calls {
    /// Whether nothing but new pictures of shows explains why the window should be
    /// drawn now.
    pub(crate) fn are_only_pictures(&mut self) -> bool {
        let before = self.0;
        self.0 = [0, 1].map(|reason: usize| CALLS[reason].load(Ordering::Relaxed));
        before[0] != self.0[0] && before[1] == self.0[1]
    }
}

/// What all windows are doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turns {
    /// Nothing is new.
    Quiet,
    /// They were asked. The next one that is drawn shows the newest pictures.
    Asked(Instant),
    /// One of them is being drawn since a while, and there may be a newer picture.
    Drawing(Instant, bool),
    /// They will be asked again in a moment.
    Resting(Instant),
}

impl Turns {
    /// There is a new picture. Returns whether to ask the windows.
    fn ring(&mut self, now: Instant) -> bool {
        let is_recent = |since| now.saturating_duration_since(since) < PATIENCE;
        match self {
            Self::Drawing(since, is_behind) if is_recent(*since) => {
                *is_behind = true;
                false
            }
            Self::Asked(since) | Self::Resting(since) if is_recent(*since) => false,
            _ => {
                *self = Self::Asked(now);
                true
            }
        }
    }

    /// A window is about to be drawn.
    const fn begin(&mut self, now: Instant) {
        *self = Self::Drawing(now, false);
    }

    /// A window has been drawn. Returns how long to rest, if there is something new
    /// already.
    fn end(&mut self, now: Instant) -> Option<Duration> {
        if let Self::Drawing(since, true) = *self {
            *self = Self::Resting(now);
            let [least, most] = RESTS;
            Some((now.saturating_duration_since(since) / REST).clamp(least, most))
        } else {
            *self = Self::Quiet;
            None
        }
    }
}

fn turns<T>(work: impl FnOnce(&mut Turns, Instant) -> T) -> T {
    let mut turns = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    work(&mut turns, Instant::now())
}

/// Something else than a show has changed.
pub(super) fn note_change() {
    CALLS[1].fetch_add(1, Ordering::Relaxed);
}

/// Says from any thread that a show has a new picture. Only the windows it is shown in
/// are drawn.
pub(crate) fn next_picture() {
    CALLS[0].fetch_add(1, Ordering::Relaxed);
    if turns(Turns::ring) {
        super::ask();
    }
}

/// Says that a window is about to be drawn.
pub(crate) fn begin() {
    turns(Turns::begin);
}

/// Says that a window has been drawn.
pub(super) fn end() {
    let Some(rest) = turns(Turns::end) else {
        return;
    };
    let alarm = ALARM.get_or_init(|| {
        let (alarm, rests) = mpsc::channel();
        let thread = thread::Builder::new().name("alarm".to_owned());
        if let Err(error) = thread.spawn(move || wake(&rests)) {
            // The next picture after a while wakes everybody.
            tracing::error!(%error, "there is no thread to wake the windows");
        }
        alarm
    });
    // The other end is never closed.
    let _ = alarm.send(rest);
}

fn wake(rests: &Receiver<Duration>) {
    while let Ok(rest) = rests.recv() {
        thread::sleep(rest);
        turns(|turns, now| *turns = Turns::Asked(now));
        super::ask();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_asked_twice() {
        let mut turns = Turns::Quiet;
        let now = Instant::now();
        assert!(turns.ring(now));
        assert!(!turns.ring(now));
        turns.begin(now);
        assert_eq!(turns.end(now), None);
        assert!(turns.ring(now));
        // Hidden windows are not drawn, but maybe they are not hidden any more.
        assert!(turns.ring(now + PATIENCE));
    }

    #[test]
    fn others_have_their_turn_after_a_slow_window() {
        let mut turns = Turns::Quiet;
        let now = Instant::now();
        assert!(turns.ring(now));
        turns.begin(now);
        assert!(!turns.ring(now));
        let later = now + Duration::from_millis(80);
        assert_eq!(turns.end(later), Some(Duration::from_millis(20)));
        assert!(!turns.ring(later));
        // Another window is drawn in the meantime.
        turns.begin(later);
        assert_eq!(turns.end(later), None);
        assert!(turns.ring(later));
    }
}
