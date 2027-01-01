//! Encodes on graphics cards through the interface of whoever made them.
//!
//! The system knows these encoders as well, but only some of their settings. With the others, a
//! game needs about a third fewer bits to look the same: the card looks at every picture twice, and
//! at several earlier ones. It is also done in half the time, and it keeps some older pictures, so
//! that whoever has missed something goes on from one of those, instead of from one that builds on
//! nothing.
//!
//! One thread gives pictures, and another one waits for what comes out, so it leaves the moment it
//! is done. `native/nvidia.c` and `native/amd.c` talk to the drivers.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::{self, NonNull};
use std::slice;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bytes::Bytes;
use lanlah_punctual::Turn;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, ID3D11Texture2D, ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::core::Interface;

use super::encoder::Answer;
use super::ferry::Ferry;
use super::gpu::{Gpu, Texture};
use super::scaler::Scaler;
use crate::codec::{self, Base, Content, Encoded, FINEST, Image, KEPT, Outlet, Recipe, VideoError};
use crate::convert::{Converter, Tables};
use crate::fidelity::EncodedBy;
use crate::format::Format;
use crate::picture::{Pixels, Size};
use crate::ration::{Kind, Watcher};
use crate::scenery::Scenery;
use crate::units;

/// Pictures that can be inside at the same time, as in `chip.h`.
const PLACES: usize = 4;
/// How long a picture waits for a busy encoder before it is left out.
const PATIENCE: Duration = Duration::from_millis(30);
/// A picture that is larger than others borrows bits from those that come within so many seconds.
/// Without that, everything would fall apart whenever something new appears.
const BORROWED: f32 = 0.2;
/// Which of the kept pictures take turns, and which one stays longer, as on other adapters.
const TURNS: [usize; 2] = [0, 1];
const LONG: usize = 2;
/// Microseconds after which they are renewed.
const SOON: u64 = 400_000;
const LATE: u64 = 3_000_000;
/// How many pictures before the last one the card may still look at.
const NEAR: usize = 8;
/// Up to so many pixels per second, there is time for everything that makes pictures look better,
/// and for some of it. An RTX 2060 can do 430 million of them with everything, 760 million with
/// some of it and 1170 million with next to nothing, and it also has to be quick.
const CALM: u64 = 280_000_000;
const BUSY: u64 = 520_000_000;

/// As in `chip.h`.
#[repr(C)]
struct Wish {
    device: *mut c_void,
    format: i32,
    width: u32,
    height: u32,
    room_width: u32,
    room_height: u32,
    rate: u32,
    bits: u32,
    buffer: u32,
    finest: u32,
    kept: u32,
    has_spares: i32,
    haste: i32,
}

/// As in `chip.h`.
#[repr(C)]
struct Order {
    time: u64,
    is_start: i32,
    is_spare: i32,
    from: i32,
    to: i32,
}

/// As in `chip.h`.
#[repr(C)]
struct Picture {
    data: *const u8,
    size: usize,
    time: u64,
    is_start: i32,
    step: u32,
    kept: i32,
}

/// Nobody but the functions below looks inside.
#[repr(C)]
struct Raw([u8; 0]);

/// What every maker has to offer, as in `chip.h`.
#[repr(C)]
struct Maker {
    picks_spares: i32,
    open: unsafe extern "C" fn(*const Wish, *mut *mut Raw, *mut u32, *mut c_char, usize) -> c_int,
    furnish: unsafe extern "C" fn(*mut Raw, u32, *mut c_void) -> c_int,
    encode: unsafe extern "C" fn(*mut Raw, u32, *const Order) -> c_int,
    take: unsafe extern "C" fn(*mut Raw, u32, *mut Picture) -> c_int,
    give_back: unsafe extern "C" fn(*mut Raw, u32) -> c_int,
    forget: unsafe extern "C" fn(*mut Raw, u64) -> c_int,
    adapt: unsafe extern "C" fn(*mut Raw, u32, u32) -> c_int,
    trouble: unsafe extern "C" fn(*mut Raw) -> *const c_char,
    close: unsafe extern "C" fn(*mut Raw),
}

unsafe extern "C" {
    static chip_nvidia: Maker;
    static chip_amd: Maker;
}

