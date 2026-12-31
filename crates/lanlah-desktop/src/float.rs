//! A picture that floats in front of everything for a moment, and a veil over a window that is
//! not ready yet.
//!
//! Both are for the time in which a graphics card wakes up. The picture is painted by the
//! processor and needs nothing else, so it is there right away. Nobody can press it, it never has
//! the focus, and no list of windows knows it. Meanwhile, the window is open for the system but
//! not to be seen, so that nobody sees it empty.

use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DwmFlush,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, ClientToScreen,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW,
    HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    MonitorFromRect, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetStartupInfoW, STARTF_USESHOWWINDOW, STARTUPINFOW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    HWND_TOPMOST, IsZoomed, MSG, PM_REMOVE, PeekMessageW, RegisterClassExW, SW_HIDE, SW_MINIMIZE,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::core::BOOL;

use crate::registry::wide;

/// How many dots there are per inch if nothing is larger than usual.
const USUAL: f32 = 96.0;
/// Nobody waits less than this for the next picture, even if the screen is off.
const LEAST: Duration = Duration::from_millis(2);

/// A part of the screens, in dots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    /// From the left.
    pub x: i32,
    /// From the top.
    pub y: i32,
    /// To the right.
    pub width: i32,
    /// Down.
    pub height: i32,
}

impl Area {
    const fn of(edges: &RECT) -> Self {
        Self {
            x: edges.left,
            y: edges.top,
            width: edges.right - edges.left,
            height: edges.bottom - edges.top,
        }
    }

    const fn edges(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x.saturating_add(self.width),
            bottom: self.y.saturating_add(self.height),
        }
    }
}

/// A screen, without what the desktop keeps for itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// Where windows can be.
    pub area: Area,
    /// How much larger than usual everything is on it.
    pub scale: f32,
}

impl Screen {
    /// The one that is closest to an area, or the one with the pointer.
    #[must_use]
    pub fn near(area: Option<Area>) -> Option<Self> {
        let monitor = if let Some(area) = area {
            // SAFETY: The edges live long enough.
            unsafe { MonitorFromRect(&area.edges(), MONITOR_DEFAULTTONEAREST) }
        } else {
            let mut pointer = POINT::default();
            // SAFETY: There is room for the answer. Without one, it is the first screen.
            unsafe {
                GetCursorPos(&raw mut pointer);
                MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST)
            }
        };
        Self::of(monitor)
    }

    fn of(monitor: HMONITOR) -> Option<Self> {
        let mut known = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..MONITORINFO::default()
        };
        let (mut across, mut down) = (0, 0);
        // SAFETY: The structure says how large it is, and there is room for all answers.
        unsafe {
            if GetMonitorInfoW(monitor, &raw mut known) == 0 {
                return None;
            }
            let answer =
                GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut across, &raw mut down);
            if answer < 0 || across == 0 {
                across = USUAL as u32;
            }
        }
        Some(Self {
            area: Area::of(&known.rcWork),
            scale: across as f32 / USUAL,
        })
    }
}

/// Something to paint on that the system can show.
struct Paper {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    dots: *mut u32,
    size: SIZE,
}

impl Paper {
    fn new(size: SIZE) -> io::Result<Self> {
        let wanted = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                // The first row is at the top.
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut dots = null_mut();
        // SAFETY: The description is complete, and there is a place for the pointer. Whatever has
        // been made is given back if the rest does not work.
        unsafe {
            let context = CreateCompatibleDC(null_mut());
            if context.is_null() {
                return Err(io::Error::last_os_error());
            }
            let bitmap = CreateDIBSection(
                context,
                &raw const wanted,
                DIB_RGB_COLORS,
                &raw mut dots,
                null_mut(),
                0,
            );
            if bitmap.is_null() || dots.is_null() {
                let error = io::Error::last_os_error();
                DeleteDC(context);
                return Err(error);
            }
            Ok(Self {
                context,
                bitmap,
                before: SelectObject(context, bitmap),
                dots: dots.cast(),
                size,
            })
        }
    }

