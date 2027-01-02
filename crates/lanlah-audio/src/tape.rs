//! Sound that is ready before it is heard, like that of a film.
//!
//! Nothing is done to it, and it never waits for anybody. Whoever puts it in can find out what was
//! heard of it and when, so that pictures can go along with it.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::{BLOCK, Mix, RATE};

/// How much fits on a tape. Whoever is further ahead has made a mistake.
const ROOM: usize = RATE as usize * 24;
/// How long it takes until another volume is heard, in samples. A leap would be a click.
const FADE: f32 = 240.0;
/// A tick of the clock that says when something was heard.
const TICK: Duration = Duration::from_micros(100);

/// What both ends of a tape know. Nobody ever has to wait for the other one.
struct Shared {
    begun: Instant,
    /// Pairs of samples before this one are not wanted any more.
    from: AtomicU64,
    /// How many pairs were taken off, and when the last of them is heard: 32 bits for each, so that
    /// both belong together. They begin anew after a day.
    heard: AtomicU64,
    runs: AtomicBool,
    volume: AtomicU32,
    is_gone: AtomicBool,
}

/// The end of a tape where sound is put in. Without it, the rest is not heard any more.
pub struct Tape {
    samples: Mutex<(Producer<[f32; 2]>, u64)>,
    shared: Arc<Shared>,
    /// Has to wake up before anything can be heard.
    desk: Thread,
}

impl fmt::Debug for Tape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tape").finish_non_exhaustive()
    }
}

/// The end where it comes out.
pub(crate) struct Deck {
    samples: Consumer<[f32; 2]>,
    shared: Arc<Shared>,
    taken: u64,
    /// How loud it is at the moment.
    gain: f32,
}

/// Makes an empty tape that stands still.
pub(crate) fn tape(desk: Thread) -> (Tape, Deck) {
    let (producer, consumer) = RingBuffer::new(ROOM);
    let shared = Arc::new(Shared {
        begun: Instant::now(),
        from: AtomicU64::new(0),
        heard: AtomicU64::new(0),
        runs: AtomicBool::new(false),
        volume: AtomicU32::new(1.0_f32.to_bits()),
        is_gone: AtomicBool::new(false),
    });
    let deck = Deck {
        samples: consumer,
        shared: Arc::clone(&shared),
        taken: 0,
        gain: 0.0,
    };
    let tape = Tape {
        samples: Mutex::new((producer, 0)),
        shared,
        desk,
    };
    (tape, deck)
}

impl Tape {
    /// Puts pairs of samples on it, 48000 of them for a second. What does not fit is lost.
    pub fn put(&self, samples: &[[f32; 2]]) {
        let mut own = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
        let (producer, count) = &mut *own;
        let fitting = samples.len().min(producer.slots());
        if let Ok(chunk) = producer.write_chunk_uninit(fitting) {
            *count += chunk.fill_from_iter(samples.iter().copied()) as u64;
        }
    }

    /// Nothing that was put on it before is heard any more, and counting begins anew.
    pub fn clear(&self) {
        let own = self.samples.lock().unwrap_or_else(PoisonError::into_inner);
        self.shared.from.store(own.1, Ordering::Release);
    }

    /// Goes on, or stands still.
    pub fn run(&self, runs: bool) {
        self.shared.runs.store(runs, Ordering::Release);
        self.desk.unpark();
    }

    /// Changes how loud it is. 1 leaves it as it is.
    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 4.0)
        } else {
            1.0
        };
        self.shared
            .volume
            .store(volume.to_bits(), Ordering::Relaxed);
    }

    /// How many pairs are heard since it was cleared, and when exactly so many of them are. That
    /// can be a moment from now.
    #[must_use]
    pub fn heard(&self) -> (u64, Instant) {
        let heard = self.shared.heard.load(Ordering::Acquire);
        let (taken, tick) = (heard >> 32, heard as u32);
        let from = self.shared.from.load(Ordering::Acquire);
        // Both have begun anew as often as the other one.
        let count = (taken as u32).wrapping_sub(from as u32);
        // Whatever is from before it was cleared does not count.
        let count = if count > u32::MAX / 2 { 0 } else { count };
        (count.into(), self.shared.begun + TICK * tick)
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.shared.is_gone.store(true, Ordering::Release);
        self.desk.unpark();
    }
}

impl Deck {
    /// Whether nobody puts anything on it any more.
    pub(crate) fn is_gone(&self) -> bool {
        self.shared.is_gone.load(Ordering::Acquire) && self.gain == 0.0
    }

    /// Whether it can be heard, or is about to be.
    pub(crate) fn is_running(&self) -> bool {
        self.gain > 0.0 || self.shared.runs.load(Ordering::Acquire)
    }

