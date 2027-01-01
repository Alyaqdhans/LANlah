//! Single pictures that stand on their own, such as what somebody sees of a film before they have
//! it.
//!
//! They are AV1 like live ones, without a file around them, and take a third of the bytes of a JPEG.

use std::ffi::{CStr, CString, c_int};
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::thread;

use lanlah_shield::shielded;
use libaom_sys as aom;

use crate::av1::{self, check};
use crate::codec::{Decode, VideoError};
use crate::picture::{Colours, Planes, Size};

/// How coarse the steps between two values are, from 0 to 63.
const COARSENESS: c_int = 32;
/// The longest side of a picture that somebody else has made.
const MOST: u32 = 8192;
/// What is different from what the library does by itself. It was built for live pictures only, and
/// this is the slowest of their speeds.
const OPTIONS: [(&CStr, &CStr); 5] = [
    (c"cpu-used", c"5"),
    (c"row-mt", c"1"),
    (c"color-primaries", c"bt709"),
    (c"transfer-characteristics", c"bt709"),
    (c"matrix-coefficients", c"bt709"),
];

/// Closes the encoder, whatever happens.
struct Open(Box<aom::aom_codec_ctx_t>);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: Nothing uses it afterwards.
        unsafe { aom::aom_codec_destroy(&raw mut *self.0) };
    }
}

/// Encodes a picture.
///
/// # Errors
///
/// Fails when the encoder does, which has not happened yet.
pub fn encode_still(picture: &Planes) -> Result<Vec<u8>, VideoError> {
    let (size, colours) = (picture.size(), picture.colours());
    // The encoder wants both colours in tables of their own.
    let mut brightness = picture.brightness().to_vec();
    let (pairs, _) = picture.colour().as_chunks::<2>();
    let (mut blue, mut red): (Vec<u8>, Vec<u8>) = pairs.iter().map(|[b, r]| (*b, *r)).unzip();

    // SAFETY: This only returns a table that belongs to the library.
    let interface = unsafe { aom::aom_codec_av1_cx() };
    let mut settings = MaybeUninit::uninit();
    // SAFETY: Fills in all settings unless it fails.
    let code = unsafe {
        let usage = aom::AOM_USAGE_REALTIME;
        aom::aom_codec_enc_config_default(interface, settings.as_mut_ptr(), usage)
    };
    if code != aom::AOM_CODEC_OK {
        return Err(VideoError::Unsupported("no single pictures".to_owned()));
    }
    // SAFETY: See above.
    let mut settings = Box::new(unsafe { settings.assume_init() });
    let cores = thread::available_parallelism().map_or(1, |count| count.get() as u32);
    settings.g_threads = cores.div_ceil(2).min(8);
    settings.g_profile = u32::from(colours == Colours::Full);
    settings.g_w = size.width;
    settings.g_h = size.height;
    settings.g_limit = 1;
    settings.g_lag_in_frames = 0;
    settings.g_pass = aom::AOM_RC_ONE_PASS;
    settings.rc_end_usage = aom::AOM_Q;

    let mut context = Box::new(MaybeUninit::<aom::aom_codec_ctx_t>::zeroed());
    // SAFETY: The library copies the settings. After a failure, there is nothing to give back.
    let mut context = unsafe {
        let version = aom::AOM_ENCODER_ABI_VERSION as i32;
        let place = context.as_mut_ptr();
        let code = aom::aom_codec_enc_init_ver(place, interface, &raw const *settings, 0, version);
        let context = context.assume_init();
        check(&context, code)?;
        Open(context)
    };
    let coarseness = CString::new(COARSENESS.to_string()).unwrap_or_default();
    let own = [(c"cq-level", coarseness.as_c_str())];
    for (name, value) in own.into_iter().chain(OPTIONS) {
        // SAFETY: Both texts outlive the call.
        let code = unsafe {
            aom::aom_codec_set_option(&raw mut *context.0, name.as_ptr(), value.as_ptr())
        };
        check(&context.0, code)?;
    }

    let format = match colours {
        Colours::Shared => aom::AOM_IMG_FMT_I420,
        Colours::Full => aom::AOM_IMG_FMT_I444,
    };
    let half = colours.count(size).width as i32;
    let first = brightness.as_mut_ptr();
    let mut image = MaybeUninit::uninit();
    // SAFETY: The table is as large as the format says, and it outlives the picture. The library
    // only writes down where it is.
    let mut image = unsafe {
        let (width, height) = (size.width, size.height);
        if aom::aom_img_wrap(image.as_mut_ptr(), format, width, height, 1, first).is_null() {
            return Err(VideoError::Broken("no room for a picture".to_owned()));
        }
        image.assume_init()
    };
    image.planes = [first, blue.as_mut_ptr(), red.as_mut_ptr()];
    image.stride = [size.width as i32, half, half];
    let mut data = Vec::new();
    // Without a picture, the library hands over what it still has.
    for picture in [&raw const image, std::ptr::null()] {
        // SAFETY: All tables are as large as the format says. The library copies them.
        let code = unsafe { aom::aom_codec_encode(&raw mut *context.0, picture, 0, 1, 0) };
        check(&context.0, code)?;
        let mut place = std::ptr::null();
        loop {
            // SAFETY: What it returns stays valid until the encoder is used again.
            let packet =
                unsafe { aom::aom_codec_get_cx_data(&raw mut *context.0, &raw mut place).as_ref() };
            let Some(packet) = packet else {
                break;
            };
            if packet.kind == aom::AOM_CODEC_CX_FRAME_PKT {
                // SAFETY: It says what kind it is, and how long.
                data.extend_from_slice(unsafe {
                    let frame = packet.data.frame;
                    std::slice::from_raw_parts(frame.buf.cast::<u8>(), frame.sz)
                });
            }
        }
    }
    if data.is_empty() {
        return Err(VideoError::Broken("nothing came out".to_owned()));
    }
    Ok(data)
}

