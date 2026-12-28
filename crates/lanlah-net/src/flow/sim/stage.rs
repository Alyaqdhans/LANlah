//! Streams in the simulated network: whoever shows something, and everybody who watches.
//!
//! Pictures have a size and nothing else. They go straight to everybody, or in pieces that those
//! who watch hand to each other. What somebody sees counts, in the right order, and not what
//! has arrived.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use bytes::Bytes;
use quinn_proto::{ConnectionHandle, Dir, StreamId};

use super::super::pacer::{LEAN, Pacer};
use super::super::probe::Probe;
use super::super::{Backlog, Cut, Director, Fresh, LAYERS, Part, Place, Reach, Seat, View, Waste};
use super::{Flow, HEAD, Load, Net, PICTURE, What};

/// How often the director of a stream looks at everybody who watches, and how often if they hand
/// something on.
const REHEARSAL: Duration = Duration::from_millis(100);
const REHEARSAL_SHARED: Duration = Duration::from_millis(50);
/// Whoever has not said anything for so long is not there any more.
const SILENT: Duration = Duration::from_millis(250);
/// Bytes that are written on a picture, and on a piece of one.
const CAPTION: usize = 26;
const SLIP: usize = 113;
/// Pictures that whoever shows them can send again.
const PAST: u32 = 60;
/// A piece is lost if so many later pictures are complete. Whoever misses one looks after this
/// time, and then again and again.
const LATER: usize = 8;
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// Whoever has not seen anything new for so long needs a fresh start.
const STILL: Duration = Duration::from_millis(700);
/// The place of what goes straight to everybody, among up to 32 pieces.
const STRAIGHT: usize = 63;

/// What somebody who watches can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in super::super) enum Kind {
    /// Only knows whole pictures.
    Old,
    /// The same, over a line that nobody else has to share.
    Near,
    /// Puts pieces together, but does not hand any on.
    Idle,
    /// Hands pieces on.
    Hands,
}

/// Something large that is sent for a stream.
#[derive(Clone, Debug)]
pub(super) struct Parcel {
    show: usize,
    picture: Picture,
    what: Piece,
}

/// A picture.
#[derive(Clone, Copy, Debug)]
struct Picture {
    layer: usize,
    number: u32,
    is_start: bool,
    /// The picture on which it builds, and whether nothing builds on this one.
    base: Option<u32>,
    is_spare: bool,
    made: Instant,
    size: usize,
    /// Whether some of it goes straight to everybody, and how many pieces of the rest are needed.
    has_straight: bool,
    pieces: usize,
}

/// What a parcel is.
#[derive(Clone, Copy, Debug)]
enum Piece {
    /// A whole picture.
    Whole,
    /// One piece of it, and whether whoever gets it hands it on.
    Part {
        place: usize,
        size: usize,
        goes_on: bool,
    },
    /// Somebody misses these pieces.
    Missing(u64),
}

/// A picture that arrives in pieces.
#[derive(Debug, Default)]
struct Puzzle {
    /// Nothing until some of it is there.
    picture: Option<Picture>,
    has: u64,
    /// Whether somebody has asked for the rest.
    is_asked: bool,
}

impl Puzzle {
    /// Whether everything is there. Any piece can take the place of another one.
    fn is_complete(&self) -> bool {
        self.picture.is_some_and(|picture| {
            let straight = 1 << STRAIGHT;
            let has_straight = !picture.has_straight || self.has & straight != 0;
            let pieces = (self.has & !straight).count_ones() as usize;
            self.has == u64::MAX || has_straight && pieces >= picture.pieces
        })
    }
}

/// What somebody sees of a stream.
#[derive(Debug)]
struct Screen {
    /// The picture that comes next. Nothing if only a start helps.
    next: Option<(usize, u32)>,
    /// The last one that was not spare.
    anchor: Option<u32>,
    puzzles: BTreeMap<(usize, u32), Puzzle>,
    /// When the last picture was made, and when it was seen.
    made: Option<Instant>,
    seen: Instant,
    lates: Vec<Duration>,
    /// When pictures were made, and when they could be seen.
    times: Vec<(Instant, Instant)>,
    still: Duration,
}

impl Screen {
    const fn new(now: Instant) -> Self {
        Self {
            next: None,
            anchor: None,
            puzzles: BTreeMap::new(),
            made: None,
            seen: now,
            lates: Vec::new(),
            times: Vec::new(),
            still: Duration::ZERO,
        }
    }

    /// The picture that can be shown now.
    fn ready(&self) -> Option<(usize, u32)> {
        let is_start = |puzzle: &Puzzle| puzzle.picture.is_some_and(|picture| picture.is_start);
        let mut starts = self.puzzles.iter().rev();
        let start = starts.find(|(_, puzzle)| puzzle.is_complete() && is_start(puzzle));
        if let Some((place, _)) = start {
            // Everything before it is pointless.
            return Some(*place);
        }
        let next = self.next?;
        let builds = |puzzle: &Puzzle| puzzle.picture.is_some_and(|it| it.base == self.anchor);
        let mut puzzles = self.puzzles.range(next..(next.0 + 1, 0));
        let found = puzzles.find(|(_, puzzle)| puzzle.is_complete() && builds(puzzle));
        found.map(|(place, _)| *place)
    }

