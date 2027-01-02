//! Newer versions of LANlah. Others say which one they have, and the project is asked as long as
//! the user allows it, or when they press a button.

use std::cmp::Reverse;
use std::path::PathBuf;
use std::time::Duration;

use iced::Task;
use lanlah_engine::wire::id::PeerId;
use tokio::sync::oneshot;

use super::changes::{self, Release};
use super::dialog::Dialog;
use super::update::Update;
use super::{App, Message, Tone};
use crate::releases::{self, Version};
use crate::swap::Outcome;
use crate::ui::i18n::{self, Lang, Phrase};

/// How often the project is asked.
const PAUSE: Duration = Duration::from_hours(24);
/// When it is asked again if nobody has answered, for example because there is no internet.
const RETRY: Duration = Duration::from_hours(1);

/// What the project says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Nobody has asked, or it has not answered yet.
    #[default]
    None,
    /// It could not be reached.
    Silence,
    /// This is the newest release.
    Newest(Version),
}

/// What is known about versions that are newer than this one.
#[derive(Clone, Debug, Default)]
pub(crate) enum Newer {
    /// Nobody has asked what is new in them.
    #[default]
    Unknown,
    Asking,
    /// The project could not be reached.
    Silence,
    Known(Vec<Release>),
}

/// Something the user wants to know, or what has come of it.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Whether there is a newer version. Now, whatever the settings say.
    Check,
    /// What is new in every version.
    Open,
    /// The same for those that are newer than this one, which only the project knows.
    Fetch,
    /// That is here, or nobody has answered.
    Fetched(Option<Vec<Release>>),
    /// Replaces this version with the newest one.
    Update,
    /// Its package is here, or it is not coming.
    Arrived(Option<PathBuf>),
    /// It has taken the place of this version, or could not.
    Installed(Outcome),
    /// The user does not want this one, but maybe the one after it.
    Skip,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) answer: Answer,
    /// Whether the project is being asked at the moment.
    pub(crate) is_asking: bool,
    /// Counts the questions, so that nobody asks twice.
    round: u64,
    /// The newest version that the user has heard about.
    told: Option<Version>,
    /// The one that the user was asked about since the project has said something.
    pub(super) offered: Option<Version>,
    pub(crate) update: Update,
    /// Whether this version runs for the first time, after an older one.
    is_updated: bool,
    /// What is new in this version and in all before it, once the user wants to know.
    pub(crate) changes: Vec<Release>,
    pub(crate) newer: Newer,
}

impl State {
    pub(super) fn new(told: Option<Version>, is_updated: bool) -> Self {
        Self {
            told,
            is_updated,
            ..Self::default()
        }
    }
}

/// There is a newer version than this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct News {
    pub(crate) version: Version,
    /// Who has it, or nobody if the project has said so.
    pub(crate) owner: Option<PeerId>,
}

/// The newest of all versions, if it is newer than the own one. The project knows best, and
/// of several people it is always the same one.
fn newest(own: Version, known: impl IntoIterator<Item = News>) -> Option<News> {
    let newer = known.into_iter().filter(|news| news.version > own);
    newer.max_by_key(|news| (news.version, Reverse(news.owner)))
}

impl App {
    /// The newest version that anybody knows of, if this is an older one.
    pub(crate) fn news(&self) -> Option<News> {
        let versions = &self.settings.versions;
        let nearby = self.people.values().filter(|person| {
            versions.nearby && person.connection.is_some() && !person.preferences.blocked
        });
        let nearby = nearby.filter_map(|person| {
            Some(News {
                version: Version::parse(person.version.as_deref()?)?,
                owner: Some(person.id),
            })
        });
        let released = match self.news.answer {
            Answer::Newest(version) => Some(News {
                version,
                owner: None,
            }),
            Answer::None | Answer::Silence => None,
        };
        newest(Version::own()?, nearby.chain(released))
    }

    /// Says once that there is a newer version.
    pub(super) fn tell_news(&mut self) -> Task<Message> {
        let Some(news) = self.news() else {
            return Task::none();
        };
        if self.skips(news.version) {
            return Task::none();
        }
        let offer = self.offer(news.version);
        if self.news.told >= Some(news.version) {
            return offer.unwrap_or_else(Task::none);
        }
        self.news.told = Some(news.version);
        self.remember_news(news.version);
        if let Some(offer) = offer {
            return offer;
        }
        let text = self.describe_news(news);
        self.toast_about(Tone::Good, text, Some(Message::News(Action::Open)))
    }

    /// Says once after an update that there is something new.
    pub(super) fn tell_update(&mut self) -> Task<Message> {
        if !std::mem::take(&mut self.news.is_updated) {
            return Task::none();
        }
        let version = lanlah_engine::VERSION;
        let text = i18n::tell(self.ui.lang, Phrase::HasUpdated, version, "");
        self.toast_about(Tone::Good, text, Some(Message::News(Action::Open)))
    }

