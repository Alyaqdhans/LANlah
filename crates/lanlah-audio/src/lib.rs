//! Records, cleans, encodes, repairs and plays the voices of LANlah.
//!
//! One thread does all of the work in blocks of ten milliseconds, see
//! `desk`. Another one opens and closes devices, see `devices`, so
//! switching the headset does not interrupt anybody. The functions that the
//! operating system calls only copy samples.

mod audio;
mod babble;
mod cleaner;
mod decoder;
mod desk;
mod devices;
mod encoder;
mod gate;
mod key;
mod limiter;
mod meter;
mod priority;
mod resample;
mod sounds;
mod speaker;

pub use audio::{Audio, AudioError, Event};
pub use babble::babble;
pub use cleaner::{Cleaning, Noise};
pub use desk::{Settings, Who};
pub use devices::{Device, Devices, Ear, Hardware, Side, Trouble, Voice};
pub use encoder::Packet;
pub use gate::Activation;
pub use key::Key;
pub use meter::Level;
pub use sounds::Sound;
pub use speaker::Reception;

/// Samples per second, everywhere except in the devices.
const RATE: u32 = 48_000;
/// Samples in ten milliseconds.
const BLOCK: usize = 480;
