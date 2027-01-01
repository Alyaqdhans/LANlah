//! The film that the user watches. There is never more than one.

use std::collections::HashMap;
use std::sync::Arc;

use iced::Task;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::wire::op::{Attachment, Media, Timestamp};
use lanlah_engine::{Command, Event, FileState, FilmNews, Screening, Size};

use super::files;
use super::show::Screened;
use super::{App, Message, Tone};
use crate::ui::film;
use crate::ui::reel::Touch;

/// Whoever has seen less of a film than this begins anew, in microseconds.
const GLANCE: i64 = 3_000_000;

/// Something about films.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    /// Opens one, from a time on in microseconds.
    Open(AttachmentId, i64),
    /// Goes on with it, or lets it stand still.
    Toggle,
    /// Changes how loud it is, in percent.
    Volume(u16),
    /// Lets another track of its sound be heard.
    Sound(u32),
    /// Turns its sound off, or on again.
    Silence(bool),
    /// The one that is not the case at the moment.
    Mute,
    /// Lets it fill the screen, or puts it back.
    Fill,
    /// Gives it a window of its own, or brings it back to its message.
    Detach,
    /// Time has gone by.
    Tick,
}

/// What the interface knows about the film.
#[derive(Debug)]
pub(crate) struct State {
    /// The one that is open, or about to be.
    pub(crate) of: Option<AttachmentId>,
    pub(crate) screening: Option<Arc<Screening>>,
    /// What it is called.
    name: String,
    /// Where its message is, and when that was sent.
    home: Option<(ConversationId, Timestamp)>,
    /// Where the user has stopped watching others, in microseconds.
    places: HashMap<AttachmentId, i64>,
    /// How loud films are, in percent, and whether they can be heard at all.
    pub(crate) volume: u16,
    pub(crate) is_silent: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            of: None,
            screening: None,
            name: String::new(),
            home: None,
            places: HashMap::new(),
            volume: 100,
            is_silent: false,
        }
    }
}

impl State {
    /// The film itself, if it is this one.
    pub(crate) fn screening(&self, of: AttachmentId) -> Option<&Arc<Screening>> {
        self.screening.as_ref().filter(|_| self.of == Some(of))
    }

    /// Where somebody goes on with this one, in microseconds.
    pub(crate) fn place(&self, of: AttachmentId) -> i64 {
        self.places.get(&of).copied().unwrap_or_default()
    }

    /// Remembers where the film is that is open.
    fn mark_place(&mut self) {
        let (Some(of), Some(screening)) = (self.of, &self.screening) else {
            return;
        };
        let film = screening.state();
        if film.is_over || film.time < GLANCE {
            self.places.remove(&of);
        } else {
            self.places.insert(of, film.time);
        }
    }

    /// Whether time goes by in it.
    pub(crate) fn is_playing(&self) -> bool {
        let screening = self.screening.as_ref();
        screening.is_some_and(|screening| screening.state().is_playing)
    }

    /// Lets it wait until the user comes back to it.
    pub(super) fn stand_still(&self) {
        if let Some(screening) = &self.screening {
            screening.play(false);
        }
    }

    /// What shape its pictures have.
    fn shape(&self) -> Size {
        let contents = self
            .screening
            .as_ref()
            .and_then(|film| film.state().contents);
        let shown = contents.and_then(|contents| contents.shown());
        shown.map_or(film::USUAL, |(width, height)| Size::new(width, height))
    }

    fn set_volume(&self) {
        self.screening.iter().for_each(|own| self.tune(own));
    }

    /// Makes a film as loud as all of them are.
    pub(super) fn tune(&self, screening: &Screening) {
        let volume = if self.is_silent { 0 } else { self.volume };
        screening.set_volume(f32::from(volume) / 100.0);
    }
}

/// Whether something that was sent is a film. Older versions do not say so.
pub(crate) fn is_film(file: &Attachment) -> bool {
    let is_file = matches!(file.media, Media::File);
    is_file && (file.film.is_some() || lanlah_engine::is_film(&file.name))
}

/// What happens when somebody does something with a film.
pub(crate) fn touched(of: AttachmentId, touch: Touch) -> Message {
    match touch {
        Touch::Open(time) => Message::Film(Action::Open(of, time)),
        Touch::Toggle => Message::Film(Action::Toggle),
        Touch::Fill => Message::Film(Action::Fill),
        Touch::Silence => Message::Film(Action::Mute),
        Touch::Menu(at) => {
            let place = crate::ui::floating::Place::At(at);
            Message::OpenMenu(super::Menu::File(of), place)
        }
    }
}

impl App {
    /// What the film is called that the user watches.
    pub(crate) fn film_name(&self) -> String {
        self.film.name.clone()
    }

    /// Whether a film has the whole screen or a window of its own.
    pub(crate) fn has_film_elsewhere(&self) -> bool {
        self.show.filled == Some(Screened::Film) || self.show.has_window(Screened::Film)
    }