    /// Shows everything that can be shown.
    fn show(&mut self, now: Instant, since: Instant) {
        while let Some((layer, number)) = self.ready() {
            let puzzle = self.puzzles.remove(&(layer, number));
            let picture = puzzle.and_then(|puzzle| puzzle.picture);
            let picture = picture.expect("it is complete");
            if !picture.is_spare {
                self.anchor = Some(number);
            }
            let made = picture.made;
            self.puzzles
                .retain(|place, _| place.0 == layer && place.1 > number);
            self.next = Some((layer, number + 1));
            self.made = Some(made);
            self.still = self.still.max(now - self.seen);
            self.seen = now;
            if made >= since {
                self.lates.push(now - made);
                self.times.push((made, now));
            }
        }
    }
}

/// Somebody who watches.
#[derive(Debug)]
struct Viewer {
    host: usize,
    kind: Kind,
    /// The way to them.
    flow: usize,
    place: Place,
    screen: Screen,
    /// For how long they hold everything back.
    wait: Duration,
    /// What they said last about their ways to the others, and when.
    report: Option<(Instant, Reach<usize>)>,
}

/// Somebody shows something.
#[derive(Debug)]
pub(super) struct Show {
    director: Director<usize>,
    /// The most bits per second.
    most: f64,
    from: usize,
    viewers: Vec<Viewer>,
    /// What the layers look like.
    cuts: [Option<Cut>; LAYERS],
    /// Pictures of every layer so far, the last one that was not spare, and how large the last
    /// start was.
    numbers: [u32; LAYERS],
    anchors: [Option<u32>; LAYERS],
    fresh: [usize; LAYERS],
    /// How small the encoder can make a start and other pictures.
    least: (usize, usize),
    /// The ways from one who watches to another one, and to whoever shows it.
    ways: BTreeMap<(usize, usize), usize>,
    /// Pictures that can be sent again.
    past: BTreeMap<(usize, u32), Picture>,
    /// How many bits per second it had, all looks together, and how many looks.
    bits: (f64, u32),
    /// How often a piece took another way, and how often only a fresh start helped.
    repaired: usize,
    restarts: usize,
}

impl Show {
    pub(super) fn forget(&mut self, now: Instant) {
        (self.bits, self.repaired, self.restarts) = ((0.0, 0), 0, 0);
        for viewer in &mut self.viewers {
            viewer.screen.lates.clear();
            viewer.screen.times.clear();
            viewer.screen.still = Duration::ZERO;
            viewer.screen.seen = now;
        }
    }

    fn viewer(&mut self, host: usize) -> Option<&mut Viewer> {
        self.viewers.iter_mut().find(|viewer| viewer.host == host)
    }

    /// How many times larger a picture is that shows something new. Whoever waits lets it take
    /// its time.
    fn growth(&self) -> f64 {
        let waits = self.viewers.iter().map(|viewer| viewer.wait);
        let wait = waits.min().unwrap_or_default().as_secs_f64();
        6.0_f64.max(0.6 * wait / PICTURE.as_secs_f64())
    }

    /// Everybody who gets a picture of a layer. Returns the way to them, whether what still
    /// waits for them is of no use then, whether they can do without it, and whether they get it
    /// in pieces.
    fn takers(
        &mut self,
        now: Instant,
        (layer, base): (usize, Option<u32>),
        size: usize,
        circle: &[usize],
        is_spare: bool,
    ) -> Vec<(usize, Option<bool>, bool, bool)> {
        let bits = self.cuts[layer].map_or(0.0, |cut| cut.bits);
        let viewers = self.viewers.iter_mut();
        let viewers = viewers.filter(|viewer| viewer.place.layer() == layer);
        let takers = viewers.map(|viewer| {
            let takes = viewer.place.takes(now, layer, base);
            let can_skip = is_spare && viewer.kind > Kind::Old;
            let has_pieces = circle.contains(&viewer.host);
            if takes == Some(true) {
                let parts = if has_pieces { circle.len() } else { 1 };
                viewer.place.weigh(size / parts, bits / parts as f64);
            }
            (viewer.flow, takes, can_skip, has_pieces)
        });
        takers.collect()
    }
}

/// Somebody finds out how much they can send.
#[derive(Debug)]
pub(super) struct Trial {
    from: usize,
    to: Vec<usize>,
    probe: Probe,
    /// What has not arrived completely, how many bytes that is, and how long a single packet
    /// takes there and back.
    left: Vec<(ConnectionHandle, StreamId, usize, Duration)>,
    /// The size of everything that has arrived, and how much longer it needed.
    parts: Vec<(usize, Duration)>,
    began: Instant,
    result: Option<f64>,
}

