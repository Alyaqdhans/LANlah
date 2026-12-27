//! Telling the user something while they do something else.
//!
//! Every system has a place for that, and shows it the way the user wants: with a sound or
//! without one, or not at all while they concentrate on something.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::Token;

#[cfg_attr(windows, path = "notices/windows.rs")]
#[cfg_attr(target_os = "macos", path = "notices/macos.rs")]
#[cfg_attr(target_os = "linux", path = "notices/linux.rs")]
mod system;

/// Something that can be pressed below a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    /// What to tell when it was pressed.
    pub id: String,
    /// What it says.
    pub text: String,
}

/// Lets the user answer without leaving what they do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// Stands where the answer will be.
    pub hint: String,
    /// Sends it.
    pub send: String,
}

/// How much attention something needs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Urgency {
    /// None. It takes the place of what is there without anybody noticing.
    Quiet,
    /// It is seen for some seconds and can be found later.
    #[default]
    Usual,
    /// Somebody waits for an answer, so it stays until there is one.
    Call,
}

/// Something that the user should see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    /// Which one it is. Another one with the same tag takes its place.
    pub tag: String,
    /// What it is about.
    pub title: String,
    /// More about that.
    pub text: String,
    /// The file with a picture for it.
    pub picture: Option<PathBuf>,
    /// What can be pressed besides the notice itself. The last one is what most people want.
    pub buttons: Vec<Button>,
    /// Whether there is a place to answer.
    pub reply: Option<Reply>,
    /// How much attention it needs.
    pub urgency: Urgency,
    /// Whether it can be heard.
    pub has_sound: bool,
}

/// What the user does with a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// They want to see what it is about.
    Open {
        /// Which one it was.
        tag: String,
        /// Allows LANlah to show its window.
        token: Token,
    },
    /// They have pressed a button.
    Button {
        /// Which one it was.
        tag: String,
        /// The button.
        id: String,
        /// Allows LANlah to show its window.
        token: Token,
    },
    /// They have written an answer.
    Reply {
        /// Which one it was.
        tag: String,
        /// What they have written.
        text: String,
    },
}

type Answered = Arc<dyn Fn(Answer) + Send + Sync>;

/// Whoever tells the user something. What was told goes away together with this.
pub struct Herald(system::Herald);

impl fmt::Debug for Herald {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Herald").finish_non_exhaustive()
    }
}

/// Removes what is still shown, and takes back the introduction. Only Windows remembers that.
#[cfg_attr(
    not(windows),
    expect(clippy::unnecessary_wraps, reason = "it can fail elsewhere")
)]
pub(crate) fn forget() -> io::Result<()> {
    #[cfg(windows)]
    system::forget()?;
    Ok(())
}

impl Herald {
    /// Introduces LANlah to the system. The icon is a PNG file that has to stay where it is.
    /// `answered` is called from any thread.
    ///
    /// On Linux, this has to be called within a Tokio runtime, and on macOS on the main
    /// thread.
    ///
    /// # Errors
    ///
    /// Fails when there is no such place on this system.
    pub fn new(
        icon: PathBuf,
        answered: impl Fn(Answer) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        system::Herald::new(icon, Arc::new(answered)).map(Self)
    }

    /// Tells something. Nothing of that waits for the system.
    pub fn tell(&self, notice: Notice) {
        self.0.tell(notice);
    }

    /// Takes something back, for instance because the user has seen it elsewhere.
    pub fn withdraw(&self, tag: &str) {
        self.0.withdraw(tag);
    }
}
