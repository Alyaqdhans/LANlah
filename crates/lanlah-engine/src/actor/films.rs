//! Films that the user watches.
//!
//! One that is here is read from the disk. Any other comes from whoever has it while it is watched,
//! as a file of which only some parts are wanted: see [`Demand`]. It stays for a while, so that
//! nothing has to come twice.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lanlah_files::clean_name;
use lanlah_films::{LocalFile, Source};
use lanlah_store::{Attached, Holding, StoreError, Whereabouts};
use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::{BlobHash, PeerId};
use lanlah_wire::op::Timestamp;
use tokio::task::spawn_blocking;
use tokio::time::Instant;

use super::Actor;
use super::files::bytes;
use super::inside::{bookmark, has_parts};
use crate::depot::{Demand, Report, Way, text_of};
use crate::event::FilmNews;
use crate::films::{Booth, FilmPreview, Opening, PATIENCE, Screening, TILES, Wish};
use crate::{Bell, Event, FileTrouble, Notice};

/// How long something stays that the user has only watched, at least if there is room for it.
const KEEP: Duration = Duration::from_hours(24);
/// How often somebody is looked for who has a film that is being watched.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// A film that the user watches.
struct Showing {
    /// Which one of which message, unless it is a file that was not sent yet.
    of: Option<AttachmentId>,
    /// Its content, if it still has to come from somebody.
    arriving: Option<BlobHash>,
    screening: Option<Arc<Screening>>,
    /// When somebody is looked for the next time.
    ask: Instant,
}

/// Where the user watches films, one after the other.
pub(crate) struct Cinema {
    booth: Booth,
    bell: Bell,
    /// Counts up with every film, because one that takes long to open may come too late.
    number: u64,
    showing: Option<Showing>,
    /// Where the user wants to have what is still arriving, if they have said so.
    targets: HashMap<BlobHash, PathBuf>,
}

impl Cinema {
    pub(crate) fn new(booth: Booth, bell: Bell) -> Self {
        Self {
            booth,
            bell,
            number: 0,
            showing: None,
            targets: HashMap::new(),
        }
    }

    /// When there is something to do, if something still has to come from somebody.
    pub(super) fn wake(&self) -> Option<Instant> {
        let showing = self.showing.as_ref()?;
        showing.arriving.map(|_| showing.ask)
    }

    /// Whether this is being watched while it arrives.
    pub(super) fn shows(&self, hash: BlobHash) -> bool {
        let showing = self.showing.as_ref();
        showing.is_some_and(|showing| showing.arriving == Some(hash))
    }
}

/// Bytes of something that are here already.
fn size_here(holding: &Holding) -> u64 {
    bookmark(holding).map_or(holding.size, |known| known.size(holding.size))
}