/// Whoever has made a card, if LANlah can talk to their encoders.
fn maker(vendor: u32) -> Option<&'static Maker> {
    match vendor {
        // SAFETY: Nobody ever changes it.
        0x10de => Some(unsafe { &chip_nvidia }),
        // SAFETY: See above.
        0x1002 => Some(unsafe { &chip_amd }),
        _ => None,
    }
}

/// Whether LANlah can talk to the encoders of a maker.
pub(super) fn is_known(vendor: u32) -> bool {
    maker(vendor).is_some()
}

/// An encoder of the card.
struct Chip {
    raw: NonNull<Raw>,
    maker: &'static Maker,
    /// It works with this one until the end.
    _gpu: Arc<Gpu>,
}

// SAFETY: The drivers allow that one thread gives pictures while another one waits for them. Both
// never work on the same place, because a place is either given or free.
unsafe impl Send for Chip {}
// SAFETY: See above.
unsafe impl Sync for Chip {}

impl Drop for Chip {
    fn drop(&mut self) {
        // SAFETY: Nobody else has it any more, and this happens once.
        unsafe { (self.maker.close)(self.raw.as_ptr()) }
    }
}

impl Chip {
    /// Opens an encoder. Returns how many pictures it keeps.
    fn open(gpu: &Arc<Gpu>, wish: &Wish) -> Result<(Self, usize), VideoError> {
        let unknown = || VideoError::Unsupported("nobody knows how to talk to it".to_owned());
        let maker = maker(gpu.vendor).ok_or_else(unknown)?;
        let (mut raw, mut kept) = (ptr::null_mut(), 0);
        let mut why = [0; 256];
        // SAFETY: All pointers lead to variables that outlive the call, and the last one to as many
        // bytes as it says.
        let result = unsafe {
            (maker.open)(
                wish,
                &raw mut raw,
                &raw mut kept,
                why.as_mut_ptr(),
                why.len(),
            )
        };
        let Some(raw) = NonNull::new(raw).filter(|_| result == 0) else {
            // SAFETY: It ends with a zero, because the last one is never written.
            let why = unsafe { CStr::from_ptr(why.as_ptr()) };
            return Err(VideoError::Unsupported(why.to_string_lossy().into_owned()));
        };
        let chip = Self {
            raw,
            maker,
            _gpu: Arc::clone(gpu),
        };
        Ok((chip, kept as usize))
    }

    /// Says what has gone wrong, if anything has.
    fn check(&self, result: c_int) -> Result<(), VideoError> {
        if result == 0 {
            return Ok(());
        }
        // SAFETY: The text belongs to the driver and is read at once.
        let why = unsafe { CStr::from_ptr((self.maker.trouble)(self.raw.as_ptr())) };
        let why = why.to_string_lossy();
        Err(VideoError::Broken(format!("{why} ({result})")))
    }
}

/// When the pictures were taken that are kept, each at its place.
type Kept = [Option<u64>; KEPT];

/// A picture that is inside, or what it is going to be.
struct Given {
    place: usize,
    plan: Plan,
    kept: Kept,
}

/// What both threads know.
#[derive(Default)]
struct News {
    watcher: Watcher,
    /// What the card has kept, as it says itself.
    kept: Kept,
    error: Option<VideoError>,
}

#[derive(Default)]
struct Shared(Mutex<News>);

impl Shared {
    fn news(&self) -> MutexGuard<'_, News> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn error(&self) -> VideoError {
        let error = self.news().error.clone();
        error.unwrap_or_else(|| VideoError::Broken("the encoder has stopped".to_owned()))
    }
}

/// Which older pictures the card should keep, and on which of them the next one builds.
#[derive(Debug)]
struct Shelf {
    kept: Kept,
    /// How many there can be.
    room: usize,
    /// Whether nothing builds on every second picture, and whether that was so for the last one.
    has_spares: bool,
    was_spare: bool,
    /// What the last one was built on, if it is an older one and nothing builds on the last one.
    owed: Option<u64>,
    /// When the last ones were taken, the newest one at the end.
    near: Vec<u64>,
    /// When something was kept at last, and for a longer time, and whose turn it is next.
    soon: u64,
    long: u64,
    turn: usize,
}

