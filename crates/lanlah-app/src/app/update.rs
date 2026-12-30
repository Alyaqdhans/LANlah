//! Replaces LANlah with a newer version, if somebody presses the button for that.
//!
//! On Windows, nobody has to do anything else. LANlah fetches the package, ends, and is there
//! again as the new version, see `replace.rs`. Everybody else gets to the page with all packages.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use iced::Task;
use lanlah_desktop::Installed;
use tokio::sync::oneshot;

use super::news::{self, Action};
use super::{App, Message, files};
use crate::releases::{self, Version};
use crate::replace;

/// How long the last update may still need its files.
const MOMENT: Duration = Duration::from_secs(5);

/// How far an update is.
#[derive(Clone, Debug, Default)]
pub(crate) enum Update {
    #[default]
    None,
    /// So many thousandths of it are here.
    Coming(Arc<AtomicU32>),
    /// It has not arrived, or it was not what the project has published.
    Failed,
}

/// The name of the package that replaces this LANlah, if there is one that can do that.
fn package(version: Version, installed: Option<Installed>) -> Option<String> {
    let kind = match installed? {
        Installed::Setup => "-setup.exe",
        Installed::Package => ".msi",
        Installed::Portable => "-portable.zip",
    };
    Some(format!("LANlah-{version}-windows-x64{kind}"))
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
        if matches!(self.news.update, Update::Coming(_)) {
            return Task::none();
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
    }
}
