//! A film that somebody watches.
//!
//! The [projector](crate::project) makes pictures and sound ahead of time, as long as there is room
//! for them. Three threads stand between it and whoever watches: one hears what it says, one
//! fetches the bytes that it asks for, and one shows every picture when it is its turn. The sound
//! sets the pace, because everybody hears when it is stretched.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lanlah_punctual::{Precision, Turn};
use serde::{Deserialize, Serialize};

use crate::booth::{Booth, Projection, Watchman};
use crate::canvas::Canvas;
use crate::clock::{Clock, SILENT};
use crate::contents::{Contents, Key, Kind};
use crate::native::Wish;
use crate::script::{self, News, Order};
use crate::{Source, Trouble};

/// Pictures that are ready before it is their turn. Large ones take more memory, so there are fewer
/// of them.
const AHEAD: u32 = 10;
const FEW: u32 = 5;
const LARGE: u64 = 2600 * 1500;
/// Samples that are ready before they are heard, and how many have to fit before more are made.
const SOUND: u64 = 48_000;
const PORTION: u64 = 4_800;
/// Samples that may be missing between two pieces of sound before that is filled with silence, and
/// how long a silence can be.
const GAP: i64 = 960;
const MOST_SILENCE: i64 = 48_000 * 20;
/// The film begins as soon as there is so much of both.
const ENOUGH_PICTURES: usize = 3;
const ENOUGH_SOUND: u64 = 12_000;
/// When a picture is so much too late that should be there, the film waits for it.
const LATE: i64 = 120_000;
/// How often everything is looked at while nothing else happens.
const LOOK: Duration = Duration::from_millis(15);
/// Sizes in which pictures are made, by their longer side. A window that changes its size should
/// not change that all the time.
const SIDES: [u32; 7] = [480, 720, 1080, 1440, 1920, 2560, 3840];

/// Plays the sound of a film.
pub trait Ear: Send + Sync {
    /// Takes pairs of samples for both ears, 48000 of them for a second. They are heard one after
    /// the other, as long as it [runs](Self::run).
    fn take(&self, samples: &[[f32; 2]]);

    /// Forgets everything that was not heard yet, and begins to count anew.
    fn clear(&self);

    /// Goes on, or stands still.
    fn run(&self, runs: bool);

    /// How many pairs are heard since it was cleared, and when exactly so many of them are. That can
    /// be a moment from now, because speakers need a while.
    fn heard(&self) -> (u64, Instant);
}

/// How to get to another place in a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// To this very picture, and on from there.
    Exact,
    /// Only to a picture close to it, as quickly as possible.
    Key,
}

/// Something happened to a film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilmEvent {
    /// There is a new picture to look at.
    Painted,
    /// Something in its [state](State) is different now.
    Changed,
}

/// How a film is doing.
#[derive(Clone, Debug, Default, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "all combinations are possible"
)]
pub struct State {
    /// What is in it, as soon as that is known.
    pub contents: Option<Arc<Contents>>,
    /// Why it cannot go on.
    pub trouble: Option<Trouble>,
    /// How its pictures are encoded, if nobody can decode that. The sound may still be heard.
    pub unknown: Option<String>,
    /// Who decodes its pictures.
    pub maker: String,
    /// Where it is, in microseconds.
    pub time: i64,
    /// When the picture begins that is seen at the moment.
    pub seen: i64,
    /// Whether that belongs to where the film is. Otherwise, the right one is still on its way.
    pub is_shown: bool,
    /// Whether it should be playing.
    pub is_playing: bool,
    /// Whether it cannot, because something of it is not there yet.
    pub is_waiting: bool,
    /// Whether it has come to its end.
    pub is_over: bool,
    /// Whether somebody is looking for a place in it.
    pub is_sought: bool,
    /// The track whose sound is heard.
    pub sound: Option<u32>,
}

/// A picture that is ready.
struct Shot {
    time: i64,
    canvas: Arc<Canvas>,
}

/// What is known about the sound at the moment.
#[derive(Default)]
struct Sound {
    /// Samples that the projector may make and has made, since the film was opened.
    granted: u64,
    received: u64,
    /// Those that were handed over since the last time that somebody went somewhere else, and when
    /// the first of them belongs.
    taken: u64,
    begin: Option<i64>,
    is_over: bool,
}

