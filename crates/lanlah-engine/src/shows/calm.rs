//! Holds a show back for as long as that is of use, and no longer.
//!
//! Pictures arrive a little earlier or later, and what gets lost has to be sent again. Whoever
//! shows each of them as early as possible sees a show that stutters. If everything is seen a
//! moment later, nobody notices anything of that, and large pictures may take their time, so
//! they can be better. But whoever talks to each other does not want to wait.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use lanlah_wire::control::Style;

/// How far this looks back.
const WINDOW: Duration = Duration::from_secs(20);
/// With fewer pictures than this, nobody knows anything yet.
const FEW: usize = 20;
/// The share of the pictures that should be there in time.
const MOSTLY: f64 = 0.98;
/// Nobody notices so many seconds. If there are more, this much is added to be sure.
const EVEN: f64 = 0.045;
const SPARE: f64 = 0.05;
/// How many seconds something is held back at most, and while people talk to each other.
const MOST: f64 = 2.0;
const MOST_TALKING: f64 = 0.15;
/// Whoever wants a clear show in any case waits for at least so long.
const CLEAR: f64 = 1.0;
/// How many seconds it changes in a second. Nobody notices that things go a little slower or
/// faster, and that is what a voice can do. As soon as somebody has something to say, it has to go
/// faster.
const SLOWER: f64 = 0.10;
const FASTER: f64 = 0.10;
const HURRY: f64 = 0.20;
/// Smaller changes are not worth telling anybody.
const NOTICEABLE: f64 = 0.004;

/// Finds out for how long a show has to be held back.
#[derive(Debug)]
pub(super) struct Calm {
    start: Instant,
    /// When pictures arrived, and how many seconds later than they were made.
    late: VecDeque<(Instant, f64)>,
    /// The latest one since this was looked at last.
    latest: f64,
    /// For how many seconds everything is held back at the moment, and what it was the last time
    /// that somebody heard of it.
    hold: f64,
    told: f64,
    looked: Instant,
}

/// For how many seconds a show may be held back, at least and at most.
fn limits(style: Style, is_talking: bool) -> (f64, f64) {
    match style {
        Style::Quick => (0.0, 0.0),
        Style::Automatic if is_talking => (0.0, MOST_TALKING),
        Style::Automatic => (0.0, MOST),
        Style::Clear => (CLEAR, MOST),
    }
}

