//! Makes the best of what the microphone hears.

use std::time::Instant;

use lanlah_hush::Hush;
use nnnoiseless::DenoiseState;
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate,
    NoiseSuppression, NoiseSuppressionLevel, Pipeline,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use crate::machine::{Fitted, Machines};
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
    /// Whatever the [machine](Machines::noise) removes that somebody has added. Without one, or
    /// if it does not get along, everything.
    Added,
}

/// What it takes to remove noise.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effort {
    /// How much of a processor core.
    pub share: f32,
    /// Whether that was too much for this computer. Then most of the noise is removed, but not
    /// everything.
    pub is_too_much: bool,
    /// Whether it does not work at all. That only happens to what somebody has added.
    pub has_failed: bool,
}

/// How long something takes, over many blocks.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pace {
    effort: Effort,
    /// Blocks since it is measured.
    blocks: u32,
}

impl Pace {
    /// Somebody wants to be heard. What was too much before may be fine now.
    pub(crate) fn begin(&mut self) {
        let has_failed = self.effort.has_failed;
        *self = Self::default();
        self.effort.has_failed = has_failed;
    }

    /// What it takes at the moment, if that is known.
    pub(crate) fn effort(&self) -> Option<Effort> {
        (self.blocks > 0).then_some(self.effort)
    }

    pub(crate) fn can_go_on(&self) -> bool {
        !self.effort.is_too_much && !self.effort.has_failed
    }

    /// A block is done.
    pub(crate) fn note(&mut self, begin: Instant) {
        let share = begin.elapsed().as_secs_f32() * RATE as f32 / BLOCK as f32;
        self.blocks = self.blocks.saturating_add(1);
        // The first ones count more, so that there is an average soon.
        let weight = NEW.max(1.0 / self.blocks as f32);
        self.effort.share += weight * (share - self.effort.share);
        if self.blocks > CERTAIN && self.effort.share > MOST {
            tracing::warn!(share, "working on the voice takes too long");
            self.effort.is_too_much = true;
        }
    }

    /// It does not work.
    pub(crate) fn give_up(&mut self) {
        self.effort.has_failed = true;
    }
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
    pace: Pace,
    /// Removes noise instead, if somebody wants that.
    noise: Option<Fitted>,
    /// Changes the voice once it is clean.
    effect: Option<Fitted>,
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
            pace: Pace::default(),
            noise: None,
            effect: None,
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

    /// Takes other machines, or none.
    pub(crate) fn fit(&mut self, machines: Machines) {
        self.noise = machines.noise.map(Fitted::new);
        self.effect = machines.effect.map(Fitted::new);
    }

    /// Somebody wants to be heard. What was too much before may be fine now.
    pub(crate) fn begin(&mut self) {
        self.pace.begin();
        for machine in self.noise.iter_mut().chain(&mut self.effect) {
            machine.begin();
        }
    }

    /// What it takes at the moment to remove everything, if that is what somebody wants.
    pub(crate) fn effort(&self) -> Option<Effort> {
        match self.cleaning.noise {
            Noise::Kept | Noise::Steady | Noise::Most => None,
            Noise::Everything => self.pace.effort(),
            Noise::Added => match &self.noise {
                Some(machine) => machine.effort(),
                None => self.pace.effort(),
            },
        }
    }

    /// The same for the effect.
    pub(crate) fn effect_effort(&self) -> Option<Effort> {
        self.effect.as_ref().and_then(Fitted::effort)
    }

    /// Whether LANlah removes everything by itself.
    fn hushes(&self) -> bool {
        matches!(self.cleaning.noise, Noise::Everything | Noise::Added)
    }

    /// Leaves nothing of a block but the voice, if this computer is fast enough for that.
    /// Returns whether it is.
    fn hush(&mut self, block: &mut [f32; BLOCK]) -> bool {
        if !self.hushes() {
            self.hush = None;
            return false;
        }
        if !self.pace.can_go_on() {
            return false;
        }
        let hush = self.hush.get_or_insert_with(Box::default);
        if !self.was_hushed {
            // Nothing that was said before may be heard now.
            hush.restart();
        }
        let begin = Instant::now();
        hush.run(block);
        self.pace.note(begin);
        true
    }