impl Actor {
    /// The user wants to watch something that was sent, from a time on in microseconds.
    pub(super) fn watch(&mut self, of: AttachmentId, begin: i64) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let hash = attached.file.hash;
        self.stop_watching()?;
        let holding = self.store.holding(hash)?;
        let is_fine = self.depot.trouble(hash).is_none();
        let here = holding
            .as_ref()
            .filter(|holding| holding.is_complete() && is_fine);
        if let Some(holding) = here {
            let now = self.clock.now();
            self.store.mark_used(hash, now)?;
            self.open_film(Some(of), None, FilmPlace::Here(holding.path.clone()), begin);
            return Ok(());
        }
        let demand = Arc::new(Demand::new(attached.file.size));
        match holding {
            Some(holding) => {
                self.store.mark_used(hash, self.clock.now())?;
                if has_parts(&holding) {
                    self.depot.supply(holding, &demand);
                }
            }
            None if self.prepare_to_watch(&attached)? => {}
            None => return Ok(()),
        }
        self.depot.watch(hash, Arc::clone(&demand));
        self.look_around(&[of], None)?;
        self.open_film(Some(of), Some(hash), FilmPlace::Arriving(demand), begin);
        Ok(())
    }

    /// The user wants to watch a file that is on this computer, and to see all of it at once.
    pub(super) fn watch_file(&mut self, path: PathBuf, begin: i64) -> Result<(), StoreError> {
        self.stop_watching()?;
        let text = path.to_string_lossy().into_owned();
        self.open_film(None, None, FilmPlace::Here(text), begin);
        let (booth, events) = (self.cinema.booth.clone(), self.events.clone());
        spawn_blocking(move || {
            // A few places are found at once, and many take a while.
            for (count, patience) in [(12, Duration::from_millis(800)), (TILES, PATIENCE)] {
                if let Some(preview) = FilmPreview::of(&path, &booth, count, patience) {
                    let news = FilmNews::Seen(path.clone(), Arc::new(preview));
                    drop(events.send(Event::Film(news)));
                }
            }
        });
        Ok(())
    }

    /// Makes a place for what comes of a film. Returns whether that was possible.
    fn prepare_to_watch(&mut self, attached: &Attached) -> Result<bool, StoreError> {
        let file = &attached.file;
        let Ok(path) = text_of(&self.depot.rack().place(&file.name)) else {
            return Ok(false);
        };
        self.store.hold(&Holding {
            hash: file.hash,
            is_folder: false,
            size: file.size,
            place: Whereabouts::Watched,
            path,
            bookmark: Some(Vec::new()),
            picked: None,
            // Nobody goes on with it unless it is being watched.
            is_paused: true,
            used: self.clock.now(),
        })?;
        Ok(true)
    }

    fn open_film(
        &mut self,
        of: Option<AttachmentId>,
        arriving: Option<BlobHash>,
        place: FilmPlace,
        begin: i64,
    ) {
        self.cinema.number += 1;
        let number = self.cinema.number;
        self.cinema.showing = Some(Showing {
            of,
            arriving,
            screening: None,
            ask: Instant::now() + ASK_AGAIN,
        });
        let tape = self.voices.audio().tape();
        let opening = Opening {
            booth: self.cinema.booth.clone(),
            wish: Wish {
                // As large as the parts that others hand over.
                piece: 256 * 1024,
                has_help: self.settings.graphics.films,
                ..Wish::default()
            },
            begin,
            bell: self.cinema.bell.clone(),
        };
        let (events, reports) = (self.events.clone(), self.depot.reports());
        spawn_blocking(move || {
            let changed = move || drop(events.send(Event::Film(FilmNews::Changed)));
            let source: std::io::Result<Arc<dyn Source>> = match place {
                FilmPlace::Here(path) => {
                    LocalFile::open(Path::new(&path)).map(|file| Arc::new(file) as _)
                }
                FilmPlace::Arriving(demand) => Ok(demand),
            };
            let screening = source.and_then(|from| Screening::open(from, tape, opening, changed));
            let screening = screening.map_err(|error| lanlah_files::StockError::from(error).into());
            drop(reports.send(Report::Opening(number, screening.map(Arc::new))));
        });
    }

    /// A film is open, or cannot be opened.
    pub(super) fn hear_opening(
        &mut self,
        number: u64,
        screening: Result<Arc<Screening>, FileTrouble>,
    ) -> Result<(), StoreError> {
        let is_latest = self.cinema.number == number;
        let Some(showing) = self.cinema.showing.as_mut().filter(|_| is_latest) else {
            // The user wants to see something else by now.
            return Ok(());
        };
        let of = showing.of;
        match screening {
            Ok(screening) => {
                showing.screening = Some(Arc::clone(&screening));
                self.emit(Event::Film(FilmNews::Opened(of, screening)));
                Ok(())
            }
            Err(trouble) => {
                self.emit(Event::Film(FilmNews::Failed(of, trouble)));
                self.stop_watching()
            }
        }
    }

    /// The user does not watch anything any more.
    pub(super) fn stop_watching(&mut self) -> Result<(), StoreError> {
        let Some(showing) = self.cinema.showing.take() else {
            return Ok(());
        };
        drop(showing.screening);
        if let Some(hash) = showing.arriving {
            self.depot.stop_watching(hash);
            self.tidy_films()?;
            self.show_content(hash)?;
        }
        Ok(())
    }

    /// Something is gone that the user may just be watching.
    pub(super) fn miss_film(&mut self, hash: BlobHash) -> Result<(), StoreError> {
        let of = self.cinema.showing.as_ref().and_then(|showing| showing.of);
        let attached = of.map(|of| self.store.attached(of)).transpose()?.flatten();
        let is_it = attached.is_some_and(|attached| attached.file.hash == hash);
        if !is_it && !self.cinema.shows(hash) {
            return Ok(());
        }
        self.emit(Event::Film(FilmNews::Failed(of, FileTrouble::Gone)));
        // Nothing of it is left that would have to be tidied up.
        self.cinema.showing = None;
        self.depot.stop_watching(hash);
        Ok(())
    }

    /// Asks again who has what is being watched, if that takes too long.
    pub(super) fn tick_films(&mut self, now: Instant) -> Result<(), StoreError> {
        let showing = self.cinema.showing.as_mut();
        let Some(showing) = showing.filter(|showing| showing.ask <= now) else {
            return Ok(());
        };
        showing.ask = now + ASK_AGAIN;
        let (of, arriving) = (showing.of, showing.arriving);
        if let (Some(of), Some(hash)) = (of, arriving)
            && self.depot.sources(hash) == 0
        {
            self.look_around(&[of], None)?;
        }
        Ok(())
    }

    /// Somebody has connected, and may have what is being watched.
    pub(super) fn ask_about_film(&self, peer: PeerId) -> Result<(), StoreError> {
        let showing = self.cinema.showing.as_ref();
        let showing = showing.filter(|showing| showing.arriving.is_some());
        match showing.and_then(|showing| showing.of) {
            Some(of) => self.look_around(&[of], Some(peer)),
            None => Ok(()),
        }
    }

    /// How a film comes in that is being watched.
    pub(super) fn watched(&self, hash: BlobHash, size: u64) -> Option<Way> {
        let nothing = || Way {
            total: size,
            sources: self.depot.sources(hash),
            ..Way::default()
        };
        let is_shown = self.cinema.shows(hash);
        is_shown.then(|| self.depot.way(hash).unwrap_or_else(nothing))
    }

    /// Everything of a film has come while it was watched. If it is a small one, it is as if it had
    /// been fetched.
    pub(super) fn keep_watched(&mut self, holding: &mut Holding) -> Result<(), StoreError> {
        if let Some(showing) = &mut self.cinema.showing {
            showing.arriving.take_if(|hash| *hash == holding.hash);
        }
        if holding.place != Whereabouts::Watched {
            return Ok(());
        }
        for of in self.store.attachments_of(holding.hash)? {
            if let Some(attached) = self.store.attached(of)?
                && !attached.file.is_once
                && attached.file.size < self.large_in(attached.conversation)?
            {
                holding.place = Whereabouts::Kept;
                break;
            }
        }
        Ok(())
    }

    /// The user wants to have all of something that they have only watched until now.
    pub(super) fn fetch_watched(
        &mut self,
        of: AttachmentId,
        attached: &Attached,
        mut holding: Holding,
        to: Option<PathBuf>,
        anyway: bool,
    ) -> Result<(), StoreError> {
        let (hash, size) = (holding.hash, attached.file.size);
        let is_large = attached.file.is_once || size >= self.large_in(attached.conversation)?;
        if is_large && !anyway {
            let taken = self.store.size_of(Whereabouts::Saved)?;
            let most = bytes(self.settings.files.large_room);
            if taken.saturating_add(size) > most {
                self.emit(Event::TooMuch { of, taken, most });
                return Ok(());
            }
        }
        // It stays where it is until all of it is there. Only then, it goes to where it belongs.
        holding.place = if is_large || to.is_some() {
            Whereabouts::Saved
        } else {
            Whereabouts::Kept
        };
        holding.is_paused = false;
        holding.used = self.clock.now();
        self.store.hold(&holding)?;
        if let Some(to) = to {
            self.cinema.targets.insert(hash, to);
        }
        if holding.is_complete() {
            self.move_out(&holding)?;
            return self.show_content(hash);
        }
        self.depot.wish(&holding);
        self.depot.change_place(hash, holding.place);
        self.seek(Some(hash), None)?;
        self.show_content(hash)
    }

    /// Removes what was watched too long ago, and what there is no room for.
    pub(super) fn tidy_films(&mut self) -> Result<(), StoreError> {
        let most = bytes(self.settings.files.film_room);
        let now = self.clock.now();
        let latest = now.shifted(-(KEEP.as_millis() as i64));
        let mut taken = 0_u64;
        for holding in self.store.watched()? {
            let size = size_here(&holding);
            taken = taken.saturating_add(size);
            let is_old = holding.used < latest;
            if (is_old || taken > most) && !self.cinema.shows(holding.hash) {
                taken -= size;
                let hash = holding.hash;
                self.give_up(holding)?;
                self.show_content(hash)?;
            }
        }
        Ok(())
    }

    /// Bytes that are left of films which were only watched.
    pub(super) fn size_of_films(&self) -> Result<u64, StoreError> {
        Ok(self.store.watched()?.iter().map(size_here).sum())
    }

    /// Something that the user wants to have may still be where it was only watched.
    pub(super) fn move_out(&mut self, holding: &Holding) -> Result<(), StoreError> {
        let (hash, path) = (holding.hash, PathBuf::from(&holding.path));
        let is_due = holding.place == Whereabouts::Saved && holding.is_complete();
        if !is_due || !self.depot.rack().has(&path) {
            return Ok(());
        }
        let to = if let Some(to) = self.cinema.targets.remove(&hash) {
            to
        } else {
            let first = self.store.attachments_of(hash)?.first().copied();
            let attached = first.and_then(|of| self.store.attached(of).transpose());
            let name = attached.transpose()?.map(|attached| attached.file.name);
            self.downloads().join(clean_name(&name.unwrap_or_default()))
        };
        self.depot.move_out(hash, path, to);
        Ok(())
    }

    /// It has been moved, or could not be.
    pub(super) fn hear_moved(
        &mut self,
        hash: BlobHash,
        path: Result<PathBuf, FileTrouble>,
    ) -> Result<(), StoreError> {
        let Some(mut holding) = self.store.holding(hash)? else {
            return Ok(());
        };
        match path {
            Ok(path) => {
                holding.path = text_of(&path).unwrap_or(holding.path);
                holding.used = Timestamp::now();
                self.store.hold(&holding)?;
                self.depot.close(hash);
            }
            Err(trouble) => {
                tracing::warn!(?trouble, "a film could not be moved");
                let notice = Notice::FileNotSaved(self.downloads(), trouble);
                self.emit(Event::Notice(notice));
            }
        }
        self.show_content(hash)
    }
}

/// Where a film is.
enum FilmPlace {
    /// On the disk.
    Here(String),
    /// With somebody else.
    Arriving(Arc<Demand>),
}
