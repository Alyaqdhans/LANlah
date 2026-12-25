//! What people in a voice show each other.
//!
//! Whoever shows something tells everybody in the conversation about it. A
//! picture is only made once somebody has asked to watch, and it goes straight
//! from the thread that encodes to the connections of everybody who does. Ten
//! times a second, the director looks at how these connections are doing. The
//! sound goes the same way as voices, and is only recorded while somebody hears it.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lanlah_audio::{Audio, Origin, Packet, Soundtrack, Track, Trouble};
use lanlah_net::{Link, Parcel, Pilot, View};
use lanlah_video::{
    Arrival, Fidelity, Format, Formats, LAYERS, Order, Shot, Size, Studio, StudioEvent, Target,
    VideoError, Viewer, ViewerEvent, known_formats,
};
use lanlah_wire::control::{Control, Show, Watching};
use lanlah_wire::id::PeerId;
use lanlah_wire::show::{Caption, Codec, Codecs};
use lanlah_wire::sound::Source;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::Event;
use crate::route::{Megaphone, Route, who};

/// How often the director looks at the connections.
pub(crate) const REHEARSAL: Duration = Duration::from_millis(100);
/// Somebody with less than this share of the room of the best connection gets
/// lighter pictures.
const FAR_BEHIND: f64 = 0.33;
/// And with more than this share, they get the good ones again.
const CLOSE: f64 = 0.5;
/// How long somebody stays with a layer at least.
const STAY: Duration = Duration::from_secs(4);
/// Fresh starts are large, so there is some time between them.
const FRESH: Duration = Duration::from_millis(300);

/// What people in a voice show each other.
#[derive(Clone, Debug, Default)]
pub struct Shows {
    /// What the user shows.
    pub own: Option<Show>,
    /// Who watches that.
    pub audience: Vec<PeerId>,
    /// What others show, in any voice the user may join.
    pub others: Vec<(PeerId, Show)>,
    /// What the user watches. Every viewer always has the newest picture.
    pub watched: Vec<(PeerId, Arc<Viewer>)>,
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

/// Somebody who watches what the user shows.
struct Seat {
    route: Route,
    watching: Watching,
    layer: usize,
    /// Since when they get pictures of this layer.
    since: Instant,
    /// Whether they cannot do anything with a picture that builds on others.
    needs_start: bool,
}

/// Everybody who watches what the user shows.
struct Audience {
    show: u32,
    seats: Mutex<HashMap<PeerId, Seat>>,
}

impl Audience {
    fn seats(&self) -> MutexGuard<'_, HashMap<PeerId, Seat>> {
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends a picture to everybody it was made for.
    fn deliver(&self, picture: &Shot) {
        let label = Caption {
            show: self.show,
            number: picture.number,
            layer: picture.layer as u8,
            is_start: picture.is_start,
            time: picture.time.as_micros() as u64,
            width: picture.size.width as u16,
            height: picture.size.height as u16,
            codec: codec(picture.format),
        }
        .encode();
        for seat in self.seats().values_mut() {
            if seat.layer != picture.layer || (seat.needs_start && !picture.is_start) {
                continue;
            }
            seat.needs_start = false;
            let parcel = Parcel {
                label: label.clone(),
                content: picture.data.clone(),
            };
            let link = &seat.route.link;
            link.send_picture(self.show, parcel, picture.is_start);
        }
    }

    /// Sends a piece of the sound to everybody who wants to hear it.
    fn play(&self, megaphone: &mut Megaphone, packet: Packet) {
        let seats = self.seats();
        let seats = seats.values().filter(|seat| seat.watching.hears);
        let routes = seats.map(|seat| &seat.route);
        megaphone.send(Source::Show(self.show), packet, routes);
    }

    fn is_heard(&self) -> bool {
        self.seats().values().any(|seat| seat.watching.hears)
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
    pilots: [Pilot; LAYERS],
    /// When a layer got a fresh start.
    fresh: [Option<Instant>; LAYERS],
    /// Layers that need one.
    wants_start: [bool; LAYERS],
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
        Target::Scenery { .. } => Origin::Imagination,
        _ => return None,
    };
    Some(origin)
}

/// Everybody who shows something to the user, by who they are. Pictures go
/// straight from the network to their viewer.
#[derive(Default)]
struct Gallery(Mutex<HashMap<PeerId, Exhibit>>);

/// A show that the user watches.
struct Exhibit {
    watching: Watching,
    viewer: Arc<Viewer>,
}

impl Gallery {
    fn exhibits(&self) -> MutexGuard<'_, HashMap<PeerId, Exhibit>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the user wants to hear what somebody shows.
    fn hears(&self, peer: PeerId, show: u32) -> bool {
        let exhibits = self.exhibits();
        let watching = exhibits.get(&peer).map(|exhibit| exhibit.watching);
        watching.is_some_and(|watching| watching.show == show && watching.hears)
    }

