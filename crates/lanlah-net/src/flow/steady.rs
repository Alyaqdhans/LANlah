//! Congestion control that keeps queues short.
//!
//! Every packet that is acknowledged says how long it was on its way. The
//! shortest time ever seen is that of an empty network, and everything above it
//! was spent in queues. [`Steady`] sends as much as keeps that part at a few
//! milliseconds: less when it is longer, more when it is shorter.
//!
//! Several connections over the same uplink, for instance to several viewers of
//! a stream, see the same queue and therefore share it without knowing about
//! each other. Packets that get lost at random, as they do on wireless networks,
//! do not slow anything down.
//!
//! A route can become longer, and a queue can be the work of somebody else. Both
//! look the same: sending less does not help. At first the longer time is taken
//! for what the network needs from now on. When that does not last, there is a
//! rival who fills the queue no matter what, and the only way to keep a share is
//! to do the same for a while.
//!
//! On some networks, every packet takes another time, and that does not change either when less is
//! sent. [`Nature`] finds out how much of it is usual there. Voices should not suffer from that, so
//! it only applies to the packets that are late: if even the quickest one waits, there is a queue.
//!
//! Files get a share of all this. It shrinks as soon as even the quickest packets find
//! a queue, because then it is there all the time and not only behind a picture.
//! Next to a show, a very short one is enough for that.

use std::any::Any;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use quinn_proto::RttEstimator;
use quinn_proto::congestion::{Controller, ControllerFactory};
use tokio::sync::Notify;

use super::UNKNOWN_TRIP;
use super::nature::Nature;
use crate::record::Record;

/// Packets that may always be on their way.
const LEAST: f64 = 3.0;
/// Packets that may be on their way in the beginning.
const INITIAL: f64 = 16.0;
/// The largest window. Nobody can fill more.
const MOST: f64 = 64.0 * 1024.0 * 1024.0;
/// How long packets may wait in queues.
pub(super) const TARGET: f64 = 0.002;
/// A slow network needs longer for every single packet. The time for this many
/// is added.
const TARGET_PACKETS: f64 = 1.5;
/// The longest time packets may wait on purpose.
const TARGET_MOST: f64 = 0.01;
/// A queue of this many seconds is not left alone until the next review.
const ALARMING: f64 = 0.06;
/// Wireless and mobile networks hold packets up now and then, but some of them always
/// get through at once. In a queue, all of them wait. So only this share counts of what
/// the average packet needs longer than the quickest one of a round.
const UNEVEN: f64 = 0.5;
/// Nobody else is blamed for a queue of less than this many seconds. It may be that of
/// others who keep it short as well, and it would become long if everybody did that.
const SUSPICIOUS: f64 = 0.015;
/// A queue is only put down to others if it is this many times as long as the one that next
/// to nothing makes.
const OWN_MOST: f64 = 1.5;
/// They have taken something if less than this share arrives of what did before.
const TAKEN: f64 = 0.7;
/// If next to nothing is sent for this many rounds and the queue is still there, it is
/// theirs in any case.
const STARVING: u32 = 8;
/// The largest delay that is put down to how a network works.
const USUAL_MOST: f64 = 0.03;
/// Files only make use of this share of it. Nobody waits for them the way they do for a picture.
const USUAL_PATIENT: f64 = 0.5;
/// The window is reviewed after a round trip and this many seconds, so that
/// short pauses of a wireless network do not matter.
const ROUND: f64 = 0.02;
/// The shortest time is forgotten after this long, because routes change.
const MEMORY: Duration = Duration::from_secs(10);
/// How long the average rate looks back, in seconds.
const LOOK_BACK: f64 = 0.4;
/// How strongly the window shrinks when the queue is too long.
const YIELD: f64 = 0.7;
/// The smallest share that is left of the window after a single step.
const SHARPEST: f64 = 0.6;
/// How much the window grows in a round while the queue is empty.
const GROWTH: f64 = 0.06;
/// How much faster it grows with every round that went well.
const CONFIDENCE: f64 = 1.3;
/// How much it grows in a round at most.
const GROWTH_MOST: f64 = 0.5;
/// How much it grows in a round at most when only files need more. The seconds that a packet
/// takes there and back are added, because a long way leaves time for few rounds.
const GROWTH_PATIENT: f64 = 0.1;
/// How much more may be on its way than there was before.
const LEAP: f64 = 1.5;
/// Next to a show, files make way as soon as the queue reaches this share of the target.
const TARGET_GENTLE: f64 = 0.25;
/// They also wait as long as most packets did before there were any files, but not longer than this
/// many seconds. On a virtual network, that is most of the time, and not a queue.
const REST_MOST: f64 = 0.008;
/// Whoever has not had a picture that had to wait for so long does not send a show.
const PICTURED: Duration = Duration::from_secs(5);
/// The smallest share of the window that files get.
const PATIENT_LEAST: f64 = 0.1;
/// And the largest one that they begin with again after a break, as others may have taken the
/// room meanwhile.
const PATIENT_AGAIN: f64 = 0.3;
/// How long a rival is taken for granted.
const RIVALRY: Duration = Duration::from_secs(6);
/// If nothing arrives for a while, and then packets that took this much longer than the last
/// ones, everything was held up. In a queue, that grows from packet to packet.
const HELD_UP: Duration = Duration::from_millis(12);
/// At least this share of the silence is what they took longer. In a queue that somebody else fills,
/// it is less.
const SILENCE: f64 = 0.8;
/// Less than this share of lost packets is the noise of a wireless network.
const NOISE: f64 = 0.02;
/// More than this share of lost packets means that there is no room.
const SCARCITY: f64 = 0.05;

