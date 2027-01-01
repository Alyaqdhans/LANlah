//! Pictures that were opened, for everybody who shows them.
//!
//! Opening one can take a while, so a thread of its own does that. It opens what was asked
//! for last first, because that is what somebody looks at. What nobody has looked at for a
//! while is forgotten once there is too much.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use lanlah_engine::FilmPreview;
use lanlah_engine::pictures::{self, Movie, Picture};

use crate::render;

/// Bytes that all pictures may take together.
const ROOM: usize = 192 << 20;
/// Films of which it is known what they look like. Each of them takes about three megabytes.
const FILMS: usize = 24;
/// Pictures of a movie that are opened before they are needed.
const AHEAD: usize = 2;
/// The longest side that every graphics adapter can show.
pub(crate) const LONGEST: u32 = 8192;

static GALLERY: OnceLock<Gallery> = OnceLock::new();

/// What is known about a picture.
#[derive(Clone, Debug)]
pub(crate) enum Exhibit {
    /// It is being opened.
    Coming,
    /// It is here, but it may be smaller than it should be for a moment.
    Here {
        picture: Arc<Picture>,
        is_moving: bool,
    },
    /// It cannot be shown.
    Broken,
}

struct Entry {
    exhibit: Exhibit,
    /// The room for which it was opened, or is going to be.
    room: (u32, u32),
    used: Instant,
}

#[derive(Default)]
struct State {
    entries: HashMap<PathBuf, Entry>,
    /// What has to be opened, the most urgent one last.
    waiting: Vec<(PathBuf, (u32, u32))>,
    /// What films look like, and when somebody has looked at that.
    films: HashMap<PathBuf, (Option<Arc<FilmPreview>>, Instant)>,
    /// Trailers that have to be read.
    trailers: Vec<PathBuf>,
    blurs: HashMap<Vec<u8>, Option<Arc<Picture>>>,
}

#[derive(Default)]
struct Gallery {
    state: Mutex<State>,
    alarm: Condvar,
}

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let gallery = GALLERY.get_or_init(|| {
        let worker = thread::Builder::new().name("gallery".to_owned());
        if let Err(error) = worker.spawn(open_all) {
            tracing::error!(%error, "there is no thread to open pictures");
        }
        Gallery::default()
    });
    let mut state = gallery.state.lock().unwrap_or_else(PoisonError::into_inner);
    work(&mut state)
}

/// Whether what was opened for one room is good enough for another one.
fn is_enough(opened: (u32, u32), wanted: (u32, u32)) -> bool {
    opened.0 >= wanted.0 && opened.1 >= wanted.1
}

/// Asks for a picture that has to fill this room. As soon as there is more to see, all
/// windows are drawn again.
pub(crate) fn exhibit(path: &Path, room: (u32, u32)) -> Exhibit {
    let room = (room.0.min(LONGEST), room.1.min(LONGEST));
    let (exhibit, is_new) = with(|state| {
        if let Some(entry) = state.entries.get_mut(path) {
            entry.used = Instant::now();
            let exhibit = entry.exhibit.clone();
            if is_enough(entry.room, room) || matches!(exhibit, Exhibit::Broken) {
                return (exhibit, false);
            }
            entry.room = room;
            state.ask(path, room);
            return (exhibit, true);
        }
        let entry = Entry {
            exhibit: Exhibit::Coming,
            room,
            used: Instant::now(),
        };
        state.entries.insert(path.to_owned(), entry);
        state.ask(path, room);
        (Exhibit::Coming, true)
    });
    if is_new && let Some(gallery) = GALLERY.get() {
        gallery.alarm.notify_one();
    }
    exhibit
}

/// What a film looks like according to its trailer. As soon as that is known, all windows are drawn
/// again.
pub(crate) fn preview(trailer: &Path) -> Option<Arc<FilmPreview>> {
    let (preview, is_new) = with(|state| {
        if let Some((preview, used)) = state.films.get_mut(trailer) {
            *used = Instant::now();
            return (preview.clone(), false);
        }
        state
            .films
            .insert(trailer.to_owned(), (None, Instant::now()));
        state.trailers.push(trailer.to_owned());
        (None, true)
    });
    if is_new && let Some(gallery) = GALLERY.get() {
        gallery.alarm.notify_one();
    }
    preview
}

/// Roughly what a picture looks like that is not here.
pub(crate) fn blurred(blur: &[u8]) -> Option<Arc<Picture>> {
    with(|state| {
        if let Some(known) = state.blurs.get(blur) {
            return known.clone();
        }
        let picture = pictures::blurred(blur).map(Arc::new);
        if state.blurs.len() > 500 {
            state.blurs.clear();
        }
        state.blurs.insert(blur.to_vec(), picture.clone());
        picture
    })
}

impl State {
    fn ask(&mut self, path: &Path, room: (u32, u32)) {
        self.waiting.retain(|(waiting, _)| waiting != path);
        self.waiting.push((path.to_owned(), room));
    }

