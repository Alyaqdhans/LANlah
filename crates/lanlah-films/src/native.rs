//! What `native/` offers, made safe.
//!
//! This is the only place that knows about C. Nothing of FFmpeg gets any further, so whoever uses a
//! [`Reel`] cannot do anything wrong with it.

use std::ffi::{CStr, c_char, c_void};
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::{ptr, slice};

use serde::{Deserialize, Serialize};

use crate::Trouble;
use crate::contents::{Contents, Key, Kind, Look, Ring, Track};

/// No time at all.
const UNKNOWN: i64 = i64::MIN;
/// A film has at most so many places that are worth knowing where it can begin.
const MOST_KEYS: usize = 1 << 20;

// What something has come to, see `film.h`.
const AGAIN: i32 = -1;
const OVER: i32 = -2;
const UNSUPPORTED: i32 = -4;
const STOPPED: i32 = -5;
const NO_MEMORY: i32 = -6;

#[repr(C)]
struct RawSource {
    owner: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u64, *mut u8, i32) -> i32,
    size: u64,
}

#[repr(C)]
struct RawTarget {
    owner: *mut c_void,
    write: unsafe extern "C" fn(*mut c_void, u64, *const u8, i32) -> i32,
}

#[repr(C)]
struct RawWish {
    threads: i32,
    adapter: i32,
    has_help: i32,
    piece: i32,
}

#[repr(C)]
struct RawInfo {
    duration: i64,
    bits: i64,
    tracks: i32,
    container: [c_char; 32],
}

#[repr(C)]
struct RawTrack {
    kind: i32,
    is_default: i32,
    codec: [c_char; 32],
    language: [c_char; 16],
    title: [c_char; 96],
    width: i32,
    height: i32,
    across: i32,
    down: i32,
    turn: i32,
    rate: i32,
    per: i32,
    depth: i32,
    is_bright: i32,
    channels: i32,
    samples: i32,
}

#[repr(C)]
struct RawPacketInfo {
    track: i32,
    is_key: i32,
    time: i64,
    duration: i64,
    data: *const u8,
    size: i32,
}

#[repr(C)]
struct RawPicture {
    time: i64,
    duration: i64,
    width: i32,
    height: i32,
}

#[repr(C)]
struct RawForeign {
    plane: [*const u8; 3],
    stride: [i32; 3],
    width: i32,
    height: i32,
    depth: i32,
    layout: i32,
    primaries: i32,
    transfer: i32,
    matrix: i32,
    is_full: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawKey {
    time: i64,
    offset: u64,
}

/// A film that is open. Only C knows what is in there.
#[repr(C)]
struct RawFilm {
    inside: [u8; 0],
    /// It belongs to one thread at a time.
    alone: PhantomData<*mut u8>,
}

/// A packet, which only C knows as well.
#[repr(C)]
struct RawPacket {
    inside: [u8; 0],
    alone: PhantomData<*mut u8>,
}

unsafe extern "C" {
    fn film_open(source: *const RawSource, wish: *const RawWish, film: *mut *mut RawFilm) -> i32;
    fn film_close(film: *mut RawFilm);
    fn film_info(film: *mut RawFilm, info: *mut RawInfo);
    fn film_track(film: *mut RawFilm, track: i32, info: *mut RawTrack) -> i32;
    fn film_choose(film: *mut RawFilm, kind: i32, track: i32) -> i32;
    fn film_helper(film: *mut RawFilm) -> *const c_char;
    fn film_is_refused(film: *const RawFilm) -> i32;
    fn film_room(film: *mut RawFilm, width: i32, height: i32);
    fn film_go(film: *mut RawFilm, time: i64, is_key: i32) -> i32;
    fn film_read(film: *mut RawFilm, packet: *mut *mut RawPacket, info: *mut RawPacketInfo) -> i32;
    fn film_forget(packet: *mut RawPacket);
    fn film_feed(film: *mut RawFilm, kind: i32, packet: *const RawPacket) -> i32;
    fn film_hurry(film: *mut RawFilm, is_hurried: i32);
    fn film_picture(film: *mut RawFilm, picture: *mut RawPicture) -> i32;
    fn film_adopt(film: *mut RawFilm, foreign: *const RawForeign) -> i32;
    fn film_paint(
        film: *mut RawFilm,
        light: *mut u8,
        light_stride: i32,
        colour: *mut u8,
        colour_stride: i32,
        width: i32,
        height: i32,
    ) -> i32;
    fn film_sound(
        film: *mut RawFilm,
        samples: *mut *const f32,
        count: *mut i32,
        time: *mut i64,
    ) -> i32;
    fn film_keys(film: *mut RawFilm, keys: *mut RawKey, room: i32) -> i32;
    fn film_cut(
        film: *mut RawFilm,
        target: *const RawTarget,
        from: i64,
        to: i64,
        is_mkv: i32,
    ) -> i32;
}

/// Why nothing came out, if that is not [trouble](Trouble).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pause {
    /// It needs something else first.
    Again,
    /// There is nothing more.
    Over,
    /// Whoever reads the file has stopped it.
    Stopped,
    /// It does not work at all.
    Broken(Trouble),
}

