//! Watches what somebody else shows.
//!
//! Pictures can overtake each other on the way, and some may never arrive. A
//! thread puts them into order, decodes them, and always has the newest one
//! ready. Whoever watches a game wants to see it as early as possible, so that is the usual
//! way. If somebody [holds a show back](Viewer::hold), every picture waits until it is its turn,
//! and nobody notices that the network is uneven.

use std::collections::VecDeque;
use std::fmt;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bytes::Bytes;
use lanlah_punctual::{Rush, Turn};
use lanlah_shield::shielded;

use crate::codec::{self, Decode, VideoError};
use crate::format::Format;
use crate::making::{Maker, WINDOW};
use crate::picture::{Planes, Size};

/// How long a missing picture may take before another one is asked for, and how much longer than
/// it takes to ask. What got lost is sent again by itself, which is just as quick. If pictures
/// come in pieces, those may take another way first.
const PATIENCE: Duration = Duration::from_millis(120);
const MARGIN: Duration = Duration::from_millis(40);
const PATIENCE_PIECES: Duration = Duration::from_millis(700);
/// For how long that is so after the last one that came in pieces.
const PIECED: Duration = Duration::from_secs(2);
/// Time between two times of asking.
const AGAIN: Duration = Duration::from_millis(400);
/// Pictures that may wait for a missing one or for their turn, and their size in bytes.
const SHELF: usize = 600;
const WEIGHT: usize = 64 * 1024 * 1024;
/// How old pictures may become, and how long it may take to catch up again. A computer
/// that does not decode fast enough for that skips to a fresh start.
const BEHIND: Duration = Duration::from_millis(700);
const EFFORT: Duration = Duration::from_millis(350);
/// While pictures are waiting, only the last one is painted, unless that takes longer
/// than this.
const PAUSE: Duration = Duration::from_millis(100);
/// When decoding those that are waiting takes longer than this, it does without spare ones.
const BUSY: Duration = Duration::from_millis(50);
/// How many starts in a row have to fail before a format is given up.
const CHANCES: u32 = 3;
/// When nobody has looked at a new picture for this long, nobody can see it.
const UNSEEN: Duration = Duration::from_secs(3);
/// How often everybody is asked to look again from then on.
const KNOCK: Duration = Duration::from_millis(250);
/// Pictures that are remembered because others may build on them. Whoever shows them keeps fewer
/// at a time, but does not say when they are gone.
const REMEMBERED: usize = 16;

/// An encoded picture that has arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// The layer it belongs to.
    pub layer: u8,
    /// Counts the pictures of the layer.
    pub number: u32,
    /// The number of the picture on which it builds. Nothing is needed for one without that.
    pub base: Option<u32>,
    /// Whether another one can build on it for a while.
    pub is_kept: bool,
    /// Whether no other builds on it.
    pub is_spare: bool,
    /// When it was taken, since the beginning of the show.
    pub time: Duration,
    /// Its size. What is encoded may be larger.
    pub size: Size,
    /// How it is encoded.
    pub format: Format,
    /// The picture itself.
    pub data: Bytes,
    /// Whether it came in pieces that others have handed on.
    pub is_pieced: bool,
    /// How long it takes to ask for something and get it.
    pub trip: Duration,
}

/// Something happened to a viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewerEvent {
    /// There is a new picture to look at. While nobody does, that is said again and again,
    /// because whoever could not see it may be able to by now.
    Painted,
    /// Nobody [looks](Viewer::look) at the pictures any more.
    Unseen,
    /// Somebody looks at them again.
    Seen,
    /// Pictures are missing. One that builds on any of these helps, and one that builds on
    /// nothing always does.
    Lost(Remains),
    /// The pictures cannot be decoded. [`crate::known_formats`] does not name their
    /// format any more, unless there is no other.
    Broken(VideoError),
}

/// What somebody still has who has missed pictures.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remains {
    /// The layer of the pictures.
    pub layer: u8,
    /// Their numbers, the newest one first. Nothing if only a start helps.
    pub have: Vec<u32>,
}

/// How a show arrives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Figures {
    /// Size of the pictures.
    pub size: Size,
    /// Something of the same shape as what is shown. That stays the same when the pictures only get
    /// another size, although their sides are rounded.
    pub shape: Size,
    /// How they are encoded.
    pub format: Option<Format>,
    /// Who decodes them.
    pub maker: Option<Maker>,
    /// Pictures per second.
    pub rate: f32,
    /// Bits per second.
    pub bits: u32,
    /// How much later than the quickest one pictures arrive.
    pub delay: Duration,
    /// How long decoding takes.
    pub decoding: Duration,
    /// How often the show had to begin anew.
    pub starts: u32,
    /// How often it went on from an older picture instead, because something was missing.
    pub repairs: u32,
    /// Which part of the pictures never came, because there was no room for them and nothing
    /// builds on them.
    pub left_out: f32,
    /// For how long everything is held back.
    pub hold: Duration,
}

enum Message {
    Arrival(Arrival),
    Hold(Duration),
    /// Somebody looks at the pictures again.
    Look,
    Quit,
}

/// What the thread has ready for others.
#[derive(Debug, Default)]
struct Shared {
    picture: Option<Arc<Planes>>,
    figures: Figures,
    /// Since when there has been a picture that nobody has looked at.
    waiting: Option<Instant>,
    /// Whether nobody looks any more.
    is_unseen: bool,
}

/// Watches a show until it is dropped.
pub struct Viewer {
    inbox: Sender<Message>,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for Viewer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Viewer").finish_non_exhaustive()
    }
}

impl Viewer {
    /// Gets ready for the first picture.
    ///
    /// # Errors
    ///
    /// Fails when the system does not have a thread to spare.
    pub fn open(report: impl Fn(ViewerEvent) + Send + 'static) -> std::io::Result<Self> {
        Self::with_patience(UNSEEN, report)
    }

