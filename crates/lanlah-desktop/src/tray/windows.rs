//! The notification area of Windows.
//!
//! The icon belongs to a window that nobody sees, which lives in a thread of its own.

use std::io;
use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, HICON, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SM_CXSMICON,
    SetForegroundWindow, SetWindowLongPtrW, TPM_LAYOUTRTL, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_NULL,
    WM_SETTINGCHANGE, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::{Face, Item, Picture, Touch, Touched};

/// The face has changed.
const CHANGED: u32 = WM_APP + 1;
/// Something has happened to the icon.
const TOUCHED: u32 = WM_APP + 2;
/// The number of the icon. There is only one.
const ICON: u32 = 1;
/// The place in `uxtheme.dll` of what allows dark menus, and what it is told. It has no name,
/// but everybody who has dark menus uses it.
const PREFERRED_MODE: usize = 135;
const ALLOW_DARK: i32 = 1;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Copies as much of a text as there is room for.
fn fill(place: &mut [u16], text: &str) {
    let most = place.len() - 1;
    let mut end = 0;
    for letter in text.chars() {
        let next = end + letter.len_utf16();
        if next > most {
            break;
        }
        letter.encode_utf16(&mut place[end..next]);
        end = next;
    }
    place[end] = 0;
}

/// Makes an icon that has to be destroyed later.
fn icon(picture: &Picture) -> HICON {
    let side = picture.side as usize;
    // One bit per pixel, in rows of whole words. The opacity of the pixels counts instead.
    let mask = vec![0_u8; side.div_ceil(16) * 2 * side];
    let mut pixels = picture.pixels.clone();
    pixels
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|pixel| pixel.swap(0, 2));
    let (side, colors) = (side as i32, pixels.as_ptr());
    // SAFETY: Both have as many bytes as an icon of this size needs.
    unsafe { CreateIcon(null_mut(), side, side, 1, 32, mask.as_ptr(), colors) }
}

/// What the window knows.
struct Inside {
    face: Mutex<Face>,
    touched: Touched,
    /// Sent to all windows when the taskbar has started again.
    taskbar: u32,
}

impl Inside {
    fn face(&self) -> MutexGuard<'_, Face> {
        self.face.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Shows the icon, or changes the one that is there.
    fn put(&self, window: HWND, is_new: bool) -> bool {
        // SAFETY: These only read numbers of the system.
        let side = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TOUCHED,
            ..NOTIFYICONDATAW::default()
        };
        let face = self.face();
        let picture = face.picture(side.max(16) as u32);
        data.hIcon = picture.map_or(null_mut(), icon);
        fill(&mut data.szTip, &face.tip);
        drop(face);
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: The structure says how large it is, and the system makes a copy of the icon.
        unsafe {
            let is_done = if is_new {
                Shell_NotifyIconW(NIM_ADD, &raw const data) != 0
                    && Shell_NotifyIconW(NIM_SETVERSION, &raw const data) != 0
            } else {
                Shell_NotifyIconW(NIM_MODIFY, &raw const data) != 0
            };
            if !data.hIcon.is_null() {
                DestroyIcon(data.hIcon);
            }
            is_done
        }
    }

    fn remove(window: HWND) {
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: ICON,
            ..NOTIFYICONDATAW::default()
        };
        // SAFETY: The structure says how large it is.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const data) };
    }

    /// Offers the menu at the pointer, and tells what was chosen.
    fn offer(&self, window: HWND) {
        let (items, is_rtl) = {
            let face = self.face();
            (face.menu.clone(), face.is_rtl)
        };
        let mut chosen = Vec::new();
        let menu = menu(&items, &mut chosen);
        let mut flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        if is_rtl {
            flags |= TPM_LAYOUTRTL;
        }
        // SAFETY: The window belongs to this thread, and the menu is destroyed after it was
        // closed, together with everything in it.
        let number = unsafe {
            let mut place = POINT { x: 0, y: 0 };
            GetCursorPos(&raw mut place);
            // Otherwise, the menu would stay open when somebody presses something else.
            SetForegroundWindow(window);
            let number = TrackPopupMenuEx(menu, flags, place.x, place.y, window, null());
            PostMessageW(window, WM_NULL, 0, 0);
            DestroyMenu(menu);
            number
        };
        let choice = usize::try_from(number).ok().and_then(|n| n.checked_sub(1));
        if let Some(id) = choice.and_then(|place| chosen.get(place)) {
            (self.touched)(Touch::Choice(*id, None));
        }
    }
}

