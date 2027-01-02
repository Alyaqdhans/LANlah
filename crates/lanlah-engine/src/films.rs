//! Films that the user watches, and what others see of a film before they do.
//!
//! Nobody gets a film just because somebody has sent it. It comes while it is watched, in the order
//! in which that needs it, and whoever wants to have it can still download it. What everybody gets
//! is its [trailer](Trailer), a small file with a large picture and many small ones, so that they
//! can look through the film before any of it has arrived.

use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{self, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use lanlah_audio::Tape;
use lanlah_files::{Progress, StockError};
use lanlah_films::{Ear, Film, FilmEvent, LocalFile, Source, Tile, cut, look};
use lanlah_pictures::Raw;
use lanlah_video::{Colours, Planes, decode_still, encode_still};
use lanlah_wire::file::Trailer;
use lanlah_wire::op::{Glimpse, MAX_TRAILER, Playbill};

pub use lanlah_films::{
    Booth, Canvas, Contents, Key, Kind as TrackKind, State as FilmState, Track, Wish,
};
pub use lanlah_films::{Trouble as FilmTrouble, project};

use crate::{Bell, FileTrouble, Size};

/// What the names of films end with. Whatever is called something else is a file.
pub const ENDINGS: [&str; 24] = [
    "3g2", "3gp", "asf", "avi", "divx", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpe", "mpeg",
    "mpg", "mts", "mxf", "ogm", "ogv", "qt", "ts", "vob", "webm", "wmv", "xvid",
];
/// Small pictures in a trailer, and the longest side of them and of the large one.
pub(crate) const TILES: usize = 100;
const TILE: u32 = 160;
const POSTER: u32 = 720;
/// How many small pictures are next to each other.
const COLUMNS: usize = 10;
/// After this time, nobody waits any longer for what a film looks like in more places.
pub(crate) const PATIENCE: Duration = Duration::from_secs(4);

/// Whether something is called like a film.
#[must_use]
pub fn is_film(name: &str) -> bool {
    let ending = Path::new(name).extension().and_then(OsStr::to_str);
    ending.is_some_and(|own| {
        ENDINGS
            .iter()
            .any(|ending| own.eq_ignore_ascii_case(ending))
    })
}

/// Plays the sound of a film.
struct Speakers(Tape);

impl Ear for Speakers {
    fn take(&self, samples: &[[f32; 2]]) {
        self.0.put(samples);
    }

    fn clear(&self) {
        self.0.clear();
    }

    fn run(&self, runs: bool) {
        self.0.run(runs);
    }

    fn heard(&self) -> (u64, Instant) {
        self.0.heard()
    }
}

/// A film that is open. Everything about it can be looked at and changed from any thread, without
/// asking the engine.
pub struct Screening {
    /// Only missing while it is being closed.
    film: Option<Film>,
    source: Arc<dyn Source>,
    speakers: Arc<Speakers>,
}

impl fmt::Debug for Screening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Screening").finish_non_exhaustive()
    }
}

impl Drop for Screening {
    fn drop(&mut self) {
        // Its process has to end first, and nobody has to wait for that.
        if let Some(film) = self.film.take() {
            thread::spawn(move || drop(film));
        }
    }
}

/// How a film is opened.
pub(crate) struct Opening {
    pub(crate) booth: Booth,
    pub(crate) wish: Wish,
    /// Where it begins, in microseconds.
    pub(crate) begin: i64,
    pub(crate) bell: Bell,
}

impl Screening {
    /// Opens a film. Takes a moment. `changed` is called whenever its [state](Self::state) is
    /// another one.
    pub(crate) fn open(
        source: Arc<dyn Source>,
        tape: Tape,
        opening: Opening,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let Opening {
            booth,
            wish,
            begin,
            bell,
        } = opening;
        let speakers = Arc::new(Speakers(tape));
        let ear: Arc<dyn Ear> = Arc::clone(&speakers) as _;
        let report = move |event| match event {
            FilmEvent::Painted => bell.ring(),
            _ => changed(),
        };
        let film = Film::open(Arc::clone(&source), Some(ear), &booth, wish, begin, report)?;
        Ok(Self {
            film: Some(film),
            source,
            speakers,
        })
    }

    /// How it is doing.
    #[must_use]
    pub fn state(&self) -> FilmState {
        self.film
            .as_ref()
            .map_or_else(FilmState::default, Film::state)
    }

    /// The picture that is seen at the moment.
    #[must_use]
    pub fn picture(&self) -> Option<Arc<Canvas>> {
        self.film.as_ref()?.picture()
    }

    /// Goes on, or stands still. After the end, it begins anew.
    pub fn play(&self, plays: bool) {
        match &self.film {
            Some(film) if plays => film.play(),
            Some(film) => film.pause(),
            None => {}
        }
    }

