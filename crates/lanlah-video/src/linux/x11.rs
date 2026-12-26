//! Takes pictures of screens and windows of the X Window System.
//!
//! The server writes them into memory that belongs to both sides, and says when
//! something was drawn, so nothing is done while nothing changes.

use std::os::fd::AsRawFd;
use std::process;
use std::rc::Rc;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::errors::{ConnectError, ConnectionError, ReplyError, ReplyOrIdError};
use x11rb::protocol::composite::{self, ConnectionExt as _, Redirect};
use x11rb::protocol::damage::{self, DamageWrapper, ReportLevel};
use x11rb::protocol::randr::{self, ConnectionExt as _, NotifyMask};
use x11rb::protocol::shm::{self, SegWrapper};
use x11rb::protocol::xfixes::{self, ConnectionExt as _, GetCursorImageReply};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, ImageFormat, ImageOrder,
    PixmapWrapper, Window,
};
use x11rb::protocol::{ErrorKind, Event};
use x11rb::rust_connection::RustConnection;

use super::memory::Memory;
use super::{Pointer, wait};
use crate::capture::{Capture, Target};
use crate::catalogue::Offer;
use crate::codec::{Image, VideoError};
use crate::fidelity::Fidelity;
use crate::picture::{Pixels, Size};

/// How often the mouse pointer is looked for.
const LOOK: Duration = Duration::from_millis(8);
/// Bits for every pixel. Everything else has gone out of use.
const DEPTH: u8 = 32;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        UTF8_STRING,
    }
}

impl From<ConnectError> for VideoError {
    fn from(error: ConnectError) -> Self {
        Self::Unsupported(error.to_string())
    }
}

impl From<ConnectionError> for VideoError {
    fn from(error: ConnectionError) -> Self {
        Self::Broken(error.to_string())
    }
}

impl From<ReplyError> for VideoError {
    fn from(error: ReplyError) -> Self {
        match error {
            ReplyError::ConnectionError(error) => error.into(),
            // Whatever was asked about does not exist (any more).
            ReplyError::X11Error(error)
                if matches!(
                    error.error_kind,
                    ErrorKind::Window | ErrorKind::Drawable | ErrorKind::Pixmap
                ) =>
            {
                Self::Gone
            }
            error @ ReplyError::X11Error(_) => Self::Broken(error.to_string()),
        }
    }
}

impl From<ReplyOrIdError> for VideoError {
    fn from(error: ReplyOrIdError) -> Self {
        match error {
            ReplyOrIdError::ConnectionError(error) => error.into(),
            ReplyOrIdError::X11Error(error) => ReplyError::X11Error(error).into(),
            error @ ReplyOrIdError::IdsExhausted => Self::Broken(error.to_string()),
        }
    }
}

/// A place on a screen or in a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Area {
    x: i16,
    y: i16,
    size: Size,
}

/// A connection to the server.
struct Desk {
    server: Rc<RustConnection>,
    root: Window,
    atoms: Atoms,
}

impl Desk {
    fn open() -> Result<Self, VideoError> {
        let (server, screen) = RustConnection::connect(None)?;
        let setup = server.setup();
        let screen = &setup.roots[screen];
        let format = setup.pixmap_formats.iter();
        let bits = format
            .filter(|format| format.depth == screen.root_depth)
            .map(|format| format.bits_per_pixel);
        let is_known = setup.image_byte_order == ImageOrder::LSB_FIRST
            && bits.eq([DEPTH])
            && matches!(screen.root_depth, 24 | 32);
        if !is_known {
            let reason = format!("a screen with {} bits", screen.root_depth);
            return Err(VideoError::Unsupported(reason));
        }
        for name in [
            composite::X11_EXTENSION_NAME,
            damage::X11_EXTENSION_NAME,
            randr::X11_EXTENSION_NAME,
            shm::X11_EXTENSION_NAME,
            xfixes::X11_EXTENSION_NAME,
        ] {
            if server.extension_information(name)?.is_none() {
                return Err(VideoError::Unsupported(format!("no {name}")));
            }
        }
        // Without these greetings, the server refuses everything else.
        server.composite_query_version(0, 4)?.reply()?;
        damage::query_version(&server, 1, 1)?.reply()?;
        server.randr_query_version(1, 5)?.reply()?;
        server.xfixes_query_version(5, 0)?.reply()?;
        shm::query_version(&server)?.reply()?;
        let (root, atoms) = (screen.root, Atoms::new(&server)?.reply()?);
        Ok(Self {
            root,
            atoms,
            server: Rc::new(server),
        })
    }

