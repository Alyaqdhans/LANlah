//! What the user watches.
//!
//! Pictures go straight from the network to their viewer. If they come in pieces, they are put
//! together on the way there, and what comes from whoever shows it is handed on to all others.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use lanlah_audio::{Audio, Track};
use lanlah_net::{Link, Parcel};
use lanlah_video::{Arrival, Format, Size, Viewer};
use lanlah_wire::control::{Circle, Control, Help, MAX_CIRCLE, Show, Style, Watching, Way};
use lanlah_wire::id::{PeerId, Stub};
use lanlah_wire::piece::Slip;
use lanlah_wire::show::Caption;

use super::calm::Calm;
use super::lag::Lag;
use super::passing::Passing;
use super::supply::{Need, middle, on_the_line};
use super::table::Table;
use super::{codec, lane, pace};
use crate::route::who;

/// Without any pieces for so long, those who hand them on only say now and then what they can
/// do.
const IDLE: Duration = Duration::from_secs(1);
const SELDOM: Duration = Duration::from_millis(500);
/// Timers are not exact.
const EARLY: Duration = Duration::from_millis(10);

/// Those who watch the same show, as long as they help each other.
struct Ring {
    /// The list of them, and its number. So many of them get pieces.
    round: u32,
    peers: Vec<Stub>,
    count: usize,
    /// Whether more would be of use.
    is_wanted: bool,
    /// The ways to all of them, and whether they need the line of the user. There is none to
    /// the user, and to whoever is not connected.
    ways: Vec<Option<(Link, bool)>>,
    /// Bytes that needed the line since somebody asked.
    spent: usize,
    /// How large the last piece of a picture was that builds on nothing.
    fresh: usize,
    /// When there was something to hand on at last, and when somebody was told what the user
    /// can do.
    used: Option<Instant>,
    said: Option<Instant>,
}

impl Ring {
    /// Finds the ways to everybody among those who take part in the same voice. If the user
    /// allows only so much, that `is_limited`, and every way needs a part of it.
    fn connect(&mut self, companions: &[Link], is_limited: bool) {
        let find = |stub: &Stub| {
            let mut companions = companions.iter();
            let link = companions.find(|link| link.peer().stub() == *stub)?;
            Some((link.clone(), is_limited || !link.is_near()))
        };
        self.ways.clear();
        self.ways.extend(self.peers.iter().map(find));
    }

    /// The ways to those who get pieces.
    fn others(&self) -> impl Iterator<Item = &(Link, bool)> {
        self.ways.iter().take(self.count).flatten()
    }

    /// Bytes per second that the user can send to all others together, if so many of their line
    /// are free. Whoever is near does not need any of it.
    fn strength(&self, free: f64) -> f64 {
        let far = self.others().filter(|(_, is_far)| *is_far).count();
        if far == 0 {
            self.others().map(|(link, _)| link.rate()).sum()
        } else {
            free * self.others().count() as f64 / far as f64
        }
    }

    /// Hands a piece on to all others. Returns how many bytes that are.
    fn hand_on(&mut self, lane: u64, slip: Slip, content: &Bytes) -> usize {
        let now = Instant::now();
        self.used = Some(now);
        let Caption { base, is_spare, .. } = slip.cutting.caption;
        let label = slip.handed_on().encode();
        let size = label.len() + content.len();
        if base.is_none() {
            self.fresh = size;
        }
        let mut sum = 0;
        for (link, is_far) in self.ways.iter().take(self.count).flatten() {
            if is_spare && !link.backlog().has_room(true) {
                continue;
            }
            sum += size;
            if *is_far {
                self.spent += on_the_line(size);
            }
            let parcel = Parcel {
                label: label.clone(),
                content: content.clone(),
            };
            link.send_picture(lane, parcel, now, false);
        }
        sum
    }

    /// Whether it is time to say again what the user can do.
    fn is_due(&self, now: Instant) -> bool {
        let passed = |since: Instant| now.saturating_duration_since(since);
        let pause = if self.used.is_some_and(|used| passed(used) < IDLE) {
            pace(self.peers.len())
        } else {
            SELDOM
        };
        self.said.is_none_or(|said| passed(said) + EARLY >= pause)
    }