/// What a connection can carry at the moment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Figures {
    /// Bytes that may be on their way.
    pub(super) window: f64,
    /// Bytes per second that do not make the queue longer.
    pub(super) rate: f64,
    /// Bytes per second that arrive while the queue is as long as it is now.
    real: f64,
    /// The same, averaged over the last while.
    average: f64,
    /// Share of all this that may be used for files.
    pub(super) patient: f64,
    /// Bytes that were on their way at the time of the last news.
    pub(super) in_flight: u64,
    /// Counts the news from the network. There are only any when something has arrived.
    pub(crate) news: u64,
    /// How long packets wait in queues.
    pub(crate) queue: Duration,
    /// How long they take there and back without any queue, and the shortest time ever.
    pub(crate) shortest: Duration,
    closest: Option<Duration>,
    /// The most that was on its way since the window was reviewed.
    peak: u64,
    /// Bytes that were handed over since then.
    spent: u64,
    /// What had to wait since then.
    waiting: Option<Urgency>,
    /// When something had to wait at last, which means that the network was full.
    full: Option<Instant>,
    /// Whether files hold back, because somebody shows something.
    gently: bool,
}

impl Figures {
    /// Bytes per second that did not make the queue longer lately.
    pub(crate) const fn average_rate(&self) -> f64 {
        self.average
    }
}

/// Whoever answers within this time is in the same building, or as good as that. If the network
/// looks like one inside of a building, even a slow wireless one takes no longer than the second.
const NEAR: Duration = Duration::from_millis(3);
const NEAR_LOCAL: Duration = Duration::from_millis(8);
/// For so long, a network that was full shows how much it can take.
const FRESH: Duration = Duration::from_secs(2);

/// How soon something has to arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Urgency {
    /// It takes what nobody else needs.
    Patient,
    /// Somebody is watching.
    Urgent,
}

/// Where [`Steady`] and the [`Meter`](super::Meter) of a connection meet.
#[derive(Debug, Default)]
pub(crate) struct Gauge {
    figures: Mutex<Figures>,
    /// Told about news from the network.
    bell: Notify,
    /// What happened lately, for whoever wants to look at it.
    pub(crate) record: Arc<Record>,
}

