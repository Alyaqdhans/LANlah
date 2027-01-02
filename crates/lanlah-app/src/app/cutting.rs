//! Taking a part out of a film before it is sent.
//!
//! Nothing is encoded again, so this takes no longer than a copy, and the part looks exactly like
//! the film. Whoever gets it gets nothing else of the film.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::Task;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::wire::op::MAX_ATTACHMENTS;
use lanlah_engine::{Command, Draft, FILM_ENDINGS, FilmPreview, Screening, Way, is_film};

use super::files::Attached;
use super::{App, Message, Tone, release_focus};
use crate::ui::i18n::{self, Phrase};

/// Whoever leaves out less than this at the end wants to have all of it, in microseconds.
const WHOLE: i64 = 150_000;

/// What somebody does while they choose a part.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// They look for a film first.
    Search,
    /// This is the film, and it is for this conversation.
    Open(ConversationId, PathBuf),
    /// It is about to be sent already, with this number.
    Again(ConversationId, u64),
    /// From now on, the part goes from one time to the other, in microseconds.
    Mark(i64, i64),
    /// The film goes on, or stands still.
    Toggle,
    /// This is the part.
    Take,
    /// Everything stays as it was.
    Leave,
}

/// What a file is about to be sent of, if it is a film.
#[derive(Clone, Debug)]
pub(crate) struct Whole {
    /// Where the film is.
    pub(crate) path: PathBuf,
    /// From when to when the part goes, unless it is all of it.
    pub(crate) part: Option<(i64, i64)>,
}

/// A film of which somebody wants to have a part.
#[derive(Debug)]
pub(crate) struct Cutting {
    conversation: ConversationId,
    /// What is about to be sent until now.
    replaces: Option<u64>,
    path: PathBuf,
    pub(crate) name: String,
    pub(crate) screening: Option<Arc<Screening>>,
    pub(crate) preview: Option<Arc<FilmPreview>>,
    /// From when to when the part goes, as soon as somebody has chosen that.
    part: Option<(i64, i64)>,
}

impl Cutting {
    /// How long the film is, in microseconds, or 0 if nobody knows yet.
    pub(crate) fn length(&self) -> i64 {
        let contents = self
            .screening
            .as_ref()
            .and_then(|film| film.state().contents);
        contents.and_then(|contents| contents.duration).unwrap_or(0)
    }

    /// Whether time goes by in it.
    pub(crate) fn is_playing(&self) -> bool {
        let screening = self.screening.as_ref();
        screening.is_some_and(|screening| screening.state().is_playing)
    }

    /// From when to when the part goes.
    pub(crate) fn part(&self) -> (i64, i64) {
        let length = self.length();
        let (from, to) = self.part.unwrap_or((0, length));
        (from, to.min(length.max(from)))
    }

    /// Roughly how many bytes that is.
    pub(crate) fn size(&self) -> u64 {
        let (from, to) = self.part();
        self.screening
            .as_ref()
            .map_or(0, |film| film.bytes(from, to))
    }

    /// Whether nothing is left out.
    pub(crate) fn is_whole(&self) -> bool {
        let (from, to) = self.part();
        let keys = self.screening.as_ref().map(|film| film.keys());
        let first = keys.and_then(|keys| keys.first().map(|key| key.time));
        from <= first.unwrap_or(0) && to >= self.length() - WHOLE
    }
}

/// What a part of a film is called, without an ending.
fn name_of_part(film: &str, (from, to): (i64, i64)) -> String {
    let stem = Path::new(film).file_stem();
    let stem = stem.map_or(film.into(), |stem| stem.to_string_lossy());
    let time = |time: i64| {
        let text = i18n::duration(time.max(0).cast_unsigned() / 1_000_000);
        let text = text.trim_matches(['\u{2066}', '\u{2069}']);
        // Not every system accepts a colon.
        text.replace(':', ".")
    };
    format!("{stem} {}-{}", time(from), time(to))
}

impl App {
    pub(super) fn handle_cutting(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        match action {
            Action::Search => {
                let Some(conversation) = self.open else {
                    return Task::none();
                };
                let open = move |path| Message::Cut(Action::Open(conversation, path));
                #[cfg(feature = "remote")]
                if let Some(path) = crate::remote::chosen() {
                    return Task::done(open(path));
                }
                if cfg!(feature = "remote") {
                    // Tests stay out of the way of whoever is using the computer.
                    return Task::none();
                }
                let dialog = rfd::AsyncFileDialog::new();
                let dialog = dialog.add_filter(self.ui.say(Phrase::Films), &FILM_ENDINGS);
                let chosen = async move { Some(dialog.pick_file().await?.path().to_owned()) };
                Task::perform(chosen, move |path| path.map(open)).and_then(Task::done)
            }
            Action::Open(conversation, path) => self.begin_cutting(conversation, None, path, None),
            Action::Again(conversation, number) => {
                let chat = self.chats.get(&conversation);
                let file =
                    chat.and_then(|chat| chat.files.iter().find(|file| file.number == number));
                let Some(Whole { path, part }) = file.and_then(|file| file.film.clone()) else {
                    return Task::none();
                };
                self.begin_cutting(conversation, Some(number), path, part)
            }
            Action::Mark(from, to) => {
                if let Some(cutting) = &mut self.cutting {
                    cutting.part = Some((from, to));
                }
                Task::none()
            }
            Action::Toggle => {
                if let Some(cutting) = &self.cutting
                    && let Some(screening) = &cutting.screening
                {
                    let film = screening.state();
                    let (from, to) = cutting.part();
                    if !film.is_playing && !(from..to - WHOLE).contains(&film.time) {
                        screening.go(from);
                    }
                    screening.play(!film.is_playing);
                }
                Task::none()
            }
            Action::Take => self.take_part(),
            Action::Leave => self.leave_cutting(),
        }
    }

