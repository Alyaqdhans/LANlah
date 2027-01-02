//! What people in a voice show each other, and how the user looks at it.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use iced::futures::stream;
use iced::time::Instant;
use iced::window::{self, Level, Mode};
use iced::{Size as Room, Task};
use lanlah_engine::wire::control::{Show, Style};
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Catalogue, Command, Event, Passing, Shows, Size, Source, Target, Viewer};

use super::dialog::Dialog;
use super::{App, Menu, Message, Shortcut, Tone, WindowEvent};
use crate::ui::i18n::Phrase;
use crate::ui::screens::Touch;
use crate::ui::{film, list};

/// What is asked for when somebody looks at a show: all of it. How large their window is does not
/// matter, because every new size is a new start for everybody who watches.
const ALL: Size = Size::new(u16::MAX as u32, u16::MAX as u32);
/// The same for the small pictures next to the large one.
const SMALL: Size = Size::new(480, 480);
/// How long it may take until somebody is in a voice that they have joined to watch something.
const JOINS: Duration = Duration::from_secs(10);
/// Width of a new window for a show, and the smallest one.
const WIDTH: f32 = 960.0;
const SMALLEST: Room = Room::new(320.0, 180.0);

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
    /// Watches everything that the user has not decided anything about.
    WatchAll,
    /// Does not watch it any more.
    RollUp(PeerId),
    /// Does something with a picture.
    Touch(Touch),
    /// Lets a show fill the screen, or puts it back.
    Fill(Option<PeerId>),
    /// Gives a show a window of its own.
    Detach(PeerId),
    /// Brings it back into the main window.
    Attach(PeerId),
    /// Lets such a window fill the screen, or not any more.
    Stretch(window::Id),
    /// Keeps these windows in front of all others, or not any more.
    StayOnTop,
    /// Says in numbers how shows arrive, or does not any more.
    Numbers,
    /// Changes how loud it is what somebody shows, in percent.
    Volume(PeerId, u16),
    /// Does not play what somebody shows, or plays it again.
    Silence(PeerId, bool),
    /// Changes how soon it is seen what somebody shows. Nothing leaves that to them.
    Style(PeerId, Option<Style>),
    /// Shows nothing any more.
    End,
}

/// Something that can fill the screen, or have a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screened {
    /// What somebody shows.
    Show(PeerId),
    /// The film that the user watches.
    Film,
}

/// A window that shows nothing but a show or a film, for instance on a second screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OwnWindow {
    pub(crate) id: window::Id,
    pub(crate) sight: Screened,
    pub(crate) is_full: bool,
    /// Its width as if the size of everything were 100%.
    pub(crate) width: f32,
    /// Pixels per unit, if the size of everything were 100%.
    pub(crate) density: f32,
}

/// Everything about shows.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) shows: Shows,
    /// The one that hangs in front.
    large: Option<PeerId>,
    /// How high it should be, once its rod was pulled.
    pub(crate) height: Option<f32>,
    /// What fills the screen.
    pub(crate) filled: Option<Screened>,
    windows: Vec<OwnWindow>,
    pub(crate) has_numbers: bool,
    /// What the user has shown last.
    pub(crate) target: Option<Target>,
    /// What the user has watched until they had enough of it. Nobody offers it to them again.
    refused: HashSet<(PeerId, u32)>,
    /// The voice that the user joins to watch what is shown there, and since when.
    eager: Option<(ConversationId, Instant)>,
}

impl State {
    /// What somebody shows.
    pub(crate) fn of(&self, peer: PeerId) -> Option<Show> {
        let shows = self.shows.others.iter();
        shows.clone().find(|(who, _)| *who == peer).map(|(_, s)| *s)
    }

    /// How the pictures of a show get around that the user shows or watches.
    pub(crate) fn passing(&self, owner: PeerId) -> Option<&Passing> {
        let mut passing = self.shows.passing.iter();
        passing.find(|(who, _)| *who == owner).map(|(_, how)| how)
    }