/// How a picture has to be encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Plan {
    base: Base,
    /// Whether nothing builds on it.
    is_spare: bool,
    /// The kept one that it builds on, and where it is kept itself.
    from: Option<usize>,
    to: Option<usize>,
    /// Nothing may build on these any more.
    forgotten: Vec<u64>,
}

impl Shelf {
    fn new(room: usize, has_spares: bool) -> Self {
        Self {
            kept: [None; KEPT],
            room: room.min(KEPT),
            has_spares,
            was_spare: false,
            owed: None,
            near: Vec::new(),
            soon: 0,
            long: 0,
            turn: 0,
        }
    }

    /// Decides what a picture builds on that was taken at this time. If that is gone, it builds on
    /// nothing.
    fn plan(&mut self, time: u64, wish: Base) -> Plan {
        let wish = match (wish, self.owed.take()) {
            (Base::Last, Some(since)) => Base::Kept(since),
            (wish, _) => wish,
        };
        let from = match wish {
            Base::Kept(since) => self.kept.iter().position(|kept| *kept == Some(since)),
            Base::Nothing | Base::Last => None,
        };
        let base = match wish {
            Base::Last if !self.near.is_empty() => Base::Last,
            Base::Kept(_) if from.is_some() => wish,
            _ => Base::Nothing,
        };
        let is_spare = self.has_spares && base != Base::Nothing && !self.was_spare;
        self.was_spare = is_spare;
        let mut forgotten = Vec::new();
        match (base, from) {
            (Base::Kept(since), Some(from)) => {
                // Nobody knows who has seen the others.
                forgotten.extend(self.near.iter().filter(|near| **near > since));
                for (place, kept) in self.kept.iter_mut().enumerate() {
                    if place != from {
                        *kept = None;
                    }
                }
                // What it builds on stays as long as possible, because this one may get lost too.
                (self.soon, self.long) = (time, time);
                self.turn = usize::from(from == TURNS[0]);
                self.near.clear();
                self.owed = is_spare.then_some(since);
            }
            (Base::Nothing, _) => {
                self.kept = [None; KEPT];
                self.near.clear();
                (self.soon, self.long, self.turn) = (time, time, 0);
            }
            _ => {}
        }
        let to = if is_spare {
            None
        } else {
            self.keep(base, time)
        };
        if self.near.len() == NEAR {
            self.near.remove(0);
        }
        self.near.push(time);
        Plan {
            base,
            is_spare,
            from,
            to,
            forgotten,
        }
    }

    /// Where a picture is kept, if it is.
    fn keep(&mut self, base: Base, time: u64) -> Option<usize> {
        let is_due =
            |since: u64, pause: u64| base == Base::Nothing || time.saturating_sub(since) >= pause;
        let to = if self.room > LONG && is_due(self.long, LATE) {
            self.long = time;
            LONG
        } else if self.room > 0 && is_due(self.soon, SOON) {
            let turn = self.turn % TURNS.len().min(self.room);
            self.turn = turn + 1;
            TURNS[turn]
        } else {
            return None;
        };
        self.soon = time;
        self.kept[to] = Some(time);
        Some(to)
    }
}

/// How much there is to do, as in `chip.h`.
fn haste(size: Size, rate: u32) -> i32 {
    let pixels = size.pixels() * u64::from(rate);
    i32::from(pixels > CALM) + i32::from(pixels > BUSY)
}

/// Bits that a picture can borrow from later ones, if everything may be so much later.
fn buffer(bits: u32, patience: Duration) -> u32 {
    (bits as f32 * (BORROWED + patience.as_secs_f32() / 2.0)) as u32
}

/// An encoder for pictures of one card.
pub(super) struct Direct {
    pub(super) gpu: Arc<Gpu>,
    format: Format,
    chip: Arc<Chip>,
    recipe: Recipe,
    scaler: Option<Scaler>,
    /// Brings pictures from another card.
    ferry: Option<Ferry>,
    pictures: Vec<(ID3D11Texture2D, Option<ID3D11VideoProcessorOutputView>)>,
    shelf: Shelf,
    /// The places that can be used, and those on their way.
    free: Receiver<usize>,
    given: Option<Sender<Given>>,
    shared: Arc<Shared>,
    listener: Option<JoinHandle<()>>,
}

