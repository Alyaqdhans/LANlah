//! A small window of our own to try capturing with, so that tests never look at
//! what somebody has on their screen.

use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
    PAINTSTRUCT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect,
    GetMessageW, GetWindowLongPtrW, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow, WM_APP, WM_CLOSE, WM_DESTROY, WM_PAINT,
    WNDCLASSW, WS_EX_APPWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

/// Changes the colour of the window.
const PAINT: u32 = WM_APP + 1;

/// A window in a single colour.
pub(super) struct Stage {
    window: usize,
    thread: Option<JoinHandle<()>>,
}

unsafe extern "system" fn react(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Plain calls about the window that the message is for.
    unsafe {
        match message {
            PAINT => {
                SetWindowLongPtrW(window, GWLP_USERDATA, w.0 as isize);
                let _ = InvalidateRect(Some(window), None, false);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let context = BeginPaint(window, &raw mut paint);
                let colour = GetWindowLongPtrW(window, GWLP_USERDATA) as u32;
                let brush = CreateSolidBrush(COLORREF(colour));
                let mut area = RECT::default();
                let _ = GetClientRect(window, &raw mut area);
                FillRect(context, &raw const area, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(window, &raw const paint);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(window);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

fn perform(size: (i32, i32), ready: &Sender<usize>) {
    super::see_real_pixels();
    let name = w!("LANlah test stage");
    // SAFETY: The window belongs to this thread, which stays until it is closed.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(react),
            lpszClassName: name,
            ..WNDCLASSW::default()
        };
        RegisterClassW(&raw const class);
        let style = WS_EX_TOPMOST | WS_EX_APPWINDOW;
        let window = CreateWindowExW(
            style, name, name, WS_POPUP, 0, 0, size.0, size.1, None, None, None, None,
        )
        .expect("a window");
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        ready.send(window.0 as usize).expect("somebody waits");
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

impl Stage {
    /// Opens a window in the top left corner, in front of everything else.
    pub(super) fn open(width: i32, height: i32) -> Self {
        let (sender, ready) = mpsc::channel();
        let thread = thread::spawn(move || perform((width, height), &sender));
        let window = ready.recv().expect("a window");
        Self {
            window,
            thread: Some(thread),
        }
    }

    pub(super) const fn number(&self) -> u64 {
        self.window as u64
    }

    fn handle(&self) -> HWND {
        HWND(self.window as *mut std::ffi::c_void)
    }

    /// Paints it, with 8 bits each for red, green and blue.
    pub(super) fn paint(&self, [red, green, blue]: [u8; 3]) {
        let colour = u32::from_le_bytes([red, green, blue, 0]) as usize;
        // SAFETY: The window understands this message.
        unsafe { PostMessageW(Some(self.handle()), PAINT, WPARAM(colour), LPARAM(0)) }
            .expect("the window is there");
    }

    /// Where a point of the window is on the screen.
    pub(super) fn place(&self, x: i32, y: i32) -> (i32, i32) {
        let mut point = POINT { x, y };
        // SAFETY: The pointer leads to a variable that outlives the call.
        let _ = unsafe { ClientToScreen(self.handle(), &raw mut point) };
        (point.x, point.y)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: A plain call.
        let _ = unsafe { PostMessageW(Some(self.handle()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}