    /// The same for films.
    fn trim_films(&mut self) {
        while self.films.len() > FILMS {
            let oldest = self.films.iter().min_by_key(|(_, (_, used))| *used);
            let Some(oldest) = oldest.map(|(path, _)| path.clone()) else {
                return;
            };
            self.films.remove(&oldest);
        }
    }

    /// Forgets what nobody has looked at for the longest time until the rest fits.
    fn trim(&mut self) {
        let size = |entry: &Entry| match &entry.exhibit {
            Exhibit::Here { picture, .. } => picture.pixels.len(),
            _ => 0,
        };
        let mut sum: usize = self.entries.values().map(size).sum();
        while sum > ROOM {
            let all = self.entries.iter().filter(|(_, entry)| size(entry) > 0);
            let oldest = all.min_by_key(|(_, entry)| entry.used);
            let Some((path, bytes)) = oldest.map(|(path, entry)| (path.clone(), size(entry)))
            else {
                break;
            };
            self.entries.remove(&path);
            sum -= bytes;
        }
    }
}

/// Opens whatever anybody asks for.
fn open_all() {
    let gallery = GALLERY.wait();
    loop {
        let (path, room) = {
            let state = gallery.state.lock().unwrap_or_else(PoisonError::into_inner);
            let state = gallery.alarm.wait_while(state, |state| {
                state.waiting.is_empty() && state.trailers.is_empty()
            });
            let mut state = state.unwrap_or_else(PoisonError::into_inner);
            if let Some(trailer) = state.trailers.pop() {
                drop(state);
                let preview = FilmPreview::read(&trailer).map(Arc::new);
                with(|state| {
                    state.films.insert(trailer, (preview, Instant::now()));
                    state.trim_films();
                });
                render::redraw();
                continue;
            }
            match state.waiting.pop() {
                Some(next) => next,
                None => continue,
            }
        };
        let exhibit = match pictures::open(&path, room) {
            Ok(opened) => Exhibit::Here {
                picture: Arc::new(opened.picture),
                is_moving: opened.is_moving,
            },
            Err(error) => {
                tracing::warn!(%error, "a picture cannot be shown");
                Exhibit::Broken
            }
        };
        with(|state| {
            if let Some(entry) = state.entries.get_mut(&path) {
                entry.exhibit = exhibit;
            }
            state.trim();
        });
        render::redraw();
    }
}

/// A picture that moves, while somebody looks at it.
pub(crate) struct Player {
    pictures: Receiver<(Picture, Duration)>,
    current: Option<Arc<Picture>>,
    /// Until when the current one is shown.
    until: Instant,
}

impl Player {
    pub(crate) fn new(path: &Path, room: (u32, u32), now: Instant) -> Self {
        let (sender, pictures) = sync_channel(AHEAD);
        let path = path.to_owned();
        let worker = thread::Builder::new().name("movie".to_owned());
        let worker = worker.spawn(move || {
            // It ends when nobody looks at it any more.
            for next in Movie::open(&path, room).into_iter().flatten() {
                if sender.send(next).is_err() {
                    break;
                }
            }
        });
        if let Err(error) = worker {
            tracing::error!(%error, "there is no thread for a movie");
        }
        Self {
            pictures,
            current: None,
            until: now,
        }
    }

    /// Goes on to what has to be seen now. Returns when to do so again.
    pub(crate) fn go_on(&mut self, now: Instant) -> Option<Instant> {
        if now < self.until {
            return Some(self.until);
        }
        match self.pictures.try_recv() {
            Ok((picture, time)) => {
                self.current = Some(Arc::new(picture));
                self.until = now + time;
                Some(self.until)
            }
            // It takes a little longer to open.
            Err(TryRecvError::Empty) => Some(now + Duration::from_millis(15)),
            Err(TryRecvError::Disconnected) => None,
        }
    }

    pub(crate) fn picture(&self) -> Option<&Arc<Picture>> {
        self.current.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_looked_at_goes_first() {
        let mut state = State::default();
        let now = Instant::now();
        for number in 0..5_u64 {
            let pixels = vec![0; ROOM / 4];
            let picture = Picture {
                width: 1,
                height: 1,
                pixels,
            };
            let entry = Entry {
                exhibit: Exhibit::Here {
                    picture: Arc::new(picture),
                    is_moving: false,
                },
                room: (1, 1),
                used: now + Duration::from_secs((number + 3) % 5),
            };
            state
                .entries
                .insert(PathBuf::from(number.to_string()), entry);
        }
        state.trim();
        let mut left: Vec<_> = state.entries.keys().collect();
        left.sort();
        assert_eq!(left, ["0", "1", "3", "4"].map(Path::new));
    }

    #[test]
    fn the_last_one_that_was_asked_for_comes_first() {
        let mut state = State::default();
        for (name, side) in [("a", 1), ("b", 2), ("a", 3)] {
            state.ask(Path::new(name), (side, side));
        }
        assert_eq!(state.waiting.len(), 2);
        assert_eq!(state.waiting.pop(), Some((PathBuf::from("a"), (3, 3))));
        assert!(is_enough((5, 5), (5, 4)) && !is_enough((5, 5), (6, 1)));
    }
}
