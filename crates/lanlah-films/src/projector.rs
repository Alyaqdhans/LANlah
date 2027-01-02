//! The process that opens films.
//!
//! It has one film, hears [orders](Order) and answers with [news](News). Everything happens in one
//! thread, apart from what FFmpeg does in its own: it does whatever is needed most at the moment,
//! and looks for new orders in between. Pictures and sound are only made as long as somebody has
//! room for them.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use rav1d::{PixelLayout, PlanarImageComponent, Rav1dError, Settings};

use crate::canvas::Canvas;
use crate::contents::{Contents, Key, Kind, Look};
use crate::native::{Bytes, Decoded, Foreign, Packet, Pause, Reel, Wish};
use crate::script::{self, News, Order};
use crate::{Trouble, Way, walls};

/// Bytes of a track that may wait because nothing of the other one comes.
const WAITING: usize = 64 << 20;
/// How many damaged packets there may be in a row.
const FAILURES: u32 = 300;
/// Packets until there has to be a picture, when somebody wants to see what is at a place.
const LOOKS: u32 = 400;
/// Nobody has a larger screen, and nobody may ask for more memory than that.
const MOST_PIXELS: u32 = 16384 * 8704;
/// Nobody needs a longer side than this, whatever they say.
const MOST_SIDE: u32 = 8192;

/// Runs a projector that talks to whoever has started it, until they say nothing any more.
pub fn project() -> ExitCode {
    // Whatever is wrong here, somebody else says so.
    std::panic::set_hook(Box::new(|_| std::process::exit(101)));
    let mut out = io::stdout();
    // From here on, this process reaches nothing but whoever has started it.
    if walls::enter(&mut out).is_ok() {
        run(io::stdin(), out);
    }
    ExitCode::SUCCESS
}

/// The same over any line.
pub(crate) fn run(from: impl Read + Send + 'static, to: impl Write + Send + 'static) {
    let (sender, inbox) = mpsc::channel();
    let listener = thread::Builder::new().name("orders".to_owned());
    let mut from = io::BufReader::with_capacity(1 << 20, from);
    let listening = listener.spawn(move || {
        while let Ok(Some((order, load))) = script::receive(&mut from) {
            if sender.send(Heard { order, load }).is_err() {
                break;
            }
        }
    });
    let Ok(Heard {
        order: Order::Open { size, wish },
        ..
    }) = inbox.recv()
    else {
        return;
    };
    if listening.is_err() {
        return;
    }
    let post = Arc::new(Mutex::new(Post {
        inbox,
        waiting: VecDeque::new(),
        out: Box::new(to),
        size,
        piece: wish.piece.max(4096) as usize,
        number: 0,
        may_stop: false,
        is_gone: false,
        is_closed: false,
    }));
    match Projector::open(&post, wish) {
        Ok(projector) => projector.run(),
        Err(trouble) => lock(&post).say(&News::Failed(trouble), &[]),
    }
}

/// An order that has come, with its load.
struct Heard {
    order: Order,
    load: Vec<u8>,
}

/// The way to whoever watches.
struct Post {
    inbox: Receiver<Heard>,
    /// Orders that came while something else was being done.
    waiting: VecDeque<Order>,
    out: Box<dyn Write + Send>,
    /// How many bytes the film has.
    size: u64,
    /// How many bytes are asked for at once.
    piece: usize,
    /// Of the last question.
    number: u32,
    /// Whether nobody needs what is being read as soon as somebody wants to go somewhere else.
    may_stop: bool,
    /// Whether the film cannot be read any more.
    is_gone: bool,
    /// Whether nobody listens any more.
    is_closed: bool,
}

fn lock(post: &Mutex<Post>) -> MutexGuard<'_, Post> {
    post.lock().unwrap_or_else(PoisonError::into_inner)
}

const fn leads_away(order: &Order) -> bool {
    matches!(
        order,
        Order::Go { .. } | Order::Visit { .. } | Order::Stroll { .. }
    )
}

impl Post {
    fn say(&mut self, news: &News, load: &[u8]) {
        if !self.is_closed && script::send(&mut self.out, news, load).is_err() {
            self.is_closed = true;
        }
    }

    fn keep(&mut self, order: Order) {
        // Answers to what nobody needs any more are late.
        if !matches!(order, Order::Bytes { .. } | Order::NoBytes { .. }) {
            self.waiting.push_back(order);
        }
    }

