//! Who takes part in which voice, and where every piece of a voice goes.
//!
//! Every conversation has one voice that members join and leave as they like.
//! Everybody sends their voice to everybody else who is there. In a direct
//! conversation, being there alone means calling the other one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use lanlah_audio::{Audio, AudioError, Event as Heard, Hardware, Packet, Sound, Who};
use lanlah_net::{Link, Quality};
use lanlah_store::PeerPreferences;
use lanlah_wire::control::Participation;
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::Timestamp;
use lanlah_wire::voice::{Piece, Voice};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::Event;
use crate::settings::Settings;

/// How long somebody whose connection broke still counts as being there.
const GRACE: Duration = Duration::from_secs(12);
/// How long it rings before the caller gives up.
const PATIENCE: Duration = Duration::from_secs(45);
/// Above this share of lost packets, everything is sent twice.
const LOSSY: f64 = 0.01;

/// Everything there is to know about voices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voices {
    /// Where the user takes part.
    pub own: Option<Participation>,
    /// Whether the microphone of the user is off, now and in the next voice.
    pub is_muted: bool,
    /// Whether the user hears nobody, now and in the next voice.
    pub is_deafened: bool,
    /// Where others take part, and whether their connection is gone right now.
    pub others: Vec<(PeerId, Participation, bool)>,
    /// Who is calling, in the order they started.
    pub calls: Vec<PeerId>,
}

/// Somebody who hears the user.
struct Listener {
    link: Link,
    /// Whether packets get lost on the way there.
    is_lossy: AtomicBool,
    /// Packets that were sent and lost when this was looked at last.
    before: Mutex<Quality>,
}

/// Everybody who hears the user and whom the user hears. The threads that work
/// on voices look here before they send or play anything.
#[derive(Default)]
struct Audience {
    listeners: RwLock<HashMap<PeerId, Listener>>,
    /// Counts the voices the user has joined.
    session: AtomicU8,
}

/// What the sound calls somebody.
fn who(peer: PeerId) -> Who {
    let bytes = peer.as_bytes();
    Who::from_le_bytes(std::array::from_fn(|position| bytes[position]))
}

impl Audience {
    fn with<T>(&self, run: impl FnOnce(&HashMap<PeerId, Listener>) -> T) -> T {
        run(&self
            .listeners
            .read()
            .unwrap_or_else(PoisonError::into_inner))
    }

    fn change<T>(&self, run: impl FnOnce(&mut HashMap<PeerId, Listener>) -> T) -> T {
        run(&mut self
            .listeners
            .write()
            .unwrap_or_else(PoisonError::into_inner))
    }

    fn includes(&self, peer: PeerId) -> bool {
        self.with(|listeners| listeners.contains_key(&peer))
    }

    /// Sends a piece of the own voice to everybody.
    fn send(&self, piece: Piece, before: &mut Option<Piece>) {
        let mut voice = Voice {
            session: self.session.load(Ordering::Relaxed),
            piece,
            before: None,
        };
        self.with(|listeners| {
            let once = voice.encode();
            let mut twice = None;
            for listener in listeners.values() {
                let data = if listener.is_lossy.load(Ordering::Relaxed) {
                    voice.before.clone_from(before);
                    twice.get_or_insert_with(|| voice.encode())
                } else {
                    &once
                };
                listener.link.send_quickly(data.clone());
            }
        });
        *before = Some(voice.piece);
    }

    /// Finds out on which ways packets get lost.
    fn look(&self) {
        self.with(|listeners| {
            for listener in listeners.values() {
                let now = listener.link.quality();
                let mut before = listener
                    .before
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let sent = now.sent.saturating_sub(before.sent);
                if sent >= 100 {
                    let lost = now.lost.saturating_sub(before.lost);
                    let is_lossy = lost as f64 / sent as f64 > LOSSY;
                    listener.is_lossy.store(is_lossy, Ordering::Relaxed);
                    *before = now;
                }
            }
        });
    }
}