    /// Everything a property consists of.
    fn numbers(&self, window: Window, name: u32) -> Result<Vec<u32>, VideoError> {
        let server = &self.server;
        let reply = server.get_property(false, window, name, AtomEnum::ANY, 0, 4096)?;
        let reply = reply.reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    fn title(&self, window: Window) -> Result<String, VideoError> {
        for (name, kind) in [
            (self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING),
            (AtomEnum::WM_NAME.into(), AtomEnum::ANY.into()),
        ] {
            let request = self
                .server
                .get_property(false, window, name, kind, 0, 1024)?;
            let text = request.reply()?.value;
            let text = String::from_utf8_lossy(&text).trim().to_owned();
            if !text.is_empty() {
                return Ok(text);
            }
        }
        Ok(String::new())
    }

    /// The names of all screens, and where they are. The main one comes first.
    fn screens(&self) -> Result<Vec<(String, Area)>, VideoError> {
        let request = self.server.randr_get_monitors(self.root, true)?;
        let mut monitors = request.reply()?.monitors;
        monitors.sort_by_key(|monitor| (!monitor.primary, monitor.x, monitor.y));
        let describe = |monitor: randr::MonitorInfo| {
            let name = self.server.get_atom_name(monitor.name)?.reply()?.name;
            let area = Area {
                x: monitor.x,
                y: monitor.y,
                size: Size::new(monitor.width.into(), monitor.height.into()),
            };
            Ok((String::from_utf8_lossy(&name).into_owned(), area))
        };
        monitors.into_iter().map(describe).collect()
    }

    /// Returns nothing for whatever people would not call a window.
    fn describe(&self, window: Window) -> Result<Option<Offer>, VideoError> {
        let atoms = &self.atoms;
        let has = |name, unwanted: &[u32]| -> Result<bool, VideoError> {
            let found = self.numbers(window, name)?;
            Ok(found.iter().any(|number| unwanted.contains(number)))
        };
        let hidden = [atoms._NET_WM_STATE_HIDDEN, atoms._NET_WM_STATE_SKIP_TASKBAR];
        let furniture = [
            atoms._NET_WM_WINDOW_TYPE_DESKTOP,
            atoms._NET_WM_WINDOW_TYPE_DOCK,
        ];
        if self.process(window)? == Some(process::id())
            || has(atoms._NET_WM_STATE, &hidden)?
            || has(atoms._NET_WM_WINDOW_TYPE, &furniture)?
        {
            return Ok(None);
        }
        let name = self.title(window)?;
        let size = self.area(window)?.size;
        let is_window = !name.is_empty() && size.width > 1 && size.height > 1;
        Ok(is_window.then(|| Offer {
            target: Target::Window(window.into()),
            name,
            size,
            preview: None,
        }))
    }

    fn process(&self, window: Window) -> Result<Option<u32>, VideoError> {
        Ok(self
            .numbers(window, self.atoms._NET_WM_PID)?
            .first()
            .copied())
    }

    /// Where the inner part of a window is on the screen.
    fn area(&self, window: Window) -> Result<Area, VideoError> {
        let shape = self.server.get_geometry(window)?.reply()?;
        let place = self
            .server
            .translate_coordinates(window, self.root, 0, 0)?
            .reply()?;
        Ok(Area {
            x: place.dst_x,
            y: place.dst_y,
            size: Size::new(shape.width.into(), shape.height.into()),
        })
    }

    fn list(&self) -> Result<Vec<Offer>, VideoError> {
        let screens = self.screens()?.into_iter().zip(1..);
        let mut offers: Vec<_> = screens
            .map(|((name, area), number)| Offer {
                target: Target::Screen(name),
                name: number.to_string(),
                size: area.size,
                preview: None,
            })
            .collect();
        let mut windows = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING)?;
        if windows.is_empty() {
            windows = self.numbers(self.root, self.atoms._NET_CLIENT_LIST)?;
        }
        // The one in front comes last in the list. Windows can disappear at any
        // moment.
        let windows = windows.into_iter().rev();
        offers.extend(windows.filter_map(|window| self.describe(window).ok().flatten()));
        Ok(offers)
    }
}

