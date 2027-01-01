//! Where projectors run.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;

use crate::projector;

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
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.1 == 0 {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = self.0.write(&bytes[..bytes.len().min(self.1 as usize)])?;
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
}

/// Ends the process of a projector when nobody needs it any more.
#[derive(Debug)]
pub(crate) struct Watchman(Option<Child>);

impl Drop for Watchman {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            // It may have ended by itself. Without waiting for it, something would stay of it.
            drop(child.kill());
            drop(child.wait());
        }
    }
}

impl Booth {
    /// Starts a projector. If it `is_patient`, everything else on this computer goes first.
    pub(crate) fn start(&self, is_patient: bool) -> io::Result<Projection> {
        let Self::Process { program, words } = self else {
            let (from, orders) = io::pipe()?;
            let (news, to) = io::pipe()?;
            let name = "projector".to_owned();
            #[cfg(test)]
            let to = Fragile(
                to,
                match self {
                    Self::Fragile(left) => {
                        left.swap(u64::MAX, std::sync::atomic::Ordering::Relaxed)
                    }
                    _ => u64::MAX,
                },
            );
            thread::Builder::new()
                .name(name)
                .spawn(move || projector::run(from, to))?;
            return Ok(Projection {
                orders: Box::new(orders),
                news: Box::new(news),
                watchman: Watchman(None),
            });
        };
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
        let watchman = Watchman(Some(child));
        match orders.zip(news) {
            Some((orders, news)) => Ok(Projection {
                orders: Box::new(orders),
                news: Box::new(news),
                watchman,
            }),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}