/// Makes a menu. The number of each choice is its place in `chosen`, counted from 1.
fn menu(items: &[Item], chosen: &mut Vec<u32>) -> HMENU {
    // SAFETY: The menu exists as soon as it is used, and the system copies the texts.
    unsafe {
        let made = CreatePopupMenu();
        for item in items {
            match item {
                Item::Line => AppendMenuW(made, MF_SEPARATOR, 0, null()),
                Item::Choice {
                    id,
                    text,
                    is_on,
                    is_usable,
                } => {
                    chosen.push(*id);
                    let mut flags = MF_STRING;
                    if *is_on == Some(true) {
                        flags |= MF_CHECKED;
                    }
                    if !is_usable {
                        flags |= MF_GRAYED;
                    }
                    AppendMenuW(made, flags, chosen.len(), wide(text).as_ptr())
                }
                Item::Menu { text, items } => {
                    let inner = menu(items, chosen);
                    AppendMenuW(made, MF_POPUP, inner as usize, wide(text).as_ptr())
                }
            };
        }
        made
    }
}

/// Lets menus be dark if everything else is.
fn allow_dark_menus() {
    // SAFETY: The function takes and returns a number since Windows 10 1903. Before that,
    // there was another one in its place which took one as well.
    unsafe {
        let library = LoadLibraryExW(
            wide("uxtheme.dll").as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if library.is_null() {
            return;
        }
        if let Some(function) = GetProcAddress(library, PREFERRED_MODE as *const u8) {
            type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
            let set = std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetPreferredAppMode,
            >(function);
            set(ALLOW_DARK);
        }
    }
}

/// Handles everything that happens to the window.
unsafe extern "system" fn handle(
    window: HWND,
    message: u32,
    wide_parameter: WPARAM,
    parameter: LPARAM,
) -> LRESULT {
    // SAFETY: The pointer is set right after the window was made and is valid until it is
    // gone. Until then it is zero.
    let inside = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Inside).as_ref() };
    let Some(inside) = inside else {
        // SAFETY: That is what everybody does with messages they do not know.
        return unsafe { DefWindowProcW(window, message, wide_parameter, parameter) };
    };
    match message {
        CHANGED | WM_SETTINGCHANGE => {
            inside.put(window, false);
        }
        TOUCHED => match (parameter & 0xffff) as u32 {
            NIN_SELECT => (inside.touched)(Touch::Icon(None)),
            event if event == NIN_SELECT | NINF_KEY => (inside.touched)(Touch::Icon(None)),
            WM_CONTEXTMENU => inside.offer(window),
            _ => {}
        },
        WM_CLOSE => {
            Inside::remove(window);
            // SAFETY: The window belongs to this thread.
            unsafe { DestroyWindow(window) };
        }
        // SAFETY: It ends the loop of this thread.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        message if message == inside.taskbar => {
            inside.put(window, true);
        }
        // SAFETY: That is what everybody does with messages they do not know.
        _ => return unsafe { DefWindowProcW(window, message, wide_parameter, parameter) },
    }
    0
}

/// Opens the window that nobody sees.
fn open(inside: &Inside) -> io::Result<HWND> {
    let class = wide("LANlah tray");
    // SAFETY: All pointers are valid during the calls. The class may exist already, and then
    // it is the same.
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(handle),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..WNDCLASSEXW::default()
        });
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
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
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        SetWindowLongPtrW(window, GWLP_USERDATA, (&raw const *inside) as isize);
        Ok(window)
    }
}

/// Lives as long as the window does.
fn live(inside: &Inside, ready: &mpsc::Sender<io::Result<isize>>) {
    allow_dark_menus();
    let window = match open(inside) {
        Ok(window) => window,
        Err(error) => {
            drop(ready.send(Err(error)));
            return;
        }
    };
    // Right after the start of the computer, the taskbar may not be there yet. It says so
    // when it is.
    if !inside.put(window, true) {
        tracing::debug!("the icon has to wait for the taskbar");
    }
    drop(ready.send(Ok(window as isize)));
    let mut message = MSG::default();
    // SAFETY: The loop only ends when the window is gone.
    unsafe {
        while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&raw const message);
        }
    }
}