/// How a stream went for somebody who watches.
#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Seen {
    /// How many milliseconds late half of the pictures were at most, and 99 % of them.
    pub(in super::super) usual: f64,
    pub(in super::super) late: f64,
    /// The longest time without a new one, in milliseconds.
    pub(in super::super) still: f64,
    /// Pictures per second.
    pub(in super::super) rate: f64,
}

impl Net {
    /// Starts a stream that others watch who only know whole pictures, and returns the ways to
    /// them.
    pub(in super::super) fn stream(
        &mut self,
        from: usize,
        viewers: &[usize],
        most: f64,
    ) -> Vec<usize> {
        let viewers: Vec<_> = viewers.iter().map(|host| (*host, Kind::Old)).collect();
        self.share(from, &viewers, most)
    }

    /// Starts a stream that others watch, and returns the ways to them.
    pub(in super::super) fn share(
        &mut self,
        from: usize,
        viewers: &[(usize, Kind)],
        most: f64,
    ) -> Vec<usize> {
        let show = self.shows.len();
        self.shows.push(Show {
            director: Director::default(),
            most: most * 1e6,
            from,
            viewers: Vec::new(),
            cuts: [None; LAYERS],
            numbers: [0; LAYERS],
            anchors: [None; LAYERS],
            fresh: [0; LAYERS],
            least: (0, 0),
            ways: BTreeMap::new(),
            past: BTreeMap::new(),
            bits: (0.0, 0),
            repaired: 0,
            restarts: 0,
        });
        self.begin_show();
        let viewers = viewers.iter();
        let flows = viewers.map(|(host, kind)| self.seat(show, *host, *kind));
        let flows = flows.collect();
        self.plan(self.now, What::Rehearsal(show));
        // Nobody starts at exactly the same time.
        let wait = PICTURE.mul_f64(self.random.share());
        self.plan(self.now + wait, What::Picture(show));
        flows
    }

    /// The encoder of a stream cannot make a start smaller than this, nor any other picture.
    pub(in super::super) fn set_least(&mut self, show: usize, start: usize, other: usize) {
        self.shows[show].least = (start, other);
    }

    /// Somebody who only knows whole pictures begins to watch a stream. Returns the way to them.
    pub(in super::super) fn watch(&mut self, show: usize, viewer: usize) -> usize {
        self.join(show, viewer, Kind::Old)
    }

    /// Somebody begins to watch a stream. Returns the way to them.
    pub(in super::super) fn join(&mut self, show: usize, host: usize, kind: Kind) -> usize {
        let flow = self.seat(show, host, kind);
        self.direct(show);
        flow
    }

    fn seat(&mut self, show: usize, host: usize, kind: Kind) -> usize {
        let from = self.shows[show].from;
        let flow = self.add(from, host, Load::Stream);
        let others: Vec<_> = self.shows[show]
            .viewers
            .iter()
            .map(|other| other.host)
            .collect();
        for other in others {
            for (from, to) in [(host, other), (other, host)] {
                let way = self.add(from, to, Load::Handed);
                self.shows[show].ways.insert((from, to), way);
            }
        }
        let question = self.add(host, from, Load::Question);
        self.shows[show].ways.insert((host, from), question);
        self.shows[show].viewers.push(Viewer {
            host,
            kind,
            flow,
            place: Place::new(self.now),
            screen: Screen::new(self.now),
            wait: Duration::ZERO,
            report: None,
        });
        flow
    }

    /// Somebody does not watch a stream any more.
    pub(in super::super) fn part(&mut self, show: usize, host: usize) {
        self.shows[show]
            .viewers
            .retain(|viewer| viewer.host != host);
        self.direct(show);
    }

    /// Two people do not want to have anything to do with each other.
    pub(in super::super) fn separate(&mut self, one: usize, other: usize) {
        self.apart.push((one, other));
    }

    /// Switches a computer off, without a word to anybody.
    pub(in super::super) fn switch_off(&mut self, host: usize) {
        self.gone.push(host);
    }

    /// The layer whose pictures are sent on this way.
    pub(in super::super) fn layer(&self, flow: usize) -> usize {
        let viewers = self.shows.iter().flat_map(|show| &show.viewers);
        let mut viewers = viewers.filter(|viewer| viewer.flow == flow);
        viewers.next().expect("it is a stream").place.layer()
    }

    /// How a stream went for everybody who watches.
    pub(in super::super) fn seen(&self, show: usize) -> Vec<Seen> {
        let time = self.now - self.since;
        let viewers = self.shows[show].viewers.iter();
        let seen = viewers.map(|Viewer { screen, .. }| {
            let mut lates = screen.lates.clone();
            lates.sort_unstable();
            let late = |share: f64| {
                let place = (lates.len() as f64 * share) as usize;
                let late = lates.get(place.min(lates.len().saturating_sub(1)));
                late.map_or(f64::INFINITY, |late| late.as_secs_f64() * 1000.0)
            };
            let still = screen.still.max(self.now - screen.seen);
            Seen {
                usual: late(0.5),
                late: late(0.99),
                still: still.as_secs_f64() * 1000.0,
                rate: lates.len() as f64 / time.as_secs_f64(),
            }
        });
        seen.collect()
    }

