//! When it is time to go.
//!
//! The user signs out, or an installer needs the files of LANlah. The system says so before it
//! ends a program, which is the last chance to say goodbye to everybody. Windows tells it to
//! windows, so there is one for it that nobody sees, and other systems send a signal.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::sync::Arc;

type Asked = Arc<dyn Fn() + Send + Sync>;

/// Listens for as long as it exists. Windows waits for a few seconds until it is gone, so it
/// has to outlive everything that is worth waiting for.
pub struct Curfew(
    #[cfg_attr(
        not(all(test, windows)),
        expect(dead_code, reason = "it only has to exist")
    )]
    system::Curfew,
);

impl fmt::Debug for Curfew {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Curfew").finish_non_exhaustive()
    }
}

impl Curfew {
    /// Calls `asked` from any thread when it is time to go. That can happen at any time, so this
    /// should be there before anything that takes long.
    ///
    /// # Errors
    ///
    /// Fails when the system does not tell anybody.
    pub fn new(asked: impl Fn() + Send + Sync + 'static) -> io::Result<Self> {
        system::Curfew::new(Arc::new(asked)).map(Self)
    }
}

/// Lets an installer start this program again with these arguments, once it has replaced it.
/// Only Windows has a way to do that.
pub fn come_back(arguments: &[OsString]) {
    system::come_back(arguments);
}

