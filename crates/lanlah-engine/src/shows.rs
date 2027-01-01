//! What people in a voice show each other.
//!
//! Whoever shows something tells everybody in the conversation about it. A
//! picture is only made once somebody has asked to watch, and it goes straight
//! from the thread that encodes to the connections of everybody who does. Ten
//! times a second, the director looks at how these connections are doing. The
//! sound goes the same way as voices, and is only recorded while somebody hears it.
//!
//! When the line of whoever shows something is not enough for everybody who
//! watches, those hand the pictures to each other in pieces.

mod audience;
mod calm;
mod gallery;
mod lag;
mod passing;
mod supply;
mod table;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use lanlah_audio::{Audio, Origin, Shape, Soundtrack, Track, Trouble, Weight};
use lanlah_net::{Fresh, Line, Link};
use lanlah_video::{
    Fidelity, Format, Formats, Makings, Size, Studio, StudioEvent, Target, VideoError, Viewer,
    ViewerEvent, explore_formats, known_formats,
};
use lanlah_wire::control::{Circle, Control, Help, MAX_CIRCLE, Show, Style, Watching};
use lanlah_wire::id::{ConversationId, PeerId, Stub};
use lanlah_wire::identity::Identity;
use lanlah_wire::show::{Codec, Codecs};
use tokio::sync::mpsc;
use tokio::time::Instant;

use self::audience::Audience;
use self::gallery::{Exhibit, Gallery};
pub use self::passing::{Flow, Passing, Share};
use self::supply::Supply;
use crate::route::who;
use crate::{Event, Settings};

/// How often the director looks at the connections, and how often while those who watch hand
/// something on.
const REHEARSAL: Duration = Duration::from_millis(100);
const REHEARSAL_SHARED: Duration = Duration::from_millis(50);
/// Up to so many people say what they can do on every such occasion. More of them have more to
/// say, so they do it less often.
const FEW: usize = 16;
/// Everybody hears who watches the show of the user, but not more often than this.
const NEWS: Duration = Duration::from_secs(1);
/// How many pieces that somebody could not have sent are forgiven, on a connection.
const FORGIVEN: u32 = 3;
// Everything that the director wants can be made.
const _: () = assert!(lanlah_net::LAYERS == lanlah_video::LAYERS);

/// What people in a voice show each other.
#[derive(Clone, Debug, Default)]
pub struct Shows {
    /// What the user shows.
    pub own: Option<Show>,
    /// Who watches that.
    pub audience: Vec<PeerId>,
    /// How it is being made. That can be looked at without asking the engine.
    pub makings: Option<Makings>,
    /// What others show, in any voice the user may join.
    pub others: Vec<(PeerId, Show)>,
    /// What the user watches. Every viewer always has the newest picture.
    pub watched: Vec<(PeerId, Arc<Viewer>)>,
    /// How the pictures of all these shows get around, by whoever shows them. That can be looked
    /// at without asking the engine as well.
    pub passing: Vec<(PeerId, Passing)>,
    /// How others would like their shows to be seen, if they have said anything about it.
    pub styles: Vec<(PeerId, Style)>,
    /// Who watches what others show, by whoever shows it. Older versions do not say that.
    pub watchers: Vec<(PeerId, Vec<PeerId>)>,
}

/// Something that the engine has to take care of.
#[derive(Debug)]
pub(crate) enum Cue {
    /// A show of the user cannot go on.
    Ended(u32, VideoError),
    /// A show of the user goes on without a sound.
    Silent(u32, Trouble),
    /// What somebody shows cannot be decoded.
    Unreadable(PeerId),
    /// Nobody looks at what somebody shows any more, or somebody does again.
    Glance(PeerId),
    /// So many bytes per second can leave the computer, if that could be found out.
    Measured(Option<f64>),
}

/// The lane for the pictures of a show, no matter who hands them on.
fn lane(owner: Stub, show: u32) -> u64 {
    u64::from_le_bytes(*owner.as_bytes()) ^ u64::from(show)
}