    /// Collects what has come.
    fn look(&mut self) {
        loop {
            match self.inbox.try_recv() {
                Ok(heard) => self.keep(heard.order),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.is_closed = true;
                    return;
                }
            }
        }
    }

    /// Whether nobody needs any more what is being done.
    fn is_called_away(&mut self) -> bool {
        self.look();
        self.is_closed || self.waiting.iter().any(leads_away)
    }

    /// The next order. If nothing else is to be done, this waits for it.
    fn next(&mut self, is_idle: bool) -> Option<Order> {
        loop {
            self.look();
            if self.is_closed {
                return None;
            }
            while let Some(order) = self.waiting.pop_front() {
                // Whoever goes somewhere else twice only wants to be at the second place.
                let is_old = leads_away(&order) && self.waiting.iter().any(leads_away);
                if !is_old {
                    return Some(order);
                }
            }
            if !is_idle {
                return None;
            }
            let Ok(heard) = self.inbox.recv() else {
                self.is_closed = true;
                return None;
            };
            self.keep(heard.order);
        }
    }

    /// Asks for bytes of the film, and waits for them.
    fn fetch(&mut self, offset: u64, into: &mut [u8]) -> Option<usize> {
        let left = self.size.saturating_sub(offset);
        let length = usize::try_from(left).map_or(into.len(), |left| left.min(into.len()));
        // Somebody may only have the film in pieces. With this, every question is about one of them.
        let length = length.min(self.piece - (offset % self.piece as u64) as usize);
        if length == 0 {
            return Some(0);
        }
        if self.may_stop && self.waiting.iter().any(leads_away) {
            return None;
        }
        self.number = self.number.wrapping_add(1);
        let number = self.number;
        let wants = News::Wants {
            number,
            offset,
            length: length as u32,
        };
        self.say(&wants, &[]);
        while !self.is_closed {
            let Ok(Heard { order, load }) = self.inbox.recv() else {
                self.is_closed = true;
                break;
            };
            match order {
                Order::Bytes { number: answered } if answered == number => {
                    let count = load.len().min(length);
                    into[..count].copy_from_slice(&load[..count]);
                    return Some(count);
                }
                Order::NoBytes { number: answered } if answered == number => {
                    self.is_gone = true;
                    return None;
                }
                order => {
                    let is_urgent = self.may_stop && leads_away(&order);
                    self.keep(order);
                    if is_urgent {
                        return None;
                    }
                }
            }
        }
        None
    }
}

/// Lets FFmpeg read the film.
struct Line(Arc<Mutex<Post>>);

impl Bytes for Line {
    fn size(&self) -> u64 {
        lock(&self.0).size
    }

    fn read(&mut self, offset: u64, into: &mut [u8]) -> Option<usize> {
        lock(&self.0).fetch(offset, into)
    }
}

/// A track on its way to the decoder.
#[derive(Default)]
struct Lane {
    track: Option<u32>,
    packets: VecDeque<Packet>,
    bytes: usize,
    /// For how much more there is room.
    room: u64,
    /// When the next piece begins that has no time of its own.
    time: i64,
    /// Whether the decoder knows that nothing more comes.
    is_drained: bool,
    is_over: bool,
}

impl Lane {
    const fn has_work(&self) -> bool {
        self.track.is_some() && self.room > 0 && !self.is_over
    }

    /// Nothing of what was before is of any use.
    fn clear(&mut self, time: i64) {
        self.packets.clear();
        self.bytes = 0;
        self.time = time;
        self.is_drained = false;
        self.is_over = false;
    }

    fn push(&mut self, packet: Packet) {
        self.bytes += packet.data().len();
        self.packets.push_back(packet);
    }

    fn pop(&mut self) -> Option<Packet> {
        let packet = self.packets.pop_front()?;
        self.bytes -= packet.data().len();
        Some(packet)
    }
}

/// Decodes AV1, for which FFmpeg needs a graphics card.
struct Av1 {
    decoder: rav1d::Decoder,
    ready: VecDeque<rav1d::Picture>,
    is_drained: bool,
}

impl Av1 {
    fn new(threads: u32) -> Option<Self> {
        let mut settings = Settings::new();
        settings.set_n_threads(threads.clamp(1, 32));
        settings.set_frame_size_limit(MOST_PIXELS);
        Some(Self {
            decoder: rav1d::Decoder::with_settings(&settings).ok()?,
            ready: VecDeque::new(),
            is_drained: false,
        })
    }

