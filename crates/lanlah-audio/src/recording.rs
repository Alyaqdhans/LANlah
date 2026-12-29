//! Sounds that somebody has recorded, and that take the place of our own.
//!
//! They come from other people, so every number in them is looked at before it is used.

use std::fmt;
use std::sync::Arc;

use crate::resample::Resampler;
use crate::sounds::settle;
use crate::{BLOCK, RATE};

/// The longest sound, in seconds.
const LONGEST: usize = 10;
/// How often per second a sound can be measured. Others are possible, but nobody records like
/// that, and converting them takes a table that is a thousand times as large.
const RATES: [u32; 13] = [
    8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400,
    192_000,
];
/// Whatever never gets louder than this is an empty recording, and not a quiet one.
const NOTHING: f32 = 0.001;

/// How samples are written down.
const WHOLE: u16 = 1;
const FLOAT: u16 = 3;
/// The real way is written further behind.
const EXTENDED: u16 = 0xfffe;

/// A file is no sound that LANlah can play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RecordingError {
    /// It is something else, or damaged.
    #[error("this is not a WAV file, or it is damaged")]
    Strange,
    /// It is packed in some way.
    #[error("samples have to be whole numbers of 8, 16, 24 or 32 bits, or floats of 32 bits")]
    Coding,
    /// It was recorded with something unusual.
    #[error("it needs one or two channels, and a usual rate such as 44,100 or 48,000")]
    Shape,
    /// Nobody wants to listen to that for so long.
    #[error("a sound has up to ten seconds")]
    TooLong,
    /// There is nothing in it.
    #[error("nothing can be heard in it")]
    Silent,
}

/// A sound that can be played instead of one of ours. It is as loud as those.
#[derive(Clone, PartialEq)]
pub struct Recording(Arc<[f32]>);

impl fmt::Debug for Recording {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Recording({:.2} s)", self.seconds())
    }
}

/// What a file says about its samples.
#[derive(Clone, Copy)]
struct Coding {
    is_float: bool,
    bytes: usize,
    channels: usize,
    rate: u32,
}

impl Coding {
    fn read(chunk: &[u8]) -> Result<Self, RecordingError> {
        let number = |at: usize| {
            let bytes = chunk.get(at..at + 2).ok_or(RecordingError::Strange)?;
            Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
        };
        let way = match number(0)? {
            EXTENDED => number(24)?,
            other => other,
        };
        let rate = u32::from(number(4)?) | u32::from(number(6)?) << 16;
        let (channels, bits) = (number(2)?, number(14)?);
        let bytes = match (way, bits) {
            (WHOLE, 8 | 16 | 24 | 32) | (FLOAT, 32) => usize::from(bits / 8),
            _ => return Err(RecordingError::Coding),
        };
        if !(1..=2).contains(&channels) || !RATES.contains(&rate) {
            return Err(RecordingError::Shape);
        }
        Ok(Self {
            is_float: way == FLOAT,
            bytes,
            channels: usize::from(channels),
            rate,
        })
    }

    /// One sample, between -1 and 1.
    fn sample(self, bytes: &[u8]) -> f32 {
        match *bytes {
            [a] => (f32::from(a) - 128.0) / 128.0,
            [a, b] => f32::from(i16::from_le_bytes([a, b])) / 32_768.0,
            [a, b, c] => (i32::from_le_bytes([0, a, b, c]) >> 8) as f32 / 8_388_608.0,
            [a, b, c, d] if self.is_float => {
                let sample = f32::from_le_bytes([a, b, c, d]);
                if sample.is_finite() {
                    sample.clamp(-8.0, 8.0)
                } else {
                    0.0
                }
            }
            [a, b, c, d] => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }
    }
}

