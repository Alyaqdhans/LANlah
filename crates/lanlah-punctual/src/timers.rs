//! Timers that go off when they should.
//!
//! Windows only looks at its timers every 16 milliseconds, unless somebody asks for more. That is
//! nearly a whole picture, and some encoders look at timers all the time: with exact ones, a
//! picture is done after half the time. And since version 11, it does not care about that any more
//! as soon as nobody can see the windows of a program, for instance behind a game, and lets it work
//! slower altogether. Both cost a little power, so they are only asked for while somebody talks,
//! shows or watches something.
//!
//! Linux is always exact. On a Mac, it depends on the [turn](crate::Turn) of a thread.

/// Timers are exact to a millisecond while this exists, and this program works as fast as it can,
/// no matter whether anybody sees its windows.
#[derive(Debug)]
pub struct Precision(());

impl Precision {
    /// Asks for it until this is dropped.
    #[must_use]
    pub fn new() -> Self {
        #[cfg(windows)]
        system::begin();
        Self(())
    }
}

impl Default for Precision {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl Drop for Precision {
    fn drop(&mut self) {
        system::end();
    }
}

#[cfg(windows)]
mod system {
    use std::sync::{Mutex, PoisonError};

    use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };

    /// How many have asked for it.
    static COUNT: Mutex<u32> = Mutex::new(0);

    pub(super) fn begin() {
        // SAFETY: Has no preconditions. `end` takes it back.
        unsafe { timeBeginPeriod(1) };
        let mut count = COUNT.lock().unwrap_or_else(PoisonError::into_inner);
        *count += 1;
        if *count == 1 {
            // Older versions do not know the second one, so they hear of one after the other.
            for part in [
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                    | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            ] {
                decide(part);
            }
        }
    }

    pub(super) fn end() {
        let mut count = COUNT.lock().unwrap_or_else(PoisonError::into_inner);
        *count -= 1;
        if *count == 0 {
            decide(0);
        }
        drop(count);
        // SAFETY: Takes back what `begin` asked for.
        unsafe { timeEndPeriod(1) };
    }

    /// Nothing among these is ever slowed down. The system decides about all others.
    fn decide(parts: u32) {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: parts,
            StateMask: 0,
        };
        // SAFETY: The size is that of the value, which outlives the call. Versions that do not
        // know it leave everything as it is.
        let _ = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&raw const state).cast(),
                size_of_val(&state) as u32,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn short_breaks_are_short() {
        let _exact = Precision::new();
        // It does not matter when others do not need it any more.
        {
            let _others = [Precision::new(), Precision::default()];
        }
        // Somebody else may need the computer, and for a while as well. Without this, no single
        // break would be that short.
        let is_short = (0..300).any(|_| {
            let start = Instant::now();
            thread::sleep(Duration::from_millis(1));
            start.elapsed() < Duration::from_millis(8)
        });
        assert!(is_short);
    }
}
