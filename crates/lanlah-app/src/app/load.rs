//! What LANlah itself takes from the computer, for whoever wants to know.

use std::time::{Duration, Instant};

use lanlah_desktop::Load;

use super::App;
use super::preferences::Page;

/// Whatever is older than this says nothing about the moment.
const OLD: Duration = Duration::from_secs(5);

/// Looks at it once per second, but only while somebody sees the result.
#[derive(Debug)]
pub(crate) struct Gauge {
    /// When LANlah was started.
    began: Instant,
    last: Option<(Instant, Load)>,
    share: Option<f32>,
}

impl Default for Gauge {
    fn default() -> Self {
        Self {
            began: Instant::now(),
            last: None,
            share: None,
        }
    }
}

impl Gauge {
    fn measure(&mut self) {
        let now = Instant::now();
        let Some(load) = Load::now() else {
            return;
        };
        let last = self.last.replace((now, load));
        let recent = last.filter(|(time, _)| now - *time < OLD);
        self.share = recent.map(|(time, before)| load.share_since(&before, now - time));
    }

    /// Share of all processors, from 0 to 1. Not known right away.
    pub(crate) const fn share(&self) -> Option<f32> {
        self.share
    }

    /// Bytes of memory.
    pub(crate) fn memory(&self) -> Option<u64> {
        self.last.map(|(_, load)| load.memory)
    }

    /// For how long LANlah has been running.
    pub(crate) fn time(&self) -> Duration {
        self.began.elapsed()
    }
}

impl App {
    /// Whether somebody sees what LANlah takes.
    pub(super) fn sees_load(&self) -> bool {
        let page = self.form.as_ref().map(|form| form.page);
        self.settings.appearance.details || page == Some(Page::About)
    }

    /// Finds it out again if somebody sees it.
    pub(super) fn follow_load(&mut self) {
        if self.sees_load() {
            self.load.measure();
        }
    }

    /// Bytes per second that go out and come in over all connections at the moment.
    pub(crate) fn traffic(&self) -> (u64, u64) {
        let people = self.people.values();
        let connections = people.filter_map(|person| person.connection.as_ref());
        let now = connections.map(|connection| connection.record.read().summary(4));
        now.fold((0, 0), |(up, down), now| {
            (up + now.up.sum(), down + now.down.sum())
        })
    }
}
