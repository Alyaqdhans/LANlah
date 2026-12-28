//! What is known about the line on which everything leaves a computer.
//!
//! Nobody asks for it unless it matters, because measuring costs a moment. It is done again now
//! and then, and soon when things begin to wait although they should fit. Whoever shows
//! something goes first. What is left is divided among the shows of others that this computer
//! hands on.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::pacer::LEAN;
use super::probe::Probe;

/// The share of the line that pictures of others may take, together with own ones. The rest is
/// for voices, and for pictures that are larger than others.
const HANDED: f64 = 0.7;
/// What is known is good enough for so long at first, because everything has just begun then.
/// Every time doubles that.
const REVIEW: Duration = Duration::from_secs(3);
const REVIEW_MOST: Duration = Duration::from_secs(60);
/// Something else may be in the way when it is measured again, and then the line looks slower
/// than it is. So at least this share of what was known before is believed, unless something
/// has waited. After this time, it is measured once more, and if that is as little, it is true.
const BELIEVED: f64 = 0.95;
const DOUBT: Duration = Duration::from_secs(1);
/// When things wait for so long that should fit, the line has become slower. It is measured again
/// after this time, and every time it happens again doubles that.
const LATE: Duration = Duration::from_millis(100);
/// Others take over what somebody cannot hand on in time, often before that. So the line is
/// already measured again when something waits for this long, but not more often than this.
const SLOWER: Duration = Duration::from_millis(50);
const RECENT: Duration = Duration::from_secs(3);
const PATIENCE: Duration = Duration::from_secs(1);
const PATIENCE_MOST: Duration = Duration::from_secs(60);
/// Nothing is measured while something waits for longer than this, because it would be in the
/// way. But nobody waits for that for ever.
const CALM: Duration = Duration::from_millis(20);
const CALM_MOST: Duration = Duration::from_millis(1500);
/// How long measuring may take.
const MEASURING: Duration = Duration::from_secs(2);
/// Several people who begin at the same time would be in each other's way, so everybody has a
/// turn of this length.
const TURN: Duration = Duration::from_millis(120);
/// How long usage looks back, in seconds.
const LOOK_BACK: f64 = 0.4;
/// If so many times as much can leave as the user allows, it does not matter how much it is.
const PLENTY: f64 = 1.3;

/// What something needs of the line.
#[derive(Clone, Copy, Debug)]
struct Usage {
    /// Bytes since the last look, and bytes per second lately.
    bytes: f64,
    rate: f64,
}

/// What is known about the line on which everything leaves a computer. Shows are known by their
/// `K`, and the own one by nothing.
#[derive(Clone, Debug)]
pub struct Upload<K> {
    /// Bytes per second, and until when that is good enough.
    known: Option<(f64, Instant)>,
    /// Bytes per second that the user allows.
    limit: Option<f64>,
    /// How long it was good enough before.
    review: Duration,
    /// Whether something has waited since then that should fit.
    is_shaken: bool,
    /// What was measured at last, if it was so little that nobody believes it yet.
    doubted: Option<f64>,
    /// When something has waited for a little too long at last.
    sign: Option<Instant>,
    /// Since when that would be of use, since when it is due, and since when it is being
    /// measured.
    wanted: Option<Instant>,
    due: Option<Instant>,
    measuring: Option<Instant>,
    /// When something has waited for too long at last, and how long to wait then.
    late: Option<Instant>,
    patience: Duration,
    usage: BTreeMap<Option<K>, Usage>,
    seen: Option<Instant>,
}

impl<K> Default for Upload<K> {
    fn default() -> Self {
        Self {
            known: None,
            limit: None,
            review: REVIEW,
            is_shaken: false,
            doubted: None,
            sign: None,
            wanted: None,
            due: None,
            measuring: None,
            late: None,
            patience: PATIENCE,
            usage: BTreeMap::new(),
            seen: None,
        }
    }
}

impl<K: Copy + Ord> Upload<K> {
    /// Bytes per second that can leave, if that was measured or the user allows only so much.
    #[must_use]
    pub fn known(&self) -> Option<f64> {
        let measured = self.known.map(|known| known.0);
        measured.into_iter().chain(self.limit).reduce(f64::min)
    }

