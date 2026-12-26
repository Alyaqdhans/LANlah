//! Pictures that move.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat, ImageReader};

use lanlah_shield::shielded;

use crate::open::{finish, is_possible, limits, resize};
use crate::{Picture, fit};

/// A picture that is shown for less time than this is meant to be shown as fast as was
/// possible long ago. That is how everybody treats them.
const SHORTEST: Duration = Duration::from_millis(20);
/// How long those are shown.
const USUAL: Duration = Duration::from_millis(100);

/// All pictures of a file, if there can be several.
fn frames(path: &Path) -> Option<Frames<'static>> {
    let open = || File::open(path).ok().map(BufReader::new);
    let format = ImageReader::new(open()?)
        .with_guessed_format()
        .ok()?
        .format()?;
    match format {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(open()?).ok()?;
            decoder.set_limits(limits()).ok()?;
            is_possible(decoder.dimensions()).then(|| decoder.into_frames())
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(open()?).ok()?;
            let is_fine = decoder.has_animation() && is_possible(decoder.dimensions());
            is_fine.then(|| decoder.into_frames())
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::with_limits(open()?, limits()).ok()?;
            let is_fine = decoder.is_apng().ok()? && is_possible(decoder.dimensions());
            is_fine.then(|| decoder.apng().ok().map(AnimationDecoder::into_frames))?
        }
        _ => None,
    }
}

/// Whether there is more than one picture in a file.
pub(crate) fn is_moving(path: &Path) -> bool {
    let count = || frames(path).is_some_and(|frames| frames.take(2).flatten().count() > 1);
    shielded(count).unwrap_or(false)
}

/// A picture that moves. It begins again when it is over.
pub struct Movie {
    path: PathBuf,
    room: (u32, u32),
    frames: Frames<'static>,
    /// Whether anything has been shown since it began.
    has_shown: bool,
}

impl std::fmt::Debug for Movie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Movie")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Movie {
    /// Opens one, no larger than `room`.
    #[must_use]
    pub fn open(path: &Path, room: (u32, u32)) -> Option<Self> {
        Some(Self {
            path: path.to_owned(),
            room,
            frames: shielded(|| frames(path)).flatten()?,
            has_shown: false,
        })
    }
}

impl Iterator for Movie {
    type Item = (Picture, Duration);

    /// The next picture, and how long it is shown. There is always one, unless the file is
    /// damaged.
    fn next(&mut self) -> Option<Self::Item> {
        shielded(|| self.go_on()).flatten()
    }
}

impl Movie {
    fn go_on(&mut self) -> Option<(Picture, Duration)> {
        let mut frame = self.frames.next();
        if frame.is_none() && self.has_shown {
            self.frames = frames(&self.path)?;
            frame = self.frames.next();
        }
        // Whatever is damaged at the end does not matter for the beginning.
        let frame = match frame? {
            Ok(frame) => frame,
            Err(_damaged) if self.has_shown => {
                self.frames = frames(&self.path)?;
                self.frames.next()?.ok()?
            }
            Err(_damaged) => return None,
        };
        self.has_shown = true;
        let time = Duration::from(frame.delay());
        let time = if time < SHORTEST { USUAL } else { time };
        let image = DynamicImage::ImageRgba8(frame.into_buffer());
        let size = fit((image.width(), image.height()), self.room);
        Some((finish(resize(image, size)), time))
    }
}

#[cfg(test)]
mod tests {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    use super::*;

    fn write(path: &Path, times: &[u32]) {
        let mut encoder = GifEncoder::new(File::create(path).unwrap());
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for (number, time) in times.iter().enumerate() {
            let colour = Rgba([number as u8 * 80, 0, 0, 255]);
            let picture = RgbaImage::from_pixel(60, 40, colour);
            let delay = Delay::from_numer_denom_ms(*time, 1);
            let frame = Frame::from_parts(picture, 0, 0, delay);
            encoder.encode_frame(frame).unwrap();
        }
    }

    #[test]
    fn it_begins_again_when_it_is_over() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cat.gif");
        write(&path, &[50, 0, 300]);
        assert!(is_moving(&path));
        let movie = Movie::open(&path, (30, 30)).unwrap();
        let shown: Vec<_> = movie.take(7).collect();
        let red: Vec<u8> = shown.iter().map(|(picture, _)| picture.pixels[0]).collect();
        assert_eq!(red, [0, 80, 160, 0, 80, 160, 0]);
        let times: Vec<_> = shown.iter().map(|(_, time)| time.as_millis()).collect();
        assert_eq!(times, [50, 100, 300, 50, 100, 300, 50]);
        assert_eq!((shown[0].0.width, shown[0].0.height), (30, 20));
    }

    #[test]
    fn a_single_picture_does_not_move() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("still.gif");
        write(&path, &[50]);
        assert!(!is_moving(&path));
        let path = folder.path().join("still.png");
        RgbaImage::new(3, 3).save(&path).unwrap();
        assert!(!is_moving(&path) && Movie::open(&path, (9, 9)).is_none());
    }

    #[test]
    fn a_damaged_end_does_not_stop_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("cat.gif");
        write(&path, &[50, 50, 50]);
        let content = std::fs::read(&path).unwrap();
        std::fs::write(&path, &content[..content.len() * 3 / 4]).unwrap();
        assert_eq!(Movie::open(&path, (30, 30)).unwrap().take(9).count(), 9);
        std::fs::write(&path, &content[..20]).unwrap();
        assert_eq!(
            Movie::open(&path, (30, 30)).into_iter().flatten().count(),
            0
        );
    }
}