    /// How the way to somebody is doing.
    fn way(link: &Link) -> Way {
        let view = link.view();
        // What waits in the network counts as well.
        let age = view.backlog.age + link.quality().queue;
        Way {
            rate: view.rate as u64,
            waiting: u32::try_from(view.backlog.bytes).unwrap_or(u32::MAX),
            age: u16::try_from(age.as_millis()).unwrap_or(u16::MAX),
        }
    }
}

/// A show that the user watches.
pub(super) struct Exhibit {
    pub(super) show: Show,
    /// The connection to whoever shows it.
    pub(super) link: Link,
    /// How it is watched while somebody looks.
    pub(super) watching: Watching,
    /// Whether whoever shows it knows that there may be nobody who looks.
    pub(super) is_understood: bool,
    /// What they were told last.
    pub(super) told: Option<Watching>,
    pub(super) viewer: Arc<Viewer>,
    table: Table,
    ring: Option<Ring>,
    /// How much later pictures arrive than sound.
    lag: Lag,
    /// How soon the user wants to see it, and for how long it is held back because of that.
    pub(super) style: Style,
    calm: Calm,
    /// Whether whoever shows it wants to know that, and how many milliseconds they know of.
    knows_calm: bool,
    patience: u16,
    pub(super) passing: Passing,
}

/// When something is held back for less than this, large pictures still have to hurry.
const PATIENT: Duration = Duration::from_millis(300);
/// How much that has to change before anybody hears of it, in milliseconds.
const STEP: u16 = 200;
/// Nobody notices when words are heard so much before their pictures are seen.
const UNNOTICED: Duration = Duration::from_millis(50);

impl Exhibit {
    /// Not everybody who shows something `knows_calm`.
    pub(super) fn new(
        show: Show,
        link: Link,
        watching: Watching,
        viewer: Viewer,
        style: Style,
        knows_calm: bool,
    ) -> Self {
        Self {
            show,
            link,
            watching,
            style,
            calm: Calm::new(Instant::now()),
            knows_calm,
            patience: 0,
            is_understood: false,
            told: None,
            viewer: Arc::new(viewer),
            table: Table::default(),
            ring: None,
            lag: Lag::new(Instant::now()),
            passing: Passing::default(),
        }
    }

    fn lane(&self) -> u64 {
        lane(self.link.peer().stub(), self.show.id)
    }

    /// Holds it back for as long as that is of use. `is_talked` says whether anybody has said
    /// something lately, apart from whoever shows it. Their voice waits as well, so that words
    /// and pictures belong together.
    pub(super) fn relax(&mut self, audio: &Audio, is_talked: bool) {
        let Some(hold) = self.calm.look(Instant::now(), self.style, is_talked) else {
            return;
        };
        self.viewer.hold(hold);
        self.lag.set_hold(hold);
        let voice = Some(hold).filter(|hold| *hold >= UNNOTICED);
        let track = Track::Voice(who(self.link.peer()));
        audio.hold(track, voice.unwrap_or_default());
        let patience = Some(hold).filter(|hold| *hold >= PATIENT);
        let patience = patience.map_or(0, |hold| hold.as_millis() as u16);
        let is_new =
            patience.abs_diff(self.patience) >= STEP || (patience == 0) != (self.patience == 0);
        if self.knows_calm && is_new {
            self.patience = patience;
            self.tell_patience();
        }
    }

    /// Tells whoever shows it for how long it is held back.
    pub(super) fn tell_patience(&self) {
        if self.knows_calm {
            let (show, wait) = (self.show.id, self.patience);
            self.link.send(&Control::Patience { show, wait });
        }
    }