/// Decodes a picture that somebody has [encoded](encode_still).
///
/// # Errors
///
/// Fails when it is none.
pub fn decode_still(data: &[u8]) -> Result<Arc<Planes>, VideoError> {
    let broken = || VideoError::Broken("a picture makes no sense".to_owned());
    let picture = shielded(|| {
        let mut decoder = av1::Decoder::new()?;
        decoder.decode(data, Some(Size::new(MOST, MOST)))
    });
    picture.ok_or_else(broken)??.ok_or_else(broken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_survives_and_gets_small() {
        for colours in [Colours::Shared, Colours::Full] {
            let mut picture = Planes::plain(Size::new(640, 360), colours, [0, 90, 180]);
            let wave = |x: u32, y: u32| ((x as f32 / 40.0).sin() * (y as f32 / 30.0).cos()) * 90.0;
            picture.draw(|x, y| (128.0 + wave(x, y)) as u8);
            let data = encode_still(&picture).unwrap();
            assert!(data.len() < 12_000, "{} bytes", data.len());
            let again = decode_still(&data).unwrap();
            assert_eq!((again.size(), again.colours()), (picture.size(), colours));
            let pairs = again.brightness().iter().zip(picture.brightness());
            let far = pairs
                .map(|(one, other)| one.abs_diff(*other))
                .max()
                .unwrap();
            assert!(far < 24, "{far}");
            let [blue, red] = [again.colour()[0], again.colour()[1]];
            assert!(blue.abs_diff(90) < 4 && red.abs_diff(180) < 4);
        }
    }

    #[test]
    fn nonsense_is_no_picture() {
        assert!(decode_still(&[]).is_err());
        assert!(decode_still(&[7; 300]).is_err());
        let picture = Planes::plain(Size::new(64, 64), Colours::Shared, [99, 1, 2]);
        let data = encode_still(&picture).unwrap();
        assert!(decode_still(&data[..data.len() / 2]).is_err());
    }
}