    /// Everybody who watches a stream holds it back for so long.
    pub(in super::super) fn hold(&mut self, show: usize, wait: Duration) {
        for viewer in &mut self.shows[show].viewers {
            viewer.wait = wait;
        }
    }

    /// How many seconds a stream has stood still, and how often, for the first one who watches.
    pub(in super::super) fn stalls(&self, show: usize) -> (f64, usize) {
        let Viewer { screen, wait, .. } = &self.shows[show].viewers[0];
        let least = screen
            .times
            .iter()
            .map(|(made, seen)| *seen - *made)
            .min()
            .unwrap_or_default();
        let shown = screen
            .times
            .iter()
            .map(|(made, seen)| (*made, (*made + least + *wait).max(*seen)));
        let shown: Vec<_> = shown.collect();
        let gaps = shown
            .windows(2)
            .map(|pair| (pair[1].1 - pair[0].1).saturating_sub(pair[1].0 - pair[0].0));
        let gaps = gaps.filter(|gap| *gap > Duration::from_millis(60));
        gaps.fold((0.0, 0), |(sum, count), gap| {
            (sum + gap.as_secs_f64(), count + 1)
        })
    }

    /// Megabits per second that a stream had on average.
    pub(in super::super) fn bits(&self, show: usize) -> f64 {
        let (bits, looks) = self.shows[show].bits;
        bits / f64::from(looks.max(1)) / 1e6
    }

    /// How often a piece took another way, and how often only a fresh start helped somebody.
    pub(in super::super) fn trouble(&self, show: usize) -> (usize, usize) {
        (self.shows[show].repaired, self.shows[show].restarts)
    }

    /// The director of a stream looks at everybody, and plans when to do that again.
    pub(super) fn rehearse(&mut self, show: usize) {
        self.direct(show);
        let viewers = &self.shows[show].viewers;
        let is_shared = viewers.iter().any(|viewer| viewer.kind == Kind::Hands);
        let pause = if is_shared {
            REHEARSAL_SHARED
        } else {
            REHEARSAL
        };
        self.plan(self.now + pause, What::Rehearsal(show));
    }

    /// How the way from somebody to somebody else is doing.
    fn view(&self, from: usize, to: usize, flow: usize) -> View {
        let handle = self.handle(from, to).expect("they are connected");
        let meter = self.hosts[from].peers[&handle].meter.as_ref();
        let figures = meter.expect("streams only know this style").gauge().read();
        let waiting = &self.flows[flow].waiting;
        let since = waiting.front().map_or(self.now, |first| first.2);
        let first = waiting.iter().take_while(|other| other.2 == since);
        View {
            rate: figures.average_rate(),
            backlog: Backlog {
                bytes: waiting.iter().map(|(_, left, _)| left).sum(),
                first: first.map(|(_, left, _)| left).sum(),
                age: self.now - since,
            },
            wait: Duration::ZERO,
        }
    }

    /// Whether there is room for something that nobody needs.
    fn has_room(&self, flow: usize, is_piece: bool) -> bool {
        let Flow { from, to, .. } = self.flows[flow];
        self.view(from, to, flow).backlog.has_room(is_piece)
    }

    /// Forgets what waits on a way and is of no use any more.
    fn throw_away(&mut self, flow: usize, waste: Waste) {
        let stays = match waste {
            Waste::Nothing => return,
            Waste::Rest(sent) => Some(sent),
            Waste::Everything(_) => None,
        };
        let Flow { from, to, .. } = self.flows[flow];
        let handle = self.handle(from, to).expect("they are connected");
        let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
        self.flows[flow].drop_waiting(&mut peer.connection, stays);
    }

    /// How large a start is for somebody who watches, or their share of it if they hand it on.
    fn fresh(&self, show: usize, host: usize) -> usize {
        let show = &self.shows[show];
        let circle = show.director.circle();
        let viewer = show.viewers.iter().find(|viewer| viewer.host == host);
        let layer = viewer.map_or(0, |viewer| viewer.place.layer());
        if layer == 0 && show.director.is_sharing() && circle.contains(&host) {
            show.fresh[0] / circle.len()
        } else {
            show.fresh[layer]
        }
    }