    fn clear(&mut self) {
        self.decoder.flush();
        self.ready.clear();
        self.is_drained = false;
    }

    /// Takes a picture out, if one is ready.
    fn collect(&mut self) -> bool {
        let picture = self.decoder.get_picture().ok();
        let has_come = picture.is_some();
        self.ready.extend(picture);
        has_come
    }

    fn feed(&mut self, packet: Option<&Packet>) -> Result<(), Pause> {
        let Some(packet) = packet else {
            self.is_drained = true;
            return Ok(());
        };
        if packet.data().is_empty() {
            return Ok(());
        }
        let data = packet.data().into();
        let duration = Some(packet.duration);
        let mut sent = self.decoder.send_data(data, None, packet.time, duration);
        loop {
            match sent {
                Ok(()) => break,
                Err(Rav1dError::TryAgain) => {
                    // It has to get rid of something first.
                    self.collect();
                    sent = self.decoder.send_pending_data();
                }
                Err(_) => return Err(Pause::Broken(Trouble::Damaged)),
            }
        }
        self.collect();
        Ok(())
    }

    fn next(&mut self) -> Result<rav1d::Picture, Pause> {
        if self.ready.is_empty() && self.is_drained {
            self.collect();
        }
        let none = if self.is_drained {
            Pause::Over
        } else {
            Pause::Again
        };
        self.ready.pop_front().ok_or(none)
    }
}

/// What was decoded last, wherever it is.
enum Negative {
    /// In the reel.
    Own(Decoded),
    Foreign(rav1d::Picture),
}

impl Negative {
    fn size(&self) -> (u32, u32) {
        match self {
            Self::Own(decoded) => (decoded.width, decoded.height),
            Self::Foreign(picture) => (picture.width(), picture.height()),
        }
    }

    fn time(&self) -> Option<i64> {
        match self {
            Self::Own(decoded) => decoded.time,
            Self::Foreign(picture) => picture.timestamp(),
        }
    }

    fn duration(&self) -> i64 {
        match self {
            Self::Own(decoded) => decoded.duration,
            Self::Foreign(picture) => picture.duration(),
        }
    }
}

fn paint(reel: &mut Reel, negative: &Negative, canvas: &mut Canvas) -> Result<(), Pause> {
    let Negative::Foreign(picture) = negative else {
        return reel.paint(canvas);
    };
    let plane = |component| (picture.plane(component), picture.stride(component) as usize);
    let light = plane(PlanarImageComponent::Y);
    let layout = match picture.pixel_layout() {
        PixelLayout::I400 => 0,
        PixelLayout::I420 => 1,
        PixelLayout::I422 => 2,
        PixelLayout::I444 => 3,
    };
    let (blue, red) = if layout == 0 {
        (light, light)
    } else {
        (
            plane(PlanarImageComponent::U),
            plane(PlanarImageComponent::V),
        )
    };
    // The depth of the picture itself, and not that of its memory.
    let depth = picture
        .bits_per_component()
        .map_or(picture.bit_depth() as u8, |bits| bits.0);
    let foreign = Foreign {
        planes: [light, blue, red],
        width: picture.width(),
        height: picture.height(),
        depth,
        layout,
        primaries: picture.color_primaries() as u8,
        transfer: picture.transfer_characteristic() as u8,
        matrix: picture.matrix_coefficients() as u8,
        is_full: matches!(picture.color_range(), rav1d::pixel::YUVRange::Full),
    };
    reel.paint_foreign(&foreign, canvas)
}

