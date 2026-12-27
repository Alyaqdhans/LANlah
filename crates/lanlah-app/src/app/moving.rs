//! Taking everything along to another computer, and bringing it here.

use std::path::PathBuf;

use iced::Task;
use lanlah_engine::{
    Command, Guest, LuggageError, Password, SealError, StoreError, clean_name, turn_away, unpack,
    welcome,
};

use super::dialog::Dialog;
use super::{App, Message, Tone};
use crate::ui::field::Draft;
use crate::ui::i18n::Phrase;

/// Letters of a password at least. Whoever finds the file can try as many as they want.
const SHORTEST: usize = 8;
/// And at most.
const LONGEST: usize = 256;
/// How files for another computer end.
const ENDING: &str = "lanlah";

/// How far it is with a file from another computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Its password is missing. The one before may have been wrong.
    Asking(Option<Phrase>),
    /// It is being opened, which takes a moment.
    Opening,
    /// Everything in it is fine.
    Ready(Guest),
}

/// Something about it.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Asks for a password for everything that is here.
    Pack,
    /// Writes everything into this file.
    Save(PathBuf),
    /// Looks for a file from another computer.
    Look,
    /// Asks for the password of that file.
    Bring(PathBuf),
    /// It was opened, or something is wrong with it.
    Opened(Result<Guest, Phrase>),
    /// Shows the password, or hides it again.
    Reveal,
}

/// Whether nobody can guess a password by chance.
pub(super) fn is_good(password: &Draft) -> bool {
    password.text().chars().count() >= SHORTEST
}

/// What to say about a file that does not open.
const fn reason(error: &LuggageError) -> Phrase {
    match error {
        LuggageError::Seal(SealError::Password) => Phrase::WrongPassword,
        LuggageError::Seal(SealError::Damaged) => Phrase::FileDamaged,
        LuggageError::Seal(SealError::File(_)) => Phrase::FileUnreadable,
        LuggageError::Store(StoreError::TooNew) => Phrase::FileTooNew,
        _ => Phrase::FileUnknown,
    }
}

impl App {
    pub(super) fn handle_moving(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        match action {
            Action::Pack => {
                self.dialog = Some(Dialog::TakeAlong {
                    password: Draft::secret(LONGEST),
                    is_shown: false,
                });
            }
            Action::Save(to) => {
                if let Some(Dialog::TakeAlong { password, .. }) = self.dialog.take() {
                    let password = Password::new(password.text());
                    self.send(Command::TakeAlong { password, to });
                }
            }
            Action::Look => return look(),
            Action::Bring(file) => {
                self.dialog = Some(Dialog::MoveIn {
                    file,
                    password: Draft::secret(LONGEST),
                    is_shown: false,
                    step: Step::Asking(None),
                });
            }
            Action::Opened(opened) => {
                if let Some(Dialog::MoveIn { step, .. }) = &mut self.dialog {
                    *step = opened.map_or_else(|phrase| Step::Asking(Some(phrase)), Step::Ready);
                } else {
                    // Nobody has waited for it.
                    self.stay();
                }
            }
            Action::Reveal => {
                if let Some(Dialog::TakeAlong { is_shown, .. } | Dialog::MoveIn { is_shown, .. }) =
                    &mut self.dialog
                {
                    *is_shown = !*is_shown;
                }
            }
        }
        self.refocus()
    }

    /// Goes on with a dialog about moving. Returns nothing for all others.
    pub(super) fn go_on_moving(&mut self) -> Option<Task<Message>> {
        let Dialog::MoveIn {
            file,
            password,
            step,
            ..
        } = self.dialog.as_mut()?
        else {
            let is_packing = matches!(self.dialog, Some(Dialog::TakeAlong { .. }));
            return is_packing.then(|| save(&self.settings.profile.name));
        };
        Some(match step {
            Step::Asking(_) => {
                *step = Step::Opening;
                let (file, password) = (file.clone(), Password::new(password.text()));
                let paths = self.paths.clone();
                let work = move || {
                    unpack(&file, &password, &paths).map_err(|error| {
                        tracing::info!(%error, "a file from another computer does not open");
                        reason(&error)
                    })
                };
                let opened = async {
                    let opened = tokio::task::spawn_blocking(work).await;
                    opened.unwrap_or(Err(Phrase::FileUnknown))
                };
                Task::perform(opened, |opened| Message::Moving(Action::Opened(opened)))
            }
            Step::Opening => Task::none(),
            Step::Ready(_) => match welcome(&self.paths, !self.is_new()) {
                Ok(()) => self.restart(),
                Err(error) => {
                    tracing::error!(%error, "nobody can move in");
                    self.dialog = None;
                    let text = self.ui.say(Phrase::DiskBroken).to_owned();
                    self.toast(Tone::Bad, text)
                }
            },
        })
    }

    /// Forgets what somebody has brought from another computer.
    pub(super) fn stay(&self) {
        if let Err(error) = turn_away(&self.paths) {
            tracing::warn!(%error, "something from another computer is left behind");
        }
    }
}

/// Lets the user decide where everything goes.
fn save(name: &str) -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_file_name(format!("{}.{ENDING}", clean_name(name)))
        .add_filter("LANlah", &[ENDING]);
    choose(async { dialog.save_file().await }, Action::Save)
}

/// Lets the user look for a file from another computer.
fn look() -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("LANlah", &[ENDING]);
    choose(async { dialog.pick_file().await }, Action::Bring)
}

/// Waits until somebody has chosen something, if they do.
fn choose(
    chosen: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static,
    then: fn(PathBuf) -> Action,
) -> Task<Message> {
    #[cfg(feature = "remote")]
    if let Some(path) = crate::remote::chosen() {
        // Nobody is there to choose anything in a dialog of the system.
        return Task::done(Message::Moving(then(path)));
    }
    Task::future(chosen).and_then(move |found| {
        let path = found.path().to_owned();
        Task::done(Message::Moving(then(path)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_passwords_are_refused() {
        let password = Draft::secret(LONGEST);
        for (text, is_enough) in [("1234567", false), ("12345678", true), ("قهوة وتمر", true)]
        {
            password.set(text);
            assert_eq!(is_good(&password), is_enough, "{text}");
        }
        assert!(!format!("{password:?}").contains("قهوة"));
    }

    #[test]
    fn everything_that_can_go_wrong_has_words() {
        let unknown = reason(&LuggageError::Incomplete);
        assert_eq!(unknown, Phrase::FileUnknown);
        let wrong = reason(&SealError::Password.into());
        assert_eq!(wrong, Phrase::WrongPassword);
        assert_eq!(reason(&StoreError::TooNew.into()), Phrase::FileTooNew);
    }
}