    fn begin_cutting(
        &mut self,
        conversation: ConversationId,
        replaces: Option<u64>,
        path: PathBuf,
        part: Option<(i64, i64)>,
    ) -> Task<Message> {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy().into_owned();
        if !is_film(&name) {
            return self.toast(Tone::Bad, self.ui.say(Phrase::FilmUncut));
        }
        let back = self.close_film();
        let begin = part.map_or(0, |(from, _)| from);
        self.send(Command::WatchFile(path.clone(), begin));
        self.cutting = Some(Cutting {
            conversation,
            replaces,
            path,
            name,
            screening: None,
            preview: None,
            part,
        });
        Task::batch([back, release_focus()])
    }

    /// The film that somebody wants to cut is open.
    pub(super) fn show_cutting(&mut self, screening: Arc<Screening>) {
        if let Some(cutting) = &mut self.cutting {
            // They look at it first.
            screening.play(false);
            self.film.tune(&screening);
            cutting.screening = Some(screening);
        }
    }

    /// Films are louder or quieter now.
    pub(super) fn tune_cutting(&self) {
        let cutting = self.cutting.as_ref();
        if let Some(screening) = cutting.and_then(|cutting| cutting.screening.as_ref()) {
            self.film.tune(screening);
        }
    }

    /// What it looks like is known.
    pub(super) fn preview_cutting(&mut self, path: &Path, preview: Arc<FilmPreview>) {
        if let Some(cutting) = self.cutting.as_mut().filter(|cutting| cutting.path == path) {
            cutting.preview = Some(preview);
        }
    }

    /// Nobody chooses a part any more.
    pub(super) fn end_cutting(&mut self) {
        if self.cutting.take().is_some() {
            self.send(Command::StopWatching);
        }
    }

    pub(super) fn leave_cutting(&mut self) -> Task<Message> {
        self.end_cutting();
        self.refocus()
    }

    /// Takes along what was chosen.
    fn take_part(&mut self) -> Task<Message> {
        let Some(cutting) = &self.cutting else {
            return Task::none();
        };
        let (conversation, before) = (cutting.conversation, cutting.replaces);
        let path = cutting.path.clone();
        if cutting.is_whole() {
            let was_cut = self.chats.get(&conversation).is_some_and(|chat| {
                let mut files = chat.files.iter();
                let own = files.find(|file| Some(file.number) == before);
                own.is_some_and(|file| file.film.as_ref().is_some_and(|film| film.part.is_some()))
            });
            if before.is_none() || was_cut {
                self.take_back(conversation, before);
                self.send_along(conversation, vec![path]);
            }
            return self.leave_cutting();
        }
        let times = cutting.part();
        let (name, size) = (name_of_part(&cutting.name, times), cutting.size());
        let number = self.files.number();
        let film = Whole {
            path: path.clone(),
            part: Some(times),
        };
        let attached = Attached {
            number,
            name: format!("{name}.mp4"),
            draft: Draft::Packing(Way::default()),
            film: Some(film),
        };
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return self.leave_cutting();
        };
        let place = chat
            .files
            .iter()
            .position(|file| Some(file.number) == before);
        if place.is_none() && chat.files.len() >= MAX_ATTACHMENTS {
            return self.leave_cutting();
        }
        chat.is_armed = false;
        match place {
            Some(place) => chat.files[place] = attached,
            None => chat.files.push(attached),
        }
        if let Some(before) = before {
            self.send(Command::Detach(before));
        }
        self.send(Command::Cut {
            draft: number,
            conversation,
            path,
            name,
            times,
            size,
        });
        self.leave_cutting()
    }

    fn take_back(&mut self, conversation: ConversationId, number: Option<u64>) {
        if let Some(number) = number
            && let Some(chat) = self.chats.get_mut(&conversation)
        {
            chat.take_back(number);
            self.send(Command::Detach(number));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_says_what_it_is() {
        let name = |film, times| name_of_part(film, times);
        assert_eq!(name("trip.mov", (12_400_000, 95_000_000)), "trip 0.12-1.35");
        assert_eq!(name("a.b.mkv", (0, 3_725_000_000)), "a.b 0.00-1.02.05");
    }
}
