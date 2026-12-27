//! What this application takes from the computer.

use std::time::Duration;

/// What it has taken until now, and what it holds at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Load {
    /// How long processors have worked for it, all of them together.
    pub work: Duration,
    /// Bytes of memory that nobody else can use meanwhile. That is the number which the system
    /// itself shows for an application.
    pub memory: u64,
}

impl Load {
    /// Asks the system. Nothing if it does not say.
    #[must_use]
    pub fn now() -> Option<Self> {
        system::ask()
    }

    /// How much of all processors it has needed since then, from 0 to 1. `passed` is how long
    /// that was ago.
    #[must_use]
    pub fn share_since(&self, before: &Self, passed: Duration) -> f32 {
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        let work = self.work.saturating_sub(before.work).as_secs_f32();
        let most = passed.as_secs_f32().max(0.001) * processors as f32;
        (work / most).min(1.0)
    }
}

#[cfg(windows)]
mod system {
    use std::time::Duration;

    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    use super::Load;

    /// Counts in steps of 100 nanoseconds.
    const fn duration(time: FILETIME) -> Duration {
        let steps = (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64;
        Duration::from_nanos(steps * 100)
    }

    pub(super) fn ask() -> Option<Load> {
        let mut times = [FILETIME::default(); 4];
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        // SAFETY: Everything outlives the calls and is as large as they say. The first part of
        // the structure is the one that older versions know.
        unsafe {
            let process = GetCurrentProcess();
            let [created, ended, kernel, user] = &mut times;
            if GetProcessTimes(process, created, ended, kernel, user) == 0 {
                return None;
            }
            let counters = (&raw mut memory).cast();
            // Windows 10 only knows the last fields since an update of 2023.
            let is_known = [size, size - 16]
                .into_iter()
                .any(|size| K32GetProcessMemoryInfo(process, counters, size) != 0);
            if !is_known {
                return None;
            }
        }
        let [.., kernel, user] = times;
        let own = memory.PrivateWorkingSetSize;
        Some(Load {
            work: duration(kernel) + duration(user),
            memory: if own > 0 {
                own as u64
            } else {
                memory.WorkingSetSize as u64
            },
        })
    }
}

/// How long processors have worked for this process.
#[cfg(unix)]
fn work() -> Option<Duration> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: It outlives the call, which fills it if it succeeds.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init()
    };
    let duration = |time: libc::timeval| {
        Duration::from_secs(time.tv_sec as u64) + Duration::from_micros(time.tv_usec as u64)
    };
    Some(duration(usage.ru_utime) + duration(usage.ru_stime))
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Load, work};

    /// Bytes that belong to nobody else, as the kernel writes them.
    fn anonymous(status: &str) -> Option<u64> {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix("RssAnon:"))?;
        let kibibytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
        Some(kibibytes << 10)
    }

    pub(super) fn ask() -> Option<Load> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        Some(Load {
            work: work()?,
            memory: anonymous(&status)?,
        })
    }

    #[test]
    fn the_kernel_is_understood() {
        let status = "Name:\tlanlah\nVmRSS:\t  190000 kB\nRssAnon:\t   90112 kB\nThreads:\t9\n";
        assert_eq!(anonymous(status), Some(88 << 20));
        assert_eq!(anonymous("Name:\tlanlah\n"), None);
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::mem::MaybeUninit;

    use super::{Load, work};

    pub(super) fn ask() -> Option<Load> {
        let mut usage = MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: It outlives the call, and is as large as this kind says.
        let usage = unsafe {
            let (own, kind) = (libc::getpid(), libc::RUSAGE_INFO_V4);
            if libc::proc_pid_rusage(own, kind, usage.as_mut_ptr().cast()) != 0 {
                return None;
            }
            usage.assume_init()
        };
        Some(Load {
            work: work()?,
            memory: usage.ri_phys_footprint,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::time::Instant;

    use super::*;

    #[test]
    fn work_and_memory_can_be_seen() {
        let before = Load::now().unwrap();
        assert!(before.memory > 100_000, "{before:?}");
        let start = Instant::now();
        // Somebody has to touch it, or it does not count.
        let room = black_box(vec![7_u8; 64 << 20]);
        while start.elapsed() < Duration::from_millis(400) {
            black_box(room.iter().step_by(4096).count());
        }
        let after = Load::now().unwrap();
        assert!(after.work > before.work, "{before:?} {after:?}");
        assert!(
            after.memory > before.memory + (40 << 20),
            "{before:?} {after:?}"
        );
        let share = after.share_since(&before, start.elapsed());
        assert!(share > 0.0 && share <= 1.0, "{share}");
        drop(room);
        let nothing = before.share_since(&after, Duration::ZERO);
        assert!(nothing.abs() < f32::EPSILON);
    }
}
