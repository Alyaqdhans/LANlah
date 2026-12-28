//! Notices when an encoder does not care how much it may send.
//!
//! The network says how many bits there are, and that changes all the time. Most
//! encoders follow within a moment, but there are some that go on as before without
//! saying so. Then everything backs up, and voices would be the next to suffer. A new
//! encoder knows from the beginning what it may use.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long an encoder is looked at before a verdict.
const PERIOD: Duration = Duration::from_secs(1);
/// Fresh starts are large, and no encoder hits the number exactly.
const TOLERANCE: f64 = 1.8;
/// After how many bad verdicts in a row it has to go.
const STRIKES: u32 = 3;
/// What nobody can make small enough does not get a new encoder all the time.
const MOST_PATIENCE: u32 = 48;

/// Compares what an encoder sends with what it may send.
#[derive(Debug)]
pub(crate) struct Audit {
    bytes: Arc<AtomicU64>,
    since: Option<Instant>,
    /// When it was heard last how much is allowed, and how much that adds up to.
    last: Instant,
    allowed: f64,
    strikes: u32,
    patience: u32,
}

impl Audit {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            bytes: Arc::default(),
            since: None,
            last: now,
            allowed: 0.0,
            strikes: 0,
            patience: STRIKES,
        }
    }

    /// The bytes of a new encoder are counted here. Those of the one before do not matter any
    /// more.
    pub(crate) fn begin(&mut self, bytes: Arc<AtomicU64>) {
        self.bytes = bytes;
        self.since = None;
        self.strikes = 0;
    }

    /// Says how many bits per second are allowed, once for every picture. Returns
    /// whether the encoder has to go.
    pub(crate) fn is_stubborn(&mut self, now: Instant, bits: u32) -> bool {
        let passed = now.saturating_duration_since(self.last);
        self.last = now;
        let Some(since) = self.since else {
            self.since = Some(now);
            self.allowed = 0.0;
            return false;
        };
        self.allowed += f64::from(bits) * passed.as_secs_f64();
        if now.saturating_duration_since(since) < PERIOD {
            return false;
        }
        let used = 8.0 * self.bytes.swap(0, Ordering::Relaxed) as f64;
        if used > TOLERANCE * self.allowed {
            self.strikes += 1;
        } else {
            self.strikes = 0;
            self.patience = STRIKES;
        }
        self.since = Some(now);
        self.allowed = 0.0;
        let is_stubborn = self.strikes >= self.patience;
        if is_stubborn {
            self.patience = (2 * self.patience).min(MOST_PATIENCE);
        }
        is_stubborn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets an encoder work for some seconds. Returns when it had to go.
    fn work(audit: &mut Audit, start: Instant, allowed: u32, used: u64) -> Option<u32> {
        let bytes = Arc::default();
        audit.begin(Arc::clone(&bytes));
        (0..30 * 20).find_map(|picture| {
            bytes.fetch_add(used / 8 / 30, Ordering::Relaxed);
            let now = start + Duration::from_secs(1) * picture / 30;
            audit.is_stubborn(now, allowed).then_some(picture / 30)
        })
    }

    #[test]
    fn whoever_does_not_listen_has_to_go() {
        let now = Instant::now();
        let mut audit = Audit::new(now);
        assert_eq!(work(&mut audit, now, 1_000_000, 1_000_000), None);
        // Now and then a fresh start is needed.
        assert_eq!(work(&mut audit, now, 1_000_000, 1_500_000), None);
        assert_eq!(work(&mut audit, now, 1_000_000, 4_000_000), Some(3));
        // The new one does not do any better, so it is not its fault.
        assert_eq!(work(&mut audit, now, 1_000_000, 4_000_000), Some(6));
        assert_eq!(work(&mut audit, now, 1_000_000, 4_000_000), Some(12));
        assert_eq!(work(&mut audit, now, 1_000_000, 800_000), None);
        assert_eq!(work(&mut audit, now, 1_000_000, 4_000_000), Some(3));
    }
}
