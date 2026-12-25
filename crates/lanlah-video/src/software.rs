//! H.264 with the processor.
//!
//! It is slower than a graphics adapter and takes more bits for the same
//! quality, but it always works.

use std::sync::Arc;

use openh264::encoder::{
    BitRate, Complexity, EncoderConfig, FrameRate, FrameType, IntraFramePeriod, Profile,
    RateControlMode, SpsPpsStrategy, UsageType, VuiConfig,
};
use openh264::formats::YUVSource;
use openh264::{OpenH264API, Timestamp, decoder, encoder};

use crate::codec::{Decode, Encode, Encoded, Image, Outlet, Recipe, VideoError};
use crate::convert::Converter;
use crate::picture::{Planes, Pool, Size};

fn broken(error: &openh264::Error) -> VideoError {
    VideoError::Broken(error.to_string())
}

/// Encodes with the processor.
pub(crate) struct Encoder {
    inner: encoder::Encoder,
    recipe: Recipe,
    converter: Converter,
    planes: Planes,
    /// The colours, apart from each other.
    colours: [Vec<u8>; 2],
    outlet: Outlet,
}

/// Brightness and both colours in tables of their own (I420).
struct Apart<'a> {
    planes: &'a Planes,
    colours: &'a [Vec<u8>; 2],
}

impl YUVSource for Apart<'_> {
    fn dimensions(&self) -> (usize, usize) {
        let size = self.planes.size();
        (size.width as usize, size.height as usize)
    }

    fn strides(&self) -> (usize, usize, usize) {
        let width = self.planes.size().width as usize;
        (width, width / 2, width / 2)
    }

    fn y(&self) -> &[u8] {
        self.planes.brightness()
    }

    fn u(&self) -> &[u8] {
        &self.colours[0]
    }

    fn v(&self) -> &[u8] {
        &self.colours[1]
    }
}

fn start(recipe: Recipe) -> Result<encoder::Encoder, VideoError> {
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get() / 2);
    let config = EncoderConfig::new()
        .bitrate(BitRate::from_bps(recipe.bits))
        .max_frame_rate(FrameRate::from_hz(recipe.rate as f32))
        .usage_type(UsageType::ScreenContentRealTime)
        .rate_control_mode(RateControlMode::Bitrate)
        .sps_pps_strategy(SpsPpsStrategy::ConstantId)
        .profile(Profile::High)
        .complexity(Complexity::Low)
        // What the encoder expects for screens.
        .scene_change_detect(true)
        .adaptive_quantization(false)
        .background_detection(false)
        .intra_frame_period(IntraFramePeriod::from_num_frames(0))
        // Without that, it cannot keep to the number of bits.
        .skip_frames(true)
        .num_threads(threads.clamp(1, 4) as u16)
        .vui(VuiConfig::bt709());
    let mut encoder = encoder::Encoder::with_api_config(OpenH264API::from_source(), config)
        .map_err(|error| broken(&error))?;
    // It writes to the console otherwise.
    let mut quiet = openh264_sys2::WELS_LOG_QUIET;
    set(
        &mut encoder,
        openh264_sys2::ENCODER_OPTION_TRACE_LEVEL,
        &mut quiet,
    )?;
    Ok(encoder)
}

/// Changes an option of the encoder.
fn set<T>(encoder: &mut encoder::Encoder, option: i32, value: &mut T) -> Result<(), VideoError> {
    // SAFETY: Every caller gives the type that the option asks for. The value is
    // only read during the call.
    let result = unsafe {
        encoder
            .raw_api()
            .set_option(option, (&raw mut *value).cast())
    };
    if result == 0 {
        Ok(())
    } else {
        Err(VideoError::Broken(format!("option {option}: {result}")))
    }
}

impl Encoder {
    pub(crate) fn new(recipe: Recipe, outlet: Outlet) -> Result<Self, VideoError> {
        let squares = recipe.size.pixels() as usize / 4;
        Ok(Self {
            inner: start(recipe)?,
            recipe,
            converter: Converter::default(),
            planes: Planes::new(recipe.size),
            colours: [vec![128; squares], vec![128; squares]],
            outlet,
        })
    }
}

impl Encode for Encoder {
    fn encode(&mut self, image: Image<'_>, time: u64, is_start: bool) -> Result<(), VideoError> {
        let Image::Memory(pixels) = image;
        self.converter.run(&pixels, &mut self.planes);
        let [blue, red] = &mut self.colours;
        let (pairs, _) = self.planes.colour().as_chunks::<2>();
        for ((pair, blue), red) in pairs.iter().zip(blue).zip(red) {
            [*blue, *red] = *pair;
        }
        if is_start {
            self.inner.force_intra_frame();
        }
        let source = Apart {
            planes: &self.planes,
            colours: &self.colours,
        };
        let stream = self
            .inner
            .encode_at(&source, Timestamp::from_millis(time / 1000))
            .map_err(|error| broken(&error))?;
        let is_start = stream.frame_type() == FrameType::IDR;
        let data = stream.to_vec();
        if !data.is_empty() {
            (self.outlet)(Encoded {
                data: data.into(),
                is_start,
                time,
            });
        }
        Ok(())
    }