impl Sound {
    /// Hands over samples that belong to a time. Some films are silent in the beginning or in
    /// between without saying so, and then this is.
    fn take(&mut self, begin: i64, time: i64, samples: &[[f32; 2]], ear: &dyn Ear) {
        let begin = *self.begin.get_or_insert(begin);
        let expected = begin + self.taken as i64 * 1000 / 48;
        let gap = (time - expected) * 48 / 1000;
        // At the very beginning, nobody hears a break.
        let samples = if gap > GAP || gap > 0 && self.taken == 0 {
            let silence = vec![[0.0; 2]; gap.min(MOST_SILENCE) as usize];
            self.taken += silence.len() as u64;
            ear.take(&silence);
            samples
        } else if gap < -GAP {
            &samples[samples.len().min(gap.unsigned_abs() as usize)..]
        } else {
            samples
        };
        self.taken += samples.len() as u64;
        ear.take(samples);
    }
}

struct Shared {
    state: State,
    /// Counts how often somebody went somewhere else.
    turn: u32,
    way: Way,
    clock: Clock,
    shots: VecDeque<Shot>,
    /// Pictures that the projector may make and has made.
    granted: u64,
    received: u64,
    is_over: bool,
    /// Whether nothing of this turn was seen yet.
    is_fresh: bool,
    /// When the picture begins that is seen at the moment.
    seen: i64,
    picture: Option<Arc<Canvas>>,
    sound: Sound,
    keys: Arc<Vec<Key>>,
    fit: (u32, u32),
    is_quitting: bool,
}

/// What all threads share.
struct Desk {
    shared: Mutex<Shared>,
    changed: Condvar,
    orders: Mutex<Box<dyn Write + Send>>,
    source: Arc<dyn Source>,
    ear: Option<Arc<dyn Ear>>,
    report: Box<dyn Fn(FilmEvent) + Send + Sync>,
    /// The number of the last question of the projector.
    asked: AtomicU32,
    is_quitting: AtomicBool,
    /// Ends the process of the projector.
    watchman: Mutex<Option<Watchman>>,
}

/// A film that somebody watches, until it is dropped.
pub struct Film {
    desk: Arc<Desk>,
    threads: Vec<JoinHandle<()>>,
}

impl fmt::Debug for Film {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Film").finish_non_exhaustive()
    }
}

fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Film {
    /// Opens a film and begins to play it from a time on, in microseconds.
    ///
    /// `report` is called from the threads of the film, so it has to return quickly.
    ///
    /// # Errors
    ///
    /// Fails when there is nothing to start a projector with.
    pub fn open(
        source: Arc<dyn Source>,
        ear: Option<Arc<dyn Ear>>,
        booth: &Booth,
        wish: Wish,
        begin: i64,
        report: impl Fn(FilmEvent) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let Projection {
            orders,
            news,
            watchman,
        } = booth.start(false)?;
        let size = source.size();
        let desk = Arc::new(Desk {
            shared: Mutex::new(Shared {
                state: State {
                    time: begin,
                    is_playing: true,
                    is_waiting: true,
                    ..State::default()
                },
                turn: 0,
                way: Way::Exact,
                clock: Clock::at(begin),
                shots: VecDeque::new(),
                granted: 0,
                received: 0,
                is_over: false,
                is_fresh: true,
                seen: begin,
                picture: None,
                sound: Sound::default(),
                keys: Arc::default(),
                fit: (1920, 1920),
                is_quitting: false,
            }),
            changed: Condvar::new(),
            orders: Mutex::new(orders),
            source,
            ear,
            report: Box::new(report),
            asked: AtomicU32::new(0),
            is_quitting: AtomicBool::new(false),
            watchman: Mutex::new(Some(watchman)),
        });
        desk.order(&Order::Open { size, wish }, &[]);
        let (questions, asked) = mpsc::channel();
        let mut film = Self {
            desk: Arc::clone(&desk),
            threads: Vec::with_capacity(3),
        };
        let (listening, fetching) = (Arc::clone(&desk), Arc::clone(&desk));
        let booth = booth.clone();
        // If one of them cannot be started, those before it end together with the film.
        film.start("film news", move || {
            listening.listen(news, &questions, &booth, wish);
        })?;
        film.start("film bytes", move || fetching.fetch(&asked))?;
        film.start("film", move || desk.show())?;
        Ok(film)
    }

    fn start(&mut self, name: &str, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let thread = thread::Builder::new().name(name.to_owned());
        self.threads.push(thread.spawn(work)?);
        Ok(())
    }

    /// How it is doing.
    #[must_use]
    pub fn state(&self) -> State {
        let shared = lock(&self.desk.shared);
        let mut state = shared.state.clone();
        state.seen = shared.seen;
        state.is_shown = !shared.is_fresh;
        if !state.is_sought {
            state.time = shared.time(Instant::now());
        }
        state
    }

    /// The picture that is seen at the moment.
    #[must_use]
    pub fn picture(&self) -> Option<Arc<Canvas>> {
        lock(&self.desk.shared).picture.clone()
    }

    /// The places where it can begin, as far as they are known.
    #[must_use]
    pub fn keys(&self) -> Arc<Vec<Key>> {
        Arc::clone(&lock(&self.desk.shared).keys)
    }

    /// Goes on. After the end, it begins anew.
    pub fn play(&self) {
        let shared = lock(&self.desk.shared);
        if shared.state.is_over || shared.way == Way::Key {
            let time = if shared.state.is_over {
                0
            } else {
                shared.state.time
            };
            drop(shared);
            self.desk.go(time, Way::Exact);
        } else {
            drop(shared);
        }
        self.desk.change(|shared| shared.state.is_playing = true);
    }

    /// Stands still.
    pub fn pause(&self) {
        self.desk.change(|shared| shared.state.is_playing = false);
    }

    /// Goes to another place, in microseconds, and on from there if it is playing.
    pub fn go(&self, time: i64) {
        self.desk.go(time, Way::Exact);
    }

    /// Shows what it looks like somewhere, as quickly as possible. It stands still until somebody
    /// [decides](Self::go) where to go on.
    pub fn seek(&self, time: i64) {
        self.desk.go(time, Way::Key);
    }

    /// Plays the sound of another track, or none.
    pub fn choose_sound(&self, track: Option<u32>) {
        let kind = Kind::Sound;
        self.desk.order(&Order::Choose { kind, track }, &[]);
        let time = {
            let mut shared = lock(&self.desk.shared);
            shared.state.sound = track;
            shared.time(Instant::now())
        };
        self.desk.go(time, Way::Exact);
    }

    /// Says how many pixels there are for it on the screen, so that nobody makes more of them than
    /// are seen.
    pub fn fit(&self, width: u32, height: u32) {
        let longest = width.max(height);
        let side = SIDES.into_iter().find(|side| *side >= longest);
        let side = side.unwrap_or(u32::MAX);
        let mut shared = lock(&self.desk.shared);
        if shared.fit == (side, side) {
            return;
        }
        shared.fit = (side, side);
        drop(shared);
        let order = Order::Fit {
            width: side,
            height: side,
        };
        self.desk.order(&order, &[]);
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.desk.is_quitting.store(true, Ordering::Relaxed);
        self.desk.change(|shared| shared.is_quitting = true);
        if let Some(ear) = &self.desk.ear {
            ear.run(false);
            ear.clear();
        }
        // Nobody says anything any more, so the projector ends, and whoever listens to it as well.
        *lock(&self.desk.orders) = Box::new(io::sink());
        drop(lock(&self.desk.watchman).take());
        for thread in self.threads.drain(..) {
            drop(thread.join());
        }
    }
}

impl Shared {
    /// Where the film is.
    fn time(&self, now: Instant) -> i64 {
        let duration = self.state.contents.as_ref().and_then(|c| c.duration);
        self.clock.now(now).clamp(0, duration.unwrap_or(i64::MAX))
    }

    /// Whether it plays the sound of a track at all.
    const fn has_sound(&self) -> bool {
        self.state.sound.is_some() && !self.sound.is_over
    }
}

impl Desk {
    fn order(&self, order: &Order, load: &[u8]) {
        // If nobody hears it, whoever listens notices that as well.
        drop(script::send(&mut *lock(&self.orders), order, load));
    }

    /// Changes something and tells everybody.
    fn change(&self, change: impl FnOnce(&mut Shared)) {
        change(&mut lock(&self.shared));
        self.changed.notify_all();
        if !self.is_quitting.load(Ordering::Relaxed) {
            (self.report)(FilmEvent::Changed);
        }
    }