impl Calm {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            start: now,
            late: VecDeque::new(),
            latest: f64::MIN,
            hold: 0.0,
            told: 0.0,
            looked: now,
        }
    }

    /// A picture is there that was made at this time of the show.
    pub(super) fn picture(&mut self, now: Instant, made: Duration) {
        let arrived = now.saturating_duration_since(self.start).as_secs_f64();
        let late = arrived - made.as_secs_f64();
        self.late.push_back((now, late));
        self.latest = self.latest.max(late);
        let is_old = |time: Instant| now.saturating_duration_since(time) > WINDOW;
        while self.late.front().is_some_and(|(time, _)| is_old(*time)) {
            self.late.pop_front();
        }
    }

    /// How many seconds would be enough for nearly all pictures, and for the latest one since
    /// this was asked for last.
    fn needs(&mut self) -> Option<(f64, f64)> {
        let latest = std::mem::replace(&mut self.latest, f64::MIN);
        if self.late.len() < FEW {
            return None;
        }
        let mut late: Vec<f64> = self.late.iter().map(|(_, late)| *late).collect();
        let place = ((late.len() as f64 * MOSTLY) as usize).min(late.len() - 1);
        let (before, usual, _) = late.select_nth_unstable_by(place, f64::total_cmp);
        let quickest = before.iter().copied().fold(*usual, f64::min);
        let enough = |late: f64| {
            let spread = late - quickest;
            if spread < EVEN { 0.0 } else { spread + SPARE }
        };
        Some((enough(*usual), enough(latest)))
    }

    /// For how long everything is held back.
    pub(super) fn hold(&self) -> Duration {
        Duration::from_secs_f64(self.hold)
    }

    /// Finds out whether that has to change. `is_talking` says whether anybody has said something
    /// lately, apart from whoever shows it.
    pub(super) fn look(
        &mut self,
        now: Instant,
        style: Style,
        is_talking: bool,
    ) -> Option<Duration> {
        let passed = now.saturating_duration_since(self.looked).as_secs_f64();
        self.looked = now;
        let (least, most) = limits(style, is_talking);
        let (usual, latest) = self.needs().unwrap_or_default();
        let goal = usual.clamp(least, most);
        if self.late.len() < FEW && self.hold < least {
            // Nothing was seen yet, so nobody notices.
            self.hold = least;
        } else if latest.min(most) > self.hold {
            // The show has stood still for that long anyway.
            self.hold = latest.min(most);
        } else {
            let faster = if self.hold > most { HURRY } else { FASTER };
            let step = goal - self.hold;
            self.hold += step.clamp(-faster * passed, SLOWER * passed);
        }
        let news = (self.hold - self.told).abs();
        let is_there = (self.hold - goal).abs() < f64::EPSILON;
        (news > NOTICEABLE || is_there && news > 0.0).then(|| {
            self.told = self.hold;
            self.hold()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(20);

    /// Lets a show go on for so many seconds. Pictures need so many milliseconds. Returns for how
    /// many milliseconds it was held back in the end, and how many pictures came too late.
    fn run(
        calm: &mut Calm,
        clock: &mut Duration,
        seconds: u32,
        (style, is_talking): (Style, bool),
        late: impl Fn(u32) -> u64,
    ) -> (u128, u32) {
        let start = calm.start;
        let mut missed = 0;
        for tick in 0..seconds * 50 {
            let made = *clock;
            *clock += TICK;
            let late = Duration::from_millis(late(tick));
            missed += u32::from(late > calm.hold() + Duration::from_millis(60));
            calm.picture(start + made + late, made);
            if tick % 5 == 0 {
                calm.look(start + made + late, style, is_talking);
            }
        }
        (calm.hold().as_millis(), missed)
    }

    #[test]
    fn a_good_connection_does_not_wait_for_anything() {
        let (mut calm, mut clock) = (Calm::new(Instant::now()), Duration::ZERO);
        let even = |tick| 20 + u64::from(tick % 7) * 3;
        for style in [Style::Automatic, Style::Quick] {
            let (hold, _) = run(&mut calm, &mut clock, 30, (style, false), even);
            assert_eq!(hold, 0);
        }
        // Unless somebody wants that.
        let (hold, _) = run(&mut calm, &mut clock, 30, (Style::Clear, false), even);
        assert_eq!(hold, 1000);
    }

    #[test]
    fn it_waits_as_long_as_it_has_to() {
        let (mut calm, mut clock) = (Calm::new(Instant::now()), Duration::ZERO);
        // Every now and then, something has to be sent again, and is 300 ms late.
        let restless = |tick| if tick % 25 == 24 { 320 } else { 20 };
        let calmly = (Style::Automatic, false);
        let (hold, missed) = run(&mut calm, &mut clock, 30, calmly, restless);
        assert!((330..380).contains(&hold), "{hold}");
        assert!(missed < 4, "{missed}");
        let (_, missed) = run(&mut calm, &mut clock, 60, calmly, restless);
        assert_eq!(missed, 0);
        // Somebody has something to say, so it goes faster, but not all at once.
        let talking = (Style::Automatic, true);
        let (hold, _) = run(&mut calm, &mut clock, 1, talking, restless);
        assert!((130..=180).contains(&hold), "{hold}");
        let (hold, _) = run(&mut calm, &mut clock, 5, talking, restless);
        assert_eq!(hold, 150);
        // When it is over, nobody waits any more after a while.
        let (hold, _) = run(&mut calm, &mut clock, 40, calmly, |_| 20);
        assert_eq!(hold, 0);
    }

    #[test]
    fn it_goes_slowly_unless_nothing_moves_anyway() {
        let (mut calm, mut clock) = (Calm::new(Instant::now()), Duration::ZERO);
        let calmly = (Style::Automatic, false);
        run(&mut calm, &mut clock, 10, calmly, |_| 20);
        // Everybody has seen something already, so the choice of somebody takes some seconds.
        let (hold, _) = run(&mut calm, &mut clock, 4, (Style::Clear, false), |_| 20);
        assert!((350..450).contains(&hold), "{hold}");
        run(&mut calm, &mut clock, 10, (Style::Clear, false), |_| 20);
        let (hold, _) = run(&mut calm, &mut clock, 2, (Style::Quick, false), |_| 20);
        assert!((550..650).contains(&hold), "{hold}");
        // Nobody waits for ever, no matter how bad it is.
        let (hold, _) = run(&mut calm, &mut clock, 30, calmly, |tick| {
            if tick % 9 == 0 { 9000 } else { 20 }
        });
        assert_eq!(hold, 2000);
    }
}
