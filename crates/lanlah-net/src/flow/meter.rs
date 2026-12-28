//! Hands data to a connection at the pace the network can take.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Gauge, Urgency};

/// How much time is made up for when a timer was late. Two packets are always fine, or a slow
/// line would never get what it can take.
const PATIENCE: Duration = Duration::from_millis(4);

/// Hands data to a connection at the pace the network can take.
#[derive(Debug)]
pub(crate) struct Meter {
    gauge: Arc<Gauge>,
    /// Bytes that may be handed over right away.
    credit: f64,
    /// Bytes of files among them.
    patient: f64,
    updated: Instant,
    /// Which news from the network is known.
    news: u64,
    /// Bytes that were on their way at that time.
    in_flight: u64,
    /// Bytes that were handed over since that news.
    since: u64,
}

impl Meter {
    pub(crate) fn new(gauge: Arc<Gauge>, now: Instant) -> Self {
        Self {
            gauge,
            credit: 0.0,
            patient: 0.0,
            updated: now,
            news: 0,
            in_flight: 0,
            since: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn gauge(&self) -> &Gauge {
        &self.gauge
    }

    /// How many packets of the given size may be handed over now.
    ///
    /// Call this only while something is waiting: when the answer is not enough
    /// for all of it, the network is asked for more.
    pub(crate) fn packets(&mut self, now: Instant, size: usize, urgency: Urgency) -> usize {
        let figures = self.gauge.read();
        if figures.news != self.news {
            self.news = figures.news;
            self.since = 0;
        }
        self.in_flight = figures.in_flight;
        let size = size as f64;
        let elapsed = now.saturating_duration_since(self.updated);
        self.updated = now;
        let earned = figures.rate * elapsed.as_secs_f64();
        let most = (figures.rate * PATIENCE.as_secs_f64()).max(2.0 * size);
        self.credit = (self.credit + earned).min(most);
        self.patient = (self.patient + figures.patient * earned).min(most);
        let credit = match urgency {
            Urgency::Urgent => self.credit,
            Urgency::Patient => self.credit.min(self.patient),
        };
        let room = figures.window - (self.in_flight + self.since) as f64;
        (credit.min(room) / size).max(0.0) as usize
    }

    /// Notes that something was handed over.
    pub(crate) fn spend(&mut self, bytes: usize, urgency: Urgency) {
        self.credit -= bytes as f64;
        if urgency == Urgency::Patient {
            self.patient -= bytes as f64;
        }
        self.since += bytes as u64;
        self.gauge.spend(bytes, self.in_flight + self.since);
    }

    /// Notes that something has to wait, and says when to try again. News from
    /// the network may allow it earlier.
    pub(crate) fn wait(&self, size: usize, urgency: Urgency) -> Duration {
        self.gauge.want(urgency);
        let figures = self.gauge.read();
        let (credit, rate) = match urgency {
            Urgency::Urgent => (self.credit, figures.rate),
            Urgency::Patient => (self.patient, figures.rate * figures.patient),
        };
        let seconds = (size as f64 - credit) / rate.max(1.0);
        Duration::from_secs_f64(seconds.clamp(0.0001, 1.0))
    }
}
