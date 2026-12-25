//! Receives the pictures that a desktop passes on through `PipeWire`.
//!
//! Its library is only looked for when it is needed. LANlah starts without it as
//! well, and nobody needs its headers to build LANlah.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use super::pods::{self, Pod, Value, Wish};
use crate::capture::Capture;
use crate::codec::{Image, VideoError};
use crate::picture::{Pixels, Size};

/// Everything here comes from the headers of `PipeWire`, which keep it like this for
/// all programs that were ever built.
mod abi {
    use super::{c_char, c_int, c_void};

    pub(super) const AUTOCONNECT: u32 = 1;
    pub(super) const MAP_BUFFERS: u32 = 4;
    pub(super) const DONT_RECONNECT: u32 = 128;
    pub(super) const INPUT: c_int = 0;
    pub(super) const FAILED: c_int = -1;
    pub(super) const UNCONNECTED: c_int = 0;

    // Kinds of descriptions.
    pub(super) const ENUM_FORMAT: u32 = 3;
    pub(super) const FORMAT: u32 = 4;
    pub(super) const BUFFERS: u32 = 5;
    pub(super) const META: u32 = 6;

    // Properties of a format.
    pub(super) const MEDIA_TYPE: u32 = 1;
    pub(super) const MEDIA_SUBTYPE: u32 = 2;
    pub(super) const COLOURS: u32 = 0x2_0001;
    pub(super) const SIZE: u32 = 0x2_0003;
    pub(super) const RATE: u32 = 0x2_0004;
    pub(super) const VIDEO: u32 = 2;
    pub(super) const RAW: u32 = 1;
    pub(super) const RGBX: u32 = 7;
    pub(super) const BGRX: u32 = 8;
    pub(super) const RGBA: u32 = 11;
    pub(super) const BGRA: u32 = 12;

    // Properties of memory. It may be ours or belong to a file, but it may not be on
    // a graphics adapter.
    pub(super) const COUNT: u32 = 1;
    pub(super) const KINDS: u32 = 6;
    pub(super) const IN_MEMORY: i32 = 1 << 1 | 1 << 2;

    // The part of a picture that is shown.
    pub(super) const META_KIND: u32 = 1;
    pub(super) const META_SIZE: u32 = 2;
    pub(super) const CROP: u32 = 2;

    pub(super) const CORRUPTED: i32 = 1;

    #[repr(C)]
    pub(super) struct Chunk {
        pub(super) offset: u32,
        pub(super) size: u32,
        pub(super) stride: i32,
        pub(super) flags: i32,
    }

    #[repr(C)]
    pub(super) struct Data {
        pub(super) kind: u32,
        pub(super) flags: u32,
        pub(super) file: i64,
        pub(super) offset: u32,
        pub(super) length: u32,
        pub(super) memory: *const u8,
        pub(super) chunk: *const Chunk,
    }

    #[repr(C)]
    pub(super) struct Meta {
        pub(super) kind: u32,
        pub(super) size: u32,
        pub(super) data: *const c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Region {
        pub(super) x: i32,
        pub(super) y: i32,
        pub(super) width: u32,
        pub(super) height: u32,
    }

    #[repr(C)]
    pub(super) struct Contents {
        pub(super) metas: u32,
        pub(super) datas: u32,
        pub(super) meta: *const Meta,
        pub(super) data: *const Data,
    }

    #[repr(C)]
    pub(super) struct Buffer {
        pub(super) contents: *const Contents,
    }

    /// Room for something that only the library knows.
    #[repr(C, align(8))]
    #[derive(Default)]
    pub(super) struct Hook([u64; 8]);

    type Unused = Option<unsafe extern "C" fn()>;