impl Gauge {
    fn with<T>(&self, run: impl FnOnce(&mut Figures) -> T) -> T {
        run(&mut self.figures.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Waits for the next news from the network.
    pub(super) fn news(&self) -> impl Future<Output = ()> {
        self.bell.notified()
    }

    pub(crate) fn read(&self) -> Figures {
        self.with(|figures| *figures)
    }

    pub(super) fn spend(&self, bytes: usize, in_flight: u64) {
        self.with(|figures| {
            figures.spent += bytes as u64;
            figures.peak = figures.peak.max(in_flight);
        });
    }

    /// Says whether files hold back from now on.
    pub(crate) fn set_gently(&self, gently: bool) {
        self.with(|figures| figures.gently = gently);
    }

    /// Bytes per second that the network can take, if that is known because it was full
    /// lately.
    pub(crate) fn limit(&self, now: Instant) -> Option<f64> {
        let figures = self.read();
        let is_fresh = |full| now.saturating_duration_since(full) < FRESH;
        figures.full.filter(|full| is_fresh(*full))?;
        Some(figures.average)
    }

    /// Whether the other side is so close that nothing has to leave through a line that others
    /// share. A network that `is_local` looks like that, but it may still lead far away.
    pub(crate) fn is_near(&self, is_local: bool) -> bool {
        let limit = if is_local { NEAR_LOCAL } else { NEAR };
        self.with(|figures| figures.closest.is_none_or(|closest| closest < limit))
    }

    pub(super) fn want(&self, urgency: Urgency) {
        self.with(|figures| figures.waiting = figures.waiting.max(Some(urgency)));
    }
}

/// Makes a [`Steady`] for a connection.
#[derive(Debug, Default)]
pub(crate) struct SteadyConfig {
    /// Where the connection reports to.
    pub(crate) gauge: Arc<Gauge>,
}

impl ControllerFactory for SteadyConfig {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        Box::new(Steady::new(now, current_mtu, Arc::clone(&self.gauge)))
    }
}

/// The smallest value of the last while.
#[derive(Clone, Copy, Debug)]
struct Lowest {
    /// The smallest one of the current and of the previous half of the time.
    halves: [Option<Duration>; 2],
    since: Instant,
}

impl Lowest {
    const fn new(now: Instant) -> Self {
        Self {
            halves: [None; 2],
            since: now,
        }
    }

    fn see(&mut self, now: Instant, value: Duration) {
        if now.saturating_duration_since(self.since) > MEMORY / 2 {
            self.halves = [None, self.halves[0]];
            self.since = now;
        }
        let current = self.halves[0].get_or_insert(value);
        *current = value.min(*current);
    }

    fn get(&self) -> Option<Duration> {
        self.halves.into_iter().flatten().min()
    }
}

/// What has happened since the window was reviewed last.
#[derive(Clone, Copy, Debug)]
struct Round {
    /// Only what was sent after this shows how the last decision turned out.
    since: Instant,
    /// When the first of it was acknowledged.
    first: Option<Instant>,
    /// How long all of it took there and back.
    trips: Duration,
    packets: u32,
    shortest: Duration,
    acknowledged: u64,
    /// Everything that was acknowledged, even if it was sent earlier.
    delivered: u64,
    lost: u64,
}

impl Round {
    const fn new(now: Instant) -> Self {
        Self {
            since: now,
            first: None,
            trips: Duration::ZERO,
            packets: 0,
            shortest: Duration::MAX,
            acknowledged: 0,
            delivered: 0,
            lost: 0,
        }
    }
}

/// A queue that is too long.
#[derive(Clone, Copy, Debug)]
struct Trouble {
    /// The window when it began.
    window: f64,
    /// Time there and back at its worst, in seconds.
    trip: f64,
    /// Bytes per second that arrived at that time.
    rate: f64,
}

impl Trouble {
    /// Two times that differ by less than this are the same.
    const ALIKE: f64 = 0.85;

    /// Notes how long packets take, and how much arrives.
    fn note(&mut self, trip: f64, rate: f64) {
        if self.trip < Self::ALIKE * trip {
            self.trip = trip;
            self.rate = rate;
        } else {
            self.trip = self.trip.max(trip);
            self.rate = self.rate.max(rate);
        }
    }