    /// The same, where nobody looks any more after another time.
    fn with_patience(
        patience: Duration,
        report: impl Fn(ViewerEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (inbox, messages) = mpsc::channel();
        let shared = Arc::<Mutex<Shared>>::default();
        let own = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("viewer".to_owned())
            .spawn(move || {
                let worker = Worker {
                    inbox: messages,
                    shared: own,
                    report: Box::new(report),
                    decoder: None,
                    failures: 0,
                    shelf: Vec::new(),
                    last: None,
                    anchor: None,
                    kept: VecDeque::new(),
                    starts: 0,
                    repairs: 0,
                    missing: None,
                    asked: None,
                    pieced: None,
                    trip: Duration::ZERO,
                    effort: Duration::ZERO,
                    history: VecDeque::new(),
                    quickest: Quickest::default(),
                    hold: Duration::ZERO,
                    patience,
                    knock: Instant::now(),
                };
                worker.run();
            })?;
        Ok(Self {
            inbox,
            shared,
            thread: Some(thread),
        })
    }

    /// Takes a picture that has arrived.
    pub fn receive(&self, arrival: Arrival) {
        // The thread only ends together with this value.
        drop(self.inbox.send(Message::Arrival(arrival)));
    }

    fn shared<T>(&self, look: impl FnOnce(&Shared) -> T) -> T {
        look(&self.shared.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// From now on, everything is seen so much later than the quickest picture could be. While
    /// that is nothing, everything is seen as early as possible.
    pub fn hold(&self, time: Duration) {
        // The thread only ends together with this value.
        drop(self.inbox.send(Message::Hold(time)));
    }

    /// The newest picture. Whoever shows it to somebody should [look](Self::look) instead.
    #[must_use]
    pub fn picture(&self) -> Option<Arc<Planes>> {
        self.shared(|shared| shared.picture.clone())
    }

    /// The newest picture, for somebody who can see it now. As long as nobody does this
    /// although there are new pictures, nobody needs them.
    #[must_use]
    pub fn look(&self) -> Option<Arc<Planes>> {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        shared.waiting = None;
        if std::mem::take(&mut shared.is_unseen) {
            // The thread only ends together with this value.
            drop(self.inbox.send(Message::Look));
        }
        shared.picture.clone()
    }

    /// Whether nobody has looked at the pictures for a while.
    #[must_use]
    pub fn is_unseen(&self) -> bool {
        self.shared(|shared| shared.is_unseen)
    }

    /// How the show arrives.
    #[must_use]
    pub fn figures(&self) -> Figures {
        self.shared(|shared| shared.figures.clone())
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        drop(self.inbox.send(Message::Quit));
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// The shapes of usual screens.
const SCREENS: [Size; 9] = [
    Size::new(16, 9),
    Size::new(16, 10),
    Size::new(3, 2),
    Size::new(4, 3),
    Size::new(5, 4),
    Size::new(64, 27),
    Size::new(43, 18),
    Size::new(12, 5),
    Size::new(32, 9),
];

/// How far the shape of a picture is from another one. Up to 1, that can come from its sides, which
/// are rounded to even numbers.
fn distance(size: Size, shape: Size) -> f64 {
    let sides = [size.width, size.height, shape.width, shape.height];
    let [width, height, across, down] = sides.map(|side| f64::from(side.max(1)));
    // They were rounded once for the full size, and once more if this is a smaller one.
    let doubt = 2.0 / width + 2.0 / height;
    (width * down / (height * across) - 1.0).abs() / doubt
}

/// The shape of what is shown, if this is the size of a picture of it. As long as it can be the
/// one from before, it is that one. Otherwise, everything would move a little with every size.
fn shape(before: Size, size: Size) -> Size {
    if before.pixels() > 0 && distance(size, before) <= 1.0 {
        return before;
    }
    let screens = SCREENS.iter();
    let screens = screens.flat_map(|screen| [*screen, Size::new(screen.height, screen.width)]);
    screens
        .map(|screen| (distance(size, screen), screen))
        .filter(|(distance, _)| *distance <= 1.0)
        .min_by(|one, other| one.0.total_cmp(&other.0))
        .map_or(size, |(_, screen)| screen)
}

/// The smallest difference between our clock and theirs.
#[derive(Debug, Default)]
struct Quickest {
    /// When the first picture arrived.
    start: Option<Instant>,
    /// The smallest one of this stretch of time and of the one before, and when it has begun.
    /// No two clocks go equally fast, so it is not the same for ever.
    halves: [Option<Duration>; 2],
    since: Option<Instant>,
}

impl Quickest {
    /// How long a stretch of time is.
    const STRETCH: Duration = Duration::from_secs(20);
    /// Our clock and theirs begin at different times. With this in between, nothing is negative.
    const SHIFT: Duration = Duration::from_secs(3600);

    /// A picture has arrived that was taken at this time. Returns how much later than the
    /// quickest one that is.
    fn see(&mut self, now: Instant, time: Duration) -> Duration {
        let start = *self.start.get_or_insert(now);
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) > Self::STRETCH {
            self.halves = [None, self.halves[0]];
            self.since = Some(now);
        }
        let ours = now.saturating_duration_since(start) + Self::SHIFT;
        let distance = ours.saturating_sub(time);
        let half = self.halves[0].get_or_insert(distance);
        *half = distance.min(*half);
        distance.saturating_sub(self.get())
    }

    fn get(&self) -> Duration {
        self.halves
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(Self::SHIFT)
    }

    /// When a picture that was taken at this time would have arrived if it was as quick as the
    /// quickest one.
    fn due(&self, time: Duration) -> Option<Instant> {
        Some(self.start? + (self.get() + time).saturating_sub(Self::SHIFT))
    }
}

/// What is remembered about a picture for the figures.
struct Mark {
    arrived: Instant,
    bytes: usize,
    delay: Duration,
    decoding: Duration,
    /// How many were left out before it.
    left_out: u32,
}

struct Worker {
    inbox: Receiver<Message>,
    shared: Arc<Mutex<Shared>>,
    report: Box<dyn Fn(ViewerEvent) + Send>,
    /// Only knows one format.
    decoder: Option<(Format, Box<dyn Decode>)>,
    /// How many starts have failed since the last one that was fine.
    failures: u32,
    /// Pictures that have arrived too early.
    shelf: Vec<Arrival>,
    /// Layer, number and time of the last picture that had its turn, and the number of the last
    /// one that was not spare. The next one usually builds on that.
    last: Option<(u8, u32, Duration)>,
    anchor: Option<u32>,
    /// The numbers of others that were decoded, and on which something can still build. The
    /// newest one is at the end.
    kept: VecDeque<u32>,
    /// Pictures so far that build on nothing, and those that build on an older one.
    starts: u32,
    repairs: u32,
    /// The number of the first picture that something is missing for, and since when.
    missing: Option<(u32, Instant)>,
    /// When a fresh start was asked for.
    asked: Option<Instant>,
    /// When the last picture came in pieces.
    pieced: Option<Instant>,
    /// How long it takes to ask for something and get it.
    trip: Duration,
    /// How long decoding a picture usually takes.
    effort: Duration,
    history: VecDeque<Mark>,
    quickest: Quickest,
    /// For how long everything is held back.
    hold: Duration,
    /// How long a picture may wait for somebody to look at it.
    patience: Duration,
    /// When everybody is asked again, if nobody looks.
    knock: Instant,
}

impl Worker {
    fn run(mut self) {
        Turn::Early.take();
        let mut rush = None;
        loop {
            // Shows that nobody can see pause, and then there is no hurry.
            if self.history.is_empty() {
                rush = None;
            } else {
                rush.get_or_insert_with(Rush::begin);
            }
            let message = match self.wake() {
                Some(wake) => {
                    let wait = wake.saturating_duration_since(Instant::now());
                    self.inbox.recv_timeout(wait)
                }
                None => self
                    .inbox
                    .recv()
                    .map_err(|_gone| RecvTimeoutError::Disconnected),
            };
            match message {
                Ok(Message::Arrival(arrival)) => self.shelve(arrival),
                Ok(Message::Hold(time)) => self.hold = time,
                Ok(Message::Look) => (self.report)(ViewerEvent::Seen),
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => return,
            }
            if !self.unload() || !self.catch_up() {
                return;
            }
            self.attend();
        }
    }

    fn shared(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// When there is something to do, even if nothing arrives until then.
    fn wake(&self) -> Option<Instant> {
        let missing = self.missing.map(|(_, since)| {
            let asked = self.asked.map_or(since, |asked| asked + AGAIN);
            asked.max(since + self.patience_for_missing())
        });
        let next = self.next();
        let turn = next.and_then(|place| self.turn(self.shelf[place].time));
        // The figures have to say so when nothing comes any more.
        let still = self.history.back().map(|mark| mark.arrived + WINDOW);
        let shared = self.shared();
        let unseen = if shared.is_unseen {
            Some(self.knock)
        } else {
            shared.waiting.map(|since| since + self.patience)
        };
        let times = [missing, turn, still, unseen];
        times.into_iter().flatten().min()
    }

    /// When it is the turn of a picture that was taken at this time. If nothing is held back, it
    /// always is. The first one is seen at once, so that nobody looks at nothing.
    fn turn(&self, time: Duration) -> Option<Instant> {
        self.last?;
        // It has to be decoded by then.
        let hold = self.hold.checked_sub(self.effort)?;
        (!hold.is_zero()).then_some(self.quickest.due(time)? + hold)
    }

    /// Whether it is the turn of a picture on the shelf, or was already.
    fn is_due(&self, arrival: &Arrival) -> bool {
        self.turn(arrival.time)
            .is_none_or(|turn| turn <= Instant::now())
    }

    /// How long a missing picture may take.
    fn patience_for_missing(&self) -> Duration {
        let is_recent = |pieced: Instant| pieced.elapsed() < PIECED;
        let usual = if self.pieced.is_some_and(is_recent) {
            PATIENCE_PIECES
        } else {
            PATIENCE
        };
        // As long as it is not its turn, there is time to wait.
        usual.max(self.trip + MARGIN).max(self.hold / 2)
    }

    /// Notices when nobody looks at the pictures. From then on, everybody is asked to look
    /// again and again until somebody does.
    fn attend(&mut self) {
        let now = Instant::now();
        let mut shared = self.shared();
        let event = if shared.is_unseen && now >= self.knock {
            ViewerEvent::Painted
        } else if !shared.is_unseen
            && shared
                .waiting
                .is_some_and(|since| now.saturating_duration_since(since) >= self.patience)
        {
            shared.is_unseen = true;
            ViewerEvent::Unseen
        } else {
            return;
        };
        drop(shared);
        self.knock = now + KNOCK;
        (self.report)(event);
    }

    /// Takes everything that has arrived in the meantime, so that nobody paints a
    /// picture that is outdated already. Returns whether the show goes on.
    fn unload(&mut self) -> bool {
        loop {
            match self.inbox.try_recv() {
                Ok(Message::Arrival(arrival)) => self.shelve(arrival),
                Ok(Message::Hold(time)) => self.hold = time,
                Ok(Message::Look) => (self.report)(ViewerEvent::Seen),
                Ok(Message::Quit) => return false,
                Err(_) => return true,
            }
        }
    }

    fn shelve(&mut self, arrival: Arrival) {
        let now = Instant::now();
        let delay = self.quickest.see(now, arrival.time);
        self.history.push_back(Mark {
            arrived: now,
            bytes: arrival.data.len(),
            delay,
            decoding: Duration::ZERO,
            left_out: 0,
        });
        if arrival.is_pieced {
            self.pieced = Some(now);
        }
        self.trip = arrival.trip;
        let is_late = self.last.is_some_and(|(_, _, time)| arrival.time <= time);
        if !is_late {
            self.shelf.push(arrival);
        }
    }

    /// The place of the picture on the shelf that comes next.
    fn next(&self) -> Option<usize> {
        let waiting = self.shelf.iter().enumerate();
        // A fresh start makes everything before it pointless, as soon as it is its turn.
        let starts = waiting
            .clone()
            .filter(|(_, arrival)| arrival.base.is_none());
        let start = if self.hold.is_zero() {
            starts.max_by_key(|(_, arrival)| arrival.time)
        } else {
            starts.min_by_key(|(_, arrival)| arrival.time)
        };
        if let Some((place, arrival)) = start
            && self.is_due(arrival)
        {
            return Some(place);
        }
        self.next_in_line()
            .or_else(|| start.map(|(place, _)| place))
    }

    /// The same if there is no fresh start.
    fn next_in_line(&self) -> Option<usize> {
        let waiting = self.shelf.iter().enumerate();
        let (layer, last, _) = self.last?;
        let is_there = |base: u32| self.anchor == Some(base) || self.kept.contains(&base);
        let ready = waiting.filter(|(_, arrival)| {
            arrival.layer == layer && arrival.number > last && arrival.base.is_some_and(is_there)
        });
        ready
            .min_by_key(|(_, arrival)| arrival.number)
            .map(|(place, _)| place)
    }

    /// Forgets everything that was decoded. Only a start helps then.
    fn forget(&mut self) {
        (self.last, self.anchor) = (None, None);
        self.kept.clear();
        self.shelf.clear();
    }

    /// How many pictures are waiting although it is their turn, and how much newer than a certain
    /// one they are.
    fn overdue(&self, time: Duration) -> (u32, Duration) {
        let due = self.shelf.iter().filter(|other| self.is_due(other));
        due.fold((0, Duration::ZERO), |(count, age), other| {
            (count + 1, age.max(other.time.saturating_sub(time)))
        })
    }

    /// Whether there are pictures that are a lot newer than this one, and too many to decode all
    /// of them in a moment.
    fn is_behind(&self, arrival: &Arrival) -> bool {
        let (count, age) = self.overdue(arrival.time);
        age > BEHIND && self.effort * count > EFFORT
    }

    /// The number of the first picture on the shelf that cannot be decoded, not even when all
    /// others before it were.
    fn gap(&self) -> Option<u32> {
        let mut waiting: Vec<&Arrival> = self.shelf.iter().collect();
        waiting.sort_unstable_by_key(|arrival| arrival.time);
        let mut layer = self.last.map(|(layer, ..)| layer);
        let mut anchor = self.anchor;
        let mut kept: Vec<u32> = self.kept.iter().copied().collect();
        for arrival in waiting {
            let is_there = arrival.base.is_none_or(|base| {
                let is_there = anchor == Some(base) || kept.contains(&base);
                is_there && layer == Some(arrival.layer)
            });
            if !is_there {
                return Some(arrival.number);
            }
            if arrival.base.is_none() {
                layer = Some(arrival.layer);
                kept.clear();
            }
            if !arrival.is_spare {
                anchor = Some(arrival.number);
            }
            kept.extend(arrival.is_kept.then_some(arrival.number));
        }
        None
    }

    /// Decodes everything that can be decoded, and paints the last of it. Returns
    /// whether the show goes on.
    fn catch_up(&mut self) -> bool {
        let mut painted = Instant::now();
        while let Some(place) = self.next() {
            if !self.is_due(&self.shelf[place]) {
                break;
            }
            let arrival = self.shelf.swap_remove(place);
            if arrival.base.is_some() && self.is_behind(&arrival) {
                tracing::debug!("this computer cannot keep up with a show");
                self.forget();
                self.lose(Instant::now());
                break;
            }
            self.shelf.retain(|other| other.time > arrival.time);
            let last = self.last;
            self.last = Some((arrival.layer, arrival.number, arrival.time));
            let anchor = self.anchor;
            if !arrival.is_spare {
                self.anchor = Some(arrival.number);
            }
            if arrival.base != anchor || anchor.is_none() {
                // Nothing builds on what was before, apart from this one.
                self.kept.retain(|number| Some(*number) == arrival.base);
                if arrival.base.is_none() {
                    self.starts += 1;
                } else {
                    self.repairs += 1;
                }
            } else if let (Some((_, last, _)), Some(mark)) = (last, self.history.back_mut()) {
                mark.left_out += arrival.number.saturating_sub(last + 1);
            }
            if arrival.is_kept {
                self.kept.push_back(arrival.number);
                if self.kept.len() > REMEMBERED {
                    self.kept.pop_front();
                }
            }
            let (waiting, _) = self.overdue(arrival.time);
            if arrival.is_spare && self.effort * waiting > BUSY {
                continue;
            }
            let next = self.next().filter(|place| self.is_due(&self.shelf[*place]));
            let is_wanted = next.is_none() || painted.elapsed() >= PAUSE;
            if self.decode(&arrival, is_wanted) {
                painted = Instant::now();
                (self.report)(ViewerEvent::Painted);
            }
            // That may have taken a while.
            if !self.unload() {
                return false;
            }
        }
        self.count();

        let Some(gap) = self.gap() else {
            self.missing = None;
            return true;
        };
        let now = Instant::now();
        let (_, since) = *self
            .missing
            .take_if(|(number, _)| *number == gap)
            .get_or_insert((gap, now));
        self.missing = Some((gap, since));
        let weight: usize = self.shelf.iter().map(|arrival| arrival.data.len()).sum();
        let is_full = self.shelf.len() > SHELF || weight > WEIGHT;
        let is_overdue = now - since >= self.patience_for_missing() || is_full;
        if is_overdue && self.asked.is_none_or(|asked| now - asked >= AGAIN) {
            self.lose(now);
        }
        if is_full {
            self.shelf.clear();
        }
        true
    }

    /// Asks for a fresh start.
    fn lose(&mut self, now: Instant) {
        self.asked = Some(now);
        let remains = self.last.map(|(layer, ..)| Remains {
            layer,
            have: self.kept.iter().rev().copied().collect(),
        });
        (self.report)(ViewerEvent::Lost(remains.unwrap_or_default()));
    }

    /// Returns whether there is a new picture to look at.
    fn decode(&mut self, arrival: &Arrival, is_wanted: bool) -> bool {
        let begin = Instant::now();
        let format = arrival.format;
        let mut decoder = match self.decoder.take() {
            Some((known, decoder)) if known == format => decoder,
            _ => match codec::decoder(format) {
                Ok(decoder) => decoder,
                Err(error) => {
                    tracing::warn!(%error, "a show cannot be watched");
                    codec::distrust(format);
                    (self.report)(ViewerEvent::Broken(error));
                    return false;
                }
            },
        };
        let shown = is_wanted.then_some(arrival.size);
        let panicked = || VideoError::Broken("the decoder has panicked".to_owned());
        let result = shielded(|| decoder.decode(&arrival.data, shown));
        let picture = match result.unwrap_or_else(|| Err(panicked())) {
            Ok(picture) => picture,
            Err(error) => {
                // Nobody knows what state it is in.
                shielded(|| drop(decoder));
                tracing::debug!(%error, number = arrival.number, "a picture is damaged");
                // The next ones build on it, and nobody knows what is left of the others.
                self.forget();
                self.failures += u32::from(arrival.base.is_none());
                if self.failures == CHANCES {
                    self.failures = 0;
                    codec::distrust(format);
                    (self.report)(ViewerEvent::Broken(error));
                    return false;
                }
                if self.asked.is_none_or(|asked| begin - asked >= AGAIN) {
                    self.lose(begin);
                }
                return false;
            }
        };
        let maker = decoder.maker();
        self.decoder = Some((format, decoder));
        if arrival.base.is_none() {
            self.failures = 0;
        }
        let spent = begin.elapsed();
        self.effort = (4 * self.effort + spent) / 5;
        if let Some(mark) = self.history.back_mut() {
            mark.decoding = spent;
        }
        let Some(picture) = picture else {
            return false;
        };
        let mut shared = self.shared();
        shared.figures.size = picture.size();
        shared.figures.shape = shape(shared.figures.shape, picture.size());
        shared.figures.format = Some(format);
        shared.figures.maker = Some(maker);
        shared.picture = Some(picture);
        shared.waiting.get_or_insert_with(Instant::now);
        true
    }

    /// Brings the figures up to date.
    fn count(&mut self) {
        let now = Instant::now();
        while self
            .history
            .front()
            .is_some_and(|mark| now.saturating_duration_since(mark.arrived) > WINDOW)
        {
            self.history.pop_front();
        }
        let count = self.history.len().max(1) as u32;
        let average =
            |value: fn(&Mark) -> Duration| self.history.iter().map(value).sum::<Duration>() / count;
        let (delay, decoding) = (average(|mark| mark.delay), average(|mark| mark.decoding));
        let bytes: usize = self.history.iter().map(|mark| mark.bytes).sum();
        let left_out: u32 = self.history.iter().map(|mark| mark.left_out).sum();
        // The first one was no surprise.
        let (starts, repairs) = (self.starts.saturating_sub(1), self.repairs);
        let hold = self.hold;
        let mut shared = self.shared();
        let figures = &mut shared.figures;
        (figures.starts, figures.repairs) = (starts, repairs);
        figures.left_out = left_out as f32 / (left_out + count) as f32;
        figures.hold = hold;
        figures.rate = self.history.len() as f32 / WINDOW.as_secs_f32();
        figures.bits = (bytes * 8) as u32;
        (figures.delay, figures.decoding) = (delay, decoding);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Target;
    use crate::fidelity::{Fidelity, Focus};
    use crate::scenery::{Label, Scene, Scenery};
    use crate::studio::{Order, Shot, Studio, StudioEvent};

    const PATIENCE: Duration = Duration::from_secs(20);

    impl From<Shot> for Arrival {
        fn from(shot: Shot) -> Self {
            Self {
                layer: shot.layer as u8,
                number: shot.number,
                base: shot.base,
                is_kept: shot.kept.contains(&shot.number),
                is_spare: shot.is_spare,
                time: shot.time,
                size: shot.size,
                format: shot.format,
                data: shot.data,
                is_pieced: false,
                trip: Duration::ZERO,
            }
        }
    }

    fn studio(height: u32) -> (Studio, Receiver<Shot>) {
        labelled(height, Label::Number)
    }

    fn labelled(height: u32, label: Label) -> (Studio, Receiver<Shot>) {
        let (sender, shots) = mpsc::channel();
        let sender = Mutex::new(sender);
        let target = Target::Scenery(Scene {
            label,
            ..Scene::default()
        });
        let fidelity = Fidelity {
            height: Some(height),
            rate: 30,
            ..Fidelity::default()
        };
        let report = move |event| match event {
            StudioEvent::Shot(shot) => drop(sender.lock().unwrap().send(shot)),
            StudioEvent::Ended(error) => panic!("{error}"),
        };
        (Studio::open(target, fidelity, report).unwrap(), shots)
    }

    fn order(bits: u32) -> Order {
        Order {
            bits,
            formats: codec::known_formats(),
            room: Size::new(9999, 9999),
            has_spares: false,
            patience: Duration::ZERO,
        }
    }

    /// Somebody who does not mind when nobody looks.
    fn viewer() -> (Viewer, Receiver<ViewerEvent>) {
        with_patience(10 * PATIENCE)
    }

    fn with_patience(patience: Duration) -> (Viewer, Receiver<ViewerEvent>) {
        let (sender, events) = mpsc::channel();
        let report = move |event| drop(sender.send(event));
        (Viewer::with_patience(patience, report).unwrap(), events)
    }

    /// Waits for the next event, and says whether pictures are missing.
    fn is_lost(events: &Receiver<ViewerEvent>) -> bool {
        matches!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Lost(_)))
    }

    #[test]
    fn a_show_can_be_watched() {
        let (studio, shots) = studio(360);
        let (viewer, events) = viewer();
        assert_eq!(viewer.picture(), None);
        studio.order(0, Some(order(2_000_000)));
        let mut seen = Vec::new();
        for count in 0_u32..40 {
            let shot = shots.recv_timeout(PATIENCE).unwrap();
            assert_eq!(shot.base, count.checked_sub(1));
            assert_eq!(shot.number, count);
            viewer.receive(shot.into());
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
            let picture = viewer.picture().unwrap();
            assert_eq!(picture.size(), Size::new(640, 360));
            seen.push(Scenery::read(&picture).unwrap());
        }
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{seen:?}");
        let figures = viewer.figures();
        // A busy computer manages less than was asked for.
        assert!(figures.rate > 5.0 && figures.rate < 40.0, "{figures:?}");
        assert!(figures.bits > 5_000, "{figures:?}");

        // Another size begins with a picture that stands alone.
        studio.set_fidelity(Fidelity {
            height: Some(180),
            rate: 30,
            ..Fidelity::default()
        });
        loop {
            let shot = shots.recv_timeout(PATIENCE).unwrap();
            let is_done = shot.size == Size::new(320, 180);
            assert_eq!(shot.base.is_none(), is_done);
            viewer.receive(shot.into());
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
            if is_done {
                break;
            }
        }
        assert_eq!(viewer.picture().unwrap().size(), Size::new(320, 180));

        // Nothing is done while nobody watches.
        studio.order(0, None);
        while shots.recv_timeout(Duration::from_millis(400)).is_ok() {}
    }

    #[test]
    fn it_is_noticed_when_nobody_looks() {
        let patience = Duration::from_millis(400);
        let (studio, shots) = studio(180);
        let (viewer, events) = with_patience(patience);
        studio.order(0, Some(order(1_000_000)));
        let give = || viewer.receive(shots.recv_timeout(PATIENCE).unwrap().into());
        // Nobody is asked twice as long as they look.
        let start = Instant::now();
        while start.elapsed() < 2 * patience {
            give();
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
            assert!(viewer.look().is_some());
        }
        // From now on, nobody does. To know the picture is not enough.
        let start = Instant::now();
        loop {
            give();
            assert!(viewer.picture().is_some());
            match events.recv_timeout(PATIENCE).unwrap() {
                ViewerEvent::Painted => {}
                ViewerEvent::Unseen => break,
                event => panic!("{event:?}"),
            }
        }
        assert!(start.elapsed() >= patience, "{:?}", start.elapsed());
        // Everybody is asked to look again, also when nothing arrives any more.
        studio.order(0, None);
        while shots.recv_timeout(KNOCK).is_ok() {}
        while events.try_recv().is_ok() {}
        for _ in 0..3 {
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        }
        assert!(viewer.look().is_some());
        loop {
            match events.recv_timeout(PATIENCE).unwrap() {
                ViewerEvent::Painted => {}
                ViewerEvent::Seen => break,
                event => panic!("{event:?}"),
            }
        }
        assert!(events.recv_timeout(3 * KNOCK).is_err(), "somebody looks");
        assert!(viewer.figures().rate < 0.1, "{:?}", viewer.figures());
    }

    #[test]
    fn order_does_not_matter_but_gaps_do() {
        let (studio, shots) = studio(180);
        studio.order(0, Some(order(1_000_000)));
        let take = |count| -> Vec<Arrival> {
            (0..count)
                .map(|_| shots.recv_timeout(PATIENCE).unwrap().into())
                .collect()
        };
        let mut arrivals = take(10);
        let (viewer, events) = viewer();
        let last = {
            let (viewer, _events) = self::viewer();
            for arrival in arrivals.clone() {
                viewer.receive(arrival);
            }
            while viewer.figures().rate < 10.0 {
                thread::sleep(Duration::from_millis(5));
            }
            Scenery::read(&viewer.picture().unwrap())
        };
        // Everything arrives in the wrong order, except for the beginning.
        let start = arrivals.remove(0);
        viewer.receive(start);
        assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        let missing = arrivals.remove(3);
        arrivals.reverse();
        for arrival in arrivals {
            viewer.receive(arrival);
        }
        // The first three are decoded, and then something is missing.
        assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        assert!(is_lost(&events), "nobody has noticed");
        assert_ne!(Scenery::read(&viewer.picture().unwrap()), last);
        // It arrives after all.
        viewer.receive(missing);
        assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        assert_eq!(Scenery::read(&viewer.picture().unwrap()), last);

        // This time it does not, but there is a fresh start.
        let mut arrivals = take(5);
        arrivals.remove(0);
        for arrival in arrivals {
            assert!(arrival.base.is_some());
            viewer.receive(arrival);
        }
        assert!(is_lost(&events), "nobody has noticed");
        studio.refresh(0);
        loop {
            let arrival = take(1).remove(0);
            let is_start = arrival.base.is_none();
            viewer.receive(arrival);
            if is_start {
                break;
            }
        }
        while events.recv_timeout(PATIENCE).unwrap() != ViewerEvent::Painted {}
    }

    #[test]
    fn a_show_goes_on_with_an_older_picture() {
        let (studio, shots) = studio(360);
        // Nobody changes over to another encoder in the middle of it.
        studio.set_fidelity(Fidelity {
            height: Some(360),
            rate: 30,
            focus: Focus::Sharpness,
            ..Fidelity::default()
        });
        studio.order(0, Some(order(2_000_000)));
        let (viewer, events) = viewer();
        // Somebody else misses nothing.
        let (other, seen) = self::viewer();
        let next = || {
            let shot = shots.recv_timeout(PATIENCE).unwrap();
            other.receive(shot.clone().into());
            assert_eq!(seen.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
            shot
        };
        let start = next();
        assert_eq!((start.base, &start.kept[..]), (None, &[0][..]));
        let size = start.data.len();
        let watch = |shot: Shot| {
            viewer.receive(shot.into());
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        };
        watch(start);
        let mut chances = 0..10;
        let repaired = loop {
            assert!(chances.next().is_some(), "it always begins anew");
            // For more than a second, everything arrives.
            for _ in 0..40 {
                watch(next());
            }
            // A busy computer may be far behind by now.
            while let Ok(shot) = shots.try_recv() {
                other.receive(shot.clone().into());
                assert_eq!(seen.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
                watch(shot);
            }
            // Then a lot does not, and what builds on it is of no use.
            for _ in 0..3 {
                next();
            }
            viewer.receive(next().into());
            let ViewerEvent::Lost(remains) = events.recv_timeout(PATIENCE).unwrap() else {
                panic!("nobody has noticed");
            };
            assert_eq!(remains.layer, 0);
            assert!(remains.have.len() > 1, "{remains:?}");
            assert!(remains.have.is_sorted_by(|a, b| a > b), "{remains:?}");
            let newest = remains.have[0];
            studio.repair(0, newest);
            let shot = loop {
                let shot = next();
                if shot.base != shot.number.checked_sub(1) {
                    break shot;
                }
            };
            let (number, base) = (shot.number, shot.base);
            let length = shot.data.len();
            watch(shot);
            // Whoever needs too long for this finds that the older picture is gone.
            if base.is_some() {
                assert_eq!(base, Some(newest));
                assert!(length < size / 3, "{length} of {size}");
                break number;
            }
        };
        // From here on, everything is as it was.
        for number in repaired + 1..repaired + 30 {
            let shot = next();
            assert_eq!((shot.number, shot.base), (number, Some(number - 1)));
            watch(shot);
            assert!(viewer.picture() == other.picture(), "{number} is damaged");
        }

        // What nobody has any more cannot be used.
        studio.repair(0, 1);
        let shot = loop {
            let shot = next();
            if shot.base != shot.number.checked_sub(1) {
                break shot;
            }
        };
        assert_eq!(shot.base, None);
    }

    #[test]
    fn nobody_misses_spare_pictures() {
        let (studio, shots) = studio(360);
        studio.set_fidelity(Fidelity {
            height: Some(360),
            rate: 30,
            focus: Focus::Sharpness,
            ..Fidelity::default()
        });
        let order = Order {
            has_spares: true,
            patience: Duration::ZERO,
            ..order(2_000_000)
        };
        studio.order(0, Some(order));
        let (viewer, events) = viewer();
        let (mut last, mut spares) = (None, 0);
        for _ in 0..60 {
            let shot = shots.recv_timeout(PATIENCE).unwrap();
            assert_eq!(shot.base, last);
            if shot.is_spare {
                assert!(!shot.kept.contains(&shot.number));
                spares += 1;
                continue;
            }
            last = Some(shot.number);
            viewer.receive(shot.into());
            // Nothing is missing, and nothing has to be repaired.
            assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        }
        assert!(spares >= 29, "{spares}");
        let figures = viewer.figures();
        assert_eq!(figures.repairs, 0);
        assert!((0.4..0.6).contains(&figures.left_out), "{figures:?}");
        thread::sleep(2 * super::PATIENCE);
        assert_eq!(events.try_recv().ok(), None);
    }

    #[test]
    fn whatever_is_held_back_goes_on_evenly() {
        const HOLD: Duration = Duration::from_secs(1);
        const TIME: Duration = Duration::from_secs(4);
        let (studio, shots) = labelled(180, Label::Time);
        studio.order(0, Some(order(1_000_000)));
        let (viewer, events) = viewer();
        viewer.hold(HOLD);
        // Many of them arrive a lot later than others, some of them after the next ones, and all
        // of them in time.
        let begin = Instant::now();
        let mut due: Vec<(Instant, Arrival)> = Vec::new();
        // When they were painted, and how long ago that was when somebody saw them.
        let mut seen: Vec<(Instant, Duration)> = Vec::new();
        // A busy computer makes fewer pictures and stands still now and then, which is nobody's
        // fault here. So many of them had their turn.
        let (mut round, mut still, mut count) = (begin, Duration::ZERO, 0);
        while begin.elapsed() < TIME {
            while let Ok(shot) = shots.try_recv() {
                count += usize::from(begin.elapsed() + HOLD < TIME);
                let late = [0, 0, 180, 60, 250, 0, 0, 90][shot.number as usize % 8];
                due.push((Instant::now() + Duration::from_millis(late), shot.into()));
            }
            let now = Instant::now();
            still = still.max(now - std::mem::replace(&mut round, now));
            for (_, arrival) in due.extract_if(.., |(time, _)| *time <= now) {
                viewer.receive(arrival);
            }
            while let Ok(event) = events.try_recv() {
                assert_eq!(event, ViewerEvent::Painted);
                let label = Scenery::read(&viewer.picture().unwrap()).unwrap();
                let delay = Duration::from_millis(Scenery::since(label).into());
                seen.push((Instant::now().checked_sub(delay).unwrap(), delay));
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert!(seen.is_sorted_by_key(|(painted, _)| *painted), "{seen:?}");
        assert!(count > 10, "there were only {count}");
        assert!(2 * seen.len() > count, "{} of {count}", seen.len());
        // From painting a picture to seeing it takes the same time for nearly all of them.
        let mut delays: Vec<Duration> = seen.into_iter().map(|(_, delay)| delay).collect();
        delays.sort_unstable();
        let (early, late) = (delays[delays.len() / 10], delays[delays.len() * 9 / 10]);
        // They arrive up to 250 ms late, and a busy computer needs a moment to decode them.
        let play = Duration::from_millis(120) + still;
        assert!(early + play > HOLD, "{early:?}, stood still for {still:?}");
        assert!(late < early + play, "{early:?} to {late:?}, {still:?}");
        let figures = viewer.figures();
        assert_eq!((figures.starts, figures.repairs), (0, 0), "{figures:?}");
        assert_eq!(figures.hold, HOLD);
    }

    #[test]
    fn what_is_missing_is_noticed_before_its_turn() {
        let (report, events) = mpsc::channel();
        let mut worker = worker(move |event| drop(report.send(event)));
        worker.hold = Duration::from_secs(1);
        worker.last = Some((0, 0, Duration::ZERO));
        worker.anchor = Some(0);
        worker.shelve(arrival(1));
        assert_eq!(worker.gap(), None);
        worker.shelve(arrival(4));
        worker.shelve(arrival(3));
        assert_eq!(worker.gap(), Some(3));
        // It is not the turn of any of them, and what is missing may still come.
        assert!(worker.catch_up());
        assert_eq!(worker.shelf.len(), 3);
        assert_eq!(worker.missing.map(|(number, _)| number), Some(3));
        worker.shelve(arrival(2));
        assert!(worker.catch_up());
        assert_eq!((worker.gap(), worker.missing), (None, None));
        // If it does not, somebody hears of it.
        worker.shelve(arrival(6));
        let since = Instant::now().checked_sub(Duration::from_millis(600));
        worker.missing = since.map(|since| (6, since));
        assert!(worker.catch_up());
        assert!(is_lost(&events), "nobody has noticed");
    }

    /// The thread of a viewer that nobody has started.
    fn worker(report: impl Fn(ViewerEvent) + Send + 'static) -> Worker {
        let (_inbox, messages) = mpsc::channel();
        Worker {
            inbox: messages,
            shared: Arc::default(),
            report: Box::new(report),
            decoder: None,
            failures: 0,
            shelf: Vec::new(),
            last: None,
            anchor: None,
            kept: VecDeque::new(),
            starts: 0,
            repairs: 0,
            missing: None,
            asked: None,
            pieced: None,
            trip: Duration::ZERO,
            effort: Duration::ZERO,
            history: VecDeque::new(),
            quickest: Quickest::default(),
            hold: Duration::ZERO,
            patience: UNSEEN,
            knock: Instant::now(),
        }
    }

    /// A picture in which there is nothing.
    fn arrival(number: u32) -> Arrival {
        Arrival {
            layer: 0,
            number,
            base: number.checked_sub(1),
            is_kept: false,
            is_spare: false,
            time: Duration::from_millis(16) * number,
            size: Size::new(2, 2),
            format: Format::Av1,
            data: Bytes::new(),
            is_pieced: false,
            trip: Duration::ZERO,
        }
    }

    #[test]
    fn pieces_may_take_another_way_first() {
        let (sender, events) = mpsc::channel();
        let mut worker = worker(move |event| sender.send(event).unwrap());
        worker.last = Some((0, 7, Duration::from_millis(112)));
        worker.shelve(arrival(9));
        assert!(worker.catch_up());
        // Something is missing for longer than usual.
        let since = Instant::now().checked_sub(2 * super::PATIENCE).unwrap();
        worker.missing = Some((9, since));
        let mut pieced = arrival(10);
        pieced.is_pieced = true;
        worker.shelve(pieced);
        assert!(worker.catch_up());
        events.try_recv().unwrap_err();
        worker.missing = since.checked_sub(PATIENCE_PIECES).map(|since| (9, since));
        assert!(worker.catch_up());
        assert!(is_lost(&events), "nobody has noticed");
    }

    #[test]
    fn a_show_is_seen_in_the_same_place_in_every_size() {
        let screens = [
            (1920, 1080),
            (2560, 1440),
            (1366, 768),
            (1920, 1200),
            (3440, 1440),
            (2560, 1080),
            (1280, 1024),
            (3024, 1964),
            (1080, 1920),
            // Windows have any size.
            (1003, 617),
            (640, 1175),
        ];
        let rooms = [(1386, 780), (1920, 1080), (668, 376), (940, 1100)];
        for (width, height) in screens {
            let sizes: Vec<Size> = crate::fidelity::sizes(Size::new(width, height)).collect();
            for (across, down) in rooms {
                let mut known = Size::default();
                let places = sizes.iter().map(|size| {
                    known = shape(known, *size);
                    known.filling(Size::new(across, down))
                });
                let mut places: Vec<Size> = places.collect();
                places.dedup();
                assert_eq!(places.len(), 1, "{width} x {height}: {places:?}");
            }
        }
        // Something else has another shape at once.
        let wide = shape(Size::default(), Size::new(720, 406));
        assert_eq!(wide, Size::new(16, 9));
        assert_eq!(shape(wide, Size::new(1200, 1000)), Size::new(1200, 1000));
    }

    #[test]
    fn whoever_is_too_slow_skips_a_part() {
        let mut worker = worker(|_| {});
        worker.effort = Duration::from_millis(3);
        // The network has stood still for a second. That is made up for quickly.
        worker.shelf = (1..60).map(arrival).collect();
        assert!(!worker.is_behind(&arrival(0)));
        // This computer would need more than a second for it.
        worker.effort = Duration::from_millis(20);
        assert!(worker.is_behind(&arrival(0)));
        // A few pictures are no problem.
        assert!(!worker.is_behind(&arrival(30)));
    }

    #[test]
    fn damage_does_not_stop_a_show() {
        let (studio, shots) = studio(180);
        studio.order(0, Some(order(1_000_000)));
        let (viewer, events) = viewer();
        for _ in 0..5 {
            viewer.receive(shots.recv_timeout(PATIENCE).unwrap().into());
        }
        let mut damaged: Arrival = shots.recv_timeout(PATIENCE).unwrap().into();
        damaged.data = Bytes::from_static(&[0, 0, 0, 1, 0x65, 0xff, 0x12, 0x00, 0x99]);
        viewer.receive(damaged);
        // Whether the decoder complains or not, a fresh start repairs everything.
        studio.refresh(0);
        loop {
            let arrival: Arrival = shots.recv_timeout(PATIENCE).unwrap().into();
            let is_start = arrival.base.is_none();
            viewer.receive(arrival);
            if is_start {
                break;
            }
        }
        thread::sleep(Duration::from_millis(200));
        while events.try_recv().is_ok() {}
        viewer.receive(shots.recv_timeout(PATIENCE).unwrap().into());
        assert_eq!(events.recv_timeout(PATIENCE), Ok(ViewerEvent::Painted));
        assert!(Scenery::read(&viewer.picture().unwrap()).is_some());
    }
}
