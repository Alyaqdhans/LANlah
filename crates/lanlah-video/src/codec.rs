//! What encoders and decoders have in common.
//!
//! There are two kinds. The graphics adapter encodes games and films without taking
//! time from anything else. The processor encodes programs and documents, because
//! it can look much closer, see [`crate::av1`].

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Once, OnceLock};
use std::thread;
use std::time::Duration;

use bytes::Bytes;

use crate::av1;
use crate::fidelity::EncodedBy;
use crate::format::{Format, Formats};
use crate::making::Maker;
use crate::picture::{Pixels, Planes, Size};

/// Why a picture cannot be captured, encoded or decoded.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum VideoError {
    /// The system does not allow it.
    #[error("the system does not allow it")]
    Forbidden,
    /// What was shown does not exist any more.
    #[error("it does not exist any more")]
    Gone,
    /// This computer cannot do it.
    #[error("this computer cannot do it: {0}")]
    Unsupported(String),
    /// It worked until something happened.
    #[error("it broke: {0}")]
    Broken(String),
}

/// What pictures show. No encoder is good at both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Content {
    /// Programs and documents: little changes, and every letter counts.
    #[default]
    Still,
    /// Games and films: everything moves.
    Lively,
}

/// The finest step between two values that the encoders of graphics adapters may use, from 0 to
/// 51. What is finer costs a lot in calm scenes, and nobody sees it.
pub(crate) const FINEST: u32 = 20;

/// How an encoder should work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Recipe {
    pub(crate) size: Size,
    /// The size that pictures get as soon as there is enough room for them.
    pub(crate) full: Size,
    /// Pictures per second.
    pub(crate) rate: u32,
    /// Bits per second, and how many there may ever be.
    pub(crate) bits: u32,
    pub(crate) most: u32,
    pub(crate) content: Content,
    pub(crate) by: EncodedBy,
    /// Whether every second picture should be one on which no other builds. Then whoever has less
    /// room than others can do without those, but everybody needs a few more bits.
    pub(crate) has_spares: bool,
    /// So much later may a picture arrive without anybody noticing.
    pub(crate) patience: Duration,
}

/// What a picture builds on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Base {
    /// Nothing, so anybody can begin with it.
    #[default]
    Nothing,
    /// The last one that was not spare.
    Last,
    /// An older one that was kept, and that was taken at this time.
    Kept(u64),
}

/// How many pictures an encoder keeps at most, for those who have missed something.
pub(crate) const KEPT: usize = av1::KEPT;

/// An encoded picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Encoded {
    pub(crate) format: Format,
    pub(crate) data: Bytes,
    /// What it builds on.
    pub(crate) base: Base,
    /// Whether no other builds on it.
    pub(crate) is_spare: bool,
    /// When everything was taken that the encoder keeps from now on.
    pub(crate) kept: [Option<u64>; KEPT],
    /// The time that was given with the picture.
    pub(crate) time: u64,
    /// The size that others see.
    pub(crate) size: Size,
}

/// Where encoded pictures go. They can come a little later than they were given,
/// and from another thread.
pub(crate) type Outlet = Arc<dyn Fn(Encoded) + Send + Sync>;

