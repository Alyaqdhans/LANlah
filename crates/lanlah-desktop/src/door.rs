//! How a second start of a client finds the first one.
//!
//! Only one client can use a data folder at a time. Whoever starts another one wants to see
//! the window of the one that is running, so the second one knocks at its door and leaves.
//! It can also ask the first one to quit, or to open a file.
//! The door is a named pipe on Windows and a socket everywhere else, and its name depends on
//! the data folder.
//!
//! Next to it, there is a [`Hatch`] for other programs. It is only open if the user wants that,
//! and what is said there is not decided here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::Token;

/// How long a conversation at the door takes at most.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long it takes until the door is tried again that cannot be opened, at first and at most.
const SOON: Duration = Duration::from_millis(50);
const LATER: Duration = Duration::from_secs(5);
/// The longest token that a desktop could have given to somebody.
const LONGEST: u64 = 4096;
/// What the one inside answers.
const HEARD: u8 = 1;
/// What stands behind the name of the hatch.
const HATCH: &str = "-programs";
/// Where it stands how the hatch is called, in the data folder. Nobody could work that out easily.
const NOTE: &str = "door.txt";
/// Asks the one inside to quit. No desktop gives away a token like that.
const QUIT: &str = "\u{1}quit";
/// Asks the one inside to open a file, whose path follows.
const OPEN: &str = "\u{1}open ";

/// Somebody is at the door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Knock {
    /// They want to see the window. The token allows LANlah to show it.
    Show(Token),
    /// They have opened a file that belongs to LANlah.
    Open(PathBuf),
    /// LANlah should quit, because somebody needs its data.
    Quit,
}

/// The same for the same folder, no matter which version of LANlah asks.
fn number(folder: &Path) -> u64 {
    let folder = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    // FNV-1a.
    let bytes = folder.as_os_str().as_encoded_bytes().iter();
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What the door for a folder is called, or something next to it.
fn name(folder: &Path, what: &str) -> String {
    format!("lanlah-{:016x}{what}", number(folder))
}

/// Where other programs on this computer come in.
#[derive(Debug)]
pub struct Hatch {
    door: system::Door,
    /// Says where it is, for as long as it is open.
    note: PathBuf,
}

/// The way to a program that has come in.
pub type Line = system::Line;

impl Hatch {
    /// Opens it for the client that keeps everything in this folder. Must be called within a
    /// Tokio runtime, and only by whoever has claimed the folder.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let name = name(folder, HATCH);
        let door = system::Door::open(&name)?;
        let note = folder.join(NOTE);
        std::fs::write(&note, format!("{}\n", system::place(&name).display()))?;
        Ok(Self { door, note })
    }

    /// The same, however long it takes until the system allows that.
    pub async fn open_soon(folder: &Path) -> Self {
        open_soon(|| Self::open(folder)).await
    }

    /// Waits until somebody comes in, and says which program that is, as far as the system knows.
    /// May be interrupted.
    ///
    /// # Errors
    ///
    /// Fails when the hatch cannot be used any more.
    pub async fn next(&mut self) -> io::Result<(Line, Option<PathBuf>)> {
        let line = self.door.next().await?;
        let program = system::who(&line);
        Ok((line, program))
    }
}

impl Drop for Hatch {
    fn drop(&mut self) {
        drop(std::fs::remove_file(&self.note));
    }
}

/// Comes in through the hatch of the client that keeps everything in this folder.
///
/// # Errors
///
/// Fails when it is closed, or if nobody is there.
pub fn come_in(folder: &Path) -> io::Result<impl io::Read + io::Write + Send + 'static> {
    system::reach(&name(folder, HATCH))
}

/// Hears what somebody at the door wants, and tells them that they were heard.
async fn listen(mut stream: impl AsyncReadExt + AsyncWriteExt + Unpin) -> io::Result<Knock> {
    let length = stream.read_u16().await?;
    let mut token = Vec::new();
    let mut words = (&mut stream).take(u64::from(length).min(LONGEST));
    words.read_to_end(&mut token).await?;
    stream.write_u8(HEARD).await?;
    stream.flush().await?;
    let token = String::from_utf8(token).ok();
    let token = token.filter(|token| !token.is_empty());
    let path = token.as_ref().and_then(|token| token.strip_prefix(OPEN));
    Ok(match (path, token.as_deref()) {
        (Some(path), _) => Knock::Open(PathBuf::from(path)),
        (None, Some(QUIT)) => Knock::Quit,
        (None, _) => Knock::Show(token),
    })
}

