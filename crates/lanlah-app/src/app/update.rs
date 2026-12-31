//! Replaces LANlah with a newer version, if somebody presses the button for that.
//!
//! Nobody has to do anything else. On Windows, LANlah fetches the package, ends, and is there
//! again as the new version, see `replace.rs`. On Linux and macOS, the new version is installed
//! while LANlah runs, see `swap.rs`, and it only opens itself again after that. Whoever has
//! installed it in another way gets to the page with all packages.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use iced::Task;
use lanlah_desktop::Installed;
use tokio::sync::oneshot;

use super::news::{self, Action};
use super::{App, Message, Tone, files};
use crate::releases::{self, Version};
use crate::replace;
use crate::swap::{self, Outcome};
use crate::ui::i18n::Phrase;

/// How long the last update may still need its files.
const MOMENT: Duration = Duration::from_secs(5);

/// How far an update is.
#[derive(Clone, Debug, Default)]
pub(crate) enum Update {
    #[default]
    None,
    /// So many thousandths of it are here.
    Coming(Arc<AtomicU32>),
    /// It is here and takes the place of this version. The system may ask for a password.
    Installing,
    /// It is installed. LANlah has to be opened again, but somebody is busy with this one.
    Ready,
    /// It is installed, and it is there when the computer starts the next time.
    Waits,
    /// It has not arrived, or it was not what the project has published.
    Failed,
}

/// The name of the package that replaces this LANlah, if there is one that can do that.
fn package(version: Version, installed: Option<Installed>) -> Option<String> {
    // Debian has names of its own for processors.
    let (machine, debian) = match std::env::consts::ARCH {
        "aarch64" => ("aarch64", "arm64"),
        _ => ("x86_64", "amd64"),
    };
    Some(match installed? {
        Installed::Setup => format!("LANlah-{version}-windows-x64-setup.exe"),
        Installed::Package => format!("LANlah-{version}-windows-x64.msi"),
        Installed::Portable => format!("LANlah-{version}-windows-x64-portable.zip"),
        Installed::Rpm | Installed::Layer => format!("lanlah-{version}-1.{machine}.rpm"),
        Installed::Debian => format!("lanlah_{version}_{debian}.deb"),
        Installed::AppImage => format!("LANlah-{version}-linux-{machine}.AppImage"),
        Installed::Bundle => format!("LANlah-{version}-macos-universal.dmg"),
    })
}

impl App {
    /// Whether nothing has the attention of the user that a question would interrupt.
    fn is_free(&self) -> bool {
        let is_writing = self
            .current()
            .is_some_and(|chat| !chat.draft.text().trim().is_empty());
        let is_talking = self.voice.voices.own.is_some() || !self.voice.voices.calls.is_empty();
        self.desktop.has_window
            && !self.is_new()
            && !is_writing
            && !is_talking
            && self.show.filled.is_none()
            && self.dialog.is_none()
            && self.menu.is_none()
            && self.form.is_none()
            && self.inside.is_none()
            && self.rights.is_none()
    }

    /// Whether the user does not want to hear about a version any more.
    pub(crate) fn skips(&self, version: Version) -> bool {
        Version::parse(&self.settings.versions.skipped) >= Some(version)
    }

    /// Asks whether to update, unless that would be in the way. Returns whether it does.
    pub(super) fn offer(&mut self, version: Version) -> Option<Task<Message>> {
        if self.news.offered == Some(version) || !self.is_free() {
            return None;
        }
        self.news.offered = Some(version);
        let open = self.handle_news(Action::Open);
        // Otherwise only a button asks the project.
        let is_unknown = matches!(self.news.newer, news::Newer::Unknown);
        let may_ask = self.settings.versions.checks && is_unknown && !cfg!(feature = "remote");
        let fetch = may_ask.then(|| self.handle_news(Action::Fetch));
        Some(Task::batch([open].into_iter().chain(fetch)))
    }

    /// Fetches the newer version, and installs it as soon as it is here.
    pub(super) fn update_itself(&mut self) -> Task<Message> {
        let Some(news) = self.news() else {
            return Task::none();
        };
        match self.news.update {
            Update::Coming(_) | Update::Installing | Update::Waits => return Task::none(),
            Update::Ready => return self.restart(),
            Update::None | Update::Failed => {}
        }
        if cfg!(feature = "remote") {
            // Tests replace nothing.
            self.news.update = Update::Coming(Arc::new(AtomicU32::new(420)));
            return Task::none();
        }
        let installed = lanlah_desktop::installed();
        let has_failed = matches!(self.news.update, Update::Failed);
        let Some(name) = package(news.version, installed).filter(|_| !has_failed) else {
            return files::open_outside(releases::PLACE.to_owned());
        };
        let progress = Arc::new(AtomicU32::new(0));
        self.news.update = Update::Coming(Arc::clone(&progress));
        let folder = self.paths.updates();
        let (tell, told) = oneshot::channel();
        std::thread::spawn(move || {
            let share = |share: f32| progress.store((share * 1000.0) as u32, Ordering::Relaxed);
            let file = releases::fetch(news.version, &name, &folder, share);
            if let Err(error) = &file {
                tracing::warn!(%error, "the update has not arrived");
            }
            // The user may have left in the meantime.
            let _ = tell.send(file.ok());
        });
        Task::perform(told, |file| {
            Message::News(Action::Arrived(file.ok().flatten()))
        })
    }