    /// Whether sending less has only led to less being received, but not to a
    /// shorter queue: even the quickest packet of a round finds a long one.
    fn is_foreign(&self, shortest: f64, rate: f64) -> bool {
        shortest > Self::ALIKE * self.trip && rate < 0.6 * self.rate
    }
}

/// Congestion control that keeps queues short.
#[derive(Clone, Debug)]
struct Steady {
    window: f64,
    mtu: f64,
    /// How much the window grows in a round.
    growth: f64,
    /// Share of the window that files may use.
    patient: f64,
    /// The most that was on its way lately.
    peak: f64,
    lowest: Lowest,
    round: Round,
    trouble: Option<Trouble>,
    /// How much longer than the quickest packet the average one takes while next
    /// to nothing is sent. Mobile networks deliver in batches, for example.
    usual: f64,
    /// What the network does to all packets of a round by itself, and to the quickest one.
    every: Nature,
    quickest: Nature,
    /// Average time there and back, in seconds.
    average: f64,
    /// How long packets have waited at least in the last two rounds, in seconds.
    queue: f64,
    /// The same for the last round alone.
    last: f64,
    /// The most bytes per second that arrived in a round lately.
    best: f64,
    /// For how many rounds next to nothing was on its way.
    starving: u32,
    /// When a picture had to wait here the last time.
    pictured: Option<Instant>,
    /// When a queue was found to be the work of somebody else.
    foreign: Option<Instant>,
    /// Until when a rival is taken for granted.
    rival: Option<Instant>,
    /// When the brake was pulled.
    braked: Option<Instant>,
    /// The shortest time there and back of the last acknowledgement.
    latest: Option<Duration>,
    /// When something was acknowledged at last, and how long that took there and back.
    heard: Option<(Instant, Duration)>,
    /// When everything went on after it had been held up. What was sent before says nothing
    /// about queues.
    resumed: Option<Instant>,
    /// Bytes that were lost and that were sent recently.
    lost: f64,
    total: f64,
    /// When the average rate was updated.
    averaged: Option<Instant>,
    gauge: Arc<Gauge>,
}

impl Steady {
    fn new(now: Instant, mtu: u16, gauge: Arc<Gauge>) -> Self {
        let mtu = f64::from(mtu);
        let mut steady = Self {
            window: 0.0,
            mtu,
            growth: GROWTH_MOST,
            patient: 1.0,
            peak: 0.0,
            lowest: Lowest::new(now),
            round: Round::new(now),
            trouble: None,
            usual: 0.0,
            every: Nature::default(),
            quickest: Nature::default(),
            average: 0.0,
            queue: 0.0,
            last: 0.0,
            best: 0.0,
            starving: 0,
            pictured: None,
            foreign: None,
            rival: None,
            braked: None,
            latest: None,
            heard: None,
            resumed: None,
            lost: 0.0,
            total: 0.0,
            averaged: None,
            gauge,
        };
        steady.set(INITIAL * mtu);
        steady
    }

    /// Time there and back in an empty network, in seconds.
    fn lowest(&self) -> f64 {
        self.lowest
            .get()
            .map_or(0.05, |lowest| lowest.as_secs_f64())
    }

    /// How long packets may wait in queues, in seconds.
    fn wait(&self) -> f64 {
        let packet = self.mtu * (self.lowest() + TARGET) / self.window;
        (TARGET + TARGET_PACKETS * packet).min(TARGET_MOST)
    }

    /// The same together with what the network usually adds to that.
    fn target(&self) -> f64 {
        self.wait() + self.usual()
    }

    /// How much longer than in an empty network packets usually take here.
    fn usual(&self) -> f64 {
        self.usual.max(self.every.usual())
    }

    fn set(&mut self, window: f64) {
        self.window = window.clamp(LEAST * self.mtu, MOST);
        let rate = self.window / (self.lowest() + self.target());
        let window = self.window.min(LEAP * self.peak.max(INITIAL * self.mtu));
        let patient = self.patient;
        let (lowest, target) = (self.lowest(), self.target());
        let closest = self.lowest.get();
        let queue = self.queue;
        self.gauge.with(|figures| {
            figures.window = window;
            figures.rate = rate;
            figures.real = self.window / (lowest + target.max(queue));
            figures.patient = patient;
            figures.shortest = Duration::from_secs_f64(lowest);
            // A queue in front of them does not make anybody move away.
            figures.closest = figures.closest.into_iter().chain(closest).min();
        });
    }

