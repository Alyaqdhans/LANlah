//! Records, cleans, encodes, repairs and plays the voices of LANlah, and the sound
//! of what people show.
//!
//! One thread does all of the work with voices in blocks of ten milliseconds, see
//! `desk`. Another one opens and closes devices, see `devices`, so
//! switching the headset does not interrupt anybody. The functions that the
//! operating system calls only copy samples. What the computer plays is recorded on
//! a thread of its own, see `soundtrack`.

mod audio;
mod babble;
mod cleaner;
mod decoder;
mod desk;
mod devices;
mod encoder;
mod gate;
mod limiter;
mod machine;
mod meter;
mod recording;
mod resample;
mod rests;
mod sounds;
mod soundtrack;
mod speaker;
mod tap;
mod tape;
mod weight;

pub use audio::{Audio, AudioError, Event};
pub use babble::babble;
pub use cleaner::{Cleaning, Effort, Noise};
pub use desk::Settings;
pub use devices::{Device, Devices, Ear, Hardware, Side, Trouble, Voice};
pub use encoder::Packet;
pub use gate::Activation;
pub use machine::{Crate, Machine, Machines};
pub use meter::Level;
pub use recording::{Recording, RecordingError};
pub use sounds::Sound;
pub use soundtrack::Soundtrack;
pub use speaker::{Reception, Track, Who};
#[cfg(target_os = "macos")]
pub use tap::Filter;
pub use tap::Origin;
pub use tape::Tape;
pub use weight::{Shape, Weight, Weights};

/// Samples per second, everywhere except in the devices.
pub const RATE: u32 = 48_000;
/// Samples in ten milliseconds.
pub const BLOCK: usize = 480;

/// Ten milliseconds for the speakers, left and right.
type Mix = [[f32; 2]; BLOCK];
/// Ten milliseconds in which nothing is heard.
const SILENCE: Mix = [[0.0; 2]; BLOCK];
/// Ten milliseconds in which nobody says anything.
const SILENCE_BLOCK: [f32; BLOCK] = [0.0; BLOCK];