pub(super) struct Tray {
    window: isize,
    inside: std::sync::Arc<Inside>,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    pub(super) fn show(face: Face, touched: Touched) -> io::Result<Self> {
        let inside = std::sync::Arc::new(Inside {
            face: Mutex::new(face),
            touched,
            // SAFETY: It only asks for the number that belongs to a name.
            taskbar: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        });
        let (ready, wait) = mpsc::channel();
        let own = std::sync::Arc::clone(&inside);
        let thread = std::thread::Builder::new()
            .name("tray".to_owned())
            .spawn(move || live(&own, &ready))?;
        let window = wait.recv().map_err(|_gone| io::ErrorKind::Other)??;
        Ok(Self {
            window,
            inside,
            thread: Some(thread),
        })
    }

    pub(super) fn change(&mut self, face: Face) {
        let mut known = self.inside.face();
        if *known != face {
            *known = face;
            drop(known);
            self.tell(CHANGED);
        }
    }

    fn tell(&self, message: u32) {
        // SAFETY: Nothing happens if the window is gone.
        unsafe { PostMessageW(self.window as HWND, message, 0, 0) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.tell(WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            // Otherwise, the icon would stay until somebody touches it.
            drop(thread.join());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuState, GetMenuStringW, GetSubMenu, MF_BYPOSITION,
    };

    use super::*;

    fn choice(id: u32, text: &str) -> Item {
        Item::Choice {
            id,
            text: text.to_owned(),
            is_on: None,
            is_usable: true,
        }
    }

    fn text(menu: HMENU, place: u32) -> String {
        let mut text = [0; 64];
        // SAFETY: There is room for as many letters as it says.
        let count = unsafe { GetMenuStringW(menu, place, text.as_mut_ptr(), 64, MF_BYPOSITION) };
        String::from_utf16_lossy(&text[..count as usize])
    }

    #[test]
    fn the_menu_has_everything_in_it() {
        let items = [
            choice(7, "Open"),
            Item::Line,
            Item::Menu {
                text: "الحالة".to_owned(),
                items: vec![
                    Item::Choice {
                        id: 21,
                        text: "On the line".to_owned(),
                        is_on: Some(true),
                        is_usable: true,
                    },
                    choice(22, "Invisible"),
                ],
            },
            Item::Choice {
                id: 9,
                text: "Quit".to_owned(),
                is_on: None,
                is_usable: false,
            },
        ];
        let mut chosen = Vec::new();
        let made = menu(&items, &mut chosen);
        assert_eq!(chosen, [7, 21, 22, 9]);
        // SAFETY: The menu exists until the end.
        unsafe {
            assert_eq!(GetMenuItemCount(made), 4);
            assert_eq!(text(made, 0), "Open");
            assert_eq!(text(made, 2), "الحالة");
            let inner = GetSubMenu(made, 2);
            assert_eq!(text(inner, 1), "Invisible");
            assert_ne!(GetMenuState(inner, 0, MF_BYPOSITION) & MF_CHECKED, 0);
            assert_ne!(GetMenuState(made, 3, MF_BYPOSITION) & MF_GRAYED, 0);
            DestroyMenu(made);
        }
    }

    #[test]
    fn a_press_is_told_and_the_icon_goes_away() {
        let (tell, told) = mpsc::channel();
        let touched: Touched = Arc::new(move |touch| tell.send(touch).unwrap());
        let picture = Picture {
            side: 16,
            pixels: [200, 90, 40, 255].repeat(16 * 16),
        };
        let mut face = Face {
            pictures: vec![picture],
            tip: "LANlah".to_owned(),
            ..Face::default()
        };
        let mut tray = Tray::show(face.clone(), touched).unwrap();
        face.tip = "LANlah, 3 new messages".to_owned();
        tray.change(face);
        for event in [NIN_SELECT, NIN_SELECT | NINF_KEY] {
            // SAFETY: The window exists as long as the icon does.
            unsafe { PostMessageW(tray.window as HWND, TOUCHED, 0, event as LPARAM) };
            let touch = told.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(touch, Touch::Icon(None));
        }
        // The thread ends with it, and nobody is told anything any more.
        drop(tray);
        told.recv_timeout(Duration::from_secs(5)).unwrap_err();
    }

    #[test]
    fn long_texts_are_cut_between_letters() {
        let mut place = [7; 6];
        fill(&mut place, "ab😀😀");
        assert_eq!(place, [97, 98, 0xd83d, 0xde00, 0, 7]);
        fill(&mut place, "");
        assert_eq!(place[0], 0);
    }
}
