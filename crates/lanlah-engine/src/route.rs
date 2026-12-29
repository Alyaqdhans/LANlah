//! The ways that sounds take to others.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use lanlah_audio::{Packet, Shape, Weight, Who};
use lanlah_net::{Link, Quality, STEPS, need};
use lanlah_wire::id::PeerId;
use lanlah_wire::sound::{Piece, Snippet, Source};

/// Above this share of lost packets, everything is sent twice.
const LOSSY: f64 = 0.01;

/// What the sound calls somebody.
pub(crate) fn who(peer: PeerId) -> Who {
    let bytes = peer.as_bytes();
    Who::from_le_bytes(std::array::from_fn(|position| bytes[position]))
}

/// What somebody gets to hear from the user at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Serving {
    /// What the packets of the voice look like.
    pub voice: Shape,
    /// The same for the sound of a show, if they want to hear it.
    pub show: Option<Shape>,
    /// Whether anything of that is lighter than the user wants it, because their connection
    /// is too weak.
    pub is_lighter: bool,
    /// Whether everything is sent twice, because packets get lost on the way.
    pub is_twice: bool,
}

/// How heavy the sounds are that people get.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Menu {
    /// What the packets of the voice look like at best.
    pub(crate) voice: Shape,
    /// Whether whoever has a weak connection gets a lighter voice.
    pub(crate) adapts: bool,
}

impl Menu {
    /// The weight of a voice and of the sound of a show on every step. A show has to do with
    /// less before a voice does.
    pub(crate) const fn weights(self) -> [(Weight, Weight); STEPS] {
        const FULL: Weight = Weight::Full;
        const LIGHT: Weight = Weight::Light;
        const LEAST: Weight = Weight::Least;
        if self.adapts {
            [(FULL, FULL), (FULL, LIGHT), (LIGHT, LIGHT), (LEAST, LEAST)]
        } else {
            [(FULL, FULL), (FULL, LIGHT), (FULL, LIGHT), (FULL, LEAST)]
        }
    }

    /// Bits per second that a connection has to carry on every step. `show` is what the
    /// sound of a show looks like at best, if they hear one.
    pub(crate) fn needs(self, show: Option<Shape>) -> [f64; STEPS] {
        let need = |shape: Shape| need(shape.bitrate, shape.packet);
        self.weights().map(|(voice, music)| {
            let show = show.map_or(0.0, |show| need(music.show(show)));
            need(voice.voice(self.voice)) + show
        })
    }
}

/// The way to somebody who hears something.
pub(crate) struct Route {
    pub(crate) link: Link,
    state: Mutex<State>,
    /// Whether they get anything at all.
    is_open: AtomicBool,
    /// Whether what they say is heard here.
    is_heard: AtomicBool,
}

struct State {
    /// The weight they should get.
    wanted: Weight,
    /// Everything is sent twice, to find out whether there is room for more.
    is_doubled: bool,
    /// Everything is sent twice, because packets get lost on the way there.
    is_lossy: bool,
    /// Packets that were sent and lost when this was looked at last.
    before: Quality,

    /// The weight of the last piece.
    weight: Weight,
    /// The last piece, in case it got lost.
    last: Option<Piece>,
    /// The time up to which they have everything.
    end: Option<u32>,
    /// Whether anything was sent since somebody asked.
    is_used: bool,
}

impl State {
    /// Whether a piece is for them. Whoever should get another weight changes over where a
    /// piece of that weight begins, so that nothing is missing in between.
    fn takes(&mut self, weight: Weight, packet: &Packet) -> bool {
        if weight == self.weight {
            return true;
        }
        if weight != self.wanted {
            return false;
        }
        // The time begins again after more than a day.
        let is_next = |end| packet.time.wrapping_sub(end) <= u32::MAX / 2;
        let takes = self.end.is_none_or(is_next);
        if takes || self.end == Some(packet.end()) {
            self.weight = weight;
        }
        takes
    }
}

impl Route {
    pub(crate) fn new(link: Link) -> Self {
        let state = State {
            wanted: Weight::default(),
            is_doubled: false,
            is_lossy: false,
            before: link.quality(),
            weight: Weight::default(),
            last: None,
            end: None,
            is_used: false,
        };
        Self {
            link,
            state: Mutex::new(state),
            is_open: AtomicBool::new(true),
            is_heard: AtomicBool::new(true),
        }
    }

    /// Decides whether they get anything, and whether they are heard.
    pub(crate) fn open(&self, is_open: bool, is_heard: bool) {
        self.is_open.store(is_open, Ordering::Relaxed);
        self.is_heard.store(is_heard, Ordering::Relaxed);
    }

