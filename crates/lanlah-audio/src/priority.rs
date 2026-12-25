//! Lets the thread that works on voices go first.

/// Asks the operating system to run the current thread before ordinary ones, so
/// that a game that uses the whole processor does not chop up voices.
pub(crate) fn raise() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: the handle of the current thread is always valid.
        if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) } == 0 {
            tracing::debug!("the thread for voices keeps its priority");
        }
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: only changes a property of the current thread.
        let result = unsafe {
            libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0)
        };
        if result != 0 {
            tracing::debug!(result, "the thread for voices keeps its priority");
        }
    }
}
