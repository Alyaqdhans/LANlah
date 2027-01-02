//! Where projectors run.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
#[cfg(windows)]
use std::sync::atomic::AtomicBool;
#[cfg(any(windows, test))]
use std::sync::atomic::Ordering;
use std::thread;

use crate::projector;
use crate::walls::{self, Walls};

/// Where projectors run.
#[derive(Clone, Debug, Default)]
pub enum Booth {
    /// In a process of their own. The program has to call [`project`](crate::project) when it is
    /// started with these words.
    Process {
        /// The program, which is usually this one.
        program: PathBuf,
        /// What it is started with.
        words: Vec<OsString>,
    },
    /// In this process. That is only good for tests, because a film could break everything then.
    #[default]
    Here,
    /// The same, but the first one breaks after it has said so many bytes.
    #[cfg(test)]
    Fragile(std::sync::Arc<std::sync::atomic::AtomicU64>),
}

/// Breaks after so many bytes.
#[cfg(test)]
struct Fragile(io::PipeWriter, u64);

#[cfg(test)]
impl Write for Fragile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.1 == 0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = self.0.write(&buf[..buf.len().min(self.1 as usize)])?;
        self.1 -= count as u64;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// A projector that runs until this is dropped.
pub(crate) struct Projection {
    pub(crate) orders: Box<dyn Write + Send>,
    pub(crate) news: Box<dyn Read + Send>,
    pub(crate) watchman: Watchman,
    pub(crate) walls: Walls,
}

/// Ends the process of a projector when nobody needs it any more.
#[derive(Debug)]
pub(crate) enum Watchman {
    /// There is no process.
    Idle,
    Child(Child),
    /// One that was started behind walls.
    #[cfg(windows)]
    Inmate(#[expect(dead_code, reason = "it ends together with this")] walls::Inmate),
}

impl Drop for Watchman {
    fn drop(&mut self) {
        if let Self::Child(child) = self {
            // It may have ended by itself. Without waiting for it, something would stay of it.
            drop(child.kill());
            drop(child.wait());
        }
    }
}

impl Booth {
    /// Starts a projector, and waits until it is ready. If it `is_patient`, everything else on this
    /// computer goes first.
    pub(crate) fn start(&self, is_patient: bool) -> io::Result<Projection> {
        let Self::Process { program, words } = self else {
            let (from, orders) = io::pipe()?;
            let (news, to) = io::pipe()?;
            let name = "projector".to_owned();
            #[cfg(test)]
            let to = Fragile(
                to,
                match self {
                    Self::Fragile(left) => left.swap(u64::MAX, Ordering::Relaxed),
                    _ => u64::MAX,
                },
            );
            thread::Builder::new()
                .name(name)
                .spawn(move || projector::run(from, to))?;
            return Ok(Projection {
                orders: Box::new(orders),
                news: Box::new(news),
                watchman: Watchman::Idle,
                walls: Walls::default(),
            });
        };
        #[cfg(windows)]
        if let Some(projection) = behind_walls(program, words, is_patient) {
            return Ok(projection);
        }
        let projection = plainly(program, words, is_patient)?;
        if projection.walls != Walls::ALL {
            tracing::warn!(walls = ?projection.walls, "a film is opened with more rights than it needs");
        }
        Ok(projection)
    }
}

/// Starts it with as few rights as possible. Returns nothing if that is not possible here, for
/// example because a company does not allow it.
#[cfg(windows)]
fn behind_walls(program: &Path, words: &[OsString], is_patient: bool) -> Option<Projection> {
    static IS_POSSIBLE: AtomicBool = AtomicBool::new(true);
    if !IS_POSSIBLE.load(Ordering::Relaxed) {
        return None;
    }
    let started = walls::start(program, words, is_patient);
    let started = started.and_then(|(orders, mut news, inmate)| {
        Ok(Projection {
            walls: walls::greet(&mut news)?,
            orders: Box::new(orders),
            news: Box::new(news),
            watchman: Watchman::Inmate(inmate),
        })
    });
    if let Err(error) = &started {
        tracing::warn!(%error, "no film can be opened behind walls");
        IS_POSSIBLE.store(false, Ordering::Relaxed);
    }
    started.ok()
}

/// Starts it like any other program. Where that is possible, it builds its walls by itself.
fn plainly(program: &Path, words: &[OsString], is_patient: bool) -> io::Result<Projection> {
    let mut command = Command::new(program);
    command
        .args(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL: u32 = 0x4000;
        command.creation_flags(CREATE_NO_WINDOW | if is_patient { BELOW_NORMAL } else { 0 });
    }
    #[cfg(unix)]
    if is_patient {
        use std::os::unix::process::CommandExt;

        // SAFETY: This is one of the few functions that may be called between both halves of
        // starting a process. It makes no difference if it fails.
        unsafe {
            command.pre_exec(|| {
                libc::setpriority(libc::PRIO_PROCESS, 0, 10);
                Ok(())
            });
        }
    }
    let mut child = command.spawn()?;
    let (orders, news) = (child.stdin.take(), child.stdout.take());
    // If it does not say anything, it ends here.
    let watchman = Watchman::Child(child);
    let Some((orders, mut news)) = orders.zip(news) else {
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    Ok(Projection {
        walls: walls::greet(&mut news)?,
        orders: Box::new(orders),
        news: Box::new(news),
        watchman,
    })
}
