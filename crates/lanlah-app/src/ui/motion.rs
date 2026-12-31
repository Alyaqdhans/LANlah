//! Movement that can be interrupted at any time.
//!
//! Everything that moves is a [`Spring`]. It starts in the picture after the
//! touch, and a new target takes over from the current place and speed, so
//! nothing ever jumps or has to finish first. Nothing is drawn while nothing
//! moves.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use iced::advanced::Shell;
use iced::time::Instant;

/// How long it takes to give way under a finger, in seconds.
pub(crate) const PRESS: f32 = 0.14;
/// How long the scroll wheel takes to arrive.
pub(crate) const SCROLL: f32 = 0.18;
/// How long something takes to change its place or size.
pub(crate) const GLIDE: f32 = 0.32;
/// How long something takes to unroll.
pub(crate) const UNROLL: f32 = 0.28;

/// The first step, so that the first picture after a touch already differs.
const FIRST_STEP: f32 = 1.0 / 60.0;
/// The longest step between two pictures. After a pause, movement continues
/// where it was instead of skipping ahead.
const LONGEST_STEP: f32 = 0.034;
/// Time between two pictures of something that swings by itself.
const SWING: Duration = Duration::from_millis(16);
/// The same while the user is busy with another window.
const SWING_ASIDE: Duration = Duration::from_millis(66);
/// Time between two pictures of something that moves slowly.
const CREEP: Duration = Duration::from_millis(33);
/// The same while the user is busy with another window.
const CREEP_ASIDE: Duration = Duration::from_millis(250);

/// Whether everything arrives at once.
static IS_STILL: AtomicBool = AtomicBool::new(false);

/// Turns movement on and off everywhere.
pub(crate) fn allow(on: bool) {
    IS_STILL.store(!on, Ordering::Relaxed);
}

/// Whether things move.
pub(crate) fn is_allowed() -> bool {
    !IS_STILL.load(Ordering::Relaxed)
}

/// Whether the user is busy with another window.
static IS_ASIDE: AtomicBool = AtomicBool::new(false);

/// Tells everything that swings whether the user is busy with another window.
pub(crate) fn step_aside(is_aside: bool) {
    IS_ASIDE.store(is_aside, Ordering::Relaxed);
}

/// Whether the user is busy with another window.
pub(crate) fn is_aside() -> bool {
    IS_ASIDE.load(Ordering::Relaxed)
}

/// Asks for the next picture of something that may swing for hours. It takes
/// fewer pictures than something that follows a finger, and leaves the computer
/// alone while the user is busy with another window, for instance a game.
pub(crate) fn keep_swinging<Message>(shell: &mut Shell<'_, Message>, now: Instant) {
    let pause = if IS_ASIDE.load(Ordering::Relaxed) || !is_allowed() {
        SWING_ASIDE
    } else {
        SWING
    };
    shell.request_redraw_at(now + pause);
}

/// Asks for the next picture of something that moves so slowly that few pictures are enough.
pub(crate) fn keep_creeping<Message>(shell: &mut Shell<'_, Message>, now: Instant) {
    let is_aside = IS_ASIDE.load(Ordering::Relaxed) || !is_allowed();
    shell.request_redraw_at(now + if is_aside { CREEP_ASIDE } else { CREEP });
}

/// How many times slower than usual everything moves, so that tests can look at
/// every step.
#[cfg(feature = "remote")]
static SLOWNESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// Makes all movement slower.
#[cfg(feature = "remote")]
pub(crate) fn slow_down(times: u32) {
    SLOWNESS.store(times.max(1), Ordering::Relaxed);
}

/// A way from 0 to 1 that sets off gently and arrives gently, for whatever takes a certain time.
pub(crate) fn gently(share: f32) -> f32 {
    let share = share.clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// A value that is pulled to its target and keeps its speed when that changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spring {
    value: f32,
    speed: f32,
    target: f32,
    /// How long it takes, in seconds.
    response: f32,
}

impl Spring {
    /// A spring at rest.
    pub(crate) const fn at(value: f32, response: f32) -> Self {
        Self {
            value,
            speed: 0.0,
            target: value,
            response,
        }
    }

    /// Where it is.
    pub(crate) const fn value(&self) -> f32 {
        self.value
    }

    /// Where it goes.
    pub(crate) const fn target(&self) -> f32 {
        self.target
    }

    /// Whether another picture is needed.
    #[expect(clippy::float_cmp, reason = "it is set to the target on arrival")]
    pub(crate) fn is_moving(&self) -> bool {
        self.value != self.target || self.speed != 0.0
    }

    /// Whether it goes to about this place already.
    pub(crate) fn aims_at(&self, target: f32) -> bool {
        (self.target - target).abs() < 0.01
    }

