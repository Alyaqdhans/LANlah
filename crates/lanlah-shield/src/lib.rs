//! Keeps failures with what others send from taking all of LANlah with them.
//!
//! Decoders are large, and what they get comes from other computers. When one of them
//! panics, only the picture or the voice it worked on is lost. Any other panic is a
//! mistake of LANlah that nobody can go on after, so it ends the whole program instead
//! of leaving half of it behind.

use std::cell::Cell;
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::process;

thread_local! {
    static IS_SHIELDED: Cell<bool> = const { Cell::new(false) };
}

/// Notes that this thread survives a panic, until it is dropped.
struct Shield {
    before: bool,
}

impl Shield {
    fn raise() -> Self {
        Self {
            before: IS_SHIELDED.replace(true),
        }
    }
}

impl Drop for Shield {
    fn drop(&mut self) {
        IS_SHIELDED.set(self.before);
    }
}

/// Runs something that works with what others have sent. Returns nothing if it has
/// panicked. Whatever it was working on must not be used any more then, and is best
/// dropped in a shield as well.
pub fn shielded<T>(run: impl FnOnce() -> T) -> Option<T> {
    let shield = Shield::raise();
    let result = panic::catch_unwind(AssertUnwindSafe(run));
    drop(shield);
    result.ok()
}

/// Whether the current thread survives a panic.
#[must_use]
pub fn is_shielded() -> bool {
    IS_SHIELDED.get()
}

/// Ends the program after every panic that happens without a shield. `report` hears about
/// all of them first.
pub fn install(report: impl Fn(&PanicHookInfo<'_>) + Send + Sync + 'static) {
    panic::set_hook(Box::new(move |panic| {
        report(panic);
        if !is_shielded() {
            process::abort();
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_happens_in_a_shield_stays_there() {
        assert!(!is_shielded());
        assert_eq!(shielded(is_shielded), Some(true));
        let nothing: Option<()> = shielded(|| panic!("this is a test"));
        assert_eq!(nothing, None);
        assert!(!is_shielded());
        // One shield can be in another.
        let inner = shielded(|| (shielded(|| panic!("this is a test")), is_shielded()));
        assert_eq!(inner, Some((None::<()>, true)));
    }
}
