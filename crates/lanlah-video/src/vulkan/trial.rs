//! A few pictures that are known, to find out whether an adapter really does what it says.
//!
//! Drivers are of very different quality. If one of them showed something else than it should,
//! only the user would notice. So everybody has to pass this once, and otherwise the processor
//! does the work, as if there was no adapter.

use std::sync::{Arc, Mutex, PoisonError};

use super::gpu::Gpu;
use crate::codec::{Decode, Image, VideoError};
use crate::convert::{Converter, Tables};
use crate::format::Format;
use crate::picture::{Colours, Pixels, Planes, Size};

const SIZE: Size = Size::new(256, 160);
/// What our own encoder has made of the known pictures. Before each of them stands how long it is.
/// The second and the third one build on the first one, and the last one on the third.
pub(super) const HEVC: &[u8] = include_bytes!("trial-hevc.bin");
pub(super) const H264: &[u8] = include_bytes!("trial-h264.bin");
/// How far values may be from what they should be, on average. Those of another picture are a
/// lot farther away.
const LIMIT: f64 = 3.0;

/// Adapters that were tried out, with formats and results.
static KNOWN: Mutex<Vec<(Arc<str>, Format, bool)>> = Mutex::new(Vec::new());

/// Lets an adapter show what it can do, unless it has done so before.
pub(super) fn pass(
    gpu: &Gpu,
    format: Format,
    make: impl FnOnce() -> Result<Box<dyn Decode>, VideoError>,
) -> Result<(), VideoError> {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let found = known
        .iter()
        .find(|(name, of, _)| *name == gpu.name && *of == format);
    let is_good = found.map_or_else(
        || {
            let result = make().and_then(|mut decoder| run(&mut *decoder, format));
            if let Err(error) = &result {
                let (adapter, name) = (&gpu.name, format.name());
                tracing::warn!(%adapter, name, %error, "it does not decode as it should");
            }
            result.is_ok()
        },
        |(.., is_good)| *is_good,
    );
    if found.is_none() {
        known.push((Arc::clone(&gpu.name), format, is_good));
    }
    let bad = || VideoError::Unsupported(format!("{} has failed before", gpu.name));
    is_good.then_some(()).ok_or_else(bad)
}

/// Decodes all known pictures, and fails if one of them is not what it should be.
fn run(decoder: &mut dyn Decode, format: Format) -> Result<(), VideoError> {
    let stream = if format == Format::Hevc { HEVC } else { H264 };
    for (number, data) in shots(stream).enumerate() {
        let shown = decoder.decode(data, Some(SIZE))?;
        let shown = shown.ok_or_else(|| VideoError::Broken("there is no picture".to_owned()))?;
        let distance = distance(&shown, number)?;
        if distance > LIMIT {
            let reason = format!("picture {number} is {distance:.1} away from what it should be");
            return Err(VideoError::Broken(reason));
        }
    }
    Ok(())
}

/// The encoded pictures.
pub(super) fn shots(mut stream: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let (length, rest) = stream.split_first_chunk::<2>()?;
        let (shot, rest) = rest.split_at_checked(u16::from_be_bytes(*length).into())?;
        stream = rest;
        Some(shot)
    })
}

/// The pictures themselves, with blue first: a plate wanders over something colourful.
fn paint(number: usize) -> Vec<u8> {
    let Size { width, height } = SIZE;
    let (left, top) = (24 + 40 * number as u32, 16 + 16 * number as u32);
    let pixel = move |x: u32, y: u32| {
        let is_plate = (left..left + 80).contains(&x) && (top..top + 64).contains(&y);
        let colour = [x, 255 - y, x.midpoint(y)].map(|value| value as u8);
        let [blue, green, red] = if is_plate {
            colour.map(|value| 255 - value)
        } else {
            colour
        };
        [blue, green, red, 255]
    };
    (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| pixel(x, y)))
        .collect()
}