fn check(result: i32) -> Result<i32, Pause> {
    match result {
        0.. => Ok(result),
        AGAIN => Err(Pause::Again),
        OVER => Err(Pause::Over),
        STOPPED => Err(Pause::Stopped),
        UNSUPPORTED => Err(Pause::Broken(Trouble::Unknown)),
        NO_MEMORY => Err(Pause::Broken(Trouble::TooLarge)),
        _ => Err(Pause::Broken(Trouble::Damaged)),
    }
}

/// Where the bytes of a film come from.
pub(crate) trait Bytes: Send {
    /// How many there are.
    fn size(&self) -> u64;

    /// Reads some of them, and says how many. There are none after the end. Nothing means that
    /// whatever is being done should be given up.
    fn read(&mut self, offset: u64, into: &mut [u8]) -> Option<usize>;
}

/// Where the bytes of a part go. Says whether that has worked.
pub(crate) type Sink<'a> = dyn FnMut(u64, &[u8]) -> bool + 'a;

/// How a film is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish {
    /// How many threads may decode pictures.
    pub threads: u32,
    /// The graphics card that should help, by its place among all of them, or the usual one.
    pub adapter: Option<u32>,
    /// Whether a graphics card may help at all.
    pub has_help: bool,
    /// How many bytes are read at once.
    pub piece: u32,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            threads: 4,
            adapter: None,
            has_help: true,
            piece: 64 * 1024,
        }
    }
}

/// A piece of a track, as it stands in the file.
pub(crate) struct Packet {
    raw: NonNull<RawPacket>,
    pub(crate) track: u32,
    pub(crate) is_key: bool,
    /// In microseconds.
    pub(crate) time: Option<i64>,
    pub(crate) duration: i64,
    data: *const u8,
    size: usize,
}

// SAFETY: A packet has its own memory, or shares it with others that only read it and count who
// does so without getting into each other's way.
unsafe impl Send for Packet {}

impl Packet {
    pub(crate) fn data(&self) -> &[u8] {
        if self.data.is_null() {
            return &[];
        }
        // SAFETY: It is that long, and stays until the packet is dropped.
        unsafe { slice::from_raw_parts(self.data, self.size) }
    }
}

impl Drop for Packet {
    fn drop(&mut self) {
        // SAFETY: Nobody else has it.
        unsafe { film_forget(self.raw.as_ptr()) }
    }
}

/// A picture that was decoded. The pixels are still in the [`Reel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Decoded {
    pub(crate) time: Option<i64>,
    pub(crate) duration: i64,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// A film that is open.
pub(crate) struct Reel {
    film: NonNull<RawFilm>,
    /// What the film reads from. It stays in its place until the film is closed.
    source: NonNull<Box<dyn Bytes>>,
}

// SAFETY: It can be used by any thread, as long as that is one at a time. What FFmpeg does in
// threads of its own only looks at things that do not change meanwhile.
unsafe impl Send for Reel {}

unsafe extern "C" fn read(owner: *mut c_void, offset: u64, into: *mut u8, size: i32) -> i32 {
    // SAFETY: This is what `Reel::open` has handed over, and nobody else uses it while the film does.
    let source = unsafe { &mut *owner.cast::<Box<dyn Bytes>>() };
    let size = usize::try_from(size).unwrap_or(0);
    // SAFETY: There is so much room. It has been zeroed or used before, and only numbers are in it.
    let into = unsafe { slice::from_raw_parts_mut(into, size) };
    // A panic must not go through C.
    let count = catch_unwind(AssertUnwindSafe(|| source.read(offset, into)));
    match count {
        Ok(Some(count)) => count.min(size) as i32,
        Ok(None) | Err(_) => -1,
    }
}