impl Direct {
    pub(super) fn new(
        gpu: &Arc<Gpu>,
        recipe: Recipe,
        format: Format,
        outlet: Outlet,
    ) -> Result<Self, VideoError> {
        let room = recipe.size.in_blocks();
        let wish = Wish {
            device: gpu.device.as_raw(),
            format: match format {
                Format::H264 => 0,
                Format::Hevc => 1,
                Format::Av1 => 2,
            },
            width: recipe.size.width,
            height: recipe.size.height,
            room_width: room.width,
            room_height: room.height,
            rate: recipe.rate.max(1),
            bits: recipe.bits,
            buffer: buffer(recipe.bits, recipe.patience),
            finest: FINEST,
            kept: KEPT as u32,
            has_spares: recipe.has_spares.into(),
            haste: haste(recipe.size, recipe.rate),
        };
        let (chip, kept) = Chip::open(gpu, &wish)?;
        let chip = Arc::new(chip);
        let mut pictures = Vec::with_capacity(PLACES);
        for place in 0..PLACES {
            let binding = D3D11_BIND_RENDER_TARGET.0;
            let texture = gpu.texture(room, DXGI_FORMAT_NV12, binding)?;
            // SAFETY: The texture is one of the same card. It is only released together with
            // `Self`, and by then, nobody encodes anything any more.
            let result =
                unsafe { (chip.maker.furnish)(chip.raw.as_ptr(), place as u32, texture.as_raw()) };
            chip.check(result)?;
            pictures.push((texture, None));
        }

        let ((give, given), (release, free)) = (mpsc::channel(), mpsc::channel());
        for place in 0..PLACES {
            // The other end is still here.
            let _ = release.send(place);
        }
        let shared = Arc::<Shared>::default();
        let exit = Exit {
            chip: Arc::clone(&chip),
            format,
            size: recipe.size,
            outlet,
            shared: Arc::clone(&shared),
        };
        let listener = thread::Builder::new()
            .name("encoder".to_owned())
            .spawn(move || {
                Turn::Early.take();
                if let Err(error) = exit.listen(&given, &release) {
                    exit.shared.news().error = Some(error);
                }
            })
            .map_err(|error| VideoError::Broken(error.to_string()))?;
        Ok(Self {
            gpu: Arc::clone(gpu),
            format,
            chip,
            recipe,
            scaler: None,
            ferry: None,
            pictures,
            shelf: Shelf::new(kept, recipe.has_spares),
            free,
            given: Some(give),
            shared,
            listener: Some(listener),
        })
    }

    /// Whether it can take a picture from where it is.
    pub(super) fn reaches(&mut self, source: &Texture) -> bool {
        if Arc::ptr_eq(&source.gpu, &self.gpu) {
            return true;
        }
        if !self.ferry.as_ref().is_some_and(|ferry| ferry.fits(source)) {
            let ferry = Ferry::new(source, self.recipe.size);
            if let Err(error) = &ferry {
                tracing::debug!(%error, "another card does not get its pictures ready");
            }
            self.ferry = ferry.ok();
        }
        self.ferry.is_some()
    }

    /// Brings a picture to the size and the colours that the card needs.
    fn scale(&mut self, source: &Texture, place: usize) -> Result<(), VideoError> {
        if !Arc::ptr_eq(&source.gpu, &self.gpu)
            && let Some(ferry) = &self.ferry
        {
            return ferry.carry(source, &self.gpu, &self.pictures[place].0);
        }
        let size = self.recipe.size;
        let room = size.in_blocks();
        let scaler = match self.scaler.take() {
            Some(scaler) if scaler.from == source.size => scaler,
            _ => {
                self.pictures.iter_mut().for_each(|(_, view)| *view = None);
                Scaler::new(&self.gpu, source.size, size, room, DXGI_FORMAT_NV12)?
            }
        };
        let (texture, view) = &mut self.pictures[place];
        let view = match view {
            Some(view) => view,
            None => view.insert(scaler.target(texture)?),
        };
        scaler.run(source, view)?;
        self.scaler = Some(scaler);
        self.gpu.frame(texture, size, room);
        Ok(())
    }

