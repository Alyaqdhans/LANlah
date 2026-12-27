//! Newer versions of LANlah. Others say which one they have, and the project is only asked if
//! the user allows it.

use std::cmp::Reverse;
use std::time::Duration;

use iced::Task;
use lanlah_engine::wire::id::PeerId;
use tokio::sync::oneshot;

use super::{App, Message, Tone};
use crate::releases::{self, Version};
use crate::ui::i18n::{self, Phrase};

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

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) answer: Answer,
    /// Counts the questions, so that nobody asks twice.
    round: u64,
    /// The newest version that the user has heard about.
    told: Option<Version>,
}

impl State {
    pub(super) fn new(told: Option<Version>) -> Self {
        Self {
            told,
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
            Answer::Newest(version) if versions.online => Some(News {
                version,
                owner: None,
            }),
            _ => None,
        };
        newest(Version::own()?, nearby.chain(released))
    }

    /// Says once that there is a newer version.
    pub(super) fn tell_news(&mut self) -> Task<Message> {
        let Some(news) = self.news() else {
            return Task::none();
        };
        if self.news.told >= Some(news.version) {
            return Task::none();
        }
        self.news.told = Some(news.version);
        self.remember_news(news.version);
        let text = self.describe_news(news);
        let place = Message::OpenLink(releases::PLACE.to_owned());
        self.toast_about(Tone::Good, text, Some(place))
    }

    /// Who has which version.
    pub(crate) fn describe_news(&self, news: News) -> String {
        let (lang, version) = (self.ui.lang, news.version.to_string());
        match news.owner {
            Some(peer) => i18n::tell(lang, Phrase::HasVersion, &self.name(peer), &version),
            None => i18n::tell(lang, Phrase::VersionIsOut, &version, ""),
        }
    }

    /// Asks the project for the newest release if the user wants that. Whoever has waited for
    /// the next question gives up.
    pub(super) fn ask_for_release(&mut self) -> Task<Message> {
        self.news.round += 1;
        self.news.answer = Answer::None;
        if !self.settings.versions.online {
            return Task::none();
        }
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
        let pause = if version.is_some() { PAUSE } else { RETRY };
        self.news.answer = version.map_or(Answer::Silence, Answer::Newest);
        let again = Task::perform(tokio::time::sleep(pause), move |()| {
            Message::AskForRelease(round)
        });
        Task::batch([self.tell_news(), again])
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