    /// All dots, row by row.
    fn dots(&mut self) -> &mut [u32] {
        let count = self.size.cx as usize * self.size.cy as usize;
        // SAFETY: The system has made room for that many dots, and nobody else uses them. It lasts
        // as long as this does.
        unsafe { std::slice::from_raw_parts_mut(self.dots, count) }
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        // SAFETY: Both were made together with this, and nobody uses them any more.
        unsafe {
            SelectObject(self.context, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

/// A picture in front of everything else. It belongs to the thread that has made it.
pub struct Float {
    window: HWND,
    paper: Option<Paper>,
    is_shown: bool,
}

impl std::fmt::Debug for Float {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Float").finish_non_exhaustive()
    }
}

impl Float {
    /// Makes one. Nothing can be seen of it yet.
    ///
    /// # Errors
    ///
    /// Fails if the system does not want any more windows.
    pub fn new() -> io::Result<Self> {
        const STYLE: u32 =
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT;

        let class = wide("LANlah float");
        // SAFETY: All pointers are valid during the calls. The class may exist already, and then
        // it is the same.
        let window = unsafe {
            let instance = GetModuleHandleW(null());
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..WNDCLASSEXW::default()
            });
            CreateWindowExW(
                STYLE,
                class.as_ptr(),
                wide("LANlah").as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            window,
            paper: None,
            is_shown: false,
        })
    }

    /// Paints a picture and shows it there, so much of it as `opacity` says. It gets all dots row
    /// by row: blue, green, red, and how much of the dot is there, by which the others have to be
    /// multiplied already.
    ///
    /// # Errors
    ///
    /// Fails if the system has no room for it, or does not want to show it.
    pub fn show(
        &mut self,
        area: Area,
        opacity: f32,
        paint: impl FnOnce(&mut [u32], usize),
    ) -> io::Result<()> {
        let size = SIZE {
            cx: area.width.max(1),
            cy: area.height.max(1),
        };
        let fits = |paper: &Paper| (paper.size.cx, paper.size.cy) == (size.cx, size.cy);
        let mut paper = match self.paper.take().filter(fits) {
            Some(paper) => paper,
            None => Paper::new(size)?,
        };
        paint(paper.dots(), size.cx as usize);
        let place = POINT {
            x: area.x,
            y: area.y,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: The window and what is painted exist, and so does everything that is pointed at.
        let is_shown = unsafe {
            UpdateLayeredWindow(
                self.window,
                null_mut(),
                &raw const place,
                &raw const size,
                paper.context,
                &POINT::default(),
                0,
                &raw const blend,
                ULW_ALPHA,
            ) != 0
        };
        self.paper = Some(paper);
        if !is_shown {
            return Err(io::Error::last_os_error());
        }
        if !self.is_shown {
            self.is_shown = true;
            // The first window that a program shows in the usual way is minimised if somebody has
            // started it like that, and that has to be the real one.
            let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            // SAFETY: The window exists.
            unsafe { SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, how) };
        }
        Ok(())
    }

    /// Hears what the system has to say, and waits until the screen has shown the last picture.
    pub fn rest(&self) {
        let since = Instant::now();
        let mut message = MSG::default();
        // SAFETY: There is room for one message, and all of them are for windows of this thread.
        unsafe {
            while PeekMessageW(&raw mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&raw const message);
            }
            DwmFlush();
        }
        if let Some(left) = LEAST.checked_sub(since.elapsed()) {
            std::thread::sleep(left);
        }
    }
}

impl Drop for Float {
    fn drop(&mut self) {
        // SAFETY: It was made by this thread, because nobody can send it to another one.
        unsafe { DestroyWindow(self.window) };
    }
}

/// Keeps a window from being seen while it gets ready. For the system, it is open. Once this is
/// gone, everybody sees it.
#[derive(Debug)]
pub struct Veil {
    /// Its handle as a number, because that can go to another thread.
    window: isize,
    is_lifted: bool,
}

impl Veil {
    /// Puts one over a window, if it is one that can have one.
    #[must_use]
    pub fn over(window: &(impl HasWindowHandle + ?Sized)) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let window = handle.hwnd.get();
        cloak(window as HWND, true).then_some(Self {
            window,
            is_lifted: false,
        })
    }

    /// Lets everybody see it.
    pub fn lift(&mut self) {
        if !std::mem::replace(&mut self.is_lifted, true) {
            cloak(self.window as HWND, false);
        }
    }

    /// Where it is on the screens, with its frame but without its shadow.
    #[must_use]
    pub fn frame(&self) -> Option<Area> {
        attribute(self.window as HWND, DWMWA_EXTENDED_FRAME_BOUNDS as u32).map(|a| Area::of(&a))
    }

    /// Where what is in it begins, and how much larger than usual everything is there.
    #[must_use]
    pub fn inside(&self) -> Option<(Area, f32)> {
        let window = self.window as HWND;
        let (mut edges, mut corner) = (RECT::default(), POINT::default());
        // SAFETY: There is room for the answers. A window that is gone has none.
        let dots = unsafe {
            if GetClientRect(window, &raw mut edges) == 0
                || ClientToScreen(window, &raw mut corner) == 0
            {
                return None;
            }
            GetDpiForWindow(window)
        };
        let area = Area {
            x: corner.x,
            y: corner.y,
            ..Area::of(&edges)
        };
        (dots > 0).then_some((area, dots as f32 / USUAL))
    }

    /// Whether it takes all of its screen.
    #[must_use]
    pub fn is_maximized(&self) -> bool {
        // SAFETY: A window that is gone is not maximised.
        unsafe { IsZoomed(self.window as HWND) != 0 }
    }

    /// Whether the system gives it round corners, which began with Windows 11.
    #[must_use]
    pub fn is_round(&self) -> bool {
        let corners = attribute::<u32>(self.window as HWND, DWMWA_WINDOW_CORNER_PREFERENCE as u32);
        corners.is_some() && !self.is_maximized()
    }
}

impl Drop for Veil {
    fn drop(&mut self) {
        self.lift();
    }
}

