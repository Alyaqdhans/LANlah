//! What can be shown of a picture before it is there.
//!
//! A [ThumbHash](https://evanw.github.io/thumbhash/) has room in every message: about 25
//! bytes say where a picture is bright or dark and which colours are there.

use std::path::Path;

use lanlah_shield::shielded;

use crate::open::{read, shrink};
use crate::{Picture, Raw, fit};

/// The largest picture that a hash can be made of.
const ROOM: (u32, u32) = (100, 100);
/// The longest hash there can be.
const LONGEST: usize = 25;

/// What others should know about a picture before they have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// Pixels from left to right, as it is shown.
    pub width: u32,
    /// Pixels from top to bottom.
    pub height: u32,
    /// What it roughly looks like, for [`blurred`].
    pub blur: Vec<u8>,
}

/// Looks at a file. Returns nothing if it is no picture that LANlah can show.
#[must_use]
pub fn look(path: &Path) -> Option<Look> {
    let whole = read(path).ok()?;
    let own = (whole.image.width(), whole.image.height());
    let mut image = shrink(whole, fit(own, ROOM));
    let (mut width, mut height) = image.dimensions();
    // It may have been turned.
    let is_turned = (width > height) != (own.0 > own.1) && own.0 != own.1;
    let (full_width, full_height) = if is_turned { (own.1, own.0) } else { own };
    if width.max(height) > ROOM.0 {
        let size = fit((width, height), ROOM);
        image = image::imageops::thumbnail(&image, size.0, size.1);
        (width, height) = size;
    }
    let blur = thumbhash::rgba_to_thumb_hash(width as usize, height as usize, &image);
    Some(Look {
        width: full_width,
        height: full_height,
        blur,
    })
}

/// What a picture roughly looks like that is in memory already, for [`blurred`]. Returns nothing if
/// there are not as many pixels as there should be.
#[must_use]
pub fn blur(raw: &Raw) -> Option<Vec<u8>> {
    let image = image::RgbaImage::from_raw(raw.width, raw.height, raw.pixels.clone())?;
    let (width, height) = fit((raw.width, raw.height), ROOM);
    if width == 0 || height == 0 {
        return None;
    }
    let image = image::imageops::thumbnail(&image, width, height);
    let hash = thumbhash::rgba_to_thumb_hash(width as usize, height as usize, &image);
    Some(hash)
}

/// Shows roughly what a picture looks like. Nobody has to believe that `blur` makes sense.
#[must_use]
pub fn blurred(blur: &[u8]) -> Option<Picture> {
    if blur.len() < 5 || blur.len() > LONGEST {
        return None;
    }
    let shown = shielded(|| thumbhash::thumb_hash_to_rgba(blur).ok()).flatten();
    let (width, height, pixels) = shown?;
    let image = image::RgbaImage::from_raw(width as u32, height as u32, pixels)?;
    Some(crate::open::finish(image))
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn it_looks_roughly_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("beach.png");
        let beach = RgbaImage::from_fn(900, 600, |_, y| {
            if y < 300 {
                Rgba([90, 160, 230, 255])
            } else {
                Rgba([220, 190, 120, 255])
            }
        });
        beach.save(&path).unwrap();
        let look = look(&path).unwrap();
        assert_eq!((look.width, look.height), (900, 600));
        assert!(look.blur.len() <= LONGEST, "{}", look.blur.len());
        let blurred = blurred(&look.blur).unwrap();
        let shape = f64::from(blurred.width) / f64::from(blurred.height);
        assert!((shape - 1.5).abs() < 0.2, "{shape}");
        let (pixels, _) = blurred.pixels.as_chunks::<4>();
        let (sky, sand) = (pixels[0], pixels[pixels.len() - 1]);
        assert!(sky[2] > sky[0] && sand[0] > sand[2], "{sky:?} {sand:?}");
        let mut raw = crate::unpack(&path).unwrap();
        assert!(blur(&raw).unwrap().len() <= LONGEST);
        raw.pixels.pop();
        assert_eq!(blur(&raw), None);
        std::fs::write(&path, "no picture").unwrap();
        assert_eq!(super::look(&path), None);
    }

    proptest! {
        #[test]
        fn nonsense_does_no_harm(blur in prop::collection::vec(any::<u8>(), 0..40)) {
            if let Some(picture) = blurred(&blur) {
                let size = (picture.width * picture.height * 4) as usize;
                prop_assert_eq!(picture.pixels.len(), size);
            }
        }
    }
}
