//! Pieces of voices, which travel outside of the control stream.
//!
//! Each one is an unreliable datagram, because a piece that arrives late is
//! worth nothing. When packets get lost on the way, every datagram also carries
//! the piece before.

use bytes::{Buf, BufMut, Bytes, BytesMut};

/// First byte of a datagram that carries a piece of a voice. Others are free
/// for later versions.
const VOICE: u8 = 1;
/// Bytes in front of the sound.
const HEAD: usize = 10;

/// A piece of a voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Counts the pieces.
    pub number: u16,
    /// Counts samples at 48 kHz up to the beginning of this piece.
    pub time: u32,
    /// The sound, encoded with Opus.
    pub sound: Bytes,
}

/// What a datagram with a piece of a voice says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    /// Changes whenever the sender joins a voice, because the numbers start
    /// again.
    pub session: u8,
    /// The newest piece.
    pub piece: Piece,
    /// The piece right before it, in case that one was lost.
    pub before: Option<Piece>,
}

impl Voice {
    /// Writes the datagram.
    #[must_use]
    pub fn encode(&self) -> Bytes {
        let Piece {
            number,
            time,
            sound,
        } = &self.piece;
        let before = self.before.as_ref().filter(|before| {
            before.number == number.wrapping_sub(1)
                && u16::try_from(time.wrapping_sub(before.time)).is_ok()
                && u16::try_from(before.sound.len()).is_ok()
        });
        let extra = before.map_or(0, |before| 2 + before.sound.len());
        let mut data = BytesMut::with_capacity(HEAD + extra + sound.len());
        data.put_u8(VOICE);
        data.put_u8(self.session);
        data.put_u16_le(*number);
        data.put_u32_le(*time);
        data.put_u16_le(before.map_or(0, |before| before.sound.len() as u16));
        if let Some(before) = before {
            data.put_u16_le(time.wrapping_sub(before.time) as u16);
            data.put_slice(&before.sound);
        }
        data.put_slice(sound);
        data.freeze()
    }

    /// Reads a datagram, or returns `None` when it is damaged or something else.
    #[must_use]
    pub fn decode(mut data: Bytes) -> Option<Self> {
        if data.len() <= HEAD || data.get_u8() != VOICE {
            return None;
        }
        let session = data.get_u8();
        let number = data.get_u16_le();
        let time = data.get_u32_le();
        let size = usize::from(data.get_u16_le());
        let before = if size > 0 {
            if data.len() <= 2 + size {
                return None;
            }
            let distance = u32::from(data.get_u16_le());
            Some(Piece {
                number: number.wrapping_sub(1),
                time: time.wrapping_sub(distance),
                sound: data.split_to(size),
            })
        } else {
            None
        };
        Some(Self {
            session,
            piece: Piece {
                number,
                time,
                sound: data,
            },
            before,
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn piece(number: u16, time: u32, sound: &[u8]) -> Piece {
        Piece {
            number,
            time,
            sound: Bytes::copy_from_slice(sound),
        }
    }

    #[test]
    fn pieces_survive_the_way() {
        for before in [None, Some(piece(u16::MAX, u32::MAX - 959, &[1, 2, 3]))] {
            let voice = Voice {
                session: 7,
                piece: piece(0, 0, &[9; 160]),
                before,
            };
            assert_eq!(Voice::decode(voice.encode()), Some(voice));
        }
    }

    #[test]
    fn only_the_piece_right_before_is_carried() {
        let voice = Voice {
            session: 1,
            piece: piece(10, 960, &[1]),
            before: Some(piece(8, 0, &[2])),
        };
        assert_eq!(Voice::decode(voice.encode()).unwrap().before, None);
    }

    proptest! {
        #[test]
        fn damage_never_panics(data in prop::collection::vec(any::<u8>(), 0..64)) {
            let _ = Voice::decode(data.into());
        }
    }
}