unsafe extern "C" fn write(owner: *mut c_void, offset: u64, from: *const u8, size: i32) -> i32 {
    // SAFETY: This is what `Reel::cut` has handed over, and it outlives the call.
    let sink = unsafe { &mut *owner.cast::<&mut Sink<'_>>() };
    let size = usize::try_from(size).unwrap_or(0);
    // SAFETY: It is that long.
    let from = unsafe { slice::from_raw_parts(from, size) };
    let has_worked = catch_unwind(AssertUnwindSafe(|| sink(offset, from)));
    if has_worked.unwrap_or(false) { 0 } else { -1 }
}

/// Reads a text that C has written.
fn text(raw: &[c_char]) -> String {
    // A letter of C has a sign on some processors, and none on others.
    let bytes: Vec<u8> = raw.iter().flat_map(|letter| letter.to_ne_bytes()).collect();
    let text = CStr::from_bytes_until_nul(&bytes).unwrap_or_default();
    text.to_string_lossy().into_owned()
}

const fn number(kind: Kind) -> i32 {
    match kind {
        Kind::Other => 0,
        Kind::Pictures => 1,
        Kind::Sound => 2,
        Kind::Words => 3,
    }
}

fn time(raw: i64) -> Option<i64> {
    (raw != UNKNOWN).then_some(raw)
}

fn side(raw: i32) -> u32 {
    u32::try_from(raw).unwrap_or(0)
}

impl Reel {
    /// Finds out what is in a file.
    pub(crate) fn open(source: Box<dyn Bytes>, wish: Wish) -> Result<Self, Pause> {
        let size = source.size();
        let source = NonNull::from(Box::leak(Box::new(source)));
        let raw_source = RawSource {
            owner: source.as_ptr().cast(),
            read,
            size,
        };
        let raw_wish = RawWish {
            threads: wish.threads.clamp(1, 64) as i32,
            adapter: wish.adapter.map_or(-1, |place| place.min(1000) as i32),
            has_help: wish.has_help.into(),
            piece: wish.piece.min(1 << 24) as i32,
        };
        let mut film = ptr::null_mut();
        // SAFETY: Both outlive the call, and what the source leads to lives as long as the film.
        let opened =
            check(unsafe { film_open(&raw const raw_source, &raw const raw_wish, &raw mut film) });
        match (opened, NonNull::new(film)) {
            (Ok(_), Some(film)) => Ok(Self { film, source }),
            (opened, _) => {
                // SAFETY: It was leaked above, and there is no film that could use it.
                drop(unsafe { Box::from_raw(source.as_ptr()) });
                Err(opened.err().unwrap_or(Pause::Broken(Trouble::TooLarge)))
            }
        }
    }

    /// What is in it.
    pub(crate) fn contents(&mut self) -> Contents {
        let mut info = RawInfo {
            duration: UNKNOWN,
            bits: 0,
            tracks: 0,
            container: [0; 32],
        };
        // SAFETY: There is room for the answer.
        unsafe { film_info(self.film.as_ptr(), &raw mut info) };
        let tracks = (0..info.tracks).filter_map(|track| self.track(track));
        Contents {
            container: text(&info.container),
            duration: time(info.duration),
            bits: u64::try_from(info.bits).unwrap_or(0),
            tracks: tracks.collect(),
        }
    }

    fn track(&mut self, number: i32) -> Option<Track> {
        // SAFETY: Numbers, letters and a pointer may all be zero.
        let mut raw: RawTrack = unsafe { std::mem::zeroed() };
        // SAFETY: There is room for the answer.
        check(unsafe { film_track(self.film.as_ptr(), number, &raw mut raw) }).ok()?;
        let kind = match raw.kind {
            1 => Kind::Pictures,
            2 => Kind::Sound,
            3 => Kind::Words,
            _ => Kind::Other,
        };
        let rate = if raw.rate > 0 && raw.per > 0 {
            f64::from(raw.rate) / f64::from(raw.per)
        } else {
            0.0
        };
        Some(Track {
            number: number as u32,
            kind,
            codec: text(&raw.codec),
            language: text(&raw.language),
            title: text(&raw.title),
            is_default: raw.is_default != 0,
            look: (kind == Kind::Pictures).then(|| Look {
                width: side(raw.width),
                height: side(raw.height),
                pixel: (side(raw.across).max(1), side(raw.down).max(1)),
                turn: (raw.turn / 90) as u8 % 4,
                rate: rate as f32,
                depth: side(raw.depth) as u8,
                is_bright: raw.is_bright != 0,
            }),
            ring: (kind == Kind::Sound).then(|| Ring {
                channels: side(raw.channels),
                samples: side(raw.samples),
            }),
        })
    }

    /// Decides which track of a kind is read and decoded from now on. Without a decoder for it, it
    /// can still be read.
    pub(crate) fn choose(&mut self, kind: Kind, track: Option<u32>) -> Result<(), Pause> {
        let track = track.map_or(-1, |track| track as i32);
        // SAFETY: A plain call.
        check(unsafe { film_choose(self.film.as_ptr(), number(kind), track) }).map(drop)
    }

    /// The way in which a graphics card helps, if one does.
    pub(crate) fn helper(&self) -> Option<String> {
        // SAFETY: It is a text that belongs to the film.
        let name = unsafe { CStr::from_ptr(film_helper(self.film.as_ptr())) };
        (!name.is_empty()).then(|| name.to_string_lossy().into_owned())
    }

    /// Whether a graphics card does not know this kind of pictures after all. That only turns out
    /// after the film has gone somewhere. Then, the track has to be chosen once more.
    pub(crate) fn is_refused(&self) -> bool {
        // SAFETY: A plain call.
        unsafe { film_is_refused(self.film.as_ptr()) != 0 }
    }

    /// Goes to the last place at or before this time where pictures can begin. If this `is_key`, it
    /// is the last one of those that the film [names](Self::keys), even if it is seen a little later
    /// than it says.
    pub(crate) fn go(&mut self, time: i64, is_key: bool) -> Result<(), Pause> {
        // SAFETY: A plain call.
        check(unsafe { film_go(self.film.as_ptr(), time, is_key.into()) }).map(drop)
    }

    /// The next packet of a track that was chosen.
    pub(crate) fn read(&mut self) -> Result<Packet, Pause> {
        let mut raw = ptr::null_mut();
        let mut info = RawPacketInfo {
            track: 0,
            is_key: 0,
            time: UNKNOWN,
            duration: 0,
            data: ptr::null(),
            size: 0,
        };
        // SAFETY: There is room for both answers.
        check(unsafe { film_read(self.film.as_ptr(), &raw mut raw, &raw mut info) })?;
        Ok(Packet {
            raw: NonNull::new(raw).ok_or(Pause::Again)?,
            track: side(info.track),
            is_key: info.is_key != 0,
            time: time(info.time),
            duration: info.duration,
            data: info.data,
            size: usize::try_from(info.size).unwrap_or(0),
        })
    }

    /// Hands a packet to its decoder, or says that there are no more.
    pub(crate) fn feed(&mut self, kind: Kind, packet: Option<&Packet>) -> Result<(), Pause> {
        let packet = packet.map_or(ptr::null(), |packet| packet.raw.as_ptr().cast_const());
        // SAFETY: The decoder keeps what it needs of the packet.
        check(unsafe { film_feed(self.film.as_ptr(), number(kind), packet) }).map(drop)
    }

    /// Only decodes pictures that build on nothing from now on, as fast as possible.
    pub(crate) fn hurry(&mut self, is_hurried: bool) {
        // SAFETY: A plain call.
        unsafe { film_hurry(self.film.as_ptr(), is_hurried.into()) }
    }

    /// Says in which size pictures are going to be [painted](Self::paint) at most.
    pub(crate) fn room(&mut self, (width, height): (u32, u32)) {
        let side = |side: u32| side.min(1 << 20) as i32;
        // SAFETY: A plain call.
        unsafe { film_room(self.film.as_ptr(), side(width), side(height)) }
    }

    /// The next picture, which stays until the next call.
    pub(crate) fn picture(&mut self) -> Result<Decoded, Pause> {
        let mut raw = RawPicture {
            time: UNKNOWN,
            duration: 0,
            width: 0,
            height: 0,
        };
        // SAFETY: There is room for the answer.
        check(unsafe { film_picture(self.film.as_ptr(), &raw mut raw) })?;
        Ok(Decoded {
            time: time(raw.time),
            duration: raw.duration,
            width: side(raw.width),
            height: side(raw.height),
        })
    }

    /// Paints it in this size, whose sides are even.
    pub(crate) fn paint(&mut self, canvas: &mut crate::Canvas) -> Result<(), Pause> {
        let (width, height) = (canvas.width as i32, canvas.height as i32);
        let (light, colour) = canvas.split_mut();
        // SAFETY: Both are as large as a picture of this size needs, and every row follows the last
        // one.
        check(unsafe {
            film_paint(
                self.film.as_ptr(),
                light.as_mut_ptr(),
                width,
                colour.as_mut_ptr(),
                width,
                width,
                height,
            )
        })
        .map(drop)
    }

    /// The next piece of sound, as pairs of samples for both ears, and when it is heard.
    pub(crate) fn sound(&mut self) -> Result<(&[[f32; 2]], Option<i64>), Pause> {
        let (mut samples, mut count, mut heard) = (ptr::null(), 0, UNKNOWN);
        let film = self.film.as_ptr();
        // SAFETY: There is room for all answers.
        check(unsafe { film_sound(film, &raw mut samples, &raw mut count, &raw mut heard) })?;
        let count = usize::try_from(count).unwrap_or(0);
        if samples.is_null() || count == 0 {
            return Ok((&[], time(heard)));
        }
        // SAFETY: There are so many pairs. They stay until the next call, which needs the same
        // borrow.
        let samples = unsafe { slice::from_raw_parts(samples.cast::<[f32; 2]>(), count) };
        Ok((samples, time(heard)))
    }

    /// The places where the film can begin, as far as they are known. They can be a few pictures too
    /// early.
    pub(crate) fn keys(&mut self) -> Vec<Key> {
        let film = self.film.as_ptr();
        // SAFETY: Without any room, nothing is written.
        let count = unsafe { film_keys(film, ptr::null_mut(), 0) };
        let count = usize::try_from(count).unwrap_or(0).min(MOST_KEYS);
        let mut raw = vec![RawKey { time: 0, offset: 0 }; count];
        // SAFETY: There is so much room.
        let found = unsafe { film_keys(film, raw.as_mut_ptr(), count as i32) };
        raw.truncate(usize::try_from(found).unwrap_or(0));
        let keys = raw.into_iter().map(|key| Key {
            time: key.time,
            offset: key.offset,
        });
        keys.collect()
    }

    /// Copies everything between two times into a file of its own.
    pub(crate) fn cut(
        &mut self,
        (from, to): (i64, i64),
        is_mkv: bool,
        sink: &mut Sink<'_>,
    ) -> Result<(), Pause> {
        let mut sink = sink;
        let target = RawTarget {
            owner: (&raw mut sink).cast(),
            write,
        };
        // SAFETY: The target and everything that it leads to outlive the call.
        check(unsafe {
            film_cut(
                self.film.as_ptr(),
                &raw const target,
                from,
                to,
                is_mkv.into(),
            )
        })
        .map(drop)
    }

    /// Takes a picture that somebody else has decoded, and paints it in the size of the canvas.
    pub(crate) fn paint_foreign(
        &mut self,
        foreign: &Foreign<'_>,
        canvas: &mut crate::Canvas,
    ) -> Result<(), Pause> {
        let raw = RawForeign {
            plane: foreign.planes.map(|(plane, _)| plane.as_ptr()),
            stride: foreign.planes.map(|(_, stride)| stride as i32),
            width: foreign.width as i32,
            height: foreign.height as i32,
            depth: foreign.depth.into(),
            layout: foreign.layout.into(),
            primaries: foreign.primaries.into(),
            transfer: foreign.transfer.into(),
            matrix: foreign.matrix.into(),
            is_full: foreign.is_full.into(),
        };
        if !foreign.is_complete() {
            return Err(Pause::Broken(Trouble::Damaged));
        }
        // SAFETY: All planes are as large as that needs, and they stay until it is painted.
        check(unsafe { film_adopt(self.film.as_ptr(), &raw const raw) })?;
        self.paint(canvas)
    }
}

/// A picture that somebody else has decoded.
pub(crate) struct Foreign<'a> {
    /// Brightness, blue and red, each with the bytes from one row to the next.
    pub(crate) planes: [(&'a [u8], usize); 3],
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Bits of every value, which takes two bytes if there are more than 8.
    pub(crate) depth: u8,
    /// How many pixels share a colour, see `film.h`.
    pub(crate) layout: u8,
    pub(crate) primaries: u8,
    pub(crate) transfer: u8,
    pub(crate) matrix: u8,
    pub(crate) is_full: bool,
}

impl Foreign<'_> {
    /// Whether all rows are there.
    fn is_complete(&self) -> bool {
        let (width, height) = (self.width as usize, self.height as usize);
        let bytes = if self.depth > 8 { 2 } else { 1 };
        let (across, down) = match self.layout {
            1 => (width.div_ceil(2), height.div_ceil(2)),
            2 => (width.div_ceil(2), height),
            _ => (width, height),
        };
        let fits = |(plane, stride): (&[u8], usize), width: usize, height: usize| {
            stride >= width * bytes && plane.len() >= stride * (height - 1) + width * bytes
        };
        let [light, blue, red] = self.planes;
        let has_colours = self.layout > 0;
        width > 0
            && height > 0
            && fits(light, width, height)
            && (!has_colours || fits(blue, across, down) && fits(red, across, down))
    }
}

impl Drop for Reel {
    fn drop(&mut self) {
        // SAFETY: Nobody uses it after that, and the source is still there. It was leaked when the
        // film was opened, and nobody else has it.
        unsafe {
            film_close(self.film.as_ptr());
            drop(Box::from_raw(self.source.as_ptr()));
        }
    }
}