    pub(super) fn encode(
        &mut self,
        source: &Texture,
        time: u64,
        wish: Base,
    ) -> Result<Answer, VideoError> {
        let place = match self.free.recv_timeout(PATIENCE) {
            Ok(place) => place,
            Err(RecvTimeoutError::Timeout) => return Ok(Answer::Busy),
            Err(RecvTimeoutError::Disconnected) => return Err(self.shared.error()),
        };
        self.scale(source, place)?;
        let wish = match wish {
            // Nothing can build on what the card did not want to keep.
            Base::Kept(since) if !self.shared.news().kept.contains(&Some(since)) => Base::Nothing,
            wish => wish,
        };
        let plan = self.shelf.plan(time, wish);
        let (maker, raw) = (self.chip.maker, self.chip.raw.as_ptr());
        for time in &plan.forgotten {
            // It may not have that one any more, or never look at it again anyway.
            // SAFETY: A plain call.
            unsafe { (maker.forget)(raw, *time) };
        }
        let number = |place: Option<usize>| place.map_or(-1, |place| place as i32);
        let order = Order {
            time,
            is_start: (plan.base == Base::Nothing).into(),
            is_spare: plan.is_spare.into(),
            from: number(plan.from),
            to: number(plan.to),
        };
        // SAFETY: The value outlives the call, and the place is free.
        let result = unsafe { (maker.encode)(raw, place as u32, &raw const order) };
        self.chip.check(result)?;
        let given = Given {
            place,
            plan,
            kept: self.shelf.kept,
        };
        let give = self.given.as_ref();
        if give.is_some_and(|give| give.send(given).is_ok()) {
            Ok(Answer::Taken)
        } else {
            Err(self.shared.error())
        }
    }

    /// There are so many bits per second from now on, and everything may be so much later.
    pub(super) fn adapt(&mut self, bits: u32, patience: Duration) -> Result<(), VideoError> {
        if (bits, patience) == (self.recipe.bits, self.recipe.patience) {
            return Ok(());
        }
        (self.recipe.bits, self.recipe.patience) = (bits, patience);
        let chip = &self.chip;
        // SAFETY: A plain call.
        let result = unsafe { (chip.maker.adapt)(chip.raw.as_ptr(), bits, buffer(bits, patience)) };
        chip.check(result)
    }

    /// Nothing builds on every second picture from now on, or the other way round. Returns whether
    /// that is possible without beginning anew.
    pub(super) fn set_spares(&mut self, has_spares: bool) -> bool {
        if skill(&self.gpu, self.format) != Skill::Everything {
            // Another one could not do that either.
            return true;
        }
        let is_possible = self.chip.maker.picks_spares != 0 || has_spares == self.recipe.has_spares;
        if is_possible {
            self.recipe.has_spares = has_spares;
            self.shelf.has_spares = has_spares;
        }
        is_possible
    }

    /// The bits that a picture needs on average, or movement falls apart.
    pub(super) fn demand(&self) -> Option<f32> {
        self.shared.news().watcher.demand()
    }
}

impl Drop for Direct {
    fn drop(&mut self) {
        // The listener hands over everything that is still inside, and ends then.
        self.given = None;
        if let Some(listener) = self.listener.take() {
            drop(listener.join());
        }
    }
}

/// Takes encoded pictures out of the card.
struct Exit {
    chip: Arc<Chip>,
    format: Format,
    size: Size,
    outlet: Outlet,
    shared: Arc<Shared>,
}

impl Exit {
    fn listen(&self, given: &Receiver<Given>, free: &Sender<usize>) -> Result<(), VideoError> {
        let (maker, raw) = (self.chip.maker, self.chip.raw.as_ptr());
        for given in given {
            let mut picture = Picture {
                data: ptr::null(),
                size: 0,
                time: 0,
                is_start: 0,
                step: 0,
                kept: -1,
            };
            // SAFETY: The value outlives the call, and something was given at this place.
            let result = unsafe { (maker.take)(raw, given.place as u32, &raw mut picture) };
            self.chip.check(result)?;
            let data = if picture.data.is_null() {
                &[]
            } else {
                // SAFETY: There are so many bytes until the place is given back, below.
                unsafe { slice::from_raw_parts(picture.data, picture.size) }
            };
            self.hand_over(data, &picture, &given);
            // SAFETY: Nobody looks at the bytes any more.
            let result = unsafe { (maker.give_back)(raw, given.place as u32) };
            self.chip.check(result)?;
            // At the end, nobody needs it any more.
            let _ = free.send(given.place);
        }
        Ok(())
    }

