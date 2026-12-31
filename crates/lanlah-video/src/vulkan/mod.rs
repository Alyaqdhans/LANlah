//! Encoding and decoding on the graphics adapter through Vulkan.
//!
//! On Linux, this is the way that works with every vendor. On Windows, it is the only one to a card
//! that is not the first one of the computer, see `windows/far.rs`, and nobody decodes with it. The adapter only does what it is told:
//! LANlah decides on which picture the next one builds, and how coarse it is. That makes it
//! possible to go on from an older one when somebody has missed something, which the encoders of
//! other systems cannot do. When it decodes, LANlah reads all headers itself and says which
//! pictures belong together. An adapter has to prove first that it does that right.

#![cfg_attr(
    all(windows, not(test)),
    allow(dead_code, reason = "only Linux decodes with it")
)]

mod avc;
mod bits;
mod decoder;
mod encoder;
mod gpu;
mod hevc;
mod play;
mod profile;
mod read_avc;
mod read_hevc;
mod session;
mod shelf;
mod trial;
mod work;

#[cfg(target_os = "linux")]
pub(crate) use decoder::Decoder;
pub(crate) use encoder::Encoder;
