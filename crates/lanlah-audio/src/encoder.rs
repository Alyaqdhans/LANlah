//! Turns samples into small packets.

use bytes::Bytes;
use opus::{Application, Bitrate, Channels, Signal, packet};

use crate::weight::{Shape, Weight, Weights};
use crate::{BLOCK, RATE};

/// The largest packet that is ever made.
const LARGEST: usize = 1000;

/// What is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Somebody who talks, with one channel.
    Voice,
    /// Whatever a computer plays, left and right in turns.
    Everything,
}

/// A piece of a sound, ready to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Counts the packets.
    pub number: u16,
    /// Counts the samples up to the first one of this packet. Goes on while
    /// nothing is said.
    pub time: u32,
    /// The sound, encoded with Opus. A single byte marks the beginning of a
    /// pause.
    pub data: Bytes,
}

impl Packet {
    /// Counts the samples up to the end of this packet. A pause has no length.
    #[must_use]
    pub fn end(&self) -> u32 {
        let length = if self.data.len() > 1 {
            packet::get_nb_samples(&self.data, RATE).unwrap_or_default()
        } else {
            0
        };
        self.time.wrapping_add(length as u32)
    }
}

/// Samples per packet.
fn length(shape: Shape) -> usize {
    let blocks = match shape.packet.as_millis() {
        0..15 => 1,
        15..30 => 2,
        30..50 => 4,
        _ => 6,
    };
    blocks * BLOCK
}

/// Turns the same sound into packets of every weight that somebody needs.
pub(crate) struct Rack {
    kind: Kind,
    /// What the heaviest packets look like.
    full: Shape,
    wanted: Weights,
    encoders: [Option<Encoder>; Weight::ALL.len()],
}

impl Rack {
    pub(crate) fn new(kind: Kind, full: Shape) -> Result<Self, opus::Error> {
        let mut rack = Self {
            kind,
            full,
            wanted: Weight::Full.into(),
            encoders: [const { None }; Weight::ALL.len()],
        };
        rack.encoders[Weight::Full as usize] = Some(rack.encoder(Weight::Full)?);
        Ok(rack)
    }

    fn shape(&self, weight: Weight) -> Shape {
        match self.kind {
            Kind::Voice => weight.voice(self.full),
            Kind::Everything => weight.show(self.full),
        }
    }

    fn encoder(&self, weight: Weight) -> Result<Encoder, opus::Error> {
        let shape = self.shape(weight);
        Encoder::new(self.kind, shape.bitrate, length(shape))
    }

    /// Changes what the heaviest packets look like.
    pub(crate) fn set(&mut self, full: Shape) {
        if self.full == full {
            return;
        }
        self.full = full;
        for weight in Weight::ALL {
            let shape = self.shape(weight);
            if let Some(encoder) = &mut self.encoders[weight as usize] {
                encoder.set(shape.bitrate, length(shape));
                // The packets of all weights have to begin at the same time.
                encoder.waiting.clear();
            }
        }
    }

    /// Changes which weights somebody needs.
    pub(crate) fn want(&mut self, weights: Weights) {
        self.wanted = weights;
    }

    /// Gets encoders for all weights that somebody needs, and no others. This has to wait
    /// until a packet of every weight has just ended: then whoever gets another weight
    /// misses nothing.
    fn arrange(&mut self) {
        let is_between = |encoder: &Encoder| encoder.waiting.is_empty();
        if !self.encoders.iter().flatten().all(is_between) {
            return;
        }
        for weight in Weight::ALL {
            let place = weight as usize;
            if !self.wanted.has(weight) {
                self.encoders[place] = None;
            } else if self.encoders[place].is_none() {
                match self.encoder(weight) {
                    Ok(encoder) => self.encoders[place] = Some(encoder),
                    Err(error) => tracing::error!(%error, ?weight, "there is no encoder"),
                }
            }
        }
    }