    /// How somebody would like others to see what they show, if they have said so.
    pub(crate) fn wish(&self, owner: PeerId) -> Option<Style> {
        let mut styles = self.shows.styles.iter();
        let wish = styles.find(|(who, _)| *who == owner);
        wish.map(|(_, style)| *style)
            .filter(|style| *style != Style::Automatic)
    }

    /// Whether the user watches somebody.
    pub(crate) fn is_watched(&self, peer: PeerId) -> bool {
        self.shows.watched.iter().any(|(who, _)| *who == peer)
    }

    /// Everything that hangs in the main window, the large one first.
    pub(crate) fn hung(&self) -> Vec<(PeerId, Arc<Viewer>)> {
        let mut hung = self.shows.watched.clone();
        hung.retain(|(peer, _)| !self.is_detached(*peer));
        hung.sort_by_key(|(peer, _)| Some(*peer) != self.large);
        hung
    }

    /// The pictures of somebody whom the user watches.
    pub(crate) fn viewer(&self, peer: PeerId) -> Option<&Arc<Viewer>> {
        let mut watched = self.shows.watched.iter();
        watched
            .find(|(who, _)| *who == peer)
            .map(|(_, viewer)| viewer)
    }

    /// Whether what somebody shows has a window of its own.
    pub(crate) fn is_detached(&self, peer: PeerId) -> bool {
        self.has_window(Screened::Show(peer))
    }

    /// Whether something has a window of its own.
    pub(crate) fn has_window(&self, sight: Screened) -> bool {
        self.windows.iter().any(|own| own.sight == sight)
    }

    /// All windows besides the main one.
    pub(crate) fn windows(&self) -> impl Iterator<Item = window::Id> {
        self.windows.iter().map(|own| own.id)
    }