    /// Everybody who hands something on says how their ways to the others are.
    fn report(&mut self, number: usize) {
        let viewers = &self.shows[number].viewers;
        let hosts: Vec<_> = viewers
            .iter()
            .map(|viewer| (viewer.host, viewer.kind))
            .collect();
        for (place, (from, kind)) in hosts.iter().enumerate() {
            if *kind != Kind::Hands || self.gone.contains(from) {
                continue;
            }
            let others = hosts.iter().filter(|(to, _)| {
                let is_apart = |pair: &(usize, usize)| [(*from, *to), (*to, *from)].contains(pair);
                to != from && !self.apart.iter().any(is_apart)
            });
            let ways: Vec<_> = others
                .map(|(to, _)| (*to, self.shows[number].ways[&(*from, *to)]))
                .collect();
            let mut views = Vec::with_capacity(ways.len());
            for (to, way) in ways {
                let mut view = self.view(*from, to, way);
                if view.is_hopeless(self.fresh(number, *from)) {
                    // Whatever has begun to leave gets there.
                    let first = self.flows[way].waiting.front();
                    let first = first.map_or(self.now, |first| first.2);
                    self.throw_away(way, Waste::Rest(first));
                }
                // What waits in the network counts as well.
                view.backlog.age += self.queue(*from, to);
                views.push((to, view));
            }
            let free = self.hosts[*from].upload.free(number);
            let reach = Reach { free, ways: views };
            self.shows[number].viewers[place].report = Some((self.now, reach));
        }
    }

    /// How long packets wait in the network.
    fn queue(&self, from: usize, to: usize) -> Duration {
        let handle = self.handle(from, to).expect("they are connected");
        let meter = self.hosts[from].peers[&handle].meter.as_ref();
        meter
            .expect("streams only know this style")
            .gauge()
            .read()
            .queue
    }

    /// Looks at everybody who watches a stream, and decides what they get.
    fn direct(&mut self, number: usize) {
        let now = self.now;
        let from = self.shows[number].from;
        let viewers = self.shows[number].viewers.iter();
        let ways: Vec<_> = viewers.map(|viewer| (viewer.host, viewer.flow)).collect();
        let views = ways.into_iter().enumerate().map(|(place, (host, flow))| {
            let mut view = self.view(from, host, flow);
            let fresh = self.fresh(number, host);
            let viewer = &mut self.shows[number].viewers[place];
            view.wait = viewer.wait;
            let waste = viewer.place.look(now, &view, fresh);
            if waste != Waste::Nothing {
                viewer.place.lose([]);
                self.throw_away(flow, waste);
            }
            view
        });
        let views: Vec<_> = views.collect();
        let show = &mut self.shows[number];
        let seats = show
            .viewers
            .iter_mut()
            .zip(views)
            .map(|(viewer, view)| Seat {
                who: viewer.host,
                is_modest: viewer.kind > Kind::Old,
                place: &mut viewer.place,
                view,
                part: match viewer.kind {
                    Kind::Near => Part::Near,
                    Kind::Old => Part::Whole,
                    Kind::Idle => Part::Pieces(None),
                    Kind::Hands => {
                        let report = viewer.report.as_ref();
                        let report = report.filter(|report| now - report.0 < SILENT);
                        Part::Pieces(report.map(|report| report.1.clone()))
                    }
                },
            });
        let known = self.hosts[from].upload.known();
        let mut seats: Vec<_> = seats.collect();
        let cuts = show
            .director
            .direct(now, known, &mut seats, show.most, [None; LAYERS]);
        show.bits.0 += cuts[0].map_or(0.0, |cut| cut.bits);
        show.bits.1 += 1;
        // A start that was asked for before may still have to be made.
        for (cut, before) in show.cuts.iter_mut().zip(cuts) {
            let is_waiting = cut.is_some_and(|cut| cut.fresh == Fresh::Start);
            *cut = before;
            if let Some(cut) = cut.as_mut().filter(|_| is_waiting) {
                cut.fresh = Fresh::Start;
            }
        }
        // What they say now is known next time.
        self.report(number);
        self.repair(number);
        self.review(number);
    }

    /// Sends pieces on another way that got stuck.
    fn repair(&mut self, number: usize) {
        let show = &mut self.shows[number];
        for stuck in show.director.repair(self.now) {
            let show = &mut self.shows[number];
            let Some(picture) = show.past.get(&(0, stuck.picture)).copied() else {
                continue;
            };
            show.repaired += 1;
            let what = Piece::Part {
                place: stuck.place,
                size: picture.size.div_ceil(picture.pieces.max(1)),
                goes_on: true,
            };
            if let Some(flow) = show.viewer(stuck.hand).map(|viewer| viewer.flow) {
                self.deliver(flow, number, picture, what, false);
            }
        }
    }

