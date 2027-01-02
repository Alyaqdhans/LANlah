//! Waves that run along the line to somebody who stands on it.

/// A wave on its way, or what is left of it where it has arrived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Ripple {
    /// Where it arrives, from the left side of the window.
    pub(super) to: f32,
    /// How far it still is from there, along the line.
    pub(super) before: f32,
    /// How high it is. Below zero, the line gives way instead.
    pub(super) height: f32,
    /// How wide it is.
    pub(super) width: f32,
}

impl Ripple {
    /// How far it lifts the line this far behind the place where it arrives, or in front of it
    /// below zero.
    pub(super) fn rise(&self, way: f32) -> f32 {
        let far = (way + self.before) / self.width;
        self.height / far.cosh().powi(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_lifts_what_it_passes_and_nothing_else() {
        let ripple = Ripple {
            to: 300.0,
            before: 120.0,
            height: 7.0,
            width: 16.0,
        };
        assert!((ripple.rise(-120.0) - 7.0).abs() < f32::EPSILON);
        assert!(ripple.rise(-100.0) > 1.5 && ripple.rise(0.0) < 0.01);
        assert!((ripple.rise(-140.0) - ripple.rise(-100.0)).abs() < 0.001);
        // Far away there is nothing, whatever that means for the numbers.
        assert!(ripple.rise(1e6).abs() < f32::EPSILON);
    }
}