    #[repr(C)]
    pub(super) struct Events {
        pub(super) version: u32,
        pub(super) destroy: Unused,
        pub(super) state: Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
        pub(super) control: Unused,
        pub(super) io: Unused,
        pub(super) description: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
        pub(super) add_buffer: Unused,
        pub(super) remove_buffer: Unused,
        pub(super) process: Option<unsafe extern "C" fn(*mut c_void)>,
        pub(super) drained: Unused,
        pub(super) command: Unused,
        pub(super) trigger_done: Unused,
    }
}

type Raw = *mut c_void;

/// Declares functions by the names they have in the library, and looks them up.
macro_rules! functions {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        struct Library {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Library {
            fn find() -> Option<Self> {
                // SAFETY: The library stays loaded for good, and the functions are
                // declared like in its headers.
                unsafe {
                    let name = c"libpipewire-0.3.so.0".as_ptr();
                    let library = libc::dlopen(name, libc::RTLD_NOW | libc::RTLD_LOCAL);
                    if library.is_null() {
                        return None;
                    }
                    Some(Self {
                        $($name: {
                            let name = concat!(stringify!($name), "\0");
                            let address = libc::dlsym(library, name.as_ptr().cast());
                            if address.is_null() {
                                return None;
                            }
                            std::mem::transmute::<
                                Raw,
                                unsafe extern "C" fn($($argument),*) $(-> $result)?,
                            >(address)
                        },)*
                    })
                }
            }
        }
    };
}

functions! {
    pw_init(*mut c_int, *mut *mut *mut c_char);
    pw_thread_loop_new(*const c_char, *const c_void) -> Raw;
    pw_thread_loop_destroy(Raw);
    pw_thread_loop_start(Raw) -> c_int;
    pw_thread_loop_stop(Raw);
    pw_thread_loop_lock(Raw);
    pw_thread_loop_unlock(Raw);
    pw_thread_loop_get_loop(Raw) -> Raw;
    pw_context_new(Raw, Raw, usize) -> Raw;
    pw_context_destroy(Raw);
    pw_context_connect_fd(Raw, c_int, Raw, usize) -> Raw;
    pw_core_disconnect(Raw) -> c_int;
    pw_properties_new_string(*const c_char) -> Raw;
    pw_stream_new(Raw, *const c_char, Raw) -> Raw;
    pw_stream_destroy(Raw);
    pw_stream_add_listener(Raw, *mut abi::Hook, *const abi::Events, Raw);
    pw_stream_connect(Raw, c_int, u32, u32, *const *const c_void, u32) -> c_int;
    pw_stream_update_params(Raw, *const *const c_void, u32) -> c_int;
    pw_stream_dequeue_buffer(Raw) -> *mut abi::Buffer;
    pw_stream_queue_buffer(Raw, *mut abi::Buffer) -> c_int;
}

fn library() -> Result<&'static Library, VideoError> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    let load = || {
        let library = Library::find()?;
        // SAFETY: There is nothing that the library could change.
        unsafe { (library.pw_init)(ptr::null_mut(), ptr::null_mut()) };
        Some(library)
    };
    let missing = || VideoError::Unsupported("there is no PipeWire".to_owned());
    LIBRARY.get_or_init(load).as_ref().ok_or_else(missing)
}

/// How pictures come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Format {
    size: Size,
    /// Whether red comes first in memory instead of blue.
    is_red_first: bool,
}

#[derive(Default)]
struct Frame {
    size: Size,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct State {
    format: Option<Format>,
    frame: Frame,
    is_new: bool,
    error: Option<VideoError>,
}

/// What the thread of the library and ours have in common.
struct Shared {
    library: &'static Library,
    /// The stream, once there is one. Only used by the thread of the library.
    stream: Mutex<Free<Raw>>,
    state: Mutex<State>,
    bell: Condvar,
}

/// Lets something be used by the thread of the library.
struct Free<T>(T);

// SAFETY: The library works on it in its own thread, or while its loop is locked.
unsafe impl<T> Send for Free<T> {}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stream(&self) -> Raw {
        self.stream.lock().unwrap_or_else(PoisonError::into_inner).0
    }

    fn fail(&self, error: VideoError) {
        self.state().error.get_or_insert(error);
        self.bell.notify_all();
    }

