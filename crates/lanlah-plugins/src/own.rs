//! What only plugins have, because other programs have it themselves: room to keep something,
//! timers, the network, and notes about what they do.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use jiff::ZonedDateTime;
use lanlah_engine::wire::op::Timestamp;

use crate::house::News;
use crate::keep::{Keep, KeepError};
use crate::needs::Need;
use crate::types::{Fault, LogLevel, Request, Response};
use crate::visitor::{Answer, Visitor, Who};
use crate::web;

/// Most timers at a time.
const TIMERS: usize = 100;
/// Longest name of one.
const NAME: usize = 200;
/// The longest time that one can wait.
const LONGEST: Duration = Duration::from_hours(24 * 30);

/// What belongs to a plugin alone.
#[derive(Debug, Default)]
pub(crate) struct Own {
    keep: Option<Keep>,
    timers: RefCell<BTreeMap<String, Instant>>,
    /// Panels that it can open.
    panels: Vec<String>,
    /// Servers that it can talk to.
    servers: BTreeSet<String>,
}

impl Own {
    pub(crate) fn new(keep: Option<Keep>, panels: Vec<String>, servers: BTreeSet<String>) -> Self {
        Self {
            keep,
            timers: RefCell::default(),
            panels,
            servers,
        }
    }

    /// When the next timer is due.
    pub(crate) fn next_timer(&self) -> Option<Instant> {
        self.timers.borrow().values().min().copied()
    }

    /// The timers that are due, the earliest one first.
    pub(crate) fn due(&self, now: Instant) -> Vec<String> {
        let mut timers = self.timers.borrow_mut();
        let mut due: Vec<(Instant, String)> = timers
            .extract_if(.., |_, time| *time <= now)
            .map(|(name, time)| (time, name))
            .collect();
        due.sort_unstable();
        due.into_iter().map(|(_, name)| name).collect()
    }
}

pub(crate) fn kept(error: &KeepError) -> Fault {
    match error {
        KeepError::Key => Fault::wrong(error.to_string()),
        KeepError::Full | KeepError::Database(_) => Fault::failed(error),
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "all calls are made in the same way"
)]
impl Visitor {
    fn keep(&self) -> Answer<&Keep> {
        let keep = self.own.keep.as_ref();
        keep.ok_or_else(|| Fault::failed("nothing can be kept at the moment"))
    }

    pub(crate) fn keep_get(&self, key: String) -> Answer<Option<Vec<u8>>> {
        self.keep()?.get(&key).map_err(|error| kept(&error))
    }

    pub(crate) fn keep_set(&self, key: String, value: Vec<u8>) -> Answer<()> {
        self.keep()?.set(&key, &value).map_err(|error| kept(&error))
    }

    pub(crate) fn keep_remove(&self, key: String) -> Answer<()> {
        self.keep()?.remove(&key).map_err(|error| kept(&error))
    }

    pub(crate) fn keep_keys(&self, prefix: String) -> Answer<Vec<String>> {
        self.keep()?.keys(&prefix).map_err(|error| kept(&error))
    }

    pub(crate) fn clock_now(&self) -> u64 {
        self.shared.clock.now().as_millis()
    }

    #[expect(clippy::unused_self, reason = "all calls are made in the same way")]
    pub(crate) fn clock_offset(&self) -> i32 {
        ZonedDateTime::now().offset().seconds() / 60
    }

    pub(crate) fn clock_after(&self, milliseconds: u64, name: String) -> Answer<()> {
        if name.len() > NAME {
            return Err(Fault::wrong("the name of a timer has up to 200 bytes"));
        }
        let mut timers = self.own.timers.borrow_mut();
        if timers.len() >= TIMERS && !timers.contains_key(&name) {
            return Err(Fault::failed("a plugin has up to 100 timers"));
        }
        let wait = Duration::from_millis(milliseconds).min(LONGEST);
        timers.insert(name, self.instant() + wait);
        Ok(())
    }

    /// The moment that timers go by. While a plugin is tried, somebody can let a whole day pass at
    /// once, because nobody waits for that.
    pub(crate) fn instant(&self) -> Instant {
        let now = Instant::now();
        if self.shared.is_trial {
            now + self.shared.clock.own().since(Timestamp::now())
        } else {
            now
        }
    }

    pub(crate) fn clock_cancel(&self, name: String) {
        self.own.timers.borrow_mut().remove(&name);
    }

    pub(crate) fn web_fetch(&self, request: Request) -> Answer<Response> {
        self.allowed(Need::Web)?;
        let server = web::server(&request.address, &self.own.servers)?;
        self.status.asked(&server);
        if self.shared.is_trial {
            return Err(Fault::failed("there is no network while a plugin is tried"));
        }
        web::fetch(request, &self.own.servers)
    }

    pub(crate) fn log_write(&self, level: LogLevel, text: String) {
        self.status.note(self.shared.clock.now(), level, &text);
    }

    pub(crate) fn window_open(&self, panel: String) -> Answer<()> {
        let Who::Plugin(plugin) = &self.who else {
            return Err(Fault::Unknown);
        };
        if !self.own.panels.contains(&panel) {
            return Err(Fault::wrong("plugin.toml does not know this panel"));
        }
        // Nothing opens by itself while the user does something else.
        self.was_pressed()?;
        self.shared.tell(News::Open(plugin.clone(), panel));
        Ok(())
    }

    /// An address can carry anything out, for example what somebody has written. So a page is like
    /// any other server.
    pub(crate) fn window_visit(&self, address: String) -> Answer<()> {
        self.allowed(Need::Web)?;
        self.was_pressed()?;
        let is_odd = |c: char| c.is_control() || c.is_whitespace();
        if address.len() > 2000 || address.chars().any(is_odd) {
            return Err(Fault::wrong("this is not an address"));
        }
        let server = web::server(&address, &self.own.servers)?;
        self.status.asked(&server);
        self.shared.tell(News::Visit(address));
        Ok(())
    }

    pub(crate) fn window_close(&self) {
        if let Who::Plugin(plugin) = &self.who {
            self.shared.tell(News::Close(plugin.clone()));
        }
    }

    pub(crate) fn window_redraw(&self) {
        if let Who::Plugin(plugin) = &self.who {
            self.shared.tell(News::Redraw(plugin.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_come_in_their_order() {
        let own = Own::default();
        let now = Instant::now();
        let later = |milliseconds| now + Duration::from_millis(milliseconds);
        let timers = [("b", 20), ("a", 30), ("c", 10), ("d", 900)];
        own.timers
            .borrow_mut()
            .extend(timers.map(|(name, time)| (name.to_owned(), later(time))));
        assert_eq!(own.next_timer(), Some(later(10)));
        assert_eq!(own.due(later(5)), Vec::<String>::new());
        assert_eq!(own.due(later(40)), ["c", "b", "a"]);
        assert_eq!(own.next_timer(), Some(later(900)));
    }
}