/// All screens and then all windows, those in front first.
pub(crate) fn list() -> Vec<Offer> {
    let list = Desk::open().and_then(|desk| desk.list());
    list.unwrap_or_else(|error| {
        tracing::warn!(%error, "nothing can be shown");
        Vec::new()
    })
}

/// The process that a window belongs to.
pub(crate) fn process(window: u64) -> Option<u32> {
    let window = window.try_into().ok()?;
    Desk::open().ok()?.process(window).ok()?
}

/// What pictures are taken of.
enum View {
    Screen(String),
    Window {
        window: Window,
        /// What the window looks like, even where others cover it. There is none
        /// while the window is hidden.
        picture: Option<PixmapWrapper<Rc<RustConnection>>>,
    },
}

/// Memory that belongs to us and the server.
struct Shared {
    memory: Memory,
    segment: SegWrapper<Rc<RustConnection>>,
}

/// Takes pictures of a screen or a window.
pub(crate) struct Feed {
    desk: Desk,
    view: View,
    area: Area,
    shared: Option<Shared>,
    damage: DamageWrapper<Rc<RustConnection>>,
    /// Whether something was drawn since the last picture.
    is_new: bool,
    has_picture: bool,
    has_pointer: bool,
    pointer: Option<Pointer>,
}

impl Feed {
    pub(crate) fn open(target: &Target) -> Result<Self, VideoError> {
        let desk = Desk::open()?;
        let server = &desk.server;
        let (view, drawable) = match target {
            Target::Screen(name) => (View::Screen(name.clone()), desk.root),
            Target::Window(number) => {
                let window = Window::try_from(*number).map_err(|_strange| VideoError::Gone)?;
                let news = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
                server.change_window_attributes(window, &news)?.check()?;
                server
                    .composite_redirect_window(window, Redirect::AUTOMATIC)?
                    .check()?;
                let picture = None;
                (View::Window { window, picture }, window)
            }
            _ => return Err(VideoError::Gone),
        };
        server.randr_select_input(desk.root, NotifyMask::SCREEN_CHANGE)?;
        let damage = DamageWrapper::create(Rc::clone(server), drawable, ReportLevel::NON_EMPTY)?;
        let mut feed = Self {
            desk,
            view,
            area: Area::default(),
            shared: None,
            damage,
            is_new: true,
            has_picture: false,
            has_pointer: true,
            pointer: None,
        };
        feed.measure()?;
        Ok(feed)
    }

    /// Finds out where and how large it is now.
    fn measure(&mut self) -> Result<(), VideoError> {
        let area = match &mut self.view {
            View::Screen(name) => {
                let mut screens = self.desk.screens()?.into_iter();
                let screen = screens.find(|(other, _)| other == name);
                screen.ok_or(VideoError::Gone)?.1
            }
            View::Window { window, picture } => {
                // The old one is given back first.
                *picture = None;
                let server = &self.desk.server;
                let fresh = PixmapWrapper::for_pixmap(Rc::clone(server), server.generate_id()?);
                let named = server.composite_name_window_pixmap(*window, fresh.pixmap())?;
                match named.check() {
                    Ok(()) => *picture = Some(fresh),
                    // A hidden window looks like nothing.
                    Err(ReplyError::X11Error(error)) if error.error_kind == ErrorKind::Match => {
                        std::mem::forget(fresh);
                    }
                    Err(error) => {
                        std::mem::forget(fresh);
                        return Err(error.into());
                    }
                }
                self.desk.area(*window)?
            }
        };
        if area.size != self.area.size || self.shared.is_none() {
            let memory = Memory::new(area.size.pixels() as usize * 4)
                .map_err(|error| VideoError::Broken(error.to_string()))?;
            let place = memory
                .place()
                .map_err(|error| VideoError::Broken(error.to_string()))?;
            let segment = SegWrapper::attach_fd(Rc::clone(&self.desk.server), place, false)?;
            self.shared = Some(Shared { memory, segment });
            self.has_picture = false;
        }
        self.area = area;
        self.is_new = true;
        Ok(())
    }

