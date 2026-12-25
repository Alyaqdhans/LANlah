//! Finds everything that could be shown, and takes small pictures of it.
//!
//! The previews come from the oldest part of Windows. It is slower than capturing,
//! but it needs no preparation and leaves no traces: capturing would draw a yellow
//! frame around every window of the list.

use std::ffi::c_void;
use std::process;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HALFTONE, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, w};

use super::{screen, see_real_pixels, text};
use crate::capture::Target;
use crate::catalogue::{Offer, planes};
use crate::codec::VideoError;
use crate::picture::{Pixels, Planes, Size};

/// Makes a window draw everything, also what its graphics adapter does. The name is
/// missing in the headers of Windows.
const EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

const fn size(area: &RECT) -> Size {
    Size::new(
        area.right.saturating_sub(area.left).unsigned_abs(),
        area.bottom.saturating_sub(area.top).unsigned_abs(),
    )
}

/// All screens and then all windows, those that were used last first.
pub(crate) fn list() -> Vec<Offer> {
    see_real_pixels();
    let mut screens: Vec<_> = screens().unwrap_or_default();
    // The main screen always begins at zero.
    screens.sort_by_key(|(_, area)| ((area.left, area.top) != (0, 0), area.left, area.top));
    let screens = screens
        .into_iter()
        .zip(1..)
        .map(|((name, area), number)| Offer {
            target: Target::Screen(name),
            name: number.to_string(),
            size: size(&area),
            preview: None,
        });
    screens.chain(windows()).collect()
}

/// The names of all screens, and where they are.
fn screens() -> Result<Vec<(String, RECT)>, VideoError> {
    let describe = |output: windows::Win32::Graphics::Dxgi::IDXGIOutput| {
        // SAFETY: A plain call.
        let description = unsafe { output.GetDesc()? };
        Ok((
            text(&description.DeviceName),
            description.DesktopCoordinates,
        ))
    };
    let outputs = screen::outputs()?.into_iter();
    outputs.map(|(_, output)| describe(output)).collect()
}

fn windows() -> Vec<Offer> {
    unsafe extern "system" fn note(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: This is the list from below, and nobody else uses it meanwhile.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(window);
        TRUE
    }

    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: The list outlives the call.
    let _ = unsafe { EnumWindows(Some(note), LPARAM((&raw mut found) as isize)) };
    found.into_iter().filter_map(describe).collect()
}

/// Returns nothing for whatever people would not call a window.
fn describe(window: HWND) -> Option<Offer> {
    // SAFETY: Any window may be asked about, and all pointers lead to variables
    // that outlive the calls.
    unsafe {
        if !IsWindowVisible(window).as_bool()
            || IsIconic(window).as_bool()
            || GetAncestor(window, GA_ROOT) != window
            || GetWindowLongW(window, GWL_EXSTYLE).cast_unsigned() & WS_EX_TOOLWINDOW.0 != 0
        {
            return None;
        }
        let mut owner = 0;
        GetWindowThreadProcessId(window, Some(&raw mut owner));
        if owner == process::id() {
            return None;
        }
        // Programs from the store stay around after they were closed.
        let mut hidden = 0_u32;
        let place = (&raw mut hidden).cast::<c_void>();
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, place, size_of::<u32>() as u32);
        if hidden != 0 {
            return None;
        }
        let mut title = vec![0; GetWindowTextLengthW(window).max(0) as usize + 1];
        let length = GetWindowTextW(window, &mut title).max(0) as usize;
        let name = String::from_utf16_lossy(&title[..length]).trim().to_owned();
        let size = size(&frame(window)?);
        (!name.is_empty() && size.width > 1 && size.height > 1).then_some(Offer {
            target: Target::Window(window.0 as u64),
            name,
            size,
            preview: None,
        })
    }
}

/// The process that a window belongs to.
pub(crate) fn process(window: u64) -> Option<u32> {
    let window = HWND(window as *mut c_void);
    let mut owner = 0;
    // SAFETY: Any window may be asked about, and the pointers lead to a variable
    // that outlives the calls.
    unsafe {
        GetWindowThreadProcessId(window, Some(&raw mut owner));
        // Programs from the store live in a window that belongs to Windows itself.
        let class = w!("Windows.UI.Core.CoreWindow");
        if let Ok(inner) = FindWindowExW(Some(window), None, class, None) {
            GetWindowThreadProcessId(inner, Some(&raw mut owner));
        }
    }
    (owner != 0).then_some(owner)
}

