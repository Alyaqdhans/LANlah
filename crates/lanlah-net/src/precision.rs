//! Timers that go off when they should.
//!
//! Windows only looks at its timers every 16 milliseconds, unless somebody asks
//! for more. That costs a little power, so it is asked for only while something
//! has to be sent at a steady pace.

/// Timers are exact to a millisecond while this exists.
#[derive(Debug)]
pub(crate) struct Precision(());

impl Precision {
    pub(crate) fn new() -> Self {
        #[cfg(windows)]
        // SAFETY: Has no preconditions. Dropping this value takes it back.
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1)
        };
        Self(())
    }
}

impl Drop for Precision {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: Takes back what `new` asked for.
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1)
        };
    }
}