    /// Goes to another place, in microseconds, and on from there if it is playing.
    pub fn go(&self, time: i64) {
        if let Some(film) = &self.film {
            film.go(time);
        }
    }

    /// Shows what it looks like somewhere, as quickly as possible. It stands still until somebody
    /// [decides](Self::go) where to go on.
    pub fn seek(&self, time: i64) {
        if let Some(film) = &self.film {
            film.seek(time);
        }
    }

    /// Plays the sound of another track, or none.
    pub fn choose_sound(&self, track: Option<u32>) {
        if let Some(film) = &self.film {
            film.choose_sound(track);
        }
    }

    /// How loud it is. 1 leaves it as it is.
    pub fn set_volume(&self, volume: f32) {
        self.speakers.0.set_volume(volume);
    }

    /// Says how many pixels there are for it on the screen.
    pub fn fit(&self, size: Size) {
        if let Some(film) = &self.film {
            film.fit(size.width, size.height);
        }
    }

    /// The places where it can begin, as far as they are known.
    #[must_use]
    pub fn keys(&self) -> Arc<Vec<Key>> {
        self.film.as_ref().map_or_else(Arc::default, Film::keys)
    }

    /// Roughly how many bytes there are of it between two times in microseconds.
    #[must_use]
    pub fn bytes(&self, from: i64, to: i64) -> u64 {
        let size = self.source.size();
        let state = self.state();
        let length = state.contents.and_then(|contents| contents.duration);
        let length = length.unwrap_or(0).max(1);
        let keys = self.keys();
        let place = |time: i64| {
            let next = keys.partition_point(|key| key.time <= time);
            let before = next.checked_sub(1).map_or((0, 0), |key| {
                let key = keys[key];
                (key.time, key.offset)
            });
            let after = keys
                .get(next)
                .map_or((length, size), |key| (key.time, key.offset));
            let way = (time - before.0) as f64 / (after.0 - before.0).max(1) as f64;
            before.1 as f64 + after.1.saturating_sub(before.1) as f64 * way.clamp(0.0, 1.0)
        };
        (place(to) - place(from)).max(0.0) as u64
    }

    /// What of it can be seen without waiting, as shares of its length from 0 to 1.
    #[must_use]
    pub fn here(&self) -> Vec<Range<f32>> {
        let size = self.source.size().max(1);
        let state = self.state();
        let length = state.contents.and_then(|contents| contents.duration);
        let keys = self.keys();
        let share = |offset: u64| {
            let plain = offset as f64 / size as f64;
            let Some(length) = length.filter(|length| *length > 0) else {
                return plain as f32;
            };
            // Where the film can begin, it is known where in the file that is.
            let next = keys.partition_point(|key| key.offset <= offset);
            let time = |key: usize| keys[key].time as f64 / length as f64;
            let (before, after) = (
                next.checked_sub(1)
                    .map_or((0, 0.0), |key| (keys[key].offset, time(key))),
                keys.get(next)
                    .map_or((size, 1.0), |key| (key.offset, time(next))),
            );
            let way = (offset - before.0) as f64 / (after.0.saturating_sub(before.0)).max(1) as f64;
            (before.1 + (after.1 - before.1) * way).clamp(0.0, 1.0) as f32
        };
        let rows = self.source.here().into_iter();
        rows.map(|row| share(row.start)..share(row.end)).collect()
    }
}

/// How a film is opened to look at many places of it. A graphics card may be busy with a game, and is
/// not any faster with single pictures.
fn wish() -> Wish {
    Wish {
        threads: 4,
        has_help: false,
        piece: 1 << 20,
        ..Wish::default()
    }
}

/// What a film looks like, as its trailer says.
#[derive(Clone, Debug)]
pub struct FilmPreview {
    /// What it is about.
    pub poster: Option<Arc<Planes>>,
    /// Many small pictures, row by row.
    pub strip: Option<Arc<Planes>>,
    columns: u32,
    /// When each of them is seen, in milliseconds.
    times: Vec<u32>,
}

impl FilmPreview {
    /// Looks at so many places in a film on this computer, and not for longer than that.
    pub(crate) fn of(path: &Path, booth: &Booth, count: usize, patience: Duration) -> Option<Self> {
        let source: Arc<dyn Source> = Arc::new(LocalFile::open(path).ok()?);
        let outline = look(&source, booth, wish(), (count, TILE, TILE), patience).ok()?;
        let (strip, times) = arrange(&outline.tiles)?;
        Some(Self {
            poster: None,
            strip: Some(Arc::new(strip)),
            columns: COLUMNS.min(times.len()) as u32,
            times,
        })
    }