    /// Decides how large the share of files is from now on. Even the quickest packets have
    /// waited for `queue` seconds.
    fn share_out(&mut self, now: Instant, queue: f64, gently: bool, waiting: Option<Urgency>) {
        let limit = if gently {
            TARGET_GENTLE * self.wait() + self.rest(now)
        } else {
            self.wait() + USUAL_PATIENT * self.quickest.usual()
        };
        self.patient = if queue > limit {
            let share = 1.0 - YIELD * (queue - limit) / queue;
            (self.patient * share).max(PATIENT_LEAST)
        } else if waiting == Some(Urgency::Urgent) {
            // Pictures have to wait as well.
            self.patient
        } else {
            let room = (2.0 - 2.0 * queue / limit).min(1.0);
            (self.patient + room * (0.2 * self.patient + 0.02)).min(1.0)
        };
    }

    /// How long files may let packets wait next to a show because that is usual on this network.
    ///
    /// That is only for whoever sends the show, because they notice at once when it suffers. The
    /// files of others may take the same air from it without knowing.
    fn rest(&self, now: Instant) -> f64 {
        let is_recent = |time: Instant| now.saturating_duration_since(time) < PICTURED;
        if self.pictured.is_some_and(is_recent) {
            self.quickest.at_rest().min(REST_MOST)
        } else {
            0.0
        }
    }

    /// Whether there is a queue that somebody else makes, because next to nothing is sent
    /// already. `before` is how long it was in the last round.
    fn is_helpless(&self, queue: f64, before: f64, rate: f64) -> bool {
        if self.starving == 0 {
            return false;
        }
        // On a slow network, even next to nothing makes a queue.
        let own = (LEAST * self.mtu / rate.max(1.0) - self.lowest()).max(0.0);
        // What was sent before that leaves the queue.
        let is_lasting = queue > Trouble::ALIKE * before && queue > OWN_MOST * own;
        is_lasting && (rate < TAKEN * self.best || self.starving > STARVING)
    }

    /// The queue that matters, and how long it may be. Usually that is what packets have waited on
    /// average. But if even the quickest one has waited for longer than it should, it is that.
    fn excess(&self, queue: f64, least: f64) -> (f64, f64) {
        let target = self.target();
        if self.every.usual() > self.usual {
            let standing = self.wait() + self.usual.max(self.quickest.usual());
            if least - standing > queue - target {
                return (least, standing);
            }
        }
        (queue, target)
    }

    /// Finds out what the network does by itself, after a round in which something large was sent.
    fn learn(&mut self, queue: f64, least: f64, waiting: Option<Urgency>) {
        self.every.forget();
        self.quickest.forget();
        // Something had to wait, so all of the window was used, or all of what files have of it.
        let share = match waiting {
            Some(Urgency::Urgent) => 1.0,
            Some(Urgency::Patient) => self.patient,
            None => return,
        };
        let on_its_way = share * self.window;
        let most = USUAL_MOST.min(self.lowest());
        self.every.work(on_its_way, queue, most);
        self.quickest.work(on_its_way, least, most);
    }