    /// Whether that was measured.
    #[must_use]
    pub const fn is_measured(&self) -> bool {
        self.known.is_some()
    }

    /// The user allows only so many bytes per second from now on, no matter how much could
    /// leave.
    pub fn set_limit(&mut self, limit: Option<f64>) {
        // Of what can leave, only this share is used.
        self.limit = limit.map(|limit| limit / LEAN);
    }

    /// If so many bytes per second can leave, nobody needs to know any more about it.
    fn enough(&self) -> f64 {
        self.limit.map_or(f64::INFINITY, |limit| PLENTY * limit)
    }

    /// Forgets how much can leave. That may be different when it is needed again.
    pub fn forget(&mut self) {
        *self = Self {
            limit: self.limit,
            ..Self::default()
        };
    }

    /// Whether the line should be measured now, and how. `is_wanted` says that a show could use
    /// more than it has, and so many others go first. Something waits since `age`. The answer
    /// goes to [`found`](Self::found).
    pub fn review(
        &mut self,
        now: Instant,
        is_wanted: bool,
        turn: usize,
        age: Duration,
    ) -> Option<Probe> {
        let passed = |since| now.saturating_duration_since(since);
        if self
            .measuring
            .is_some_and(|since| passed(since) < MEASURING)
        {
            return None;
        }
        self.measuring = None;
        if !is_wanted {
            self.wanted = None;
        }
        let is_first = self.known.is_none();
        if let Some((_, until)) = &mut self.known
            && age > SLOWER
            && self.sign.is_none_or(|sign| passed(sign) > RECENT)
        {
            self.sign = Some(now);
            *until = now.min(*until);
        }
        if let Some((known, until)) = &mut self.known
            && age > LATE
            && self.late.is_none_or(|late| passed(late) > self.patience)
        {
            let is_again = self
                .late
                .is_some_and(|late| passed(late) < 4 * self.patience);
            self.patience = if is_again {
                (2 * self.patience).min(PATIENCE_MOST)
            } else {
                PATIENCE
            };
            self.late = Some(now);
            self.is_shaken = true;
            self.review = REVIEW;
            // Until it is measured, a part of it has to be enough.
            *known *= 0.6;
            *until = now + PATIENCE / 2;
        }
        let is_due = match self.known {
            None => {
                let since = is_wanted.then(|| *self.wanted.get_or_insert(now));
                since.is_some_and(|since| passed(since) >= TURN * turn as u32)
            }
            Some((known, _)) if !self.is_shaken && known >= self.enough() => false,
            // Whoever does nothing for others anyway is not disturbed.
            Some((_, until))
                if self.is_shaken
                    || !self.usage.is_empty()
                    || self.doubted.is_some()
                    || self.sign.is_some_and(|sign| passed(sign) < RECENT) =>
            {
                now >= until
            }
            Some((_, until)) => now >= until + REVIEW_MOST,
        };
        if !is_wanted || !is_due {
            self.due = None;
            return None;
        }
        let due = *self.due.get_or_insert(now);
        if age > CALM && passed(due) < CALM_MOST {
            return None;
        }
        self.due = None;
        self.measuring = Some(now);
        let measured = self.known.filter(|_| !is_first);
        let probe = measured.map_or_else(Probe::default, |known| Probe::again(known.0));
        Some(match self.limit {
            Some(_) => probe.up_to(self.enough()),
            None => probe,
        })
    }

    /// Takes in how many bytes per second can leave. Returns how many of them are believed.
    /// Everything has to go by that: if less was planned than may leave, or the other way round,
    /// things pile up although there is room.
    pub fn found(&mut self, now: Instant, rate: f64) -> f64 {
        self.measuring = None;
        let is_shaken = std::mem::take(&mut self.is_shaken);
        let before = self.known.filter(|_| !is_shaken);
        let least = BELIEVED * before.map_or(0.0, |known| known.0);
        let believed = match self.doubted.take() {
            _ if rate >= least => rate,
            Some(doubted) => rate.max(doubted),
            None => {
                self.doubted = Some(rate);
                self.known = Some((least, now + DOUBT));
                return least;
            }
        };
        self.known = Some((believed, now + self.review));
        self.review = (2 * self.review).min(REVIEW_MOST);
        believed
    }