    /// Adds the next block, which is heard so much later.
    pub(crate) fn play(&mut self, mix: &mut Mix, later: Duration) {
        self.leave_out();
        let runs = self.shared.runs.load(Ordering::Acquire)
            && !self.shared.is_gone.load(Ordering::Acquire);
        let volume = if runs {
            f32::from_bits(self.shared.volume.load(Ordering::Relaxed))
        } else {
            0.0
        };
        if !runs && self.gain == 0.0 {
            return;
        }
        let mut count = 0;
        for moment in mix.iter_mut() {
            let Ok(pair) = self.samples.pop() else {
                break;
            };
            count += 1;
            self.gain += (volume - self.gain).clamp(-1.0 / FADE, 1.0 / FADE);
            for (sum, sample) in moment.iter_mut().zip(pair) {
                *sum += sample * self.gain;
            }
        }
        if count < BLOCK {
            // The next one begins softly.
            self.gain = 0.0;
        }
        if count == 0 {
            return;
        }
        self.taken += count as u64;
        let length = Duration::from_secs(1) * count as u32 / RATE;
        self.note(Instant::now() + later + length);
    }

    /// Throws away what nobody wants to hear any more.
    fn leave_out(&mut self) {
        let from = self.shared.from.load(Ordering::Acquire);
        let old = from.saturating_sub(self.taken);
        if old == 0 {
            return;
        }
        let old = usize::try_from(old).unwrap_or(usize::MAX);
        let old = old.min(self.samples.slots());
        if let Ok(chunk) = self.samples.read_chunk(old) {
            chunk.commit_all();
        }
        self.taken += old as u64;
        self.gain = 0.0;
        self.note(Instant::now());
    }

    fn note(&self, when: Instant) {
        let passed = when.saturating_duration_since(self.shared.begun);
        let tick = (passed.as_micros() / TICK.as_micros()) as u32;
        let heard = u64::from(self.taken as u32) << 32 | u64::from(tick);
        self.shared.heard.store(heard, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SILENCE;

    fn steady(count: usize, value: f32) -> Vec<[f32; 2]> {
        vec![[value, -value]; count]
    }

    /// The loudest value of the left ear, and the last one.
    fn hear(deck: &mut Deck) -> (f32, f32) {
        let mut mix = SILENCE;
        deck.play(&mut mix, Duration::ZERO);
        let loudest = mix.iter().map(|[left, _]| left.abs()).fold(0.0, f32::max);
        (loudest, mix[BLOCK - 1][0])
    }

    #[test]
    fn it_says_what_was_heard() {
        let (tape, mut deck) = tape(std::thread::current());
        tape.put(&steady(3 * BLOCK, 0.5));
        assert_eq!(hear(&mut deck), (0.0, 0.0), "it stands still");
        assert_eq!(tape.heard().0, 0);
        tape.run(true);
        assert_eq!(hear(&mut deck).1, 0.5);
        let (count, when) = tape.heard();
        assert_eq!(count, BLOCK as u64);
        let later = when.saturating_duration_since(Instant::now());
        assert!(later <= Duration::from_millis(11), "{later:?}");
        hear(&mut deck);
        hear(&mut deck);
        assert_eq!(tape.heard().0, 3 * BLOCK as u64);
        // Nothing is left.
        assert_eq!(hear(&mut deck), (0.0, 0.0));
        assert_eq!(tape.heard().0, 3 * BLOCK as u64);
    }

    #[test]
    fn whoever_goes_elsewhere_hears_nothing_old() {
        let (tape, mut deck) = tape(std::thread::current());
        tape.run(true);
        tape.put(&steady(4 * BLOCK, 0.5));
        hear(&mut deck);
        tape.clear();
        assert_eq!(tape.heard().0, 0);
        tape.put(&steady(2 * BLOCK, -0.25));
        let (loudest, last) = hear(&mut deck);
        assert!(
            loudest <= 0.25 && (last + 0.25).abs() < 1e-6,
            "{loudest} {last}"
        );
        assert_eq!(tape.heard().0, BLOCK as u64);
    }

    #[test]
    fn nothing_clicks() {
        let (tape, mut deck) = tape(std::thread::current());
        tape.run(true);
        tape.put(&steady(20 * BLOCK, 1.0));
        let mut last = 0.0_f32;
        for step in 0..12 {
            match step {
                3 => tape.set_volume(0.2),
                6 => tape.run(false),
                9 => tape.run(true),
                _ => {}
            }
            let mut mix = SILENCE;
            deck.play(&mut mix, Duration::ZERO);
            for [left, right] in mix {
                assert!((left - last).abs() < 0.01, "a leap from {last} to {left}");
                assert!((left + right).abs() < 1e-6);
                last = left;
            }
        }
        assert!(deck.is_running());
        tape.run(false);
        hear(&mut deck);
        assert!(!deck.is_running());
        drop(tape);
        assert!(deck.is_gone());
    }
}
