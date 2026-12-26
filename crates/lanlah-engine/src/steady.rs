//! Time that goes on evenly.

use std::time::Duration;

/// How long the computer has been running, including the time it has slept. Nobody can set
/// this, so it shows whether somebody has set the clock.
///
/// An [`Instant`](std::time::Instant) will not do: on Linux and macOS, it stands still while
/// the computer sleeps, and afterwards the clock would seem to have been set ahead.
pub(crate) fn steady() -> Duration {
    #[cfg(windows)]
    {
        // SAFETY: this function takes nothing and cannot fail.
        let millis = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
        Duration::from_millis(millis)
    }
    #[cfg(unix)]
    {
        use rustix::time::{ClockId, clock_gettime};

        #[cfg(target_os = "linux")]
        let clock = ClockId::Boottime;
        // On macOS, this one goes on as well.
        #[cfg(not(target_os = "linux"))]
        let clock = ClockId::Monotonic;
        let time = clock_gettime(clock);
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    }
}

#[cfg(test)]
mod tests {
    use std::thread::sleep;

    use super::*;

    #[test]
    fn it_goes_on() {
        let before = steady();
        sleep(Duration::from_millis(60));
        let passed = steady().checked_sub(before).unwrap();
        // On Windows, it moves in steps of up to 16 ms.
        assert!(passed >= Duration::from_millis(40), "{passed:?}");
        assert!(passed < Duration::from_secs(5), "{passed:?}");
    }
}
