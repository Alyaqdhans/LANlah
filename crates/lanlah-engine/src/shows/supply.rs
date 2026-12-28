//! What is known about the line of the user.
//!
//! Pictures of the user leave through it, and so does everything that they hand on for others.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lanlah_net::{Line, Link, Upload, measure};
use lanlah_wire::id::PeerId;
use tokio::sync::mpsc;

use super::Cue;

/// When nobody has needed the line for so long, it may be another one the next time.
const FORGET: Duration = Duration::from_secs(60);
/// Bytes around everything that fits into a packet, and how much that is.
const AROUND: usize = 60;
const PACKET: usize = 1400;

/// The bytes that something of this size needs on a line, with everything around it.
pub(super) const fn on_the_line(size: usize) -> usize {
    size + size.div_ceil(PACKET) * AROUND
}

/// The one in the middle.
pub(super) fn middle(ages: impl Iterator<Item = Duration>) -> Duration {
    let mut ages: Vec<_> = ages.collect();
    ages.sort_unstable();
    let middle = ages.get(ages.len().saturating_sub(1) / 2);
    middle.copied().unwrap_or_default()
}

/// What a show needs of the line.
pub(super) struct Need {
    /// So many others measure theirs first.
    pub(super) turn: usize,
    /// Whether more would be of use.
    pub(super) is_wanted: bool,
    /// For how long things usually wait.
    pub(super) age: Duration,
    /// The connections that need the line.
    pub(super) links: Vec<Link>,
}

/// What is known about the line of the user.
pub(super) struct Supply {
    line: Arc<Line>,
    upload: Upload<PeerId>,
    is_limited: bool,
    /// When somebody has needed it at last.
    needed: Option<Instant>,
    stage: mpsc::UnboundedSender<Cue>,
}

impl Supply {
    pub(super) fn new(
        line: Arc<Line>,
        limit: Option<f64>,
        stage: mpsc::UnboundedSender<Cue>,
    ) -> Self {
        let mut supply = Self {
            line,
            upload: Upload::default(),
            is_limited: false,
            needed: None,
            stage,
        };
        supply.set_limit(limit);
        supply
    }

    /// So many bytes per second may leave at most, no matter to whom.
    pub(super) fn set_limit(&mut self, limit: Option<f64>) {
        self.is_limited = limit.is_some();
        self.line.set_limit(limit);
        self.upload.set_limit(limit);
    }

    /// Bytes per second that can leave, if that was measured.
    pub(super) fn measurement(&self) -> Option<f64> {
        self.upload.known().filter(|_| self.upload.is_measured())
    }

    /// Whether the user allows only so much.
    pub(super) const fn is_limited(&self) -> bool {
        self.is_limited
    }

    /// Bytes per second that can leave, if anybody knows.
    pub(super) fn known(&self) -> Option<f64> {
        self.upload.known()
    }

    /// Bytes per second that are free for what somebody else shows.
    pub(super) fn free(&self, owner: PeerId) -> f64 {
        self.upload.free(owner)
    }

    /// Something was sent for what the user shows, or somebody else.
    pub(super) fn spend(&mut self, owner: Option<PeerId>, bytes: usize) {
        if bytes > 0 {
            self.upload.spend(owner, bytes);
        }
    }

    /// Looks after the line for everything that needs it. Do this about twenty times a second.
    pub(super) fn look(&mut self, needs: Vec<Need>) {
        let now = Instant::now();
        self.upload.look(now);
        let Some(turn) = needs.iter().map(|need| need.turn).min() else {
            let is_over = |needed: &mut Instant| now.duration_since(*needed) > FORGET;
            if self.needed.take_if(is_over).is_some() {
                self.upload.forget();
                self.line.set_known(None);
            }
            return;
        };
        self.needed = Some(now);
        let is_wanted = needs.iter().any(|need| need.is_wanted);
        let age = needs.iter().map(|need| need.age).max().unwrap_or_default();
        let Some(probe) = self.upload.review(now, is_wanted, turn, age) else {
            return;
        };
        let mut links: Vec<_> = needs.into_iter().flat_map(|need| need.links).collect();
        links.sort_unstable_by_key(Link::id);
        links.dedup_by_key(|link| link.id());
        let stage = self.stage.clone();
        tokio::spawn(async move {
            let rate = measure(&links, probe).await;
            // The engine may already be gone while quitting.
            drop(stage.send(Cue::Measured(rate)));
        });
    }

    /// Takes in how many bytes per second can leave. If that is not known, somebody tries again
    /// soon.
    pub(super) fn measured(&mut self, rate: Option<f64>) {
        if let Some(rate) = rate {
            let now = Instant::now();
            tracing::debug!(megabits = rate * 8e-6, "measured the line");
            self.needed.get_or_insert(now);
            let believed = self.upload.found(now, rate);
            self.line.set_known(Some(believed));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_in_the_middle_counts() {
        let middle = |ages: &[u64]| {
            let ages = ages.iter().map(|age| Duration::from_millis(*age));
            middle(ages).as_millis()
        };
        assert_eq!(middle(&[]), 0);
        assert_eq!(middle(&[7]), 7);
        assert_eq!(middle(&[900, 1, 3]), 3);
        assert_eq!(middle(&[900, 1, 3, 800]), 3);
    }
}