    /// Learns how pictures will come, and says how they have to lie in memory.
    fn agree(&self, properties: &[(u32, Value)]) {
        let mut format = Format::default();
        for property in properties {
            match *property {
                (abi::SIZE, Value::Rectangle(size)) => format.size = size,
                (abi::COLOURS, Value::Id(id)) => {
                    format.is_red_first = matches!(id, abi::RGBX | abi::RGBA);
                }
                _ => {}
            }
        }
        tracing::debug!(?format, "pictures of the desktop");
        self.state().format = Some(format);
        let int = |number| Wish::Only(Value::Int(number));
        let count = [4, 2, 8].map(Value::Int);
        let region = size_of::<abi::Region>() as i32;
        let wishes = [
            Pod::object(
                pods::BUFFERS,
                abi::BUFFERS,
                &[
                    (abi::COUNT, Wish::Between(count)),
                    (abi::KINDS, Wish::Bits(abi::IN_MEMORY)),
                ],
            ),
            Pod::object(
                pods::META,
                abi::META,
                &[
                    (abi::META_KIND, Wish::Only(Value::Id(abi::CROP))),
                    (abi::META_SIZE, int(region)),
                ],
            ),
        ];
        let wishes = wishes.each_ref().map(Pod::as_ptr);
        // SAFETY: This is the thread of the library, and the wishes outlive the call.
        unsafe { (self.library.pw_stream_update_params)(self.stream(), wishes.as_ptr(), 2) };
    }

    /// Takes the newest picture.
    fn take(&self) {
        let stream = self.stream();
        let (dequeue, queue) = (
            self.library.pw_stream_dequeue_buffer,
            self.library.pw_stream_queue_buffer,
        );
        // SAFETY: This is the thread of the library. Every buffer is given back
        // exactly once, and is not looked at any more afterwards.
        unsafe {
            let mut newest = dequeue(stream);
            if newest.is_null() {
                return;
            }
            loop {
                let next = dequeue(stream);
                if next.is_null() {
                    break;
                }
                queue(stream, newest);
                newest = next;
            }
            if let Some(contents) = (*newest).contents.as_ref() {
                self.copy(contents);
            }
            queue(stream, newest);
        }
    }

    /// # Safety
    ///
    /// The contents have to be those of a buffer that the library has lent.
    unsafe fn copy(&self, contents: &abi::Contents) {
        let mut state = self.state();
        let Some(format) = state.format.filter(|_| contents.datas > 0) else {
            return;
        };
        // SAFETY: The library fills all of these fields. The memory is as long as it
        // says, and nobody writes to it before the buffer is given back.
        let (data, chunk, metas) = unsafe {
            let data = &*contents.data;
            let Some(chunk) = data.chunk.as_ref() else {
                return;
            };
            if data.memory.is_null() {
                return;
            }
            let metas = if contents.meta.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(contents.meta, contents.metas as usize)
            };
            let memory = std::slice::from_raw_parts(data.memory, data.length as usize);
            (memory, chunk, metas)
        };
        if chunk.size == 0 || chunk.flags & abi::CORRUPTED != 0 {
            return;
        }
        let crop = metas
            .iter()
            .find(|meta| meta.kind == abi::CROP && !meta.data.is_null())
            // SAFETY: This is what belongs to this kind.
            .map(|meta| unsafe { meta.data.cast::<abi::Region>().read_unaligned() });
        let (corner, size) = part(format.size, crop);
        let row = size.width as usize * 4;
        let stride = chunk.stride.unsigned_abs() as usize;
        let start = chunk.offset as usize + corner.1 * stride + corner.0 * 4;
        let last = start + (size.height as usize).saturating_sub(1) * stride + row;
        if stride < row || last > data.len() || size.pixels() == 0 {
            tracing::debug!(?size, stride, length = data.len(), "a strange picture");
            return;
        }
        let frame = &mut state.frame;
        frame.size = size;
        frame.pixels.resize(row * size.height as usize, 0);
        let targets = frame.pixels.chunks_exact_mut(row);
        for (target, number) in targets.zip(0..) {
            let source = &data[start + number * stride..][..row];
            if format.is_red_first {
                let pixels = source.as_chunks::<4>().0.iter();
                for (target, source) in target.as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
                    *target = [source[2], source[1], source[0], source[3]];
                }
            } else {
                target.copy_from_slice(source);
            }
        }
        state.is_new = true;
        drop(state);
        self.bell.notify_all();
    }
}

/// The part of a picture that is shown: its corner and its size.
fn part(size: Size, crop: Option<abi::Region>) -> ((usize, usize), Size) {
    let whole = ((0, 0), size);
    let Some(crop) = crop.filter(|crop| crop.width > 0 && crop.height > 0) else {
        return whole;
    };
    let (x, y) = (crop.x.max(0).unsigned_abs(), crop.y.max(0).unsigned_abs());
    if x >= size.width || y >= size.height {
        return whole;
    }
    let room = Size::new(size.width - x, size.height - y);
    let shown = Size::new(crop.width, crop.height).overlap(room);
    ((x as usize, y as usize), shown)
}

