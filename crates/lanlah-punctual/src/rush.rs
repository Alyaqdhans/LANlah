//! While somebody talks, shows or watches something, everything has to be on time.

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::{Precision, Turn};

/// How many there are.
static COUNT: AtomicU32 = AtomicU32::new(0);

/// Somebody talks, shows or watches something for as long as this exists. Timers are exact
/// meanwhile, and all threads that [follow](Turn::follow) go before other programs.
#[derive(Debug)]
pub struct Rush {
    _exact: Precision,
}

impl Rush {
    /// Begins one, which ends when this is dropped.
    #[must_use]
    pub fn begin() -> Self {
        COUNT.fetch_add(1, Ordering::Relaxed);
        Self {
            _exact: Precision::new(),
        }
    }

    /// Whether there is one at the moment.
    #[must_use]
    pub fn is_on() -> bool {
        COUNT.load(Ordering::Relaxed) > 0
    }
}

impl Drop for Rush {
    fn drop(&mut self) {
        COUNT.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Turn {
    /// The current thread goes [early](Self::Early) while there is a [`Rush`], and has its usual
    /// turn otherwise. Whoever has more to do than that, like threads that also carry large files,
    /// does not get in the way of a game all the time then. As long as nothing has changed, this
    /// costs next to nothing, so call it often.
    pub fn follow() {
        thread_local! {
            static IS_EARLY: Cell<bool> = const { Cell::new(false) };
        }
        let is_early = Rush::is_on();
        if IS_EARLY.replace(is_early) != is_early {
            let turn = if is_early { Self::Early } else { Self::Usual };
            turn.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_follows_only_goes_first_during_a_rush() {
        let turns = || {
            let turn = || {
                Turn::follow();
                // Some systems take a while, or do not allow it at all.
                let is_known = cfg!(any(windows, target_os = "macos"));
                Turn::current().filter(|_| is_known)
            };
            let before = turn();
            let rush = Rush::begin();
            let another = Rush::begin();
            let during = turn();
            drop(rush);
            assert!(Rush::is_on());
            let still = turn();
            drop(another);
            assert!(!Rush::is_on());
            [before, during, still, turn()]
        };
        let turns = std::thread::spawn(turns).join();
        let turns = turns.expect("it does not panic");
        if turns.iter().any(Option::is_some) {
            let [usual, early] = [Some(Turn::Usual), Some(Turn::Early)];
            assert_eq!(turns, [usual, early, early, usual]);
        }
    }
}