    /// Hears what has happened.
    fn hear(&mut self) -> Result<(), VideoError> {
        let mut has_changed = false;
        while let Some(event) = self.desk.server.poll_for_event()? {
            match event {
                Event::DamageNotify(_) => self.is_new = true,
                Event::DestroyNotify(_) => return Err(VideoError::Gone),
                Event::ConfigureNotify(_)
                | Event::MapNotify(_)
                | Event::RandrScreenChangeNotify(_) => has_changed = true,
                Event::UnmapNotify(_) => {
                    if let View::Window { picture, .. } = &mut self.view {
                        *picture = None;
                    }
                }
                _ => {}
            }
        }
        if has_changed {
            self.measure()?;
        }
        Ok(())
    }

    /// Looks where the pointer is.
    fn look(&mut self) -> Result<(), VideoError> {
        let pointer = if self.has_pointer {
            let found = self.desk.server.xfixes_get_cursor_image()?.reply()?;
            pointer(&found, self.area)
        } else {
            None
        };
        if pointer != self.pointer {
            self.pointer = pointer;
            self.is_new = true;
        }
        Ok(())
    }

    pub(super) const fn show_pointer(&mut self, is_shown: bool) {
        self.has_pointer = is_shown;
    }

    /// Takes a picture. Returns whether there is something to be seen.
    fn take(&mut self) -> Result<bool, VideoError> {
        let (drawable, x, y) = match &self.view {
            View::Screen(_) => (self.desk.root, self.area.x, self.area.y),
            View::Window {
                picture: Some(picture),
                ..
            } => (picture.pixmap(), 0, 0),
            View::Window { picture: None, .. } => return Ok(false),
        };
        let Some(shared) = &mut self.shared else {
            return Ok(false);
        };
        self.is_new = false;
        let server = &*self.desk.server;
        // Whatever is drawn from now on is reported again.
        damage::subtract(server, self.damage.damage(), x11rb::NONE, x11rb::NONE)?;
        let Size { width, height } = self.area.size;
        let request = shm::get_image(
            server,
            drawable,
            x,
            y,
            width as u16,
            height as u16,
            !0,
            ImageFormat::Z_PIXMAP.into(),
            shared.segment.seg(),
            0,
        )?;
        match request.reply() {
            Ok(_) => {}
            // It has another size since a moment ago, which is about to be heard.
            Err(ReplyError::X11Error(error)) if error.error_kind == ErrorKind::Match => {
                return Ok(false);
            }
            Err(error) => return Err(error.into()),
        }
        if let Some(pointer) = &self.pointer {
            pointer.paint(shared.memory.bytes_mut(), self.area.size);
        }
        self.has_picture = true;
        Ok(true)
    }
}

/// The pointer the way it is painted into a picture of an area.
fn pointer(found: &GetCursorImageReply, area: Area) -> Option<Pointer> {
    let left = i32::from(found.x) - i32::from(found.xhot) - i32::from(area.x);
    let top = i32::from(found.y) - i32::from(found.yhot) - i32::from(area.y);
    let pointer = Pointer {
        place: (left, top),
        size: Size::new(found.width.into(), found.height.into()),
        pixels: found
            .cursor_image
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect(),
    };
    pointer.touches(area.size).then_some(pointer)
}

