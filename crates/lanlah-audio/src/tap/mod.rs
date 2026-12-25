//! Hears what the computer plays.

use std::f32::consts::TAU;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows;

#[cfg(windows)]
use windows::Tap as System;

use crate::devices::Trouble;
use crate::{BLOCK, RATE};

/// Whose sounds are heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Everything that is played, except for what LANlah plays, so that nobody
    /// hears themselves.
    Everything,
    /// One program and everything it has started, by the number of its process.
    Program(u32),
    /// Two tones that only exist in memory, for tests.
    Imagination,
}

impl Origin {
    /// Whether anything can be heard on this system.
    pub const IS_AUDIBLE: bool = cfg!(windows);
}

/// The imagined tones, left and right.
pub(crate) const PITCHES: [f32; 2] = [525.0, 825.0];

/// What the tap passes on: samples at 48 kHz, left and right.
pub(super) type Sample = [f32; 2];

/// Hears what the computer plays, for as long as it exists.
pub(crate) enum Tap {
    #[cfg(windows)]
    System(System),
    Imagination {
        began: Instant,
        blocks: u32,
    },
}

impl Tap {
    /// Starts to listen. The same thread has to go on with it.
    pub(crate) fn open(origin: Origin) -> Result<Self, Trouble> {
        match origin {
            Origin::Imagination => Ok(Self::Imagination {
                began: Instant::now(),
                blocks: 0,
            }),
            #[cfg(windows)]
            origin => System::open(origin).map(Self::System).map_err(|error| {
                tracing::warn!(%error, ?origin, "the sound of this computer cannot be recorded");
                Trouble::Broken
            }),
            #[cfg(not(windows))]
            _ => Err(Trouble::Missing),
        }
    }

    /// Waits for a moment and passes on everything there is to hear.
    pub(crate) fn listen(&mut self, hear: &mut dyn FnMut(&[Sample])) -> Result<(), Trouble> {
        match self {
            #[cfg(windows)]
            Self::System(system) => system.listen(hear).map_err(|error| {
                tracing::info!(%error, "the sound of this computer was lost");
                Trouble::Broken
            }),
            Self::Imagination { began, blocks } => {
                *blocks += 1;
                let next = *began + *blocks * Duration::from_millis(10);
                thread::sleep(next.saturating_duration_since(Instant::now()));
                let start = *blocks * BLOCK as u32 % (10 * RATE);
                hear(&std::array::from_fn::<_, BLOCK, _>(|moment| {
                    let time = (start + moment as u32) as f32 / RATE as f32;
                    // Whole numbers of waves fit into the time after which the
                    // count begins again.
                    PITCHES.map(|pitch| (time * pitch * TAU).sin() * 0.05)
                }));
                Ok(())
            }
        }
    }
}