    pub(super) fn handle_news(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Check if self.news.is_asking => Task::none(),
            Action::Check => {
                self.news.round += 1;
                self.ask_project()
            }
            Action::Open => {
                self.news.changes = changes::known(self.ui.lang);
                self.dialog = Some(Dialog::Changes);
                // Nobody needs to be told any more what they are looking at.
                self.toasts
                    .retain(|toast| !matches!(toast.target, Some(Message::News(Action::Open))));
                Task::none()
            }
            Action::Fetch => self.fetch_changes(),
            Action::Update => self.update_itself(),
            Action::Arrived(file) => self.install(file),
            Action::Installed(outcome) => self.installed(outcome),
            Action::Skip => {
                self.dialog = None;
                if let Some(news) = self.news() {
                    let skipped = news.version.to_string();
                    self.configure(|settings| settings.versions.skipped = skipped);
                }
                Task::none()
            }
            Action::Fetched(newer) => {
                self.news.newer = newer.map_or(Newer::Silence, Newer::Known);
                Task::none()
            }
        }
    }

    /// Asks the project what is new in the newest version, and in those before it.
    fn fetch_changes(&mut self) -> Task<Message> {
        let (Some(news), Some(own)) = (self.news(), Version::own()) else {
            return Task::none();
        };
        if matches!(self.news.newer, Newer::Asking) {
            return Task::none();
        }
        self.news.newer = Newer::Asking;
        let is_arabic = self.ui.lang == Lang::Ar;
        let (tell, told) = oneshot::channel();
        std::thread::spawn(move || {
            let text = releases::changes(news.version, is_arabic);
            if let Err(error) = &text {
                tracing::debug!(%error, "nobody knows what is new");
            }
            let newer = text.map(|text| {
                let mut releases = changes::read(&text);
                releases.retain(|release| release.version > own);
                releases
            });
            // The user may have left in the meantime.
            let _ = tell.send(newer.ok().filter(|releases| !releases.is_empty()));
        });
        Task::perform(told, |newer| {
            Message::News(Action::Fetched(newer.ok().flatten()))
        })
    }

    /// Who has which version.
    pub(crate) fn describe_news(&self, news: News) -> String {
        let (lang, version) = (self.ui.lang, news.version.to_string());
        match news.owner {
            Some(peer) => i18n::tell(lang, Phrase::HasVersion, &self.name(peer), &version),
            None => i18n::tell(lang, Phrase::VersionIsOut, &version, ""),
        }
    }

    /// Asks the project for the newest release unless the user does not want that. Whoever has waited for
    /// the next question gives up.
    pub(super) fn ask_for_release(&mut self) -> Task<Message> {
        self.news.round += 1;
        self.news.answer = Answer::None;
        self.news.is_asking = false;
        // Tests ask nobody.
        if !self.settings.versions.checks || cfg!(feature = "remote") {
            return Task::none();
        }
        self.ask_project()
    }

    fn ask_project(&mut self) -> Task<Message> {
        self.news.is_asking = true;
        let round = self.news.round;
        let (tell, told) = oneshot::channel();
        // Nobody waits for this one when LANlah quits.
        std::thread::spawn(move || {
            let answer = releases::ask();
            if let Err(error) = &answer {
                tracing::debug!(%error, "nobody knows the newest version");
            }
            // The question may not matter any more.
            let _ = tell.send(answer.ok());
        });
        Task::perform(told, move |answer| {
            Message::Released(round, answer.ok().flatten())
        })
    }

    /// The project has answered, or not.
    pub(super) fn hear_release(&mut self, round: u64, version: Option<Version>) -> Task<Message> {
        if round != self.news.round {
            return Task::none();
        }
        self.news.offered = None;
        let pause = if version.is_some() { PAUSE } else { RETRY };
        self.news.is_asking = false;
        self.news.answer = version.map_or(Answer::Silence, Answer::Newest);
        let again = self.settings.versions.checks.then(|| {
            Task::perform(tokio::time::sleep(pause), move |()| {
                Message::AskForRelease(round)
            })
        });
        // Whoever may ask for one thing may ask for the other as well.
        let is_newer = self.news().is_some_and(|news| news.owner.is_none());
        let changes = is_newer.then(|| self.fetch_changes());
        Task::batch([self.tell_news()].into_iter().chain(again).chain(changes))
    }

    /// Lets the project say something, for tests.
    #[cfg(feature = "remote")]
    pub(super) fn imagine_release(&mut self, file: &std::path::Path) -> Task<Message> {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let newer = changes::read(&text);
        let Some(newest) = newer.first() else {
            tracing::error!("there is no version in this file");
            return Task::none();
        };
        self.news.answer = Answer::Newest(newest.version);
        self.news.newer = Newer::Known(newer);
        self.tell_news()
    }

    /// It is time for the next question, unless somebody has asked already.
    pub(super) fn ask_again(&mut self, round: u64) -> Task<Message> {
        if round == self.news.round {
            self.ask_for_release()
        } else {
            Task::none()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_news() {
        let own = Version::parse("0.6.0").unwrap();
        let news = |version, owner: Option<u8>| News {
            version: Version::parse(version).unwrap(),
            owner: owner.map(|number| PeerId::from_bytes([number; 32])),
        };
        assert_eq!(newest(own, []), None);
        let others = [news("0.5.0", Some(1)), news("0.6.0", Some(2))];
        assert_eq!(newest(own, others), None);
        let others = [
            news("0.6.2", Some(1)),
            news("0.6.10", Some(2)),
            news("0.6.1", None),
        ];
        assert_eq!(newest(own, others), Some(others[1]));
        let mut all = [news("0.7.0", Some(2)), news("0.7.0", Some(1))];
        assert_eq!(newest(own, all), Some(all[1]));
        all.reverse();
        assert_eq!(newest(own, all), Some(all[0]));
        let released = news("0.7.0", None);
        assert_eq!(
            newest(own, all.into_iter().chain([released])),
            Some(released)
        );
    }
}
