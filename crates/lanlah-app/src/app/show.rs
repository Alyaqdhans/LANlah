//! What people in a voice show each other, and how the user looks at it.

use std::sync::Arc;

use iced::Task;
use iced::futures::stream;
use lanlah_engine::wire::control::Show;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Catalogue, Command, Event, Shows, Size, Source, Target, Viewer};

use super::dialog::Dialog;
use super::{App, Message, Tone};
use crate::ui::i18n::Phrase;
use crate::ui::list;
use crate::ui::screens::Touch;

/// The size that is asked for until it is known how large a show is shown.
const GUESS: Size = Size::new(1280, 720);

/// Something the user does about shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    /// Looks for something to show.
    Choose,
    /// Lets the user choose in the dialog of the system.
    Ask,
    /// Nothing can be chosen there.
    Refused,
    /// Shows it, instead of whatever is shown.
    Start(Target),
    /// Watches what somebody shows.
    Watch(PeerId),
    /// Does not watch it any more.
    RollUp(PeerId),
    /// Does something with a picture.
    Touch(Touch),
    /// Lets a show fill the screen, or puts it back.
    Fill(Option<PeerId>),
    /// Says in numbers how shows arrive, or does not any more.
    Numbers,
    /// Changes how loud it is what somebody shows, in percent.
    Volume(PeerId, u16),
    /// Does not play what somebody shows, or plays it again.
    Silence(PeerId, bool),
    /// Shows nothing any more.
    End,
}

/// Everything about shows.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) shows: Shows,
    /// The one that hangs in front.
    large: Option<PeerId>,
    /// How high it should be, once its rod was pulled.
    pub(crate) height: Option<f32>,
    /// The one that fills the screen.
    pub(crate) filled: Option<PeerId>,
    pub(crate) has_numbers: bool,
    /// What the user has shown last.
    pub(crate) target: Option<Target>,
}

impl State {
    /// What somebody shows.
    pub(crate) fn of(&self, peer: PeerId) -> Option<Show> {
        let shows = self.shows.others.iter();
        shows.clone().find(|(who, _)| *who == peer).map(|(_, s)| *s)
    }

    /// Whether the user watches somebody.
    pub(crate) fn is_watched(&self, peer: PeerId) -> bool {
        self.shows.watched.iter().any(|(who, _)| *who == peer)
    }

    /// Everybody the user watches, the large one first.
    pub(crate) fn watched(&self) -> Vec<(PeerId, Arc<Viewer>)> {
        let mut watched = self.shows.watched.clone();
        watched.sort_by_key(|(peer, _)| Some(*peer) != self.large);
        watched
    }

    /// Whose picture has this key.
    fn find(&self, key: u64) -> Option<PeerId> {
        let watched = self.shows.watched.iter().map(|(peer, _)| *peer);
        watched
            .into_iter()
            .find(|peer| list::key(peer.as_bytes()) == key)
    }
}