    /// Encodes the next picture of every layer of a stream and sends it to everybody.
    pub(super) fn picture(&mut self, number: usize) {
        let now = self.now;
        self.plan(now + PICTURE, What::Picture(number));
        for layer in 0..LAYERS {
            let show = &mut self.shows[number];
            let Some(cut) = &mut show.cuts[layer] else {
                continue;
            };
            let is_start = std::mem::take(&mut cut.fresh) == Fresh::Start;
            let count = show.numbers[layer];
            show.numbers[layer] += 1;
            // Pictures differ in size, and now and then everything looks different.
            let is_new = count % 300 == 299;
            let was_spare = show.anchors[layer] != count.checked_sub(1);
            let is_spare = cut.has_spares && !is_start && !is_new && !was_spare;
            let share = 0.5 + self.random.share();
            let mut size = cut.bits / 8.0 * PICTURE.as_secs_f64() * share;
            if is_start || is_new {
                size *= show.growth();
            } else if cut.has_spares {
                // Those on which others build are larger.
                size *= if is_spare { 0.7 } else { 1.3 };
            }
            // Nobody can do anything with those that come before the first start.
            let anchor = show.anchors[layer].unwrap_or(count.wrapping_sub(1));
            let base = (!is_start).then_some(anchor);
            if !is_spare {
                show.anchors[layer] = Some(count);
            }
            let least = if is_start || is_new {
                show.least.0
            } else {
                show.least.1
            };
            let size = (size as usize).max(HEAD + 1).max(least);
            if is_start {
                show.fresh[layer] = size;
            }
            let circle = if layer == 0 {
                show.director.circle().to_vec()
            } else {
                Vec::new()
            };
            let takers = show.takers(now, (layer, base), size, &circle, is_spare);
            let deal = (!circle.is_empty()).then(|| show.director.deal(now, count, size));
            let deal = deal.filter(|deal| deal.pieces > 0);
            let picture = Picture {
                layer,
                number: count,
                is_start,
                base,
                is_spare,
                made: now,
                size,
                has_straight: deal.as_ref().is_some_and(|deal| deal.straight > 0),
                pieces: deal.as_ref().map_or(0, |deal| deal.pieces),
            };
            show.past.insert((layer, count), picture);
            show.past
                .retain(|(other, old), _| *other != layer || *old + PAST > count);
            // Those who get nothing of it but the piece that they hand on, and need it.
            let mut clears_with_piece = Vec::new();
            for (flow, takes, can_skip, has_pieces) in takers {
                if can_skip && !self.has_room(flow, has_pieces) {
                    continue;
                }
                self.flows[flow].sent += 1;
                let Some(clears) = takes else {
                    continue;
                };
                match &deal {
                    Some(deal) if has_pieces => {
                        if deal.straight > 0 {
                            let what = Piece::Part {
                                place: STRAIGHT,
                                size: deal.straight,
                                goes_on: false,
                            };
                            self.deliver(flow, number, picture, what, clears);
                        } else if clears {
                            clears_with_piece.push(flow);
                        }
                    }
                    _ => self.deliver(flow, number, picture, Piece::Whole, clears),
                }
            }
            let Some(deal) = deal else { continue };
            for (place, (hand, size)) in deal.hands.into_iter().enumerate() {
                let what = Piece::Part {
                    place,
                    size,
                    goes_on: true,
                };
                if let Some(flow) = self.shows[number].viewer(hand).map(|viewer| viewer.flow) {
                    let first = clears_with_piece.iter().position(|other| *other == flow);
                    let clears = first.map(|place| clears_with_piece.swap_remove(place));
                    self.deliver(flow, number, picture, what, clears.is_some());
                }
            }
        }
    }

    /// Sends something of a stream to somebody. A picture that `clears` the way does not need
    /// anything that is still waiting.
    fn deliver(&mut self, way: usize, show: usize, picture: Picture, what: Piece, clears: bool) {
        let Flow { from, to, .. } = self.flows[way];
        if self.gone.contains(&from) || self.gone.contains(&to) {
            return;
        }
        self.parcels.push(Parcel {
            show,
            picture,
            what,
        });
        let mut head = self.head(way);
        head[12..].copy_from_slice(&(self.parcels.len() as u32).to_le_bytes());
        let handle = self.handle(from, to).expect("they are connected");
        let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
        let flow = &mut self.flows[way];
        if clears {
            flow.drop_waiting(&mut peer.connection, None);
        }
        let role = (self.shows[show].from != from).then_some(show);
        let size = match what {
            Piece::Whole => picture.size + CAPTION,
            Piece::Part { size, .. } => size + SLIP,
            Piece::Missing(_) => unreachable!("nobody sends that in a stream"),
        };
        let Some(id) = peer.connection.streams().open(Dir::Uni) else {
            flow.skipped += 1;
            return;
        };
        let mut stream = peer.connection.send_stream(id);
        // Older pictures go first.
        let priority = i32::MAX - flow.number;
        stream.set_priority(priority).expect("it is open");
        stream.write(&head).expect("there is space");
        flow.number += 1;
        let left = size.max(HEAD + 1) - HEAD;
        flow.waiting.push_back((id, left, self.now));
        self.hosts[from]
            .upload
            .spend(role, size + size.div_ceil(1400) * 60);
        self.drive(from, handle);
    }