/// Runs something about a stream. A failure must not find its way into the library.
///
/// # Safety
///
/// `data` has to be the one that the listener was added with.
unsafe fn about(data: Raw, run: impl FnOnce(&Shared)) {
    // SAFETY: The stream is destroyed before this.
    let shared = unsafe { &*data.cast_const().cast::<Shared>() };
    let run = std::panic::AssertUnwindSafe(|| run(shared));
    if std::panic::catch_unwind(run).is_err() {
        shared.fail(VideoError::Broken("a picture was refused".to_owned()));
    }
}

unsafe extern "C" fn state(data: Raw, before: c_int, now: c_int, error: *const c_char) {
    // SAFETY: The library calls this with what it was given, and with a text that
    // ends with a zero, or none.
    unsafe {
        about(data, |shared| match now {
            abi::FAILED => {
                let reason = if error.is_null() {
                    "PipeWire has failed".to_owned()
                } else {
                    CStr::from_ptr(error).to_string_lossy().into_owned()
                };
                shared.fail(VideoError::Broken(reason));
            }
            abi::UNCONNECTED if before != abi::UNCONNECTED => shared.fail(VideoError::Gone),
            _ => {}
        });
    }
}

unsafe extern "C" fn description(data: Raw, id: u32, pod: *const c_void) {
    if id != abi::FORMAT || pod.is_null() {
        return;
    }
    // SAFETY: The library calls this with what it was given. Every pod begins with
    // its length, which does not count the first eight bytes.
    unsafe {
        let length = pod.cast::<u32>().read() as usize + 8;
        let pod = std::slice::from_raw_parts(pod.cast::<u8>(), length);
        about(data, |shared| shared.agree(&pods::properties(pod)));
    }
}

unsafe extern "C" fn process(data: Raw) {
    // SAFETY: The library calls this with what it was given.
    unsafe { about(data, Shared::take) };
}

static EVENTS: abi::Events = abi::Events {
    version: 2,
    destroy: None,
    state: Some(state),
    control: None,
    io: None,
    description: Some(description),
    add_buffer: None,
    remove_buffer: None,
    process: Some(process),
    drained: None,
    command: None,
    trigger_done: None,
};

/// Everything that the library has made for a stream.
struct Stream {
    library: &'static Library,
    shared: Arc<Shared>,
    lane: Raw,
    context: Raw,
    core: Raw,
    source: Raw,
    /// The library keeps the address of this.
    hook: Box<abi::Hook>,
}

impl Stream {
    fn open(remote: OwnedFd, node: u32, rate: u32) -> Result<Self, VideoError> {
        let library = library()?;
        let shared = Arc::new(Shared {
            library,
            stream: Mutex::new(Free(ptr::null_mut())),
            state: Mutex::default(),
            bell: Condvar::new(),
        });
        let mut this = Self {
            library,
            shared,
            lane: ptr::null_mut(),
            context: ptr::null_mut(),
            core: ptr::null_mut(),
            source: ptr::null_mut(),
            hook: Box::default(),
        };
        let check = |made: Raw, name| {
            let failed = || VideoError::Broken(format!("PipeWire makes no {name}"));
            (!made.is_null()).then_some(made).ok_or_else(failed)
        };
        // SAFETY: Everything is made and used in the order that the library asks
        // for, and while its loop is locked. All texts end with a zero.
        unsafe {
            let make = library.pw_thread_loop_new;
            this.lane = check(make(c"lanlah-screen".as_ptr(), ptr::null()), "loop")?;
            let inner = (library.pw_thread_loop_get_loop)(this.lane);
            this.context = check(
                (library.pw_context_new)(inner, ptr::null_mut(), 0),
                "context",
            )?;
            if (library.pw_thread_loop_start)(this.lane) < 0 {
                return Err(VideoError::Broken("PipeWire does not start".to_owned()));
            }
            (library.pw_thread_loop_lock)(this.lane);
            let result = this.connect(remote, node, rate);
            (library.pw_thread_loop_unlock)(this.lane);
            result?;
        }
        Ok(this)
    }