    /// Tells whoever shows it what is needed of it now, unless they know. Nobody needs
    /// pictures that nobody looks at if it `pauses` then.
    pub(super) fn tell(&mut self, pauses: bool) {
        let is_pausing = pauses && self.is_understood && self.viewer.is_unseen();
        let watching = if is_pausing {
            self.watching.unseen()
        } else {
            self.watching
        };
        if self.told.replace(watching) != Some(watching) {
            self.link.send(&Control::Watch(Some(watching)));
        }
    }

    /// Takes in who else watches it and hands pieces on. `companions` are the connections to
    /// everybody in the same voice.
    pub(super) fn gather(&mut self, circle: Circle, companions: &[Link], is_limited: bool) {
        if circle.peers.is_empty() {
            self.ring = None;
            return;
        }
        let mut peers = circle.peers;
        peers.truncate(MAX_CIRCLE);
        // Nobody gets anything twice, no matter what the list says.
        let mut known = BTreeSet::from([self.link.peer().stub()]);
        if !peers.iter().all(|peer| known.insert(*peer)) {
            tracing::debug!("a list of people makes no sense");
            self.ring = None;
            return;
        }
        let before = self.ring.take();
        let mut ring = Ring {
            round: circle.round,
            count: usize::from(circle.count).min(peers.len()),
            is_wanted: circle.is_wanted,
            peers,
            ways: Vec::new(),
            spent: before.as_ref().map_or(0, |ring| ring.spent),
            fresh: before.as_ref().map_or(0, |ring| ring.fresh),
            used: before.and_then(|ring| ring.used),
            said: None,
        };
        ring.connect(companions, is_limited);
        self.ring = Some(ring);
    }

    /// Forgets what waits for others, if it will never catch up.
    fn drop_late(&self) {
        let Some(ring) = &self.ring else {
            return;
        };
        let ways = ring.ways.iter().flatten();
        for (link, _) in ways.filter(|(link, _)| link.view().is_hopeless(ring.fresh)) {
            link.trim_pictures(self.lane());
        }
    }

    /// Tells whoever shows it what the user can do for the others, if it is time for that. So
    /// many bytes per second of the line are `free` for it, unless the user does not want to
    /// help.
    pub(super) fn help(&mut self, companions: &[Link], is_limited: bool, free: Option<f64>) {
        self.drop_late();
        let Some(ring) = &mut self.ring else {
            return;
        };
        ring.connect(companions, is_limited);
        let now = Instant::now();
        if !ring.is_due(now) {
            return;
        }
        ring.said = Some(now);
        let ways = ring.ways.iter();
        let ways = ways.map(|way| way.as_ref().map(|(link, _)| Ring::way(link)));
        self.link.send(&Control::Help(Help {
            show: self.show.id,
            round: ring.round,
            free: free.map_or(0, |free| ring.strength(free) as u64),
            ways: ways.collect(),
        }));
    }

    /// Bytes that needed the line since this was asked for last.
    pub(super) fn spent(&mut self) -> usize {
        let ring = self.ring.as_mut();
        ring.map_or(0, |ring| std::mem::take(&mut ring.spent))
    }

    /// Whether those who watch it help each other.
    pub(super) const fn has_ring(&self) -> bool {
        self.ring.is_some()
    }

    /// What it needs of the line of the user, whose name on the list is this.
    pub(super) fn need(&self, me: Stub) -> Option<Need> {
        let ring = self.ring.as_ref()?;
        let place = ring.peers.iter().position(|peer| *peer == me);
        let ways = ring.ways.iter().flatten().filter(|(_, is_far)| *is_far);
        let links: Vec<_> = ways.map(|(link, _)| link.clone()).collect();
        (!links.is_empty()).then(|| Need {
            // Whoever shows it goes first.
            turn: 1 + place.unwrap_or(ring.peers.len()),
            is_wanted: ring.is_wanted,
            age: middle(links.iter().map(|link| link.backlog().age)),
            links,
        })
    }