impl Capture for Feed {
    fn next(&mut self, patience: Duration) -> Result<bool, VideoError> {
        let end = Instant::now() + patience;
        loop {
            self.hear()?;
            self.look()?;
            if self.is_new && self.take()? {
                return Ok(true);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            let step = if self.has_pointer { LOOK } else { left };
            self.desk.server.flush()?;
            wait(self.desk.server.stream().as_raw_fd(), left.min(step));
        }
    }

    fn adapt(&mut self, fidelity: &Fidelity) {
        self.show_pointer(fidelity.has_pointer);
    }

    fn image(&self) -> Option<Image<'_>> {
        let shared = self.shared.as_ref().filter(|_| self.has_picture)?;
        Some(Image::Memory(Pixels {
            size: self.area.size,
            stride: self.area.size.width as usize * 4,
            data: shared.memory.bytes(),
        }))
    }

    fn size(&self) -> Size {
        self.area.size
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        // The server gives back everything by itself when the connection ends, but
        // the window should not be drawn twice until then.
        if let View::Window { window, .. } = self.view {
            let server = &self.desk.server;
            let request = server.composite_unredirect_window(window, Redirect::AUTOMATIC);
            drop(request);
            let _ = server.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, PoisonError};

    use x11rb::protocol::xproto::{CreateWindowAux, WindowClass};
    use x11rb::wrapper::ConnectionExt as _;

    use super::*;

    /// Windows of different tests would cover each other.
    static STAGE: Mutex<()> = Mutex::new(());

    /// A window of our own in a single colour, so that tests never look at what
    /// somebody has on their screen.
    struct Stage {
        desk: Desk,
        window: Window,
    }

    impl Stage {
        /// Computers without a screen can do nothing of this.
        fn open(width: u16, height: u16) -> Option<Self> {
            let desk = Desk::open().inspect_err(|error| println!("{error}")).ok()?;
            let server = &desk.server;
            let window = server.generate_id().unwrap();
            // Nobody puts a frame around it or moves it.
            let look = CreateWindowAux::new().override_redirect(1);
            let kind = WindowClass::INPUT_OUTPUT;
            server
                .create_window(0, window, desk.root, 0, 0, width, height, 0, kind, 0, &look)
                .unwrap();
            server.map_window(window).unwrap();
            server.sync().unwrap();
            Some(Self { desk, window })
        }

        fn target(&self) -> Target {
            Target::Window(self.window.into())
        }

        fn paint(&self, [red, green, blue]: [u8; 3]) {
            let colour = u32::from_be_bytes([0, red, green, blue]);
            let look = ChangeWindowAttributesAux::new().background_pixel(colour);
            let server = &self.desk.server;
            server.change_window_attributes(self.window, &look).unwrap();
            server.clear_area(false, self.window, 0, 0, 0, 0).unwrap();
            server.sync().unwrap();
        }

        fn point(&self, x: i16, y: i16) {
            let server = &self.desk.server;
            server
                .warp_pointer(x11rb::NONE, self.window, 0, 0, 0, 0, x, y)
                .unwrap();
            server.sync().unwrap();
        }
    }

    /// The colour of a point in the newest picture: red, green and blue.
    fn colour(capture: &Feed, x: usize, y: usize) -> Option<[u8; 3]> {
        let Some(Image::Memory(pixels)) = capture.image() else {
            return None;
        };
        let place = y * pixels.stride + x * 4;
        let [blue, green, red] = *pixels.data.get(place..)?.first_chunk()?;
        Some([red, green, blue])
    }

    /// Waits until a point has a colour.
    fn wait_for(capture: &mut Feed, (x, y): (usize, usize), wish: [u8; 3]) -> Duration {
        let start = Instant::now();
        while colour(capture, x, y) != Some(wish) {
            let found = colour(capture, x, y);
            assert!(start.elapsed() < Duration::from_secs(5), "{found:?}");
            capture.next(Duration::from_millis(50)).unwrap();
        }
        start.elapsed()
    }

    #[test]
    fn a_window_is_captured_until_it_is_closed() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(stage) = Stage::open(200, 120) else {
            return;
        };
        let mut capture = Feed::open(&stage.target()).unwrap();
        for wish in [[200, 30, 10], [10, 120, 250], [255, 255, 255]] {
            stage.paint(wish);
            let time = wait_for(&mut capture, (100, 60), wish);
            println!("a window after {time:?}");
        }
        assert_eq!(capture.size(), Size::new(200, 120));
        // Nothing happens, so there is nothing new.
        capture.show_pointer(false);
        while capture.next(Duration::from_millis(300)).unwrap() {}
        let start = Instant::now();
        assert_eq!(capture.next(Duration::from_millis(100)), Ok(false));
        assert!(start.elapsed() >= Duration::from_millis(95));

        // It can change its size and be covered by others.
        let cover = Stage::open(300, 300).unwrap();
        let shape = x11rb::protocol::xproto::ConfigureWindowAux::new().width(320);
        let server = &stage.desk.server;
        server.configure_window(stage.window, &shape).unwrap();
        stage.paint([1, 2, 3]);
        cover.paint([9, 9, 9]);
        wait_for(&mut capture, (310, 60), [1, 2, 3]);
        wait_for(&mut capture, (10, 10), [1, 2, 3]);
        assert_eq!(capture.size(), Size::new(320, 120));

        server.destroy_window(stage.window).unwrap();
        server.sync().unwrap();
        let end = (0..50).find_map(|_| capture.next(Duration::from_millis(50)).err());
        assert_eq!(end, Some(VideoError::Gone));
        let nothing = Feed::open(&Target::Window(1)).map(|feed| feed.size());
        assert_eq!(nothing, Err(VideoError::Gone));
    }

