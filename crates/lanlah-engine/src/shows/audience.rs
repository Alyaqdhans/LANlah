//! Everybody who watches what the user shows.
//!
//! A picture goes from the thread that encodes straight to the connections of everybody who
//! watches. When the line of the user is not enough for that, everybody gets another piece of it
//! and hands it to all others. The [`Director`] decides who gets what, and this does it.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lanlah_audio::{Packet, Weight};
use lanlah_net::{
    Backlog, Director, Fresh, LAYERS, Link, Parcel, Part, Place, REMAINS, Reach, Seat, View, Waste,
};
use lanlah_video::{Formats, Order, Shot, Size};
use lanlah_wire::control::{Circle, Control, Help, MAX_CIRCLE, Show, Watching};
use lanlah_wire::id::PeerId;
use lanlah_wire::identity::Identity;
use lanlah_wire::piece::{Cut, Slip};
use lanlah_wire::show::Caption;
use lanlah_wire::sound::Source;

use super::passing::Passing;
use super::supply::{Need, middle, on_the_line};
use super::{codec, formats, lane, pace};
use crate::route::Route;

/// Pictures that can be handed over once more.
const PAST: usize = 60;
/// Whoever got a piece and has not said anything for so long is not there any more. The time
/// that packets need comes on top of that, and how often they should say something.
const SILENT: Duration = Duration::from_millis(200);
/// What somebody can do is worth nothing any more after this time.
const STALE: Duration = Duration::from_secs(2);
/// For how long more would be of use at least, so that not everybody is told again and again.
const CALM: Duration = Duration::from_secs(2);
/// Lists of people that answers can still belong to.
const LISTS: usize = 8;
/// A picture that builds on an older one is so many times smaller than one that builds on
/// nothing, or even smaller than that.
const REPAIR: usize = 4;
/// Nobody holds anything back for longer than this, no matter what they say.
const LONGEST_WAIT: Duration = Duration::from_secs(2);
/// Whoever sees a show in a place up to this width and height only has a small picture of it next
/// to a large one.
const GLANCE: u16 = 480;

/// Somebody who watches what the user shows.
pub(super) struct Guest {
    pub(super) route: Route,
    pub(super) watching: Watching,
    place: Place,
    /// Whether they can put pieces together, go on from an older picture, and do without spare
    /// ones.
    knows_pieces: bool,
    /// Whether what is sent to them needs the line that everybody shares.
    is_far: bool,
    /// Whether the piece that they get has to take the place of everything that still waits,
    /// because nothing goes straight to them.
    clears: bool,
    /// For how long they hold everything back.
    wait: Duration,
    /// What they can do for the others, and when they said so.
    help: Option<(Instant, Reach<PeerId>)>,
    /// When they got the first piece since then.
    given: Option<Instant>,
    /// The number of the list of people that they know, or 0 for none.
    told: u32,
}

impl Guest {
    pub(super) fn new(link: Link, watching: Watching, knows_pieces: bool) -> Self {
        Self {
            route: Route::new(link),
            watching,
            place: Place::new(Instant::now()),
            knows_pieces,
            is_far: false,
            clears: false,
            wait: Duration::ZERO,
            help: None,
            given: None,
            told: 0,
        }
    }

    /// The pictures among those that are `kept` which they will have when something else is
    /// forgotten. The newest one comes first.
    fn have(&self, waste: Waste, kept: &[(u32, Instant)]) -> Vec<u32> {
        if !self.knows_pieces {
            return Vec::new();
        }
        let since = self.place.since();
        let kept = kept.iter().rev();
        let kept = kept.filter(|(_, sent)| *sent >= since && waste.leaves(*sent));
        kept.map(|(number, _)| *number).collect()
    }

    /// What they can do for the others, of whom there are so many, unless nothing was heard from
    /// them for a while.
    fn reach(&self, now: Instant, count: usize) -> Option<Reach<PeerId>> {
        let passed = |since: Instant| now.saturating_duration_since(since);
        let trip = self.route.link.quality().round_trip;
        let patience = SILENT + pace(count) + 3 * trip / 2;
        let is_silent = self.given.is_some_and(|since| passed(since) > patience);
        let (said, reach) = self.help.as_ref()?;
        (!is_silent && passed(*said) < STALE).then(|| reach.clone())
    }
}

