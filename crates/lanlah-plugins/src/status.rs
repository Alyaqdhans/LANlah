//! What a plugin or a program has done, for whoever wants to know.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lanlah_engine::wire::op::Timestamp;

use crate::types::LogLevel;

/// Lines that are kept of what it writes down.
const LINES: usize = 300;
/// Longest line, in characters.
const LINE: usize = 600;

/// Something that a plugin has written down, or that LANlah has to say about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// When.
    pub time: Timestamp,
    /// How important it is.
    pub level: LogLevel,
    /// What it says.
    pub text: String,
}

/// What a plugin or a program has done since it was started.
#[derive(Debug, Default)]
pub struct Status {
    /// How often it has asked for something, by the name of the interface.
    calls: Mutex<BTreeMap<&'static str, u64>>,
    lines: Mutex<VecDeque<Line>>,
    /// Nanoseconds that it has worked.
    worked: AtomicU64,
    /// Bytes of memory that it has.
    memory: AtomicU64,
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing in here is ever left half done.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Status {
    pub(crate) fn count(&self, interface: &'static str) {
        *lock(&self.calls).entry(interface).or_default() += 1;
    }

    pub(crate) fn note(&self, time: Timestamp, level: LogLevel, text: &str) {
        let text: String = text.trim().chars().take(LINE).collect();
        if text.is_empty() {
            return;
        }
        let mut lines = lock(&self.lines);
        if lines.len() == LINES {
            lines.pop_front();
        }
        lines.push_back(Line { time, level, text });
    }

    pub(crate) fn has_worked(&self, time: Duration, memory: usize) {
        let time = u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
        self.worked.fetch_add(time, Ordering::Relaxed);
        self.memory.store(memory as u64, Ordering::Relaxed);
    }

    /// How often it has asked for something, by the name of the interface.
    #[must_use]
    pub fn calls(&self) -> BTreeMap<&'static str, u64> {
        lock(&self.calls).clone()
    }

    /// What it has written down lately, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<Line> {
        lock(&self.lines).iter().cloned().collect()
    }

    /// For how long it has worked.
    #[must_use]
    pub fn worked(&self) -> Duration {
        Duration::from_nanos(self.worked.load(Ordering::Relaxed))
    }

    /// How many bytes of memory it has.
    #[must_use]
    pub fn memory(&self) -> u64 {
        self.memory.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_fills_the_memory_with_words() {
        let status = Status::default();
        let now = Timestamp::now();
        for number in 0..LINES + 5 {
            status.note(now, LogLevel::Info, &format!("{number}"));
        }
        status.note(now, LogLevel::Info, "  \n ");
        status.note(now, LogLevel::Error, &"x".repeat(LINE * 2));
        let lines = status.lines();
        assert_eq!((lines.len(), &*lines[0].text), (LINES, "6"));
        assert_eq!(lines.last().unwrap().text.len(), LINE);
        status.count("people");
        status.count("people");
        assert_eq!(status.calls(), BTreeMap::from([("people", 2)]));
    }
}
