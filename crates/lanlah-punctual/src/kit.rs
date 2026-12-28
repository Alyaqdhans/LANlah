//! Asks `RealtimeKit` to let threads go first.
//!
//! On Linux, only an administrator may do that, but nearly every desktop has this service, which
//! does it for whoever sits in front of the computer. Sound servers use it as well.

use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use tokio::runtime::Builder;
use zbus::{Connection, proxy};

#[proxy(
    interface = "org.freedesktop.RealtimeKit1",
    default_service = "org.freedesktop.RealtimeKit1",
    default_path = "/org/freedesktop/RealtimeKit1"
)]
trait RealtimeKit {
    #[zbus(name = "MakeThreadHighPriorityWithPID")]
    fn make_thread_high_priority(
        &self,
        process: u64,
        thread: u64,
        niceness: i32,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    fn min_nice_level(&self) -> zbus::Result<i32>;
}

/// A thread, and how nice it should be to others.
type Wish = (u64, i32);

/// Asks for the current thread. That takes a moment, so somebody else does it.
pub(crate) fn ask(niceness: i32) {
    static CLERK: OnceLock<Option<Sender<Wish>>> = OnceLock::new();
    let clerk = CLERK.get_or_init(|| {
        let (sender, wishes) = mpsc::channel();
        let clerk = thread::Builder::new().name("turns".to_owned());
        clerk.spawn(move || work(&wishes)).ok()?;
        Some(sender)
    });
    // SAFETY: A plain call.
    let thread = unsafe { libc::gettid() };
    if let Some(clerk) = clerk {
        // Whoever does not get an answer goes on as before.
        let _ = clerk.send((thread.unsigned_abs().into(), niceness));
    }
}

fn work(wishes: &Receiver<Wish>) {
    let result = Builder::new_current_thread().enable_io().build();
    let result = result.map_err(zbus::Error::from).and_then(|runtime| {
        let kit = runtime.block_on(async {
            let connection = Connection::system().await?;
            RealtimeKitProxy::new(&connection).await
        })?;
        let least = runtime.block_on(kit.min_nice_level())?;
        while let Ok((thread, niceness)) = wishes.recv() {
            let process = u64::from(std::process::id());
            let niceness = niceness.max(least);
            let answer = kit.make_thread_high_priority(process, thread, niceness);
            if let Err(error) = runtime.block_on(answer) {
                tracing::debug!(%error, thread, "a thread keeps its turn");
            }
        }
        Ok(())
    });
    if let Err(error) = result {
        tracing::debug!(%error, "nobody lets threads go first");
    }
}
