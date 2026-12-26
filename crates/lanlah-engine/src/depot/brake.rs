//! Keeps files below a number of bits per second, if the user wants that.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// What may pass at once after a pause.
const BURST: Duration = Duration::from_millis(100);

/// Everything that passes it together stays below its limit.
#[derive(Debug)]
pub(crate) struct Brake {
    /// Bytes per second, or 0 if there is no limit.
    rate: AtomicU64,
    /// When everything that has passed so far is through.
    through: Mutex<Instant>,
}

impl Brake {
    pub(super) fn new(rate: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(rate.unwrap_or(0)),
            through: Mutex::new(Instant::now()),
        }
    }

    /// Changes the limit. It is given in bytes per second.
    pub(super) fn set(&self, rate: Option<u64>) {
        self.rate.store(rate.unwrap_or(0), Ordering::Relaxed);
    }

    /// Whether there is a limit.
    pub(super) fn is_on(&self) -> bool {
        self.rate.load(Ordering::Relaxed) > 0
    }

    /// Waits until so many bytes have passed.
    pub(super) async fn pass(&self, bytes: usize) {
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let through = {
            let mut through = self.through.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let start = now
                .checked_sub(BURST)
                .map_or(now, |past| past.max(*through));
            *through = start + Duration::from_secs_f64(bytes as f64 / rate as f64);
            *through
        };
        tokio::time::sleep_until(through).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn everything_together_stays_below_the_limit() {
        let brake = Arc::new(Brake::new(Some(1_000_000)));
        let start = Instant::now();
        let ways = (0..4).map(|_| {
            let brake = Arc::clone(&brake);
            tokio::spawn(async move {
                for _ in 0..50 {
                    brake.pass(10_000).await;
                }
            })
        });
        for way in ways.collect::<Vec<_>>() {
            way.await.unwrap();
        }
        let took = start.elapsed().as_secs_f64();
        assert!((1.85..=2.0).contains(&took), "{took} s for 2 MB");

        brake.set(None);
        let start = Instant::now();
        brake.pass(1_000_000_000).await;
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