    /// Decides how much may be on its way from now on.
    fn review(&mut self, now: Instant) {
        let round = std::mem::replace(&mut self.round, Round::new(now));
        let trip = round.trips.as_secs_f64() / f64::from(round.packets.max(1));
        let shortest = round.shortest.as_secs_f64().min(trip);
        let queue = (shortest + UNEVEN * (trip - shortest) - self.lowest()).max(0.0);
        let least = (shortest - self.lowest()).max(0.0);
        let rate = round.delivered as f64 / (now - round.since).as_secs_f64();
        let (spent, waiting, peak, gently) = self.gauge.with(|figures| {
            figures.queue = Duration::from_secs_f64(queue);
            if figures.waiting.is_some() {
                figures.full = Some(now);
            }
            (
                std::mem::take(&mut figures.spent),
                figures.waiting.take(),
                std::mem::take(&mut figures.peak),
                figures.gently,
            )
        });
        self.peak = (0.95 * self.peak).max(peak as f64);
        self.queue = queue.min(self.last);
        let before = std::mem::replace(&mut self.last, queue);
        self.best = (0.97 * self.best).max(rate);
        let is_least = self.window <= LEAST * self.mtu;
        self.starving = if is_least { self.starving + 1 } else { 0 };
        if spent == 0 {
            // Nothing large is being sent, so there is nothing to decide. What
            // is measured now shows how the network usually behaves.
            self.trouble = None;
            self.growth = GROWTH_MOST;
            let usual = UNEVEN * (self.average - self.lowest()) - TARGET;
            self.usual = usual.clamp(0.0, USUAL_MOST);
            self.every.rest(queue, gently);
            self.quickest.rest(least, gently);
            self.patient = self.patient.min(PATIENT_AGAIN);
            self.set(self.window.max(INITIAL * self.mtu));
            return;
        }
        if queue < 0.7 * self.usual {
            self.usual += 0.05 * (queue - self.usual);
        }
        self.learn(queue, least, waiting);
        if waiting == Some(Urgency::Urgent) {
            self.pictured = Some(now);
        }
        let loss = self.lost / self.total.max(40.0 * self.mtu);
        self.lost *= 0.8;
        self.total *= 0.8;

        if self.rival.is_some_and(|until| now < until) {
            // Only lost packets count, as they do for the rival.
            if round.lost > 0 {
                self.set(self.window * YIELD);
            } else if waiting == Some(Urgency::Urgent) {
                self.set(self.window + self.mtu + 0.5 * GROWTH * self.window);
            }
            return;
        }
        self.rival = None;

        // What is on its way while the window is full. When a network has just
        // become slower, this is far less than the window.
        let held = if waiting.is_some() && self.trouble.is_some() {
            self.window.min(rate * trip)
        } else {
            self.window
        };
        let (queue, target) = self.excess(queue, least);
        self.share_out(now, least, gently, waiting);
        if loss > SCARCITY {
            self.growth = GROWTH;
            self.trouble = None;
            self.lost = 0.0;
            self.set(held * YIELD);
        } else if queue > target {
            self.growth = GROWTH;
            let window = self.window;
            let is_helpless = self.is_helpless(queue, before, rate);
            let trouble = self.trouble.get_or_insert(Trouble { window, trip, rate });
            trouble.note(trip, rate);
            if (is_helpless || trouble.is_foreign(shortest, rate)) && queue > SUSPICIOUS {
                let window = trouble.window;
                self.usual = (trip - shortest).min(USUAL_MOST);
                self.blame_others(now, round.shortest, window, waiting);
            } else {
                let share = 1.0 - YIELD * (queue - target) / queue;
                self.set(held * share.max(SHARPEST));
            }
        } else {
            self.trouble = None;
            let growth = match waiting {
                Some(Urgency::Urgent) => Some(self.growth),
                Some(Urgency::Patient) if self.patient >= 1.0 => {
                    Some(self.growth.min(GROWTH_PATIENT + trip))
                }
                _ => None,
            };
            let mut window = self.window;
            if let Some(growth) = growth.filter(|_| loss < NOISE) {
                let room = (2.0 - 2.0 * queue / target).min(1.0);
                window += room * (self.mtu + growth * window);
                self.growth = (self.growth * CONFIDENCE).min(GROWTH_MOST);
            }
            self.set(window);
        }
    }

    /// Wireless networks hold everything up now and then. What arrives after that has waited
    /// long, but not behind anything, so sending less would not change anything.
    fn heed_pause(&mut self, now: Instant) {
        let Some(latest) = self.latest else {
            return;
        };
        let Some((last, trip)) = self.heard.replace((now, latest)) else {
            return;
        };
        let silence = now.saturating_duration_since(last);
        let longer = latest.saturating_sub(trip);
        // Between two of them, there has to be time to see what is really going on.
        let is_again = self
            .resumed
            .is_some_and(|time| now.saturating_duration_since(time) < 2 * trip);
        if longer > HELD_UP && longer > silence.mul_f64(SILENCE) && !is_again {
            self.resumed = Some(now);
            self.round = Round::new(now);
            self.latest = None;
        }
    }