    #[test]
    fn a_screen_is_captured_with_the_pointer() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(stage) = Stage::open(200, 120) else {
            return;
        };
        let (name, area) = stage.desk.screens().unwrap().swap_remove(0);
        assert!(area.size.width >= 200 && area.size.height >= 120);
        let mut capture = Feed::open(&Target::Screen(name)).unwrap();
        stage.point(190, 5);
        for wish in [[200, 30, 10], [10, 120, 250]] {
            stage.paint(wish);
            let time = wait_for(&mut capture, (50, 60), wish);
            println!("a screen after {time:?}");
        }
        // The pointer is only there while it is wanted.
        let spot = |capture: &Feed| {
            let around = (40..70).flat_map(|x| (50..80).map(move |y| (x, y)));
            around
                .filter(|(x, y)| colour(capture, *x, *y) != Some([10, 120, 250]))
                .count()
        };
        assert_eq!(spot(&capture), 0);
        stage.point(50, 60);
        assert_eq!(capture.next(Duration::from_secs(1)), Ok(true));
        assert!(spot(&capture) > 10, "{}", spot(&capture));
        capture.show_pointer(false);
        assert_eq!(capture.next(Duration::from_secs(1)), Ok(true));
        assert_eq!(spot(&capture), 0);
        let nothing = Feed::open(&Target::Screen("nothing".to_owned())).map(|feed| feed.size());
        assert_eq!(nothing, Err(VideoError::Gone));
    }

    #[test]
    fn everything_is_listed_with_a_picture() {
        let _turn = STAGE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(stage) = Stage::open(200, 120) else {
            return;
        };
        stage.paint([200, 30, 10]);
        let offers = list();
        assert!(matches!(offers[0].target, Target::Screen(_)));
        assert_eq!(offers[0].name, "1");
        let planes = super::super::preview(&stage.target(), Size::new(80, 48)).unwrap();
        // Red has little brightness and little blue.
        let colour = planes.colour();
        let middle = (colour.len() / 4) & !1;
        assert!(planes.brightness()[middle] < 80, "{planes:?}");
        assert!(colour[middle] < 120 && colour[middle + 1] > 190);
        assert_eq!(process(stage.window.into()), None);
        assert_eq!(process(1), None);
    }
}
