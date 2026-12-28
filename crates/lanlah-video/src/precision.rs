//! Timers that go off when they should.
//!
//! Windows only looks at its timers every 16 milliseconds, unless somebody asks for more. That
//! is nearly a whole picture, and some encoders look at timers all the time: with exact ones, a
//! picture is done after half the time. That costs a little power, so it is asked for only while
//! something is shown or watched.

/// Timers are exact to a millisecond while this exists.
#[derive(Debug)]
pub(crate) struct Precision(());

impl Precision {
    pub(crate) fn new() -> Self {
        #[cfg(windows)]
        // SAFETY: Has no preconditions. Dropping this value takes it back.
        unsafe {
            windows::Win32::Media::timeBeginPeriod(1)
        };
        Self(())
    }
}

#[cfg(windows)]
impl Drop for Precision {
    fn drop(&mut self) {
        // SAFETY: Takes back what `new` asked for.
        unsafe { windows::Win32::Media::timeEndPeriod(1) };
    }
}