/// What those who watch were told about each other.
#[derive(Default)]
struct Lists {
    /// The last ones, with their numbers.
    known: VecDeque<(u32, Vec<PeerId>)>,
    count: usize,
    is_wanted: bool,
    /// Until when more would be of use.
    wanted: Option<Instant>,
}

impl Lists {
    fn number(&self) -> u32 {
        self.known.back().map_or(0, |list| list.0)
    }

    fn find(&self, number: u32) -> Option<&[PeerId]> {
        let mut known = self.known.iter();
        known.find(|list| list.0 == number).map(|list| &list.1[..])
    }

    /// Takes in who is there now. So many of them get pieces.
    fn set(&mut self, now: Instant, peers: Vec<PeerId>, count: usize, is_wanted: bool) {
        if is_wanted {
            self.wanted = Some(now + CALM);
        }
        let is_wanted = self.wanted.is_some_and(|until| now < until);
        let is_same = match self.known.back() {
            Some((_, before)) => *before == peers,
            None => peers.is_empty(),
        };
        if is_same && (self.count, self.is_wanted) == (count, is_wanted) {
            return;
        }
        (self.count, self.is_wanted) = (count, is_wanted);
        self.known.push_back((self.number() + 1, peers));
        while self.known.len() > LISTS {
            self.known.pop_front();
        }
    }
}

/// How much of a layer is spare.
#[derive(Default)]
struct Portions {
    /// Bytes of the last pictures, and of those that were spare.
    all: f64,
    spare: f64,
    /// Whether there should be any, and how many others there were since the last one.
    is_wanted: bool,
    others: u32,
}

impl Portions {
    /// How much a picture counts compared to the one after it.
    const FADE: f64 = 0.98;
    /// If there is none among so many pictures, the encoder does not know how to do it.
    const PATIENCE: u32 = 60;

    fn note(&mut self, picture: &Shot) {
        let bytes = picture.data.len() as f64;
        self.all = Self::FADE * self.all + bytes;
        self.spare *= Self::FADE;
        if picture.is_spare {
            self.spare += bytes;
            self.others = 0;
        } else if self.is_wanted {
            self.others = self.others.saturating_add(1);
        }
    }

    /// Which share is left for those who do without spare pictures, if that is known.
    fn share(&self) -> Option<f64> {
        if self.others > Self::PATIENCE {
            return Some(1.0);
        }
        (self.spare > 0.0).then(|| (1.0 - self.spare / self.all).clamp(0.4, 1.0))
    }
}

/// How large pictures of a layer are with which somebody can go on who has missed something.
#[derive(Clone, Copy, Default)]
struct Cures {
    /// The last one that builds on nothing.
    fresh: usize,
    /// The last one that was made for somebody who still had an older one, and whether another
    /// one has been asked for.
    repair: Option<usize>,
    is_asked: bool,
}

impl Cures {
    fn note(&mut self, picture: &Shot, last: Option<u32>) {
        let size = picture.data.len();
        let is_fresh = picture.base.is_none();
        if is_fresh {
            self.fresh = size;
        }
        // When too much has moved, the encoder begins anew instead.
        if self.is_asked && (is_fresh || picture.base != last) {
            (self.repair, self.is_asked) = (Some(size), false);
        }
    }

    /// The size of the next one.
    fn size(&self, can_repair: bool) -> usize {
        if can_repair {
            self.repair.unwrap_or(self.fresh / REPAIR)
        } else {
            self.fresh
        }
    }
}

/// What the thread that encodes and the engine both need.
#[derive(Default)]
struct Hall {
    guests: BTreeMap<PeerId, Guest>,
    director: Director<PeerId>,
    /// The last pictures that were cut into pieces.
    past: VecDeque<Cut>,
    /// The pictures of every layer on which another one can still build, and when they were
    /// sent.
    kept: [Vec<(u32, Instant)>; LAYERS],
    /// The last one of every layer that was not spare.
    lasts: [Option<u32>; LAYERS],
    /// How large what somebody needs who has missed something was at last.
    cures: [Cures; LAYERS],
    /// Bits per second of every layer.
    bits: [f64; LAYERS],
    portions: [Portions; LAYERS],
    lists: Lists,
}

