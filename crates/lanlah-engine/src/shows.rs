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

use lanlah_audio::{Audio, Origin, Packet, Shape, Soundtrack, Track, Trouble, Weight};
use lanlah_net::{Director, Link, Parcel, Part, Place, Seat, View};
use lanlah_video::{
    Arrival, Fidelity, Format, Formats, Makings, Order, Shot, Size, Studio, StudioEvent, Target,
    VideoError, Viewer, ViewerEvent, known_formats,
};
use lanlah_wire::control::{Control, Show, Watching};
use lanlah_wire::id::PeerId;
use lanlah_wire::show::{Caption, Codec, Codecs};
use lanlah_wire::sound::Source;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::route::{Route, who};
use crate::{Event, settings};

/// How often the director looks at the connections.
pub(crate) const REHEARSAL: Duration = Duration::from_millis(100);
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
struct Guest {
    route: Route,
    watching: Watching,
    place: Place,
}

/// Everybody who watches what the user shows.
struct Audience {
    show: u32,
    seats: Mutex<HashMap<PeerId, Guest>>,
}

impl Audience {
    fn seats(&self) -> MutexGuard<'_, HashMap<PeerId, Guest>> {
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
            if !seat.watching.sees() || !seat.place.takes(picture.layer, picture.is_start) {
                continue;
            }
            let parcel = Parcel {
                label: label.clone(),
                content: picture.data.clone(),
            };
            let link = &seat.route.link;
            link.send_picture(self.show, parcel, picture.is_start);
        }
    }

    /// Sends a piece of the sound to everybody who wants to hear it and gets this weight.
    fn play(&self, weight: Weight, packet: &Packet) {
        let seats = self.seats();
        for seat in seats.values().filter(|seat| seat.watching.hears) {
            seat.route.send(Source::Show(self.show), weight, packet);
        }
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
    director: Director<PeerId>,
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

/// Everybody who shows something to the user, by who they are. Pictures go
/// straight from the network to their viewer.
#[derive(Default)]
struct Gallery(Mutex<HashMap<PeerId, Exhibit>>);

/// A show that the user watches.
struct Exhibit {
    /// How it is watched while somebody looks.
    watching: Watching,
    /// Whether whoever shows it knows that there may be nobody who looks.
    is_understood: bool,
    /// What they were told last.
    told: Option<Watching>,
    viewer: Arc<Viewer>,
}

impl Exhibit {
    /// Tells whoever shows it what is needed of it now, unless they know. Nobody needs
    /// pictures that nobody looks at if it `pauses` then.
    fn tell(&mut self, link: &Link, pauses: bool) {
        let is_pausing = pauses && self.is_understood && self.viewer.is_unseen();
        let watching = if is_pausing {
            self.watching.unseen()
        } else {
            self.watching
        };
        if self.told.replace(watching) != Some(watching) {
            link.send(&Control::Watch(Some(watching)));
        }
    }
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
    /// Whether pictures should stay away while nobody looks at them.
    pauses: bool,
    gallery: Arc<Gallery>,
    others: HashMap<PeerId, Show>,
}

impl Theatre {
    pub(crate) fn new(
        events: mpsc::UnboundedSender<Event>,
        stage: mpsc::UnboundedSender<Cue>,
        bell: Bell,
        audio: Arc<Audio>,
        settings: &settings::Show,
    ) -> Self {
        Self {
            events,
            stage,
            bell,
            audio,
            sound: settings.to_sound(),
            pauses: settings.pause_unseen,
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
            director: Director::default(),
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
            own.audience.seats().values().for_each(|s| s.route.look());
        }
    }

    /// What the sound of the user's show looks like at best, if somebody hears it.
    pub(crate) fn sound(&self, peer: PeerId) -> Option<Shape> {
        let own = self.own.as_ref().filter(|own| own.show.has_sound)?;
        let hears = |seat: &Guest| seat.watching.hears;
        own.audience.seats().get(&peer).filter(|seat| hears(seat))?;
        self.sound.map(Soundtrack::shape)
    }

    /// Whether somebody was sent any of that sound since this was asked for last.
    pub(crate) fn was_heard(&self, peer: PeerId) -> bool {
        self.own.as_ref().is_some_and(|own| {
            let seats = own.audience.seats();
            seats.get(&peer).is_some_and(|seat| seat.route.was_used())
        })
    }

    /// Changes how heavy that sound is for somebody, and whether they get everything twice.
    pub(crate) fn serve(&self, peer: PeerId, weight: Weight, is_doubled: bool) {
        if let Some(own) = &self.own
            && let Some(seat) = own.audience.seats().get(&peer)
        {
            seat.route.serve(weight, is_doubled);
        }
    }

    /// Makes packets of all weights that somebody needs, and no others.
    pub(crate) fn offer(&self) {
        if let Some(own) = &self.own
            && let Some(soundtrack) = &own.soundtrack
        {
            let seats = own.audience.seats();
            let hearing = seats.values().filter(|seat| seat.watching.hears);
            soundtrack.serve(hearing.map(|seat| seat.route.wanted()).collect());
        }
    }

    /// Somebody wants to watch what the user shows, or does not any more.
    pub(crate) fn seat(&mut self, link: &Link, watching: Option<Watching>) {
        let Some(own) = &mut self.own else {
            return;
        };
        let peer = link.peer();
        let mut seats = own.audience.seats();
        let is_same = |seat: &&mut Guest| seat.route.link.id() == link.id();
        let known = seats.get_mut(&peer).filter(is_same);
        let (is_change, is_glance) = match (
            watching.filter(|watching| watching.show == own.show.id),
            known,
        ) {
            (Some(watching), Some(seat)) => {
                let before = std::mem::replace(&mut seat.watching, watching);
                if before.sees() && !watching.sees() {
                    link.clear_pictures(own.show.id);
                    // Whoever comes back knows none of the pictures in between.
                    seat.place.restart();
                }
                (false, before.sees() != watching.sees())
            }
            (Some(watching), None) => {
                let seat = Guest {
                    route: Route::new(link.clone()),
                    watching,
                    place: Place::new(Instant::now().into_std()),
                };
                seats.insert(peer, seat);
                (true, true)
            }
            (None, _) => {
                let is_gone = seats.remove(&peer).is_some_and(|seat| {
                    seat.route.link.clear_pictures(own.show.id);
                    true
                });
                (is_gone, is_gone)
            }
        };
        drop(seats);
        self.tune();
        if is_glance {
            self.direct();
        }
        if is_change {
            self.announce();
        }
    }

    /// Somebody has missed pictures.
    pub(crate) fn refresh(&mut self, peer: PeerId, show: u32) {
        if let Some(own) = self.own.as_mut().filter(|own| own.show.id == show)
            && let Some(seat) = own.audience.seats().get_mut(&peer)
        {
            seat.place.restart();
        }
    }

    /// Whether the director has something to do, because somebody can see it.
    pub(crate) fn is_watched(&self) -> bool {
        self.own.as_ref().is_some_and(|own| {
            let seats = own.audience.seats();
            seats.values().any(|seat| seat.watching.sees())
        })
    }

    /// Whether files have to hold back for something that is shown. Others may watch what
    /// somebody shows, so it does not matter whether the user does.
    pub(crate) fn needs_room(&self) -> bool {
        self.is_watched() || !self.others.is_empty()
    }

    /// Looks at everybody who can see it and decides what they get from now on.
    pub(crate) fn direct(&mut self) {
        let Some(own) = &mut self.own else {
            return;
        };
        let mut seats = own.audience.seats();
        let mut everybody: Vec<_> = seats
            .iter_mut()
            .filter(|(_, seat)| seat.watching.sees())
            .map(|(peer, seat)| {
                let link = &seat.route.link;
                let view = View {
                    rate: link.rate(),
                    backlog: link.backlog(),
                };
                if view.is_hopeless() {
                    link.clear_pictures(own.show.id);
                }
                Seat {
                    who: *peer,
                    place: &mut seat.place,
                    view,
                    part: Part::Whole,
                }
            })
            .collect();
        let now = Instant::now().into_std();
        let most = f64::from(own.studio.most());
        let cuts = own.director.direct(now, None, &mut everybody, most);
        for (layer, cut) in cuts.into_iter().enumerate() {
            let Some(cut) = cut else {
                own.studio.order(layer, None);
                continue;
            };
            let watching = seats.values().filter(|seat| seat.place.layer() == layer);
            let watching: Vec<_> = watching
                .map(|seat| seat.watching)
                .filter(Watching::sees)
                .collect();
            let side = |side: fn(&Watching) -> u16| {
                let sides = watching.iter().map(side);
                sides.max().map_or(0, u32::from)
            };
            let known = watching.iter().map(|watching| formats(watching.codecs));
            let order = Order {
                bits: cut.bits as u32,
                room: Size::new(side(|w| w.width), side(|w| w.height)),
                formats: known.reduce(Formats::shared).unwrap_or_default(),
            };
            own.studio.order(layer, Some(order));
            if cut.is_start {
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
        if let Some(exhibit) = exhibits.get_mut(&peer) {
            if show.is_some_and(|show| show.id == exhibit.watching.show) {
                // They have forgotten who watches, for instance because the
                // connection is a new one.
                exhibit.told = None;
                exhibit.tell(link, self.pauses);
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
    /// whether the user wants to hear it. Not everybody `is_understood` who says that they
    /// cannot see it.
    pub(crate) fn watch(&self, link: &Link, room: Size, hears: bool, is_understood: bool) {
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
            exhibit.tell(link, self.pauses);
            return;
        }
        let (bell, stage) = (self.bell.clone(), self.stage.clone());
        let (answer, id) = (link.clone(), show.id);
        let viewer = Viewer::open(move |event| match event {
            ViewerEvent::Painted => (bell.0)(),
            ViewerEvent::Lost => answer.send(&Control::Refresh(id)),
            // The engine may already be gone while quitting.
            ViewerEvent::Unseen | ViewerEvent::Seen => drop(stage.send(Cue::Glance(peer))),
            ViewerEvent::Broken(_) => drop(stage.send(Cue::Unreadable(peer))),
            _ => {}
        });
        match viewer {
            Ok(viewer) => {
                let mut exhibit = Exhibit {
                    watching,
                    is_understood,
                    told: None,
                    viewer: Arc::new(viewer),
                };
                exhibit.tell(link, self.pauses);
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
            exhibit.tell(link, self.pauses);
        }
    }

    /// Changes whether pictures stay away while nobody looks at them. Everybody whose show
    /// the user watches has to [hear about it](Self::glance).
    pub(crate) const fn set_pausing(&mut self, pauses: bool) {
        self.pauses = pauses;
    }

    /// Tells somebody whether anybody looks at the pictures of what they show, unless they
    /// know.
    pub(crate) fn glance(&self, link: &Link) {
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&link.peer()) {
            exhibit.tell(link, self.pauses);
        }
    }

    /// Tells somebody whether the user wants to hear what they show.
    pub(crate) fn set_hearing(&self, link: &Link, hears: bool) {
        let peer = link.peer();
        if let Some(exhibit) = self.gallery.exhibits().get_mut(&peer)
            && exhibit.watching.hears != hears
        {
            exhibit.watching.hears = hears;
            exhibit.tell(link, self.pauses);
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
            makings: self.own.as_ref().map(|own| own.studio.makings()),
            others,
            watched,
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