    /// Whether what they say is heard here.
    pub(crate) fn is_heard(&self) -> bool {
        self.is_heard.load(Ordering::Relaxed)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes which pieces are for them, and whether they get every one twice.
    pub(crate) fn serve(&self, weight: Weight, is_doubled: bool) {
        let mut state = self.state();
        state.wanted = weight;
        state.is_doubled = is_doubled;
    }

    /// The weight that they should get.
    pub(crate) fn wanted(&self) -> Weight {
        self.state().wanted
    }

    pub(crate) fn is_lossy(&self) -> bool {
        self.state().is_lossy
    }

    /// Whether anything was sent since this was asked for last.
    pub(crate) fn was_used(&self) -> bool {
        std::mem::take(&mut self.state().is_used)
    }

    /// Finds out whether packets get lost.
    pub(crate) fn look(&self) {
        let now = self.link.quality();
        let mut state = self.state();
        let sent = now.sent.saturating_sub(state.before.sent);
        if sent >= 100 {
            let lost = now.lost.saturating_sub(state.before.lost);
            state.is_lossy = lost as f64 / sent as f64 > LOSSY;
            state.before = now;
        }
    }

    /// Sends a piece of a sound if it is for them.
    pub(crate) fn send(&self, source: Source, weight: Weight, packet: &Packet) {
        if !self.is_open.load(Ordering::Relaxed) {
            return;
        }
        let mut state = self.state();
        if !state.takes(weight, packet) {
            return;
        }
        let number = state.last.as_ref().map(|last| last.number.wrapping_add(1));
        let is_twice = state.is_lossy || state.is_doubled;
        let mut snippet = Snippet {
            source,
            piece: Piece {
                number: number.unwrap_or(packet.number),
                time: packet.time,
                sound: packet.data.clone(),
            },
            before: state.last.take().filter(|_| is_twice),
        };
        let mut data = snippet.encode();
        if snippet.before.is_some() && data.len() > self.link.room() {
            // Large pieces only fit on their own.
            snippet.before = None;
            data = snippet.encode();
        }
        state.last = Some(snippet.piece);
        state.end = Some(packet.end());
        state.is_used = true;
        drop(state);
        self.link.send_quickly(data);
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    /// A packet of so many frames of 20 milliseconds.
    fn packet(time: u32, frames: u8) -> Packet {
        Packet {
            number: 0,
            time,
            // SILK with 16 kHz, one channel, any number of frames of the same size.
            data: Bytes::copy_from_slice(&[(9 << 3) | 3, frames, 1, 2, 3, 4, 5, 6]),
        }
    }

    fn state(wanted: Weight) -> State {
        State {
            wanted,
            is_doubled: false,
            is_lossy: false,
            before: Quality::default(),
            weight: Weight::Full,
            last: None,
            end: None,
            is_used: false,
        }
    }

    /// Hands over packets of two weights in the order in which they are made, and returns
    /// what somebody gets who should change from the first to the second one.
    fn change(from: (Weight, u8), to: (Weight, u8), first: u32) -> Vec<(u32, u32)> {
        let mut state = state(from.0);
        let mut got = Vec::new();
        for step in 1..=24 {
            if step == 4 {
                state.wanted = to.0;
            }
            for (weight, frames) in [from, to] {
                let length = u32::from(frames) * 960;
                let now = first.wrapping_add(step * 960);
                if (step * 960).is_multiple_of(length) {
                    let packet = packet(now.wrapping_sub(length), frames);
                    assert_eq!(packet.end(), now);
                    if state.takes(weight, &packet) {
                        state.end = Some(packet.end());
                        got.push((packet.time.wrapping_sub(first), length));
                    }
                }
            }
        }
        assert_eq!(state.weight, to.0);
        got
    }

    #[test]
    fn nothing_is_missing_when_the_weight_changes() {
        let weights = [(Weight::Full, 1), (Weight::Light, 2), (Weight::Least, 3)];
        for from in weights {
            for to in weights.into_iter().filter(|to| *to != from) {
                // The time may begin again in between.
                for first in [0, u32::MAX - 5000] {
                    let got = change(from, to, first);
                    let ends = got.iter().map(|(time, length)| time + length);
                    let times = got.iter().skip(1).map(|(time, _)| *time);
                    assert!(
                        times.eq(ends.take(got.len() - 1)),
                        "{from:?} {to:?}: {got:?}"
                    );
                    assert!(
                        got.iter()
                            .any(|(_, length)| *length == u32::from(to.1) * 960)
                    );
                }
            }
        }
    }

    #[test]
    fn a_show_has_to_do_with_less_before_a_voice_does() {
        let shape = |bitrate, milliseconds| Shape {
            bitrate,
            packet: std::time::Duration::from_millis(milliseconds),
        };
        let (voice, show) = (shape(64_000, 20), Some(shape(128_000, 20)));
        for adapts in [false, true] {
            let menu = Menu { voice, adapts };
            for show in [None, show] {
                assert!(menu.needs(show).is_sorted_by(|a, b| a >= b));
            }
            let weights = menu.weights();
            assert_eq!(weights[1], (Weight::Full, Weight::Light));
            let is_same = weights.iter().all(|(voice, _)| *voice == Weight::Full);
            assert_eq!(is_same, !adapts);
        }
        // Without a show, there is nothing to decide for whoever wants the same for all.
        let needs = Menu {
            voice,
            adapts: false,
        }
        .needs(None);
        assert!(needs.iter().all(|need| (need - needs[0]).abs() < 1.0));
    }
}
