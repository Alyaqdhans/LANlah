//! Makes the best of what the microphone hears.

use std::time::Instant;

use lanlah_hush::Hush;
use nnnoiseless::DenoiseState;
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate,
    NoiseSuppression, NoiseSuppressionLevel, Pipeline,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use crate::{BLOCK, RATE};

/// How many blocks have to take too long before something is done about it.
const CERTAIN: u32 = 300;
/// The share of a processor core that removing noise may take. Others need it as well.
const MOST: f32 = 0.4;
/// How much the last block counts for the average.
const NEW: f32 = 0.01;

/// Which noise is removed from a voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Noise {
    /// None. For music, or for very good microphones.
    Kept,
    /// Steady noise such as fans. The voice itself does not change.
    Steady,
    /// Most of what is not a voice, with next to no work.
    Most,
    /// Everything that is not a voice, such as keyboards and dogs. The voice is heard 40
    /// milliseconds later.
    #[default]
    Everything,
}

/// What it takes to remove noise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effort {
    /// How much of a processor core.
    pub share: f32,
    /// Whether that was too much for this computer. Then most of the noise is removed, but not
    /// everything.
    pub is_too_much: bool,
}

/// What is done to the sound of the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cleaning {
    /// Removes what comes out of the speakers.
    pub echo: bool,
    /// Removes noise.
    pub noise: Noise,
    /// Makes quiet voices louder and loud ones quieter.
    pub level: bool,
}

impl Default for Cleaning {
    fn default() -> Self {
        Self {
            echo: true,
            noise: Noise::default(),
            level: true,
        }
    }
}

/// Removes echo and noise from a voice and evens out its volume.
pub(crate) struct Cleaner {
    /// Removes echo, rumbling and steady noise.
    first: AudioProcessing,
    /// Leaves nothing but the voice, as long as somebody wants that.
    hush: Option<Box<Hush>>,
    /// Whether it has worked on the last block.
    was_hushed: bool,
    effort: Effort,
    /// Blocks since the effort is measured.
    blocks: u32,
    /// Knows voices from everything else.
    listener: Box<DenoiseState<'static>>,
    /// Evens out the volume.
    last: AudioProcessing,
    cleaning: Cleaning,
}

impl Cleaner {
    pub(crate) fn new(cleaning: Cleaning) -> Self {
        let build = |config| {
            AudioProcessing::builder()
                .config(config)
                .capture_config(StreamConfig::new(RATE, 1))
                .render_config(StreamConfig::new(RATE, 1))
                .build()
        };
        Self {
            first: build(first(cleaning)),
            hush: None,
            was_hushed: false,
            effort: Effort::default(),
            blocks: 0,
            listener: DenoiseState::new(),
            last: build(last()),
            cleaning,
        }
    }

    pub(crate) fn set(&mut self, cleaning: Cleaning) {
        if self.cleaning != cleaning {
            self.first.apply_config(first(cleaning));
            if cleaning.noise != self.cleaning.noise {
                self.begin();
            }
            self.cleaning = cleaning;
        }
    }

    /// Somebody wants to be heard. What was too much before may be fine now.
    pub(crate) fn begin(&mut self) {
        self.effort = Effort::default();
        self.blocks = 0;
    }

    /// What it takes at the moment to remove everything, if that is what somebody wants.
    pub(crate) fn effort(&self) -> Option<Effort> {
        (self.cleaning.noise == Noise::Everything && self.blocks > 0).then_some(self.effort)
    }

    /// Leaves nothing of a block but the voice, if this computer is fast enough for that.
    /// Returns whether it is.
    fn hush(&mut self, block: &mut [f32; BLOCK]) -> bool {
        if self.cleaning.noise != Noise::Everything {
            self.hush = None;
        }
        if self.cleaning.noise != Noise::Everything || self.effort.is_too_much {
            self.was_hushed = false;
            return false;
        }
        let hush = self.hush.get_or_insert_with(Box::default);
        if !self.was_hushed {
            // Nothing that was said before may be heard now.
            hush.restart();
            self.was_hushed = true;
        }
        let begin = Instant::now();
        hush.run(block);
        let share = begin.elapsed().as_secs_f32() * RATE as f32 / BLOCK as f32;
        self.blocks = self.blocks.saturating_add(1);
        // The first ones count more, so that there is an average soon.
        let weight = NEW.max(1.0 / self.blocks as f32);
        self.effort.share += weight * (share - self.effort.share);
        if self.blocks > CERTAIN && self.effort.share > MOST {
            tracing::warn!(share, "removing everything takes too long");
            self.effort.is_too_much = true;
        }
        true
    }