/// Says what is wanted, and waits for the answer.
fn speak(mut stream: impl io::Read + io::Write, token: &str) -> io::Result<()> {
    let token = token.as_bytes();
    let length = u16::try_from(token.len()).unwrap_or(0);
    stream.write_all(&length.to_be_bytes())?;
    stream.write_all(&token[..usize::from(length)])?;
    stream.flush()?;
    let mut answer = [0];
    stream.read_exact(&mut answer)
}

/// The door of a client that is running.
#[derive(Debug)]
pub struct Door(system::Door);

impl Door {
    /// Opens the door of the client that keeps everything in this folder. Must be called
    /// within a Tokio runtime, and only by whoever has claimed the folder.
    ///
    /// # Errors
    ///
    /// Fails when the system does not allow it.
    pub fn open(folder: &Path) -> io::Result<Self> {
        system::Door::open(&name(folder, "")).map(Self)
    }

    /// The same, however long it takes until the system allows that.
    pub async fn open_soon(folder: &Path) -> Self {
        open_soon(|| Self::open(folder)).await
    }

    /// Waits until somebody knocks. May be interrupted.
    ///
    /// # Errors
    ///
    /// Fails when the door cannot be used any more.
    pub async fn knocked(&mut self) -> io::Result<Knock> {
        loop {
            let stream = self.0.next().await?;
            match tokio::time::timeout(PATIENCE, listen(stream)).await {
                Ok(Ok(knock)) => return Ok(knock),
                // They have left without saying anything.
                Ok(Err(error)) => tracing::debug!(%error, "somebody was at the door"),
                Err(_too_slow) => {}
            }
        }
    }
}

/// Opens something as soon as that is possible. Whoever goes on after another client may come while
/// that one is still leaving, and then the system refuses.
async fn open_soon<T>(open: impl Fn() -> io::Result<T>) -> T {
    let mut pause = SOON;
    loop {
        match open() {
            Ok(opened) => return opened,
            Err(error) if pause < LATER => tracing::debug!(%error, "the door is still in use"),
            Err(error) => tracing::warn!(%error, "nobody can knock yet"),
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LATER);
    }
}

/// Asks the client that keeps everything in this folder to show its window.
///
/// # Errors
///
/// Fails when nobody opens, for instance because it is just about to quit.
pub fn knock(folder: &Path) -> io::Result<()> {
    say(folder, crate::activation::token().unwrap_or_default())
}

/// Asks the client that keeps everything in this folder to open a file, by its whole path, or a
/// link.
///
/// # Errors
///
/// Fails when nobody opens, or if it is no text.
pub fn hand_over(folder: &Path, what: &Path) -> io::Result<()> {
    let what = what.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    say(folder, format!("{OPEN}{what}"))
}

/// Asks the client that keeps everything in this folder to quit. That takes a moment after it
/// has heard that.
///
/// # Errors
///
/// Fails when nobody opens.
pub fn ask_to_quit(folder: &Path) -> io::Result<()> {
    say(folder, QUIT.to_owned())
}

/// Says something at the door, and waits until somebody has heard that.
fn say(folder: &Path, token: String) -> io::Result<()> {
    let name = name(folder, "");
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let spoken = system::reach(&name).and_then(|stream| speak(stream, &token));
        // Nobody waits any more if that has taken too long.
        drop(done.send(spoken));
    });
    let answer = wait.recv_timeout(PATIENCE);
    answer.unwrap_or_else(|_too_slow| Err(io::ErrorKind::TimedOut.into()))
}

