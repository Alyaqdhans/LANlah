//! Decides when the microphone is heard by others.

/// When others hear the microphone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activation {
    /// While somebody is talking.
    Voice {
        /// How loud it has to be, in decibels below the loudest possible sound.
        /// Without this only the voice itself counts.
        threshold: Option<f32>,
    },
    /// While a key is held.
    Key,
    /// Always.
    Always,
}

impl Default for Activation {
    fn default() -> Self {
        Self::Voice { threshold: None }
    }
}

/// How sure one has to be to hear a voice.
const VOICE: f32 = 0.75;
/// How sure one has to be to still hear it.
const STILL: f32 = 0.4;
/// Blocks for which the gate stays open after the last word.
const HOLD: u32 = 35;
/// Blocks for which it stays open after the key was released.
const RELEASE: u32 = 20;

/// Decides when the microphone is heard by others.
#[derive(Debug, Default)]
pub(crate) struct Gate {
    /// Blocks until it closes.
    open: u32,
}

impl Gate {
    pub(crate) fn is_open(&self) -> bool {
        self.open > 0
    }

    pub(crate) fn close(&mut self) {
        self.open = 0;
    }

    /// Looks at a block: how likely it contains a voice, how loud it is, and
    /// whether the key is held. Returns whether others should hear it.
    pub(crate) fn pass(
        &mut self,
        activation: Activation,
        voice: f32,
        decibels: f32,
        is_key_held: bool,
    ) -> bool {
        let is_wanted = match activation {
            Activation::Always => true,
            Activation::Key => is_key_held,
            Activation::Voice { threshold: None } => {
                voice > if self.is_open() { STILL } else { VOICE }
            }
            // Whoever sets a threshold wants to be heard above it.
            Activation::Voice {
                threshold: Some(threshold),
            } => decibels > threshold,
        };
        let hold = match activation {
            Activation::Key => RELEASE,
            _ => HOLD,
        };
        self.open = if is_wanted {
            hold
        } else {
            self.open.saturating_sub(1)
        };
        self.is_open()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_stays_open_between_words() {
        let mut gate = Gate::default();
        let voice = Activation::default();
        assert!(!gate.pass(voice, 0.5, -20.0, false), "not sure enough");
        assert!(gate.pass(voice, 0.9, -20.0, false));
        assert!(gate.pass(voice, 0.5, -20.0, false), "still sure enough");
        let blocks = (0..1000)
            .take_while(|_| gate.pass(voice, 0.0, -70.0, false))
            .count();
        assert!((30..40).contains(&blocks), "{blocks}");
    }

    #[test]
    fn a_threshold_replaces_the_judgement() {
        let mut gate = Gate::default();
        let loud = Activation::Voice {
            threshold: Some(-40.0),
        };
        assert!(!gate.pass(loud, 1.0, -50.0, false));
        assert!(gate.pass(loud, 0.0, -30.0, false));
    }

    #[test]
    fn only_the_key_counts_when_there_is_one() {
        let mut gate = Gate::default();
        assert!(!gate.pass(Activation::Key, 1.0, 0.0, false));
        assert!(gate.pass(Activation::Key, 0.0, -90.0, true));
        assert!(gate.pass(Activation::Key, 0.0, -90.0, false), "it lingers");
    }
}