    fn go(&self, time: i64, way: Way) {
        let mut shared = lock(&self.shared);
        let duration = shared.state.contents.as_ref().and_then(|c| c.duration);
        let time = time.clamp(0, duration.unwrap_or(i64::MAX));
        shared.turn += 1;
        shared.way = way;
        shared.clock = Clock::at(time);
        shared.shots.clear();
        shared.is_over = false;
        shared.is_fresh = true;
        shared.sound.begin = None;
        shared.sound.taken = 0;
        shared.sound.is_over = false;
        shared.state.time = time;
        shared.state.is_over = false;
        shared.state.is_sought = way == Way::Key;
        shared.state.is_waiting = way == Way::Exact;
        if let Some(ear) = &self.ear {
            ear.run(false);
            ear.clear();
        }
        let turn = shared.turn;
        // In this order, whatever comes next belongs to this turn.
        if shared.state.contents.is_some() {
            self.order(&Order::Go { turn, time, way }, &[]);
        }
        drop(shared);
        self.changed.notify_all();
        (self.report)(FilmEvent::Changed);
    }

    // --- Listening ----------------------------------------------------------------------------

    /// Hears everything that the projector says.
    fn listen(
        &self,
        mut news: Box<dyn Read + Send>,
        questions: &Sender<(u32, u64, u32)>,
        booth: &Booth,
        mut wish: Wish,
    ) {
        Turn::Early.take();
        loop {
            let mut heard = io::BufReader::with_capacity(1 << 20, news);
            while let Ok(Some((said, load))) = script::receive(&mut heard) {
                self.hear(said, load, questions);
            }
            if self.is_quitting.load(Ordering::Relaxed) {
                return;
            }
            // The drivers of graphics cards are not always as good as they should be.
            if !std::mem::take(&mut wish.has_help) {
                break;
            }
            match self.begin_anew(booth, wish) {
                Some(next) => news = next,
                None => break,
            }
            tracing::warn!("a film has broken its projector, and goes on without a graphics card");
        }
        self.change(|shared| {
            shared.state.trouble.get_or_insert(Trouble::Crashed);
            shared.state.is_playing = false;
        });
    }

    /// Lets another projector go on where the film is.
    fn begin_anew(&self, booth: &Booth, wish: Wish) -> Option<Box<dyn Read + Send>> {
        let Projection {
            orders,
            news,
            watchman,
        } = booth.start(false).ok()?;
        let mut shared = lock(&self.shared);
        if shared.is_quitting {
            return None;
        }
        // All of this happens before anybody can close the film, or after that.
        *lock(&self.orders) = orders;
        *lock(&self.watchman) = Some(watchman);
        shared.state.time = shared.time(Instant::now());
        shared.state.contents = None;
        shared.state.is_waiting = true;
        shared.clock = Clock::at(shared.state.time);
        shared.shots.clear();
        (shared.granted, shared.received) = (0, 0);
        shared.sound = Sound::default();
        drop(shared);
        let size = self.source.size();
        self.order(&Order::Open { size, wish }, &[]);
        Some(news)
    }

    fn hear(&self, news: News, load: Vec<u8>, questions: &Sender<(u32, u64, u32)>) {
        match news {
            News::Wants {
                number,
                offset,
                length,
            } => {
                self.asked.store(number, Ordering::Relaxed);
                // Whoever fetches them only ends together with the film.
                let _ends_together = questions.send((number, offset, length));
            }
            News::Opened {
                contents,
                sound,
                unknown,
                maker,
                ..
            } => self.opened(contents, sound, unknown, maker),
            News::Maker(maker) => lock(&self.shared).state.maker = maker,
            News::Keys(keys) => lock(&self.shared).keys = Arc::new(keys),
            News::Picture {
                is_glance,
                turn,
                time,
                width,
                height,
                ..
            } => {
                let canvas = Canvas::of(width, height, load).map(Arc::new);
                let mut shared = lock(&self.shared);
                shared.received += u64::from(!is_glance);
                let Some(canvas) = canvas.filter(|_| turn == shared.turn) else {
                    drop(shared);
                    return self.changed.notify_all();
                };
                if shared.way == Way::Key {
                    shared.seen = time;
                    shared.is_fresh = false;
                    shared.picture = Some(canvas);
                    drop(shared);
                    return (self.report)(FilmEvent::Painted);
                }
                shared.shots.push_back(Shot { time, canvas });
                drop(shared);
                self.changed.notify_all();
            }
            News::Sound { turn, time } => {
                let samples = script::to_samples(&load);
                let mut shared = lock(&self.shared);
                shared.sound.received += samples.len() as u64;
                if turn == shared.turn
                    && let Some(ear) = &self.ear
                {
                    let begin = shared.state.time;
                    shared.sound.take(begin, time, &samples, &**ear);
                }
                drop(shared);
                self.changed.notify_all();
            }
            News::Over { turn, kind } => {
                let mut shared = lock(&self.shared);
                if turn == shared.turn {
                    match kind {
                        Kind::Pictures => shared.is_over = true,
                        _ => shared.sound.is_over = true,
                    }
                }
                drop(shared);
                self.changed.notify_all();
            }
            News::Failed(trouble) => self.change(|shared| {
                shared.state.trouble = Some(trouble);
                shared.state.is_playing = false;
            }),
            News::Part { .. } | News::Done => {}
        }
    }