/// Hides a window that stays open, or shows it again.
fn cloak(window: HWND, is_hidden: bool) -> bool {
    let value = BOOL::from(is_hidden);
    let size = size_of::<BOOL>() as u32;
    // SAFETY: The value lives long enough and has the size it says.
    unsafe {
        DwmSetWindowAttribute(window, DWMWA_CLOAK as u32, (&raw const value).cast(), size) >= 0
    }
}

/// What the desktop knows about a window.
fn attribute<T: Default>(window: HWND, name: u32) -> Option<T> {
    let mut value = T::default();
    let size = size_of::<T>() as u32;
    // SAFETY: The value has the size it says.
    let answer = unsafe { DwmGetWindowAttribute(window, name, (&raw mut value).cast(), size) };
    (answer >= 0).then_some(value)
}

/// Takes a window off the screen at once.
pub(crate) fn put_away(handle: RawWindowHandle) {
    if let RawWindowHandle::Win32(handle) = handle {
        // SAFETY: Nothing happens if the window is gone.
        unsafe { ShowWindow(handle.hwnd.get() as HWND, SW_HIDE) };
    }
}

/// Whether somebody has started this program so that its window is not to be seen at first, for
/// instance with a shortcut that says "minimised".
#[must_use]
pub fn starts_small() -> bool {
    let mut how = STARTUPINFOW::default();
    // SAFETY: There is room for the answer.
    unsafe { GetStartupInfoW(&raw mut how) };
    let small = [SW_HIDE, SW_SHOWMINIMIZED, SW_MINIMIZE, SW_SHOWMINNOACTIVE];
    how.dwFlags & STARTF_USESHOWWINDOW != 0 && small.contains(&i32::from(how.wShowWindow))
}

/// Whether the user likes programs to be dark. Nothing, if they have never said so.
#[must_use]
pub fn is_dark() -> Option<bool> {
    const PLACE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    crate::registry::number(PLACE, "AppsUseLightTheme").map(|light| light == 0)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroIsize;

    use raw_window_handle::{Win32WindowHandle, WindowHandle};
    use windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible,
        SW_SHOWNOACTIVATE, WS_OVERLAPPEDWINDOW,
    };

    use super::*;

    /// Where nobody sees it.
    const AWAY: Area = Area {
        x: -9000,
        y: 40,
        width: 30,
        height: 20,
    };

    #[test]
    fn a_picture_floats_without_taking_the_focus() {
        // SAFETY: Has no preconditions.
        let focus = || unsafe { GetForegroundWindow() } as isize;
        let before = focus();
        let mut float = Float::new().unwrap();
        for width in [30, 30, 80] {
            let area = Area { width, ..AWAY };
            let paint = |dots: &mut [u32], across: usize| {
                assert_eq!((across, dots.len()), (width as usize, width as usize * 20));
                dots.fill(0xff20_4060);
            };
            float.show(area, 1.0, paint).unwrap();
            float.rest();
            let mut edges = RECT::default();
            // SAFETY: The window exists, and there is room for the answer.
            unsafe {
                assert_ne!(IsWindowVisible(float.window), 0);
                GetWindowRect(float.window, &raw mut edges);
                let style = GetWindowLongPtrW(float.window, GWL_EXSTYLE) as u32;
                assert_eq!(style & WS_EX_TRANSPARENT, WS_EX_TRANSPARENT);
            }
            assert_eq!(Area::of(&edges), area);
        }
        assert_ne!(float.window as isize, focus());
        // Somebody may have used the computer meanwhile, but never this window.
        let _ = before;
    }

    #[test]
    fn a_veil_hides_a_window_until_it_is_lifted() {
        let class = wide("Static");
        // SAFETY: The class belongs to the system, and all pointers are valid during the call.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                AWAY.x,
                AWAY.y,
                640,
                480,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        let handle = Win32WindowHandle::new(NonZeroIsize::new(window as isize).unwrap());
        // SAFETY: The window exists until the end of this test.
        let handle = unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) };
        let is_cloaked = || attribute::<u32>(window, DWMWA_CLOAKED as u32).unwrap() != 0;

        let mut veil = Veil::over(&handle).unwrap();
        // SAFETY: The window exists.
        unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        assert!(is_cloaked());
        let (inside, scale) = veil.inside().unwrap();
        assert!(inside.x >= AWAY.x && inside.width > 300, "{inside:?}");
        assert!(scale >= 1.0);
        assert!(!veil.is_maximized());
        veil.lift();
        assert!(!is_cloaked());

        let veil = Veil::over(&handle).unwrap();
        assert!(is_cloaked());
        drop(veil);
        assert!(!is_cloaked(), "nobody may forget to lift it");
        put_away(RawWindowHandle::Win32(Win32WindowHandle::new(
            NonZeroIsize::new(window as isize).unwrap(),
        )));
        // SAFETY: The window was made by this thread.
        unsafe {
            assert_eq!(IsWindowVisible(window), 0);
            DestroyWindow(window);
        }
    }

    #[test]
    fn there_is_a_screen_for_everything() {
        for area in [None, Some(AWAY), Some(Area::default())] {
            let screen = Screen::near(area).unwrap();
            assert!(screen.area.width > 100 && screen.area.height > 100);
            assert!((0.5..=8.0).contains(&screen.scale));
        }
    }
}