/// Where the user takes part.
struct Own {
    participation: Participation,
    /// The other one, in a direct conversation.
    partner: Option<PeerId>,
    /// Whether the user has called.
    is_caller: bool,
    /// When the other one answered.
    answered: Option<Instant>,
    /// When to give up waiting for an answer.
    deadline: Option<Instant>,
}

struct Other {
    participation: Participation,
    /// When to give them up, while their connection is gone.
    lost: Option<Instant>,
}

/// What came of something that was asked for or that happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Everybody in the conversation has to hear about the user.
    Tell(ConversationId),
    /// A call by the user is over, after so many seconds or unanswered.
    Called(ConversationId, Option<u32>),
}

/// Who takes part in which voice.
pub(crate) struct Switchboard {
    me: PeerId,
    audio: Arc<Audio>,
    audience: Arc<Audience>,
    events: mpsc::UnboundedSender<Event>,
    own: Option<Own>,
    is_muted: bool,
    is_deafened: bool,
    others: HashMap<PeerId, Other>,
    /// Who is calling, and whether it still rings.
    calls: Vec<(PeerId, bool)>,
    is_ringing: bool,
}

impl Switchboard {
    pub(crate) fn new(
        me: PeerId,
        settings: &Settings,
        hardware: Hardware,
        events: mpsc::UnboundedSender<Event>,
    ) -> Result<Self, AudioError> {
        let audience = Arc::<Audience>::default();
        // Sessions of a client that was restarted must not look alike.
        audience
            .session
            .store(Timestamp::now().as_millis() as u8, Ordering::Relaxed);
        let report = {
            let (audience, events) = (Arc::clone(&audience), events.clone());
            let before = Mutex::new(None);
            let was_silent = AtomicBool::new(false);
            move |heard| {
                let Some(event) = report(&audience, &before, heard) else {
                    return;
                };
                if let Event::Levels { own, others } = &event {
                    // Nobody has to hear again and again that nothing is heard.
                    let is_silent = std::iter::once(own)
                        .chain(others.iter().map(|(_, level)| level))
                        .all(|level| level.loudness < 0.02 && !level.is_talking);
                    if was_silent.swap(is_silent, Ordering::Relaxed) && is_silent {
                        return;
                    }
                }
                // The interface may already be gone while quitting.
                drop(events.send(event));
            }
        };
        let audio = Audio::start(settings.voice.to_audio(), hardware, report)?;
        Ok(Self {
            me,
            audio: Arc::new(audio),
            audience,
            events,
            own: None,
            is_muted: false,
            is_deafened: false,
            others: HashMap::new(),
            calls: Vec::new(),
            is_ringing: false,
        })
    }

    pub(crate) fn audio(&self) -> &Audio {
        &self.audio
    }

    /// Changes how loud somebody is for the user.
    pub(crate) fn set_volume(&self, peer: PeerId, preferences: &PeerPreferences) {
        let volume = if preferences.muted {
            0.0
        } else {
            preferences.volume.clamp(0.0, 2.0)
        };
        self.audio.set_volume(who(peer), volume);
    }

    /// Where the user takes part, as others should know it.
    pub(crate) fn participation(&self) -> Option<Participation> {
        self.own.as_ref().map(|own| own.participation)
    }

    /// Whether somebody is in the same voice as the user.
    pub(crate) fn is_with(&self, peer: PeerId) -> bool {
        let here = self.own.as_ref().map(|own| own.participation.conversation);
        let there = self.others.get(&peer).map(|o| o.participation.conversation);
        here.is_some() && here == there
    }

    /// When something has to be looked at again.
    pub(crate) fn wake(&self) -> Option<Instant> {
        let deadline = self.own.as_ref().and_then(|own| own.deadline);
        self.others
            .values()
            .filter_map(|other| other.lost)
            .chain(deadline)
            .min()
    }