impl Hall {
    /// Notes which pictures the encoder keeps from now on, and how large they are.
    fn keep(&mut self, now: Instant, picture: &Shot) {
        self.portions[picture.layer].note(picture);
        let last = &mut self.lasts[picture.layer];
        self.cures[picture.layer].note(picture, *last);
        if !picture.is_spare {
            *last = Some(picture.number);
        }
        let kept = &mut self.kept[picture.layer];
        kept.retain(|(number, _)| picture.kept.contains(number));
        if picture.kept.contains(&picture.number) {
            kept.push((picture.number, now));
        }
    }
}

/// Everybody who watches what the user shows.
pub(super) struct Audience {
    show: Show,
    identity: Arc<Identity>,
    lane: u64,
    hall: Mutex<Hall>,
    /// Bytes that needed the line since somebody asked.
    spent: AtomicUsize,
    pub(super) passing: Passing,
}

/// The way to somebody.
#[derive(Clone, Copy)]
struct Way<'a> {
    link: &'a Link,
    is_far: bool,
    /// Whether nothing that is still waiting there is of any use.
    clears: bool,
}

/// Somebody who hands a piece on.
struct Hand {
    link: Link,
    clears: bool,
}

/// What every layer of a show has to look like, and what the next picture of it has to build on.
/// Nobody watches those without.
pub(super) type Orders = [Option<(Order, Fresh)>; LAYERS];

impl Audience {
    pub(super) fn new(show: Show, identity: Arc<Identity>) -> Self {
        Self {
            show,
            lane: lane(identity.peer().stub(), show.id),
            identity,
            hall: Mutex::default(),
            spent: AtomicUsize::new(0),
            passing: Passing::default(),
        }
    }

    fn hall(&self) -> MutexGuard<'_, Hall> {
        self.hall.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks at everybody who watches.
    pub(super) fn each<T>(&self, look: impl FnOnce(&mut BTreeMap<PeerId, Guest>) -> T) -> T {
        look(&mut self.hall().guests)
    }

    /// Forgets all pictures for somebody that have not left yet.
    pub(super) fn clear(&self, link: &Link) {
        link.clear_pictures(self.lane);
    }

    /// Bytes that needed the line since this was asked for last.
    pub(super) fn spent(&self) -> usize {
        self.spent.swap(0, Ordering::Relaxed)
    }

    /// Sends something to somebody, who hands it on to so many others if it is a piece.
    fn send(&self, now: Instant, way: Way<'_>, parcel: Parcel, others: Option<usize>) {
        let size = parcel.label.len() + parcel.content.len();
        if way.is_far {
            self.spent.fetch_add(on_the_line(size), Ordering::Relaxed);
        }
        let handed = others.map(|others| others * size);
        self.passing.note(way.link.peer(), size, handed);
        way.link.send_picture(self.lane, parcel, now, way.clears);
    }

    /// Sends a piece to whoever hands it on to so many others. That takes a moment, so nobody
    /// should have to wait for it.
    fn hand(&self, now: Instant, hand: &Hand, cut: &Cut, place: usize, others: usize) {
        if let Some((slip, content)) = cut.piece(place) {
            let label = slip.sign(&self.identity, &self.show, &content).encode();
            let way = Way {
                link: &hand.link,
                is_far: true,
                clears: hand.clears,
            };
            self.send(now, way, Parcel { label, content }, Some(others));
        }
    }