#[cfg(windows)]
mod system {
    use std::ffi::OsString;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::PathBuf;
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_PIPE_BUSY};
    use windows_sys::Win32::System::Pipes::{
        GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    /// Somebody else may be at the door for a moment.
    const TRIES: usize = 20;
    /// Longest path of a program, in units of 16 bits.
    const PATH: usize = 1024;

    pub(super) type Line = NamedPipeServer;

    pub(super) fn place(name: &str) -> PathBuf {
        PathBuf::from(format!(r"\\.\pipe\{name}"))
    }

    /// The program at the other end.
    pub(super) fn who(line: &Line) -> Option<PathBuf> {
        let mut process = 0;
        let mut path = [0; PATH];
        let mut length = PATH as u32;
        // SAFETY: The handle of the pipe is open, everything that is written has a place with the
        // size that is given, and the handle of the process is closed again.
        let is_known = unsafe {
            if GetNamedPipeClientProcessId(line.as_raw_handle(), &raw mut process) == 0 {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            if process.is_null() {
                return None;
            }
            let place = path.as_mut_ptr();
            let done = QueryFullProcessImageNameW(process, 0, place, &raw mut length);
            CloseHandle(process);
            done != 0
        };
        let path = path.get(..length as usize).filter(|_| is_known)?;
        Some(OsString::from_wide(path).into())
    }

    fn options() -> ServerOptions {
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);
        options
    }

    #[derive(Debug)]
    pub(super) struct Door {
        name: PathBuf,
        next: NamedPipeServer,
    }

    impl Door {
        pub(super) fn open(name: &str) -> io::Result<Self> {
            let name = place(name);
            let next = options().first_pipe_instance(true).create(&name)?;
            Ok(Self { name, next })
        }

        pub(super) async fn next(&mut self) -> io::Result<Line> {
            self.next.connect().await?;
            // The next one can come while this one is being heard.
            let next = options().create(&self.name)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }

    pub(super) fn reach(name: &str) -> io::Result<File> {
        let name = place(name);
        let mut tries = 0;
        let pipe = loop {
            match OpenOptions::new().read(true).write(true).open(&name) {
                Err(error)
                    if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < TRIES =>
                {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(50));
                }
                result => break result?,
            }
        };
        let mut process = 0;
        // SAFETY: The handle is open, and the number has a place to go. The user has just
        // started this program, so it may let somebody else come to the front.
        unsafe {
            if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &raw mut process) != 0 {
                AllowSetForegroundWindow(process);
            }
        }
        Ok(pipe)
    }
}

#[cfg(unix)]
mod system {
    use std::fs::{self, Permissions};
    use std::io;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::os::unix::net::UnixStream as Stream;
    use std::path::{Path, PathBuf};

    use tokio::net::{UnixListener, UnixStream};

    /// A folder for things that only matter while the user is logged in. The path of a socket
    /// has to be short.
    pub(super) fn place(name: &str) -> PathBuf {
        let own = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let folder = own.filter(|folder| folder.is_absolute());
        let folder = folder.unwrap_or_else(std::env::temp_dir);
        folder.join(format!("{name}.sock"))
    }

    pub(super) type Line = UnixStream;