    /// Something of a stream has arrived.
    pub(super) fn take(&mut self, way: usize, parcel: usize) {
        let Flow { from, to, .. } = self.flows[way];
        let Parcel {
            show,
            picture,
            what,
        } = self.parcels[parcel].clone();
        let (place, piece) = match what {
            Piece::Missing(pieces) => return self.answer(show, from, picture.number, pieces),
            Piece::Whole => (None, None),
            Piece::Part {
                place,
                size,
                goes_on,
            } => (Some(place), goes_on.then_some(size)),
        };
        if let Some((place, size)) = place.zip(piece) {
            let circle = self.shows[show].director.circle().iter();
            let circle = circle.filter(|other| **other != to);
            let ways: Vec<_> = circle.map(|other| (to, *other)).collect();
            for way in ways {
                let what = Piece::Part {
                    place,
                    size,
                    goes_on: false,
                };
                let way = self.shows[show].ways[&way];
                if !picture.is_spare || self.has_room(way, true) {
                    self.deliver(way, show, picture, what, false);
                }
            }
        }
        let (now, since) = (self.now, self.since);
        let Some(viewer) = self.shows[show].viewer(to) else {
            return;
        };
        let screen = &mut viewer.screen;
        if screen.made.is_some_and(|made| picture.made <= made) {
            return;
        }
        let key = (picture.layer, picture.number);
        // Everything between what was seen last and this one is missing.
        let first = screen.next.filter(|next| next.0 == key.0 && next.1 < key.1);
        let mut unknown = Vec::new();
        for number in first.map_or(key.1, |next| next.1)..=key.1 {
            screen.puzzles.entry((key.0, number)).or_insert_with(|| {
                unknown.push(number);
                Puzzle::default()
            });
        }
        let puzzle = screen.puzzles.get_mut(&key).expect("it is there");
        puzzle.picture = Some(picture);
        puzzle.has |= place.map_or(u64::MAX, |place| 1 << place);
        screen.show(now, since);
        if picture.layer == 0 && viewer.kind >= Kind::Idle {
            for number in unknown {
                self.plan(now + LOOK_AGAIN, What::Check(show, to, number));
            }
        }
    }

    /// Somebody who watches a stream looks whether a picture is complete by now.
    pub(super) fn check(&mut self, show: usize, host: usize, number: u32) {
        let now = self.now;
        if self.gone.contains(&host) {
            return;
        }
        let Some(viewer) = self.shows[show].viewer(host) else {
            return;
        };
        let screen = &mut viewer.screen;
        let is_done = |puzzle: &Puzzle| {
            let is_spare = puzzle.picture.is_some_and(|picture| picture.is_spare);
            puzzle.is_complete() || puzzle.is_asked || is_spare
        };
        if screen.puzzles.get(&(0, number)).is_none_or(is_done) {
            return;
        }
        if now - screen.seen > STILL {
            screen.puzzles.clear();
            screen.next = None;
            screen.seen = now;
            viewer.place.miss(viewer.place.layer(), []);
            self.shows[show].restarts += 1;
            return;
        }
        let later = screen.puzzles.range((0, number + 1)..);
        let later = later.filter(|(_, puzzle)| puzzle.is_complete()).count();
        let puzzle = screen.puzzles.get_mut(&(0, number)).expect("it is there");
        let Some(picture) = puzzle.picture.filter(|_| later >= LATER) else {
            // As long as nothing else gets through either, it is only late.
            self.plan(now + LOOK_AGAIN, What::Check(show, host, number));
            return;
        };
        puzzle.is_asked = true;
        let missing = !puzzle.has & ((1 << (picture.pieces + 1)) - 1);
        let from = self.shows[show].from;
        let way = self.shows[show].ways[&(host, from)];
        self.parcels.push(Parcel {
            show,
            picture,
            what: Piece::Missing(missing),
        });
        let mut data = self.head(way).to_vec();
        data[12..].copy_from_slice(&(self.parcels.len() as u32).to_le_bytes());
        data.resize(40, 0);
        let handle = self.handle(host, from).expect("they are connected");
        let peer = self.hosts[host].peers.get_mut(&handle).expect("it exists");
        let sent = peer.connection.datagrams().send(data.into(), true);
        sent.expect("it is small");
        self.drive(host, handle);
    }

    /// Somebody misses some pieces of a picture.
    fn answer(&mut self, show: usize, host: usize, number: u32, pieces: u64) {
        let show = &mut self.shows[show];
        if show.viewer(host).is_some() {
            let places = (0..STRAIGHT).filter(|place| pieces & (1 << place) != 0);
            places.for_each(|place| show.director.miss(number, place));
        }
    }

