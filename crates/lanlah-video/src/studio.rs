//! Shows something to others.
//!
//! One thread takes pictures of a screen and has them encoded. Everybody who
//! watches gets the same pictures, unless some have much less room than others:
//! then there are two layers, a good one and a light one. While nobody watches,
//! nothing is captured and nothing is encoded.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use bytes::Bytes;
use lanlah_punctual::{Rush, Turn};

use crate::audit::Audit;
use crate::capture::{self, Capture, Target};
use crate::codec::{self, Base, Content, Encode, Encoded, Image, Outlet, Recipe, VideoError};
use crate::fidelity::{EncodedBy, Fidelity, Tailor};
use crate::format::{Format, Formats};
use crate::making::{Maker, Makings};
use crate::mood::Mood;
use crate::pace::Pace;
use crate::picture::Size;
use crate::purse::Purse;

/// How many layers there can be.
pub const LAYERS: usize = 2;
/// How long to wait for a change. Messages have to wait as long.
const PATIENCE: Duration = Duration::from_millis(40);
/// A picture that does not change any more is sent again a few times, because
/// it gets better each time.
const TOUCHES: u32 = 6;
/// Time between these.
const TOUCH: Duration = Duration::from_millis(120);
/// Bits per second until it is known what is shown.
const ANYTHING: u32 = 20_000_000;
/// How often the graphics adapter may fail before the processor does everything.
const CHANCES: u32 = 3;
/// With fewer pictures per second, nobody should do without any.
const FLUENT: u32 = 20;

/// What a layer has to look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    /// Bits per second.
    pub bits: u32,
    /// The largest place it is shown in.
    pub room: Size,
    /// The formats that everybody who gets it can show.
    pub formats: Formats,
    /// Whether somebody would like to do without every second picture. Some encoders make such
    /// ones in any case.
    pub has_spares: bool,
    /// So much later may a picture arrive without anybody noticing. Then large ones do not have
    /// to be coarse.
    pub patience: Duration,
}

/// An encoded picture on its way to those who watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    /// The layer it belongs to.
    pub layer: usize,
    /// Counts the pictures of the layer.
    pub number: u32,
    /// The number of the picture on which it builds. Anybody can begin with one that builds on
    /// nothing.
    pub base: Option<u32>,
    /// The numbers of the pictures on which [another one](Studio::repair) can still build from
    /// now on. If this one is among them, it stays for a while.
    pub kept: Vec<u32>,
    /// Whether no other builds on it, so that anybody can do without it.
    pub is_spare: bool,
    /// When it was taken, since the beginning of the show.
    pub time: Duration,
    /// How long encoding took.
    pub spent: Duration,
    /// Its size.
    pub size: Size,
    /// How it is encoded.
    pub format: Format,
    /// The picture itself.
    pub data: Bytes,
}

/// Something happened in a studio.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StudioEvent {
    /// There is a new picture.
    Shot(Shot),
    /// The show cannot go on.
    Ended(VideoError),
}

enum Message {
    Fidelity(Fidelity),
    Order(usize, Option<Order>),
    Refresh(usize),
    Repair(usize, u32),
    Quit,
}

/// Who hears about everything that happens.
type Report = Arc<dyn Fn(StudioEvent) + Send + Sync>;

/// Shows something to others until it is dropped.
#[derive(Debug)]
pub struct Studio {
    inbox: Sender<Message>,
    most: Arc<AtomicU32>,
    makings: Makings,
    thread: Option<JoinHandle<()>>,
}

impl Studio {
    /// Prepares a show. It begins as soon as there is an [`Order`].
    ///
    /// # Errors
    ///
    /// Fails when the system does not have a thread to spare.
    pub fn open(
        target: Target,
        fidelity: Fidelity,
        report: impl Fn(StudioEvent) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let (inbox, messages) = mpsc::channel();
        let most = Arc::new(AtomicU32::new(fidelity.bits.unwrap_or(ANYTHING)));
        let limit = Arc::clone(&most);
        let makings = Makings::default();
        let own = makings.clone();
        let thread = thread::Builder::new()
            .name("studio".to_owned())
            .spawn(move || {
                // What captures and encodes never leaves the thread.
                let worker = Worker {
                    target,
                    fidelity,
                    inbox: messages,
                    report: Arc::new(report),
                    most: limit,
                    makings: own,
                    capture: None,
                    layers: [None, None],
                    trails: Default::default(),
                    mood: Mood::default(),
                    failures: 0,
                    start: Instant::now(),
                    changed: None,
                    touches: 0,
                    turn: Turn::Usual,
                };
                worker.run();
            })?;
        Ok(Self {
            inbox,
            most,
            makings,
            thread: Some(thread),
        })
    }

