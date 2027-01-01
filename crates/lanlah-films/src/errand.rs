//! What can be found out about a film, or taken out of it, without watching it.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::booth::{Booth, Projection};
use crate::canvas::Canvas;
use crate::contents::{Contents, Key, Kind};
use crate::native::Wish;
use crate::script::{self, News, Order};
use crate::{Source, Trouble};

/// A film that is not longer than this is looked at from one end to the other, because there may be
/// only one place in it where it can begin.
const SHORT: i64 = 30_000_000;
/// A picture whose brightness changes less than this all over is not worth being shown to anybody.
/// Many films begin with one like that.
const PLAIN: f32 = 12.0;
/// Bytes that are copied at once.
const PIECE: u32 = 1 << 20;
/// Two places that are closer than this, in microseconds, look the same.
const CLOSE: i64 = 400_000;

/// What a film looks like at some time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tile {
    /// When that is, in microseconds.
    pub time: i64,
    /// What it looks like.
    pub canvas: Canvas,
}

/// What others should know about a film before they have it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    /// What is in it.
    pub contents: Contents,
    /// Where it can begin, as far as that is known.
    pub keys: Vec<Key>,
    /// What it looks like, from the beginning to the end.
    pub tiles: Vec<Tile>,
    /// A larger picture that says what it is about.
    pub poster: Option<Tile>,
}

/// Talks to a projector about one film until something is done.
pub(crate) struct Errand<'a> {
    projection: Projection,
    source: &'a dyn Source,
    pub(crate) until: Option<Instant>,
    /// What can be played of the film.
    pub(crate) playing: Vec<Kind>,
}

impl<'a> Errand<'a> {
    pub(crate) fn begin(
        source: &'a Arc<dyn Source>,
        booth: &Booth,
        wish: Wish,
    ) -> io::Result<Self> {
        let size = source.size();
        let mut errand = Self {
            projection: booth.start(true)?,
            source: &**source,
            until: None,
            playing: Vec::new(),
        };
        errand.order(&Order::Open { size, wish }, &[])?;
        Ok(errand)
    }

    pub(crate) fn order(&mut self, order: &Order, load: &[u8]) -> io::Result<()> {
        script::send(&mut self.projection.orders, order, load)
    }

    /// The next thing that it says, apart from the bytes it wants. Nothing if it takes too long.
    pub(crate) fn next(&mut self) -> Result<Option<(News, Vec<u8>)>, Trouble> {
        loop {
            if self.until.is_some_and(|until| Instant::now() > until) {
                return Ok(None);
            }
            let heard = script::receive::<News>(&mut self.projection.news)?;
            match heard.ok_or(Trouble::Crashed)? {
                (
                    News::Wants {
                        number,
                        offset,
                        length,
                    },
                    _,
                ) => {
                    let mut bytes = vec![0; length as usize];
                    match self.source.read(offset, &mut bytes, &|| true) {
                        Ok(count) => self.order(&Order::Bytes { number }, &bytes[..count])?,
                        Err(_) => self.order(&Order::NoBytes { number }, &[])?,
                    }
                }
                (News::Failed(trouble), _) => return Err(trouble),
                other => return Ok(Some(other)),
            }
        }
    }

    /// Waits until it is known what is in the film.
    pub(crate) fn open(&mut self) -> Result<Contents, Trouble> {
        loop {
            match self.next()? {
                Some((
                    News::Opened {
                        contents,
                        unknown,
                        pictures,
                        sound,
                        ..
                    },
                    _,
                )) => {
                    let pictures = pictures.map(|_| Kind::Pictures);
                    self.playing = pictures
                        .into_iter()
                        .chain(sound.map(|_| Kind::Sound))
                        .collect();
                    let is_blank = contents.usual(Kind::Pictures).is_none();
                    return match unknown {
                        Some(codec) => Err(Trouble::Codec(codec)),
                        None if is_blank => Err(Trouble::Unknown),
                        None => Ok(contents),
                    };
                }
                Some(_) => {}
                None => return Err(Trouble::Damaged),
            }
        }
    }

    /// Collects pictures until all of them are there, or there is no time left.
    fn collect(&mut self, keys: &mut Vec<Key>) -> Result<Vec<Tile>, Trouble> {
        let mut tiles = Vec::new();
        while let Some((news, load)) = self.next()? {
            match news {
                News::Picture {
                    time,
                    width,
                    height,
                    ..
                } => {
                    let canvas = Canvas::of(width, height, load);
                    tiles.extend(canvas.map(|canvas| Tile { time, canvas }));
                }
                News::Keys(all) => *keys = all,
                News::Done => break,
                _ => {}
            }
        }
        tiles.sort_by_key(|tile| tile.time);
        tiles.dedup_by_key(|tile| tile.time);
        Ok(tiles)
    }
}

/// So many times in a film of this length, in the order in which they are of the most use: whoever
/// has to stop early has seen something from everywhere.
fn places(duration: i64, count: usize) -> Vec<i64> {
    let count = count.max(1);
    let bits = count.next_power_of_two().trailing_zeros();
    let turned = (0..1_usize << bits).map(|number| {
        if bits == 0 {
            0
        } else {
            number.reverse_bits() >> (usize::BITS - bits)
        }
    });
    let place = |number: usize| (duration / count as i64) * number as i64;
    turned.filter(|number| *number < count).map(place).collect()
}

/// How much the brightness of a picture changes: the usual distance from the average.
fn contrast(canvas: &Canvas) -> f32 {
    let light = canvas.light();
    let count = light.len().max(1) as f32;
    let average = light.iter().map(|value| f32::from(*value)).sum::<f32>() / count;
    let distance = light
        .iter()
        .map(|value| (f32::from(*value) - average).powi(2));
    (distance.sum::<f32>() / count).sqrt()
}