    fn receive(&self, peer: PeerId, parcel: Parcel) {
        let Some(caption) = Caption::decode(parcel.label) else {
            return;
        };
        let known = |format: &Format| codec(*format) == caption.codec;
        let Some(format) = Format::ALL.into_iter().find(known) else {
            return;
        };
        // Pictures that nobody has asked for are not even looked at.
        if let Some(exhibit) = self.exhibits().get(&peer)
            && exhibit.watching.show == caption.show
        {
            exhibit.viewer.receive(Arrival {
                layer: caption.layer,
                number: caption.number,
                is_start: caption.is_start,
                time: Duration::from_micros(caption.time),
                size: Size::new(caption.width.into(), caption.height.into()),
                format,
                data: parcel.content,
            });
        }
    }
}

/// What people in a voice show each other.
pub(crate) struct Theatre {
    events: mpsc::UnboundedSender<Event>,
    /// Tells the engine about everything it has to take care of.
    stage: mpsc::UnboundedSender<Cue>,
    bell: Bell,
    audio: Arc<Audio>,
    own: Option<Production>,
    /// Bits per second of the sound of what the user shows, if it has any.
    sound: Option<u32>,
    gallery: Arc<Gallery>,
    others: HashMap<PeerId, Show>,
}

impl Theatre {
    pub(crate) fn new(
        events: mpsc::UnboundedSender<Event>,
        stage: mpsc::UnboundedSender<Cue>,
        bell: Bell,
        audio: Arc<Audio>,
        sound: Option<u32>,
    ) -> Self {
        Self {
            events,
            stage,
            bell,
            audio,
            sound,
            own: None,
            gallery: Arc::default(),
            others: HashMap::new(),
        }
    }

    /// What the user shows.
    pub(crate) fn own(&self) -> Option<Show> {
        self.own.as_ref().map(|own| own.show)
    }

    /// Takes the pictures of somebody for as long as the connection lasts.
    pub(crate) fn listen(&self, link: Link) {
        let gallery = Arc::clone(&self.gallery);
        tokio::spawn(async move {
            while let Some(parcel) = link.receive_parcel().await {
                gallery.receive(link.peer(), parcel);
            }
        });
    }

    /// Says for as long as the connection lasts whether the user wants to hear what
    /// somebody shows.
    pub(crate) fn ear(&self, peer: PeerId) -> impl Fn(u32) -> bool + Send + use<> {
        let gallery = Arc::clone(&self.gallery);
        move |show| gallery.hears(peer, show)
    }

    /// Starts to show something. Whether there is something to hear as well is found
    /// out here. Returns what others have to know.
    pub(crate) fn start(
        &mut self,
        mut show: Show,
        target: Target,
        fidelity: Fidelity,
    ) -> std::io::Result<Show> {
        let origin = origin(&target);
        show.has_sound = origin.is_some() && self.sound.is_some();
        let audience = Arc::new(Audience {
            show: show.id,
            seats: Mutex::default(),
        });
        let (seats, stage) = (Arc::clone(&audience), self.stage.clone());
        let studio = Studio::open(target, fidelity, move |event| match event {
            StudioEvent::Shot(picture) => seats.deliver(&picture),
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
            pilots: <_>::default(),
            fresh: [None; LAYERS],
            wants_start: [false; LAYERS],
        });
        self.announce();
        Ok(show)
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
        let mut megaphone = Megaphone::default();
        let report = move |result| match result {
            Ok(packet) => audience.play(&mut megaphone, packet),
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
            own.audience.seats().values().for_each(|s| s.route.look());
        }
    }