/// How far a picture is from what it should be, on average.
fn distance(shown: &Planes, number: usize) -> Result<f64, VideoError> {
    let mut wanted = Tables::new(SIZE, Colours::Shared);
    let picture = Image::Memory(Pixels {
        size: SIZE,
        stride: 4 * SIZE.width as usize,
        data: &paint(number),
    });
    Converter::default().take(picture, &mut wanted)?;
    let colours = wanted.blue.iter().zip(&wanted.red);
    let wanted = wanted
        .brightness
        .iter()
        .chain(colours.flat_map(|(blue, red)| [blue, red]));
    let is = shown.brightness().iter().chain(shown.colour());
    let (mut sum, mut count) = (0.0, 0.0);
    for (is, should) in is.zip(wanted) {
        sum += f64::from(is.abs_diff(*should));
        count += 1.0;
    }
    Ok(sum / count)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::encoder::Encoder;
    use super::*;
    use crate::codec::{self, Base, Content, Encode, Recipe};
    use crate::fidelity::EncodedBy;
    use crate::format::Formats;

    /// Lets a decoder of the system do something, if there is one. That of Windows has threads of
    /// its own, so a picture can come out one too late while the computer is busy. That says nothing
    /// about the picture, so there are a few attempts.
    fn attempt<T>(
        format: Format,
        run: impl Fn(&mut dyn Decode) -> Result<T, VideoError>,
    ) -> Option<T> {
        let mut problem = None;
        for _ in 0..5 {
            let mut decoder = codec::decoder(format).ok()?;
            match run(&mut *decoder) {
                Ok(result) => return Some(result),
                Err(error) => problem = Some(error),
            }
        }
        panic!("{}: {problem:?}", format.name());
    }

    #[test]
    fn the_known_pictures_are_what_they_should_be() {
        for (format, stream) in [(Format::Hevc, HEVC), (Format::H264, H264)] {
            assert_eq!(shots(stream).count(), 4);
            // Some computers have no decoder.
            if attempt(format, |decoder| run(decoder, format)).is_none() {
                continue;
            }
            // The others are far enough away to be told apart.
            let shown = attempt(format, |decoder| {
                let first = shots(stream).next().unwrap();
                let shown = decoder.decode(first, Some(SIZE))?;
                shown.ok_or_else(|| VideoError::Broken("it is late".to_owned()))
            });
            let shown = shown.unwrap();
            let [own, others @ ..] = [0, 1, 2, 3].map(|number| distance(&shown, number).unwrap());
            println!(
                "{}: {own:.1}, and to the others {others:.1?}",
                format.name()
            );
            assert!(own < LIMIT / 2.0 && others.iter().all(|other| *other > 3.0 * LIMIT));
        }
    }

    /// Makes the known pictures anew.
    #[test]
    #[ignore = "it writes files"]
    fn make() {
        for (format, name) in [(Format::Hevc, "hevc"), (Format::H264, "h264")] {
            let shelf = Arc::new(Mutex::new(Vec::new()));
            let outlet = Arc::clone(&shelf);
            let recipe = Recipe {
                size: SIZE,
                full: SIZE,
                rate: 30,
                bits: 400_000,
                most: 1_000_000,
                content: Content::Lively,
                by: EncodedBy::Adapter,
                has_spares: false,
                patience: Duration::ZERO,
            };
            let mut encoder = Encoder::new(
                recipe,
                Formats::default().with(format),
                Arc::new(move |shot: codec::Encoded| outlet.lock().unwrap().push(shot.data)),
            );
            for number in 0..4 {
                let data = paint(number);
                let picture = Image::Memory(Pixels {
                    size: SIZE,
                    stride: 4 * SIZE.width as usize,
                    data: &data,
                });
                let wish = if number == 0 {
                    Base::Nothing
                } else {
                    Base::Last
                };
                encoder
                    .encode(picture, 33_333 * number as u64, wish)
                    .unwrap();
            }
            let mut stream = Vec::new();
            for shot in shelf.lock().unwrap().iter() {
                println!("{name}: {} bytes", shot.len());
                stream.extend((shot.len() as u16).to_be_bytes());
                stream.extend(shot);
            }
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/vulkan");
            std::fs::write(format!("{path}/trial-{name}.bin"), stream).unwrap();
        }
    }
}
