//! A colour that takes its time when it becomes another one.

use iced::Color;

use super::motion::{GLIDE, Spring};
use super::theme::{distance, mix};

/// Smaller steps are on the way from day to night, and everything else goes with them.
const STEP: f32 = 0.14;

/// What is between the colour something had and the one it has now.
pub(super) struct Blend {
    /// The colour it has been told last.
    known: Option<Color>,
    /// Where it comes from.
    from: Color,
    /// How much of the way is behind it.
    way: Spring,
}

impl Default for Blend {
    fn default() -> Self {
        Self {
            known: None,
            from: Color::TRANSPARENT,
            way: Spring::at(1.0, GLIDE),
        }
    }
}

impl Blend {
    /// It belongs to something else now, which has always had its colour.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Goes to this colour from now on.
    pub(super) fn aim(&mut self, color: Color) {
        let before = self.known.replace(color);
        if let Some(before) = before.filter(|before| distance(*before, color) > STEP) {
            self.from = self.over(before);
            self.way.jump(0.0);
            self.way.aim(1.0);
        }
    }

    pub(super) fn is_moving(&self) -> bool {
        self.way.is_moving()
    }

    pub(super) fn step(&mut self, seconds: f32) {
        self.way.step(seconds);
    }

    /// What can be seen on the way to this colour.
    pub(super) fn over(&self, color: Color) -> Color {
        if self.is_moving() {
            mix(self.from, color, self.way.value().clamp(0.0, 1.0))
        } else {
            color
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JADE: Color = Color::from_rgb8(99, 203, 155);
    const GREY: Color = Color::from_rgb8(138, 147, 145);

    #[test]
    fn a_colour_becomes_another_one_without_a_jump() {
        let mut blend = Blend::default();
        blend.aim(JADE);
        assert!(!blend.is_moving(), "it has always been like that");
        blend.aim(GREY);
        let mut before = blend.over(GREY);
        assert_eq!(before, JADE);
        let mut pictures = 0;
        while blend.is_moving() {
            if pictures == 6 {
                // They are back before it is over.
                blend.aim(JADE);
            }
            blend.step(1.0 / 60.0);
            let after = blend.over(if pictures < 6 { GREY } else { JADE });
            let step = (after.r - before.r).abs() + (after.g - before.g).abs();
            assert!(step < 0.12, "{pictures}: {step}");
            before = after;
            pictures += 1;
            assert!(pictures < 120);
        }
        assert_eq!(before, JADE);
    }

    #[test]
    fn what_changes_with_everything_else_does_not_lag_behind() {
        let day = Color::from_rgb8(11, 102, 68);
        let mut blend = Blend::default();
        for step in 0..=20_u8 {
            let color = mix(day, JADE, f32::from(step) / 20.0);
            blend.aim(color);
            assert_eq!(blend.over(color), color);
        }
        blend.forget();
        blend.aim(day);
        assert!(!blend.is_moving(), "somebody else stands there now");
    }
}