    /// Sends a picture to everybody it was made for.
    pub(super) fn deliver(&self, picture: &Shot) {
        let caption = Caption {
            show: self.show.id,
            number: picture.number,
            layer: picture.layer as u8,
            base: picture.base,
            is_kept: picture.kept.contains(&picture.number),
            is_spare: picture.is_spare,
            time: picture.time.as_micros() as u64,
            width: picture.size.width as u16,
            height: picture.size.height as u16,
            codec: codec(picture.format),
        };
        let now = Instant::now();
        let whole = Parcel {
            label: caption.encode(),
            content: picture.data.clone(),
        };
        let mut hall = self.hall();
        hall.keep(now, picture);
        let Hall {
            guests,
            director,
            past,
            bits,
            ..
        } = &mut *hall;
        let mut hands = Vec::new();
        let cut = (picture.layer == 0 && director.is_sharing()).then(|| {
            let deal = director.deal(now, picture.number, picture.data.len());
            let pieces = deal.hands[..deal.pieces].iter().map(|hand| hand.1);
            hands.extend(deal.hands.iter().map(|hand| hand.0));
            let owner = self.identity.peer().stub();
            Cut::new(owner, caption, picture.data.clone(), pieces)
        });
        let cut = cut.flatten();
        let straight = cut.as_ref().and_then(Cut::straight);
        let straight = straight.map(|(slip, content)| Parcel {
            label: Slip::encode(&slip),
            content,
        });
        let has_pieces = |peer: &PeerId| cut.is_some() && director.circle().contains(peer);
        for (peer, guest) in guests.iter_mut().filter(|(_, guest)| guest.watching.sees()) {
            let clears = guest.place.takes(now, picture.layer, picture.base);
            let Some(clears) = clears else {
                continue;
            };
            let has_pieces = has_pieces(peer);
            if clears {
                let parts = if has_pieces {
                    director.circle().len()
                } else {
                    1
                };
                let size = picture.data.len() / parts;
                let rate = bits[picture.layer] / parts as f64;
                guest.place.weigh(size, rate);
            }
            let parcel = if has_pieces {
                straight.clone()
            } else {
                Some(whole.clone())
            };
            let Some(parcel) = parcel else {
                guest.clears = clears;
                continue;
            };
            let backlog = guest.route.link.backlog();
            if picture.is_spare && guest.knows_pieces && !backlog.has_room(has_pieces) {
                self.passing.note_left_out(*peer);
                continue;
            }
            let way = Way {
                link: &guest.route.link,
                is_far: guest.is_far,
                clears,
            };
            self.send(now, way, parcel, None);
        }
        let Some(cut) = cut else {
            return;
        };
        past.push_back(cut.clone());
        if past.len() > PAST {
            past.pop_front();
        }
        let ways = hands.iter().map(|who| {
            let guest = guests.get_mut(who)?;
            guest.given.get_or_insert(now);
            let clears = std::mem::take(&mut guest.clears);
            let link = guest.route.link.clone();
            Some(Hand { link, clears })
        });
        let ways: Vec<_> = ways.collect();
        let others = director.circle().len().saturating_sub(1);
        drop(hall);
        for (place, hand) in ways.iter().enumerate() {
            if let Some(hand) = hand {
                self.hand(now, hand, &cut, place, others);
            }
        }
    }

    /// Sends a piece of the sound to everybody who wants to hear it and gets this weight.
    pub(super) fn play(&self, weight: Weight, packet: &Packet) {
        let hall = self.hall();
        for guest in hall.guests.values().filter(|guest| guest.watching.hears) {
            guest.route.send(Source::Show(self.show.id), weight, packet);
        }
    }

    pub(super) fn is_heard(&self) -> bool {
        let hall = self.hall();
        hall.guests.values().any(|guest| guest.watching.hears)
    }

    /// Whether anybody can see it.
    pub(super) fn is_seen(&self) -> bool {
        let hall = self.hall();
        hall.guests.values().any(|guest| guest.watching.sees())
    }

    /// Whether those who watch have to help each other.
    pub(super) fn needs_help(&self) -> bool {
        let hall = self.hall();
        hall.director.needs_help()
    }

    /// Somebody wants to watch, or does so in another way. Returns whether they are new, and
    /// whether they see it now and did not before, or the other way round.
    pub(super) fn seat(&self, link: &Link, watching: Watching, knows_pieces: bool) -> (bool, bool) {
        let mut hall = self.hall();
        let peer = link.peer();
        if let Some(guest) = hall.guests.get_mut(&peer)
            && guest.route.link.id() == link.id()
        {
            let before = std::mem::replace(&mut guest.watching, watching);
            if before.sees() && !watching.sees() {
                self.clear(link);
                // Whoever comes back knows none of the pictures in between.
                guest.place.restart();
            }
            return (false, before.sees() != watching.sees());
        }
        let guest = Guest::new(link.clone(), watching, knows_pieces);
        hall.guests.insert(peer, guest);
        (true, true)
    }

    /// Somebody does not watch any more. Returns whether they did.
    pub(super) fn leave(&self, peer: PeerId) -> bool {
        let guest = self.hall().guests.remove(&peer);
        self.passing.forget(peer);
        guest.is_some_and(|guest| {
            self.clear(&guest.route.link);
            true
        })
    }

    /// Somebody has missed pictures.
    pub(super) fn refresh(&self, peer: PeerId) {
        if let Some(guest) = self.hall().guests.get_mut(&peer) {
            guest.place.miss(guest.place.layer(), []);
        }
    }