    /// Notes that something is sent for a show.
    pub fn spend(&mut self, show: Option<K>, bytes: usize) {
        let usage = self.usage.entry(show).or_insert(Usage {
            bytes: 0.0,
            rate: 0.0,
        });
        usage.bytes += bytes as f64;
    }

    /// Finds out how much everything needs. Do this about twenty times a second.
    pub fn look(&mut self, now: Instant) {
        let before = *self.seen.get_or_insert(now);
        let passed = now.saturating_duration_since(before).as_secs_f64();
        if passed < 0.01 {
            return;
        }
        self.seen = Some(now);
        let share = 1.0 - (-passed / LOOK_BACK).exp();
        self.usage.retain(|_, usage| {
            let rate = std::mem::take(&mut usage.bytes) / passed;
            usage.rate += share * (rate - usage.rate);
            usage.rate > 1000.0
        });
    }

    /// How many bytes per second of the line are free for a show of somebody else.
    #[must_use]
    pub fn free(&self, show: K) -> f64 {
        let Some(known) = self.known().filter(|_| self.is_measured()) else {
            return 0.0;
        };
        let own = self.usage.get(&None).map_or(0.0, |usage| usage.rate);
        let free = (HANDED * known - own).max(0.0);
        let others = self
            .usage
            .iter()
            .filter(|(other, _)| ![None, Some(show)].contains(other));
        let (count, taken) = others.fold((1.0, 0.0), |(count, taken), (_, usage)| {
            (count + 1.0, taken + usage.rate)
        });
        // Everybody may have the same, or what the others do not need.
        (free - taken).max(free / count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(50);

    #[test]
    fn it_is_only_measured_when_that_matters() {
        let start = Instant::now();
        let mut upload = Upload::<u8>::default();
        let mut now = start;
        let mut review = |upload: &mut Upload<u8>, later, is_wanted, age| {
            now += later;
            (now, upload.review(now, is_wanted, 1, age).is_some())
        };
        assert!(!review(&mut upload, TICK, false, Duration::ZERO).1);
        assert!(!review(&mut upload, TICK, true, Duration::ZERO).1);
        // Somebody else goes first.
        assert!(!review(&mut upload, TICK, true, Duration::ZERO).1);
        assert!(review(&mut upload, TURN, true, Duration::ZERO).1);
        // Not twice at the same time.
        let (now, is_due) = review(&mut upload, TICK, true, Duration::ZERO);
        assert!(!is_due);
        upload.found(now, 2e6);
        upload.look(start);
        upload.spend(Some(1), 1_000_000);
        upload.look(now);
        assert_eq!(upload.known(), Some(2e6));
        assert!(!review(&mut upload, TICK, true, Duration::ZERO).1);
        assert!(!review(&mut upload, REVIEW, false, Duration::ZERO).1);
        let (now, is_due) = review(&mut upload, TICK, true, Duration::ZERO);
        assert!(is_due);
        // Something was in the way.
        let believed = upload.found(now, 1.5e6);
        assert_eq!(upload.known(), Some(believed));
        assert!(believed > 1.8e6);
        // So it is measured again soon, and this time it is fine.
        let (now, is_due) = review(&mut upload, DOUBT, true, Duration::ZERO);
        assert!(is_due);
        assert!(upload.found(now, 1.95e6) > 1.9e6);
        assert!(!review(&mut upload, REVIEW, true, Duration::ZERO).1);
        // It has really become slower.
        assert!(!review(&mut upload, TICK, true, 2 * LATE).1);
        assert!(upload.known().is_some_and(|known| known < 1.2e6));
        let (now, is_due) = review(&mut upload, PATIENCE, true, Duration::ZERO);
        assert!(is_due);
        upload.found(now, 8e5);
        assert_eq!(upload.known(), Some(8e5));
    }

    #[test]
    fn a_sign_of_trouble_is_enough_to_measure_again() {
        let start = Instant::now();
        let mut upload = Upload::<u8>::default();
        upload.found(start, 2e6);
        let is_due = |upload: &mut Upload<u8>, seconds, age| {
            let now = start + Duration::from_millis(seconds);
            let is_due = upload.review(now, true, 0, age).is_some();
            (now, is_due)
        };
        // Nobody uses it, so it does not matter.
        assert!(!is_due(&mut upload, 5000, Duration::ZERO).1);
        // Somebody has tried, and gave it to somebody else at once.
        assert!(!is_due(&mut upload, 5050, SLOWER + TICK / 2).1);
        let (now, is_it) = is_due(&mut upload, 5100, Duration::ZERO);
        assert!(is_it);
        // That is a lot less than before, so it is measured once more.
        upload.found(now, 5e5);
        assert!(!is_due(&mut upload, 5600, Duration::ZERO).1);
        let (now, is_it) = is_due(&mut upload, 6100, Duration::ZERO);
        assert!(is_it);
        upload.found(now, 5.2e5);
        assert_eq!(upload.known(), Some(5.2e5));
        assert!(!is_due(&mut upload, 8200, Duration::ZERO).1);
    }

    #[test]
    fn what_was_measured_twice_is_true() {
        let mut now = Instant::now();
        let mut upload = Upload::<u8>::default();
        assert!((upload.found(now, 2e6) - 2e6).abs() < 1.0);
        for (rate, believed) in [
            // Once may be a mistake.
            (1e6, 1.9e6),
            (1.1e6, 1.1e6),
            (1.08e6, 1.08e6),
            (0.5e6, 1.026e6),
            (1.2e6, 1.2e6),
            (0.6e6, 1.14e6),
            (0.5e6, 0.6e6),
        ] {
            now += DOUBT;
            let found = upload.found(now, rate);
            assert!((found - believed).abs() < 1.0, "{rate}: {found}");
        }
    }

    #[test]
    fn the_user_can_allow_less() {
        let now = Instant::now();
        let mut upload = Upload::<u8>::default();
        upload.set_limit(Some(LEAN * 1e6));
        // That is something to begin with. But others only rely on what was measured.
        assert_eq!((upload.known(), upload.free(1)), (Some(1e6), 0.0));
        upload.found(now, 3e6);
        assert_eq!(upload.known(), Some(1e6));
        assert!((upload.free(1) - HANDED * 1e6).abs() < 1.0);
        // It does not have to be measured again as long as it is a lot more.
        upload.look(now);
        upload.spend(None, 100_000);
        upload.look(now + TICK);
        assert!(
            upload
                .review(now + REVIEW, true, 0, Duration::ZERO)
                .is_none()
        );
        upload.set_limit(None);
        assert_eq!(upload.known(), Some(3e6));
        assert!(
            upload
                .review(now + REVIEW, true, 0, Duration::ZERO)
                .is_some()
        );
        upload.set_limit(Some(LEAN * 1e6));
        upload.forget();
        assert!(!upload.is_measured() && upload.known().is_some());
    }

    #[test]
    fn own_shows_go_first_and_others_share_the_rest() {
        let mut now = Instant::now();
        let mut upload = Upload::default();
        assert!(upload.free(1) < 1.0);
        upload.found(now, 1e6);
        assert!((upload.free(1) - HANDED * 1e6).abs() < 1.0);
        let mut run = |own: f64, others: &[(u8, f64)]| {
            for _ in 0..100 {
                now += TICK;
                upload.spend(None, (own * TICK.as_secs_f64()) as usize);
                for (show, rate) in others {
                    upload.spend(Some(*show), (rate * TICK.as_secs_f64()) as usize);
                }
                upload.look(now);
            }
            (upload.free(1) * 1e-6, upload.free(2) * 1e-6)
        };
        let near = |(a, b): (f64, f64), (c, d): (f64, f64)| {
            assert!((a - c).abs() < 0.01 && (b - d).abs() < 0.01, "{a} {b}");
        };
        near(run(3e5, &[]), (0.4, 0.4));
        near(run(3e5, &[(1, 1e5)]), (0.4, 0.3));
        near(run(3e5, &[(1, 1e5), (2, 3e5)]), (0.2, 0.3));
        near(run(8e5, &[(1, 1e5), (2, 3e5)]), (0.0, 0.0));
    }
}