/// Where a window is, without its shadow.
fn frame(window: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: The pointer leads to a variable that outlives the call.
    unsafe {
        let place = (&raw mut area).cast::<c_void>();
        let length = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, place, length).ok()?;
    }
    Some(area)
}

/// Something to draw on, together with a picture in memory.
struct Paper {
    context: HDC,
    before: HGDIOBJ,
    bitmap: HBITMAP,
}

impl Paper {
    fn new(context: HDC, bitmap: HBITMAP) -> Self {
        // SAFETY: Both are new and belong to nobody else.
        let before = unsafe { SelectObject(context, bitmap.into()) };
        Self {
            context,
            before,
            bitmap,
        }
    }
}

impl Drop for Paper {
    fn drop(&mut self) {
        // SAFETY: Gives back what was made for it.
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

/// The context of the whole desktop.
struct Desktop(HDC);

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: Gives back what was lent.
        unsafe { ReleaseDC(None, self.0) };
    }
}

/// Takes a small picture of something.
pub(crate) fn preview(target: &Target, room: Size) -> Result<Planes, VideoError> {
    see_real_pixels();
    // SAFETY: A plain call. The desktop is given back in the end.
    let desktop = Desktop(unsafe { GetDC(None) });
    match target {
        Target::Screen(name) => {
            let screens = screens()?;
            let screen = screens.iter().find(|(other, _)| other == name);
            let (_, area) = screen.ok_or(VideoError::Gone)?;
            small(&desktop, desktop.0, (area.left, area.top), size(area), room)
        }
        Target::Window(number) => {
            let window = HWND(*number as *mut c_void);
            // A window that hangs would take us with it.
            // SAFETY: Any window may be asked about.
            if unsafe { IsHungAppWindow(window) }.as_bool() {
                return Err(VideoError::Gone);
            }
            let visible = frame(window).ok_or(VideoError::Gone)?;
            let mut whole = RECT::default();
            // SAFETY: The pointer leads to a variable that outlives the call.
            unsafe { GetWindowRect(window, &raw mut whole)? };
            let Size { width, height } = size(&whole);
            // SAFETY: Everything made here is given back by the paper.
            let paper = unsafe {
                Paper::new(
                    CreateCompatibleDC(Some(desktop.0)),
                    CreateCompatibleBitmap(desktop.0, width as i32, height as i32),
                )
            };
            // SAFETY: The paper is as large as the window.
            if !unsafe { PrintWindow(window, paper.context, EVERYTHING) }.as_bool() {
                return Err(VideoError::Gone);
            }
            let corner = (visible.left - whole.left, visible.top - whole.top);
            small(&desktop, paper.context, corner, size(&visible), room)
        }
        Target::Scenery { .. } | Target::Chosen(_) => Err(VideoError::Gone),
    }
}

/// Makes a part of a picture smaller.
fn small(
    desktop: &Desktop,
    from: HDC,
    (left, top): (i32, i32),
    size: Size,
    room: Size,
) -> Result<Planes, VideoError> {
    let (width, height) = (room.width as i32, room.height as i32);
    let format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // The first row is on top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    let mut memory = std::ptr::null_mut();
    // SAFETY: The picture has four bytes for every pixel, and it is only read after
    // everything was drawn and before it is given back.
    unsafe {
        let place = &raw mut memory;
        let usage = DIB_RGB_COLORS;
        let bitmap = CreateDIBSection(Some(desktop.0), &raw const format, usage, place, None, 0)?;
        let paper = Paper::new(CreateCompatibleDC(Some(desktop.0)), bitmap);
        SetStretchBltMode(paper.context, HALFTONE);
        let (from_width, from_height) = (size.width as i32, size.height as i32);
        let way = SRCCOPY | CAPTUREBLT;
        StretchBlt(
            paper.context,
            0,
            0,
            width,
            height,
            Some(from),
            left,
            top,
            from_width,
            from_height,
            way,
        )
        .ok()?;
        let _ = GdiFlush();
        let stride = room.width as usize * 4;
        let length = stride * room.height as usize;
        planes(&Pixels {
            size: room,
            stride,
            data: std::slice::from_raw_parts(memory.cast(), length),
        })
    }
}