    /// Hands a complete picture to the viewer.
    fn hang(&mut self, caption: Caption, data: Bytes, is_pieced: bool) {
        let time = Duration::from_micros(caption.time);
        self.lag.picture(Instant::now(), time);
        self.calm.picture(Instant::now(), time);
        let known = |format: &Format| codec(*format) == caption.codec;
        let Some(format) = Format::ALL.into_iter().find(known) else {
            return;
        };
        self.viewer.receive(Arrival {
            layer: caption.layer,
            number: caption.number,
            base: caption.base,
            is_kept: caption.is_kept,
            is_spare: caption.is_spare,
            time,
            size: Size::new(caption.width.into(), caption.height.into()),
            format,
            data,
            is_pieced,
            trip: self.link.quality().round_trip,
        });
    }

    /// Takes a piece of a picture from somebody. Whatever comes straight from whoever shows it
    /// goes on to all others.
    fn take(&mut self, me: PeerId, from: PeerId, slip: Slip, content: Bytes) {
        self.passing.note(from, content.len(), Some(0));
        let lane = self.lane();
        if let Some(ring) = &mut self.ring
            && slip.goes_on
            && from == self.link.peer()
        {
            let handed = ring.hand_on(lane, slip, &content);
            self.passing.note(me, 0, Some(handed));
        }
        let now = Instant::now();
        if let Some(picture) = self.table.take(now, &slip, content) {
            self.hang(slip.cutting.caption, picture, true);
        }
        if let Some((picture, pieces)) = self.table.missing(now) {
            let show = self.show.id;
            self.link.send(&Control::Miss {
                show,
                picture,
                pieces,
            });
        }
    }
}

/// Everybody who shows something to the user, by who they are.
pub(super) struct Gallery {
    me: PeerId,
    audio: Arc<Audio>,
    exhibits: Mutex<HashMap<PeerId, Exhibit>>,
}

impl Gallery {
    pub(super) fn new(me: PeerId, audio: Arc<Audio>) -> Self {
        Self {
            me,
            audio,
            exhibits: Mutex::default(),
        }
    }

    pub(super) fn exhibits(&self) -> MutexGuard<'_, HashMap<PeerId, Exhibit>> {
        self.exhibits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the user wants to hear what somebody shows, of which a piece has arrived that
    /// was made at this `time`.
    pub(super) fn hears(&self, peer: PeerId, show: u32, time: u32) -> bool {
        let mut exhibits = self.exhibits();
        let hears = |exhibit: &&mut Exhibit| exhibit.show.id == show && exhibit.watching.hears;
        let Some(exhibit) = exhibits.get_mut(&peer).filter(hears) else {
            return false;
        };
        let now = Instant::now();
        exhibit.lag.sound(now, time);
        if let Some(wait) = exhibit.lag.look(now) {
            exhibit.passing.note_wait(wait);
            self.audio.hold(Track::Show(who(peer)), wait);
        }
        true
    }

    /// Takes something that somebody has sent. Returns whether it was what it claims to be.
    pub(super) fn receive(&self, from: PeerId, parcel: Parcel) -> bool {
        let Parcel { label, content } = parcel;
        // Pictures that nobody has asked for are not even looked at.
        if let Some(caption) = Caption::decode(label.clone()) {
            if let Some(exhibit) = self.exhibits().get_mut(&from)
                && exhibit.show.id == caption.show
            {
                exhibit.passing.note(from, content.len(), None);
                if caption.layer == 0 {
                    exhibit.table.note(&caption);
                }
                exhibit.hang(caption, content, false);
            }
            return true;
        }
        let Some(slip) = Slip::decode(label) else {
            // Something that a later version sends.
            return true;
        };
        let show = slip.cutting.caption.show;
        let found = self.exhibits().iter().find_map(|(peer, exhibit)| {
            let is_it = peer.stub() == slip.owner && exhibit.show.id == show;
            is_it.then_some((*peer, exhibit.show))
        });
        let Some((owner, show)) = found else {
            return true;
        };
        if owner != from && !slip.is_genuine(&owner, &show, &content) {
            return false;
        }
        if let Some(exhibit) = self.exhibits().get_mut(&owner)
            && exhibit.show.id == show.id
        {
            exhibit.take(self.me, from, slip, content);
        }
        true
    }
}
