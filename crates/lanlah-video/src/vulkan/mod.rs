//! Encoding on the graphics adapter through Vulkan.
//!
//! On Linux, this is the way that works with every vendor. The adapter only does what it is told:
//! LANlah decides on which picture the next one builds, and how coarse it is. That makes it
//! possible to go on from an older one when somebody has missed something, which the encoders of
//! other systems cannot do.

mod avc;
mod encoder;
mod gpu;
mod hevc;
mod profile;
mod session;
mod shelf;

#[cfg(target_os = "linux")]
pub(crate) use encoder::Encoder;