    /// # Safety
    ///
    /// The loop has to be locked.
    unsafe fn connect(&mut self, remote: OwnedFd, node: u32, rate: u32) -> Result<(), VideoError> {
        let library = self.library;
        let refused = |what: &str| VideoError::Broken(format!("PipeWire refuses {what}"));
        // SAFETY: As in `open`. The remote end belongs to the library from now on,
        // and the listener is given what outlives the stream.
        unsafe {
            let connect = library.pw_context_connect_fd;
            self.core = connect(self.context, remote.into_raw_fd(), ptr::null_mut(), 0);
            if self.core.is_null() {
                return Err(refused("to connect"));
            }
            let about = c"media.type=Video media.category=Capture media.role=Screen";
            let about = (library.pw_properties_new_string)(about.as_ptr());
            self.source = (library.pw_stream_new)(self.core, c"LANlah".as_ptr(), about);
            if self.source.is_null() {
                return Err(refused("a stream"));
            }
            let own = self.shared.stream.lock();
            own.unwrap_or_else(PoisonError::into_inner).0 = self.source;
            let data = Arc::as_ptr(&self.shared).cast_mut().cast();
            let listen = library.pw_stream_add_listener;
            listen(self.source, &raw mut *self.hook, &raw const EVENTS, data);
            let wish = wish(rate);
            // When it is over, nothing else may take its place, such as a camera.
            let flags = abi::AUTOCONNECT | abi::MAP_BUFFERS | abi::DONT_RECONNECT;
            let wishes = [wish.as_ptr()];
            let connect = library.pw_stream_connect;
            if connect(self.source, abi::INPUT, node, flags, wishes.as_ptr(), 1) < 0 {
                return Err(refused("the pictures"));
            }
        }
        Ok(())
    }
}

/// The pictures that can be used.
fn wish(rate: u32) -> Pod {
    let only = |id| Wish::Only(Value::Id(id));
    let colours = [abi::BGRX, abi::BGRA, abi::RGBX, abi::RGBA].map(Value::Id);
    let sizes = [(1920, 1080), (1, 1), (16384, 16384)]
        .map(|(width, height)| Value::Rectangle(Size::new(width, height)));
    // Nothing is sent while nothing changes, so there is no steady rate.
    let rates = [(0, 1), (0, 1), (rate.max(1), 1)].map(|(a, b)| Value::Fraction(a, b));
    Pod::object(
        pods::FORMAT,
        abi::ENUM_FORMAT,
        &[
            (abi::MEDIA_TYPE, only(abi::VIDEO)),
            (abi::MEDIA_SUBTYPE, only(abi::RAW)),
            (abi::COLOURS, Wish::Among(colours.to_vec())),
            (abi::SIZE, Wish::Between(sizes)),
            (abi::RATE, Wish::Between(rates)),
        ],
    )
}

impl Drop for Stream {
    fn drop(&mut self) {
        let library = self.library;
        // SAFETY: The loop does not run any more, and everything that was made is
        // given back once, the newest first.
        unsafe {
            if !self.lane.is_null() {
                (library.pw_thread_loop_stop)(self.lane);
            }
            if !self.source.is_null() {
                (library.pw_stream_destroy)(self.source);
            }
            if !self.core.is_null() {
                (library.pw_core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (library.pw_context_destroy)(self.context);
            }
            if !self.lane.is_null() {
                (library.pw_thread_loop_destroy)(self.lane);
            }
        }
    }
}

/// Receives pictures of a desktop.
pub(super) struct Feed {
    stream: Stream,
    frame: Frame,
}

impl Feed {
    /// `remote` leads to the `PipeWire` of the desktop, and `node` is the number that
    /// the pictures have there.
    pub(super) fn open(remote: OwnedFd, node: u32, rate: u32) -> Result<Self, VideoError> {
        Ok(Self {
            stream: Stream::open(remote, node, rate)?,
            frame: Frame::default(),
        })
    }
}

impl Capture for Feed {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let shared = &self.stream.shared;
        let is_waiting = |state: &mut State| !state.is_new && state.error.is_none();
        let waited = shared
            .bell
            .wait_timeout_while(shared.state(), patience, is_waiting);
        let (mut state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        if let Some(error) = &state.error {
            return Err(error.clone());
        }
        if state.is_new {
            // The next picture is written over the last one.
            std::mem::swap(&mut state.frame, &mut self.frame);
        }
        Ok(std::mem::take(&mut state.is_new))
    }

