//! Measures the colours of a frame, of its menu and of the menu of an icon. Only for machines
//! that belong to nobody: it changes the theme of the system and opens menus.
#![cfg_attr(not(windows), allow(unused))]
#[cfg(not(windows))]
fn main() {}
#[cfg(windows)]
fn main() {
    use std::num::NonZeroIsize;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use lanlah_desktop::{Face, Item, Shade, Tray};
    use raw_window_handle::*;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    struct Window(HWND);
    impl HasWindowHandle for Window {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let handle = Win32WindowHandle::new(NonZeroIsize::new(self.0 as isize).unwrap());
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
        }
    }
    impl HasDisplayHandle for Window {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::windows())
        }
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
    fn color(x: i32, y: i32) -> String {
        let pixel = unsafe {
            let screen = GetDC(null_mut());
            let pixel = GetPixel(screen, x, y);
            ReleaseDC(null_mut(), screen);
            pixel
        };
        let (r, g, b) = (pixel & 255, pixel >> 8 & 255, pixel >> 16 & 255);
        format!("{} ({r},{g},{b})", if r + g + b < 380 { "dark " } else { "light" })
    }
    fn pump(time: u64) {
        let end = Instant::now() + Duration::from_millis(time);
        let mut message = MSG::default();
        while Instant::now() < end {
            unsafe {
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// Looks at the menu that opens soon, and closes it.
    fn watch(owner: isize) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(100));
                let menu = unsafe { FindWindowW(wide("#32768").as_ptr(), null()) };
                if menu.is_null() || unsafe { IsWindowVisible(menu) } == 0 {
                    continue;
                }
                std::thread::sleep(Duration::from_millis(500));
                let mut place = RECT::default();
                unsafe { GetWindowRect(menu, &mut place) };
                let seen = color(place.right - 14, place.top + 14);
                unsafe { PostMessageW(owner as HWND, WM_CANCELMODE, 0, 0) };
                std::thread::sleep(Duration::from_millis(400));
                return seen;
            }
            "nothing opened".to_owned()
        })
    }
    fn system(is_dark: bool) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        let light = if is_dark { "0" } else { "1" };
        for name in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
            let done = std::process::Command::new("reg")
                .args(["add", key, "/v", name, "/t", "REG_DWORD", "/d", light, "/f"])
                .output();
            assert!(done.unwrap().status.success());
        }
        let what = wide("ImmersiveColorSet");
        unsafe {
            SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as LPARAM, SMTO_ABORTIFHUNG, 500, null_mut());
        }
    }
    unsafe extern "system" fn handle(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(w, m, a, b) }
    }
    let class = wide("frame");
    let window = unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(handle),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hbrBackground: 6 as _,
            ..WNDCLASSEXW::default()
        });
        CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), wide("frame").as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100, 100, 600, 300, null_mut(), null_mut(), instance, null())
    };
    unsafe { SetForegroundWindow(window) };
    let mut face = Face {
        menu: vec![
            Item::Choice { id: 1, text: "Open LANlah".into(), is_on: None, is_usable: true },
            Item::Choice { id: 2, text: "Quit".into(), is_on: None, is_usable: true },
        ],
        ..Face::default()
    };
    let mut tray = Tray::show(face.clone(), |_| ()).unwrap();
    let hidden = unsafe { FindWindowW(wide("LANlah tray").as_ptr(), null()) };
    println!("{:<8}{:<10}{:<24}{:<24}{:<24}", "system", "LANlah", "title bar", "its menu", "menu of the icon");
    for (is_system_dark, name) in [
        (false, "System"), (false, "Dark"), (false, "Light"),
        (true, "Dark"), (true, "System"), (true, "Light"), (false, "System"),
    ] {
        let shade = Shade {
            is_dark: name == "Dark" || name == "System" && is_system_dark,
            is_usual: name == "System",
        };
        shade.dye(&Window(window));
        face.shade = shade;
        tray.change(face.clone());
        // The system changes afterwards, which must not matter unless it should be followed.
        system(is_system_dark);
        pump(900);
        if name == "System" {
            shade.dye(&Window(window));
        }
        unsafe { SetForegroundWindow(window) };
        pump(400);
        let bar = color(400, 116);
        let watcher = watch(window as isize);
        unsafe { PostMessageW(window, WM_SYSCOMMAND, SC_KEYMENU as usize, ' ' as isize) };
        pump(2500);
        let own = watcher.join().unwrap();
        unsafe { SetCursorPos(900, 500) };
        let watcher = watch(hidden as isize);
        unsafe { PostMessageW(hidden, WM_APP + 2, 0, WM_CONTEXTMENU as LPARAM) };
        pump(2500);
        let icon = watcher.join().unwrap();
        println!("{:<8}{name:<10}{bar:<24}{own:<24}{icon:<24}", if is_system_dark { "dark" } else { "light" });
    }
    drop(tray);
}
