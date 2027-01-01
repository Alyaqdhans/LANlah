//! What a projector and whoever watches say to each other.
//!
//! Every message has a head, which says what it is, and may have a load, such as the bytes of a
//! picture. Both come after how long they are.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::contents::{Contents, Key, Kind};
use crate::native::Wish;
use crate::{Trouble, Way};

/// Nothing longer makes sense: the heads of films with a million places to begin, and pictures of
/// 16384 by 8704 pixels.
const MOST_HEAD: usize = 32 << 20;
const MOST_LOAD: usize = 224 << 20;

/// What a projector is told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Order {
    /// Find out what is in a film. This comes first, and only once.
    Open { size: u64, wish: Wish },
    /// The load is what the projector has asked for under this number.
    Bytes { number: u32 },
    /// Nobody can read that any more.
    NoBytes { number: u32 },
    /// Play another track of a kind, or none. It begins with the next `Go`.
    Choose { kind: Kind, track: Option<u32> },
    /// Go on somewhere else. Everything from now on belongs to this turn.
    Go { turn: u32, time: i64, way: Way },
    /// There is room for so many more pictures, and for so many more samples of sound.
    Room { pictures: u32, samples: u32 },
    /// Pictures do not have to be larger than this.
    Fit { width: u32, height: u32 },
    /// Show what it looks like at all of these times, as fast as possible. Every picture comes with
    /// its place in this list as its turn. If somebody wants to go elsewhere, that is the end of it.
    Visit { times: Vec<i64> },
    /// The same in a short film, where there may not be enough places to begin. The times have to
    /// follow each other, because all pictures in between are decoded.
    Stroll { times: Vec<i64> },
    /// Hand over everything between two times as a file of its own.
    Cut { from: i64, to: i64, is_mkv: bool },
}

/// What a projector says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum News {
    /// It needs these bytes of the film.
    Wants {
        number: u32,
        offset: u64,
        length: u32,
    },
    /// This is in the film, and these tracks are played. If there are pictures that nobody can
    /// decode, this says what they are. Then who decodes them.
    Opened {
        contents: Contents,
        pictures: Option<u32>,
        sound: Option<u32>,
        unknown: Option<String>,
        maker: String,
    },
    /// Somebody else decodes the pictures than it was said at first.
    Maker(String),
    /// The film can begin at these places.
    Keys(Vec<Key>),
    /// The load is a picture, which is seen from `time` on. A `glance` is one that somebody has
    /// asked for by itself, whether there was room for it or not.
    Picture {
        is_glance: bool,
        turn: u32,
        time: i64,
        duration: i64,
        width: u32,
        height: u32,
    },
    /// The load is sound: pairs of samples for both ears.
    Sound { turn: u32, time: i64 },
    /// Everything of this kind has come until the end.
    Over { turn: u32, kind: Kind },
    /// The load belongs to this place of the part that is being cut out.
    Part { offset: u64 },
    /// What was asked for is done.
    Done,
    /// It does not go on.
    Failed(Trouble),
}

/// Says something. Nothing is left in between afterwards.
pub(crate) fn send(to: &mut impl Write, message: &impl Serialize, load: &[u8]) -> io::Result<()> {
    let head = postcard::to_stdvec(message).map_err(io::Error::other)?;
    let too_long = |_| io::Error::from(io::ErrorKind::InvalidInput);
    let lengths = [
        u32::try_from(head.len()).map_err(too_long)?.to_le_bytes(),
        u32::try_from(load.len()).map_err(too_long)?.to_le_bytes(),
    ];
    // Small things go together.
    let mut start = Vec::with_capacity(8 + head.len());
    start.extend_from_slice(lengths.as_flattened());
    start.extend_from_slice(&head);
    to.write_all(&start)?;
    to.write_all(load)?;
    to.flush()
}

/// Hears the next message, or nothing if nobody says anything any more.
pub(crate) fn receive<T: DeserializeOwned>(
    from: &mut impl Read,
) -> io::Result<Option<(T, Vec<u8>)>> {
    let mut lengths = [0; 8];
    let mut done = 0;
    while done < lengths.len() {
        match from.read(&mut lengths[done..]) {
            Ok(0) if done == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => done += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let (numbers, _) = lengths.as_chunks::<4>();
    let [head, load] = [0, 1].map(|place| u32::from_le_bytes(numbers[place]) as usize);
    if head > MOST_HEAD || load > MOST_LOAD {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; head];
    from.read_exact(&mut bytes)?;
    let message = postcard::from_bytes(&bytes);
    let message = message.map_err(|_nonsense| io::Error::from(io::ErrorKind::InvalidData))?;
    let mut bytes = vec![0; load];
    from.read_exact(&mut bytes)?;
    Ok(Some((message, bytes)))
}

/// Sound as bytes.
pub(crate) fn to_bytes(samples: &[[f32; 2]]) -> Vec<u8> {
    let samples = samples.as_flattened().iter();
    samples.flat_map(|sample| sample.to_le_bytes()).collect()
}

/// Bytes as sound. Whatever no device could play becomes silence.
pub(crate) fn to_samples(bytes: &[u8]) -> Vec<[f32; 2]> {
    let (pairs, _) = bytes.as_chunks::<8>();
    let pairs = pairs.iter().map(|pair| {
        let (numbers, _) = pair.as_chunks::<4>();
        [0, 1].map(|ear| {
            let sample = f32::from_le_bytes(numbers[ear]);
            if sample.is_finite() {
                sample.clamp(-4.0, 4.0)
            } else {
                0.0
            }
        })
    });
    pairs.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_heard_as_it_was_said() {
        let orders = [
            (
                Order::Open {
                    size: 7,
                    wish: Wish::default(),
                },
                vec![],
            ),
            (Order::Bytes { number: 3 }, vec![1, 2, 3]),
            (
                Order::Go {
                    turn: 1,
                    time: -5,
                    way: Way::Key,
                },
                vec![],
            ),
        ];
        let mut line = Vec::new();
        for (order, load) in &orders {
            send(&mut line, order, load).unwrap();
        }
        let mut from = line.as_slice();
        for (order, load) in orders {
            assert_eq!(receive(&mut from).unwrap(), Some((order, load)));
        }
        assert_eq!(receive::<Order>(&mut from).unwrap(), None);
    }

    #[test]
    fn nonsense_is_noticed() {
        // Somebody claims that four gigabytes follow, or stops in the middle.
        receive::<Order>(&mut [255_u8; 8].as_slice()).unwrap_err();
        receive::<Order>(&mut [1_u8, 0, 0].as_slice()).unwrap_err();
        receive::<Order>(&mut [1_u8, 0, 0, 0, 0, 0, 0, 0, 99].as_slice()).unwrap_err();
    }

    #[test]
    fn sound_survives_and_noise_does_not() {
        let samples = vec![[0.5, -0.25], [1.0, 0.0]];
        assert_eq!(to_samples(&to_bytes(&samples)), samples);
        let wild = to_samples(&to_bytes(&[[f32::NAN, f32::INFINITY], [1e9, 0.1]]));
        assert_eq!(wild, [[0.0, 0.0], [4.0, 0.1]]);
    }
}
