//! Length-delimited framing for control messages.
//!
//! A frame is a little-endian `u32` length followed by a postcard body.

use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Largest frame a peer may send. Bulk data travels on its own streams.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

/// Size of the length prefix.
const PREFIX: usize = 4;

/// The byte stream can no longer be split into frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a peer announced a frame of {0} bytes, more than the allowed maximum")]
pub struct OversizedFrame(pub usize);

/// Encodes a message as one frame.
///
/// # Panics
///
/// Panics when the message cannot be represented by postcard or exceeds
/// [`MAX_FRAME`]. Both are programming errors: message types are plain data and
/// their variable parts are bounded before they get here.
#[must_use]
pub fn encode(message: &impl Serialize) -> Bytes {
    let body = postcard::to_stdvec(message).expect("control messages are plain data");
    assert!(
        body.len() <= MAX_FRAME,
        "a control message of {} bytes is too large",
        body.len()
    );
    let mut frame = BytesMut::with_capacity(PREFIX + body.len());
    frame.put_u32_le(body.len() as u32);
    frame.put_slice(&body);
    frame.freeze()
}

/// Splits the next complete frame body off the front of `buffer`.
///
/// Returns `Ok(None)` when more bytes are needed.
///
/// # Errors
///
/// Fails when the announced length exceeds [`MAX_FRAME`]. The stream cannot be
/// resynchronised after that and should be closed.
pub fn split(buffer: &mut BytesMut) -> Result<Option<Bytes>, OversizedFrame> {
    let Some(prefix) = buffer.first_chunk::<PREFIX>() else {
        return Ok(None);
    };
    let length = u32::from_le_bytes(*prefix) as usize;
    if length > MAX_FRAME {
        return Err(OversizedFrame(length));
    }
    if buffer.len() < PREFIX + length {
        buffer.reserve(PREFIX + length - buffer.len());
        return Ok(None);
    }
    buffer.advance(PREFIX);
    Ok(Some(buffer.split_to(length).freeze()))
}

/// Decodes a frame body, or returns `None` for messages this version does not
/// know, which callers should skip.
#[must_use]
pub fn decode<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    postcard::from_bytes(body).ok()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn frames_survive_arbitrary_chunking(
            messages in prop::collection::vec(".{0,64}", 1..8),
            chunk in 1_usize..32,
        ) {
            let wire: Vec<u8> = messages.iter().flat_map(|m| encode(m).to_vec()).collect();
            let mut buffer = BytesMut::new();
            let mut received = Vec::new();
            for piece in wire.chunks(chunk) {
                buffer.extend_from_slice(piece);
                while let Some(body) = split(&mut buffer).unwrap() {
                    received.push(decode::<String>(&body).unwrap());
                }
            }
            prop_assert_eq!(received, messages);
        }

        #[test]
        fn garbage_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
            let mut buffer = BytesMut::from(&bytes[..]);
            while let Ok(Some(body)) = split(&mut buffer) {
                let _ = decode::<crate::control::Control>(&body);
            }
        }
    }

    #[test]
    fn oversized_frames_are_rejected_before_allocating() {
        let mut buffer = BytesMut::from(&u32::MAX.to_le_bytes()[..]);
        assert_eq!(split(&mut buffer), Err(OversizedFrame(u32::MAX as usize)));
    }
}