    /// Plays the voice of somebody for as long as the connection lasts.
    pub(crate) fn listen(&self, link: Link) {
        let (audio, audience) = (Arc::clone(&self.audio), Arc::clone(&self.audience));
        let peer = link.peer();
        tokio::spawn(async move {
            while let Some(data) = link.receive_quickly().await {
                // Whoever is not in the same voice has nothing to say here.
                if !audience.includes(peer) {
                    continue;
                }
                let Some(voice) = Voice::decode(data) else {
                    continue;
                };
                for piece in voice.before.into_iter().chain([voice.piece]) {
                    let packet = Packet {
                        number: piece.number,
                        time: piece.time,
                        data: piece.sound,
                    };
                    audio.receive(who(peer), voice.session.into(), packet);
                }
            }
        });
    }

    /// The user joins the voice of a conversation. `partner` is the other one in
    /// a direct conversation.
    pub(crate) fn join(
        &mut self,
        conversation: ConversationId,
        partner: Option<PeerId>,
        links: &dyn Fn(PeerId) -> Option<Link>,
    ) -> Vec<Outcome> {
        if self
            .own
            .as_ref()
            .is_some_and(|own| own.participation.conversation == conversation)
        {
            return Vec::new();
        }
        let mut outcomes = self.hang_up(false);
        let is_there = |peer: &PeerId| {
            self.others
                .get(peer)
                .is_some_and(|other| other.participation.conversation == conversation)
        };
        let is_answer = partner.as_ref().is_none_or(is_there);
        let now = Instant::now();
        self.own = Some(Own {
            participation: Participation {
                conversation,
                since: Timestamp::now(),
                is_muted: self.is_muted,
                is_deafened: self.is_deafened,
            },
            partner,
            is_caller: !is_answer,
            answered: is_answer.then_some(now),
            deadline: (!is_answer).then_some(now + PATIENCE),
        });
        self.audience.session.fetch_add(1, Ordering::Relaxed);
        for peer in self.others.keys().filter(|peer| is_there(peer)) {
            if let Some(link) = links(*peer) {
                self.audience.admit(link);
            }
        }
        if let Some(partner) = partner {
            self.calls.retain(|(peer, _)| *peer != partner);
        }
        self.audio.talk(true);
        self.audio
            .play(if is_answer { Sound::Join } else { Sound::Wait });
        self.settle();
        outcomes.push(Outcome::Tell(conversation));
        outcomes
    }

    /// The user leaves.
    pub(crate) fn leave(&mut self) -> Vec<Outcome> {
        let outcomes = self.hang_up(true);
        self.settle();
        outcomes
    }

    fn hang_up(&mut self, is_audible: bool) -> Vec<Outcome> {
        let Some(own) = self.own.take() else {
            return Vec::new();
        };
        let gone: Vec<PeerId> = self
            .audience
            .change(|listeners| listeners.drain().map(|(peer, _)| peer).collect());
        for peer in gone {
            self.audio.remove(who(peer));
        }
        self.audio.stop(Sound::Wait);
        self.audio.talk(false);
        if is_audible {
            self.audio.play(match own.partner {
                Some(_) => Sound::End,
                None => Sound::Leave,
            });
        }
        let conversation = own.participation.conversation;
        let mut outcomes = vec![Outcome::Tell(conversation)];
        if own.is_caller {
            let seconds = own.answered.map(|time| time.elapsed().as_secs() as u32);
            outcomes.push(Outcome::Called(conversation, seconds));
        }
        outcomes
    }

    /// The user does not want to answer a call.
    pub(crate) fn decline(&mut self, peer: PeerId) {
        self.calls.retain(|(caller, _)| *caller != peer);
        self.settle();
    }