#[cfg(windows)]
mod system {
    use std::ffi::OsString;
    use std::io;
    use std::ptr::{null, null_mut};
    use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Recovery::{
        RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT, RegisterApplicationRestart,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
        GetMessageW, GetWindowLongPtrW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
        SetWindowLongPtrW, WM_APP, WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_QUERYENDSESSION,
        WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    use super::Asked;
    use crate::autostart::command;
    use crate::registry::wide;

    /// Nobody listens any more.
    const OVER: u32 = WM_APP + 1;
    /// Windows gives up after five seconds.
    const PATIENCE: Duration = Duration::from_millis(4500);

    /// What the window knows.
    struct Inside {
        asked: Asked,
        is_over: Mutex<bool>,
        over: Condvar,
    }

    impl Inside {
        /// Waits until everything is done, because Windows ends the program right after that.
        fn linger(&self) {
            let is_over = self.is_over.lock().unwrap_or_else(PoisonError::into_inner);
            let waited = self
                .over
                .wait_timeout_while(is_over, PATIENCE, |is_over| !*is_over);
            // Whoever is too slow has to go anyway.
            drop(waited);
        }
    }

    /// Handles everything that Windows tells the window.
    unsafe extern "system" fn handle(
        window: HWND,
        message: u32,
        wide_parameter: WPARAM,
        parameter: LPARAM,
    ) -> LRESULT {
        // SAFETY: The pointer is set right after the window was made and is valid until it is
        // gone. Until then it is zero.
        let inside =
            unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Inside).as_ref() };
        match (message, inside) {
            // Others may still say no, so nothing happens yet.
            (WM_QUERYENDSESSION, _) => return 1,
            (WM_ENDSESSION, Some(inside)) if wide_parameter != 0 => {
                (inside.asked)();
                inside.linger();
            }
            (WM_CLOSE, Some(inside)) => (inside.asked)(),
            // SAFETY: The window belongs to this thread.
            (OVER, _) => unsafe {
                DestroyWindow(window);
            },
            // SAFETY: It ends the loop of this thread.
            (WM_DESTROY, _) => unsafe { PostQuitMessage(0) },
            // SAFETY: That is what everybody does with messages they do not know.
            _ => return unsafe { DefWindowProcW(window, message, wide_parameter, parameter) },
        }
        0
    }

    /// Opens the window. It has to be one of the usual ones, because those that are only for
    /// messages are not told.
    fn open(inside: &Inside) -> io::Result<HWND> {
        let class = wide("LANlah curfew");
        // SAFETY: All pointers are valid during the calls. The class may exist already, and
        // then it is the same.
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

    fn live(inside: &Inside, ready: &mpsc::Sender<io::Result<isize>>) {
        let opened = open(inside).map(|window| window as isize);
        let is_open = opened.is_ok();
        drop(ready.send(opened));
        let mut message = MSG::default();
        // SAFETY: The loop only ends when the window is gone.
        unsafe {
            while is_open && GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }

    pub(super) struct Curfew {
        pub(super) window: isize,
        inside: Arc<Inside>,
        thread: Option<JoinHandle<()>>,
    }

    impl Curfew {
        pub(super) fn new(asked: Asked) -> io::Result<Self> {
            let inside = Arc::new(Inside {
                asked,
                is_over: Mutex::default(),
                over: Condvar::new(),
            });
            let (ready, wait) = mpsc::channel();
            let own = Arc::clone(&inside);
            let thread = std::thread::Builder::new()
                .name("curfew".to_owned())
                .spawn(move || live(&own, &ready))?;
            let window = wait.recv().map_err(|_gone| io::ErrorKind::Other)??;
            Ok(Self {
                window,
                inside,
                thread: Some(thread),
            })
        }
    }

    impl Drop for Curfew {
        fn drop(&mut self) {
            let inside = &self.inside;
            *inside
                .is_over
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = true;
            inside.over.notify_all();
            // SAFETY: Nothing happens if the window is gone.
            unsafe { PostMessageW(self.window as HWND, OVER, 0, 0) };
            if let Some(thread) = self.thread.take() {
                drop(thread.join());
            }
        }
    }

    pub(super) fn come_back(arguments: &[OsString]) {
        let arguments = wide(&command(arguments));
        // After a crash or a start of the computer, that would be a surprise.
        let when = RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT;
        // SAFETY: The text ends with a zero, and Windows makes a copy of it.
        let code = unsafe { RegisterApplicationRestart(arguments.as_ptr(), when) };
        if code < 0 {
            let error = io::Error::from_raw_os_error(code);
            tracing::debug!(%error, "nobody starts LANlah again after an update");
        }
    }
}

#[cfg(unix)]
mod system {
    use std::ffi::OsString;
    use std::io;
    use std::thread::JoinHandle;

    use tokio::runtime::Builder;
    use tokio::signal::unix::{SignalKind, signal};
    use tokio::sync::oneshot;

    use super::Asked;

    pub(super) struct Curfew {
        /// The thread ends as soon as this is gone.
        alive: Option<oneshot::Sender<()>>,
        thread: Option<JoinHandle<()>>,
    }

    impl Curfew {
        pub(super) fn new(asked: Asked) -> io::Result<Self> {
            // Nobody else may have a runtime yet.
            let runtime = Builder::new_current_thread().enable_io().build()?;
            let (mut end, mut interrupt, mut hangup) = {
                let _entered = runtime.enter();
                (
                    signal(SignalKind::terminate())?,
                    signal(SignalKind::interrupt())?,
                    // The terminal in which it was started is gone.
                    signal(SignalKind::hangup())?,
                )
            };
            let (alive, mut over) = oneshot::channel::<()>();
            let listen = async move {
                loop {
                    tokio::select! {
                        Some(()) = end.recv() => asked(),
                        Some(()) = interrupt.recv() => asked(),
                        Some(()) = hangup.recv() => asked(),
                        _ = &mut over => break,
                    }
                }
            };
            let thread = std::thread::Builder::new()
                .name("curfew".to_owned())
                .spawn(move || runtime.block_on(listen))?;
            Ok(Self {
                alive: Some(alive),
                thread: Some(thread),
            })
        }
    }

    impl Drop for Curfew {
        fn drop(&mut self) {
            self.alive = None;
            if let Some(thread) = self.thread.take() {
                drop(thread.join());
            }
        }
    }

    pub(super) fn come_back(_arguments: &[OsString]) {}
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ENDSESSION_CLOSEAPP, SendMessageW, WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION,
    };

    use super::*;

    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn windows_waits_until_everything_is_said() {
        let (ask, asked) = mpsc::channel();
        let curfew = Curfew::new(move || ask.send(Instant::now()).unwrap()).unwrap();
        let window = curfew.0.window;
        let tell = move |message, is_true: bool| {
            // SAFETY: The window exists as long as the curfew does, and then nothing happens.
            unsafe {
                let why = ENDSESSION_CLOSEAPP as isize;
                SendMessageW(window as HWND, message, is_true.into(), why)
            }
        };
        assert_eq!(tell(WM_QUERYENDSESSION, false), 1);
        // Somebody else has said no.
        tell(WM_ENDSESSION, false);
        asked.try_recv().unwrap_err();
        tell(WM_CLOSE, false);
        asked.recv_timeout(LONG).unwrap();
        let system = std::thread::spawn(move || {
            tell(WM_ENDSESSION, true);
            Instant::now()
        });
        asked.recv_timeout(LONG).unwrap();
        // This is how long it takes to say goodbye.
        std::thread::sleep(Duration::from_millis(300));
        let gone = Instant::now();
        drop(curfew);
        let released = system.join().unwrap();
        assert!(released >= gone && released < gone + Duration::from_secs(2));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_signal_is_heard() {
        let (ask, asked) = mpsc::channel();
        let curfew = Curfew::new(move || ask.send(()).unwrap()).unwrap();
        for _ in 0..2 {
            // SAFETY: Somebody listens to this signal, so it does not end this program.
            unsafe { libc::raise(libc::SIGTERM) };
            asked.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        // Nobody can be asked any more.
        drop(curfew);
        asked.recv_timeout(Duration::from_secs(5)).unwrap_err();
    }
}