    /// Reacts at once when a queue has become very long. Its packets arrive so
    /// late that the next review is far away.
    fn brake(&mut self, now: Instant) {
        let Some(latest) = self.latest.take() else {
            return;
        };
        let trip = latest.as_secs_f64();
        let is_done = self
            .braked
            .is_some_and(|time| now.saturating_duration_since(time) < 2 * latest);
        let has_rival = self.rival.is_some_and(|until| now < until);
        if trip - self.lowest() - self.usual() > ALARMING && !is_done && !has_rival {
            let time = (now - self.round.since).as_secs_f64();
            let rate = self.round.delivered as f64 / time.max(ROUND);
            let window = self.window;
            let trouble = self.trouble.get_or_insert(Trouble { window, trip, rate });
            trouble.note(trip, rate);
            self.growth = GROWTH;
            self.set(self.window.min(rate * self.lowest()));
            self.braked = Some(now);
            // What was sent before says nothing about this decision.
            self.round = Round::new(now);
        }
    }

    /// Sending less did not make the queue shorter, so it is not ours.
    fn blame_others(
        &mut self,
        now: Instant,
        shortest: Duration,
        window: f64,
        waiting: Option<Urgency>,
    ) {
        let is_recent = |time: Instant| now.saturating_duration_since(time) < 2 * RIVALRY;
        if waiting == Some(Urgency::Urgent) && self.foreign.is_some_and(is_recent) {
            self.rival = Some(now + RIVALRY);
        }
        self.foreign = Some(now);
        self.every.begin_anew();
        self.quickest.begin_anew();
        self.trouble = None;
        self.lowest = Lowest::new(now);
        self.lowest.see(now, shortest);
        self.set(window);
    }
}

impl Controller for Steady {
    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        _app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.average = rtt.get().as_secs_f64();
        let is_known = rtt.min() != UNKNOWN_TRIP;
        let usual = if is_known { rtt.get() } else { Duration::ZERO };
        let worst = rtt.conservative();
        self.gauge.record.arrive(now, usual, worst, bytes);
        let trip = now.saturating_duration_since(sent);
        self.lowest.see(now, trip);
        if self.resumed.is_none_or(|time| sent >= time) {
            self.latest = Some(self.latest.map_or(trip, |latest| latest.min(trip)));
        }
        self.total += bytes as f64;
        self.round.delivered += bytes;
        if sent >= self.round.since {
            self.round.first.get_or_insert(now);
            self.round.trips += trip;
            self.round.packets += 1;
            self.round.shortest = self.round.shortest.min(trip);
            self.round.acknowledged += bytes;
        }
    }

    fn on_end_acks(
        &mut self,
        now: Instant,
        in_flight: u64,
        _app_limited: bool,
        _largest_packet_num_acked: Option<u64>,
    ) {
        let passed = self
            .averaged
            .replace(now)
            .map(|before| now.saturating_duration_since(before).as_secs_f64());
        self.gauge.with(|figures| {
            figures.in_flight = in_flight;
            figures.news += 1;
            let share = passed.map_or(1.0, |passed| 1.0 - (-passed / LOOK_BACK).exp());
            figures.average += share * (figures.real - figures.average);
        });
        self.gauge.bell.notify_one();
        self.heed_pause(now);
        self.brake(now);
        if self
            .round
            .first
            .is_some_and(|first| now.saturating_duration_since(first).as_secs_f64() >= ROUND)
        {
            self.review(now);
        }
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        _sent: Instant,
        is_persistent_congestion: bool,
        lost_bytes: u64,
    ) {
        self.gauge.record.lose(now, lost_bytes);
        self.lost += lost_bytes as f64;
        self.round.lost += lost_bytes;
        self.total += lost_bytes as f64;
        self.gauge.with(|figures| {
            figures.in_flight = figures.in_flight.saturating_sub(lost_bytes);
        });
        if is_persistent_congestion {
            self.growth = GROWTH;
            self.set(0.0);
        }
    }

    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.mtu = f64::from(new_mtu);
        self.set(self.window);
    }

    /// Larger than what streams may use, so that voices always have room.
    fn window(&self) -> u64 {
        (2.0 * self.window + INITIAL * self.mtu) as u64
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }

    fn initial_window(&self) -> u64 {
        (INITIAL * self.mtu) as u64
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}