    /// The package is here and is what the project has published, or nothing is.
    pub(super) fn install(&mut self, file: Option<PathBuf>) -> Task<Message> {
        self.news.update = Update::None;
        let installed = lanlah_desktop::installed();
        if let (Some(file), Some(installed)) = (&file, installed)
            && installed.changes_in_place()
        {
            self.news.update = Update::Installing;
            let file = file.clone();
            let work = tokio::task::spawn_blocking(move || swap::install(&file, installed));
            return Task::perform(work, |outcome| {
                let outcome = outcome.unwrap_or(Outcome::Failed);
                Message::News(Action::Installed(outcome))
            });
        }
        let begun = file.is_some_and(|file| {
            let options = self.options.at_start(!self.desktop.has_window);
            let begun = replace::prepare(&file, options);
            if let Err(error) = &begun {
                tracing::error!(%error, "the update cannot be installed");
            }
            begun.is_ok()
        });
        if !begun {
            self.news.update = Update::Failed;
            return Task::none();
        }
        self.quit()
    }

    /// The newer version has taken the place of this one, or it has not.
    pub(super) fn installed(&mut self, outcome: Outcome) -> Task<Message> {
        self.news.update = match outcome {
            Outcome::Done => Update::Ready,
            Outcome::Waits => Update::Waits,
            Outcome::Declined => Update::None,
            Outcome::Failed => Update::Failed,
        };
        if outcome == Outcome::Waits {
            // Nobody has to be asked again until then.
            if let Some(version) = self.news().map(|news| news.version.to_string()) {
                self.configure(|settings| settings.versions.skipped = version);
            }
            let text = self.ui.say(Phrase::UpdateWaits).to_owned();
            return self.toast(Tone::Good, text);
        }
        if outcome != Outcome::Done || self.is_busy() {
            return Task::none();
        }
        self.restart()
    }

    /// Whether the user talks to somebody, shares or watches something or is writing. Nothing may
    /// end that by itself.
    fn is_busy(&self) -> bool {
        let mut chats = self.chats.values();
        self.voice.voices.own.is_some()
            || !self.voice.voices.calls.is_empty()
            || chats.any(|chat| !chat.draft.text().trim().is_empty() || !chat.files.is_empty())
    }

    /// Removes what the last update has left.
    pub(super) fn tidy_updates(&self) {
        let folder = self.paths.updates();
        if !folder.exists() {
            return;
        }
        if let Ok(trouble) = std::fs::read_to_string(folder.join("trouble.txt")) {
            tracing::warn!(trouble = trouble.trim(), "the update was not installed");
        }
        std::thread::spawn(move || {
            // What has started LANlah again may need a moment to end.
            std::thread::sleep(MOMENT);
            if let Err(error) = std::fs::remove_dir_all(&folder) {
                tracing::debug!(%error, "the last update is still there");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_gets_the_kind_of_package_they_have() {
        let version = Version::parse("1.2.3").unwrap();
        let named = |installed| package(version, installed);
        assert_eq!(
            named(Some(Installed::Setup)).as_deref(),
            Some("LANlah-1.2.3-windows-x64-setup.exe")
        );
        assert_eq!(
            named(Some(Installed::Package)).as_deref(),
            Some("LANlah-1.2.3-windows-x64.msi")
        );
        assert_eq!(
            named(Some(Installed::Portable)).as_deref(),
            Some("LANlah-1.2.3-windows-x64-portable.zip")
        );
        assert_eq!(named(None), None);
        // The names that `build.sh` gives them. This is the only place that knows them otherwise.
        let is_arm = cfg!(target_arch = "aarch64");
        let pick = |x86, arm| Some(if is_arm { arm } else { x86 });
        assert_eq!(
            named(Some(Installed::Rpm)).as_deref(),
            pick("lanlah-1.2.3-1.x86_64.rpm", "lanlah-1.2.3-1.aarch64.rpm")
        );
        assert_eq!(named(Some(Installed::Layer)), named(Some(Installed::Rpm)));
        assert_eq!(
            named(Some(Installed::Debian)).as_deref(),
            pick("lanlah_1.2.3_amd64.deb", "lanlah_1.2.3_arm64.deb")
        );
        assert_eq!(
            named(Some(Installed::AppImage)).as_deref(),
            pick(
                "LANlah-1.2.3-linux-x86_64.AppImage",
                "LANlah-1.2.3-linux-aarch64.AppImage"
            )
        );
        assert_eq!(
            named(Some(Installed::Bundle)).as_deref(),
            Some("LANlah-1.2.3-macos-universal.dmg")
        );
    }
}