    pub(crate) fn own_window(&self, id: window::Id) -> Option<&OwnWindow> {
        self.windows.iter().find(|own| own.id == id)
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
    /// Who watches what somebody shows. Older versions do not say that.
    pub(crate) fn watchers(&self, owner: PeerId) -> Option<&[PeerId]> {
        let shows = &self.show.shows;
        if owner == self.me {
            return Some(&shows.audience);
        }
        let mut known = shows.watchers.iter();
        known
            .find(|(who, _)| *who == owner)
            .map(|(_, list)| &list[..])
    }

    /// Everybody who shows something in the voice of the user that they could watch, and have
    /// not decided anything about.
    pub(crate) fn offered_shows(&self) -> Vec<PeerId> {
        let Some(place) = self.voice.place() else {
            return Vec::new();
        };
        if !self.may(place, self.me, Right::Watch) {
            return Vec::new();
        }
        let shows = self.show.shows.others.iter();
        let offered = shows.filter(|(peer, show)| {
            show.conversation == place
                && !self.is_blocked(*peer)
                && !self.show.is_watched(*peer)
                && !self.show.is_detached(*peer)
                && !self.show.refused.contains(&(*peer, show.id))
        });
        offered.map(|(peer, _)| *peer).collect()
    }

    /// Whether anybody shows something in a voice that the user is not in, and could watch.
    pub(crate) fn could_watch(&self, conversation: ConversationId) -> bool {
        let mut shows = self.show.shows.others.iter();
        self.may(conversation, self.me, Right::Watch)
            && shows.any(|(_, show)| show.conversation == conversation)
    }

    /// The user joins a voice to watch what is shown there.
    pub(super) fn join_to_watch(&mut self, conversation: ConversationId) {
        self.show.eager = Some((conversation, Instant::now()));
        self.send(Command::JoinVoice(conversation));
    }

    /// Lets them watch it as soon as they are there.
    pub(super) fn watch_as_promised(&mut self) {
        let Some((conversation, since)) = self.show.eager else {
            return;
        };
        let is_late = since.elapsed() > JOINS;
        if is_late || self.voice.place() == Some(conversation) && self.watch_all() {
            self.show.eager = None;
        }
    }

    /// Watches everything that is offered. Returns whether that was anything.
    fn watch_all(&mut self) -> bool {
        let offered = self.offered_shows();
        let Some(first) = offered.first() else {
            return false;
        };
        self.show.large = Some(*first);
        for peer in &offered {
            let size = if peer == first { ALL } else { SMALL };
            self.send(Command::WatchShow(*peer, size));
        }
        true
    }

    /// Whether a show says how well it arrives.
    pub(crate) const fn shows_numbers(&self) -> bool {
        self.show.has_numbers != self.settings.appearance.details
    }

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
                self.send(Command::WatchShow(peer, ALL));
            }
            Action::WatchAll => {
                self.menu = None;
                self.watch_all();
            }
            Action::RollUp(peer) => {
                let known = self.show.of(peer).map(|show| (peer, show.id));
                self.show.refused.extend(known);
                self.show.height = None;
                self.send(Command::LeaveShow(peer));
                if self.show.filled == Some(Screened::Show(peer)) {
                    return self.fill(None);
                }
            }
            Action::Touch(touch) => return self.touch(touch),
            Action::Fill(peer) => return self.fill(peer.map(Screened::Show)),
            Action::Detach(peer) => {
                let viewer = self.show.viewer(peer);
                let shape = viewer.map_or(film::USUAL, |viewer| film::shape(viewer));
                return self.detach(Screened::Show(peer), shape);
            }
            Action::Attach(peer) => return self.attach(Screened::Show(peer)),
            Action::Stretch(id) => return self.stretch(id),
            Action::StayOnTop => {
                self.configure(|settings| settings.show.on_top = !settings.show.on_top);
                let level = self.level();
                let windows = self.show.windows.iter();
                return Task::batch(windows.map(|own| window::set_level(own.id, level)));
            }
            Action::Numbers => self.show.has_numbers = !self.show.has_numbers,
            Action::Volume(peer, percent) => self.adjust(peer, |preferences| {
                preferences.show_volume = f32::from(percent) / 100.0;
                preferences.show_muted = false;
            }),
            Action::Silence(peer, is_silent) => {
                self.adjust(peer, |preferences| preferences.show_muted = is_silent);
            }
            Action::Style(peer, style) => {
                self.adjust(peer, |preferences| preferences.show_style = style);
            }
            Action::End => {
                self.menu = None;
                self.send(Command::EndShow);
            }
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
                return self.fill(peer.map(Screened::Show));
            }
            Touch::Look { key, is_large } => {
                if let Some(peer) = self.show.find(key) {
                    let size = if is_large { ALL } else { SMALL };
                    self.send(Command::WatchShow(peer, size));
                }
            }
        }
        Task::none()
    }

    /// Lets something fill the screen, or puts everything back.
    pub(super) fn fill(&mut self, sight: Option<Screened>) -> Task<Message> {
        if self.show.filled == sight {
            return Task::none();
        }
        self.show.filled = sight;
        cover(self.window, sight.is_some())
    }

    /// Gives something of this shape a window of its own.
    pub(super) fn detach(&mut self, sight: Screened, shape: Size) -> Task<Message> {
        if self.show.has_window(sight) {
            return Task::none();
        }
        let shape = shape.width as f32 / shape.height as f32;
        let (id, open) = window::open(window::Settings {
            size: Room::new(WIDTH, (WIDTH / shape).clamp(SMALLEST.height, WIDTH)),
            min_size: Some(SMALLEST),
            level: self.level(),
            ..crate::window()
        });
        self.show.windows.push(OwnWindow {
            id,
            sight,
            is_full: false,
            width: WIDTH,
            density: 1.0,
        });
        let back = self.fill(None);
        Task::batch([open.discard(), back])
    }

    /// Closes the window of something, which is in the main window again after that.
    pub(super) fn attach(&mut self, sight: Screened) -> Task<Message> {
        self.close_windows(|own| own.sight == sight)
    }

    /// Closes windows. What they show hangs in the main window again, if it is still
    /// watched.
    fn close_windows(&mut self, is_meant: impl Fn(&OwnWindow) -> bool) -> Task<Message> {
        let gone = self.show.windows.extract_if(.., |own| is_meant(own));
        Task::batch(gone.map(|own| window::close(own.id)).collect::<Vec<_>>())
    }

    /// Lets a window fill the screen, or puts it back.
    fn stretch(&mut self, id: window::Id) -> Task<Message> {
        let own = self.show.windows.iter_mut().find(|own| own.id == id);
        own.map_or_else(Task::none, |own| {
            own.is_full = !own.is_full;
            cover(id, own.is_full)
        })
    }

    /// Whether windows with shows stay in front.
    const fn level(&self) -> Level {
        if self.settings.show.on_top {
            Level::AlwaysOnTop
        } else {
            Level::Normal
        }
    }

    /// Something has happened to a window with a show.
    pub(super) fn handle_own_window(
        &mut self,
        id: window::Id,
        event: WindowEvent,
    ) -> Task<Message> {
        let scale = self.scale();
        let Some(own) = self.show.windows.iter_mut().find(|own| own.id == id) else {
            return Task::none();
        };
        match event {
            WindowEvent::Opened(size) => {
                own.width = size.width * scale;
                return window::scale_factor(id)
                    .map(move |factor| Message::Window(id, WindowEvent::Rescaled(factor)));
            }
            WindowEvent::Resized(size) => own.width = size.width * scale,
            WindowEvent::Rescaled(factor) => own.density = factor,
            WindowEvent::CloseRequested => {
                if own.sight == Screened::Film {
                    self.leave_film_window();
                }
                return self.close_windows(|own| own.id == id);
            }
            WindowEvent::Focused(_) => {}
        }
        Task::none()
    }

    /// Somebody has pressed something while such a window was in front.
    pub(super) fn handle_own_shortcut(
        &mut self,
        id: window::Id,
        shortcut: Shortcut,
    ) -> Task<Message> {
        let is_full = self.show.own_window(id).is_some_and(|own| own.is_full);
        match shortcut {
            Shortcut::Escape if is_full => self.stretch(id),
            Shortcut::Quit => self.quit(),
            _ => Task::none(),
        }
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
        let State {
            shows: known,
            refused,
            ..
        } = &mut self.show;
        *known = *shows;
        refused.retain(|(peer, id)| {
            let mut shows = known.others.iter();
            shows.any(|(who, show)| who == peer && show.id == *id)
        });
        if self.show.shows.watched.is_empty() {
            self.show.height = None;
        }
        // Nobody needs to know anything about a show that is over.
        if let Some((Menu::Show(owner) | Menu::Watchers(owner), _)) = self.menu {
            let shows = &self.show.shows;
            let is_over = if owner == self.me {
                shows.own.is_none()
            } else {
                self.show.of(owner).is_none()
            };
            if is_over {
                self.menu = None;
            }
        }
        self.watch_as_promised();
        let is_over = match self.show.filled {
            Some(Screened::Show(peer)) => !self.show.is_watched(peer),
            _ => false,
        };
        let back = if is_over {
            self.fill(None)
        } else {
            Task::none()
        };
        let watched: Vec<_> = self
            .show
            .shows
            .watched
            .iter()
            .map(|(who, _)| *who)
            .collect();
        let closed = self.close_windows(|own| match own.sight {
            Screened::Show(peer) => !watched.contains(&peer),
            Screened::Film => false,
        });
        Ok(Task::batch([back, closed]))
    }
}

/// Lets a window cover the whole screen, or not any more. A test must not cover what
/// somebody is working on.
fn cover(id: window::Id, is_full: bool) -> Task<Message> {
    if cfg!(feature = "remote") {
        return Task::none();
    }
    let mode = if is_full {
        Mode::Fullscreen
    } else {
        Mode::Windowed
    };
    window::set_mode(id, mode)
}