    /// Somebody does not want to answer the user.
    pub(crate) fn declined(&mut self, peer: PeerId, conversation: ConversationId) -> Vec<Outcome> {
        let is_waiting = self.own.as_ref().is_some_and(|own| {
            own.partner == Some(peer)
                && own.participation.conversation == conversation
                && own.answered.is_none()
        });
        if is_waiting { self.leave() } else { Vec::new() }
    }

    pub(crate) fn mute(&mut self, is_muted: bool) -> Vec<Outcome> {
        if self.is_muted == is_muted {
            return Vec::new();
        }
        self.is_muted = is_muted;
        self.audio.mute(is_muted);
        if self.own.is_some() {
            self.audio
                .play(if is_muted { Sound::Mute } else { Sound::Unmute });
        }
        self.announce()
    }

    pub(crate) fn deafen(&mut self, is_deafened: bool) -> Vec<Outcome> {
        if self.is_deafened == is_deafened {
            return Vec::new();
        }
        self.is_deafened = is_deafened;
        self.audio.deafen(is_deafened);
        if self.own.is_some() {
            self.audio.play(if is_deafened {
                Sound::Deafen
            } else {
                Sound::Undeafen
            });
        }
        self.announce()
    }

    fn announce(&mut self) -> Vec<Outcome> {
        let outcomes = match &mut self.own {
            Some(own) => {
                own.participation.is_muted = self.is_muted;
                own.participation.is_deafened = self.is_deafened;
                vec![Outcome::Tell(own.participation.conversation)]
            }
            None => Vec::new(),
        };
        self.settle();
        outcomes
    }

    /// Somebody joined, left, or changed how they take part. `is_quiet` says
    /// that the user does not want to be disturbed by them.
    pub(crate) fn moved(
        &mut self,
        link: &Link,
        participation: Option<Participation>,
        is_quiet: bool,
    ) -> Vec<Outcome> {
        let peer = link.peer();
        let here = self.own.as_ref().map(|own| own.participation.conversation);
        let direct = ConversationId::direct(self.me, peer);
        let conversation = participation.map(|p| p.conversation);
        let before = match participation {
            Some(participation) => self.others.insert(
                peer,
                Other {
                    participation,
                    lost: None,
                },
            ),
            None => self.others.remove(&peer),
        }
        .map(|other| other.participation.conversation);

        let mut outcomes = Vec::new();
        if here.is_some() && conversation == here {
            // Admits them again when only the connection is new.
            let is_new = self.audience.admit(link.clone());
            if is_new && before != here {
                self.greet(peer);
            }
        } else if here.is_some() && before == here {
            outcomes = self.miss(peer);
        }

        let is_calling = conversation == Some(direct) && here != conversation;
        let is_known = self.calls.iter().any(|(caller, _)| *caller == peer);
        if is_calling && !is_known && before != conversation {
            self.calls.push((peer, !is_quiet));
        } else if !is_calling {
            self.calls.retain(|(caller, _)| *caller != peer);
        }
        self.settle();
        outcomes
    }

    /// Somebody joined the user.
    fn greet(&mut self, peer: PeerId) {
        if let Some(own) = &mut self.own
            && own.partner == Some(peer)
            && own.answered.is_none()
        {
            own.answered = Some(Instant::now());
            own.deadline = None;
            self.audio.stop(Sound::Wait);
        }
        self.audio.play(Sound::Join);
    }

    /// Somebody left the user.
    fn miss(&mut self, peer: PeerId) -> Vec<Outcome> {
        self.audience.change(|listeners| listeners.remove(&peer));
        self.audio.remove(who(peer));
        let is_call = self
            .own
            .as_ref()
            .is_some_and(|own| own.partner == Some(peer));
        if is_call {
            // Nobody else can come.
            return self.leave();
        }
        self.audio.play(Sound::Leave);
        Vec::new()
    }

    /// The connection to somebody is gone. They may come back.
    pub(crate) fn lose(&mut self, peer: PeerId) {
        self.audience.change(|listeners| listeners.remove(&peer));
        if let Some(other) = self.others.get_mut(&peer) {
            other.lost = Some(Instant::now() + GRACE);
        }
        self.settle();
    }