impl App {
    pub(super) fn handle_show(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Choose => return self.choose(),
            Action::Ask => return self.ask(),
            Action::Refused => {
                let text = self.ui.say(Phrase::ShowFailed).to_owned();
                return self.toast(Tone::Bad, text);
            }
            Action::Start(target) => {
                self.dialog = None;
                self.show.target = Some(target.clone());
                self.send(Command::StartShow(target));
                return self.refocus();
            }
            Action::Watch(peer) => {
                self.menu = None;
                self.show.large = Some(peer);
                self.send(Command::WatchShow(peer, GUESS));
            }
            Action::RollUp(peer) => {
                self.show.height = None;
                self.send(Command::LeaveShow(peer));
                if self.show.filled == Some(peer) {
                    return self.fill(None);
                }
            }
            Action::Touch(touch) => return self.touch(touch),
            Action::Fill(peer) => return self.fill(peer),
            Action::Numbers => self.show.has_numbers = !self.show.has_numbers,
            Action::Volume(peer, percent) => self.adjust(peer, |preferences| {
                preferences.show_volume = f32::from(percent) / 100.0;
                preferences.show_muted = false;
            }),
            Action::Silence(peer, is_silent) => {
                self.adjust(peer, |preferences| preferences.show_muted = is_silent);
            }
            Action::End => self.send(Command::EndShow),
        }
        Task::none()
    }

    /// Lets the user choose among everything that could be shown.
    fn choose(&mut self) -> Task<Message> {
        // Tests must not see what somebody has on their screen.
        let source = if cfg!(feature = "remote") {
            Source::Imagination
        } else {
            Source::System
        };
        self.menu = None;
        if source == Source::System && !lanlah_engine::can_show() {
            let text = self.ui.say(Phrase::ShowingNeedsMore).to_owned();
            return self.toast(Tone::Bad, text);
        }
        if source == Source::System && lanlah_engine::has_dialog() {
            self.dialog = Some(Dialog::Show {
                catalogue: None,
                offers: Vec::new(),
            });
            return Task::none();
        }
        let (sender, offers) = tokio::sync::mpsc::unbounded_channel();
        // Nobody listens any more once the dialog is closed.
        let report = move |offers| drop(sender.send(offers));
        let catalogue = match Catalogue::open(source, report) {
            Ok(catalogue) => catalogue,
            Err(error) => {
                tracing::error!(%error, "there is no thread to look for windows");
                return Task::none();
            }
        };
        self.dialog = Some(Dialog::Show {
            catalogue: Some(catalogue),
            offers: Vec::new(),
        });
        let lists = stream::unfold(offers, |mut offers| async {
            offers.recv().await.map(|list| (list, offers))
        });
        Task::run(lists, Message::Offers)
    }

    /// Shows the dialog of the system.
    fn ask(&mut self) -> Task<Message> {
        self.dialog = None;
        let (sender, answer) = tokio::sync::oneshot::channel();
        // Nobody waits any more while quitting.
        let report = move |chosen| drop(sender.send(chosen));
        let has_pointer = self.settings.show.pointer;
        if let Err(error) = lanlah_engine::choose(has_pointer, report) {
            tracing::error!(%error, "there is no thread for the dialog");
            return Task::none();
        }
        let answer = async move {
            match answer.await {
                Ok(Ok(Some(target))) => Some(Action::Start(target)),
                Ok(Err(_)) => Some(Action::Refused),
                // They have changed their mind.
                Ok(Ok(None)) | Err(_) => None,
            }
        };
        Task::future(answer).and_then(|action| Task::done(Message::Show(action)))
    }

    fn touch(&mut self, touch: Touch) -> Task<Message> {
        match touch {
            Touch::Pull(height) => self.show.height = Some(height),
            Touch::RollUp(key) => {
                if let Some(peer) = self.show.find(key) {
                    return self.handle_show(Action::RollUp(peer));
                }
            }
            Touch::Enlarge(key) => self.show.large = self.show.find(key),
            Touch::Fill(key) => {
                let peer = self.show.find(key).filter(|_| self.show.filled.is_none());
                return self.fill(peer);
            }
            Touch::Measure(key, size) => {
                if let Some(peer) = self.show.find(key) {
                    self.send(Command::WatchShow(peer, size));
                }
            }
        }
        Task::none()
    }

    /// Lets a show fill the screen, or puts everything back.
    fn fill(&mut self, peer: Option<PeerId>) -> Task<Message> {
        if self.show.filled == peer {
            return Task::none();
        }
        self.show.filled = peer;
        // A test must not cover what somebody is working on.
        #[cfg(not(feature = "remote"))]
        if let Some(id) = self.window {
            use iced::window::{Mode, set_mode};

            let mode = match peer {
                Some(_) => Mode::Fullscreen,
                None => Mode::Windowed,
            };
            return set_mode(id, mode);
        }
        Task::none()
    }

    /// Whether Escape has put a show back.
    pub(super) fn leave_full_screen(&mut self) -> Option<Task<Message>> {
        self.show.filled.map(|_| self.fill(None))
    }

    /// News about shows from the engine. Returns `None` for everything else.
    pub(super) fn hear_show(&mut self, event: Event) -> Result<Task<Message>, Event> {
        let Event::Shows(shows) = event else {
            return Err(event);
        };
        self.show.shows = *shows;
        if self.show.shows.watched.is_empty() {
            self.show.height = None;
        }
        let is_over = self
            .show
            .filled
            .is_some_and(|peer| !self.show.is_watched(peer));
        Ok(if is_over {
            self.fill(None)
        } else {
            Task::none()
        })
    }
}