/// A picture wherever it is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Image<'a> {
    /// In memory.
    Memory(Pixels<'a>),
    /// On a graphics adapter.
    #[cfg(windows)]
    Texture(&'a crate::windows::Texture),
    /// Wherever macOS keeps it.
    #[cfg(target_os = "macos")]
    Surface(&'a crate::macos::Surface),
}

/// Encodes pictures. When it is dropped, it hands over everything it still has.
pub(crate) trait Encode {
    /// Takes a picture that should build on something. Shrinks it if necessary. Returns
    /// whether there was time for it. If it cannot build on that, it builds on nothing.
    fn encode(&mut self, image: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError>;

    /// Goes on with another recipe, apart from the bits. Returns whether that is possible
    /// without beginning anew.
    fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError>;

    /// Changes how many bits per second there are, and how many pictures per second
    /// really share them.
    fn set_budget(&mut self, bits: u32, rate: f32) -> Result<(), VideoError>;

    /// Gets ready for pictures like this one, which is taken at that time. That can take a while,
    /// so it happens elsewhere. Returns whether it is done. Whoever does not ask waits for it with
    /// the first picture.
    fn is_ready(&mut self, _image: Image<'_>, _time: u64) -> Result<bool, VideoError> {
        Ok(true)
    }

    /// How long it takes until it is used to another budget.
    fn settles(&self) -> Duration {
        Duration::ZERO
    }

    /// How many bits every pixel of what is shown needs on average, or movement falls apart. Not
    /// every encoder knows that.
    fn demand(&self) -> Option<f64> {
        None
    }

    /// Whether nobody got the last picture, because it was far too large for the line. Then it
    /// wants the same one again, or a newer one.
    fn is_owing(&self) -> bool {
        false
    }

    /// Who does it. For some, that is only known after the first picture.
    fn maker(&self) -> Option<Maker>;
}

/// Decodes pictures.
pub(crate) trait Decode {
    /// Takes the next encoded picture. Returns the part that is `shown`, unless
    /// nobody will look at it.
    fn decode(
        &mut self,
        data: &[u8],
        shown: Option<Size>,
    ) -> Result<Option<Arc<Planes>>, VideoError>;

    /// Who does it.
    fn maker(&self) -> Maker;
}

/// Formats that should have worked and did not.
static DISTRUSTED: AtomicU8 = AtomicU8::new(0);

/// A format does not work, whatever the system says. The one that LANlah brings
/// along is never given up.
pub(crate) fn distrust(format: Format) {
    if format != Format::Av1 {
        tracing::warn!(name = format.name(), "it cannot be decoded after all");
        let marked = Formats::default().with(format);
        DISTRUSTED.fetch_or(marked.bits(), Ordering::Relaxed);
    }
}

/// The formats that this computer can show without effort.
#[must_use]
pub fn known_formats() -> Formats {
    static KNOWN: OnceLock<Formats> = OnceLock::new();
    let known = *KNOWN.get_or_init(|| {
        let system = |format: &Format| system_decoder(*format).is_ok();
        let formats: Formats = [Format::Hevc, Format::H264]
            .into_iter()
            .filter(system)
            .collect();
        formats.with(Format::Av1)
    });
    known.without(DISTRUSTED.load(Ordering::Relaxed))
}

/// Finds out in the background which formats there are. That can take a moment, for which nobody
/// should have to wait.
pub fn explore_formats() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let thread = thread::Builder::new().name("formats".to_owned());
        // Otherwise, whoever watches first waits for it.
        drop(thread.spawn(known_formats));
    });
}

/// Makes a decoder for a format.
pub(crate) fn decoder(format: Format) -> Result<Box<dyn Decode>, VideoError> {
    match format {
        Format::Av1 => Ok(Box::new(av1::Decoder::new()?)),
        _ => system_decoder(format),
    }
}

/// Whether LANlah knows how to encode with a graphics adapter on this system.
pub(crate) const HAS_ADAPTERS: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

/// Whether the graphics adapter should do this instead of the processor.
pub(crate) const fn needs_help(recipe: Recipe, formats: Formats) -> bool {
    let is_wanted = match recipe.by {
        EncodedBy::Automatic => matches!(recipe.content, Content::Lively),
        EncodedBy::Processor => false,
        EncodedBy::Adapter => true,
    };
    is_wanted || !formats.has(Format::Av1)
}

/// Makes the best encoder for something that everybody who watches can show.
/// `has_help` says whether the graphics adapter can be of use.
pub(crate) fn encoder(
    recipe: Recipe,
    formats: Formats,
    has_help: bool,
    outlet: Outlet,
) -> Result<Box<dyn Encode>, VideoError> {
    if has_help && needs_help(recipe, formats) {
        return system_encoder(recipe, formats, outlet);
    }
    if formats.has(Format::Av1) {
        return Ok(Box::new(av1::Encoder::new(recipe, outlet)?));
    }
    Err(VideoError::Unsupported("nobody could watch".to_owned()))
}