/// How often everybody says what they can do for the others, if there are so many of them.
fn pace(count: usize) -> Duration {
    let times = count.div_ceil(FEW).clamp(1, 4) as u32;
    REHEARSAL_SHARED * times
}

/// The name that a format has on the network.
const fn codec(format: Format) -> Codec {
    match format {
        Format::Av1 => Codec::Av1,
        Format::Hevc => Codec::Hevc,
        Format::H264 => Codec::H264,
    }
}

/// The formats among some codecs.
fn formats(codecs: Codecs) -> Formats {
    let formats = Format::ALL.into_iter();
    formats
        .filter(|format| codecs.has(codec(*format)))
        .collect()
}

/// Tells an interface that there is a new picture.
#[derive(Clone)]
pub struct Bell(Arc<dyn Fn() + Send + Sync>);

impl Bell {
    /// Calls `ring` whenever a viewer has a new picture.
    pub fn new(ring: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(ring))
    }

    pub(crate) fn ring(&self) {
        (self.0)();
    }
}

impl Default for Bell {
    fn default() -> Self {
        Self::new(|| {})
    }
}

impl fmt::Debug for Bell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bell").finish_non_exhaustive()
    }
}

/// What the user shows.
struct Production {
    show: Show,
    studio: Studio,
    began: Instant,
    /// Where the sound comes from, if there can be any.
    origin: Option<Origin>,
    /// Records the sound while somebody hears it.
    soundtrack: Option<Soundtrack>,
    audience: Arc<Audience>,
    /// Who watches, as all others have heard it, and when that was.
    told: (Option<Instant>, Vec<PeerId>),
}

impl Production {
    fn watchers(&self) -> Vec<PeerId> {
        self.audience
            .each(|guests| guests.keys().copied().collect())
    }

    /// Whether somebody has come or gone whom the others do not know about.
    fn has_news(&self) -> bool {
        self.audience.each(|guests| !guests.keys().eq(&self.told.1))
    }

    /// Who watches, as all others have heard it.
    fn list(&self) -> Control {
        let peers = self.told.1.iter().take(MAX_CIRCLE).copied().collect();
        let show = self.show.id;
        Control::Watchers { show, peers }
    }
}

/// Where the sound of something comes from.
fn origin(target: &Target) -> Option<Origin> {
    let origin = match target {
        Target::Screen(_) => Origin::Everything,
        #[cfg(target_os = "macos")]
        Target::Chosen(choice) => Origin::Chosen(lanlah_audio::Filter::new(choice.filter())),
        // The system does not say which program a window belongs to that was chosen
        // in its own dialog.
        #[cfg(not(target_os = "macos"))]
        Target::Chosen(_) => Origin::Everything,
        Target::Window(_) => Origin::Program(target.process()?),
        Target::Scenery(_) => Origin::Imagination,
        _ => return None,
    };
    Some(origin)
}

/// What people in a voice show each other.
pub(crate) struct Theatre {
    identity: Arc<Identity>,
    events: mpsc::UnboundedSender<Event>,
    /// Tells the engine about everything it has to take care of.
    stage: mpsc::UnboundedSender<Cue>,
    bell: Bell,
    audio: Arc<Audio>,
    own: Option<Production>,
    /// Bits per second of the sound of what the user shows, if it has any.
    sound: Option<u32>,
    /// Whether pictures should stay away while nobody looks at them.
    pauses: bool,
    /// Whether the user hands on what they watch.
    helps: bool,
    supply: Supply,
    gallery: Arc<Gallery>,
    others: HashMap<PeerId, Show>,
    /// How others would like one of their shows to be seen, and what the user has chosen for
    /// everything that somebody shows.
    wishes: HashMap<PeerId, (u32, Style)>,
    choices: HashMap<PeerId, Style>,
    /// Who watches one of the shows of others.
    watchers: HashMap<PeerId, (u32, Vec<PeerId>)>,
}

/// After such a time without a word, nobody talks to each other any more.
pub(crate) const SILENCE: Duration = Duration::from_secs(20);