/// The parts of a WAV file: their names and what is in them. A part that says that it is
/// longer than the file ends with it, because some programs never write down the length.
fn parts(file: &[u8]) -> Option<impl Iterator<Item = ([u8; 4], &[u8])>> {
    let (head, mut rest) = file.split_at_checked(12)?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    Some(std::iter::from_fn(move || {
        let (name, behind) = rest.split_first_chunk::<4>()?;
        let (length, behind) = behind.split_first_chunk::<4>()?;
        let length = (u32::from_le_bytes(*length) as usize).min(behind.len());
        let (content, behind) = behind.split_at(length);
        // Everything begins at an even place.
        rest = behind.get(length % 2..).unwrap_or_default();
        Some((*name, content))
    }))
}

impl Recording {
    /// Reads a WAV file.
    ///
    /// # Errors
    ///
    /// Fails if it is none, or if it is too long, empty or packed.
    pub fn read(file: &[u8]) -> Result<Self, RecordingError> {
        let mut coding = None;
        let mut content = None;
        for (name, part) in parts(file).ok_or(RecordingError::Strange)? {
            match &name {
                b"fmt " => coding = Some(Coding::read(part)?),
                b"data" => content = content.or(Some(part)),
                _ => {}
            }
        }
        let (Some(coding), Some(content)) = (coding, content) else {
            return Err(RecordingError::Strange);
        };
        let frame = coding.bytes * coding.channels;
        if content.len() / frame > LONGEST * coding.rate as usize {
            return Err(RecordingError::TooLong);
        }
        let share = 1.0 / coding.channels as f32;
        let samples: Vec<f32> = content
            .chunks_exact(frame)
            .map(|frame| {
                let samples = frame.chunks_exact(coding.bytes);
                samples.map(|bytes| coding.sample(bytes)).sum::<f32>() * share
            })
            .collect();
        let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        if peak < NOTHING {
            return Err(RecordingError::Silent);
        }
        let mut resampler = Resampler::new(coding.rate, RATE);
        let mut converted =
            Vec::with_capacity(samples.len() * RATE as usize / coding.rate as usize + BLOCK);
        resampler.process(&samples, &mut converted);
        // The last samples only come out once there is something behind them.
        resampler.process(&[0.0; BLOCK], &mut converted);
        settle(&mut converted);
        Ok(Self(converted.into()))
    }

    /// How long it takes.
    #[must_use]
    pub fn seconds(&self) -> f32 {
        self.0.len() as f32 / RATE as f32
    }

