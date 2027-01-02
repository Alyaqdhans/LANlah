//! Encodes on graphics cards through the interface of whoever made them.
//!
//! The system knows these encoders as well, but only some of their settings. With the others, a
//! game needs about a third fewer bits to look the same: the card takes its time for every picture,
//! and looks at several earlier ones. It is still done in half the time, and it keeps some older
//! pictures, so that whoever has missed something goes on from one of those, instead of from one
//! that builds on nothing.
//!
//! How coarse every picture is gets decided in [`crate::ration`], as for all other cards. They could
//! share out the bits themselves, and the pictures would look the same. But they always use
//! everything there is, so whatever is late once stays late, by a tenth of a second in a game. And
//! whenever there are far fewer bits all of a sudden, they send next to nothing for two seconds.
//!
//! One thread gives pictures, and another one waits for what comes out, so it leaves the moment it
//! is done. `native/nvidia.c` and `native/amd.c` talk to the drivers.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem;
use std::ptr::{self, NonNull};
use std::slice;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bytes::Bytes;
use lanlah_punctual::Turn;
use windows::Win32::Foundation::LUID;
use windows::Win32::Graphics::Direct3D11::{D3D11_BIND_RENDER_TARGET, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::core::Interface;

use super::encoder::Answer;
use super::ferry::Ferry;
use super::gpu::{Gpu, Texture};
use super::haste::Work;
use super::scaler::{Scaler, Target};
use crate::codec::{self, Base, Content, Decode, Encoded, Image, KEPT, Outlet, Recipe, VideoError};
use crate::convert::{Converter, Tables};
use crate::fidelity::EncodedBy;
use crate::format::Format;
use crate::picture::{Pixels, Size};
use crate::ration::{Kind, Ration, TRIES};
use crate::scenery::Scenery;
use crate::units;

/// Pictures that can be inside at the same time, as in `chip.h`.
const PLACES: usize = 4;
/// How long a picture waits for a busy encoder before it is left out.
const PATIENCE: Duration = Duration::from_millis(30);
/// How long the card may take for a try that nobody sees.
const WARM_UP: Duration = Duration::from_millis(500);
/// Which of the kept pictures take turns, and which one stays longer, as on other adapters.
const TURNS: [usize; 2] = [0, 1];
const LONG: usize = 2;
/// Microseconds after which they are renewed.
const SOON: u64 = 400_000;
const LATE: u64 = 3_000_000;
/// How many of those pictures the card may still look at on which others can build.
const NEAR: usize = 8;
/// If there are so many microseconds between two pictures, nobody has to do without any.
const SLOW: u64 = 50_000;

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
    step: u32,
}

/// As in `chip.h`.
#[repr(C)]
struct Picture {
    data: *const u8,
    size: usize,
    time: u64,
    is_start: i32,
    kept: i32,
}

/// Nobody but the functions below looks inside.
#[repr(C)]
struct Raw([u8; 0]);

/// What every maker has to offer, as in `chip.h`.
#[repr(C)]
struct Maker {
    whole: i32,
    picks_spares: i32,
    open: unsafe extern "C" fn(*const Wish, *mut *mut Raw, *mut u32, *mut c_char, usize) -> c_int,
    furnish: unsafe extern "C" fn(*mut Raw, u32, *mut c_void) -> c_int,
    lend: Option<unsafe extern "C" fn(*mut Raw, u32, *mut *mut u8, *mut u32) -> c_int>,
    encode: unsafe extern "C" fn(*mut Raw, u32, *const Order) -> c_int,
    take: unsafe extern "C" fn(*mut Raw, u32, *mut Picture) -> c_int,
    give_back: unsafe extern "C" fn(*mut Raw, u32) -> c_int,
    forget: unsafe extern "C" fn(*mut Raw, u64) -> c_int,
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
    /// Whoever only wants to know how large it gets. Nobody sees it then.
    curious: Option<Sender<usize>>,
}

/// What has come out.
#[derive(Default)]
struct News {
    /// What the card has kept, as it says itself.
    kept: Kept,
    /// Whether nobody got the last picture, because it was far too large.
    is_owing: bool,
    error: Option<VideoError>,
}

/// What both threads know.
struct Shared {
    news: Mutex<News>,
    /// Decides how coarse every picture has to be.
    ration: Mutex<Ration>,
}