impl Theatre {
    pub(crate) fn new(
        identity: Arc<Identity>,
        events: mpsc::UnboundedSender<Event>,
        stage: mpsc::UnboundedSender<Cue>,
        bell: Bell,
        audio: Arc<Audio>,
        line: Arc<Line>,
        settings: &Settings,
    ) -> Self {
        let limit = settings.network.to_limit();
        let gallery = Gallery::new(identity.peer(), Arc::clone(&audio));
        Self {
            identity,
            events,
            supply: Supply::new(line, limit, stage.clone()),
            stage,
            bell,
            audio,
            sound: settings.show.to_sound(),
            pauses: settings.show.pause_unseen,
            helps: settings.show.hand_on,
            own: None,
            gallery: Arc::new(gallery),
            others: HashMap::new(),
            wishes: HashMap::new(),
            choices: HashMap::new(),
            watchers: HashMap::new(),
        }
    }

    /// Whether somebody shows this at the moment.
    fn is_on(&self, peer: PeerId, show: u32) -> bool {
        self.others.get(&peer).is_some_and(|known| known.id == show)
    }

    /// How soon the user sees what somebody shows.
    fn style(&self, peer: PeerId) -> Style {
        let choice = self.choices.get(&peer).copied();
        let show = self.others.get(&peer).map(|show| show.id);
        let wish = self.wishes.get(&peer);
        let wish = wish
            .filter(|(id, _)| Some(*id) == show)
            .map(|(_, style)| *style);
        choice.or(wish).unwrap_or_default()
    }

    /// Somebody would like others to see what they show in a certain way.
    pub(crate) fn wish(&mut self, peer: PeerId, show: u32, style: Style) {
        let is_new = self.wishes.get(&peer) != Some(&(show, style));
        if is_new && self.is_on(peer, show) {
            self.wishes.insert(peer, (show, style));
            self.restyle(peer);
            self.announce();
        }
    }

    /// Somebody says who watches what they show.
    pub(crate) fn note_watchers(&mut self, peer: PeerId, show: u32, mut watchers: Vec<PeerId>) {
        watchers.truncate(MAX_CIRCLE);
        watchers.retain(|watcher| *watcher != peer);
        watchers.sort_unstable();
        watchers.dedup();
        let list = (show, watchers);
        if self.is_on(peer, show) && self.watchers.get(&peer) != Some(&list) {
            self.watchers.insert(peer, list);
            self.announce();
        }
    }

    /// The user decides how soon they see what somebody shows, or leaves that to them.
    pub(crate) fn choose(&mut self, peer: PeerId, style: Option<Style>) {
        match style {
            Some(style) => self.choices.insert(peer, style),
            None => self.choices.remove(&peer),
        };
        self.restyle(peer);
    }

