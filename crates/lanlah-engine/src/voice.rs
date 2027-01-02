//! Who takes part in which voice, and where every piece of a voice goes.
//!
//! Every conversation has one voice that members join and leave as they like.
//! Everybody sends their voice to everybody else who is there. In a direct
//! conversation, being there alone means calling the other one.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use lanlah_audio::{
    Audio, AudioError, Event as Heard, Hardware, Packet, Sound, Track, Weight, Weights, Who,
};
use lanlah_net::{Ear, Hearing, Link, conduct};
use lanlah_store::PeerPreferences;
use lanlah_wire::clock::Clock;
use lanlah_wire::control::Participation;
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::Timestamp;
use lanlah_wire::sound::{Snippet, Source};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::Event;
use crate::route::{self, Menu, Route, Serving, who};
use crate::settings::{self, Activation, Settings};
use crate::shows::Theatre;

/// No call in a group is said to have taken longer than this.
const LONGEST_CALL: Duration = Duration::from_hours(24);
/// How long a call waits for somebody whose connection broke. Tests have less time.
pub const GRACE: Duration = Duration::from_secs(if cfg!(test) { 12 } else { 120 });
/// How long it rings before the caller gives up.
const PATIENCE: Duration = Duration::from_secs(45);
/// Everything there is to know about voices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voices {
    /// Where the user takes part.
    pub own: Option<Participation>,
    /// Whether the microphone of the user is off, now and in the next voice.
    pub is_muted: bool,
    /// Whether the group has just let the user speak, and they have not switched the microphone on
    /// since then. Until they do, it is off.
    pub has_word: bool,
    /// Whether the user hears nobody, now and in the next voice.
    pub is_deafened: bool,
    /// Where others take part, and whether their connection is gone right now.
    pub others: Vec<(PeerId, Participation, bool)>,
    /// Who is calling, in the order they started.
    pub calls: Vec<PeerId>,
    /// Who is not heard in the voice of the user because the group does not allow it, whether or
    /// not their microphone is on. The user can be among them.
    pub silenced: Vec<PeerId>,
    /// Who hears nobody there because the group does not allow it.
    pub deafened: Vec<PeerId>,
    /// For every voice of a group, since when somebody takes part who may decide about it. What
    /// was decided since then for as long as the voice goes on still holds.
    pub guarded: Vec<(ConversationId, Timestamp)>,
}

/// What somebody may do in a voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Permit {
    pub(crate) speaks: bool,
    pub(crate) hears: bool,
}

impl Permit {
    pub(crate) const EVERYTHING: Self = Self {
        speaks: true,
        hears: true,
    };
}

/// Everybody who hears the user and whom the user hears. The threads that work
/// on voices look here before they send or play anything.
#[derive(Default)]
struct Audience {
    listeners: RwLock<HashMap<PeerId, Route>>,
    /// Counts the voices the user has joined.
    session: AtomicU8,
}

impl Audience {
    fn with<T>(&self, run: impl FnOnce(&HashMap<PeerId, Route>) -> T) -> T {
        run(&self
            .listeners
            .read()
            .unwrap_or_else(PoisonError::into_inner))
    }

    fn change<T>(&self, run: impl FnOnce(&mut HashMap<PeerId, Route>) -> T) -> T {
        run(&mut self
            .listeners
            .write()
            .unwrap_or_else(PoisonError::into_inner))
    }

    /// Whether the user hears somebody.
    fn includes(&self, peer: PeerId) -> bool {
        self.with(|listeners| listeners.get(&peer).is_some_and(Route::is_heard))
    }

    /// Sends a piece of the own voice to everybody who gets this weight.
    fn speak(&self, weight: Weight, packet: &Packet) {
        let source = Source::Voice(self.session.load(Ordering::Relaxed));
        self.with(|listeners| {
            for route in listeners.values() {
                route.send(source, weight, packet);
            }
        });
    }
}

/// When people have said something at last. The thread for sound notes that.
#[derive(Default)]
struct Talk(Mutex<HashMap<PeerId, Turn>>);