    fn all(&mut self) -> impl Iterator<Item = (Weight, &mut Encoder)> {
        let encoders = Weight::ALL.into_iter().zip(&mut self.encoders);
        encoders.filter_map(|(weight, encoder)| Some((weight, encoder.as_mut()?)))
    }

    /// Adds a block that was recorded at the given time.
    pub(crate) fn push(&mut self, time: u32, block: &[f32], send: &mut impl FnMut(Weight, Packet)) {
        self.arrange();
        for (weight, encoder) in self.all() {
            encoder.push(time, block, &mut |packet| send(weight, packet));
        }
    }

    /// Ends what was said.
    pub(crate) fn pause(&mut self, send: &mut impl FnMut(Weight, Packet)) {
        for (weight, encoder) in self.all() {
            encoder.pause(&mut |packet| send(weight, packet));
        }
    }
}

/// Turns samples into small packets.
struct Encoder {
    opus: opus::Encoder,
    /// How many samples there are for every moment.
    channels: usize,
    /// Moments per packet.
    length: usize,
    /// Samples that do not fill a packet yet.
    waiting: Vec<f32>,
    /// Time of the first one of them.
    time: u32,
    number: u16,
    /// Describes the last packet.
    kind: u8,
}

impl Encoder {
    fn new(kind: Kind, bitrate: u32, length: usize) -> Result<Self, opus::Error> {
        let (channels, application, signal) = match kind {
            Kind::Voice => (Channels::Mono, Application::Voip, Signal::Voice),
            Kind::Everything => (Channels::Stereo, Application::Audio, Signal::Auto),
        };
        let mut opus = opus::Encoder::new(RATE, channels, application)?;
        opus.set_signal(signal)?;
        opus.set_complexity(10)?;
        opus.set_bitrate(Bitrate::Bits(bitrate as i32))?;
        let channels = channels as usize;
        Ok(Self {
            opus,
            channels,
            length,
            waiting: Vec::with_capacity(length * channels),
            time: 0,
            number: 0,
            kind: 0,
        })
    }

    fn set(&mut self, bitrate: u32, length: usize) {
        if let Err(error) = self.opus.set_bitrate(Bitrate::Bits(bitrate as i32)) {
            tracing::warn!(%error, bitrate, "the bitrate cannot be used");
        }
        self.length = length;
    }

    /// Adds a block that was recorded at the given time.
    fn push(&mut self, time: u32, block: &[f32], send: &mut impl FnMut(Packet)) {
        if self.waiting.is_empty() {
            self.time = time;
        }
        self.waiting.extend_from_slice(block);
        if self.waiting.len() >= self.length * self.channels {
            self.encode(send);
        }
    }

    /// Ends what was said. Two packets say so, because one could get lost.
    fn pause(&mut self, send: &mut impl FnMut(Packet)) {
        if !self.waiting.is_empty() {
            self.waiting.resize(self.length * self.channels, 0.0);
            self.encode(send);
        }
        for _ in 0..2 {
            // An Opus packet without content: the header of a single frame.
            let data = Bytes::copy_from_slice(&[self.kind & !3]);
            self.send(data, send);
            self.time = self.time.wrapping_add(self.length as u32);
        }
        // The next thing that is said has nothing to do with this one.
        if let Err(error) = self.opus.reset_state() {
            tracing::warn!(%error, "the encoder could not be reset");
        }
    }

    fn encode(&mut self, send: &mut impl FnMut(Packet)) {
        let mut data = [0; LARGEST];
        match self.opus.encode_float(&self.waiting, &mut data) {
            Ok(size) => {
                self.kind = data[0];
                self.send(Bytes::copy_from_slice(&data[..size]), send);
            }
            Err(error) => tracing::warn!(%error, "a sound could not be encoded"),
        }
        let length = self.waiting.len() / self.channels;
        self.time = self.time.wrapping_add(length as u32);
        self.waiting.clear();
    }

    fn send(&mut self, data: Bytes, send: &mut impl FnMut(Packet)) {
        send(Packet {
            number: self.number,
            time: self.time,
            data,
        });
        self.number = self.number.wrapping_add(1);
    }
}