/// The time at which a film shows what it is about: after roughly a tenth of it, or the first time
/// after that when there is something to see.
fn telling(tiles: &[Tile], duration: i64) -> Option<i64> {
    let begin = tiles
        .iter()
        .position(|tile| tile.time >= duration / 12)
        .unwrap_or(0);
    let (before, after) = tiles.split_at_checked(begin)?;
    let mut in_turn = after.iter().chain(before);
    let good = in_turn.find(|tile| contrast(&tile.canvas) >= PLAIN);
    let best = || {
        let all = tiles.iter();
        all.max_by(|one, other| contrast(&one.canvas).total_cmp(&contrast(&other.canvas)))
    };
    good.or_else(best).map(|tile| tile.time)
}

/// Finds out what others should know about a film: what is in it, what it looks like at up to
/// `count` places with sides of at most `small` pixels, and one picture with sides of at most
/// `large` pixels. After `patience`, whatever is known by then has to do.
///
/// # Errors
///
/// Fails when nobody here can show it.
pub fn look(
    source: &Arc<dyn Source>,
    booth: &Booth,
    wish: Wish,
    (count, small, large): (usize, u32, u32),
    patience: Duration,
) -> Result<Outline, Trouble> {
    let mut errand = Errand::begin(source, booth, wish)?;
    errand.until = Some(Instant::now() + patience);
    let contents = errand.open()?;
    let duration = contents.duration.unwrap_or(0);
    let mut times = places(duration, count.min((duration / CLOSE) as usize));
    let fit = |side| Order::Fit {
        width: side,
        height: side,
    };
    errand.order(&fit(small), &[])?;
    let is_short = duration <= SHORT;
    let order = if is_short {
        times.sort_unstable();
        Order::Stroll { times }
    } else {
        Order::Visit { times }
    };
    errand.order(&order, &[])?;
    let mut keys = Vec::new();
    let tiles = errand.collect(&mut keys)?;
    // This one always has the time it needs, because without it there is nothing to see.
    errand.until = Some(Instant::now() + patience);
    let poster = match telling(&tiles, duration) {
        Some(time) => {
            errand.order(&fit(large), &[])?;
            let times = vec![time];
            let order = if is_short {
                Order::Stroll { times }
            } else {
                Order::Visit { times }
            };
            errand.order(&order, &[])?;
            errand.collect(&mut Vec::new())?.pop()
        }
        None => None,
    };
    Ok(Outline {
        contents,
        keys,
        tiles,
        poster,
    })
}

/// Takes the part between two times out of a film, as a file of its own, without encoding anything
/// again. It begins with the key at or before the first time, so whoever wants to know exactly what
/// is in it gives one of [these](Outline::keys). `sink` gets bytes and where they belong in the
/// file. Returns whether that is an MP4 file, or a Matroska file if it has to be one, and how many
/// bytes it has. Whatever `sink` has got behind that belongs to an attempt that came to nothing.
///
/// # Errors
///
/// Fails when nobody here can read the film, or if `sink` does.
pub fn cut(
    source: &Arc<dyn Source>,
    booth: &Booth,
    (from, to): (i64, i64),
    mut sink: impl FnMut(u64, &[u8]) -> io::Result<()>,
) -> Result<(bool, u64), Trouble> {
    let wish = Wish {
        has_help: false,
        piece: PIECE,
        threads: 1,
        ..Wish::default()
    };
    // Films that fit into an MP4 file can be watched nearly everywhere.
    let mut trouble = Trouble::Unknown;
    for is_mkv in [false, true] {
        let mut errand = Errand::begin(source, booth, wish)?;
        errand.open().or_else(|trouble| match trouble {
            // Nobody has to be able to decode what is only copied.
            Trouble::Codec(_) => Ok(Contents::default()),
            other => Err(other),
        })?;
        errand.order(&Order::Cut { from, to, is_mkv }, &[])?;
        let mut size = 0;
        loop {
            match errand.next() {
                Ok(Some((News::Part { offset }, load))) => {
                    sink(offset, &load).map_err(|_disk| Trouble::Gone)?;
                    size = size.max(offset + load.len() as u64);
                }
                Ok(Some((News::Done, _))) => return Ok((!is_mkv, size)),
                Ok(_) => {}
                Err(why) => {
                    trouble = why;
                    break;
                }
            }
        }
        if trouble != Trouble::Unknown {
            break;
        }
    }
    Err(trouble)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_stops_early_has_seen_something_from_everywhere() {
        assert_eq!(places(800, 8), [0, 400, 200, 600, 100, 500, 300, 700]);
        assert_eq!(places(500, 5), [0, 400, 200, 100, 300]);
        assert_eq!(places(0, 1), [0]);
        let many = places(7_200_000_000, 120);
        assert_eq!(many.len(), 120);
        let mut sorted = many.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 120);
    }

    #[test]
    fn a_black_beginning_says_nothing() {
        let plain = Canvas::new(32, 18);
        let mut busy = Canvas::new(32, 18);
        for (place, value) in busy.split_mut().0.iter_mut().enumerate() {
            *value = if place % 3 == 0 { 200 } else { 30 };
        }
        let tile = |time, canvas: &Canvas| Tile {
            time,
            canvas: canvas.clone(),
        };
        let tiles = [
            tile(0, &busy),
            tile(10, &plain),
            tile(20, &busy),
            tile(30, &busy),
        ];
        assert_eq!(telling(&tiles, 100), Some(20));
        assert_eq!(telling(&tiles[..2], 100), Some(0));
        assert_eq!(telling(&tiles[1..2], 100), Some(10));
        assert_eq!(telling(&[], 100), None);
    }
}