    /// Reads a trailer. Returns nothing if the file is none.
    #[must_use]
    pub fn read(path: &Path) -> Option<Self> {
        let trailer = Trailer::decode(&fs::read(path).ok()?)?;
        let decode = |data: &[u8]| {
            let picture = (!data.is_empty()).then(|| decode_still(data))?;
            picture.ok()
        };
        let strip = decode(&trailer.strip).filter(|_| !trailer.times.is_empty());
        Some(Self {
            poster: decode(&trailer.poster),
            strip,
            columns: trailer.columns.into(),
            times: trailer.times,
        })
    }

    /// Which small picture comes closest to a time in milliseconds. They are counted from the
    /// beginning.
    #[must_use]
    pub fn closest(&self, time: u32) -> Option<usize> {
        self.strip.as_ref()?;
        let next = self.times.partition_point(|known| *known <= time);
        let before = next.saturating_sub(1);
        let is_closer = |next: &u32| *next - time < time.saturating_sub(self.times[before]);
        Some(match self.times.get(next) {
            Some(known) if is_closer(known) => next,
            _ => before,
        })
    }

    /// When a small picture is seen, in milliseconds.
    #[must_use]
    pub fn time(&self, number: usize) -> Option<u32> {
        self.times.get(number).copied()
    }

    /// Cuts out a small picture.
    #[must_use]
    pub fn tile(&self, number: usize) -> Option<Arc<Planes>> {
        let strip = self.strip.as_ref().filter(|_| number < self.times.len())?;
        let (all, columns) = (strip.size(), self.columns as usize);
        let rows = self.times.len().div_ceil(columns);
        // Colours belong to squares of four pixels.
        let width = (all.width as usize / columns) & !1;
        let height = (all.height as usize / rows) & !1;
        let (left, top) = (number % columns * width, number / columns * height);
        if width == 0 || height == 0 || strip.colours() != Colours::Shared {
            return None;
        }
        let mut data = Vec::with_capacity(width * height * 3 / 2);
        let halves = [
            (strip.brightness(), top, height),
            (strip.colour(), top / 2, height / 2),
        ];
        for (from, top, count) in halves {
            let rows = from.chunks_exact(all.width as usize).skip(top).take(count);
            for row in rows {
                data.extend_from_slice(&row[left..left + width]);
            }
        }
        let size = Size::new(width as u32, height as u32);
        Planes::of(size, Colours::Shared, data).map(Arc::new)
    }
}

/// Puts small pictures of the same size next to each other.
fn arrange(tiles: &[Tile]) -> Option<(Planes, Vec<u32>)> {
    let size = tiles.first()?.canvas.size();
    let tiles: Vec<&Tile> = tiles
        .iter()
        .filter(|tile| tile.canvas.size() == size)
        .collect();
    let (width, height) = (size.0 as usize, size.1 as usize);
    let columns = COLUMNS.min(tiles.len());
    let rows = tiles.len().div_ceil(columns);
    let stride = columns * width;
    let pixels = stride * rows * height;
    let mut data = vec![16; pixels];
    data.resize(pixels + pixels / 2, 128);
    let (light, colour) = data.split_at_mut(pixels);
    for (place, tile) in tiles.iter().enumerate() {
        let (left, top) = (place % columns * width, place / columns * height);
        let copy = |from: &[u8], to: &mut [u8], top: usize| {
            for (row, from) in from.chunks_exact(width).enumerate() {
                to[(top + row) * stride + left..][..width].copy_from_slice(from);
            }
        };
        copy(tile.canvas.light(), light, top);
        copy(tile.canvas.colour(), colour, top / 2);
    }
    let size = Size::new(stride as u32, (rows * height) as u32);
    let times = tiles.iter().map(|tile| (tile.time / 1000).max(0) as u32);
    Some((Planes::of(size, Colours::Shared, data)?, times.collect()))
}

/// A part of a film that goes its own way.
#[derive(Debug)]
pub(crate) struct Piece {
    /// Where the film is.
    pub(crate) path: PathBuf,
    /// From when to when the part goes, in microseconds.
    pub(crate) times: (i64, i64),
    /// Roughly how many bytes that is.
    pub(crate) size: u64,
}