impl Shared {
    fn news(&self) -> MutexGuard<'_, News> {
        self.news.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ration(&self) -> MutexGuard<'_, Ration> {
        self.ration.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// Whether it is exactly every second one, because the card decides that itself.
    is_strict: bool,
    /// What the last one was built on, if it is an older one and nothing builds on the last one.
    owed: Option<u64>,
    /// When the last ones were taken on which others can build, the newest one at the end, and when
    /// the last one of all was taken.
    near: Vec<u64>,
    last: Option<u64>,
    /// When something was kept at last, and for a longer time, and whose turn it is next.
    soon: u64,
    long: u64,
    turn: usize,
}

/// How a picture has to be encoded. Usually, it builds on nothing and is not kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

impl Plan {
    /// What the picture is for.
    fn kind(&self) -> Kind {
        match self.base {
            Base::Nothing => Kind::Start,
            _ if self.is_spare => Kind::Spare,
            _ => Kind::Usual,
        }
    }
}

impl Shelf {
    fn new(room: usize, has_spares: bool, is_strict: bool) -> Self {
        Self {
            kept: [None; KEPT],
            room: room.min(KEPT),
            has_spares,
            was_spare: false,
            is_strict,
            owed: None,
            near: Vec::new(),
            last: None,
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
            Base::Last if self.last.is_some() => Base::Last,
            Base::Kept(_) if from.is_some() => wish,
            _ => Base::Nothing,
        };
        // While hardly anything happens, every picture should make the next one better.
        let last = self.last.replace(time).unwrap_or(time);
        let pause = time.saturating_sub(last);
        let is_due = !self.was_spare && (self.is_strict || pause <= SLOW);
        let is_spare = self.has_spares && is_due && base != Base::Nothing;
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
            if self.near.len() == NEAR {
                self.near.remove(0);
            }
            self.near.push(time);
            self.keep(base, time)
        };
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

/// An encoder for pictures of one card.
pub(super) struct Direct {
    pub(super) gpu: Arc<Gpu>,
    format: Format,
    chip: Arc<Chip>,
    recipe: Recipe,
    /// The size of all textures.
    room: Size,
    /// What it has to do, and how much haste it is in.
    work: Work,
    haste: i32,
    /// How many of the last pictures in a row had to wait because it still had too many others, and
    /// whether there were so many that another one should take over.
    waited: u32,
    is_slow: bool,
    /// Whether nobody knows yet how large pictures get.
    is_fresh: bool,
    scaler: Option<Scaler>,
    /// Brings pictures from another card.
    ferry: Option<Ferry>,
    pictures: Vec<(ID3D11Texture2D, Option<Target>)>,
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
        let number = match format {
            Format::H264 => 0,
            Format::Hevc => 1,
            Format::Av1 => 2,
        };
        let is_whole = maker(gpu.vendor).is_some_and(|maker| maker.whole >> number & 1 != 0);
        let room = if is_whole {
            recipe.size.in_blocks()
        } else {
            recipe.size
        };
        let work = Work::new(gpu.luid, format, recipe.size, recipe.rate);
        let haste = work.haste();
        let wish = Wish {
            device: gpu.device.as_raw(),
            format: number,
            width: recipe.size.width,
            height: recipe.size.height,
            room_width: room.width,
            room_height: room.height,
            rate: recipe.rate.max(1),
            kept: KEPT as u32,
            has_spares: recipe.has_spares.into(),
            haste,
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
        let shared = Arc::new(Shared {
            news: Mutex::default(),
            ration: Mutex::new(Ration::of(recipe)),
        });
        let mut exit = Exit {
            chip: Arc::clone(&chip),
            format,
            size: recipe.size,
            outlet,
            has_begun: false,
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
        let is_strict = chip.maker.picks_spares == 0;
        Ok(Self {
            gpu: Arc::clone(gpu),
            format,
            chip,
            recipe,
            room,
            work,
            haste,
            waited: 0,
            is_slow: false,
            is_fresh: true,
            scaler: None,
            ferry: None,
            pictures,
            shelf: Shelf::new(kept, recipe.has_spares, is_strict),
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
            let ferry = Ferry::new(source, self.recipe.size, self.room);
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
            return ferry.carry(source, |data, stride| self.land(place, data, stride))?;
        }
        let (size, room) = (self.recipe.size, self.room);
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
        Ok(())
    }

    /// Takes a picture from memory that is ready to be encoded, with so many bytes from one row to
    /// the next.
    fn land(&self, place: usize, data: &[u8], stride: usize) -> Result<(), VideoError> {
        let Some(lend) = self.chip.maker.lend else {
            // SAFETY: The texture has the same size and format as the one that this comes from, and
            // this is all of its memory. The colours follow the brightness in both.
            unsafe {
                self.gpu.context.UpdateSubresource(
                    &self.pictures[place].0,
                    0,
                    None,
                    data.as_ptr().cast(),
                    stride as u32,
                    0,
                );
            }
            return Ok(());
        };
        let (mut memory, mut length) = (ptr::null_mut(), 0);
        let raw = self.chip.raw.as_ptr();
        // SAFETY: Both values outlive the call, and the place is free.
        let result = unsafe { lend(raw, place as u32, &raw mut memory, &raw mut length) };
        self.chip.check(result)?;
        let (width, length) = (self.room.width as usize, length as usize);
        let rows = self.room.height as usize / 2 * 3;
        if memory.is_null() || length < width {
            return Err(VideoError::Broken("there is no memory".to_owned()));
        }
        // SAFETY: There are so many rows, each of them as long as it says, and nobody else uses them
        // until the picture is given.
        let memory = unsafe { slice::from_raw_parts_mut(memory, length * rows) };
        for (to, from) in memory
            .chunks_exact_mut(length)
            .zip(data.chunks_exact(stride))
        {
            to[..width].copy_from_slice(&from[..width]);
        }
        Ok(())
    }

    /// A place for the next picture, if there is one in time.
    fn place(&mut self) -> Result<Option<usize>, VideoError> {
        if let Ok(place) = self.free.try_recv() {
            self.waited = 0;
            return Ok(Some(place));
        }
        self.waited += 1;
        // For a whole second, all of them had to wait.
        if self.waited == self.recipe.rate {
            self.is_slow |= self.work.is_too_much(self.haste);
        }
        match self.free.recv_timeout(PATIENCE) {
            Ok(place) => Ok(Some(place)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(self.shared.error()),
        }
    }

    /// Lets the card encode what is at a place, which was taken at this time.
    fn give(&self, given: Given, time: u64, step: u32) -> Result<(), VideoError> {
        let plan = &given.plan;
        let number = |place: Option<usize>| place.map_or(-1, |place| place as i32);
        let order = Order {
            time,
            is_start: (plan.base == Base::Nothing).into(),
            is_spare: plan.is_spare.into(),
            from: number(plan.from),
            to: number(plan.to),
            step,
        };
        let (maker, raw) = (self.chip.maker, self.chip.raw.as_ptr());
        // SAFETY: The value outlives the call, and the place is free.
        let result = unsafe { (maker.encode)(raw, given.place as u32, &raw const order) };
        self.chip.check(result)?;
        let give = self.given.as_ref();
        if give.is_some_and(|give| give.send(given).is_ok()) {
            Ok(())
        } else {
            Err(self.shared.error())
        }
    }

    /// Finds out how large pictures like this one get that build on nothing, before anybody needs
    /// one. Nobody sees these tries. Returns whether the card does what it is told.
    pub(super) fn prepare(&mut self, model: &Texture) -> Result<bool, VideoError> {
        self.is_fresh = false;
        let mut is_fine = true;
        for number in 0..TRIES {
            let Some(step) = self.ration().plan_try(number) else {
                break;
            };
            let Some(place) = self.place()? else {
                break;
            };
            self.scale(model, place)?;
            let (tell, size) = mpsc::channel();
            let given = Given {
                place,
                plan: Plan::default(),
                kept: [None; KEPT],
                curious: Some(tell),
            };
            self.give(given, 0, step)?;
            match size.recv_timeout(WARM_UP) {
                Ok(size) => is_fine &= self.ration().learn_try(step, size),
                // It is busy with something else. Then the first picture is a guess.
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return Err(self.shared.error()),
            }
        }
        Ok(is_fine)
    }

    pub(super) fn encode(
        &mut self,
        source: &Texture,
        time: u64,
        wish: Base,
    ) -> Result<Answer, VideoError> {
        if self.is_fresh {
            self.prepare(source)?;
        }
        let Some(place) = self.place()? else {
            return Ok(Answer::Busy);
        };
        self.scale(source, place)?;
        let wish = {
            let mut news = self.shared.news();
            match wish {
                _ if mem::take(&mut news.is_owing) => Base::Nothing,
                // Nothing can build on what the card did not want to keep.
                Base::Kept(since) if !news.kept.contains(&Some(since)) => Base::Nothing,
                wish => wish,
            }
        };
        let plan = self.shelf.plan(time, wish);
        let (maker, raw) = (self.chip.maker, self.chip.raw.as_ptr());
        for time in &plan.forgotten {
            // It may not have that one any more, or never look at it again anyway.
            // SAFETY: A plain call.
            unsafe { (maker.forget)(raw, *time) };
        }
        let step = self.ration().next(time, plan.kind());
        let given = Given {
            place,
            plan,
            kept: self.shelf.kept,
            curious: None,
        };
        self.give(given, time, step)?;
        Ok(Answer::Taken)
    }

    /// Decides how coarse every picture has to be.
    pub(super) fn ration(&self) -> MutexGuard<'_, Ration> {
        self.shared.ration()
    }

    /// Whether it cannot keep up, although another one could that does less for every picture.
    pub(super) const fn is_slow(&self) -> bool {
        self.is_slow
    }

    /// Whether nobody got the last picture, because it was far too large.
    pub(super) fn is_owing(&self) -> bool {
        self.shared.news().is_owing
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
    /// Whether there was a start already. Nobody can do anything with what comes before it.
    has_begun: bool,
    shared: Arc<Shared>,
}

impl Exit {
    fn listen(&mut self, given: &Receiver<Given>, free: &Sender<usize>) -> Result<(), VideoError> {
        let (maker, raw) = (self.chip.maker, self.chip.raw.as_ptr());
        for given in given {
            let mut picture = Picture {
                data: ptr::null(),
                size: 0,
                time: 0,
                is_start: 0,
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
            match &given.curious {
                // Whoever has asked may not wait any more.
                Some(curious) => drop(curious.send(data.len())),
                None if self.lets_out(&picture, data.len()) => {
                    self.hand_over(data, &picture, &given);
                }
                None => {}
            }
            // SAFETY: Nobody looks at the bytes any more.
            let result = unsafe { (maker.give_back)(raw, given.place as u32) };
            self.chip.check(result)?;
            // At the end, nobody needs it any more.
            let _ = free.send(given.place);
        }
        Ok(())
    }

    /// Whether anybody gets a picture with so many bytes. If it is far too large, everybody sees
    /// something sooner when another one is made instead.
    fn lets_out(&mut self, picture: &Picture, bytes: usize) -> bool {
        self.has_begun |= picture.is_start != 0;
        if !self.has_begun {
            self.shared.ration().lose(picture.time);
        } else if self.shared.ration().learn(picture.time, bytes) {
            tracing::debug!(bytes, "a picture is far too large");
            self.has_begun = false;
            self.shared.news().is_owing = true;
        }
        self.has_begun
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
            // Everybody can go on from a start.
            news.is_owing &= !is_start;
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
const ROUND: u32 = 14;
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
        if let Err(error) = watch([gpu, gpu], format, has_spares, (ROUND, 0), misses) {
            let (adapter, name) = (&gpu.name, format.name());
            tracing::info!(%adapter, name, has_spares, %error, "its own way does not work");
            skill = otherwise;
            break;
        }
    }
    known.push((gpu.luid, format, skill));
    skill
}

/// What those have seen who have missed something.
#[derive(Debug, Default)]
struct Seen {
    /// How many pictures there were on which nothing builds.
    spares: u32,
    /// How often they went on from an older picture, and how often from one that builds on nothing.
    repairs: u32,
    starts: u32,
    /// How far values were from what they should have been, in the worst picture.
    distance: f64,
}

/// What is shown in a picture of a try.
fn paint(scenery: &mut Scenery, number: u32) -> Pixels<'_> {
    Pixels {
        size: Scenery::size(),
        stride: Scenery::size().width as usize * 4,
        data: scenery.paint(number, number as f32 / 30.0),
    }
}

/// Shows a picture to somebody. Returns how far it is from what it should be, on average.
fn show(decoder: &mut dyn Decode, shot: &Encoded, wanted: Pixels<'_>) -> Result<f64, VideoError> {
    let missing = || VideoError::Broken("there is no picture".to_owned());
    let shown = decoder.decode(&shot.data, Some(SMALL))?;
    let shown = shown.ok_or_else(missing)?;
    let mut tables = Tables::new(SMALL, shown.colours());
    Converter::default().take(Image::Memory(wanted), &mut tables)?;
    let pairs = shown.brightness().iter().zip(&tables.brightness);
    let wrong: u64 = pairs
        .map(|(is, should)| u64::from(is.abs_diff(*should)))
        .sum();
    Ok(wrong as f64 / SMALL.pixels() as f64)
}

/// Watches `count` pictures like two people who miss the same ones of them. One of both leaves out
/// all on which nothing builds as well. Whenever something is missing, the encoder hears of that so
/// many pictures later, and the next one builds on the newest one of those that they have. The
/// pictures are on the first card, and encoded on the second one.
fn watch(
    [home, gpu]: [&Arc<Gpu>; 2],
    format: Format,
    has_spares: bool,
    (count, later): (u32, u32),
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
    let (mut everybody, mut thrifty) = (codec::decoder(format)?, codec::decoder(format)?);
    let mut scenery = Scenery::new(0, false);
    let desk = Texture::new(Arc::clone(home), Scenery::size())?;
    let broken = |what: &str| VideoError::Broken(what.to_owned());
    if !encoder.reaches(&desk) {
        return Err(VideoError::Unsupported(
            "nobody brings it pictures".to_owned(),
        ));
    }
    desk.upload(&paint(&mut scenery, 0));
    if !encoder.prepare(&desk)? {
        return Err(broken("it does not do what it is told"));
    }
    let mut seen = Seen::default();
    // What they have and could go on from, and since when something is missing.
    let (mut had, mut lost) = (None, None);
    for number in 0..count {
        let pixels = paint(&mut scenery, number);
        desk.upload(&pixels);
        let is_known = lost.is_some_and(|since: u32| number >= since + later);
        let wish = match had {
            _ if !is_known => Base::Last,
            Some(since) => Base::Kept(since),
            None => Base::Nothing,
        };
        if encoder.encode(&desk, u64::from(number) * 33_333, wish)? != Answer::Taken {
            return Err(broken("it is too busy"));
        }
        let shot: Encoded = shots
            .recv_timeout(Duration::from_secs(1))
            .map_err(|_nothing| encoder.shared.error())?;
        let builds_on_last = shot.base == Base::Last;
        if shot.is_spare {
            seen.spares += 1;
            if shot.kept.contains(&Some(shot.time)) {
                return Err(broken("it keeps something on which nothing builds"));
            }
        } else if is_known && builds_on_last {
            return Err(broken("it does not build on what it should"));
        }
        let is_missed = misses(number);
        if is_missed && !shot.is_spare {
            lost = lost.or(Some(number));
        }
        // Without the last one, nobody can do anything with the next one.
        if is_missed || (lost.is_some() && builds_on_last) {
            continue;
        }
        let mut distance = show(&mut *everybody, &shot, pixels)?;
        // Whoever needs help still does after one on which nothing builds.
        if !shot.is_spare {
            distance = show(&mut *thrifty, &shot, pixels)?.max(distance);
            seen.starts += u32::from(shot.base == Base::Nothing);
            seen.repairs += u32::from(matches!(shot.base, Base::Kept(_)));
            lost = None;
            // Whatever is kept and was not seen does not help them.
            let times = shot.kept.into_iter().flatten();
            had = times
                .filter(|time| Some(*time) == had || *time == shot.time)
                .max();
        }
        seen.distance = seen.distance.max(distance);
        if distance > LIMIT {
            let what = format!("picture {number} is {distance:.1} away from what it should be");
            return Err(VideoError::Broken(what));
        }
    }
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_missed_something_finds_a_picture_to_go_on_from() {
        for has_spares in [false, true] {
            let mut shelf = Shelf::new(3, has_spares, false);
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
            // With spare ones in between, it has to forget twice as far back.
            let first = plan.forgotten.iter().min().unwrap();
            let pictures = (time - first) / 16_667;
            assert!(pictures as usize >= (NEAR - 1) * (1 + usize::from(has_spares)));
            assert_eq!(shelf.kept.iter().flatten().count(), 1);
            // What is gone is gone.
            let plan = shelf.plan(time + 33_333, Base::Kept(1));
            assert_eq!((plan.base, plan.from), (Base::Nothing, None));
        }
    }

    #[test]
    fn nobody_goes_on_from_a_picture_on_which_nothing_builds() {
        let mut shelf = Shelf::new(3, true, false);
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
        let mut shelf = Shelf::new(0, false, false);
        for time in 0..100 {
            let plan = shelf.plan(time * 100_000, Base::Last);
            assert_eq!((plan.from, plan.to), (None, None));
        }
        assert_eq!(shelf.plan(1, Base::Kept(0)).base, Base::Nothing);
    }

    #[test]
    fn every_picture_counts_while_hardly_anything_happens() {
        let spares = |pause, is_strict| {
            let mut shelf = Shelf::new(3, true, is_strict);
            let plans = (0..20_u64).map(|number| shelf.plan(number * pause, Base::Last));
            plans.filter(|plan| plan.is_spare).count()
        };
        assert_eq!(spares(33_333, false), 10);
        assert_eq!(spares(100_000, false), 0);
        // Some cards cannot be told.
        assert_eq!(spares(100_000, true), 10);
    }

    #[test]
    fn only_what_the_card_says_is_kept() {
        let picture = |time, kept| Picture {
            data: ptr::null(),
            size: 0,
            time,
            is_start: 0,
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
                    let seen = watch([home, card], format, has_spares, (100, 10), misses);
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