    /// Gives up waiting where it has taken too long, and returns who did not
    /// answer.
    pub(crate) fn tick(&mut self) -> (Vec<Outcome>, Option<PeerId>) {
        let now = Instant::now();
        let mut outcomes = Vec::new();
        let gone: Vec<PeerId> = self
            .others
            .iter()
            .filter(|(_, other)| other.lost.is_some_and(|time| time <= now))
            .map(|(peer, _)| *peer)
            .collect();
        for peer in &gone {
            let other = self.others.remove(peer);
            let here = self.own.as_ref().map(|own| own.participation.conversation);
            if here.is_some() && other.map(|other| other.participation.conversation) == here {
                outcomes.extend(self.miss(*peer));
            }
            self.calls.retain(|(caller, _)| caller != peer);
        }
        let mut silent = None;
        if let Some(own) = &self.own
            && own.deadline.is_some_and(|time| time <= now)
        {
            silent = own.partner;
            outcomes.extend(self.leave());
        } else if !gone.is_empty() {
            self.settle();
        }
        (outcomes, silent)
    }

    /// Finds out on which ways packets get lost.
    pub(crate) fn look(&self) {
        self.audience.look();
    }

    /// Rings or stops to ring, and shows what has changed.
    fn settle(&mut self) {
        let rings = self.calls.iter().any(|(_, is_audible)| *is_audible);
        if rings != self.is_ringing {
            self.is_ringing = rings;
            if rings {
                self.audio.play(Sound::Ring);
            } else {
                self.audio.stop(Sound::Ring);
            }
        }
        let mut others: Vec<_> = self
            .others
            .iter()
            .map(|(peer, other)| (*peer, other.participation, other.lost.is_some()))
            .collect();
        // Whoever came first stands first.
        others.sort_by_key(|(peer, participation, _)| (participation.since, *peer));
        let voices = Voices {
            own: self.participation(),
            is_muted: self.is_muted,
            is_deafened: self.is_deafened,
            others,
            calls: self.calls.iter().map(|(peer, _)| *peer).collect(),
        };
        // The interface may already be gone while quitting.
        drop(self.events.send(Event::Voices(Box::new(voices))));
    }
}

impl Audience {
    /// Lets somebody hear the user. Returns whether they did not before.
    fn admit(&self, link: Link) -> bool {
        self.change(|listeners| {
            let before = listeners.insert(
                link.peer(),
                Listener {
                    before: Mutex::new(link.quality()),
                    is_lossy: AtomicBool::new(false),
                    link,
                },
            );
            before.is_none()
        })
    }
}

/// Sends what was recorded, and translates everything else for the interface.
fn report(audience: &Audience, before: &Mutex<Option<Piece>>, heard: Heard) -> Option<Event> {
    let peers = |who: Who| audience.with(|all| all.keys().copied().find(|p| self::who(*p) == who));
    Some(match heard {
        Heard::Packet(packet) => {
            let piece = Piece {
                number: packet.number,
                time: packet.time,
                sound: packet.data,
            };
            let mut before = before.lock().unwrap_or_else(PoisonError::into_inner);
            audience.send(piece, &mut before);
            return None;
        }
        Heard::Levels { own, others } => Event::Levels {
            own,
            others: others
                .into_iter()
                .filter_map(|(who, level)| Some((peers(who)?, level)))
                .collect(),
        },
        Heard::Receptions(receptions) => Event::Receptions(
            receptions
                .into_iter()
                .filter_map(|(who, reception)| Some((peers(who)?, reception)))
                .collect(),
        ),
        Heard::Devices(devices) => Event::Devices(devices),
        Heard::Trouble(side, trouble) => Event::SoundTrouble(side, trouble),
        _ => return None,
    })
}