    fn tell(&self, message: Message) {
        // The thread ends by itself when the show cannot go on.
        drop(self.inbox.send(message));
    }

    /// How many bits per second make sense for this show.
    #[must_use]
    pub fn most(&self) -> u32 {
        self.most.load(Ordering::Relaxed)
    }

    /// How the show is being made, now and later.
    #[must_use]
    pub fn makings(&self) -> Makings {
        self.makings.clone()
    }

    /// Changes how good it should be.
    pub fn set_fidelity(&self, fidelity: Fidelity) {
        self.tell(Message::Fidelity(fidelity));
    }

    /// Changes what a layer has to look like, or ends it.
    pub fn order(&self, layer: usize, order: Option<Order>) {
        self.tell(Message::Order(layer, order));
    }

    /// Makes the next picture of a layer one that does not build on others.
    pub fn refresh(&self, layer: usize) {
        self.tell(Message::Refresh(layer));
    }

    /// Makes the next picture of a layer one that builds on an older one with this number,
    /// because somebody has missed what came after that. If that is not possible or not worth
    /// it, it builds on nothing.
    pub fn repair(&self, layer: usize, number: u32) {
        self.tell(Message::Repair(layer, number));
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.tell(Message::Quit);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Makes an encoder. Tests have one of their own.
type Make = fn(Recipe, Formats, bool, Outlet) -> Result<Box<dyn Encode>, VideoError>;

/// Pictures for some of those who watch.
struct Layer {
    make: Make,
    order: Order,
    tailor: Tailor,
    recipe: Recipe,
    /// What the encoder was chosen for.
    formats: Formats,
    encoder: Option<Box<dyn Encode>>,
    /// Whether it does not do what it should.
    is_stubborn: bool,
    /// The one that takes over as soon as it is ready.
    next: Option<Successor>,
    /// When the next picture is due.
    due: Instant,
    /// What the next picture should build on.
    wish: Base,
    trail: Arc<Mutex<Trail>>,
    audit: Audit,
    pace: Pace,
    purse: Purse,
}

/// An encoder that takes over from another one as soon as it is ready. That can take seconds while
/// other programs need the whole computer, and nobody should look at a show that stands still.
struct Successor {
    encoder: Box<dyn Encode>,
    recipe: Recipe,
    formats: Formats,
    /// Counts what it sends.
    bytes: Arc<AtomicU64>,
}

/// The numbers of the pictures of a layer. They go on with every encoder, and also when nobody
/// has watched for a while. Whoever comes back would take smaller ones for something old.
#[derive(Default)]
struct Trail {
    next: u32,
    /// The last one that was not spare.
    last: Option<u32>,
    /// Those that the encoder keeps, and when they were taken.
    kept: Vec<(u32, u64)>,
}

impl Trail {
    /// The next picture has this base and leaves these ones behind. Returns its number, that of
    /// its base, and those of all that are kept.
    fn follow(&mut self, encoded: &Encoded) -> (u32, Option<u32>, Vec<u32>) {
        let number = self.next;
        self.next += 1;
        let find = |time| self.kept.iter().find(|kept| kept.1 == time);
        let base = match encoded.base {
            Base::Nothing => None,
            Base::Last => self.last,
            Base::Kept(time) => find(time).map(|kept| kept.0),
        };
        if !encoded.is_spare {
            self.last = Some(number);
        }
        self.kept.push((number, encoded.time));
        self.kept
            .retain(|(_, time)| encoded.kept.contains(&Some(*time)));
        let kept = self.kept.iter().map(|kept| kept.0).collect();
        (number, base, kept)
    }
}

struct Worker {
    target: Target,
    fidelity: Fidelity,
    inbox: Receiver<Message>,
    report: Report,
    /// How many bits per second make sense.
    most: Arc<AtomicU32>,
    makings: Makings,
    capture: Option<Box<dyn Capture>>,
    layers: [Option<Layer>; LAYERS],
    trails: [Arc<Mutex<Trail>>; LAYERS],
    mood: Mood,
    /// How often the graphics adapter has failed to encode.
    failures: u32,
    start: Instant,
    /// When something changed last.
    changed: Option<Instant>,
    /// How often the last picture was sent again.
    touches: u32,
    /// When this thread has its turn.
    turn: Turn,
}

impl Worker {
    fn run(mut self) {
        if let Err(error) = self.work() {
            tracing::warn!(%error, target = ?self.target, "a show has ended");
            (self.report)(StudioEvent::Ended(error));
        }
    }

    fn work(&mut self) -> Result<(), VideoError> {
        let mut rush = None;
        loop {
            // Until the next picture is due, there is time for messages.
            let due = self.layers.iter().flatten().map(|layer| layer.due).min();
            let message = match due {
                None => {
                    self.capture = None;
                    rush = None;
                    self.inbox
                        .recv()
                        .map_err(|_gone| RecvTimeoutError::Disconnected)
                }
                Some(due) => {
                    rush.get_or_insert_with(Rush::begin);
                    let wait = due.saturating_duration_since(Instant::now());
                    self.inbox.recv_timeout(wait)
                }
            };
            match message {
                Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(message) => self.handle(&message),
                Err(RecvTimeoutError::Timeout) => {
                    let result = self.shoot();
                    if let Some(capture) = &mut self.capture {
                        capture.finish();
                    }
                    result?;
                }
            }
        }
    }

    fn handle(&mut self, message: &Message) {
        match message {
            Message::Fidelity(fidelity) => {
                self.fidelity = *fidelity;
                if let Some(capture) = &mut self.capture {
                    capture.adapt(fidelity);
                }
            }
            Message::Order(number, order) => {
                let Some(layer) = self.layers.get_mut(*number) else {
                    return;
                };
                match (layer.as_mut(), *order) {
                    (Some(layer), Some(order)) => layer.order = order,
                    (None, Some(order)) => {
                        let trail = Arc::clone(&self.trails[*number]);
                        *layer = Some(Layer::new(codec::encoder, order, trail));
                    }
                    (_, None) => {
                        *layer = None;
                        self.makings.clear(*number);
                    }
                }
            }
            Message::Refresh(number) => {
                if let Some(Some(layer)) = self.layers.get_mut(*number) {
                    layer.wish = Base::Nothing;
                }
            }
            Message::Repair(number, base) => {
                if let Some(Some(layer)) = self.layers.get_mut(*number) {
                    layer.repair(*base);
                }
            }
            Message::Quit => {}
        }
    }

    /// Takes a picture and has it encoded for every layer that is due.
    fn shoot(&mut self) -> Result<(), VideoError> {
        if self.capture.is_none() {
            self.capture = Some(capture::open(&self.target, &self.fidelity)?);
        }
        let Some(capture) = &mut self.capture else {
            return Ok(());
        };
        let is_new = capture.next(PATIENCE)?;
        let now = Instant::now();
        if is_new {
            self.changed = Some(now);
            self.touches = 0;
        }
        let Some(image) = capture.image() else {
            return Ok(());
        };
        let since = self.changed.map_or(Duration::ZERO, |time| now - time);
        let is_touch = self.touches < TOUCHES && since >= TOUCH * (self.touches + 1);
        if is_touch {
            self.touches += 1;
        }
        let source = capture.size();
        let most = self.fidelity.most(source);
        self.most.store(most, Ordering::Relaxed);
        let content = self.mood.content(self.fidelity.focus);
        let has_help = codec::HAS_ADAPTERS && self.failures < CHANCES;
        let mut spent = Duration::ZERO;
        for (number, layer) in self.layers.iter_mut().enumerate() {
            let Some(layer) = layer.as_mut().filter(|layer| layer.due <= now) else {
                continue;
            };
            let demand = layer.encoder.as_deref().and_then(Encode::demand);
            layer.tailor.note_demand(now, demand);
            let recipe = layer.tailor.fit(
                now,
                source,
                layer.order.room,
                &self.fidelity,
                content,
                layer.order.bits.min(most),
            );
            let recipe = Recipe {
                has_spares: layer.order.has_spares && recipe.rate >= FLUENT,
                patience: layer.order.patience,
                most,
                ..recipe
            };
            let interval = Duration::from_secs(1) / recipe.rate.max(1);
            // Late pictures do not make the next ones late as well.
            layer.due = (layer.due + interval).max(now);
            let encoder = layer.encoder.as_deref();
            let is_owing = encoder.is_some_and(Encode::is_owing);
            let is_needed = is_new || is_touch || is_owing;
            if !is_needed && layer.wish == Base::Last && layer.next.is_none() {
                continue;
            }
            let begin = Instant::now();
            let time = (now - self.start).as_micros() as u64;
            let desk = Desk {
                layer: number,
                start: self.start,
                report: &self.report,
                makings: &self.makings,
            };
            let result = layer
                .adapt(recipe, has_help, (image, time), desk)
                .and_then(|()| {
                    // Perhaps this was only about the next encoder, which is not ready yet.
                    let is_needed = is_needed || layer.wish != Base::Last;
                    if is_needed {
                        layer.encode(image, time)
                    } else {
                        Ok(true)
                    }
                });
            let maker = layer.encoder.as_ref().and_then(|encoder| encoder.maker());
            if let Some(maker) = maker {
                self.makings.employ(number, maker, layer.recipe.bits);
            }
            match result {
                Ok(true) => {}
                // Nothing may stay the way it was because of that.
                Ok(false) => self.touches = 0,
                Err(error) if has_help && codec::needs_help(recipe, layer.formats) => {
                    (layer.encoder, layer.next) = (None, None);
                    if let VideoError::Unsupported(why) = error {
                        // Another try would not change that.
                        tracing::info!(why, "the graphics adapter cannot encode this");
                        self.failures = CHANCES;
                    } else {
                        tracing::warn!(%error, "the graphics adapter does not encode");
                        self.failures += 1;
                    }
                }
                Err(error) => return Err(error),
            }
            spent += begin.elapsed();
        }
        let spent = is_new.then_some(spent);
        self.mood.learn(now, spent, self.fidelity.rate);
        self.line_up();
        Ok(())
    }

    /// With the graphics adapter, a show takes next to no time, so it goes before other programs. If
    /// the processor encodes, a game should not have to wait for that.
    fn line_up(&mut self) {
        let encoders = self.layers.iter().flatten();
        let mut makers = encoders.filter_map(|layer| layer.encoder.as_ref()?.maker());
        let turn = if makers.any(|maker| matches!(maker, Maker::Processor(_))) {
            Turn::Usual
        } else {
            Turn::Early
        };
        if std::mem::replace(&mut self.turn, turn) != turn {
            turn.take();
        }
    }
}

/// Where encoded pictures go.
#[derive(Clone, Copy)]
struct Desk<'a> {
    layer: usize,
    /// When the show has begun.
    start: Instant,
    report: &'a Report,
    makings: &'a Makings,
}

impl Layer {
    fn new(make: Make, order: Order, trail: Arc<Mutex<Trail>>) -> Self {
        let now = Instant::now();
        Self {
            make,
            order,
            tailor: Tailor::default(),
            recipe: Recipe {
                size: Size::default(),
                full: Size::default(),
                rate: 1,
                bits: order.bits,
                most: order.bits,
                content: Content::default(),
                by: EncodedBy::default(),
                has_spares: false,
                patience: Duration::ZERO,
            },
            formats: order.formats,
            encoder: None,
            is_stubborn: false,
            next: None,
            due: now,
            wish: Base::Nothing,
            trail,
            audit: Audit::new(now),
            pace: Pace::default(),
            purse: Purse::new(now, 0.0),
        }
    }