    /// Whoever shows a stream and everybody who hands it on look after their lines.
    fn review(&mut self, number: usize) {
        let show = &self.shows[number];
        let needs_help = show.director.needs_help();
        let hands = show
            .viewers
            .iter()
            .filter(|viewer| viewer.kind == Kind::Hands);
        let hosts = [show.from]
            .into_iter()
            .chain(hands.map(|viewer| viewer.host));
        for (turn, host) in hosts.collect::<Vec<_>>().into_iter().enumerate() {
            let show = &self.shows[number];
            let is_own = host == show.from;
            let is_wanted = if is_own {
                needs_help
            } else {
                show.director.is_wanted()
            };
            let viewers = show.viewers.iter();
            let others = viewers.filter(|other| other.host != host && other.kind != Kind::Near);
            let others: Vec<_> = others.map(|other| other.host).collect();
            let mut ages: Vec<_> = others.iter().map(|to| self.age(host, *to)).collect();
            ages.sort_unstable();
            let age = ages.get(ages.len() / 2).copied().unwrap_or_default();
            let upload = &mut self.hosts[host].upload;
            upload.look(self.now);
            if let Some(probe) = upload.review(self.now, is_wanted, turn, age)
                && !self.gone.contains(&host)
            {
                self.try_out(host, &others, probe);
            }
        }
    }

    /// How long the oldest thing has been waiting that somebody sends to somebody else.
    fn age(&self, from: usize, to: usize) -> Duration {
        let flows = self.flows.iter();
        let flows = flows.filter(|flow| flow.from == from && flow.to == to);
        let oldest = flows.filter_map(|flow| Some(flow.waiting.front()?.2)).min();
        oldest.map_or(Duration::ZERO, |oldest| self.now - oldest)
    }

    /// Somebody finds out how much they can send to all of these together. Returns the number of
    /// the trial.
    pub(in super::super) fn probe(&mut self, from: usize, to: &[usize]) -> usize {
        self.try_out(from, to, Probe::default())
    }

    fn try_out(&mut self, from: usize, to: &[usize], probe: Probe) -> usize {
        self.trials.push(Trial {
            from,
            to: to.to_vec(),
            probe,
            left: Vec::new(),
            parts: Vec::new(),
            began: self.now,
            result: None,
        });
        self.block(self.trials.len() - 1);
        self.trials.len() - 1
    }

    /// Megabits per second that were found out.
    pub(in super::super) fn result(&self, trial: usize) -> Option<f64> {
        self.trials[trial].result.map(|rate| rate * 8.0 / 1e6)
    }

    /// Sends the next block.
    fn block(&mut self, number: usize) {
        let trial = &mut self.trials[number];
        let packets = trial.probe.packets().div_ceil(trial.to.len());
        (trial.left, trial.parts) = (Vec::new(), Vec::new());
        trial.began = self.now;
        let (from, to) = (trial.from, trial.to.clone());
        for other in to {
            let handle = self.handle(from, other).expect("they are connected");
            let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
            let meter = peer.meter.as_ref().expect("streams only know this style");
            let shortest = meter.gauge().read().shortest;
            let packet = peer.connection.datagrams().max_size().unwrap_or(1200) - 16;
            let Some(id) = peer.connection.streams().open(Dir::Uni) else {
                continue;
            };
            let mut stream = peer.connection.send_stream(id);
            stream.set_priority(-5).expect("it is open");
            // Nobody looks at what is in it.
            let data = Bytes::from(vec![0xff; packets * packet]);
            stream.write_chunks(&mut [data]).expect("there is space");
            stream.finish().expect("it is open");
            let trial = &mut self.trials[number];
            trial
                .left
                .push((handle, id, packets * (packet + 60), shortest));
        }
        if let Some(pacer) = &mut self.hosts[from].pacer {
            // Pictures make way for it.
            pacer.spend(self.trials[number].left.iter().map(|left| left.2).sum());
        }
        let handles = self.trials[number].left.iter().map(|left| left.0);
        for handle in handles.collect::<Vec<_>>() {
            self.drive(from, handle);
        }
    }

    /// Something has arrived completely.
    pub(super) fn finish(&mut self, host: usize, handle: ConnectionHandle, id: StreamId) {
        let now = self.now;
        let place = |trial: &Trial| {
            let mut left = trial.left.iter();
            let place = left.position(|left| (left.0, left.1) == (handle, id));
            place.filter(|_| trial.from == host)
        };
        let mut trials = self.trials.iter().enumerate();
        let found = trials.find_map(|(number, trial)| Some((number, place(trial)?)));
        let Some((number, place)) = found else {
            return;
        };
        let trial = &mut self.trials[number];
        let (_, _, bytes, shortest) = trial.left.swap_remove(place);
        let longer = (now - trial.began).saturating_sub(shortest);
        trial.parts.push((bytes, longer));
        if !trial.left.is_empty() {
            return;
        }
        let Some(rate) = trial.probe.note(&mut trial.parts) else {
            return self.block(number);
        };
        trial.result = Some(rate);
        let host = &mut self.hosts[host];
        let believed = host.upload.found(now, rate);
        match &mut host.pacer {
            Some(pacer) => pacer.set(LEAN * believed),
            None => host.pacer = Some(Pacer::new(now, LEAN * believed)),
        }
    }
}