    /// Hears what is about to come out of the speakers.
    pub(crate) fn hear(&mut self, played: &[f32; BLOCK]) {
        if self.cleaning.echo {
            let mut unused = [0.0; BLOCK];
            let result = self.first.process_render_f32(&[played], &mut [&mut unused]);
            if let Err(error) = result {
                tracing::debug!(?error, "the echo cannot be followed");
            }
        }
    }

    /// Cleans a block and returns how likely it contains a voice. When nobody hears it, there
    /// is no need for an effort.
    pub(crate) fn clean(&mut self, block: &mut [f32; BLOCK], is_heard: bool) -> f32 {
        run(&mut self.first, block);
        let is_hushed = is_heard && self.hush(block);
        self.was_hushed = is_hushed;
        // The network behind this works with samples of 16 bits.
        let loud = block.map(|sample| sample * 32768.0);
        let mut quiet = [0.0; BLOCK];
        let voice = self.listener.process_frame(&mut quiet, &loud);
        let is_wanted = matches!(self.cleaning.noise, Noise::Most | Noise::Everything);
        if is_wanted && !is_hushed {
            *block = quiet.map(|sample| sample / 32768.0);
        }
        if self.cleaning.level {
            run(&mut self.last, block);
        }
        voice
    }
}

fn run(processing: &mut AudioProcessing, block: &mut [f32; BLOCK]) {
    let input = *block;
    if let Err(error) = processing.process_capture_f32(&[&input], &mut [block]) {
        tracing::debug!(?error, "a block could not be cleaned");
        *block = input;
    }
}

fn pipeline() -> Pipeline {
    Pipeline {
        maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
        multi_channel_render: false,
        multi_channel_capture: false,
        ..Pipeline::default()
    }
}

fn first(cleaning: Cleaning) -> Config {
    Config {
        pipeline: pipeline(),
        high_pass_filter: Some(HighPassFilter::default()),
        echo_canceller: cleaning.echo.then(EchoCanceller::default),
        noise_suppression: (cleaning.noise == Noise::Steady).then(|| NoiseSuppression {
            level: NoiseSuppressionLevel::High,
            ..NoiseSuppression::default()
        }),
        ..Config::default()
    }
}

fn last() -> Config {
    Config {
        pipeline: pipeline(),
        gain_controller2: Some(GainController2 {
            adaptive_digital: Some(AdaptiveDigital::default()),
            ..GainController2::default()
        }),
        ..Config::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaner() -> Cleaner {
        Cleaner::new(Cleaning {
            echo: false,
            noise: Noise::Everything,
            level: false,
        })
    }

    #[test]
    fn a_slow_computer_removes_most() {
        let mut cleaner = cleaner();
        assert_eq!(cleaner.effort(), None);
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.effort().is_some_and(|effort| effort.share > 0.0));
        assert!(cleaner.hush.is_some());

        cleaner.effort.is_too_much = true;
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(!cleaner.was_hushed);
        // It gets another chance.
        cleaner.begin();
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.was_hushed);
        assert!(cleaner.effort().is_some_and(|effort| !effort.is_too_much));
    }

    #[test]
    fn nobody_works_for_nothing() {
        let mut cleaner = cleaner();
        cleaner.clean(&mut [0.1; BLOCK], false);
        assert!(cleaner.hush.is_none() && cleaner.effort().is_none());
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.hush.is_some());
        cleaner.set(Cleaning {
            noise: Noise::Most,
            ..cleaner.cleaning
        });
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.hush.is_none() && cleaner.effort().is_none());
    }
}