/// When somebody has begun to talk, and when they really had something to say at last.
#[derive(Clone, Copy, Default)]
struct Turn {
    since: Option<Instant>,
    last: Option<Instant>,
}

/// Whoever talks for less than this has only cleared their throat.
const WORD: Duration = Duration::from_millis(600);

impl Talk {
    fn turns(&self) -> MutexGuard<'_, HashMap<PeerId, Turn>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn note(&self, now: Instant, levels: impl Iterator<Item = (PeerId, bool)>) {
        let mut turns = self.turns();
        for (peer, is_talking) in levels {
            let turn = turns.entry(peer).or_default();
            if !is_talking {
                turn.since = None;
            } else if now - *turn.since.get_or_insert(now) >= WORD {
                turn.last = Some(now);
            }
        }
    }

    /// Somebody is about to say something. That counts like a word of theirs.
    fn expect(&self, now: Instant, peer: PeerId) {
        self.turns().entry(peer).or_default().last = Some(now);
    }

    /// Whether anybody apart from one person has said something within this time.
    fn is_recent(&self, but: PeerId, within: Duration) -> bool {
        let now = Instant::now();
        let is_recent = |turn: &Turn| turn.last.is_some_and(|last| now - last < within);
        let turns = self.turns();
        let mut others = turns.iter().filter(|(peer, _)| **peer != but);
        others.any(|(_, turn)| is_recent(turn))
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
    /// In a group: since when at least two people have been there, and until when, if the user
    /// is alone again.
    company: Option<(Instant, Option<Instant>)>,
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
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
pub(crate) struct Switchboard {
    me: PeerId,
    audio: Arc<Audio>,
    audience: Arc<Audience>,
    talk: Arc<Talk>,
    /// What the connections of everybody can take who hears the user.
    ears: HashMap<PeerId, Ear>,
    menu: Menu,
    /// How heavy the packets are that are made.
    weights: Weights,
    /// What everybody gets, as the interface knows it.
    servings: Vec<(PeerId, Serving)>,
    clock: Clock,
    events: mpsc::UnboundedSender<Event>,
    own: Option<Own>,
    /// Whether the user hears it when they switch something on or off.
    clicks: bool,
    is_muted: bool,
    is_deafened: bool,
    /// The group has just let the user speak, which they may not have noticed yet.
    has_word: bool,
    /// Whether the microphone only hears them while they hold a key anyway.
    needs_key: bool,
    others: HashMap<PeerId, Other>,
    /// Who is calling, and whether it still rings.
    calls: Vec<(PeerId, bool)>,
    is_ringing: bool,
    /// What everybody may do in the voice of the user, if that is not everything.
    permits: HashMap<PeerId, Permit>,
    guarded: Vec<(ConversationId, Timestamp)>,
}

impl Switchboard {
    pub(crate) fn new(
        me: PeerId,
        settings: &Settings,
        hardware: Hardware,
        clock: Clock,
        events: mpsc::UnboundedSender<Event>,
    ) -> Result<Self, AudioError> {
        let audience = Arc::<Audience>::default();
        // Sessions of a client that was restarted must not look alike.
        audience
            .session
            .store(Timestamp::now().as_millis() as u8, Ordering::Relaxed);
        let talk = Arc::<Talk>::default();
        let report = {
            let (audience, events) = (Arc::clone(&audience), events.clone());
            let talk = Arc::clone(&talk);
            let was_silent = AtomicBool::new(false);
            move |heard| {
                let Some(event) = report(&audience, heard) else {
                    return;
                };
                if let Event::Levels { own, others } = &event {
                    let all = others.iter().map(|(peer, level)| (*peer, level.is_talking));
                    talk.note(Instant::now(), all.chain([(me, own.is_talking)]));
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
            talk,
            ears: HashMap::new(),
            menu: menu(&settings.voice),
            weights: Weight::Full.into(),
            servings: Vec::new(),
            clock,
            events,
            own: None,
            clicks: settings.voice.clicks,
            is_muted: false,
            is_deafened: false,
            has_word: false,
            needs_key: settings.voice.activation == Activation::Key,
            others: HashMap::new(),
            calls: Vec::new(),
            is_ringing: false,
            permits: HashMap::new(),
            guarded: Vec::new(),
        })
    }

    pub(crate) fn audio(&self) -> &Arc<Audio> {
        &self.audio
    }

    pub(crate) fn configure(&mut self, settings: &settings::Voice) {
        self.menu = menu(settings);
        self.clicks = settings.clicks;
        self.needs_key = settings.activation == Activation::Key;
        self.audio.configure(settings.to_audio());
    }

    /// Lets the user hear that something was switched on or off while they take part somewhere.
    pub(crate) fn click(&self, sound: Sound) {
        if self.clicks && self.own.is_some() {
            self.audio.play(sound);
        }
    }

    /// Changes how loud somebody is for the user, and what they show.
    pub(crate) fn set_volume(&self, peer: PeerId, preferences: &PeerPreferences) {
        let who = who(peer);
        self.audio
            .set_volume(Track::Voice(who), preferences.voice());
        self.audio.set_volume(Track::Show(who), preferences.show());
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

    /// Everybody who takes part in the voice of a conversation, and since when.
    pub(crate) fn participants(
        &self,
        conversation: ConversationId,
    ) -> impl Iterator<Item = (PeerId, Timestamp)> {
        let own = self.own.as_ref().map(|own| (self.me, own.participation));
        let others = self.others.iter();
        let all = own
            .into_iter()
            .chain(others.map(|(peer, other)| (*peer, other.participation)));
        all.filter(move |(_, participation)| participation.conversation == conversation)
            .map(|(peer, participation)| (peer, participation.since))
    }

    /// Every conversation in whose voice somebody takes part.
    pub(crate) fn places(&self) -> BTreeSet<ConversationId> {
        let others = self.others.values().map(|other| other.participation);
        let all = others.chain(self.participation());
        all.map(|participation| participation.conversation)
            .collect()
    }

    /// Changes who may speak and who may hear the others in the voice of the user. Whoever is
    /// missing may do both. `guarded` says since when somebody is in every voice who may decide
    /// about it.
    pub(crate) fn permit(
        &mut self,
        permits: HashMap<PeerId, Permit>,
        guarded: Vec<(ConversationId, Timestamp)>,
    ) -> Vec<Outcome> {
        if permits == self.permits && guarded == self.guarded {
            return Vec::new();
        }
        let could_speak = self.permit_of(self.me).speaks;
        self.permits = permits;
        self.guarded = guarded;
        let is_able = self.permit_of(self.me).speaks;
        // Nobody is heard in a room without knowing it, only because somebody else has decided so.
        if is_able && !could_speak && self.own.is_some() && !self.needs_key {
            self.has_word = true;
            self.audio.play(Sound::Word);
        }
        self.has_word &= is_able;
        let outcomes = self.tell_others_how();
        let silent: Vec<PeerId> = self.audience.with(|listeners| {
            let changed = listeners.iter().filter(|(peer, route)| {
                let was_heard = route.is_heard();
                self.open(**peer, route);
                was_heard && !route.is_heard()
            });
            changed.map(|(peer, _)| *peer).collect()
        });
        for peer in silent {
            self.audio.remove(Track::Voice(who(peer)));
        }
        self.quieten();
        self.settle();
        outcomes
    }

    fn permit_of(&self, peer: PeerId) -> Permit {
        let permit = self.permits.get(&peer).copied();
        permit.unwrap_or(Permit::EVERYTHING)
    }

    /// Says what goes along a way and back.
    fn open(&self, peer: PeerId, route: &Route) {
        let (own, theirs) = (self.permit_of(self.me), self.permit_of(peer));
        route.open(own.speaks && theirs.hears, own.hears && theirs.speaks);
    }

    /// Whether the microphone is off, as far as it is up to the user.
    const fn is_silent(&self) -> bool {
        self.is_muted || self.has_word
    }

    /// The microphone is off if the user or the group wants that, and so are the speakers.
    fn quieten(&self) {
        let own = self.permit_of(self.me);
        self.audio.mute(self.is_silent() || !own.speaks);
        self.audio.deafen(self.is_deafened || !own.hears);
    }

    /// Somebody in the same voice is about to say something, for instance because they raise a hand.
    pub(crate) fn expect(&self, peer: PeerId) {
        self.talk.expect(Instant::now(), peer);
    }

    /// Whether anybody in the same voice has said something within this time, apart from one
    /// person. The user counts as well.
    pub(crate) fn is_talked(&self, but: PeerId, within: Duration) -> bool {
        self.talk.is_recent(but, within)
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

    /// Plays the voice of somebody for as long as the connection lasts, and what
    /// they show, if `watches` says that the user watches the show with this
    /// number.
    pub(crate) fn listen(&self, link: Link, watches: impl Fn(u32, u32) -> bool + Send + 'static) {
        let (audio, audience) = (Arc::clone(&self.audio), Arc::clone(&self.audience));
        let peer = link.peer();
        let who = who(peer);
        tokio::spawn(async move {
            while let Some(data) = link.receive_quickly().await {
                let Some(snippet) = Snippet::decode(data) else {
                    continue;
                };
                let (track, session) = match snippet.source {
                    // Whoever is not in the same voice has nothing to say here.
                    Source::Voice(session) if audience.includes(peer) => {
                        (Track::Voice(who), session.into())
                    }
                    Source::Show(show) if watches(show, snippet.piece.time) => {
                        (Track::Show(who), show)
                    }
                    _ => continue,
                };
                for piece in snippet.before.into_iter().chain([snippet.piece]) {
                    let packet = Packet {
                        number: piece.number,
                        time: piece.time,
                        data: piece.sound,
                    };
                    audio.receive(track, session, packet);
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
                since: self.clock.now(),
                is_muted: self.is_silent(),
                is_deafened: self.is_deafened,
            },
            partner,
            is_caller: !is_answer,
            answered: is_answer.then_some(now),
            deadline: (!is_answer).then_some(now + PATIENCE),
            company: partner
                .is_none()
                .then(|| self.company(conversation))
                .flatten(),
        });
        self.audience.session.fetch_add(1, Ordering::Relaxed);
        let there = self.others.keys().copied().filter(is_there);
        for link in there.filter_map(links).collect::<Vec<_>>() {
            self.admit(link);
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

    /// Since when two people have been in the voice of a group that the user is about to join.
    fn company(&self, conversation: ConversationId) -> Option<(Instant, Option<Instant>)> {
        let there = self.others.values().map(|other| other.participation);
        let there = there.filter(|there| there.conversation == conversation);
        let mut since: Vec<Timestamp> = there.map(|there| there.since).collect();
        since.sort_unstable();
        let now = Instant::now();
        // The clocks of others may be wrong, but nobody talks for longer than a day.
        let ago = |since: &Timestamp| self.clock.now().since(*since).min(LONGEST_CALL);
        let began = match since.as_slice() {
            [] => return None,
            [_] => now,
            [_, second, ..] => now.checked_sub(ago(second)).unwrap_or(now),
        };
        Some((began, None))
    }

    /// Notices when the user is not alone any more in the voice of a group, and when they are.
    fn count_company(&mut self) {
        let Some(own) = self.own.as_mut().filter(|own| own.partner.is_none()) else {
            return;
        };
        let here = own.participation.conversation;
        let mut others = self.others.values();
        // Whoever has lost the connection does not talk with anybody.
        let has_company =
            others.any(|other| other.lost.is_none() && other.participation.conversation == here);
        let now = Instant::now();
        match &mut own.company {
            Some((_, until)) if has_company => *until = None,
            Some((_, until)) => {
                until.get_or_insert(now);
            }
            None if has_company => own.company = Some((now, None)),
            None => {}
        }
    }

    fn hang_up(&mut self, is_audible: bool) -> Vec<Outcome> {
        let Some(own) = self.own.take() else {
            return Vec::new();
        };
        self.permits.clear();
        self.has_word = false;
        self.quieten();
        let gone: Vec<PeerId> = self
            .audience
            .change(|listeners| listeners.drain().map(|(peer, _)| peer).collect());
        for peer in gone {
            self.audio.remove(Track::Voice(who(peer)));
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
        // The last one in a group writes down how long it was. Everybody else is still there.
        let mut others = self.others.values();
        let is_last = !others.any(|other| other.participation.conversation == conversation);
        if let Some((began, until)) = own.company.filter(|_| is_last) {
            let length = until.unwrap_or_else(Instant::now) - began;
            let seconds = Some(length.as_secs() as u32);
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
        if self.is_silent() == is_muted {
            return Vec::new();
        }
        self.is_muted = is_muted;
        self.has_word = false;
        self.quieten();
        self.click(if is_muted { Sound::Mute } else { Sound::Unmute });
        self.announce()
    }

    pub(crate) fn deafen(&mut self, is_deafened: bool) -> Vec<Outcome> {
        if self.is_deafened == is_deafened {
            return Vec::new();
        }
        self.is_deafened = is_deafened;
        self.quieten();
        self.click(if is_deafened {
            Sound::Deafen
        } else {
            Sound::Undeafen
        });
        self.announce()
    }

    fn announce(&mut self) -> Vec<Outcome> {
        let outcomes = self.tell_others_how();
        self.settle();
        outcomes
    }

    /// What others should hear about how the user takes part, if that has changed.
    fn tell_others_how(&mut self) -> Vec<Outcome> {
        let (is_muted, is_deafened) = (self.is_silent(), self.is_deafened);
        let Some(own) = &mut self.own else {
            return Vec::new();
        };
        let before = (own.participation.is_muted, own.participation.is_deafened);
        own.participation.is_muted = is_muted;
        own.participation.is_deafened = is_deafened;
        if before == (is_muted, is_deafened) {
            return Vec::new();
        }
        vec![Outcome::Tell(own.participation.conversation)]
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
            let is_new = self.admit(link.clone());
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
        self.audio.remove(Track::Voice(who(peer)));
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

    /// Lets somebody hear the user. Returns whether they did not before.
    fn admit(&mut self, link: Link) -> bool {
        let peer = link.peer();
        // Nothing that is known about an old connection matters any more.
        self.ears.insert(peer, Ear::new(Instant::now().into_std()));
        let route = Route::new(link);
        self.open(peer, &route);
        let before = self.audience.change(|all| all.insert(peer, route));
        before.is_none()
    }

    /// Finds out how the connections are doing, and decides what everybody gets from now on
    /// who hears the user or what they show.
    pub(crate) fn look(&mut self, theatre: &Theatre) {
        let menu = self.menu;
        let hearings: HashMap<PeerId, Hearing> = self.audience.with(|listeners| {
            let hearings = listeners.iter().map(|(peer, route)| {
                route.look();
                let is_active = route.was_used() | theatre.was_heard(*peer);
                let needs = menu.needs(theatre.sound(*peer));
                (*peer, route.link.hearing(needs, is_active))
            });
            hearings.collect()
        });
        self.ears.retain(|peer, _| hearings.contains_key(peer));
        let ears = self.ears.iter_mut();
        let ears = ears.filter_map(|(peer, ear)| Some((ear, *hearings.get(peer)?)));
        conduct(Instant::now().into_std(), &mut ears.collect::<Vec<_>>());

        let steps = menu.weights();
        let mut servings: Vec<_> = self.audience.with(|listeners| {
            let ears = self.ears.iter();
            let ears = ears.filter_map(|(peer, ear)| Some((*peer, ear, listeners.get(peer)?)));
            let servings = ears.map(|(peer, ear, route)| {
                let (voice, show) = steps[ear.step()];
                route.serve(voice, ear.is_doubled());
                theatre.serve(peer, show, ear.is_doubled());
                let sound = theatre.sound(peer);
                let is_lighter = voice != Weight::Full || sound.is_some() && show != Weight::Full;
                let serving = Serving {
                    voice: voice.voice(menu.voice),
                    show: sound.map(|sound| show.show(sound)),
                    is_lighter,
                    is_twice: route.is_lossy(),
                };
                (peer, serving)
            });
            servings.collect()
        });
        self.offer();
        theatre.offer();
        servings.sort_by_key(|(peer, _)| *peer);
        if servings != self.servings {
            self.servings.clone_from(&servings);
            // The interface may already be gone while quitting.
            drop(self.events.send(Event::Servings(servings)));
        }
    }

    /// Makes packets of all weights that somebody needs, and no others.
    fn offer(&mut self) {
        let weights = |all: &HashMap<PeerId, Route>| all.values().map(Route::wanted).collect();
        let weights = self.audience.with(weights);
        if self.weights != weights {
            self.weights = weights;
            self.audio.serve(weights);
        }
    }

    /// Rings or stops to ring, and shows what has changed.
    fn settle(&mut self) {
        self.count_company();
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
        let without = |is_free: fn(&Permit) -> bool| {
            let bound = self.permits.iter().filter(|(_, permit)| !is_free(permit));
            let mut bound: Vec<PeerId> = bound.map(|(peer, _)| *peer).collect();
            bound.sort_unstable();
            bound
        };
        let voices = Voices {
            own: self.participation(),
            is_muted: self.is_silent(),
            has_word: self.has_word,
            is_deafened: self.is_deafened,
            others,
            calls: self.calls.iter().map(|(peer, _)| *peer).collect(),
            silenced: without(|permit| permit.speaks),
            deafened: without(|permit| permit.hears),
            guarded: self.guarded.clone(),
        };
        // The interface may already be gone while quitting.
        drop(self.events.send(Event::Voices(Box::new(voices))));
    }
}

/// What people get who hear the user.
fn menu(settings: &settings::Voice) -> Menu {
    Menu {
        voice: settings.to_audio().shape,
        adapts: settings.adapts,
    }
}

/// Sends what was recorded, and translates everything else for the interface.
fn report(audience: &Audience, heard: Heard) -> Option<Event> {
    let peers = |who: Who| audience.with(|all| all.keys().copied().find(|p| route::who(*p) == who));
    Some(match heard {
        Heard::Packet(weight, packet) => {
            audience.speak(weight, &packet);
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
        Heard::Effort(effort) => Event::Effort(effort),
        Heard::EffectEffort(effort) => Event::EffectEffort(effort),
        Heard::Devices(devices) => Event::Devices(devices),
        Heard::Trouble(side, trouble) => Event::SoundTrouble(side, trouble),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_counts_and_so_does_a_raised_hand() {
        let [teacher, student] = [1, 2].map(|number| PeerId::from_bytes([number; 32]));
        let (talk, lately) = (Talk::default(), Duration::from_secs(5));
        let start = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        // Whoever only clears their throat does not talk.
        talk.note(start, [(student, true)].into_iter());
        talk.note(start + WORD / 2, [(student, true)].into_iter());
        talk.note(start + WORD, [(student, false)].into_iter());
        assert!(!talk.is_recent(teacher, Duration::from_secs(120)));
        talk.note(start, [(student, true)].into_iter());
        talk.note(start + WORD, [(student, true)].into_iter());
        assert!(talk.is_recent(teacher, Duration::from_secs(120)));
        assert!(!talk.is_recent(teacher, lately), "that was a minute ago");
        talk.expect(Instant::now(), student);
        assert!(talk.is_recent(teacher, lately));
        // What the student shows does not have to hurry because of the student.
        assert!(!talk.is_recent(student, lately));
    }
}
