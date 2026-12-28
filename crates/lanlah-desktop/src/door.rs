//! How a second start of a client finds the first one.
//!
//! Only one client can use a data folder at a time. Whoever starts another one wants to see
//! the window of the one that is running, so the second one knocks at its door and leaves.
//! It can also ask the first one to quit.
//! The door is a named pipe on Windows and a socket everywhere else, and its name depends on
//! the data folder.

use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::Token;

/// How long a conversation at the door takes at most.
const PATIENCE: Duration = Duration::from_secs(3);
/// The longest token that a desktop could have given to somebody.
const LONGEST: u64 = 4096;
/// What the one inside answers.
const HEARD: u8 = 1;
/// Asks the one inside to quit. No desktop gives away a token like that.
const QUIT: &str = "\u{1}quit";

/// Somebody is at the door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Knock {
    /// They want to see the window. The token allows LANlah to show it.
    Show(Token),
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

/// Hears what somebody at the door wants, and tells them that they were heard.
async fn listen(mut stream: impl AsyncReadExt + AsyncWriteExt + Unpin) -> io::Result<Knock> {
    let length = stream.read_u16().await?;
    let mut token = Vec::new();
    let mut words = (&mut stream).take(u64::from(length).min(LONGEST));
    words.read_to_end(&mut token).await?;
    stream.write_u8(HEARD).await?;
    stream.flush().await?;
    let token = String::from_utf8(token).ok();
    Ok(match token.filter(|token| !token.is_empty()) {
        Some(token) if token == QUIT => Knock::Quit,
        token => Knock::Show(token),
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
        system::Door::open(number(folder)).map(Self)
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

/// Asks the client that keeps everything in this folder to show its window.
///
/// # Errors
///
/// Fails when nobody opens, for instance because it is just about to quit.
pub fn knock(folder: &Path) -> io::Result<()> {
    // Desktops give this to whatever the user starts.
    let token =
        std::env::var("XDG_ACTIVATION_TOKEN").or_else(|_| std::env::var("DESKTOP_STARTUP_ID"));
    say(folder, token.unwrap_or_default())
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
    let number = number(folder);
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let spoken = system::reach(number).and_then(|stream| speak(stream, &token));
        // Nobody waits any more if that has taken too long.
        drop(done.send(spoken));
    });
    let answer = wait.recv_timeout(PATIENCE);
    answer.unwrap_or_else(|_too_slow| Err(io::ErrorKind::TimedOut.into()))
}

#[cfg(windows)]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

    /// Somebody else may be at the door for a moment.
    const TRIES: usize = 20;

    fn name(number: u64) -> String {
        format!(r"\\.\pipe\lanlah-{number:016x}")
    }

    fn options() -> ServerOptions {
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);
        options
    }

    #[derive(Debug)]
    pub(super) struct Door {
        name: String,
        next: NamedPipeServer,
    }

    impl Door {
        pub(super) fn open(number: u64) -> io::Result<Self> {
            let name = name(number);
            let next = options().first_pipe_instance(true).create(&name)?;
            Ok(Self { name, next })
        }

        pub(super) async fn next(&mut self) -> io::Result<NamedPipeServer> {
            self.next.connect().await?;
            // The next one can come while this one is being heard.
            let next = options().create(&self.name)?;
            Ok(std::mem::replace(&mut self.next, next))
        }
    }

    pub(super) fn reach(number: u64) -> io::Result<File> {
        let name = name(number);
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
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream as Stream;
    use std::path::PathBuf;

    use tokio::net::{UnixListener, UnixStream};

    /// A folder for things that only matter while the user is logged in. The path of a socket
    /// has to be short.
    fn place(number: u64) -> PathBuf {
        let own = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let folder = own.filter(|folder| folder.is_absolute());
        let folder = folder.unwrap_or_else(std::env::temp_dir);
        folder.join(format!("lanlah-{number:016x}.sock"))
    }

    #[derive(Debug)]
    pub(super) struct Door {
        place: PathBuf,
        listener: UnixListener,
    }

    impl Door {
        pub(super) fn open(number: u64) -> io::Result<Self> {
            let place = place(number);
            // A client that has crashed leaves it behind.
            match fs::remove_file(&place) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            let listener = UnixListener::bind(&place)?;
            fs::set_permissions(&place, Permissions::from_mode(0o600))?;
            Ok(Self { place, listener })
        }

        pub(super) async fn next(&mut self) -> io::Result<UnixStream> {
            Ok(self.listener.accept().await?.0)
        }
    }

    impl Drop for Door {
        fn drop(&mut self) {
            drop(fs::remove_file(&self.place));
        }
    }

    pub(super) fn reach(number: u64) -> io::Result<Stream> {
        Stream::connect(place(number))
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
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn somebody_who_says_nothing_does_not_block_the_door() {
        let home = tempfile::tempdir().unwrap();
        let mut door = Door::open(home.path()).unwrap();
        let number = number(home.path());
        let silent = tokio::task::spawn_blocking(move || drop(system::reach(number).unwrap()));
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