    /// Goes there from now on, or keeps going there.
    pub(crate) fn aim(&mut self, target: f32) {
        self.target = target;
        if !is_allowed() {
            self.jump(target);
        }
    }

    /// Takes so long from now on, in seconds.
    pub(crate) const fn take(&mut self, response: f32) {
        self.response = response;
    }

    /// Is somewhere else at once.
    pub(crate) const fn jump(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.speed = 0.0;
    }

    /// Is put somewhere else, but still goes to its target.
    pub(crate) fn displace(&mut self, by: f32) {
        self.value += by;
        self.aim(self.target);
    }

    /// Moves on. The result does not depend on how many pictures there are.
    pub(crate) fn step(&mut self, seconds: f32) {
        if !self.is_moving() || seconds <= 0.0 {
            return;
        }
        // The exact solution for a spring that arrives without swinging.
        let omega = TAU / self.response;
        let distance = self.value - self.target;
        let pull = self.speed + omega * distance;
        let decay = (-omega * seconds).exp();
        self.value = self.target + (distance + pull * seconds) * decay;
        self.speed = (self.speed - pull * omega * seconds) * decay;
        let scale = self.target.abs().max(distance.abs()).max(1.0);
        if (self.value - self.target).abs() < scale * 0.0005 && self.speed.abs() < scale * 0.02 {
            self.jump(self.target);
        }
    }
}

/// Measures the time between pictures.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace(Option<Instant>);

impl Pace {
    /// Nothing has moved yet.
    pub(crate) const fn resting() -> Self {
        Self(None)
    }

    /// Seconds since the previous picture. A picture can be prepared several
    /// times; only the first time counts.
    pub(crate) fn tick(&mut self, now: Instant) -> f32 {
        self.tick_within(now, LONGEST_STEP)
    }

    /// The same for something that has to be over in time, even if a slow computer has to leave
    /// pictures out: a step can take up to `longest`.
    pub(crate) fn tick_within(&mut self, now: Instant, longest: f32) -> f32 {
        let before = self.0.replace(now);
        let since = before.map_or(FIRST_STEP, |before| {
            now.saturating_duration_since(before).as_secs_f32()
        });
        #[cfg(feature = "remote")]
        let since = since / SLOWNESS.load(Ordering::Relaxed) as f32;
        since.min(longest)
    }

    /// Nothing moves. The time until something does will not count.
    pub(crate) const fn rest(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(spring: &mut Spring, seconds: f32, pictures: u32) {
        for _ in 0..pictures {
            spring.step(seconds / pictures as f32);
        }
    }

    #[test]
    fn it_arrives_without_passing_its_target() {
        let mut spring = Spring::at(0.0, GLIDE);
        spring.aim(100.0);
        let mut before = 0.0;
        for _ in 0..60 {
            spring.step(1.0 / 60.0);
            assert!(spring.value() >= before && spring.value() <= 100.0);
            before = spring.value();
        }
        assert_eq!(spring.value(), 100.0);
        assert!(!spring.is_moving());
    }

    #[test]
    fn the_first_picture_already_differs() {
        let mut spring = Spring::at(0.0, GLIDE);
        spring.aim(100.0);
        spring.step(1.0 / 60.0);
        assert!(spring.value() > 2.0, "{}", spring.value());
    }

    #[test]
    fn it_looks_the_same_at_any_frame_rate() {
        let mut slow = Spring::at(0.0, GLIDE);
        let mut fast = slow;
        slow.aim(100.0);
        fast.aim(100.0);
        run(&mut slow, 0.1, 3);
        run(&mut fast, 0.1, 24);
        assert!((slow.value() - fast.value()).abs() < 0.01);
    }

    #[test]
    fn a_change_of_mind_does_not_jump() {
        let mut spring = Spring::at(0.0, GLIDE);
        spring.aim(100.0);
        run(&mut spring, 0.08, 5);
        let before = spring.value();
        spring.aim(0.0);
        spring.step(0.001);
        assert!((spring.value() - before).abs() < 1.5);
        // It still carries on a little before it turns.
        assert!(spring.value() > before);
    }

    #[test]
    fn the_same_picture_takes_no_time() {
        let mut pace = Pace::default();
        let now = Instant::now();
        assert_eq!(pace.tick(now), FIRST_STEP);
        assert_eq!(pace.tick(now), 0.0);
        let later = now + Duration::from_millis(10);
        assert!((pace.tick(later) - 0.01).abs() < 1e-6);
        assert_eq!(pace.tick(later + Duration::from_secs(9)), LONGEST_STEP);
        let slow = later + Duration::from_secs(9) + Duration::from_millis(150);
        assert!((pace.tick_within(slow, 0.2) - 0.15).abs() < 1e-6);
    }
}
