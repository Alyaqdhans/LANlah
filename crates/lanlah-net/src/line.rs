//! The line on which everything leaves this computer.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use tokio::task::JoinSet;

use crate::Link;
use crate::flow::{LABEL, LEAN, PARCEL, Pacer, Probe, Urgency};

/// What a stream says that only shows how long it takes. Nobody looks at the rest of it.
pub(crate) const FILLER: &[u8] = &[0];
/// Below everything that somebody waits for.
const PRIORITY: i32 = -1000;
/// How long a block may take. Behind a line that needs longer, there is no room for pictures.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Files have the line for themselves when nothing else was sent for so long.
const QUIET: Duration = Duration::from_secs(2);
/// Bytes that IP, UDP and QUIC need for every packet.
const AROUND: usize = 60;

/// The line on which everything leaves this computer. All connections share it, except for those
/// to people nearby.
///
/// Once it is known how much fits through it, everything large leaves at a common pace, so that
/// voices never have to wait for it. Until then, every connection finds its own.
#[derive(Debug, Default)]
pub struct Line(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    pacer: Option<Pacer>,
    /// Bytes per second that were measured, and that the user allows.
    known: Option<f64>,
    limit: Option<f64>,
    /// When a picture was sent at last.
    used: Option<Instant>,
}

impl State {
    /// Changes the pace after something new is known.
    fn update(&mut self) {
        let known = self.known.map_or(f64::INFINITY, |known| LEAN * known);
        let pace = known.min(self.limit.unwrap_or(f64::INFINITY));
        if pace.is_infinite() {
            self.pacer = None;
        } else if let Some(pacer) = &mut self.pacer {
            pacer.set(pace);
        } else {
            self.pacer = Some(Pacer::new(Instant::now(), pace));
        }
    }
}

impl Line {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in how many bytes per second can leave, or that nobody knows.
    pub fn set_known(&self, known: Option<f64>) {
        let mut state = self.state();
        state.known = known;
        state.update();
    }

    /// Sends no more than so many bytes per second from now on, no matter to whom. Voices are
    /// not held back, but they count.
    pub fn set_limit(&self, limit: Option<f64>) {
        let mut state = self.state();
        state.limit = limit;
        state.update();
    }

    /// How many packets of this size a connection may send now that has been waiting for its turn
    /// `since` then, or how long it has to wait until it should ask again. It `is_near` when it
    /// does not need the line.
    pub(crate) fn turn(
        &self,
        now: Instant,
        who: usize,
        is_near: bool,
        since: Instant,
        size: usize,
        urgency: Urgency,
    ) -> Result<usize, Duration> {
        let mut state = self.state();
        let is_limited = state.limit.is_some();
        if urgency == Urgency::Urgent {
            state.used = Some(now);
        }
        let is_quiet = |used| now.saturating_duration_since(used) > QUIET;
        let is_free = urgency == Urgency::Patient && state.used.is_none_or(is_quiet);
        let is_free = !is_limited && (is_near || is_free);
        let Some(pacer) = state.pacer.as_mut().filter(|_| !is_free) else {
            return Ok(usize::MAX);
        };
        match pacer.packets(now, who, (urgency, since), size) {
            0 => Err(pacer.pause(size)),
            packets => Ok(packets),
        }
    }

    /// Nothing of a connection waits for its turn any more.
    pub(crate) fn leave(&self, who: usize) {
        if let Some(pacer) = &mut self.state().pacer {
            pacer.leave(who);
        }
    }

    /// Notes that something leaves that needs so many packets.
    pub(crate) fn spend(&self, is_near: bool, bytes: usize, packets: usize) {
        let mut state = self.state();
        let is_free = is_near && state.limit.is_none();
        if let Some(pacer) = state.pacer.as_mut().filter(|_| !is_free) {
            pacer.spend(bytes + packets * AROUND);
        }
    }
}

/// Finds out how many bytes per second can leave this computer, by sending a little to all of
/// these people at once. Nobody else notices. Returns nothing if hardly anything arrives.
pub async fn measure(links: &[Link], mut probe: Probe) -> Option<f64> {
    loop {
        let packets = probe.packets().div_ceil(links.len().max(1));
        let mut blocks = JoinSet::new();
        for link in links {
            let block = link.block(packets);
            blocks.spawn(block);
        }
        let mut parts = Vec::with_capacity(links.len());
        let all = async {
            while let Some(part) = blocks.join_next().await {
                parts.extend(part.ok().flatten());
            }
        };
        let is_done = tokio::time::timeout(PATIENCE, all).await.is_ok();
        if parts.is_empty() {
            return None;
        }
        if let Some(rate) = probe.note(&mut parts) {
            return Some(rate);
        }
        if !is_done {
            // Somebody is gone, and the next block would tell nothing else.
            return None;
        }
    }
}

/// What a block of so many packets of this size looks like.
pub(crate) fn block(packets: usize, size: usize) -> Bytes {
    let mut data = vec![0; packets * size];
    let head = [PARCEL, FILLER.len().min(LABEL) as u8];
    let head = head.iter().chain(FILLER);
    data.iter_mut()
        .zip(head)
        .for_each(|(byte, head)| *byte = *head);
    data.into()
}

impl Link {
    /// Sends some packets that nobody looks at, and returns how many bytes that were and how
    /// much longer than a single packet all of them needed.
    fn block(
        &self,
        packets: usize,
    ) -> impl Future<Output = Option<(usize, Duration)>> + Send + 'static {
        let (connection, line, is_near) = self.outlet();
        let shortest = self.shortest();
        async move {
            let size = connection.max_datagram_size()?.saturating_sub(16);
            let began = Instant::now();
            let mut stream = connection.open_uni().await.ok()?;
            // Only fails for streams that are already closed.
            drop(stream.set_priority(PRIORITY));
            // Pictures make way for it.
            line.spend(is_near, packets * size, packets);
            stream.write_chunk(block(packets, size)).await.ok()?;
            stream.finish().ok()?;
            // That is said as soon as all of it was acknowledged.
            stream.stopped().await.ok()?;
            Some((
                packets * (size + AROUND),
                began.elapsed().saturating_sub(shortest),
            ))
        }
    }
}