#[cfg(target_os = "macos")]
use crate::macos as system;
#[cfg(target_os = "linux")]
use crate::vulkan as system;
#[cfg(windows)]
use crate::windows as system;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn system_decoder(format: Format) -> Result<Box<dyn Decode>, VideoError> {
    Ok(Box::new(system::Decoder::new(format)?))
}

#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "other systems have no encoder")]
fn system_encoder(
    recipe: Recipe,
    formats: Formats,
    outlet: Outlet,
) -> Result<Box<dyn Encode>, VideoError> {
    Ok(system::encoder(recipe, formats, outlet))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[expect(clippy::unnecessary_wraps, reason = "other systems have no encoder")]
fn system_encoder(
    recipe: Recipe,
    formats: Formats,
    outlet: Outlet,
) -> Result<Box<dyn Encode>, VideoError> {
    let encoder = system::Encoder::new(recipe, formats, outlet);
    Ok(Box::new(encoder))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn system_decoder(format: Format) -> Result<Box<dyn Decode>, VideoError> {
    Err(VideoError::Unsupported(format!("no {}", format.name())))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn system_encoder(
    _recipe: Recipe,
    _formats: Formats,
    _outlet: Outlet,
) -> Result<Box<dyn Encode>, VideoError> {
    Err(VideoError::Unsupported(
        "no help from the system".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::*;
    use crate::convert::{Converter, Tables};
    use crate::scenery::{Scene, Scenery};

    type Shelf = Arc<Mutex<Vec<Encoded>>>;

    /// Every way to encode that works on this computer: what it is good for, the
    /// format, and whether the graphics adapter does it.
    fn ways() -> Vec<(Content, Format, bool)> {
        let own = [Content::Still, Content::Lively].map(|content| (content, Format::Av1, false));
        let helped = Format::ALL.map(|format| (Content::Lively, format, true));
        let works = |way: &(Content, Format, bool)| {
            let (outlet, _) = outlet();
            let encoder = start(*way, Size::new(640, 360), 1_000_000, outlet);
            let mut scenery = Scenery::new(0, false);
            let result = encoder.and_then(|mut encoder| {
                let picture = scenery.paint(0, 0.0);
                encoder.encode(image(picture), 0, Base::Nothing)
            });
            println!("{way:?}: {result:?}");
            result.is_ok()
        };
        own.into_iter()
            .chain(helped.into_iter().filter(works))
            .collect()
    }

    fn start(
        (content, format, has_help): (Content, Format, bool),
        size: Size,
        bits: u32,
        outlet: Outlet,
    ) -> Result<Box<dyn Encode>, VideoError> {
        let recipe = Recipe {
            size,
            full: size,
            rate: 30,
            bits,
            most: 6_000_000,
            content,
            by: EncodedBy::default(),
            has_spares: false,
            patience: Duration::ZERO,
        };
        encoder(recipe, Formats::default().with(format), has_help, outlet)
    }

    fn outlet() -> (Outlet, Shelf) {
        let shelf = Shelf::default();
        let outlet = Arc::clone(&shelf);
        let outlet = Arc::new(move |encoded| outlet.lock().unwrap().push(encoded));
        (outlet, shelf)
    }

    /// Waits for an encoded picture.
    fn next(shelf: &Shelf) -> Encoded {
        let start = Instant::now();
        loop {
            let mut shelf = shelf.lock().unwrap();
            if !shelf.is_empty() {
                return shelf.remove(0);
            }
            drop(shelf);
            assert!(start.elapsed() < Duration::from_secs(5), "nothing came out");
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Gives a picture to an encoder. If that is busy at the moment, it does not take it.
    fn give(encoder: &mut dyn Encode, picture: Image<'_>, time: u64, wish: Base) {
        let start = Instant::now();
        while !encoder.encode(picture, time, wish).unwrap() {
            assert!(start.elapsed() < Duration::from_secs(5), "it is not wanted");
        }
    }

    /// The same, and waits until it comes out.
    fn make(
        encoder: &mut dyn Encode,
        picture: Image<'_>,
        time: u64,
        wish: Base,
        shelf: &Shelf,
    ) -> Encoded {
        give(encoder, picture, time, wish);
        next(shelf)
    }

    fn image(data: &[u8]) -> Image<'_> {
        Image::Memory(Pixels {
            size: Scenery::size(),
            stride: Scenery::size().width as usize * 4,
            data,
        })
    }

    #[test]
    fn pictures_come_out_as_they_went_in() {
        let size = Size::new(640, 360);
        for way in ways() {
            let (outlet, shelf) = outlet();
            let mut encoder = start(way, size, 1_500_000, outlet).unwrap();
            let mut decoder = decoder(way.1).unwrap();
            let mut scenery = Scenery::new(0, true);
            let mut spent = Duration::ZERO;
            for number in 0..30 {
                let picture = scenery.paint(number, number as f32 / 30.0);
                let wish = if number == 20 {
                    Base::Nothing
                } else {
                    Base::Last
                };
                let time = u64::from(number) * 33_333;
                let begin = Instant::now();
                let result = make(&mut *encoder, image(picture), time, wish, &shelf);
                spent += begin.elapsed();
                assert_eq!(result.format, way.1);
                let is_start = result.base == Base::Nothing;
                assert_eq!(is_start, number % 20 == 0, "{way:?}, {number}");
                assert_eq!(result.time, time, "{way:?}");
                // Nothing may be held back.
                let shown = decoder.decode(&result.data, Some(size)).unwrap();
                let shown = shown.unwrap_or_else(|| panic!("{way:?}, {number}"));
                assert_eq!(shown.size(), size, "{way:?}");
                assert_eq!(Scenery::read(&shown), Some(number), "{way:?}");
            }
            println!("{way:?}: {:?} for every picture", spent / 30);
        }
    }

    /// How far apart the colours of two pictures are in a column, on average.
    fn distance(shown: &Planes, wished: &Tables, column: usize) -> f32 {
        let size = shown.colours().count(shown.size());
        let width = size.width as usize;
        let differences = (0..size.height as usize).flat_map(|row| {
            let place = row * width + column;
            let [blue, red] = [0, 1].map(|value| shown.colour()[2 * place + value]);
            [
                blue.abs_diff(wished.blue[place]),
                red.abs_diff(wished.red[place]),
            ]
        });
        differences.map(f32::from).sum::<f32>() / (2 * size.height) as f32
    }

    #[test]
    fn edges_stay_clean() {
        // Graphics adapters work with blocks of 16 pixels, and most sizes do not
        // consist of whole ones. What is beyond must not shine through, even when
        // there are few bits.
        let mut problems = Vec::new();
        for way in ways() {
            for size in [Size::new(1100, 618), Size::new(1270, 712)] {
                let (outlet, shelf) = outlet();
                let mut encoder = start(way, size, 300_000, outlet).unwrap();
                let mut decoder = decoder(way.1).unwrap();
                let mut scenery = Scenery::new(0, false);
                let mut found = (0.0, 0.0);
                for number in 0..25 {
                    let picture = scenery.paint(number, number as f32 / 10.0);
                    let time = u64::from(number) * 33_333;
                    let data = make(&mut *encoder, image(picture), time, Base::Last, &shelf).data;
                    let shown = decoder.decode(&data, Some(size)).unwrap().unwrap();
                    assert_eq!(shown.size(), size);
                    if number == 24 {
                        let mut tables = Tables::new(size, shown.colours());
                        let mut converter = Converter::default();
                        converter.take(image(picture), &mut tables).unwrap();
                        let last = shown.colours().count(size).width as usize - 1;
                        found = (
                            distance(&shown, &tables, last),
                            distance(&shown, &tables, last / 2),
                        );
                    }
                }
                let (edge, inside) = found;
                println!("{way:?} {size:?}: {edge:.1} at the edge, {inside:.1} inside");
                // On a Mac, the system fills what is beyond, and not very well.
                let limit = if cfg!(target_os = "macos") { 3.0 } else { 1.0 };
                if edge > 2.0 * inside + limit {
                    problems.push((way, size));
                }
            }
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Decibels between what a picture shows and what it should.
    fn quality(shown: &Planes, wished: &Tables) -> f64 {
        let pixels = shown.brightness().iter().zip(&wished.brightness);
        let sum: f64 = pixels
            .map(|(shown, wished)| f64::from(shown.abs_diff(*wished)).powi(2))
            .sum();
        let average = sum / shown.brightness().len() as f64;
        10.0 * (255.0_f64.powi(2) / average.max(1e-9)).log10()
    }

    #[test]
    fn nothing_is_spent_on_what_nobody_sees() {
        const BITS: u32 = 6_000_000;
        let size = Size::new(960, 540);
        for way in ways() {
            let (outlet, shelf) = outlet();
            let mut encoder = start(way, size, BITS, outlet).unwrap();
            let mut decoder = decoder(way.1).unwrap();
            let mut scenery = Scenery::new(0, false);
            let (mut bytes, mut worst) = (0, f64::MAX);
            for number in 0..60 {
                let picture = scenery.paint(number, number as f32 / 30.0);
                let time = u64::from(number) * 33_333;
                let data = make(&mut *encoder, image(picture), time, Base::Last, &shelf).data;
                let shown = decoder.decode(&data, Some(size)).unwrap().unwrap();
                if number >= 30 {
                    let mut tables = Tables::new(size, shown.colours());
                    let mut converter = Converter::default();
                    converter.take(image(picture), &mut tables).unwrap();
                    worst = quality(&shown, &tables).min(worst);
                    bytes += data.len();
                }
            }
            let bits = 8 * bytes;
            println!("{way:?}: {bits} bits per second, {worst:.1} dB");
            // From about 45 on, nobody can tell the difference.
            assert!(worst > 42.0, "{way:?}: {worst:.1} dB");
            // Some adapters do what they want.
            let is_own = !way.2;
            assert!(!is_own || bits < BITS as usize / 4, "{way:?}: {bits}");
        }
    }

    #[test]
    fn anybody_can_do_without_spare_pictures() {
        let size = Size::new(960, 540);
        for (content, format, has_help) in ways() {
            let (outlet, shelf) = outlet();
            let recipe = Recipe {
                size,
                full: size,
                rate: 60,
                bits: 3_000_000,
                most: 3_000_000,
                content,
                by: EncodedBy::default(),
                has_spares: true,
                patience: Duration::ZERO,
            };
            let formats = Formats::default().with(format);
            let mut encoder = encoder(recipe, formats, has_help, outlet).unwrap();
            let [mut all, mut some] = [(); 2].map(|()| decoder(format).unwrap());
            let mut scenery = Scenery::of(Scene {
                has_storm: true,
                ..Scene::default()
            });
            let mut bytes = [0; 2];
            for number in 0..90 {
                let picture = scenery.paint(number, number as f32 / 60.0);
                let time = u64::from(number) * 16_667;
                let result = make(&mut *encoder, image(picture), time, Base::Last, &shelf);
                bytes[usize::from(result.is_spare)] += result.data.len();
                let shown = all.decode(&result.data, Some(size)).unwrap();
                if !result.is_spare {
                    let without = some.decode(&result.data, Some(size)).unwrap();
                    assert!(shown.is_some() && shown == without, "{format:?}, {number}");
                }
                assert!(has_help || result.is_spare == (number % 2 == 1), "{number}");
            }
            let share = 100 * bytes[1] / (bytes[0] + bytes[1]);
            println!("{content:?} {format:?}, by an adapter: {has_help}, {share} % are spare");
        }
    }

    #[test]
    fn a_show_goes_on_in_another_size() {
        let full = Size::new(1280, 720);
        let recipe = |width: u32, rate| Recipe {
            size: full.within(Size::new(width, 9999)),
            full,
            rate,
            bits: 2_000_000,
            most: 2_000_000,
            content: Content::Lively,
            by: EncodedBy::Processor,
            has_spares: false,
            patience: Duration::ZERO,
        };
        let (outlet, shelf) = outlet();
        let mut encoder = encoder(recipe(1280, 30), known_formats(), false, outlet).unwrap();
        let mut decoder = decoder(Format::Av1).unwrap();
        let mut scenery = Scenery::new(0, true);
        let mut number = 0_u32;
        for (width, rate) in [
            (1280, 30),
            (960, 30),
            (640, 15),
            (320, 60),
            (480, 60),
            (1280, 30),
        ] {
            let recipe = recipe(width, rate);
            assert!(encoder.adapt(recipe).unwrap(), "{width}");
            let (mut largest, mut worst) = (0, f64::MAX);
            for count in 0..110 {
                let picture = scenery.paint(number, number as f32 / 30.0);
                let time = u64::from(number) * 33_333;
                let result = make(&mut *encoder, image(picture), time, Base::Last, &shelf);
                assert_eq!(result.base == Base::Nothing, number == 0, "{number}");
                assert_eq!(result.size, recipe.size);
                let shown = decoder.decode(&result.data, Some(result.size));
                let shown = shown.unwrap().unwrap();
                assert_eq!(shown.size(), recipe.size);
                assert_eq!(Scenery::read(&shown), Some(number), "{width}");
                let mut tables = Tables::new(recipe.size, shown.colours());
                let mut converter = Converter::default();
                converter.take(image(picture), &mut tables).unwrap();
                worst = quality(&shown, &tables).min(worst);
                if count < 5 {
                    largest = result.data.len().max(largest);
                }
                number += 1;
            }
            println!("{width}: {largest} bytes at most, {worst:.1} dB at least");
            assert!(worst > 40.0, "{width}: {worst:.1} dB");
        }
        // Nobody has room for more than there was in the beginning.
        let larger = Recipe {
            size: Size::new(1920, 1080),
            ..recipe(1280, 30)
        };
        assert!(!encoder.adapt(larger).unwrap());
    }

    /// A page of letters in a language that nobody knows.
    fn page(seed: u32) -> Vec<u8> {
        let size = Scenery::size();
        let (width, height) = (size.width as usize, size.height as usize);
        let mut pixels = vec![250; size.pixels() as usize * 4];
        let mut dice = seed;
        let mut roll = || {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            dice >> 16
        };
        // Every letter has 5 x 7 dots with grey edges, and there are spaces between words.
        for top in (40..height - 60).step_by(36) {
            for left in (60..width - 80).step_by(18) {
                let is_space = roll() % 6 == 0;
                for dot in 0..35 {
                    if roll() % 5 >= 2 || is_space {
                        continue;
                    }
                    for pixel in 0..9 {
                        let row = top + dot / 5 * 3 + pixel / 3;
                        let place = row * width + left + dot % 5 * 3 + pixel % 3;
                        let shade = if pixel == 4 { 20 } else { 20 + roll() % 160 };
                        pixels[4 * place..][..4].fill(shade as u8);
                    }
                }
            }
        }
        pixels
    }

    #[test]
    fn a_new_page_can_be_read_at_once() {
        let size = Size::new(1280, 720);
        let way = (Content::Still, Format::Av1, false);
        let (outlet, shelf) = outlet();
        let mut encoder = start(way, size, 1_500_000, outlet).unwrap();
        let mut decoder = decoder(Format::Av1).unwrap();
        for number in 0..4 {
            let page = page(number);
            for touch in 0..5 {
                let time = u64::from(1000 * number + 120 * touch) * 1000;
                let data = make(&mut *encoder, image(&page), time, Base::Last, &shelf).data;
                let shown = decoder.decode(&data, Some(size)).unwrap().unwrap();
                let mut tables = Tables::new(size, shown.colours());
                let mut converter = Converter::default();
                converter.take(image(&page), &mut tables).unwrap();
                let quality = quality(&shown, &tables);
                println!("{number}, {touch}: {} bytes, {quality:.1} dB", data.len());
                // Only the very first picture has to be there at once.
                assert!(quality > 33.0 || number + touch == 0, "{quality:.1} dB");
            }
        }
    }

    #[test]
    fn nobody_begins_anew_without_being_asked() {
        let size = Size::new(960, 540);
        for way in ways() {
            let (outlet, shelf) = outlet();
            // On a line that nobody knows yet, there are few bits at first.
            let mut encoder = start(way, size, 400_000, outlet).unwrap();
            let mut scenery = Scenery::of(Scene {
                has_storm: true,
                ..Scene::default()
            });
            let mut starts = Vec::new();
            for number in 0..100 {
                let picture = scenery.paint(number, number as f32 / 30.0);
                let time = u64::from(number) * 33_333;
                if number % 10 == 9 {
                    let megabits = [1, 2, 3, 2, 5, 1, 4, 6, 6, 1][number as usize / 10];
                    encoder.set_budget(megabits * 1_000_000, 30.0).unwrap();
                }
                let wish = if number == 0 {
                    Base::Nothing
                } else {
                    Base::Last
                };
                let result = make(&mut *encoder, image(picture), time, wish, &shelf);
                assert_eq!(result.time, time, "{way:?}");
                if result.base == Base::Nothing {
                    starts.push((number, result.data.len()));
                }
            }
            println!("{way:?}: {starts:?}");
            // The Macs that test this have no hardware for it.
            let is_deaf = cfg!(target_os = "macos") && way.2;
            assert!(starts.len() == 1 || is_deaf, "{way:?}: {starts:?}");
        }
    }

    #[test]
    fn everybody_can_join_later() {
        for way in ways() {
            let (outlet, shelf) = outlet();
            let size = Size::new(640, 360);
            let mut encoder = start(way, size, 1_500_000, outlet).unwrap();
            let mut scenery = Scenery::new(0, true);
            for number in 0..20 {
                let picture = scenery.paint(number, 0.0);
                let time = u64::from(number) * 33_333;
                // Where the encoder would have made a spare one, and where not.
                let is_wanted = [6, 13].contains(&number);
                let wish = if is_wanted { Base::Nothing } else { Base::Last };
                let result = make(&mut *encoder, image(picture), time, wish, &shelf);
                if is_wanted {
                    assert_eq!(result.base, Base::Nothing, "{way:?}, {number}");
                    let mut decoder = decoder(way.1).unwrap();
                    let shown = decoder.decode(&result.data, Some(size)).unwrap().unwrap();
                    assert_eq!(Scenery::read(&shown), Some(number), "{way:?}");
                }
            }
        }
    }

    #[test]
    fn fewer_bits_make_smaller_pictures() {
        // Something that is hard to encode, and that jumps around.
        let mut noise = 1_u32;
        let pixels: Vec<u8> = (0..Scenery::size().pixels() * 8)
            .map(|place| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (noise >> 25) as u8 + (place / 64 % 128) as u8
            })
            .collect();
        let mut problems = Vec::new();
        for way in ways() {
            let (outlet, shelf) = outlet();
            let mut encoder = start(way, Size::new(1280, 720), 4_000_000, outlet).unwrap();
            let mut count = 0;
            let mut run = |encoder: &mut dyn Encode| {
                for number in 0..30 {
                    let row = number * 37 % 64;
                    let shift = row * Scenery::size().width as usize * 4;
                    let time = count * 33_333;
                    give(encoder, image(&pixels[shift..]), time, Base::Last);
                    count += 1;
                }
                thread::sleep(Duration::from_millis(100));
                let pictures = std::mem::take(&mut *shelf.lock().unwrap());
                pictures.iter().map(|p| p.data.len()).sum::<usize>()
            };
            // The first picture is larger than all others.
            run(&mut *encoder);
            let many = run(&mut *encoder);
            encoder.set_budget(1_000_000, 30.0).unwrap();
            run(&mut *encoder);
            let few = run(&mut *encoder);
            // In one second.
            println!("{way:?}: {many} bytes, then {few}");
            // The Macs that test this have no hardware for it, and what they use instead
            // does not listen. The studio takes care of that.
            let is_deaf = cfg!(target_os = "macos") && way.1 == Format::H264;
            let follows = is_deaf || (25_000..260_000).contains(&few);
            if !(250_000..700_000).contains(&many) || !follows {
                problems.push(way);
            }
        }
        assert!(problems.is_empty(), "{problems:?}");
    }
}