/// Writes a part of a film into a file of its own. Returns whether that is an MP4 file. Otherwise,
/// it is a Matroska file.
pub(crate) fn cut_out(
    piece: &Piece,
    to: &Path,
    booth: &Booth,
    progress: &Progress,
) -> Result<bool, FileTrouble> {
    let source = LocalFile::open(&piece.path).map_err(StockError::from)?;
    let source: Arc<dyn Source> = Arc::new(source);
    fs::create_dir_all(to.parent().unwrap_or(Path::new(""))).map_err(StockError::from)?;
    let mut file = fs::File::create(to).map_err(StockError::from)?;
    let mut failure = None;
    let result = cut(&source, booth, piece.times, |offset, bytes| {
        if progress.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // After this, all of it is read once more.
        let done = progress.done().max(offset + bytes.len() as u64);
        progress.set(done, 2 * piece.size.max(done));
        let written = file.seek(SeekFrom::Start(offset));
        written
            .and_then(|_| file.write_all(bytes))
            .map_err(|error| {
                let kind = error.kind();
                failure = Some(error);
                kind.into()
            })
    });
    let (is_mp4, size) = result.map_err(|trouble| {
        if let Some(error) = failure {
            return StockError::from(error).into();
        }
        tracing::warn!(%trouble, "nobody can cut this film");
        FileTrouble::Uncut
    })?;
    file.set_len(size).map_err(StockError::from)?;
    progress.set(size, size);
    Ok(is_mp4)
}

/// Finds out what others should know about a film before they have it, and what its trailer is.
/// Returns nothing if nobody here can show it, because then, nobody else should expect one.
pub(crate) fn describe(path: &Path, booth: &Booth) -> Option<(Playbill, Option<Vec<u8>>)> {
    let begin = Instant::now();
    let source: Arc<dyn Source> = Arc::new(LocalFile::open(path).ok()?);
    let outline = look(&source, booth, wish(), (TILES, TILE, POSTER), PATIENCE);
    let outline = match outline {
        Ok(outline) => outline,
        Err(trouble) => {
            tracing::info!(%trouble, "a film is sent as a file");
            return None;
        }
    };
    let (width, height) = outline.contents.shown()?;
    let length = outline.contents.duration.unwrap_or(0).max(0) as u64 / 1000;
    let poster = outline.poster.map(|tile| tile.canvas);
    let blur = poster.as_ref().and_then(|canvas| {
        let (width, height) = canvas.size();
        let pixels = canvas.to_rgba();
        lanlah_pictures::blur(&Raw {
            width,
            height,
            pixels,
        })
    });
    let encode = |picture: &Planes| encode_still(picture).unwrap_or_default();
    let poster = poster.and_then(|canvas| {
        let (width, height) = canvas.size();
        Planes::of(
            Size::new(width, height),
            Colours::Shared,
            canvas.into_data(),
        )
    });
    let (strip, times) = arrange(&outline.tiles)
        .map_or_else(Default::default, |(strip, times)| (encode(&strip), times));
    let trailer = Trailer {
        poster: poster.as_ref().map_or_else(Vec::new, encode),
        strip,
        columns: COLUMNS.min(times.len()).max(1) as u16,
        times,
    };
    let trailer = Some(trailer.encode()).filter(|data| data.len() <= MAX_TRAILER as usize);
    let size = trailer.as_ref().map_or(0, Vec::len);
    tracing::info!(length, width, height, size, took = ?begin.elapsed(), "looked at a film");
    let film = Playbill {
        length,
        width,
        height,
        preview: blur.map_or_else(Vec::new, |blur| Glimpse { blur }.encode()),
        // Whoever keeps it knows its hash.
        trailer: None,
    };
    film.is_possible().then_some((film, trailer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn films_are_known_by_their_names() {
        assert!(is_film("holiday.mp4") && is_film("Old one.AVI") && is_film("a.b.MKV"));
        assert!(!is_film("mp4") && !is_film("notes.txt") && !is_film("song.mp3") && !is_film(""));
        assert!(ENDINGS.is_sorted());
    }

    #[test]
    fn small_pictures_are_found_again() {
        let tile = |number: u8| {
            let data = [vec![number; 160 * 90], vec![128; 80 * 90]].concat();
            let canvas = Canvas::of(160, 90, data).unwrap();
            Tile {
                time: i64::from(number) * 2_000_000,
                canvas,
            }
        };
        let tiles: Vec<Tile> = (1..24).map(tile).collect();
        let (strip, times) = arrange(&tiles).unwrap();
        assert_eq!(strip.size(), Size::new(1600, 270));
        let preview = FilmPreview {
            poster: None,
            strip: Some(Arc::new(strip)),
            columns: 10,
            times,
        };
        let number = |time| {
            let tile = preview.tile(preview.closest(time).unwrap()).unwrap();
            assert_eq!(tile.size(), Size::new(160, 90));
            let brightness = tile.brightness();
            assert!(brightness.iter().all(|value| *value == brightness[0]));
            brightness[0]
        };
        assert_eq!([0, 2_000, 2_900, 3_100].map(number), [1, 1, 1, 2]);
        assert_eq!(
            [22_000, 23_100, 45_900, 9_999_999].map(number),
            [11, 12, 23, 23]
        );
        assert_eq!(preview.time(0), Some(2_000));
        assert!(preview.tile(23).is_none());
    }
}