    fn hand_over(&self, data: &[u8], picture: &Picture, given: &Given) {
        let is_start = picture.is_start != 0;
        // Some of them do not say so themselves.
        let is_known = self.chip.maker.picks_spares != 0 && given.plan.is_spare;
        let is_spare = !is_start && (is_known || units::is_spare(self.format, units::units(data)));
        let base = if is_start {
            Base::Nothing
        } else {
            given.plan.base
        };
        let mut kept = given.kept;
        {
            let mut news = self.shared.news();
            if picture.step > 0 {
                let kind = match (is_start, is_spare) {
                    (true, _) => Kind::Start,
                    (false, true) => Kind::Spare,
                    (false, false) => Kind::Usual,
                };
                news.watcher.learn(kind, picture.step, data.len());
            }
            follow(&mut news.kept, base, given.plan.from, picture);
            for (kept, real) in kept.iter_mut().zip(&news.kept) {
                *kept = kept.filter(|time| *real == Some(*time));
            }
        }
        (self.outlet)(Encoded {
            format: self.format,
            data: Bytes::copy_from_slice(data),
            base,
            is_spare,
            kept,
            time: picture.time,
            size: self.size,
        });
    }
}

/// Writes down what the card keeps after a picture that builds on a certain other one.
fn follow(real: &mut Kept, base: Base, from: Option<usize>, picture: &Picture) {
    for (place, kept) in real.iter_mut().enumerate() {
        if base != Base::Last && Some(place) != from {
            *kept = None;
        }
    }
    let place = usize::try_from(picture.kept).ok();
    if let Some(kept) = place.and_then(|place| real.get_mut(place)) {
        *kept = Some(picture.time);
    }
}

/// What a card has shown that it can do in its own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skill {
    /// Less than it says, so it is used like all others.
    Nothing,
    /// Everything apart from pictures on which nothing builds.
    Plain,
    Everything,
}

/// Cards that were tried out, with formats and results.
static KNOWN: Mutex<Vec<(LUID, Format, Skill)>> = Mutex::new(Vec::new());

/// How large the pictures of a try are, and how many there are of them.
const SMALL: Size = Size::new(640, 360);
const TRIES: u32 = 14;
/// How far values may be from what they should be, on average.
const LIMIT: f64 = 6.0;

/// What a card can do in a format. It has to show that once, with a few pictures.
pub(super) fn skill(gpu: &Arc<Gpu>, format: Format) -> Skill {
    if maker(gpu.vendor).is_none() {
        return Skill::Nothing;
    }
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut found = known.iter();
    let found = found.find(|(card, of, _)| (*card, *of) == (gpu.luid, format));
    if let Some((.., skill)) = found {
        return *skill;
    }
    // Somebody looks at the pictures who misses a few of them, with and without some on which
    // nothing builds.
    let missed = [[4, 5, 6], [5, 8, 9]];
    let mut skill = Skill::Everything;
    for (has_spares, otherwise) in [(false, Skill::Nothing), (true, Skill::Plain)] {
        let missed = missed[usize::from(has_spares)];
        let misses = |number| missed.contains(&number);
        if let Err(error) = watch([gpu, gpu], format, has_spares, TRIES, misses) {
            let (adapter, name) = (&gpu.name, format.name());
            tracing::info!(%adapter, name, has_spares, %error, "its own way does not work");
            skill = otherwise;
            break;
        }
    }
    known.push((gpu.luid, format, skill));
    skill
}

/// What somebody has seen who has missed something.
#[derive(Debug, Default)]
struct Seen {
    /// How many pictures they got on which nothing builds, and how many of those they left out.
    spares: u32,
    /// How often they went on from an older picture, and how often from one that builds on nothing.
    repairs: u32,
    starts: u32,
    /// How far values were from what they should have been, in the worst picture.
    distance: f64,
}