    fn set_bits(&mut self, bits: u32) -> Result<(), VideoError> {
        if bits == self.recipe.bits {
            return Ok(());
        }
        self.recipe.bits = bits;
        let mut wish = openh264_sys2::SBitrateInfo {
            iLayer: openh264_sys2::SPATIAL_LAYER_ALL,
            iBitrate: bits as i32,
        };
        for option in [
            openh264_sys2::ENCODER_OPTION_MAX_BITRATE,
            openh264_sys2::ENCODER_OPTION_BITRATE,
        ] {
            set(&mut self.inner, option, &mut wish)?;
        }
        Ok(())
    }
}

/// Decodes with the processor.
pub(crate) struct Decoder {
    inner: decoder::Decoder,
    pool: Pool,
}

impl Decoder {
    pub(crate) fn new() -> Result<Self, VideoError> {
        // Nothing is held back in the hope of a better order.
        let config = decoder::DecoderConfig::new().flush_after_decode(decoder::Flush::Flush);
        let decoder = decoder::Decoder::with_api_config(OpenH264API::from_source(), config);
        Ok(Self {
            inner: decoder.map_err(|error| broken(&error))?,
            pool: Pool::default(),
        })
    }
}

impl Decode for Decoder {
    fn decode(&mut self, data: &[u8], is_shown: bool) -> Result<Option<Arc<Planes>>, VideoError> {
        let picture = self.inner.decode(data).map_err(|error| broken(&error))?;
        let Some(picture) = picture.filter(|_| is_shown) else {
            return Ok(None);
        };
        let (width, height) = picture.dimensions();
        let size = Size::new(width as u32, height as u32);
        let (y, u, v) = picture.strides();
        let planes = self.pool.paint(size, |planes| {
            let width = planes.size().width as usize;
            let (brightness, colours) = planes.split_mut();
            for (target, row) in brightness
                .chunks_exact_mut(width)
                .zip(picture.y().chunks(y))
            {
                target.copy_from_slice(&row[..width]);
            }
            let rows = picture.u().chunks(u).zip(picture.v().chunks(v));
            for (target, (blue, red)) in colours.chunks_exact_mut(width).zip(rows) {
                let (target, _) = target.as_chunks_mut::<2>();
                for ((target, blue), red) in target.iter_mut().zip(blue).zip(red) {
                    *target = [*blue, *red];
                }
            }
        });
        Ok(Some(planes))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::picture::Pixels;
    use crate::scenery::Scenery;

    type Shelf = Arc<Mutex<Vec<Encoded>>>;

    fn encoder(recipe: Recipe) -> (Encoder, Shelf) {
        let shelf = Shelf::default();
        let outlet = Arc::clone(&shelf);
        let outlet: Outlet = Box::new(move |encoded| outlet.lock().unwrap().push(encoded));
        (Encoder::new(recipe, outlet).unwrap(), shelf)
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
        let recipe = Recipe {
            size: Size::new(640, 360),
            rate: 30,
            bits: 1_500_000,
        };
        let (mut encoder, results) = encoder(recipe);
        let mut decoder = Decoder::new().unwrap();
        let mut scenery = Scenery::new(0, true);
        for number in 0..30 {
            let picture = scenery.paint(number, number as f32 / 30.0);
            let wants_start = number == 20;
            encoder
                .encode(image(picture), u64::from(number) * 33_333, wants_start)
                .unwrap();
            let result = results.lock().unwrap().pop().expect("nothing is skipped");
            assert_eq!(result.is_start, number == 0 || wants_start, "{number}");
            assert_eq!(result.time, u64::from(number) * 33_333);
            // Nothing may be held back.
            let shown = decoder
                .decode(&result.data, true)
                .unwrap()
                .expect("a picture");
            assert_eq!(shown.size(), recipe.size);
            assert_eq!(Scenery::read(&shown), Some(number));
        }
    }

    #[test]
    fn fewer_bits_make_smaller_pictures() {
        let recipe = Recipe {
            size: Size::new(1280, 720),
            rate: 30,
            bits: 4_000_000,
        };
        let (mut encoder, results) = encoder(recipe);
        // Something that is hard to encode, and that moves.
        let mut noise = 1_u32;
        let pixels: Vec<u8> = (0..Scenery::size().pixels() * 8)
            .map(|place| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (noise >> 25) as u8 + (place / 64 % 128) as u8
            })
            .collect();
        let run = |encoder: &mut Encoder| {
            for number in 0..45 {
                let shift = number * Scenery::size().width as usize * 4 * 3;
                encoder.encode(image(&pixels[shift..]), 0, false).unwrap();
            }
            let pictures = std::mem::take(&mut *results.lock().unwrap());
            pictures.iter().map(|p| p.data.len()).sum::<usize>()
        };
        let many = run(&mut encoder);
        encoder.set_bits(600_000).unwrap();
        run(&mut encoder);
        let few = run(&mut encoder);
        // In a second and a half.
        assert!((400_000..1_200_000).contains(&many), "{many}");
        assert!((20_000..200_000).contains(&few), "{few}");
    }
}
