//! Captures, encodes, decodes and paces the screens that LANlah shares.

mod av1;
mod capture;
mod catalogue;
mod codec;
mod convert;
mod fidelity;
mod format;
#[cfg(target_os = "linux")]
mod linux;
mod mood;
mod picture;
mod scenery;
mod studio;
mod viewer;
#[cfg(windows)]
mod windows;

pub use capture::{Choice, Target, choose, has_dialog};
pub use catalogue::{Catalogue, Offer, Source};
pub use codec::{VideoError, known_formats};
pub use fidelity::{Fidelity, Focus};
pub use format::{Format, Formats};
pub use picture::{Colours, Pixels, Planes, Size};
pub use scenery::Scenery;
pub use studio::{LAYERS, Order, Shot, Studio, StudioEvent};
pub use viewer::{Arrival, Figures, Viewer, ViewerEvent};
