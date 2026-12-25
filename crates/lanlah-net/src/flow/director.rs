//! Decides which pictures everybody who watches a stream gets.
//!
//! Encoding is expensive, so everybody gets the same pictures if possible. When
//! somebody has much less room than others, there is a second layer with lighter
//! pictures, so that they do not spoil it for everybody else.

use std::time::{Duration, Instant};

use super::{Pilot, View};

/// How many layers there are at most.
pub const LAYERS: usize = 2;
/// Somebody with less than this share of the room of the best connection gets
/// lighter pictures.
const FAR_BEHIND: f64 = 0.33;
/// And with more than this share, they get the good ones again.
const CLOSE: f64 = 0.5;
/// How long somebody stays with a layer at least.
const STAY: Duration = Duration::from_secs(4);
/// Fresh starts are large, so there is some time between them.
const FRESH: Duration = Duration::from_millis(300);

/// Which pictures somebody gets.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    layer: usize,
    /// Since when they get pictures of this layer.
    since: Instant,
    /// Whether they cannot do anything with a picture that builds on others.
    needs_start: bool,
}

impl Place {
    /// For somebody who begins to watch.
    #[must_use]
    pub const fn new(now: Instant) -> Self {
        Self {
            layer: 0,
            since: now,
            needs_start: true,
        }
    }

    /// They have missed pictures, and only one that builds on no other helps.
    pub const fn restart(&mut self) {
        self.needs_start = true;
    }

    /// The layer whose pictures they get.
    #[must_use]
    pub const fn layer(&self) -> usize {
        self.layer
    }

    /// Whether a picture is for them. `is_start` says that it does not build on
    /// any other. When it is for them, they are expected to get it.
    pub fn takes(&mut self, layer: usize, is_start: bool) -> bool {
        let takes = self.layer == layer && (is_start || !self.needs_start);
        self.needs_start &= !takes;
        takes
    }
}

/// What a layer has to look like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Bits per second.
    pub bits: f64,
    /// Whether the next picture may not build on any other.
    pub is_start: bool,
}

/// Decides which pictures everybody who watches a stream gets.
#[derive(Clone, Debug, Default)]
pub struct Director {
    pilots: [Pilot; LAYERS],
    /// When a layer got a fresh start.
    fresh: [Option<Instant>; LAYERS],
}

impl Director {
    /// Looks at everybody who watches, and says what every layer has to look like
    /// from now on that somebody gets. None of them has more than `most` bits per
    /// second. Do this about ten times a second.
    ///
    /// Drop what waits for those whose view [is hopeless](View::is_hopeless).
    pub fn direct(
        &mut self,
        now: Instant,
        everybody: &mut [(&mut Place, View)],
        most: f64,
    ) -> [Option<Cut>; LAYERS] {
        let best = everybody
            .iter()
            .map(|(_, view)| view.rate)
            .fold(0.0, f64::max)
            .min(most / 8.0);
        for (place, view) in everybody.iter_mut() {
            if view.is_hopeless() {
                place.restart();
            }
            let layer = arrange(place.layer, view.rate / best.max(1.0));
            if layer != place.layer && now.saturating_duration_since(place.since) > STAY {
                place.layer = layer;
                place.since = now;
                place.restart();
            }
        }
        std::array::from_fn(|layer| {
            let watching = everybody.iter().filter(|(place, _)| place.layer == layer);
            if watching.clone().next().is_none() {
                self.pilots[layer] = Pilot::default();
                return None;
            }
            let is_recent = |time| now.saturating_duration_since(time) <= FRESH;
            let is_start = watching.clone().any(|(place, _)| place.needs_start)
                && !self.fresh[layer].is_some_and(is_recent);
            if is_start {
                self.fresh[layer] = Some(now);
            }
            let views = watching.map(|(_, view)| *view);
            Some(Cut {
                bits: self.pilots[layer].steer(now, views, most),
                is_start,
            })
        })
    }
}

/// The layer for somebody whose connection has this share of the room that the
/// best one has.
fn arrange(layer: usize, share: f64) -> usize {
    match layer {
        0 if share < FAR_BEHIND => 1,
        1 if share > CLOSE => 0,
        _ => layer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::Backlog;

    fn view(megabits: f64) -> View {
        View {
            rate: megabits * 1e6 / 8.0,
            backlog: Backlog::default(),
        }
    }

    #[test]
    fn whoever_is_far_behind_gets_lighter_pictures() {
        assert_eq!(arrange(0, 0.9), 0);
        assert_eq!(arrange(0, 0.4), 0);
        assert_eq!(arrange(0, 0.2), 1);
        // Nobody goes back and forth.
        assert_eq!(arrange(1, 0.4), 1);
        assert_eq!(arrange(1, 0.6), 0);
    }

    #[test]
    fn nobody_gets_a_picture_that_they_cannot_use() {
        let now = Instant::now();
        let mut director = Director::default();
        let mut place = Place::new(now);
        assert!(!place.takes(0, false));
        assert!(!place.takes(1, true));
        let cuts = director.direct(now, &mut [(&mut place, view(50.0))], 10e6);
        assert!(cuts[0].is_some_and(|cut| cut.is_start));
        assert_eq!(cuts[1], None);
        assert!(place.takes(0, true));
        assert!(place.takes(0, false));
        // There is some time between two fresh starts.
        place.restart();
        let soon = now + FRESH / 3;
        let cuts = director.direct(soon, &mut [(&mut place, view(50.0))], 10e6);
        assert!(cuts[0].is_some_and(|cut| !cut.is_start));
        let later = now + 2 * FRESH;
        let cuts = director.direct(later, &mut [(&mut place, view(50.0))], 10e6);
        assert!(cuts[0].is_some_and(|cut| cut.is_start));
    }
}