    fn restyle(&self, peer: PeerId) {
        let style = self.style(peer);
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&peer) {
            exhibit.style = style;
        }
    }

    /// Somebody holds back what the user shows for so many milliseconds.
    pub(crate) fn set_patience(&self, peer: PeerId, show: u32, wait: u16) {
        if let Some(audience) = self.audience(show) {
            audience.set_patience(peer, Duration::from_millis(wait.into()));
        }
    }

    /// Nothing more of a show is heard, and the voice of whoever has shown it does not wait for
    /// pictures any more.
    fn fall_silent(&self, peer: PeerId) {
        self.audio.remove(Track::Show(who(peer)));
        self.audio.hold(Track::Voice(who(peer)), Duration::ZERO);
    }

    /// What the user shows.
    pub(crate) fn own(&self) -> Option<Show> {
        self.own.as_ref().map(|own| own.show)
    }

    /// Takes the pictures of somebody for as long as the connection lasts.
    pub(crate) fn listen(&self, link: Link) {
        let gallery = Arc::clone(&self.gallery);
        tokio::spawn(async move {
            let mut forged = 0;
            while let Some(parcel) = link.receive_parcel().await {
                // Nobody wastes any more time on somebody who sends what is not genuine.
                if forged <= FORGIVEN && !gallery.receive(link.peer(), parcel) {
                    forged += 1;
                    tracing::warn!(peer = ?link.peer(), "somebody has changed a piece of a show");
                }
            }
        });
    }

    /// Says for as long as the connection lasts whether the user wants to hear what
    /// somebody shows. Takes the number of the show, and when a piece of its sound was made.
    pub(crate) fn ear(&self, peer: PeerId) -> impl Fn(u32, u32) -> bool + Send + use<> {
        let gallery = Arc::clone(&self.gallery);
        move |show, time| gallery.hears(peer, show, time)
    }

    /// Starts to show something. Whether there is something to hear as well is found
    /// out here.
    pub(crate) fn start(
        &mut self,
        mut show: Show,
        target: Target,
        fidelity: Fidelity,
    ) -> std::io::Result<()> {
        let origin = origin(&target);
        show.has_sound = origin.is_some() && self.sound.is_some();
        let audience = Arc::new(Audience::new(show, Arc::clone(&self.identity)));
        let (guests, stage) = (Arc::clone(&audience), self.stage.clone());
        let studio = Studio::open(target, fidelity, move |event| match event {
            StudioEvent::Shot(picture) => guests.deliver(&picture),
            // The engine may already be gone while quitting.
            StudioEvent::Ended(error) => drop(stage.send(Cue::Ended(show.id, error))),
            _ => {}
        })?;
        self.own = Some(Production {
            show,
            studio,
            began: Instant::now(),
            origin,
            soundtrack: None,
            audience,
            told: (None, Vec::new()),
        });
        self.announce();
        Ok(())
    }

    /// What everybody in that conversation has to hear about those who watch the show of the user,
    /// if somebody has come or gone. A lot of them may do that at the same time.
    pub(crate) fn news(&mut self) -> Option<(ConversationId, Control)> {
        let own = self.own.as_mut().filter(|own| own.has_news())?;
        if own.told.0.is_some_and(|last| last.elapsed() < NEWS) {
            return None;
        }
        own.told = (Some(Instant::now()), own.watchers());
        Some((own.show.conversation, own.list()))
    }

    /// The same for whoever comes later, as all others have heard it.
    pub(crate) fn list(&self) -> Option<Control> {
        self.own.as_ref().map(Production::list)
    }

    /// Shows nothing any more. Returns whether something was shown.
    pub(crate) fn end(&mut self) -> bool {
        let is_over = self.own.take().is_some();
        if is_over {
            self.announce();
        }
        is_over
    }

    pub(crate) fn set_fidelity(&self, fidelity: Fidelity) {
        if let Some(own) = &self.own {
            own.studio.set_fidelity(fidelity);
        }
    }

    /// Changes how many bits per second the sound has, or shows without it. Returns
    /// the show if others have to hear about that.
    pub(crate) fn set_sound(&mut self, sound: Option<u32>) -> Option<Show> {
        self.sound = sound;
        let own = self.own.as_mut()?;
        if let Some((soundtrack, bits)) = own.soundtrack.as_ref().zip(sound) {
            soundtrack.set_bitrate(bits);
        }
        let has_sound = own.origin.is_some() && sound.is_some();
        if own.show.has_sound == has_sound {
            return None;
        }
        own.show.has_sound = has_sound;
        let show = own.show;
        self.tune();
        self.announce();
        Some(show)
    }

    /// The sound of a show cannot be recorded. Returns the show, about which others
    /// have to hear.
    pub(crate) fn silence(&mut self, show: u32) -> Option<Show> {
        let own = self.own.as_mut().filter(|own| own.show.id == show)?;
        own.origin = None;
        own.show.has_sound = false;
        let show = own.show;
        self.tune();
        self.announce();
        Some(show)
    }

    /// Records the sound as long as somebody hears it.
    fn tune(&mut self) {
        let Some(own) = &mut self.own else {
            return;
        };
        let source = own.origin.clone().zip(self.sound);
        let Some((origin, bits)) = source.filter(|_| own.audience.is_heard()) else {
            own.soundtrack = None;
            return;
        };
        if own.soundtrack.is_some() {
            return;
        }
        let (audience, stage) = (Arc::clone(&own.audience), self.stage.clone());
        let id = own.show.id;
        let report = move |result| match result {
            Ok((weight, packet)) => audience.play(weight, &packet),
            // The engine may already be gone while quitting.
            Err(trouble) => drop(stage.send(Cue::Silent(id, trouble))),
        };
        match Soundtrack::open(origin, bits, own.began.into_std(), report) {
            Ok(soundtrack) => own.soundtrack = Some(soundtrack),
            Err(error) => tracing::error!(%error, "there is no thread for the sound of a show"),
        }
    }

    /// Finds out on which ways packets get lost.
    pub(crate) fn look(&self) {
        if let Some(own) = &self.own {
            own.audience.each(|guests| {
                for guest in guests.values() {
                    guest.route.look();
                }
            });
        }
    }

    /// What the sound of the user's show looks like at best, if somebody hears it.
    pub(crate) fn sound(&self, peer: PeerId) -> Option<Shape> {
        let own = self.own.as_ref().filter(|own| own.show.has_sound)?;
        let hears = own.audience.each(|guests| {
            let guest = guests.get(&peer);
            guest.is_some_and(|guest| guest.watching.hears)
        });
        self.sound.filter(|_| hears).map(Soundtrack::shape)
    }

    /// Whether somebody was sent any of that sound since this was asked for last.
    pub(crate) fn was_heard(&self, peer: PeerId) -> bool {
        self.own.as_ref().is_some_and(|own| {
            own.audience.each(|guests| {
                let guest = guests.get(&peer);
                guest.is_some_and(|guest| guest.route.was_used())
            })
        })
    }

    /// Changes how heavy that sound is for somebody, and whether they get everything twice.
    pub(crate) fn serve(&self, peer: PeerId, weight: Weight, is_doubled: bool) {
        if let Some(own) = &self.own {
            own.audience.each(|guests| {
                if let Some(guest) = guests.get(&peer) {
                    guest.route.serve(weight, is_doubled);
                }
            });
        }
    }

    /// Makes packets of all weights that somebody needs, and no others.
    pub(crate) fn offer(&self) {
        if let Some(own) = &self.own
            && let Some(soundtrack) = &own.soundtrack
        {
            let wanted = own.audience.each(|guests| {
                let hearing = guests.values().filter(|guest| guest.watching.hears);
                hearing.map(|guest| guest.route.wanted()).collect()
            });
            soundtrack.serve(wanted);
        }
    }

    /// Somebody wants to watch what the user shows, or does not any more. Not everybody
    /// `knows_pieces`.
    pub(crate) fn seat(&mut self, link: &Link, watching: Option<Watching>, knows_pieces: bool) {
        let Some(own) = &self.own else {
            return;
        };
        let watching = watching.filter(|watching| watching.show == own.show.id);
        let (is_change, is_glance) = if let Some(watching) = watching {
            own.audience.seat(link, watching, knows_pieces)
        } else {
            let is_gone = own.audience.leave(link.peer());
            (is_gone, is_gone)
        };
        self.tune();
        if is_glance {
            self.direct();
        }
        if is_change {
            self.announce();
        }
    }

    /// The show of the user with this number, if there is one.
    fn audience(&self, show: u32) -> Option<&Audience> {
        let own = self.own.as_ref().filter(|own| own.show.id == show);
        own.map(|own| &*own.audience)
    }

    /// Somebody has missed pictures.
    pub(crate) fn refresh(&self, peer: PeerId, show: u32) {
        if let Some(audience) = self.audience(show) {
            audience.refresh(peer);
        }
    }

    /// Somebody has missed pictures of a layer, but still has some older ones.
    pub(crate) fn repair(&self, peer: PeerId, show: u32, layer: u8, have: &[u32]) {
        if let Some(audience) = self.audience(show) {
            audience.repair_for(peer, layer.into(), have);
        }
    }

    /// Somebody says what they can do for the others who watch.
    pub(crate) fn hear_help(&self, peer: PeerId, help: &Help) {
        if let Some(audience) = self.audience(help.show) {
            audience.hear_help(peer, help);
        }
    }

    /// Pieces of a picture have not reached somebody.
    pub(crate) fn miss(&self, peer: PeerId, show: u32, picture: u32, pieces: u32) {
        if let Some(audience) = self.audience(show) {
            audience.miss(peer, picture, pieces);
        }
    }

    /// Whether files have to hold back for something that is shown. Others may watch what
    /// somebody shows, so it does not matter whether the user does.
    pub(crate) fn needs_room(&self) -> bool {
        let own = self.own.as_ref();
        own.is_some_and(|own| own.audience.is_seen()) || !self.others.is_empty()
    }

    /// After which time [`rehearse`](Self::rehearse) has something to do again, if it has.
    pub(crate) fn pause(&self) -> Option<Duration> {
        let has_news = self.own.as_ref().is_some_and(Production::has_news);
        let own = self.own.as_ref().map(|own| &own.audience);
        let is_shared = own.is_some_and(|own| own.needs_help())
            || self.gallery.exhibits().values().any(Exhibit::has_ring);
        let is_seen = own.is_some_and(|own| own.is_seen());
        let is_watched = !self.gallery.exhibits().is_empty();
        match (is_shared, is_seen || is_watched || has_news) {
            (true, _) => Some(REHEARSAL_SHARED),
            (false, true) => Some(REHEARSAL),
            (false, false) => None,
        }
    }

    /// Looks at everybody who watches the show of the user, and helps with those that the user
    /// watches. `companions` are the connections to everybody in the same voice, and `is_talked`
    /// says whether anybody but a certain person has said something lately.
    pub(crate) fn rehearse(&mut self, companions: &[Link], is_talked: impl Fn(PeerId) -> bool) {
        let me = self.identity.peer().stub();
        let mut needs = Vec::new();
        if let Some(own) = &self.own {
            self.supply.spend(None, own.audience.spent());
            needs.extend(own.audience.need());
        }
        let is_limited = self.supply.is_limited();
        let line = self.supply.measurement();
        if let Some(own) = &self.own {
            own.audience.passing.note_line(line);
        }
        for (owner, exhibit) in self.gallery.exhibits().iter_mut() {
            exhibit.passing.note_line(line);
            self.supply.spend(Some(*owner), exhibit.spent());
            needs.extend(exhibit.need(me).filter(|_| self.helps));
            let free = self.helps.then(|| self.supply.free(*owner));
            exhibit.help(companions, is_limited, free);
            exhibit.relax(&self.audio, is_talked(*owner));
        }
        self.supply.look(needs);
        self.direct();
    }

    /// So many bytes per second can leave the computer, if that could be found out.
    pub(crate) fn measured(&mut self, rate: Option<f64>) {
        self.supply.measured(rate);
    }

    /// Whoever shows something says who else watches it and hands pieces on.
    pub(crate) fn gather(&self, owner: PeerId, circle: Circle, companions: &[Link]) {
        let is_limited = self.supply.is_limited();
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&owner)
            && exhibit.show.id == circle.show
        {
            exhibit.gather(circle, companions, is_limited);
        }
    }

    /// Looks at everybody who can see the show of the user, and decides what they get from now
    /// on.
    fn direct(&self) {
        let Some(own) = &self.own else {
            return;
        };
        let (known, is_limited) = (self.supply.known(), self.supply.is_limited());
        let most = f64::from(own.studio.most());
        let orders = own.audience.direct(known, is_limited, most);
        for (layer, order) in orders.into_iter().enumerate() {
            own.studio.order(layer, order.map(|order| order.0));
            match order.map(|order| order.1) {
                Some(Fresh::Start) => own.studio.refresh(layer),
                Some(Fresh::Older([Some(number), ..])) => own.studio.repair(layer, number),
                _ => {}
            }
        }
    }

    /// Somebody shows something, or nothing any more.
    pub(crate) fn hear(&mut self, link: &Link, show: Option<Show>) {
        let peer = link.peer();
        let before = if let Some(show) = show {
            // Whoever wants to watch it should not have to wait for that.
            explore_formats();
            self.others.insert(peer, show)
        } else {
            self.wishes.remove(&peer);
            self.watchers.remove(&peer);
            self.others.remove(&peer)
        };
        let mut exhibits = self.gallery.exhibits();
        if let Some(exhibit) = exhibits.get_mut(&peer) {
            if let Some(show) = show.filter(|show| show.id == exhibit.show.id) {
                // They have forgotten who watches, for instance because the
                // connection is a new one.
                exhibit.show = show;
                exhibit.link = link.clone();
                exhibit.told = None;
                exhibit.tell(self.pauses);
                exhibit.tell_patience();
            } else {
                exhibits.remove(&peer);
                self.fall_silent(peer);
            }
        }
        drop(exhibits);
        if before != show {
            self.announce();
        }
    }

    /// Starts to watch what somebody shows, or says how large it is shown now, and
    /// whether the user wants to hear it. Not everybody `is_understood` who says that they
    /// cannot see it, and not everybody `repairs` a show with an older picture and wants to know
    /// for how long it is held back.
    pub(crate) fn watch(
        &self,
        link: &Link,
        room: Size,
        hears: bool,
        is_understood: bool,
        repairs: bool,
    ) {
        let peer = link.peer();
        let Some(show) = self.others.get(&peer) else {
            return;
        };
        let side = |side: u32| side.clamp(16, u32::from(u16::MAX)) as u16;
        let watching = Watching {
            show: show.id,
            width: side(room.width),
            height: side(room.height),
            hears,
            codecs: known_formats().iter().map(codec).collect(),
        };
        let mut exhibits = self.gallery.exhibits();
        if let Some(exhibit) = exhibits.get_mut(&peer) {
            exhibit.watching = watching;
            exhibit.is_understood = is_understood;
            exhibit.tell(self.pauses);
            return;
        }
        let (bell, stage) = (self.bell.clone(), self.stage.clone());
        let (answer, id) = (link.clone(), show.id);
        let viewer = Viewer::open(move |event| match event {
            ViewerEvent::Painted => bell.ring(),
            ViewerEvent::Lost(remains) if repairs && !remains.have.is_empty() => {
                answer.send(&Control::Repair {
                    show: id,
                    layer: remains.layer,
                    have: remains.have,
                });
            }
            ViewerEvent::Lost(_) => answer.send(&Control::Refresh(id)),
            // The engine may already be gone while quitting.
            ViewerEvent::Unseen | ViewerEvent::Seen => drop(stage.send(Cue::Glance(peer))),
            ViewerEvent::Broken(_) => drop(stage.send(Cue::Unreadable(peer))),
            _ => {}
        });
        match viewer {
            Ok(viewer) => {
                let style = self.style(peer);
                let mut exhibit =
                    Exhibit::new(*show, link.clone(), watching, viewer, style, repairs);
                exhibit.is_understood = is_understood;
                exhibit.tell(self.pauses);
                exhibit.relax(&self.audio, false);
                exhibits.insert(peer, exhibit);
                drop(exhibits);
                self.announce();
            }
            Err(error) => tracing::error!(%error, "there is no thread for a show"),
        }
    }

    /// Tells somebody again which formats the user can watch, because one of them
    /// has turned out not to work.
    pub(crate) fn ask_again(&self, link: &Link) {
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&link.peer()) {
            exhibit.watching.codecs = known_formats().iter().map(codec).collect();
            exhibit.tell(self.pauses);
        }
    }

    /// Changes whether pictures stay away while nobody looks at them. Everybody whose show
    /// the user watches has to [hear about it](Self::glance).
    pub(crate) const fn set_pausing(&mut self, pauses: bool) {
        self.pauses = pauses;
    }

    /// Changes whether the user hands on what they watch.
    pub(crate) const fn set_helping(&mut self, helps: bool) {
        self.helps = helps;
    }

    /// Changes how many bytes per second may leave the computer.
    pub(crate) fn set_limit(&mut self, limit: Option<f64>) {
        self.supply.set_limit(limit);
    }

    /// Tells somebody whether anybody looks at the pictures of what they show, unless they
    /// know.
    pub(crate) fn glance(&self, link: &Link) {
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&link.peer()) {
            exhibit.tell(self.pauses);
        }
    }

    /// Tells somebody whether the user wants to hear what they show.
    pub(crate) fn set_hearing(&self, link: &Link, hears: bool) {
        let peer = link.peer();
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&peer)
            && exhibit.watching.hears != hears
        {
            exhibit.watching.hears = hears;
            exhibit.tell(self.pauses);
            if !hears {
                // The pieces are counted from the beginning again later.
                self.audio.remove(Track::Show(who(peer)));
            }
        }
    }

    /// Does not watch what somebody shows any more.
    pub(crate) fn look_away(&self, peer: PeerId, link: Option<&Link>) {
        if self.gallery.exhibits().remove(&peer).is_some() {
            self.fall_silent(peer);
            if let Some(link) = link {
                link.send(&Control::Watch(None));
            }
            self.announce();
        }
    }

    /// Everybody whose show the user watches.
    pub(crate) fn watched(&self) -> Vec<PeerId> {
        self.gallery.exhibits().keys().copied().collect()
    }

    /// The connection to somebody is gone.
    pub(crate) fn lose(&mut self, peer: PeerId) {
        self.wishes.remove(&peer);
        self.watchers.remove(&peer);
        let was_showing = self.others.remove(&peer).is_some();
        let was_watched = self.gallery.exhibits().remove(&peer).is_some();
        if was_watched {
            self.fall_silent(peer);
        }
        let was_watching = self
            .own
            .as_ref()
            .is_some_and(|own| own.audience.leave(peer));
        if was_watching {
            self.tune();
        }
        if was_showing || was_watched || was_watching {
            self.announce();
        }
    }

    /// Tells the interface how things are.
    fn announce(&self) {
        let audience = self.own.as_ref().map(Production::watchers);
        let mut others: Vec<_> = self.others.iter().map(|(p, show)| (*p, *show)).collect();
        others.sort_unstable_by_key(|(peer, show)| (show.since, *peer));
        let exhibits = self.gallery.exhibits();
        let watched = others
            .iter()
            .filter_map(|(peer, _)| Some((*peer, Arc::clone(&exhibits.get(peer)?.viewer))))
            .collect();
        let passing = exhibits.iter();
        let passing = passing.map(|(peer, exhibit)| (*peer, exhibit.passing.clone()));
        let own = self.own.as_ref();
        let own = own.map(|own| (self.identity.peer(), own.audience.passing.clone()));
        let passing = passing.chain(own).collect();
        drop(exhibits);
        let styles = self.wishes.iter();
        let styles = styles.map(|(peer, (_, style))| (*peer, *style));
        let lists = self.watchers.iter();
        let lists = lists.filter(|(peer, (show, _))| self.is_on(**peer, *show));
        let shows = Shows {
            own: self.own(),
            audience: audience.unwrap_or_default(),
            makings: self.own.as_ref().map(|own| own.studio.makings()),
            others,
            watched,
            passing,
            styles: styles.collect(),
            watchers: lists
                .map(|(peer, (_, list))| (*peer, list.clone()))
                .collect(),
        };
        // The interface may already be gone while quitting.
        drop(self.events.send(Event::Shows(Box::new(shows))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_has_a_name_on_the_network() {
        let all: Codecs = Format::ALL.into_iter().map(codec).collect();
        assert_eq!(formats(all).iter().count(), Format::ALL.len());
        let some = [Codec::Av1, Codec::H264].into_iter().collect();
        let names: Vec<_> = formats(some).iter().map(Format::name).collect();
        assert_eq!(names, ["AV1", "H.264"]);
    }
}
