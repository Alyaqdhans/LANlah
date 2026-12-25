//! Captures, encodes, decodes and paces the screens that LANlah shares.

mod capture;
mod codec;
mod convert;
mod fidelity;
mod picture;
mod scenery;
#[cfg(any(feature = "software", not(any(windows, target_os = "macos"))))]
mod software;
mod studio;
mod viewer;

pub use capture::Target;
pub use codec::VideoError;
pub use fidelity::{Fidelity, Focus};
pub use picture::{Pixels, Planes, Size};
pub use scenery::Scenery;
pub use studio::{LAYERS, Order, Shot, Studio, StudioEvent};
pub use viewer::{Arrival, Figures, Viewer, ViewerEvent};