    /// Leaves nothing of a block but the voice, with whatever somebody has added for that, or
    /// with what LANlah has itself. Returns whether that is done.
    fn remove(&mut self, block: &mut [f32; BLOCK], is_heard: bool) -> bool {
        let is_added = self.cleaning.noise == Noise::Added;
        let machine = self.noise.as_mut().filter(|_| is_added);
        let is_done = machine.is_some_and(|machine| machine.run(block, is_heard));
        self.was_hushed = is_heard && !is_done && self.hush(block);
        is_done || self.was_hushed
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
        let is_clean = self.remove(block, is_heard);
        // The network behind this works with samples of 16 bits.
        let loud = block.map(|sample| sample * 32768.0);
        let mut quiet = [0.0; BLOCK];
        let voice = self.listener.process_frame(&mut quiet, &loud);
        let is_wanted = self.cleaning.noise == Noise::Most || self.hushes();
        if is_wanted && !is_clean {
            *block = quiet.map(|sample| sample / 32768.0);
        }
        if self.cleaning.level {
            run(&mut self.last, block);
        }
        if let Some(effect) = &mut self.effect {
            effect.run(block, is_heard);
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
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::Machine;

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

        cleaner.pace.effort.is_too_much = true;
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

    /// Turns every sample around, until it breaks.
    struct Mirror {
        left: u32,
        heard: Arc<AtomicU32>,
    }

    impl Machine for Mirror {
        fn run(&mut self, block: &mut [f32; BLOCK]) -> bool {
            self.heard.fetch_add(1, Ordering::Relaxed);
            self.left = self.left.saturating_sub(1);
            *block = block.map(|sample| -sample);
            self.left > 0
        }
    }

    fn mirror(left: u32) -> (Box<dyn Machine>, Arc<AtomicU32>) {
        let heard = Arc::new(AtomicU32::new(0));
        let machine = Mirror {
            left,
            heard: Arc::clone(&heard),
        };
        (Box::new(machine), heard)
    }

    #[test]
    fn something_that_was_added_takes_over() {
        let mut cleaner = cleaner();
        let (noise, heard) = mirror(1000);
        cleaner.fit(Machines {
            noise: Some(noise),
            effect: None,
        });
        // It waits until somebody wants it.
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.was_hushed && heard.load(Ordering::Relaxed) == 0);
        cleaner.set(Cleaning {
            noise: Noise::Added,
            ..cleaner.cleaning
        });
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(!cleaner.was_hushed && heard.load(Ordering::Relaxed) == 1);
        assert!(cleaner.effort().is_some());
        // Once nobody listens any more, it hears a little silence and then nothing.
        for _ in 0..100 {
            cleaner.clean(&mut [0.1; BLOCK], false);
        }
        assert_eq!(heard.load(Ordering::Relaxed), 21);
    }

    #[test]
    fn something_that_breaks_is_replaced() {
        let mut cleaner = cleaner();
        cleaner.set(Cleaning {
            noise: Noise::Added,
            ..cleaner.cleaning
        });
        // Nobody has brought anything yet.
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.was_hushed);
        let (noise, _) = mirror(3);
        let (effect, turned) = mirror(1000);
        cleaner.fit(Machines {
            noise: Some(noise),
            effect: Some(effect),
        });
        for block in 0..5 {
            cleaner.clean(&mut [0.1; BLOCK], true);
            assert_eq!(cleaner.was_hushed, block >= 2, "{block}");
        }
        assert!(cleaner.effort().is_some_and(|effort| effort.has_failed));
        // That does not change the next time.
        cleaner.begin();
        cleaner.clean(&mut [0.1; BLOCK], true);
        assert!(cleaner.was_hushed);
        assert_eq!(turned.load(Ordering::Relaxed), 6);
        assert!(
            cleaner
                .effect_effort()
                .is_some_and(|effort| !effort.has_failed)
        );
    }

    #[test]
    fn nobody_hears_what_makes_no_sense() {
        struct Wild;
        impl Machine for Wild {
            fn run(&mut self, block: &mut [f32; BLOCK]) -> bool {
                block[7] = f32::NAN;
                true
            }
        }
        let mut cleaner = cleaner();
        cleaner.fit(Machines {
            noise: None,
            effect: Some(Box::new(Wild)),
        });
        let mut block = [0.1; BLOCK];
        cleaner.clean(&mut block, true);
        assert!(block.iter().all(|sample| sample.is_finite()));
        assert!(
            cleaner
                .effect_effort()
                .is_some_and(|effort| effort.has_failed)
        );
    }
}