    pub(super) fn handle_film(&mut self, action: Action) -> Task<Message> {
        // Somebody may just be looking at something else.
        if !matches!(action, Action::Tick | Action::Volume(_)) {
            self.menu = None;
        }
        match action {
            Action::Open(of, time) => {
                if let Some(screening) = self.film.screening(of) {
                    screening.go(time);
                    screening.play(true);
                } else if self.film.of != Some(of)
                    && let Some((file, _)) = self.attachment(of)
                {
                    let name = file.name.clone();
                    let post = self.current().and_then(|chat| chat.post(of.message));
                    let home = self.open.zip(post.map(|post| post.entry.place));
                    self.film.mark_place();
                    self.film.screening = None;
                    self.film.of = Some(of);
                    (self.film.name, self.film.home) = (name, home);
                    self.send(Command::Watch(of, time));
                }
            }
            Action::Toggle => {
                if let Some(screening) = &self.film.screening {
                    screening.play(!screening.state().is_playing);
                }
            }
            Action::Volume(percent) => {
                (self.film.volume, self.film.is_silent) = (percent, percent == 0);
                self.film.set_volume();
            }
            Action::Sound(track) => {
                if let Some(screening) = &self.film.screening {
                    screening.choose_sound(Some(track));
                }
            }
            Action::Silence(is_silent) => {
                self.film.is_silent = is_silent;
                if self.film.volume == 0 {
                    self.film.volume = 100;
                }
                self.film.set_volume();
                self.tune_cutting();
            }
            Action::Mute => return self.handle_film(Action::Silence(!self.film.is_silent)),
            Action::Fill => {
                let is_filled = self.show.filled == Some(Screened::Film);
                let sight = (!is_filled && self.film.of.is_some()).then_some(Screened::Film);
                return self.fill(sight);
            }
            Action::Detach => {
                if self.show.has_window(Screened::Film) {
                    let back = self.attach(Screened::Film);
                    return Task::batch([back, self.go_to_film()]);
                }
                let shape = self.film.shape();
                let back = self.fill(None);
                return Task::batch([back, self.detach(Screened::Film, shape)]);
            }
            Action::Tick => {}
        }
        Task::none()
    }

    /// Whether the message of the film is in the chat that is open.
    fn is_at_film(&self) -> bool {
        let post = |of: AttachmentId| self.current()?.post(of.message);
        self.film.of.and_then(post).is_some()
    }

    /// Goes to the message of the film, unless that is on the screen already.
    fn go_to_film(&self) -> Task<Message> {
        match (self.film.of, self.film.home) {
            (Some(of), Some((conversation, time))) if !self.is_at_film() => {
                Task::done(Message::OpenAt(conversation, of.message, time))
            }
            _ => Task::none(),
        }
    }

    /// Nobody watches it any more. Whoever comes back to it goes on where they were.
    fn put_film_away(&mut self) {
        self.film.mark_place();
        if self.film.of.take().is_some() {
            self.film.screening = None;
            self.send(Command::StopWatching);
        }
    }

    /// The same, and it does not fill anything any more either.
    pub(super) fn close_film(&mut self) -> Task<Message> {
        self.put_film_away();
        let back = if self.show.filled == Some(Screened::Film) {
            self.fill(None)
        } else {
            Task::none()
        };
        Task::batch([back, self.attach(Screened::Film)])
    }

    /// The user looks at something else. Nobody sees a film any more that is only among messages.
    pub(super) fn leave_film(&mut self) {
        if !self.has_film_elsewhere() {
            self.put_film_away();
        }
    }

    /// The window of the film is closed. Whoever does that does not want to hear it any more.
    pub(super) fn leave_film_window(&mut self) {
        if self.is_at_film() {
            self.film.stand_still();
        } else {
            self.put_film_away();
        }
    }

    pub(super) fn hear_film(&mut self, event: Event) -> Result<Task<Message>, Event> {
        let Event::Film(news) = event else {
            return Err(event);
        };
        Ok(match news {
            FilmNews::Opened(None, screening) => {
                self.show_cutting(screening);
                Task::none()
            }
            FilmNews::Opened(of, screening) => {
                if of == self.film.of {
                    self.film.screening = Some(screening);
                    self.film.set_volume();
                }
                Task::none()
            }
            FilmNews::Seen(path, preview) => {
                self.preview_cutting(&path, preview);
                Task::none()
            }
            FilmNews::Failed(None, trouble) => {
                let text = self.ui.say(files::trouble(&trouble, true)).to_owned();
                let toast = self.toast(Tone::Bad, text);
                Task::batch([self.leave_cutting(), toast])
            }
            FilmNews::Failed(of, trouble) if of == self.film.of => {
                let text = self.ui.say(files::trouble(&trouble, false)).to_owned();
                let toast = self.toast(Tone::Bad, text);
                Task::batch([self.close_film(), toast])
            }
            FilmNews::Changed | FilmNews::Failed(..) => Task::none(),
        })
    }

    /// Whether all of a film is here, or how much of it.
    pub(crate) fn share_here(&self, of: AttachmentId) -> f32 {
        match self.files.info(of).map(|info| &info.state) {
            Some(FileState::Here { .. }) => 1.0,
            Some(FileState::Arriving(way) | FileState::Waiting(way) | FileState::Paused(way)) => {
                way.done as f32 / way.total.max(1) as f32
            }
            _ => 0.0,
        }
    }
}
