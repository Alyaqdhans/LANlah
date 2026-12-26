//! A clock that can be put right.
//!
//! The clock of a computer can be wrong, for instance because its battery is empty or
//! somebody has changed it for a game. A program neither can nor should change that. It can
//! go by the clocks of others, though, and [`Clock`] is where it keeps the difference.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use crate::op::Timestamp;

/// How far clocks can be apart without anybody minding. What people get to see of a time are
/// hours and minutes.
pub const DRIFT: Duration = Duration::from_mins(1);

/// The time, as far as it is known. All copies are the same clock.
#[derive(Clone, Debug, Default)]
pub struct Clock(Arc<Hands>);

#[derive(Debug, Default)]
struct Hands {
    /// Milliseconds to add to what the computer says.
    shift: AtomicI64,
    /// Whether anybody knows that this is right.
    is_sure: AtomicBool,
    /// Milliseconds that the clock of the computer is imagined to be ahead.
    imagined: AtomicI64,
}

impl Clock {
    /// What time it is.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.own().shifted(self.shift())
    }

    /// What the computer says.
    #[must_use]
    pub fn own(&self) -> Timestamp {
        Timestamp::now().shifted(self.0.imagined.load(Ordering::Relaxed))
    }

    /// How many milliseconds are added to what the computer says.
    #[must_use]
    pub fn shift(&self) -> i64 {
        self.0.shift.load(Ordering::Relaxed)
    }

    /// Whether it is known to be right. Otherwise, whatever seems to come from the future may
    /// just as well come from somebody whose clock is right.
    #[must_use]
    pub fn is_sure(&self) -> bool {
        self.0.is_sure.load(Ordering::Relaxed)
    }

    /// Puts it right.
    pub fn set(&self, shift: i64, is_sure: bool) {
        self.0.shift.store(shift, Ordering::Relaxed);
        self.0.is_sure.store(is_sure, Ordering::Relaxed);
    }

    /// Pretends that the clock of the computer is so many milliseconds ahead, to try out what
    /// happens then.
    pub fn imagine(&self, ahead: i64) {
        self.0.imagined.store(ahead, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 60 * 60 * 1000;

    #[test]
    fn it_can_be_put_right() {
        let clock = Clock::default();
        let copy = clock.clone();
        copy.imagine(3 * HOUR);
        let wrong = clock.now();
        assert!(wrong.since(Timestamp::now()) > Duration::from_mins(179));
        assert!(!clock.is_sure());
        clock.set(-3 * HOUR, true);
        assert!(copy.is_sure() && copy.shift() == -3 * HOUR);
        assert!(copy.now().since(Timestamp::now()) < Duration::from_secs(5));
        assert!(copy.own() >= wrong);
    }
}
