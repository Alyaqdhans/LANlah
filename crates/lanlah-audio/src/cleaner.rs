//! Makes the best of what the microphone hears.

use nnnoiseless::DenoiseState;
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate,
    NoiseSuppression, NoiseSuppressionLevel, Pipeline,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use crate::{BLOCK, RATE};

/// Which noise is removed from a voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Noise {
    /// None. For music, or for very good microphones.
    Kept,
    /// Steady noise such as fans. The voice itself does not change.
    #[default]
    Steady,
    /// Everything that is not a voice, such as keyboards and dogs.
    Everything,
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
            noise: Noise::Steady,
            level: true,
        }
    }
}

/// Removes echo and noise from a voice and evens out its volume.
pub(crate) struct Cleaner {
    /// Removes echo, rumbling and steady noise.
    first: AudioProcessing,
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
            listener: DenoiseState::new(),
            last: build(last()),
            cleaning,
        }
    }

    pub(crate) fn set(&mut self, cleaning: Cleaning) {
        if self.cleaning != cleaning {
            self.first.apply_config(first(cleaning));
            self.cleaning = cleaning;
        }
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

    /// Cleans a block and returns how likely it contains a voice.
    pub(crate) fn clean(&mut self, block: &mut [f32; BLOCK]) -> f32 {
        run(&mut self.first, block);
        // The network behind this works with samples of 16 bits.
        let loud = block.map(|sample| sample * 32768.0);
        let mut quiet = [0.0; BLOCK];
        let voice = self.listener.process_frame(&mut quiet, &loud);
        if self.cleaning.noise == Noise::Everything {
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