    /// It is known now what is in the film.
    fn opened(
        &self,
        contents: Contents,
        sound: Option<u32>,
        unknown: Option<String>,
        maker: String,
    ) {
        if contents.bits > 0 {
            self.source.pace(contents.bits / 8);
        }
        let (time, (width, height)) = {
            let mut shared = lock(&self.shared);
            shared.is_over = contents.usual(Kind::Pictures).is_none() || unknown.is_some();
            shared.state.contents = Some(Arc::new(contents));
            shared.state.sound = sound.filter(|_| self.ear.is_some());
            shared.state.unknown = unknown;
            shared.state.maker = maker;
            (shared.state.time, shared.fit)
        };
        self.order(&Order::Fit { width, height }, &[]);
        self.go(time, Way::Exact);
    }

    // --- Fetching -----------------------------------------------------------------------------

    /// Fetches the bytes that the projector asks for.
    fn fetch(&self, asked: &Receiver<(u32, u64, u32)>) {
        while let Ok(question) = asked.recv() {
            // Only the last one still counts.
            let (number, offset, length) = asked.try_iter().last().unwrap_or(question);
            let is_wanted = || {
                self.asked.load(Ordering::Relaxed) == number
                    && !self.is_quitting.load(Ordering::Relaxed)
            };
            if !is_wanted() {
                continue;
            }
            let mut bytes = vec![0; length as usize];
            match self.source.read(offset, &mut bytes, &is_wanted) {
                Ok(count) => {
                    bytes.truncate(count);
                    self.order(&Order::Bytes { number }, &bytes);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    tracing::info!(%error, "a film cannot be read");
                    self.order(&Order::NoBytes { number }, &[]);
                }
            }
        }
    }

    // --- Showing ------------------------------------------------------------------------------

