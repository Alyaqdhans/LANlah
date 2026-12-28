//! Which threads go first.

/// When a thread has its turn while there is more to do than the processor can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Turn {
    /// After all others: whatever can wait.
    Late,
    /// Like most threads of most programs.
    Usual,
    /// Before other programs: whatever somebody waits for and takes no time, like packets and
    /// pictures that the graphics adapter works on.
    Early,
    /// Before everything else: sound, which is needed every 10 ms.
    First,
}

impl Turn {
    /// From now on, the current thread has its turn like this. If the system does not want that, it
    /// goes on as before.
    pub fn take(self) {
        if !system::set(self) {
            tracing::debug!(turn = ?self, "a thread keeps its turn");
        }
    }

    /// When the current thread has its turn, as far as the system tells.
    #[must_use]
    pub fn current() -> Option<Self> {
        system::get()
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL, THREAD_PRIORITY_TIME_CRITICAL,
    };

    use super::Turn;

    const ALL: [(Turn, i32); 4] = [
        (Turn::Late, THREAD_PRIORITY_BELOW_NORMAL),
        (Turn::Usual, THREAD_PRIORITY_NORMAL),
        (Turn::Early, THREAD_PRIORITY_HIGHEST),
        (Turn::First, THREAD_PRIORITY_TIME_CRITICAL),
    ];

    pub(super) fn set(turn: Turn) -> bool {
        let known = ALL.iter().find(|(known, _)| *known == turn);
        // SAFETY: The handle of the current thread is always valid.
        known.is_some_and(|(_, wish)| unsafe { SetThreadPriority(GetCurrentThread(), *wish) } != 0)
    }

    pub(super) fn get() -> Option<Turn> {
        // SAFETY: See above.
        let priority = unsafe { GetThreadPriority(GetCurrentThread()) };
        let known = ALL.iter().find(|(_, known)| *known == priority);
        known.map(|(turn, _)| *turn)
    }
}

#[cfg(target_os = "macos")]
mod system {
    use libc::qos_class_t;

    use super::Turn;

    pub(super) fn set(turn: Turn) -> bool {
        let class = match turn {
            Turn::Late => qos_class_t::QOS_CLASS_UTILITY,
            Turn::Usual => qos_class_t::QOS_CLASS_DEFAULT,
            Turn::Early => qos_class_t::QOS_CLASS_USER_INITIATED,
            Turn::First => qos_class_t::QOS_CLASS_USER_INTERACTIVE,
        };
        // SAFETY: Only changes a property of the current thread.
        unsafe { libc::pthread_set_qos_class_self_np(class, 0) == 0 }
    }

    pub(super) fn get() -> Option<Turn> {
        let (mut class, mut distance) = (qos_class_t::QOS_CLASS_UNSPECIFIED, 0);
        // SAFETY: Both pointers lead to variables that outlive the call.
        let result = unsafe {
            let thread = libc::pthread_self();
            libc::pthread_get_qos_class_np(thread, &raw mut class, &raw mut distance)
        };
        match class {
            _ if result != 0 => None,
            qos_class_t::QOS_CLASS_UTILITY => Some(Turn::Late),
            qos_class_t::QOS_CLASS_DEFAULT => Some(Turn::Usual),
            qos_class_t::QOS_CLASS_USER_INITIATED => Some(Turn::Early),
            qos_class_t::QOS_CLASS_USER_INTERACTIVE => Some(Turn::First),
            _ => None,
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::Turn;

    /// How nice a thread is to others.
    const fn niceness(turn: Turn) -> i32 {
        match turn {
            Turn::Late => 10,
            Turn::Usual => 0,
            Turn::Early => -8,
            Turn::First => -11,
        }
    }

    pub(super) fn set(turn: Turn) -> bool {
        let wish = niceness(turn);
        // SAFETY: Only changes a property of the current thread, which is what 0 stands for.
        let is_done = unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, wish) == 0 };
        // Most people may only be nicer than others. Somebody else can allow the rest.
        #[cfg(target_os = "linux")]
        if !is_done {
            crate::kit::ask(wish);
            return true;
        }
        is_done
    }

    pub(super) fn get() -> Option<Turn> {
        // SAFETY: A plain call. The result can also mean that it has failed, but that never
        // happens to the current thread.
        let niceness = unsafe { libc::getpriority(libc::PRIO_PROCESS, 0) };
        let all = [Turn::First, Turn::Early, Turn::Usual, Turn::Late];
        let exact = |turn: &Turn| self::niceness(*turn) == niceness;
        all.into_iter().find(exact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs in a thread of its own, so that it does not matter for others.
    fn turn_after(turn: Turn) -> Option<Turn> {
        let look = move || {
            turn.take();
            Turn::current()
        };
        std::thread::spawn(look).join().expect("it does not panic")
    }

    #[test]
    fn threads_can_make_room_for_others() {
        assert!(Turn::Late < Turn::Usual && Turn::Early < Turn::First);
        assert_eq!(turn_after(Turn::Late), Some(Turn::Late));
        assert_eq!(turn_after(Turn::Usual), Some(Turn::Usual));
        // Nobody inherits that.
        assert_eq!(turn_after(Turn::Usual), Some(Turn::Usual));
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn threads_can_go_first() {
        assert_eq!(turn_after(Turn::Early), Some(Turn::Early));
        assert_eq!(turn_after(Turn::First), Some(Turn::First));
    }
}