/// The size in which something is painted that everybody sees in this size: no larger than there is
/// room for, and with even sides.
fn painted((width, height): (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let scale = |own: u32, room: u32| f64::from(room.max(2)) / f64::from(own.max(1));
    let scale = scale(width, room.0).min(scale(height, room.1)).min(1.0);
    let side = |own: u32| (((f64::from(own) * scale / 2.0).round() as u32) * 2).max(2);
    (side(width), side(height))
}

struct Projector {
    post: Arc<Mutex<Post>>,
    reel: Reel,
    contents: Contents,
    pictures: Lane,
    sound: Lane,
    av1: Option<Av1>,
    threads: u32,
    /// Whether the file has come to its end.
    is_read: bool,
    /// Whether nothing is to be done until somebody goes somewhere else.
    is_held: bool,
    turn: u32,
    /// Nothing before this time is wanted.
    from: i64,
    /// The last picture that came too early. If nothing comes after it, it is what is seen at the
    /// end.
    early: Option<(Negative, i64, i64)>,
    /// Pictures do not have to be larger than this.
    fit: (u32, u32),
    failures: u32,
    /// How many places it was said to begin at, and the last one of them.
    keys: (usize, Option<i64>),
}

impl Projector {
    fn open(post: &Arc<Mutex<Post>>, wish: Wish) -> Result<Self, Trouble> {
        let trouble = |pause| match pause {
            Pause::Broken(trouble) => trouble,
            Pause::Stopped => Trouble::Gone,
            Pause::Again | Pause::Over => Trouble::Damaged,
        };
        let mut reel = Reel::open(Box::new(Line(Arc::clone(post))), wish).map_err(trouble)?;
        let contents = reel.contents();
        let mut projector = Self {
            post: Arc::clone(post),
            reel,
            contents,
            pictures: Lane::default(),
            sound: Lane::default(),
            av1: None,
            threads: wish.threads,
            is_read: false,
            is_held: true,
            turn: 0,
            from: 0,
            early: None,
            fit: (MOST_SIDE, MOST_SIDE),
            failures: 0,
            keys: (0, None),
        };
        let usual = |kind| projector.contents.usual(kind).map(|track| track.number);
        let (pictures, sound) = (usual(Kind::Pictures), usual(Kind::Sound));
        let unknown = projector.choose(Kind::Pictures, pictures);
        projector.choose(Kind::Sound, sound);
        let maker = projector.maker();
        let opened = News::Opened {
            contents: projector.contents.clone(),
            pictures: projector.pictures.track,
            sound: projector.sound.track,
            unknown,
            maker,
        };
        projector.post().say(&opened, &[]);
        projector.tell_keys();
        Ok(projector)
    }

    fn post(&self) -> MutexGuard<'_, Post> {
        lock(&self.post)
    }

    fn run(mut self) {
        loop {
            let order = self.post().next(!self.has_work());
            if let Some(order) = order {
                self.obey(order);
                continue;
            }
            if self.post().is_closed {
                return;
            }
            self.step();
            if std::mem::take(&mut self.post().is_gone) {
                self.post().say(&News::Failed(Trouble::Gone), &[]);
                self.is_held = true;
            }
        }
    }

    const fn has_work(&self) -> bool {
        !self.is_held && (self.pictures.has_work() || self.sound.has_work())
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Choose { kind, track } => {
                self.choose(kind, track);
            }
            Order::Go { turn, time, way } => {
                self.turn = turn;
                self.go(time, way == Way::Key);
                match way {
                    Way::Exact => self.is_held = false,
                    Way::Key => {
                        self.is_held = true;
                        self.glance(time, turn);
                    }
                }
                self.tell_keys();
            }
            Order::Room { pictures, samples } => {
                self.pictures.room += u64::from(pictures);
                self.sound.room += u64::from(samples);
            }
            Order::Fit { width, height } => {
                self.fit = (width.clamp(2, MOST_SIDE), height.clamp(2, MOST_SIDE));
                if let Some(look) = self.look() {
                    let (size, _) = self.paper((look.width, look.height));
                    self.reel.room(size);
                }
            }
            Order::Visit { times } => {
                self.is_held = true;
                for (turn, time) in (0..).zip(times) {
                    if self.post().is_called_away() {
                        return;
                    }
                    self.go(time, true);
                    self.glance(time, turn);
                }
                self.post().say(&News::Done, &[]);
            }
            Order::Stroll { times } => {
                self.is_held = true;
                self.stroll(&times);
                self.post().say(&News::Done, &[]);
            }
            Order::Cut { from, to, is_mkv } => self.cut((from, to), is_mkv),
            Order::Open { .. } | Order::Bytes { .. } | Order::NoBytes { .. } => {}
        }
    }

    /// Plays another track of a kind. Returns what it is encoded with if nobody can decode that.
    fn choose(&mut self, kind: Kind, track: Option<u32>) -> Option<String> {
        let track = track.filter(|number| {
            let mut tracks = self.contents.of(kind);
            tracks.any(|track| track.number == *number)
        });
        let chosen = self.reel.choose(kind, track);
        let codec = track.and_then(|number| {
            let known = self.contents.tracks.get(number as usize)?;
            Some(known.codec.clone())
        });
        let mut is_fine = chosen.is_ok();
        if kind == Kind::Pictures {
            self.av1 = None;
            if !is_fine && codec.as_deref() == Some("av1") {
                self.av1 = Av1::new(self.threads);
                is_fine = self.av1.is_some();
            }
        }
        if !is_fine {
            // Otherwise it would be read for nobody.
            drop(self.reel.choose(kind, None));
        }
        let lane = self.lane(kind);
        lane.clear(0);
        lane.track = track.filter(|_| is_fine);
        codec.filter(|_| !is_fine)
    }

    /// Who decodes the pictures.
    fn maker(&self) -> String {
        if self.av1.is_some() {
            return "rav1d".to_owned();
        }
        let helper = self.reel.helper();
        helper.unwrap_or_else(|| "FFmpeg".to_owned())
    }

    fn lane(&mut self, kind: Kind) -> &mut Lane {
        if kind == Kind::Pictures {
            &mut self.pictures
        } else {
            &mut self.sound
        }
    }

    /// Goes to another place in the film, or to the last one before that where it can begin.
    fn go(&mut self, time: i64, is_key: bool) {
        let time = time.max(0);
        // Without this, there would be nothing to see at the very end.
        let last = self.contents.duration.map_or(i64::MAX, |duration| {
            (duration - self.picture_length()).max(0)
        });
        self.from = time.min(last);
        self.pictures.clear(self.from);
        self.sound.clear(self.from);
        if let Some(av1) = &mut self.av1 {
            av1.clear();
        }
        self.failures = 0;
        self.early = None;
        self.is_read = match self.reel.go(self.from, is_key) {
            Ok(()) | Err(Pause::Again | Pause::Over) => false,
            Err(Pause::Stopped | Pause::Broken(_)) => true,
        };
        if self.reel.is_refused() {
            // Somebody else has to do it, and nothing was shown yet.
            let track = self.pictures.track;
            self.choose(Kind::Pictures, track);
            self.pictures.clear(self.from);
            let maker = self.maker();
            self.post().say(&News::Maker(maker), &[]);
        }
    }

    /// How long a picture is usually seen, in microseconds.
    fn picture_length(&self) -> i64 {
        let rate = self.look().map_or(0.0, |look| look.rate);
        if rate > 0.0 {
            (1e6 / rate) as i64
        } else {
            40_000
        }
    }

    /// Says where the film can begin, if more of that is known now.
    fn tell_keys(&mut self) {
        let keys: Vec<Key> = self.reel.keys();
        let known = (keys.len(), keys.last().map(|key| key.time));
        if !keys.is_empty() && self.keys != known {
            self.keys = known;
            self.post().say(&News::Keys(keys), &[]);
        }
    }

    // --- One step after the other -------------------------------------------------------------

    /// Does whatever is needed most.
    fn step(&mut self) {
        let has_both = self.pictures.has_work() && self.sound.has_work();
        let is_sound = if has_both {
            self.sound.time < self.pictures.time
        } else {
            self.sound.has_work()
        };
        if is_sound {
            self.step_sound();
        } else if self.pictures.has_work() {
            self.step_pictures();
        }
    }

    fn develop(&mut self) -> Result<Negative, Pause> {
        match &mut self.av1 {
            Some(av1) => av1.next().map(Negative::Foreign),
            None => self.reel.picture().map(Negative::Own),
        }
    }

    fn step_pictures(&mut self) {
        match self.develop() {
            Ok(negative) => {
                self.failures = 0;
                let time = negative.time().unwrap_or(self.pictures.time);
                let length = match negative.duration() {
                    ..=0 => self.picture_length(),
                    length => length,
                };
                self.pictures.time = time.saturating_add(length);
                if self.pictures.time > self.from {
                    self.early = None;
                    self.show(&negative, time, length, self.turn);
                    self.pictures.room -= 1;
                } else {
                    self.early = Some((negative, time, length));
                }
            }
            Err(pause) => self.go_on(Kind::Pictures, &pause),
        }
    }

    fn step_sound(&mut self) {
        let (samples, time) = match self.reel.sound() {
            Ok(heard) => heard,
            Err(pause) => return self.go_on(Kind::Sound, &pause),
        };
        let time = time.unwrap_or(self.sound.time);
        // What is before the place that somebody wants to hear is left out.
        let early = (self.from - time).max(0).saturating_mul(48) / 1000;
        let early = usize::try_from(early).map_or(samples.len(), |early| early.min(samples.len()));
        let (begin, rest) = (time + early as i64 * 1000 / 48, &samples[early..]);
        self.sound.time = time + samples.len() as i64 * 1000 / 48;
        self.failures = 0;
        if rest.is_empty() {
            return;
        }
        let news = News::Sound {
            turn: self.turn,
            time: begin,
        };
        lock(&self.post).say(&news, &script::to_bytes(rest));
        self.sound.room = self.sound.room.saturating_sub(rest.len() as u64);
    }

    /// Nothing came out of a decoder, so something has to go in.
    fn go_on(&mut self, kind: Kind, pause: &Pause) {
        match pause {
            Pause::Again => self.feed(kind),
            Pause::Over => self.end(kind),
            Pause::Stopped => {}
            Pause::Broken(_) => self.stumble(kind),
        }
    }

    fn feed(&mut self, kind: Kind) {
        let is_read = self.is_read;
        let lane = self.lane(kind);
        let packet = lane.pop();
        if packet.is_none() {
            if !is_read {
                return self.fetch(kind);
            }
            if std::mem::replace(&mut lane.is_drained, true) {
                return self.end(kind);
            }
        }
        let fed = match &mut self.av1 {
            Some(av1) if kind == Kind::Pictures => av1.feed(packet.as_ref()),
            _ => self.reel.feed(kind, packet.as_ref()),
        };
        if fed.is_err() {
            self.stumble(kind);
        }
    }

    /// Something was damaged. What comes next may be fine.
    fn stumble(&mut self, kind: Kind) {
        self.failures += 1;
        if self.failures > FAILURES {
            self.end(kind);
        }
    }

    /// Reads the next packet of the film.
    fn fetch(&mut self, kind: Kind) {
        self.post().may_stop = true;
        let read = self.reel.read();
        self.post().may_stop = false;
        match read {
            Ok(packet) => {
                let is_picture = Some(packet.track) == self.pictures.track;
                let lane = if is_picture {
                    &mut self.pictures
                } else {
                    &mut self.sound
                };
                lane.push(packet);
                let is_other = is_picture != (kind == Kind::Pictures);
                if is_other && lane.bytes > WAITING {
                    // Nothing of the kind that is needed comes any more.
                    self.end(kind);
                }
            }
            Err(Pause::Over) => self.is_read = true,
            Err(Pause::Broken(_)) => {
                self.failures += 1;
                self.is_read = self.failures > FAILURES;
            }
            Err(Pause::Again | Pause::Stopped) => {}
        }
    }

    /// Everything of a kind has come.
    fn end(&mut self, kind: Kind) {
        self.lane(kind).is_over = true;
        self.failures = 0;
        let turn = self.turn;
        if kind == Kind::Pictures
            && let Some((negative, time, length)) = self.early.take()
        {
            self.show(&negative, time, length, turn);
            self.pictures.room = self.pictures.room.saturating_sub(1);
        }
        self.post().say(&News::Over { turn, kind }, &[]);
    }

    /// What the pictures are like.
    fn look(&self) -> Option<Look> {
        self.contents.usual(Kind::Pictures)?.look
    }

    /// How large a picture of this size is painted, and by how many quarters it is turned after that.
    fn paper(&self, (width, height): (u32, u32)) -> ((u32, u32), u8) {
        let (shown, quarters) = self.look().map_or(((width, height), 0), |mut look| {
            // Some films change their size in the middle.
            (look.width, look.height) = (width, height);
            (look.shown(), look.turn)
        });
        let (width, height) = painted(shown, self.fit);
        if quarters % 2 == 1 {
            ((height, width), quarters)
        } else {
            ((width, height), quarters)
        }
    }

    /// Paints a picture and hands it over.
    fn show(&mut self, negative: &Negative, time: i64, duration: i64, turn: u32) {
        let (size, quarters) = self.paper(negative.size());
        self.reel.room(size);
        let mut canvas = Canvas::new(size.0, size.1);
        if paint(&mut self.reel, negative, &mut canvas).is_err() {
            return;
        }
        if quarters > 0 {
            canvas = canvas.turned(quarters);
        }
        let (width, height) = canvas.size();
        let news = News::Picture {
            is_glance: self.is_held,
            turn,
            time,
            duration,
            width,
            height,
        };
        self.post().say(&news, canvas.data());
    }

    /// Shows what it looks like at a place to which the film has just gone: the picture there on
    /// which others build, because that is the quickest.
    fn glance(&mut self, time: i64, turn: u32) {
        let Some(track) = self.pictures.track else {
            return;
        };
        self.reel.hurry(true);
        let is_wanted = |packet: &Packet| packet.track == track && packet.is_key;
        for _ in 0..LOOKS {
            self.post().may_stop = true;
            let read = self.reel.read();
            self.post().may_stop = false;
            let packet = match read {
                Ok(packet) if is_wanted(&packet) => packet,
                Ok(_) | Err(Pause::Broken(_)) => continue,
                Err(_) => break,
            };
            let negative = self.develop_one(&packet);
            if let Some(negative) = negative {
                let time = negative.time().or(packet.time).unwrap_or(time);
                self.show(&negative, time, self.picture_length(), turn);
                break;
            }
            // It was damaged, so the next one has to do. A decoder that was told that nothing more
            // comes has to begin anew.
            if let Some(av1) = &mut self.av1 {
                av1.clear();
            }
            if self
                .reel
                .go(packet.time.unwrap_or(time).saturating_add(1), false)
                .is_err()
            {
                break;
            }
        }
        self.reel.hurry(false);
    }

    /// Goes through the film from its beginning, and shows what it looks like at these times.
    fn stroll(&mut self, times: &[i64]) {
        let Some(track) = self.pictures.track else {
            return;
        };
        self.go(0, false);
        let mut next = 0;
        while next < times.len() && self.failures <= FAILURES && !self.post().is_called_away() {
            match self.develop() {
                Ok(negative) => {
                    let time = negative.time().unwrap_or(self.pictures.time);
                    self.pictures.time = time + self.picture_length();
                    // Several times can belong to the same picture.
                    let first = next;
                    while times
                        .get(next)
                        .is_some_and(|wanted| *wanted < self.pictures.time)
                    {
                        next += 1;
                    }
                    if next > first {
                        self.show(&negative, time, self.picture_length(), first as u32);
                    }
                }
                Err(Pause::Again) if self.is_read => self.feed(Kind::Pictures),
                Err(Pause::Again) => match self.reel.read() {
                    Ok(packet) if packet.track == track => {
                        self.pictures.push(packet);
                        self.feed(Kind::Pictures);
                    }
                    Ok(_) => {}
                    Err(Pause::Over) => self.is_read = true,
                    Err(Pause::Stopped) => return,
                    Err(_) => self.failures += 1,
                },
                Err(Pause::Broken(_)) => self.failures += 1,
                Err(Pause::Over | Pause::Stopped) => return,
            }
        }
    }

    /// Decodes a single packet, without waiting for those that come after it.
    fn develop_one(&mut self, packet: &Packet) -> Option<Negative> {
        for packet in [Some(packet), None] {
            match &mut self.av1 {
                Some(av1) => av1.feed(packet).ok()?,
                None => self.reel.feed(Kind::Pictures, packet).ok()?,
            }
        }
        self.develop().ok()
    }

    fn cut(&mut self, span: (i64, i64), is_mkv: bool) {
        let post = Arc::clone(&self.post);
        let result = self.reel.cut(span, is_mkv, &mut |offset, bytes| {
            let mut post = lock(&post);
            post.say(&News::Part { offset }, bytes);
            !post.is_closed
        });
        self.is_held = true;
        let news = match result {
            Ok(()) => News::Done,
            Err(Pause::Broken(trouble)) => News::Failed(trouble),
            Err(_) => News::Failed(Trouble::Gone),
        };
        self.post().say(&news, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_get_as_large_as_there_is_room() {
        let all = (MOST_SIDE, MOST_SIDE);
        assert_eq!(painted((1920, 1080), all), (1920, 1080));
        assert_eq!(painted((1920, 1080), (1280, 1280)), (1280, 720));
        assert_eq!(painted((1080, 1920), (900, 900)), (506, 900));
        assert_eq!(painted((853, 480), all), (854, 480));
        assert_eq!(painted((1, 1), all), (2, 2));
        assert_eq!(painted((1920, 1080), (0, 0)), (2, 2));
    }
}