    /// The program at the other end.
    pub(super) fn who(line: &Line) -> Option<PathBuf> {
        let process = line.peer_cred().ok()?.pid()?;
        #[cfg(target_os = "linux")]
        return fs::read_link(format!("/proc/{process}/exe")).ok();
        #[cfg(target_os = "macos")]
        {
            use std::ffi::OsString;
            use std::os::unix::ffi::OsStringExt;

            let mut path = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
            // SAFETY: There is as much room as is said.
            let length =
                unsafe { libc::proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
            path.truncate(usize::try_from(length).ok().filter(|length| *length > 0)?);
            Some(OsString::from_vec(path).into())
        }
    }

    #[derive(Debug)]
    pub(super) struct Door {
        place: PathBuf,
        listener: UnixListener,
        /// Tells this socket from another one in the same place.
        number: Option<(u64, u64)>,
    }

    /// Which file is in this place.
    fn number(place: &Path) -> Option<(u64, u64)> {
        let about = fs::symlink_metadata(place).ok()?;
        Some((about.dev(), about.ino()))
    }

    impl Door {
        pub(super) fn open(name: &str) -> io::Result<Self> {
            let place = place(name);
            // A client that has crashed leaves it behind.
            match fs::remove_file(&place) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            let listener = UnixListener::bind(&place)?;
            fs::set_permissions(&place, Permissions::from_mode(0o600))?;
            let number = number(&place);
            Ok(Self {
                place,
                listener,
                number,
            })
        }

        pub(super) async fn next(&mut self) -> io::Result<Line> {
            Ok(self.listener.accept().await?.0)
        }
    }

    impl Drop for Door {
        fn drop(&mut self) {
            // The next client may have put its own there already.
            if self.number.is_some() && number(&self.place) == self.number {
                drop(fs::remove_file(&self.place));
            }
        }
    }

    pub(super) fn reach(name: &str) -> io::Result<Stream> {
        Stream::connect(place(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    async fn whoever_knocks_is_heard() {
        let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut door = Door::open(one.path()).unwrap();
        // Nobody lives there.
        let folder = other.path().to_owned();
        let nobody = tokio::task::spawn_blocking(move || knock(&folder));
        nobody.await.unwrap().unwrap_err();
        for _ in 0..3 {
            let folder = one.path().to_owned();
            let knocking = tokio::task::spawn_blocking(move || knock(&folder));
            assert_ne!(door.knocked().await.unwrap(), Knock::Quit);
            knocking.await.unwrap().unwrap();
        }
        let folder = one.path().to_owned();
        let asking = tokio::task::spawn_blocking(move || ask_to_quit(&folder));
        assert_eq!(door.knocked().await.unwrap(), Knock::Quit);
        asking.await.unwrap().unwrap();
        let folder = one.path().to_owned();
        let file = folder.join("نرد.lanlah");
        let opening = {
            let file = file.clone();
            tokio::task::spawn_blocking(move || hand_over(&folder, &file))
        };
        assert_eq!(door.knocked().await.unwrap(), Knock::Open(file));
        opening.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_next_client_is_heard_although_the_last_one_takes_its_time() {
        let home = tempfile::tempdir().unwrap();
        let before = Door::open(home.path()).unwrap();
        // This is why a client that had restarted itself did not hear anybody.
        #[cfg(windows)]
        Door::open(home.path()).unwrap_err();
        let folder = home.path().to_owned();
        let opening = tokio::spawn(async move { Door::open_soon(&folder).await });
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(before);
        let mut door = opening.await.unwrap();
        let folder = home.path().to_owned();
        let knocking = tokio::task::spawn_blocking(move || knock(&folder));
        let heard = tokio::time::timeout(PATIENCE, door.knocked()).await;
        assert!(matches!(heard.unwrap().unwrap(), Knock::Show(_)));
        knocking.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn other_programs_have_a_hatch_of_their_own() {
        use std::io::{Read, Write};

        let home = tempfile::tempdir().unwrap();
        let folder = home.path().to_owned();
        let closed = tokio::task::spawn_blocking({
            let folder = folder.clone();
            move || come_in(&folder).is_err()
        });
        assert!(closed.await.unwrap());
        let _door = Door::open(home.path()).unwrap();
        let mut hatch = Hatch::open(home.path()).unwrap();
        // Whoever is no LANlah reads where it is.
        let note = home.path().join(NOTE);
        let address = std::fs::read_to_string(&note).unwrap();
        assert_eq!(
            Path::new(address.trim()),
            system::place(&name(home.path(), HATCH))
        );
        let coming = tokio::task::spawn_blocking(move || {
            let mut line = come_in(&folder).unwrap();
            line.write_all(b"hello").unwrap();
            let mut answer = [0; 2];
            line.read_exact(&mut answer).unwrap();
            answer
        });
        let (mut line, program) = hatch.next().await.unwrap();
        // This is this test itself.
        let own = std::env::current_exe().unwrap();
        assert_eq!(program.unwrap().file_name(), own.file_name());
        let mut heard = [0; 5];
        line.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"hello");
        line.write_all(b"hi").await.unwrap();
        line.flush().await.unwrap();
        assert_eq!(&coming.await.unwrap(), b"hi");
        drop(hatch);
        assert!(!note.exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn somebody_who_says_nothing_does_not_block_the_door() {
        let home = tempfile::tempdir().unwrap();
        let mut door = Door::open(home.path()).unwrap();
        let name = name(home.path(), "");
        let silent = tokio::task::spawn_blocking(move || drop(system::reach(&name).unwrap()));
        let folder = home.path().to_owned();
        let knocking = tokio::task::spawn_blocking(move || {
            std::thread::sleep(Duration::from_millis(100));
            knock(&folder)
        });
        door.knocked().await.unwrap();
        silent.await.unwrap();
        knocking.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn a_token_survives_the_way() {
        let (inside, outside) = tokio::io::duplex(8192);
        let speaking = tokio::task::spawn_blocking(move || {
            speak(tokio_util_sync(outside), "gnome-shell/LANlah/1234")
        });
        let knock = listen(inside).await.unwrap();
        let token = Some("gnome-shell/LANlah/1234".to_owned());
        assert_eq!(knock, Knock::Show(token));
        speaking.await.unwrap().unwrap();
    }

    /// Lets something asynchronous be used by a thread that waits.
    fn tokio_util_sync(stream: tokio::io::DuplexStream) -> impl io::Read + io::Write {
        struct Waiting(tokio::io::DuplexStream, tokio::runtime::Handle);
        impl io::Read for Waiting {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.1.block_on(self.0.read(buf))
            }
        }
        impl io::Write for Waiting {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.1.block_on(self.0.write(buf))
            }
            fn flush(&mut self) -> io::Result<()> {
                self.1.block_on(self.0.flush())
            }
        }
        Waiting(stream, tokio::runtime::Handle::current())
    }
}