/// Watches `count` pictures like somebody who misses some of them, and leaves out all on which
/// nothing builds if there are any. Whenever something is missing, the next one builds on the newest
/// one of those that they have. The pictures are on the first card, and encoded on the second one.
fn watch(
    [home, gpu]: [&Arc<Gpu>; 2],
    format: Format,
    has_spares: bool,
    count: u32,
    misses: impl Fn(u32) -> bool,
) -> Result<Seen, VideoError> {
    let recipe = Recipe {
        size: SMALL,
        full: SMALL,
        rate: 30,
        bits: 4_000_000,
        most: 4_000_000,
        content: Content::Lively,
        by: EncodedBy::Adapter,
        has_spares,
        patience: Duration::ZERO,
    };
    let (give, shots) = mpsc::channel();
    // Nobody waits for it any more after something has gone wrong.
    let outlet: Outlet = Arc::new(move |shot| drop(give.send(shot)));
    let mut encoder = Direct::new(gpu, recipe, format, outlet)?;
    let mut decoder = codec::decoder(format)?;
    let mut scenery = Scenery::new(0, false);
    let desk = Texture::new(Arc::clone(home), Scenery::size())?;
    let broken = |what: &str| VideoError::Broken(what.to_owned());
    if !encoder.reaches(&desk) {
        return Err(VideoError::Unsupported(
            "nobody brings it pictures".to_owned(),
        ));
    }
    let mut seen = Seen::default();
    // What they have and could go on from, and whether the next picture has to help them.
    let (mut had, mut is_lost) = (None, false);
    for number in 0..count {
        let pixels = Pixels {
            size: Scenery::size(),
            stride: Scenery::size().width as usize * 4,
            data: scenery.paint(number, number as f32 / 30.0),
        };
        desk.upload(&pixels);
        let wish = match had {
            _ if !is_lost => Base::Last,
            Some(since) => Base::Kept(since),
            None => Base::Nothing,
        };
        if encoder.encode(&desk, u64::from(number) * 33_333, wish)? != Answer::Taken {
            return Err(broken("it is too busy"));
        }
        let shot: Encoded = shots
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_nothing| encoder.shared.error())?;
        if shot.is_spare {
            if shot.kept.contains(&Some(shot.time)) {
                return Err(broken("it keeps something on which nothing builds"));
            }
            // They still need help after that, or none at all.
            seen.spares += 1;
            continue;
        }
        if misses(number) {
            is_lost = true;
            continue;
        }
        match shot.base {
            Base::Nothing => seen.starts += 1,
            Base::Kept(_) => seen.repairs += 1,
            Base::Last if is_lost => return Err(broken("it does not build on what it should")),
            Base::Last => {}
        }
        is_lost = false;
        let shown = decoder.decode(&shot.data, Some(SMALL))?;
        let shown = shown.ok_or_else(|| broken("there is no picture"))?;
        let mut wanted = Tables::new(SMALL, shown.colours());
        Converter::default().take(Image::Memory(pixels), &mut wanted)?;
        let pairs = shown.brightness().iter().zip(&wanted.brightness);
        let wrong: u64 = pairs
            .map(|(is, should)| u64::from(is.abs_diff(*should)))
            .sum();
        let distance = wrong as f64 / SMALL.pixels() as f64;
        seen.distance = seen.distance.max(distance);
        if distance > LIMIT {
            let what = format!("picture {number} is {distance:.1} away from what it should be");
            return Err(VideoError::Broken(what));
        }
        // Whatever is kept and was not seen does not help them.
        let times = shot.kept.into_iter().flatten();
        had = times
            .filter(|time| Some(*time) == had || *time == shot.time)
            .max();
    }
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_missed_something_finds_a_picture_to_go_on_from() {
        for has_spares in [false, true] {
            let mut shelf = Shelf::new(3, has_spares);
            let first = shelf.plan(0, Base::Last);
            assert_eq!((first.base, first.to), (Base::Nothing, Some(LONG)));
            let mut time = 0;
            for number in 1..600 {
                time += 16_667;
                let plan = shelf.plan(time, Base::Last);
                assert_eq!((plan.base, plan.from), (Base::Last, None));
                let is_spare = has_spares && number % 2 == 1;
                assert!(!is_spare || plan.to.is_none(), "{number}");
                // There always is one that is neither old nor from this very moment.
                let ages = shelf.kept.iter().flatten().map(|kept| time - kept);
                let is_useful = |age: u64| (200_000..1_000_000).contains(&age);
                assert!(time < SOON || ages.clone().any(is_useful), "{time}");
            }
            let since = shelf.kept.iter().flatten().copied().min().unwrap();
            let plan = shelf.plan(time + 16_667, Base::Kept(since));
            assert_eq!(plan.base, Base::Kept(since));
            assert_eq!(plan.forgotten.len(), NEAR);
            assert_eq!(shelf.kept.iter().flatten().count(), 1);
            // What is gone is gone.
            let plan = shelf.plan(time + 33_333, Base::Kept(1));
            assert_eq!((plan.base, plan.from), (Base::Nothing, None));
        }
    }

    #[test]
    fn nobody_goes_on_from_a_picture_on_which_nothing_builds() {
        let mut shelf = Shelf::new(3, true);
        for number in 0..40 {
            shelf.plan(number * 33_333, Base::Last);
        }
        let since = shelf.kept.iter().flatten().copied().max().unwrap();
        // The next one is used, and the one after that is spare.
        let plan = shelf.plan(40 * 33_333, Base::Kept(since));
        assert_eq!(plan.base, Base::Kept(since));
        assert_eq!(shelf.plan(41 * 33_333, Base::Last).base, Base::Last);
        shelf.plan(42 * 33_333, Base::Last);
        // This one is spare, so the one after it has to build on the same.
        let plan = shelf.plan(43 * 33_333, Base::Kept(since));
        assert_eq!((plan.base, plan.to), (Base::Kept(since), None));
        assert_eq!(shelf.plan(44 * 33_333, Base::Last).base, Base::Kept(since));
        assert_eq!(shelf.plan(45 * 33_333, Base::Last).base, Base::Last);
    }

    #[test]
    fn a_card_that_keeps_nothing_begins_anew() {
        let mut shelf = Shelf::new(0, false);
        for time in 0..100 {
            let plan = shelf.plan(time * 100_000, Base::Last);
            assert_eq!((plan.from, plan.to), (None, None));
        }
        assert_eq!(shelf.plan(1, Base::Kept(0)).base, Base::Nothing);
    }

    #[test]
    fn large_pictures_are_made_in_a_hurry() {
        let size = |width, height| Size::new(width, height);
        assert_eq!(haste(size(1920, 1080), 120), 0);
        assert_eq!(haste(size(2560, 1440), 60), 0);
        assert_eq!(haste(size(3840, 2160), 60), 1);
        assert_eq!(haste(size(3840, 2160), 120), 2);
    }

    #[test]
    fn only_what_the_card_says_is_kept() {
        let picture = |time, kept| Picture {
            data: ptr::null(),
            size: 0,
            time,
            is_start: 0,
            step: 0,
            kept,
        };
        let mut kept = [None; KEPT];
        follow(&mut kept, Base::Nothing, None, &picture(1, 2));
        follow(&mut kept, Base::Last, None, &picture(2, 0));
        follow(&mut kept, Base::Last, None, &picture(3, -1));
        assert_eq!(kept, [Some(2), None, Some(1)]);
        // Whoever builds on one of them gives up all others.
        follow(&mut kept, Base::Kept(2), Some(0), &picture(4, 1));
        assert_eq!(kept, [Some(2), Some(4), None]);
        follow(&mut kept, Base::Last, None, &picture(5, 99));
        assert_eq!(kept, [Some(2), Some(4), None]);
    }

    #[test]
    fn cards_do_what_they_say() {
        let adapters = Gpu::all().unwrap();
        let all: Vec<_> = adapters
            .filter_map(|adapter| Gpu::open(&adapter).ok())
            .collect();
        let known = all.iter().filter(|card| is_known(card.vendor));
        for (card, home) in known.flat_map(|card| all.iter().map(move |home| (card, home))) {
            for format in [Format::Av1, Format::Hevc, Format::H264] {
                // Every now and then, one or several pictures get lost.
                let misses = |number: u32| {
                    let value = number.wrapping_mul(2_654_435_761) >> 16;
                    number > 0 && (value.is_multiple_of(13) || number % 50 > 46)
                };
                for has_spares in [false, true] {
                    let seen = watch([home, card], format, has_spares, 100, misses);
                    let (from, name) = (&home.name, format.name());
                    println!("{from} to {}, {name}: {has_spares} {seen:?}", card.name);
                    match seen {
                        // Not every card knows every format.
                        Err(VideoError::Unsupported(_)) => {}
                        other => assert!(other.is_ok(), "{other:?}"),
                    }
                }
            }
        }
    }
}
