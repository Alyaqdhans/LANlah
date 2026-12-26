//! Capturing, encoding and decoding on macOS.
//!
//! Everything stays on the graphics adapter from the screen to the encoded picture.
//! macOS lets the user choose what to show, and hands over its pictures through
//! `ScreenCaptureKit`.

mod decoder;
mod encoder;
mod feed;
mod picker;
mod surface;

use objc2_foundation::NSError;

pub(crate) use decoder::Decoder;
pub(crate) use encoder::Encoder;
pub(crate) use picker::{Choice, choose, is_there as has_dialog};
pub(crate) use surface::Surface;

use crate::capture::Capture;
use crate::codec::VideoError;
use crate::fidelity::Fidelity;

/// Starts to receive pictures of something that was chosen.
pub(crate) fn open_choice(
    choice: &Choice,
    fidelity: &Fidelity,
) -> Result<Box<dyn Capture>, VideoError> {
    Ok(Box::new(feed::Feed::open(choice.filter(), fidelity)?))
}

/// What an error of the system means.
fn error(error: &NSError) -> VideoError {
    // Errors of ScreenCaptureKit: the user does not allow it, or has ended it.
    const DECLINED: isize = -3801;
    const STOPPED: isize = -3817;

    match error.code() {
        DECLINED => VideoError::Forbidden,
        STOPPED => VideoError::Gone,
        _ => VideoError::Broken(error.localizedDescription().to_string()),
    }
}