    pub(crate) fn samples(&self) -> Arc<[f32]> {
        Arc::clone(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    /// A WAV file with these samples.
    fn wav(way: u16, bits: u16, channels: u16, rate: u32, content: &[u8]) -> Vec<u8> {
        let frame = bits / 8 * channels;
        let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
        // Something that nobody has asked for, with an odd length.
        file.extend(b"LIST\x03\0\0\0abc\0");
        file.extend(b"fmt \x10\0\0\0");
        for number in [way, channels] {
            file.extend(number.to_le_bytes());
        }
        for number in [rate, rate * u32::from(frame)] {
            file.extend(number.to_le_bytes());
        }
        for number in [frame, bits] {
            file.extend(number.to_le_bytes());
        }
        file.extend(b"data");
        file.extend(u32::try_from(content.len()).unwrap().to_le_bytes());
        file.extend(content);
        file
    }

    /// Half a second of a tone.
    fn tone(rate: u32) -> impl Iterator<Item = f32> {
        (0..rate / 2).map(move |n| (n as f32 * 440.0 * TAU / rate as f32).sin() * 0.5)
    }

    #[test]
    fn a_sound_is_the_same_however_it_was_written_down() {
        let short: Vec<u8> = tone(48_000)
            .flat_map(|s| ((s * 32_767.0) as i16).to_le_bytes())
            .collect();
        let expected = Recording::read(&wav(WHOLE, 16, 1, 48_000, &short)).unwrap();
        assert!((expected.seconds() - 0.51).abs() < 0.001, "{expected:?}");
        let peak = expected.0.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        assert!((peak - 0.22).abs() < 0.001, "{peak}");
        let long: Vec<u8> = tone(48_000)
            .flat_map(|s| {
                let [_, a, b, c] = ((f64::from(s) * 2_147_483_647.0) as i32).to_le_bytes();
                // Both sides hear the same.
                [a, b, c, a, b, c]
            })
            .collect();
        let float: Vec<u8> = tone(44_100).flat_map(f32::to_le_bytes).collect();
        let tiny: Vec<u8> = tone(48_000).map(|s| (s * 127.0 + 128.0) as u8).collect();
        for (name, file, most) in [
            ("24 bits", wav(WHOLE, 24, 2, 48_000, &long), 0.0001),
            ("another rate", wav(FLOAT, 32, 1, 44_100, &float), 0.004),
            // One step of 128 is that much.
            ("8 bits", wav(WHOLE, 8, 1, 48_000, &tiny), 0.006),
        ] {
            let other = Recording::read(&file).unwrap();
            // Where it begins and ends, the other rate has less to go by.
            let inner = 2_000..22_000;
            let pairs = expected.0[inner.clone()].iter().zip(&other.0[inner]);
            let worst = pairs.fold(0.0_f32, |worst, (a, b)| worst.max((a - b).abs()));
            assert!(worst <= most, "{name}: {worst}");
        }
    }

    #[test]
    fn whatever_is_no_sound_is_refused() {
        use RecordingError::{Coding, Shape, Silent, Strange, TooLong};

        let quiet = [0; 9_600];
        for (file, why) in [
            (Vec::new(), Strange),
            (b"OggS and so on, for a while".to_vec(), Strange),
            (b"RIFF\0\0\0\0WAVE".to_vec(), Strange),
            (b"RIFF\0\0\0\0WAVEfmt \x02\0\0\0\x01\0".to_vec(), Strange),
            (wav(WHOLE, 16, 1, 48_000, &[]), Silent),
            (wav(WHOLE, 16, 1, 48_000, &quiet), Silent),
            (wav(WHOLE, 16, 0, 48_000, &quiet), Shape),
            (wav(WHOLE, 16, 6, 48_000, &quiet), Shape),
            (wav(WHOLE, 16, 1, 0, &quiet), Shape),
            (wav(WHOLE, 16, 1, 44_101, &quiet), Shape),
            (wav(WHOLE, 12, 1, 48_000, &quiet), Coding),
            (wav(0x55, 16, 1, 48_000, &quiet), Coding),
            (wav(WHOLE, 8, 1, 8_000, &vec![200; 80_001]), TooLong),
        ] {
            assert_eq!(Recording::read(&file), Err(why), "{} bytes", file.len());
        }
        // Not a number, and louder than anything.
        let odd: Vec<u8> = [f32::NAN, f32::INFINITY, 1e30, -0.5]
            .into_iter()
            .cycle()
            .take(4_800)
            .flat_map(f32::to_le_bytes)
            .collect();
        let odd = Recording::read(&wav(FLOAT, 32, 1, 48_000, &odd)).unwrap();
        assert!(odd.0.iter().all(|s| s.is_finite() && s.abs() < 0.23));
        // A single sample is a click, but it can be played.
        let click = Recording::read(&wav(WHOLE, 16, 1, 48_000, &[0, 0x40])).unwrap();
        assert!(!click.0.is_empty());
        // A file that ends too early is played as far as it goes.
        let mut cut = wav(WHOLE, 16, 1, 48_000, &vec![0x20; 20_000]);
        cut.truncate(10_000);
        Recording::read(&cut).unwrap();
        // No length of anything leads out of the file.
        let whole = wav(WHOLE, 16, 2, 44_100, &[0x20; 400]);
        for place in 0..whole.len().min(80) {
            for value in [0, 1, 0x7f, 0xff] {
                let mut other = whole.clone();
                other[place] = value;
                drop(Recording::read(&other));
            }
        }
    }
}