    /// The same, but they still have older pictures of a layer, the newest one first.
    pub(super) fn repair_for(&self, peer: PeerId, layer: usize, have: &[u32]) {
        if let Some(guest) = self.hall().guests.get_mut(&peer) {
            let have = have.iter().copied().take(REMAINS);
            guest.place.miss(layer, have);
        }
    }

    /// Somebody says for how long they hold everything back.
    pub(super) fn set_patience(&self, peer: PeerId, wait: Duration) {
        if let Some(guest) = self.hall().guests.get_mut(&peer) {
            guest.wait = wait.min(LONGEST_WAIT);
            self.passing.note_hold(peer, guest.wait);
        }
    }

    /// Somebody says what they can do for the others.
    pub(super) fn hear_help(&self, peer: PeerId, help: &Help) {
        let mut hall = self.hall();
        let Hall { guests, lists, .. } = &mut *hall;
        let (Some(guest), Some(peers)) = (guests.get_mut(&peer), lists.find(help.round)) else {
            return;
        };
        let ways = peers.iter().zip(&help.ways).filter_map(|(who, way)| {
            let way = (*way)?;
            let backlog = Backlog {
                bytes: way.waiting as usize,
                age: Duration::from_millis(way.age.into()),
                ..Backlog::default()
            };
            let rate = way.rate as f64;
            let wait = Duration::ZERO;
            Some((
                *who,
                View {
                    rate,
                    backlog,
                    wait,
                },
            ))
        });
        let reach = Reach {
            free: help.free as f64,
            ways: ways.collect(),
        };
        self.passing.note_free(peer, reach.free);
        guest.help = Some((Instant::now(), reach));
        guest.given = None;
    }

    /// Pieces of a picture have not reached somebody.
    pub(super) fn miss(&self, peer: PeerId, picture: u32, pieces: u32) {
        let mut hall = self.hall();
        if !hall.director.circle().contains(&peer) {
            return;
        }
        for place in (0..u32::BITS).filter(|place| pieces & (1 << place) != 0) {
            hall.director.miss(picture, place as usize);
        }
    }

    /// Looks at everybody who can see it, and decides what they get from now on. So many bytes
    /// per second can leave the computer, if that is `known`. While the user allows only so
    /// much, that `is_limited`, and whoever is near needs a part of it as well. Nobody wants
    /// more than `most` bits per second.
    pub(super) fn direct(&self, known: Option<f64>, is_limited: bool, most: f64) -> Orders {
        let now = Instant::now();
        let mut hall = self.hall();
        let Hall {
            guests,
            director,
            kept,
            cures,
            bits,
            portions,
            ..
        } = &mut *hall;
        let (mut circle, count) = (0, guests.len());
        let mut everybody = Vec::with_capacity(count);
        for (peer, guest) in guests.iter_mut().filter(|(_, guest)| guest.watching.sees()) {
            let link = &guest.route.link;
            let mut view = link.view();
            view.wait = guest.wait;
            let layer = guest.place.layer();
            let has_pieces = director.is_sharing() && director.circle().contains(peer);
            let parts = if has_pieces {
                director.circle().len()
            } else {
                1
            };
            let can_repair = guest.knows_pieces && !kept[layer].is_empty();
            let needed = cures[layer].size(can_repair) / parts;
            let waste = guest.place.look(now, &view, needed);
            match waste {
                Waste::Nothing => {}
                Waste::Rest(_) => link.trim_pictures(self.lane),
                Waste::Everything(_) => self.clear(link),
            }
            if waste != Waste::Nothing {
                let have = guest.have(waste, &kept[layer]);
                guest.place.lose(have);
            }
            guest.is_far = is_limited || !link.is_near();
            let part = if !guest.is_far {
                Part::Near
            } else if guest.knows_pieces && circle < MAX_CIRCLE {
                circle += 1;
                Part::Pieces(guest.reach(now, count))
            } else {
                Part::Whole
            };
            everybody.push(Seat {
                who: *peer,
                is_modest: guest.knows_pieces,
                place: &mut guest.place,
                view,
                part,
            });
        }
        let shares = portions.each_ref().map(Portions::share);
        let cuts = director.direct(now, known, &mut everybody, most, shares);
        for (portions, cut) in portions.iter_mut().zip(&cuts) {
            portions.is_wanted = cut.is_some_and(|cut| cut.has_spares);
        }
        let orders = std::array::from_fn(|layer| {
            let cut = cuts[layer]?;
            bits[layer] = cut.bits;
            let watching = guests
                .values()
                .filter(|guest| guest.place.layer() == layer && guest.watching.sees());
            let patience = watching.clone().map(|guest| guest.wait).min();
            let watching: Vec<_> = watching.map(|guest| guest.watching).collect();
            let side = |side: fn(&Watching) -> u16| {
                let sides = watching.iter().map(side);
                sides.max().map_or(0, u32::from)
            };
            // Whoever looks at it closely gets all of it, however large their window is. Otherwise
            // they would change what everybody sees by pulling at it, and older versions do.
            let is_large = |watching: &Watching| watching.width.max(watching.height) > GLANCE;
            let room = if watching.iter().any(is_large) {
                Size::new(u32::MAX, u32::MAX)
            } else {
                Size::new(side(|w| w.width), side(|w| w.height))
            };
            let known = watching.iter().map(|watching| formats(watching.codecs));
            let order = Order {
                bits: cut.bits as u32,
                room,
                formats: known.reduce(Formats::shared).unwrap_or_default(),
                has_spares: cut.has_spares,
                patience: patience.unwrap_or_default(),
            };
            let fresh = match cut.fresh {
                Fresh::Older(have) => {
                    let is_kept = |number: &u32| kept[layer].iter().any(|kept| kept.0 == *number);
                    Fresh::older(have.into_iter().flatten().find(is_kept))
                }
                fresh => fresh,
            };
            cures[layer].is_asked |= matches!(fresh, Fresh::Older(_));
            Some((order, fresh))
        });
        self.introduce(now, &mut hall);
        self.repair(now, hall);
        orders
    }

