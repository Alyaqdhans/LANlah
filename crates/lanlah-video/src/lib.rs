//! Captures, encodes, decodes and paces the screens that LANlah shares.

mod audit;
mod av1;
mod capture;
mod card;
mod catalogue;
mod codec;
mod convert;
mod fidelity;
mod format;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod making;
mod mood;
mod pace;
mod picture;
mod purse;
#[cfg(any(windows, target_os = "linux", test))]
mod ration;
mod scenery;
mod still;
mod studio;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod units;
mod viewer;
// On Windows, it is only there to be tested, because more people have such an adapter there.
#[cfg(any(target_os = "linux", windows))]
mod vulkan;
#[cfg(windows)]
mod windows;

pub use capture::{Choice, Target, can_show, choose, has_dialog};
pub use card::{Card, encode_on};
pub use catalogue::{Catalogue, Offer, Source};
pub use codec::{VideoError, explore_formats, known_formats};
pub use fidelity::{EncodedBy, Fidelity, Focus};
pub use format::{Format, Formats};
pub use making::{Maker, Making, Makings};
pub use picture::{Colours, Pixels, Planes, Size};
pub use scenery::{Label, Scene, Scenery};
pub use still::{decode_still, encode_still};
pub use studio::{LAYERS, Order, Shot, Studio, StudioEvent};
pub use viewer::{Arrival, Figures, Remains, Viewer, ViewerEvent};