    /// Returns whether there was time for the picture.
    fn encode(&mut self, image: Image<'_>, time: u64) -> Result<bool, VideoError> {
        let Some(encoder) = &mut self.encoder else {
            return Ok(false);
        };
        let is_taken = encoder.encode(image, time, self.wish)?;
        if is_taken {
            self.wish = Base::Last;
        }
        Ok(is_taken)
    }

    /// The next picture builds on the one with this number, unless somebody needs a start.
    fn repair(&mut self, number: u32) {
        if self.wish == Base::Nothing {
            return;
        }
        let trail = self.trail.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = trail.kept.iter().find(|kept| kept.0 == number);
        self.wish = kept.map_or(Base::Nothing, |(_, time)| Base::Kept(*time));
    }

    /// Makes sure that there is an encoder for the recipe. It gets this picture next.
    fn adapt(
        &mut self,
        recipe: Recipe,
        has_help: bool,
        picture: (Image<'_>, u64),
        desk: Desk<'_>,
    ) -> Result<(), VideoError> {
        let rate = self.pace.step(Instant::now(), recipe.rate);
        // Not every encoder hears of every change.
        if self.audit.is_stubborn(Instant::now(), self.recipe.bits) {
            tracing::debug!(layer = desk.layer, "an encoder does not listen");
            self.is_stubborn = true;
        }
        let helps = |recipe| codec::needs_help(recipe, self.formats);
        let is_right = self.formats == self.order.formats && helps(recipe) == helps(self.recipe);
        let usable = self.encoder.as_mut();
        if let Some(encoder) = usable.filter(|_| is_right && !self.is_stubborn)
            && encoder.adapt(recipe)?
        {
            let bits = self.recipe.bits;
            self.recipe = Recipe { bits, ..recipe };
            self.feed(recipe.bits, rate);
            if !self.is_stubborn {
                self.next = None;
                return Ok(());
            }
        }
        if self.is_next_ready(recipe, has_help, picture, desk)? {
            self.change_over();
        }
        // Until then, the last one goes on with as many bits as there are now.
        self.feed(recipe.bits, rate);
        Ok(())
    }

    /// Tells the encoder how many bits there are, if it should hear of that.
    fn feed(&mut self, bits: u32, rate: f32) {
        let Some(encoder) = &mut self.encoder else {
            return;
        };
        let share = bits as f32 / rate;
        let share = self.purse.look(Instant::now(), share, encoder.settles());
        let Some(share) = share else {
            return;
        };
        let bits = (share * rate) as u32;
        match encoder.set_budget(bits, rate) {
            Ok(()) => self.recipe.bits = bits,
            Err(error) => {
                tracing::debug!(%error, "an encoder is stubborn");
                self.is_stubborn = true;
            }
        }
    }

    /// Gets another encoder ready for a recipe and for pictures like this one. Returns whether it
    /// is.
    fn is_next_ready(
        &mut self,
        recipe: Recipe,
        has_help: bool,
        (image, time): (Image<'_>, u64),
        desk: Desk<'_>,
    ) -> Result<bool, VideoError> {
        let formats = self.order.formats;
        let helps = |recipe| codec::needs_help(recipe, formats);
        let is_right = |next: &mut Successor| {
            let is_same = next.formats == formats && helps(next.recipe) == helps(recipe);
            is_same && next.encoder.adapt(recipe).unwrap_or(false)
        };
        let mut next = if let Some(next) = self.next.take_if(is_right) {
            next
        } else {
            tracing::debug!(layer = desk.layer, ?recipe, "a new encoder");
            let bytes = Arc::default();
            let outlet = desk.outlet(Arc::clone(&self.trail), Arc::clone(&bytes));
            Successor {
                encoder: (self.make)(recipe, formats, has_help, outlet)?,
                recipe,
                formats,
                bytes,
            }
        };
        let is_ready = next.encoder.is_ready(image, time)?;
        self.next = Some(next);
        Ok(is_ready)
    }

    /// The next encoder takes over.
    fn change_over(&mut self) {
        let Some(next) = self.next.take() else {
            return;
        };
        // The last one has to say everything before that.
        self.encoder = None;
        self.audit.begin(next.bytes);
        self.is_stubborn = false;
        (self.recipe, self.formats) = (next.recipe, next.formats);
        let share = next.recipe.bits as f32 / next.recipe.rate.max(1) as f32;
        self.purse = Purse::new(Instant::now(), share);
        self.wish = Base::Nothing;
        self.encoder = Some(next.encoder);
    }
}

impl Desk<'_> {
    /// Where an encoder puts its pictures. All of their bytes are counted.
    fn outlet(self, trail: Arc<Mutex<Trail>>, bytes: Arc<AtomicU64>) -> Outlet {
        let Desk { layer, start, .. } = self;
        let (report, makings) = (Arc::clone(self.report), self.makings.clone());
        Arc::new(move |encoded| {
            let mut trail = trail.lock().unwrap_or_else(PoisonError::into_inner);
            let (number, base, kept) = trail.follow(&encoded);
            drop(trail);
            let builds_on = encoded.base;
            let Encoded {
                format,
                data,
                time,
                size,
                is_spare,
                ..
            } = encoded;
            let time = Duration::from_micros(time);
            let spent = start.elapsed().saturating_sub(time);
            bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
            makings.note(layer, size, (format, builds_on), data.len(), spent);
            report(StudioEvent::Shot(Shot {
                layer,
                number,
                base,
                kept,
                is_spare,
                time,
                spent,
                size,
                format,
                data,
            }));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fidelity::Focus;
    use crate::scenery::Scene;

    #[test]
    fn a_show_makes_do_with_what_there_is() {
        let (sender, shots) = mpsc::channel();
        let sender = Mutex::new(sender);
        let target = Target::Scenery(Scene {
            has_storm: true,
            ..Scene::default()
        });
        let fidelity = Fidelity {
            focus: Focus::Motion,
            height: Some(720),
            rate: 60,
            bits: Some(20_000_000),
            ..Fidelity::default()
        };
        let studio = Studio::open(target, fidelity, move |event| {
            if let StudioEvent::Shot(shot) = event {
                drop(sender.lock().unwrap().send((Instant::now(), shot)));
            }
        })
        .unwrap();
        let order = |bits| Order {
            bits,
            room: Size::new(9999, 9999),
            // The encoder for this format does not listen on the Macs that test this.
            formats: if cfg!(target_os = "macos") {
                Formats::default().with(Format::H264)
            } else {
                codec::known_formats()
            },
            has_spares: false,
            patience: Duration::ZERO,
        };
        studio.order(0, Some(order(10_000_000)));
        // Some encoders take a while to begin, and even longer if there is a lot to do.
        let (begin, _) = shots.recv_timeout(Duration::from_secs(20)).unwrap();
        thread::sleep(Duration::from_millis(2500));
        studio.order(0, Some(order(1_000_000)));
        thread::sleep(Duration::from_millis(5500));
        drop(studio);
        let seconds: Vec<usize> = shots.iter().fold(vec![0; 9], |mut seconds, (time, shot)| {
            let second = (time - begin).as_secs() as usize;
            seconds[second.min(8)] += shot.data.len();
            seconds
        });
        println!("bytes in every second: {seconds:?}");
        assert!(seconds[7] > 0, "{seconds:?}");
        assert!(seconds[7] * 8 < 2_000_000, "{seconds:?}");
        // Slow or busy computers do not get far with this storm in every second.
        let most = seconds[..3].iter().max().unwrap();
        assert!(*most > 2 * seconds[7], "{seconds:?}");
    }

    /// An encoder that needs as many pictures to get ready as its own have hundreds of lines.
    struct Slow {
        recipe: Recipe,
        waits: u32,
        outlet: Outlet,
    }

    impl Encode for Slow {
        fn is_ready(&mut self, _image: Image<'_>, _time: u64) -> Result<bool, VideoError> {
            self.waits = self.waits.saturating_sub(1);
            Ok(self.waits == 0)
        }

        fn encode(&mut self, _: Image<'_>, time: u64, wish: Base) -> Result<bool, VideoError> {
            assert_eq!(self.waits, 0, "nobody has waited for it");
            (self.outlet)(Encoded {
                format: Format::Av1,
                data: Bytes::from_static(b"picture"),
                base: wish,
                is_spare: false,
                kept: [None; codec::KEPT],
                time,
                size: self.recipe.size,
            });
            Ok(true)
        }

        fn adapt(&mut self, recipe: Recipe) -> Result<bool, VideoError> {
            Ok(recipe.size == self.recipe.size)
        }

        fn set_budget(&mut self, _bits: u32, _rate: f32) -> Result<(), VideoError> {
            Ok(())
        }

        fn maker(&self) -> Option<Maker> {
            None
        }
    }

    #[test]
    fn nothing_stands_still_until_the_next_encoder_is_ready() {
        let make: Make = |recipe, _formats, _has_help, outlet| {
            let waits = recipe.size.height / 100;
            Ok(Box::new(Slow {
                recipe,
                waits,
                outlet,
            }))
        };
        let order = Order {
            bits: 1_000_000,
            room: Size::new(9999, 9999),
            formats: Formats::default().with(Format::Av1),
            has_spares: false,
            patience: Duration::ZERO,
        };
        let mut layer = Layer::new(make, order, Arc::default());
        let (sender, shots) = mpsc::channel();
        let sender = Mutex::new(sender);
        let report: Report = Arc::new(move |event| {
            if let StudioEvent::Shot(shot) = event {
                sender.lock().unwrap().send(shot).unwrap();
            }
        });
        let makings = Makings::default();
        let desk = Desk {
            layer: 0,
            start: Instant::now(),
            report: &report,
            makings: &makings,
        };
        let size = Size::new(2, 2);
        let picture = Image::Memory(crate::picture::Pixels {
            size,
            stride: 8,
            data: &[0; 16],
        });
        let mut time = 0;
        // Takes so many pictures with so many lines. Returns the heights of those that come out,
        // and whether they build on nothing.
        let mut run = |height, count| -> Vec<(u32, bool)> {
            for _ in 0..count {
                time += 33_333;
                let size = Size::new(height * 2, height);
                let recipe = Recipe {
                    size,
                    ..layer.recipe
                };
                layer.adapt(recipe, false, (picture, time), desk).unwrap();
                layer.encode(picture, time).unwrap();
            }
            let shots = shots.try_iter();
            shots
                .map(|shot| (shot.size.height, shot.base.is_none()))
                .collect()
        };
        // There is nothing before the first one is ready.
        assert_eq!(run(300, 4), [(300, true), (300, false)]);
        // The last one goes on for as long as the next one needs.
        let expected = [
            (300, false),
            (300, false),
            (300, false),
            (400, true),
            (400, false),
        ];
        assert_eq!(run(400, 5), expected);
        // Nobody needs the next one any more, and another one has to begin from the start.
        assert_eq!(run(500, 3), [(400, false); 3]);
        assert_eq!(run(400, 2), [(400, false); 2]);
        assert_eq!(run(500, 4), [(400, false); 4]);
        assert_eq!(run(500, 2), [(500, true), (500, false)]);
        // The numbers go on.
        assert_eq!(layer.trail.lock().unwrap().next, 2 + 5 + 3 + 2 + 4 + 2);
    }

    #[test]
    fn nobody_who_comes_back_gets_old_numbers() {
        let (sender, shots) = mpsc::channel();
        let sender = Mutex::new(sender);
        let target = Target::Scenery(Scene::default());
        let studio = Studio::open(target, Fidelity::default(), move |event| {
            if let StudioEvent::Shot(shot) = event {
                drop(sender.lock().unwrap().send(shot));
            }
        })
        .unwrap();
        let order = Order {
            bits: 1_000_000,
            room: Size::new(320, 180),
            formats: codec::known_formats(),
            has_spares: false,
            patience: Duration::ZERO,
        };
        let mut number = 0;
        for _ in 0..3 {
            studio.order(0, Some(order));
            let mut is_back = false;
            for _ in 0..3 {
                loop {
                    let shot = shots.recv_timeout(Duration::from_secs(10)).unwrap();
                    assert_eq!(shot.number, number);
                    number += 1;
                    is_back |= shot.base.is_none();
                    if is_back {
                        break;
                    }
                }
            }
            studio.order(0, None);
        }
    }
}