    fn image(&self) -> Option<Image<'_>> {
        let Frame { size, pixels } = &self.frame;
        (!pixels.is_empty()).then(|| {
            Image::Memory(Pixels {
                size: *size,
                stride: size.width as usize * 4,
                data: pixels,
            })
        })
    }

    fn size(&self) -> Size {
        self.frame.size
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    use super::*;

    /// Another program that sends pictures.
    struct Sender(Child);

    impl Drop for Sender {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Takes a while. Has to run where there is a `PipeWire`, and `GStreamer` with its
    /// parts for that. The checks on GitHub have both.
    #[test]
    #[ignore = "needs PipeWire and GStreamer"]
    fn pictures_of_another_program_arrive() {
        let remote = || {
            let folder = std::env::var("XDG_RUNTIME_DIR").unwrap();
            let socket = UnixStream::connect(format!("{folder}/pipewire-0")).unwrap();
            OwnedFd::from(socket)
        };
        for (colours, (width, height)) in [("BGRx", (640, 360)), ("RGBA", (322, 200))] {
            let line = format!(
                "videotestsrc is-live=true pattern=solid-color foreground-color=0xffc81e0a \
                 ! video/x-raw,format={colours},width={width},height={height},framerate=30/1 \
                 ! pipewiresink mode=provide client-name=lanlah-test \
                 stream-properties=\"props,media.class=Video/Source,node.name=lanlah-test\""
            );
            let sender = Command::new("sh")
                .args(["-c", &format!("exec gst-launch-1.0 -q {line}")])
                .stdout(Stdio::null())
                .spawn()
                .map(Sender)
                .unwrap();
            let start = Instant::now();
            let node = loop {
                let found = Command::new("sh")
                    .args(["-c", "pw-cli ls Node | grep -B 9 lanlah-test"])
                    .output()
                    .unwrap();
                let found = String::from_utf8_lossy(&found.stdout).into_owned();
                let number = found
                    .lines()
                    .rev()
                    .find_map(|line| line.trim().strip_prefix("id ")?.split(',').next())
                    .and_then(|number| number.parse().ok());
                if let Some(number) = number {
                    break number;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "{found}");
                std::thread::sleep(Duration::from_millis(100));
            };
            // Whoever watches can come and go.
            for _ in 0..2 {
                let start = Instant::now();
                let mut feed = Feed::open(remote(), node, 60).unwrap();
                let mut count = 0;
                while count < 20 {
                    count += u32::from(feed.next(Duration::from_millis(100)).unwrap());
                    assert!(start.elapsed() < Duration::from_secs(10), "{count}");
                }
                println!("{colours}: {count} pictures after {:?}", start.elapsed());
                assert_eq!(feed.size(), Size::new(width, height));
                let Some(Image::Memory(pixels)) = feed.image() else {
                    panic!("there is no picture");
                };
                for row in 0..height as usize {
                    let (row, _) = pixels.row(row).as_chunks::<4>();
                    assert!(row.iter().all(|pixel| pixel[..3] == [10, 30, 200]));
                }
            }
            // It notices when nothing comes any more.
            let mut feed = Feed::open(remote(), node, 60).unwrap();
            while !feed.next(Duration::from_millis(100)).unwrap() {}
            drop(sender);
            let start = Instant::now();
            while feed.next(Duration::from_millis(100)).is_ok() {
                assert!(start.elapsed() < Duration::from_secs(5), "it goes on");
            }
        }
        // There is nobody with this number.
        let mut nobody = Feed::open(remote(), 999_999, 60).unwrap();
        println!("nobody: {:?}", nobody.next(Duration::from_millis(500)));
    }

    #[test]
    fn only_the_part_that_is_shown_counts() {
        let size = Size::new(800, 600);
        let region = |x, y, width, height| {
            Some(abi::Region {
                x,
                y,
                width,
                height,
            })
        };
        assert_eq!(part(size, None), ((0, 0), size));
        assert_eq!(part(size, region(0, 0, 0, 0)), ((0, 0), size));
        let small = Size::new(300, 200);
        assert_eq!(part(size, region(10, 20, 300, 200)), ((10, 20), small));
        // Nothing sticks out.
        let rest = Size::new(100, 600);
        assert_eq!(part(size, region(700, -5, 300, 900)), ((700, 0), rest));
        assert_eq!(part(size, region(900, 0, 10, 10)), ((0, 0), size));
    }
}
