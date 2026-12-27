//! What is written on the pictures of a show.
//!
//! Every picture is sent on its own, next to the control stream, together with a
//! caption that says where it belongs.

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};

/// First byte of a caption. Others are free for later versions.
const PICTURE: u8 = 1;
/// Length of a caption, and how short it may be. Versions before 0.7.0 leave out on which
/// picture this one builds.
pub(crate) const LENGTH: usize = 28;
const SHORT: usize = 24;
/// Marks a picture that does not build on any other, one that stays for a while, and one on which
/// no other builds.
const START: u8 = 1;
const KEPT: u8 = 2;
const SPARE: u8 = 4;

/// How a picture is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Codec {
    /// H.264 with start codes, 4:2:0 and 8 bits.
    H264 = 1,
    /// HEVC with start codes, 4:2:0 and 8 bits.
    Hevc = 2,
    /// AV1 as a row of open bitstream units, with 8 bits, and either 4:2:0 or
    /// 4:4:4.
    Av1 = 3,
}

impl Codec {
    /// All that this version knows.
    pub const ALL: [Self; 3] = [Self::H264, Self::Hevc, Self::Av1];

    const fn mark(self) -> u32 {
        1 << self as u8
    }
}

/// Some of the codecs. Those of later versions are carried along, but nobody asks
/// for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Codecs(u32);

impl Codecs {
    /// Whether a codec is among them.
    #[must_use]
    pub const fn has(self, codec: Codec) -> bool {
        self.0 & codec.mark() != 0
    }
}

impl FromIterator<Codec> for Codecs {
    fn from_iter<I: IntoIterator<Item = Codec>>(iter: I) -> Self {
        Self(iter.into_iter().fold(0, |all, codec| all | codec.mark()))
    }
}

/// Says where a picture belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caption {
    /// The show.
    pub show: u32,
    /// Counts the pictures of a layer.
    pub number: u32,
    /// The picture on which it builds, which usually is the one before. Whoever has that can
    /// make use of it, no matter what is missing in between. Anybody can begin with one that
    /// builds on nothing.
    pub base: Option<u32>,
    /// Whether whoever shows it keeps it for a while. When somebody has missed something, the
    /// show can go on from there.
    pub is_kept: bool,
    /// Whether no other picture builds on it, so anybody can do without it. The next one builds on
    /// the last one that is not like that.
    pub is_spare: bool,
    /// The size or quality it was made for. Going to another layer begins with
    /// a picture that builds on nothing.
    pub layer: u8,
    /// Microseconds since the show began.
    pub time: u64,
    /// Width of the picture.
    pub width: u16,
    /// Height of the picture.
    pub height: u16,
    /// How it is encoded.
    pub codec: Codec,
}

impl Caption {
    /// Writes the caption.
    #[must_use]
    pub fn encode(&self) -> Bytes {
        let mut data = BytesMut::with_capacity(LENGTH);
        data.put_u8(PICTURE);
        data.put_u8(self.codec as u8);
        data.put_u8(self.layer);
        let flags = [
            (self.base.is_none(), START),
            (self.is_kept, KEPT),
            (self.is_spare, SPARE),
        ];
        let flags = flags.into_iter().filter(|(is_set, _)| *is_set);
        data.put_u8(flags.map(|(_, flag)| flag).sum());
        data.put_u32_le(self.show);
        data.put_u32_le(self.number);
        data.put_u64_le(self.time);
        data.put_u16_le(self.width);
        data.put_u16_le(self.height);
        data.put_u32_le(self.base.unwrap_or(self.number));
        data.freeze()
    }

    /// Reads a caption, or returns `None` when it is damaged or something else.
    #[must_use]
    pub fn decode(mut data: Bytes) -> Option<Self> {
        if data.len() < SHORT || data.get_u8() != PICTURE {
            return None;
        }
        let codec = data.get_u8();
        let codec = Codec::ALL.into_iter().find(|known| *known as u8 == codec)?;
        let layer = data.get_u8();
        let flags = data.get_u8();
        let (show, number) = (data.get_u32_le(), data.get_u32_le());
        let time = data.get_u64_le();
        let (width, height) = (data.get_u16_le(), data.get_u16_le());
        let base = data.try_get_u32_le().unwrap_or(number.wrapping_sub(1));
        Some(Self {
            layer,
            base: (flags & START == 0).then_some(base),
            is_kept: flags & KEPT != 0,
            is_spare: flags & SPARE != 0,
            codec,
            show,
            number,
            time,
            width,
            height,
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn captions_survive_the_way() {
        for codec in Codec::ALL {
            let caption = Caption {
                show: 0xdead_beef,
                number: 7,
                base: Some(3),
                is_kept: true,
                is_spare: false,
                layer: 1,
                time: 1 << 40,
                width: 3840,
                height: 2160,
                codec,
            };
            let data = caption.encode();
            assert_eq!(data.len(), LENGTH);
            assert_eq!(Caption::decode(data.clone()), Some(caption));
            // Older versions do not say on which picture it builds.
            let earlier = Caption {
                base: Some(6),
                ..caption
            };
            assert_eq!(Caption::decode(data.slice(..SHORT)), Some(earlier));
            let start = Caption {
                base: None,
                ..caption
            };
            let spare = Caption {
                is_kept: false,
                is_spare: true,
                ..caption
            };
            for caption in [start, spare] {
                assert_eq!(Caption::decode(caption.encode()), Some(caption));
            }
        }
    }

    #[test]
    fn codecs_of_the_future_do_no_harm() {
        let codecs: Codecs = [Codec::Av1, Codec::H264].into_iter().collect();
        assert!(codecs.has(Codec::Av1) && codecs.has(Codec::H264));
        assert!(!codecs.has(Codec::Hevc));
        let later = Codecs(codecs.0 | 1 << 20);
        let data = postcard::to_stdvec(&later).unwrap();
        assert_eq!(postcard::from_bytes::<Codecs>(&data).unwrap(), later);
        assert!(later.has(Codec::Av1));
    }

    proptest! {
        #[test]
        fn damage_never_panics(data in prop::collection::vec(any::<u8>(), 0..40)) {
            let _ = Caption::decode(data.into());
        }
    }
}
