//! What is written on the pictures of a show.
//!
//! Every picture is sent on its own, next to the control stream, together with a
//! caption that says where it belongs.

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};

/// First byte of a caption. Others are free for later versions.
const PICTURE: u8 = 1;
/// Length of a caption.
pub(crate) const LENGTH: usize = 24;
/// Marks a picture that does not build on any other.
const START: u8 = 1;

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
    /// Counts the pictures of a layer. Every picture builds on the one before,
    /// unless it is a start.
    pub number: u32,
    /// The size or quality it was made for. Going to another layer begins with
    /// a start.
    pub layer: u8,
    /// Whether it does not build on any other picture.
    pub is_start: bool,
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
        data.put_u8(if self.is_start { START } else { 0 });
        data.put_u32_le(self.show);
        data.put_u32_le(self.number);
        data.put_u64_le(self.time);
        data.put_u16_le(self.width);
        data.put_u16_le(self.height);
        data.freeze()
    }

    /// Reads a caption, or returns `None` when it is damaged or something else.
    #[must_use]
    pub fn decode(mut data: Bytes) -> Option<Self> {
        if data.len() < LENGTH || data.get_u8() != PICTURE {
            return None;
        }
        let codec = data.get_u8();
        let codec = Codec::ALL.into_iter().find(|known| *known as u8 == codec)?;
        let layer = data.get_u8();
        let is_start = data.get_u8() & START != 0;
        Some(Self {
            layer,
            is_start,
            codec,
            show: data.get_u32_le(),
            number: data.get_u32_le(),
            time: data.get_u64_le(),
            width: data.get_u16_le(),
            height: data.get_u16_le(),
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
                layer: 1,
                is_start: true,
                time: 1 << 40,
                width: 3840,
                height: 2160,
                codec,
            };
            let data = caption.encode();
            assert_eq!(data.len(), LENGTH);
            assert_eq!(Caption::decode(data), Some(caption));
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
