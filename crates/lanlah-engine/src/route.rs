//! The ways that sounds take to others.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use lanlah_audio::{Packet, Who};
use lanlah_net::{Link, Quality};
use lanlah_wire::id::PeerId;
use lanlah_wire::sound::{Piece, Snippet, Source};

/// Above this share of lost packets, everything is sent twice.
const LOSSY: f64 = 0.01;

/// What the sound calls somebody.
pub(crate) fn who(peer: PeerId) -> Who {
    let bytes = peer.as_bytes();
    Who::from_le_bytes(std::array::from_fn(|position| bytes[position]))
}

/// The way to somebody who hears something.
pub(crate) struct Route {
    pub(crate) link: Link,
    /// Whether packets get lost on the way there.
    is_lossy: AtomicBool,
    /// Packets that were sent and lost when this was looked at last.
    before: Mutex<Quality>,
}

impl Route {
    pub(crate) fn new(link: Link) -> Self {
        Self {
            before: Mutex::new(link.quality()),
            is_lossy: AtomicBool::new(false),
            link,
        }
    }

    /// Finds out whether packets get lost.
    pub(crate) fn look(&self) {
        let now = self.link.quality();
        let mut before = self.before.lock().unwrap_or_else(PoisonError::into_inner);
        let sent = now.sent.saturating_sub(before.sent);
        if sent >= 100 {
            let lost = now.lost.saturating_sub(before.lost);
            let is_lossy = lost as f64 / sent as f64 > LOSSY;
            self.is_lossy.store(is_lossy, Ordering::Relaxed);
            *before = now;
        }
    }
}

/// Sends a sound to everybody who hears it, piece by piece.
#[derive(Default)]
pub(crate) struct Megaphone {
    /// The last piece, in case it got lost.
    before: Option<Piece>,
}

impl Megaphone {
    pub(crate) fn send<'a>(
        &mut self,
        source: Source,
        packet: Packet,
        routes: impl IntoIterator<Item = &'a Route>,
    ) {
        let mut snippet = Snippet {
            source,
            piece: Piece {
                number: packet.number,
                time: packet.time,
                sound: packet.data,
            },
            before: None,
        };
        let once = snippet.encode();
        let mut twice = None;
        for route in routes {
            let data = if route.is_lossy.load(Ordering::Relaxed) {
                snippet.before.clone_from(&self.before);
                let both = twice.get_or_insert_with(|| snippet.encode());
                // Large pieces only fit on their own.
                if both.len() <= route.link.room() {
                    both
                } else {
                    &once
                }
            } else {
                &once
            };
            route.link.send_quickly(data.clone());
        }
        self.before = Some(snippet.piece);
    }
}