    /// Somebody wants to watch what the user shows, or does not any more.
    pub(crate) fn seat(&mut self, link: &Link, watching: Option<Watching>) {
        let Some(own) = &mut self.own else {
            return;
        };
        let peer = link.peer();
        let mut seats = own.audience.seats();
        let is_change = match watching.filter(|watching| watching.show == own.show.id) {
            Some(watching) => {
                let is_known = seats
                    .get_mut(&peer)
                    .filter(|seat| seat.route.link.id() == link.id())
                    .map(|seat| seat.watching = watching)
                    .is_some();
                if !is_known {
                    let seat = Seat {
                        route: Route::new(link.clone()),
                        watching,
                        layer: 0,
                        since: Instant::now(),
                        needs_start: true,
                    };
                    seats.insert(peer, seat);
                    own.wants_start[0] = true;
                }
                !is_known
            }
            None => seats.remove(&peer).is_some_and(|seat| {
                seat.route.link.clear_pictures(own.show.id);
                true
            }),
        };
        drop(seats);
        self.tune();
        if is_change {
            self.direct();
            self.announce();
        }
    }

    /// Somebody has missed pictures.
    pub(crate) fn refresh(&mut self, peer: PeerId, show: u32) {
        if let Some(own) = self.own.as_mut().filter(|own| own.show.id == show)
            && let Some(seat) = own.audience.seats().get_mut(&peer)
        {
            seat.needs_start = true;
            own.wants_start[seat.layer] = true;
        }
    }

    /// Whether the director has something to do.
    pub(crate) fn is_watched(&self) -> bool {
        self.own
            .as_ref()
            .is_some_and(|own| !own.audience.seats().is_empty())
    }

    /// Looks at everybody who watches and decides what they get from now on.
    pub(crate) fn direct(&mut self) {
        let Some(own) = &mut self.own else {
            return;
        };
        let now = Instant::now();
        let mut seats = own.audience.seats();
        let most = f64::from(own.studio.most());
        let mut views = Vec::with_capacity(seats.len());
        for seat in seats.values_mut() {
            let link = &seat.route.link;
            let view = View {
                rate: link.rate(),
                backlog: link.backlog(),
            };
            if view.is_hopeless() {
                link.clear_pictures(own.show.id);
                seat.needs_start = true;
                own.wants_start[seat.layer] = true;
            }
            views.push(view);
        }
        let best = views
            .iter()
            .map(|view| view.rate)
            .fold(0.0, f64::max)
            .min(most / 8.0);
        for (seat, view) in seats.values_mut().zip(&views) {
            let layer = arrange(seat.layer, view.rate / best.max(1.0));
            if layer != seat.layer && now - seat.since > STAY {
                seat.layer = layer;
                seat.since = now;
                seat.needs_start = true;
                own.wants_start[layer] = true;
            }
        }
        for layer in 0..LAYERS {
            let watching = seats.values().zip(&views);
            let watching: Vec<_> = watching.filter(|(seat, _)| seat.layer == layer).collect();
            if watching.is_empty() {
                own.studio.order(layer, None);
                own.pilots[layer] = Pilot::default();
                continue;
            }
            let side = |side: fn(&Watching) -> u16| {
                let sides = watching.iter().map(|(seat, _)| side(&seat.watching));
                sides.max().map_or(0, u32::from)
            };
            let room = Size::new(side(|w| w.width), side(|w| w.height));
            let formats = watching
                .iter()
                .map(|(seat, _)| formats(seat.watching.codecs))
                .reduce(Formats::shared)
                .unwrap_or_default();
            let views = watching.iter().map(|(_, view)| **view);
            let bits = own.pilots[layer].steer(now.into_std(), views, most) as u32;
            let order = Order {
                bits,
                room,
                formats,
            };
            own.studio.order(layer, Some(order));
            let is_due = own.fresh[layer].is_none_or(|time| now - time > FRESH);
            if is_due && std::mem::take(&mut own.wants_start[layer]) {
                own.fresh[layer] = Some(now);
                own.studio.refresh(layer);
            }
        }
    }

    /// Somebody shows something, or nothing any more.
    pub(crate) fn hear(&mut self, link: &Link, show: Option<Show>) {
        let peer = link.peer();
        let before = match show {
            Some(show) => self.others.insert(peer, show),
            None => self.others.remove(&peer),
        };
        let mut exhibits = self.gallery.exhibits();
        if let Some(exhibit) = exhibits.get(&peer) {
            if show.is_some_and(|show| show.id == exhibit.watching.show) {
                // They have forgotten who watches, for instance because the
                // connection is a new one.
                link.send(&Control::Watch(Some(exhibit.watching)));
            } else {
                exhibits.remove(&peer);
                self.audio.remove(Track::Show(who(peer)));
            }
        }
        drop(exhibits);
        if before != show {
            self.announce();
        }
    }