    /// Shows every picture when it is its turn.
    fn show(&self) {
        // This takes next to no time. All pictures are there already.
        Turn::First.take();
        // While it plays, a sixtieth of a second matters.
        let mut exact = None;
        let mut shared = lock(&self.shared);
        while !shared.is_quitting {
            if shared.clock.is_running() {
                exact.get_or_insert_with(Precision::new);
            } else {
                exact = None;
            }
            let now = Instant::now();
            let before = (shared.state.is_waiting, shared.state.is_over);
            let has_painted = self.advance(&mut shared, now);
            let has_changed = before != (shared.state.is_waiting, shared.state.is_over);
            let room = Self::grant(&mut shared, self.ear.as_deref());
            let wait = Self::rest(&shared, now);
            if has_painted || has_changed || room.is_some() {
                drop(shared);
                if let Some(room) = room {
                    self.order(&room, &[]);
                }
                if has_painted {
                    (self.report)(FilmEvent::Painted);
                }
                if has_changed {
                    (self.report)(FilmEvent::Changed);
                }
                shared = lock(&self.shared);
                // Something may have come in the meantime, so this does not wait yet.
                continue;
            }
            let waited = self.changed.wait_timeout(shared, wait);
            (shared, _) = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Goes on with the film as far as it is time for that. Returns whether there is another
    /// picture to see.
    fn advance(&self, shared: &mut Shared, now: Instant) -> bool {
        if shared.way == Way::Key || shared.state.contents.is_none() {
            return false;
        }
        let ear = self.ear.as_deref();
        let heard = ear.filter(|_| shared.has_sound() || shared.sound.taken > 0);
        let heard = heard.map(Ear::heard);
        // What the speakers have left to play.
        let left = heard.map_or(0, |(count, _)| shared.sound.taken.saturating_sub(count));
        if shared.clock.is_running()
            && let (Some((count, at)), Some(begin)) = (heard, shared.sound.begin)
        {
            let passed = now.saturating_duration_since(at);
            // Without speakers, or after the last sound, the clock goes on by itself.
            if left > 0 && passed < SILENT {
                let still = at.saturating_duration_since(now);
                let passed = passed.as_micros() as i64 - still.as_micros() as i64;
                let time = begin + (count as i64) * 1000 / 48 + passed;
                shared.clock.follow(now, time);
            }
        }
        let has_painted = Self::turn_pages(shared, now);

        let is_ready = |shared: &Shared, pictures: usize, sound: u64| {
            let has_pictures = shared.is_over || shared.shots.len() >= pictures;
            has_pictures && (!shared.has_sound() || left >= sound)
        };
        let is_done = shared.is_over && shared.shots.is_empty();
        if is_done && !shared.has_sound() && left == 0 && !shared.state.is_over {
            self.halt(shared, now);
            shared.state.is_over = true;
            shared.state.is_playing = false;
            shared.state.is_waiting = false;
            return has_painted;
        }
        if !shared.state.is_playing {
            self.halt(shared, now);
            shared.state.is_waiting = shared.is_fresh && !is_done;
            return has_painted;
        }
        if shared.clock.is_running() {
            // Something should be seen by now, or there is nothing left to hear.
            let next = shared.shots.front().map(|shot| shot.time);
            let is_late = next.is_none() && !shared.is_over && shared.is_behind(now);
            if is_late || shared.has_sound() && left == 0 && shared.sound.begin.is_some() {
                self.halt(shared, now);
                shared.state.is_waiting = true;
            }
        } else if is_ready(shared, ENOUGH_PICTURES, ENOUGH_SOUND) {
            shared.clock.run(now);
            shared.state.is_waiting = false;
            if let Some(ear) = ear.filter(|_| left > 0) {
                ear.run(true);
            }
        } else {
            shared.state.is_waiting = true;
        }
        has_painted
    }

    /// Takes the picture whose turn it is, and leaves out those that are too late.
    fn turn_pages(shared: &mut Shared, now: Instant) -> bool {
        let time = shared.clock.now(now);
        let mut shown = None;
        // The first one is seen at once, so that nobody looks at the place they came from.
        while let Some(shot) = shared.shots.front()
            && (shot.time <= time || shared.is_fresh)
        {
            shared.is_fresh = false;
            shown = shared.shots.pop_front();
        }
        let has_shown = shown.is_some();
        if let Some(shot) = shown {
            shared.seen = shot.time;
            shared.picture = Some(shot.canvas);
        }
        has_shown
    }

    /// Stands still.
    fn halt(&self, shared: &mut Shared, now: Instant) {
        if shared.clock.is_running() {
            shared.clock.stop(now);
            if let Some(ear) = &self.ear {
                ear.run(false);
            }
        }
    }

    /// For how much more there is room.
    fn grant(shared: &mut Shared, ear: Option<&dyn Ear>) -> Option<Order> {
        if shared.way == Way::Key || shared.state.contents.is_none() {
            return None;
        }
        let (width, height) = shared.picture.as_ref().map_or((0, 0), |p| p.size());
        let is_large = u64::from(width) * u64::from(height) > LARGE;
        let ahead = if is_large { FEW } else { AHEAD };
        let waiting = shared.granted.saturating_sub(shared.received) + shared.shots.len() as u64;
        let pictures = u64::from(ahead).saturating_sub(waiting) as u32;
        let samples = ear.map_or(0, |ear| {
            let left = shared.sound.taken.saturating_sub(ear.heard().0);
            let coming = shared.sound.granted.saturating_sub(shared.sound.received);
            SOUND.saturating_sub(left + coming)
        });
        let samples = if samples >= PORTION { samples } else { 0 };
        if pictures == 0 && samples == 0 {
            return None;
        }
        shared.granted += u64::from(pictures);
        shared.sound.granted += samples;
        Some(Order::Room {
            pictures,
            samples: samples as u32,
        })
    }

    /// How long nothing has to be done, if nothing happens.
    fn rest(shared: &Shared, now: Instant) -> Duration {
        if !shared.clock.is_running() {
            return 4 * LOOK;
        }
        let time = shared.clock.now(now);
        let next = shared.shots.front().map(|shot| shot.time - time);
        let next = next.map_or(LOOK, |wait| Duration::from_micros(wait.max(0) as u64));
        next.clamp(Duration::from_micros(500), LOOK)
    }
}

impl Shared {
    /// Whether the picture that is seen should have gone long ago.
    fn is_behind(&self, now: Instant) -> bool {
        let look = self.state.contents.as_ref().and_then(|contents| {
            let track = contents.usual(Kind::Pictures)?;
            track.look
        });
        let rate = look.map_or(0.0, |look| look.rate);
        let length = if rate > 0.0 {
            (1e6 / rate) as i64
        } else {
            40_000
        };
        self.clock.now(now) - self.seen > LATE.max(3 * length)
    }
}
