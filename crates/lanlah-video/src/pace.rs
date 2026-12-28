//! Measures how often there really is a new picture.
//!
//! A film has 24 pictures in a second, no matter how many others would like to see. An
//! encoder that prepares for 60 of them makes every single one far smaller than there
//! is room for.

use std::time::{Duration, Instant};

/// After a longer pause than this, a picture does not become any larger. It would be on
/// its way for too long.
const LONGEST: Duration = Duration::from_millis(50);
/// How much the last picture counts when they come faster than before, and when they
/// come slower. Pictures that are too large do more harm than ones that are too small.
const FASTER: f32 = 0.3;
const SLOWER: f32 = 0.12;

/// How many times fewer pictures there seem to be at most, if so many could come in a second.
#[cfg(windows)]
pub(crate) fn scarcity(most: u32) -> u32 {
    (most as f32 * LONGEST.as_secs_f32()).ceil().max(1.0) as u32
}

/// Measures how often there really is a new picture.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    last: Option<Instant>,
    /// Usual time between two pictures, in seconds.
    interval: Option<f32>,
}

impl Pace {
    /// There is a new picture. Returns how many come in a second at the moment, which is
    /// never more than `most`.
    pub(crate) fn step(&mut self, now: Instant, most: u32) -> f32 {
        let shortest = 1.0 / most.max(1) as f32;
        let longest = LONGEST.as_secs_f32().max(shortest);
        let passed = self.last.replace(now).map_or(shortest, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let passed = passed.clamp(shortest, longest);
        let before = self.interval.unwrap_or(passed);
        let weight = if passed < before { FASTER } else { SLOWER };
        let interval = before + (passed - before) * weight;
        self.interval = Some(interval);
        1.0 / interval.clamp(shortest, longest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many pictures per second there seem to be after some pictures with these
    /// pauses.
    fn after(pace: &mut Pace, now: &mut Instant, pauses: &[u64]) -> f32 {
        let pauses = pauses.iter().cycle().take(24);
        pauses.fold(0.0, |_, pause| {
            *now += Duration::from_millis(*pause);
            pace.step(*now, 60)
        })
    }

    #[test]
    fn films_and_games_are_told_apart() {
        let (mut pace, mut now) = (Pace::default(), Instant::now());
        assert!((pace.step(now, 60) - 60.0).abs() < 0.1);
        let film = after(&mut pace, &mut now, &[42, 41]);
        assert!((23.0..27.0).contains(&film), "{film}");
        let game = after(&mut pace, &mut now, &[17, 16, 17]);
        assert!((55.0..60.1).contains(&game), "{game}");
        // A screen shows a film in time with its own pictures.
        let uneven = after(&mut pace, &mut now, &[33, 50]);
        assert!((23.0..33.0).contains(&uneven), "{uneven}");
        // Somebody who writes gets good pictures, but not at any price.
        let writing = after(&mut pace, &mut now, &[180, 250]);
        assert!((20.0..21.5).contains(&writing), "{writing}");
    }
}