    /// Starts to watch what somebody shows, or says how large it is shown now, and
    /// whether the user wants to hear it.
    pub(crate) fn watch(&self, link: &Link, room: Size, hears: bool) {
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
            if exhibit.watching != watching {
                exhibit.watching = watching;
                link.send(&Control::Watch(Some(watching)));
            }
            return;
        }
        let (bell, stage) = (self.bell.clone(), self.stage.clone());
        let (answer, id) = (link.clone(), show.id);
        let viewer = Viewer::open(move |event| match event {
            ViewerEvent::Painted => (bell.0)(),
            ViewerEvent::Lost => answer.send(&Control::Refresh(id)),
            // The engine may already be gone while quitting.
            ViewerEvent::Broken(_) => drop(stage.send(Cue::Unreadable(peer))),
            _ => {}
        });
        match viewer {
            Ok(viewer) => {
                let viewer = Arc::new(viewer);
                exhibits.insert(peer, Exhibit { watching, viewer });
                drop(exhibits);
                link.send(&Control::Watch(Some(watching)));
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
            link.send(&Control::Watch(Some(exhibit.watching)));
        }
    }

    /// Tells somebody whether the user wants to hear what they show.
    pub(crate) fn set_hearing(&self, link: &Link, hears: bool) {
        let peer = link.peer();
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&peer)
            && exhibit.watching.hears != hears
        {
            exhibit.watching.hears = hears;
            link.send(&Control::Watch(Some(exhibit.watching)));
            if !hears {
                // The pieces are counted from the beginning again later.
                self.audio.remove(Track::Show(who(peer)));
            }
        }
    }

    /// Does not watch what somebody shows any more.
    pub(crate) fn look_away(&self, peer: PeerId, link: Option<&Link>) {
        if self.gallery.exhibits().remove(&peer).is_some() {
            self.audio.remove(Track::Show(who(peer)));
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
        let was_showing = self.others.remove(&peer).is_some();
        let was_watched = self.gallery.exhibits().remove(&peer).is_some();
        if was_watched {
            self.audio.remove(Track::Show(who(peer)));
        }
        let was_watching = self
            .own
            .as_ref()
            .is_some_and(|own| own.audience.seats().remove(&peer).is_some());
        if was_watching {
            self.tune();
        }
        if was_showing || was_watched || was_watching {
            self.announce();
        }
    }

    /// Tells the interface how things are.
    fn announce(&self) {
        let sorted = |mut peers: Vec<PeerId>| {
            peers.sort_unstable();
            peers
        };
        let audience = self.own.as_ref().map_or_else(Vec::new, |own| {
            sorted(own.audience.seats().keys().copied().collect())
        });
        let mut others: Vec<_> = self.others.iter().map(|(p, show)| (*p, *show)).collect();
        others.sort_unstable_by_key(|(peer, show)| (show.since, *peer));
        let exhibits = self.gallery.exhibits();
        let watched = others
            .iter()
            .filter_map(|(peer, _)| Some((*peer, Arc::clone(&exhibits.get(peer)?.viewer))))
            .collect();
        drop(exhibits);
        let shows = Shows {
            own: self.own(),
            audience,
            others,
            watched,
        };
        // The interface may already be gone while quitting.
        drop(self.events.send(Event::Shows(Box::new(shows))));
    }
}

/// The layer for somebody whose connection has this share of the room that the
/// best one has.
fn arrange(layer: usize, share: f64) -> usize {
    match layer {
        0 if share < FAR_BEHIND => 1,
        1 if share > CLOSE => 0,
        _ => layer,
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

    #[test]
    fn whoever_is_far_behind_gets_lighter_pictures() {
        assert_eq!(arrange(0, 0.9), 0);
        assert_eq!(arrange(0, 0.4), 0);
        assert_eq!(arrange(0, 0.2), 1);
        // Nobody goes back and forth.
        assert_eq!(arrange(1, 0.4), 1);
        assert_eq!(arrange(1, 0.6), 0);
    }
}