    /// Tells everybody who can put pieces together about each other, if there is something new.
    fn introduce(&self, now: Instant, hall: &mut Hall) {
        let Hall {
            guests,
            director,
            lists,
            ..
        } = hall;
        let mut peers = Vec::new();
        let mut count = 0;
        if director.needs_help() {
            peers.extend_from_slice(director.circle());
            count = peers.len();
            let others = guests.iter().filter(|(peer, guest)| {
                let joins = guest.is_far && guest.knows_pieces && guest.watching.sees();
                joins && !director.circle().contains(peer)
            });
            peers.extend(others.map(|(peer, _)| *peer));
            peers.truncate(MAX_CIRCLE);
        }
        lists.set(now, peers, count, director.is_wanted());
        let number = lists.number();
        let peers = lists.find(number).unwrap_or_default();
        let stubs: Vec<_> = peers.iter().map(PeerId::stub).collect();
        for (peer, guest) in guests {
            let is_listed = peers.contains(peer);
            let told = if is_listed { number } else { 0 };
            if std::mem::replace(&mut guest.told, told) == told {
                continue;
            }
            guest.route.link.send(&Control::Circle(Circle {
                show: self.show.id,
                round: number,
                peers: if is_listed { stubs.clone() } else { Vec::new() },
                count: lists.count as u16,
                is_wanted: lists.is_wanted,
            }));
        }
    }

    /// Sends pieces on another way that got stuck.
    fn repair(&self, now: Instant, mut hall: MutexGuard<'_, Hall>) {
        let Hall {
            guests,
            director,
            past,
            ..
        } = &mut *hall;
        let mut pieces = Vec::new();
        for stuck in director.repair(now) {
            let is_it = |cut: &&Cut| cut.cutting().caption.number == stuck.picture;
            if let Some(cut) = past.iter().find(is_it)
                && let Some(guest) = guests.get_mut(&stuck.hand)
            {
                guest.given.get_or_insert(now);
                let link = guest.route.link.clone();
                let clears = false;
                pieces.push((Hand { link, clears }, cut.clone(), stuck.place));
            }
        }
        let others = director.circle().len().saturating_sub(1);
        drop(hall);
        for (hand, cut, place) in pieces {
            self.hand(now, &hand, &cut, place, others);
        }
    }

    /// What the show needs of the line, if anything of it goes there.
    pub(super) fn need(&self) -> Option<Need> {
        let hall = self.hall();
        let guests = hall.guests.values();
        let far = guests.filter(|guest| guest.is_far && guest.watching.sees());
        let links: Vec<_> = far.map(|guest| guest.route.link.clone()).collect();
        (links.len() > 1).then(|| Need {
            turn: 0,
            is_wanted: hall.director.needs_help(),
            age: middle(links.iter().map(|link| link.backlog().age)),
            links,
        })
    }
}
