//! Where the pictures of a show come from.

use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::{Pixels, Size};
use crate::scenery::{Label, Scene, Scenery};

#[cfg(target_os = "linux")]
use crate::linux as system;
#[cfg(target_os = "macos")]
use crate::macos as system;

/// What systems without a dialog of their own have instead: nothing.
#[cfg(windows)]
mod system {
    use super::{Capture, Fidelity, VideoError};

    #[derive(Debug)]
    pub(crate) enum Choice {}

    impl Choice {
        pub(crate) const fn is_window(&self) -> bool {
            match *self {}
        }
    }

    pub(crate) const fn has_dialog() -> bool {
        false
    }

    pub(crate) fn choose(_has_pointer: bool) -> Result<Option<Choice>, VideoError> {
        Err(VideoError::Unsupported("there is no dialog".to_owned()))
    }

    pub(crate) const fn open_choice(
        choice: &Choice,
        _fidelity: &Fidelity,
    ) -> Result<Box<dyn Capture>, VideoError> {
        match *choice {}
    }
}

/// Something that can be shown.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Target {
    /// A landscape that does not exist, for tests and for clients without
    /// anybody in front of them.
    Scenery(Scene),
    /// Everything on a screen, by the name that the system has for it.
    Screen(String),
    /// A window, by the number that the system has for it.
    Window(u64),
    /// Whatever the user has chosen in a dialog of the system.
    Chosen(Choice),
}

/// Something that the user has chosen in a dialog of the system. It can be shown for
/// as long as this exists.
#[derive(Clone, Debug)]
pub struct Choice(Arc<system::Choice>);

impl Choice {
    /// Whether it is a window and not a screen.
    #[must_use]
    pub fn is_window(&self) -> bool {
        self.0.is_window()
    }

    /// What `ScreenCaptureKit` needs to know, also for the sound.
    #[cfg(target_os = "macos")]
    #[must_use]
    pub fn filter(&self) -> objc2::rc::Retained<objc2_screen_capture_kit::SCContentFilter> {
        self.0.filter().clone()
    }
}

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Choice {}

impl Hash for Choice {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// Whether the system lets the user choose in a dialog of its own. Then it does not
/// say what there is to choose from.
#[must_use]
pub fn has_dialog() -> bool {
    system::has_dialog()
}

/// Whether anything can be shown at all. Old versions of macOS do not let the user
/// choose, so nothing can be shown there.
#[must_use]
pub fn can_show() -> bool {
    !cfg!(target_os = "macos") || has_dialog()
}

/// Shows the dialog of the system, see [`has_dialog`]. `report` hears once about what
/// was chosen, or that the user has changed their mind.
///
/// # Errors
///
/// Fails when the system does not have a thread to spare.
pub fn choose(
    has_pointer: bool,
    report: impl FnOnce(Result<Option<Target>, VideoError>) + Send + 'static,
) -> std::io::Result<()> {
    let choose = move || {
        let chosen = system::choose(has_pointer);
        let chosen = chosen.inspect_err(|error| tracing::warn!(%error, "nothing can be chosen"));
        let target = |choice| Target::Chosen(Choice(Arc::new(choice)));
        report(chosen.map(|choice| choice.map(target)));
    };
    // The user can take as long as they want.
    thread::Builder::new()
        .name("dialog".to_owned())
        .spawn(choose)
        .map(drop)
}

impl Target {
    /// The number of the process that a window belongs to. Its sounds come from
    /// there.
    #[must_use]
    pub fn process(&self) -> Option<u32> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Window(window) => crate::linux::process(*window),
            #[cfg(windows)]
            Self::Window(window) => crate::windows::process(*window),
            _ => None,
        }
    }
}

/// Takes pictures of a target.
pub(crate) trait Capture {
    /// Waits until something has changed, but not longer than `patience`.
    /// Returns whether it has.
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError>;

    /// The newest picture was encoded, or nobody wants it. Until then, the system may have to keep
    /// what it was copied from. If it gets that back sooner, the copy is a step of its own for the
    /// graphics adapter, and next to a game, every step has to wait for its turn.
    fn finish(&mut self) {}

    /// Changes what is wished for. Whatever cannot be done while taking pictures
    /// stays as it is.
    fn adapt(&mut self, _fidelity: &Fidelity) {}

    /// The newest picture, if there has been any.
    fn image(&self) -> Option<Image<'_>>;

    /// How large it is.
    fn size(&self) -> Size;
}

/// Starts to take pictures of a target.
pub(crate) fn open(target: &Target, fidelity: &Fidelity) -> Result<Box<dyn Capture>, VideoError> {
    let mut capture: Box<dyn Capture> = match target {
        Target::Scenery(scene) => Box::new(Imagined {
            scenery: Scenery::of(*scene),
            label: scene.label,
            start: Instant::now(),
            number: 0,
            pixels: None,
        }),
        #[cfg(target_os = "linux")]
        Target::Screen(_) | Target::Window(_) => crate::linux::open(target)?,
        Target::Chosen(choice) => system::open_choice(&choice.0, fidelity)?,
        #[cfg(windows)]
        Target::Screen(_) | Target::Window(_) => crate::windows::open(target)?,
        #[cfg(not(any(windows, target_os = "linux")))]
        Target::Screen(_) | Target::Window(_) => {
            let reason = "only the system can choose here".to_owned();
            return Err(VideoError::Unsupported(reason));
        }
    };
    capture.adapt(fidelity);
    Ok(capture)
}

/// How often the landscape changes.
const RATE: u32 = 30;

struct Imagined {
    scenery: Scenery,
    label: Label,
    start: Instant,
    number: u32,
    pixels: Option<Vec<u8>>,
}

impl Capture for Imagined {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let due = self.start + Duration::from_secs(1) / RATE * self.number;
        let wait = due.saturating_duration_since(Instant::now());
        thread::sleep(wait.min(patience));
        if wait > patience {
            return Ok(false);
        }
        let elapsed = self.start.elapsed().as_secs_f32();
        self.number = (elapsed * RATE as f32) as u32 + 1;
        let label = match self.label {
            Label::Nothing | Label::Number => self.number - 1,
            Label::Time => Scenery::time(),
        };
        let picture = self.scenery.paint(label, elapsed);
        match &mut self.pixels {
            Some(pixels) => pixels.copy_from_slice(picture),
            None => self.pixels = Some(picture.to_vec()),
        }
        Ok(true)
    }

    fn image(&self) -> Option<Image<'_>> {
        Some(Image::Memory(Pixels {
            size: self.size(),
            stride: self.size().width as usize * 4,
            data: self.pixels.as_deref()?,
        }))
    }

    fn size(&self) -> Size {
        Scenery::size()
    }
}
