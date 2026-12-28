//! Carries everything that is large to one person.
//!
//! Every parcel travels in a stream of its own, so one that got stuck does not
//! hold up the others. The courier hands them over at the pace of the
//! [`Meter`](super::Meter): the oldest picture first, because the ones after it
//! are worth nothing without it. Pieces of files leave when no picture waits.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::{Buf, BufMut, Bytes, BytesMut};
use quinn::{Connection, SendStream, VarInt, WriteError};
use tokio::sync::{mpsc, oneshot};

use super::{Gauge, Meter, Urgency};
use crate::line::Line;
use crate::precision::Precision;
use crate::record::{self, Way};

/// First byte of a stream that carries a parcel.
pub(crate) const PARCEL: u8 = 1;
/// The largest label.
pub(crate) const LABEL: usize = u8::MAX as usize;
/// The largest parcel. A picture is far smaller.
pub(crate) const LARGEST: usize = 16 * 1024 * 1024;
/// What a packet needs besides the piece of a parcel in it.
const NUMBERS: usize = 16;
/// What is handed over at once at most.
const PIECE: usize = 64 * 1024;
/// Below that of messages and above that of anything else.
const PRIORITY: i32 = 1_000_000_000;
/// How long timers stay exact after the last parcel.
const EXACT: Duration = Duration::from_secs(2);
/// When files go to several people over the same line, everybody has a turn of this length.
const SHIFT: Duration = Duration::from_millis(20);

/// Something large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel {
    /// Says what is in it. At most 255 bytes. A single zero means that nobody looks at it.
    pub label: Bytes,
    /// What is in it.
    pub content: Bytes,
}

/// What a courier still has to hand over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backlog {
    /// Number of bytes.
    pub bytes: usize,
    /// Those of them that belong to the oldest parcel, with everything that was sent at the same
    /// time.
    pub first: usize,
    /// How long the oldest parcel has been waiting.
    pub age: Duration,
}

/// When something has been waiting for longer than this, there is no room for anything that
/// nobody needs. Whoever hands pieces on uses all of their line, so there is nearly always
/// something that waits for a moment.
const ROOM: Duration = Duration::from_millis(40);
const ROOM_FOR_PIECES: Duration = Duration::from_millis(150);

impl Backlog {
    /// Whether there is room for a spare picture, or for a piece of one.
    #[must_use]
    pub fn has_room(&self, is_piece: bool) -> bool {
        self.age <= if is_piece { ROOM_FOR_PIECES } else { ROOM }
    }
}

/// What a courier is asked to do.
#[derive(Debug)]
pub(crate) enum Order {
    /// Carry a picture of a lane. If it `clears` that, nothing in the lane that has not left yet
    /// is of any use.
    Carry {
        lane: u64,
        parcel: Parcel,
        /// When that was asked for. Everything that belongs together has the same time.
        since: Instant,
        clears: bool,
    },
    /// Forget what waits in a lane.
    Clear(u64),
    /// Forget what waits in a lane, apart from the oldest.
    Trim(u64),
    /// Carry a piece of a file.
    Load(Turn, Load),
}

/// When it is the turn of a file: small ones go first, and among those that are alike, the
/// one that was asked for earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Turn {
    pub(crate) is_large: bool,
    pub(crate) number: u64,
}

/// A piece of a file.
#[derive(Debug)]
pub(crate) struct Load {
    pub(crate) stream: SendStream,
    pub(crate) left: Bytes,
    /// Gives the stream back as soon as everything was handed over. If that is not
    /// possible, nothing comes back.
    pub(crate) back: oneshot::Sender<SendStream>,
}

/// What waits, for whoever wants to know.
#[derive(Debug, Default)]
pub(crate) struct Counter(Mutex<Count>);

#[derive(Debug, Default)]
struct Count {
    bytes: usize,
    oldest: Option<Oldest>,
}

/// When the oldest parcel was sent, and how many bytes are left that were sent at that time.
#[derive(Clone, Copy, Debug)]
struct Oldest {
    since: Instant,
    bytes: usize,
}

impl Counter {
    fn count(&self) -> MutexGuard<'_, Count> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn read(&self) -> Backlog {
        let Count { bytes, oldest } = *self.count();
        Backlog {
            bytes,
            first: oldest.map_or(0, |oldest| oldest.bytes),
            age: oldest.map_or(Duration::ZERO, |oldest| oldest.since.elapsed()),
        }
    }

    /// Adds what is on its way to the courier.
    pub(crate) fn add(&self, bytes: usize, since: Instant) {
        let mut count = self.count();
        count.bytes += bytes;
        let oldest = count.oldest.get_or_insert(Oldest { since, bytes: 0 });
        if oldest.since == since {
            oldest.bytes += bytes;
        }
    }

    fn take(&self, bytes: usize, oldest: Option<Oldest>) {
        let mut count = self.count();
        count.bytes = count.bytes.saturating_sub(bytes);
        count.oldest = oldest;
    }
}

/// A parcel that has not been handed over completely.
struct Shipment {
    lane: u64,
    /// Open once the first piece was handed over.
    stream: Option<SendStream>,
    left: Bytes,
    label: Bytes,
    since: Instant,
}

impl Shipment {
    fn size(&self) -> usize {
        self.label.len() + self.left.len()
    }
}

/// Carries everything that is large to one person.
pub(crate) struct Courier {
    connection: Connection,
    gauge: Arc<Gauge>,
    /// What all couriers share, unless the way is a short one.
    line: Arc<Line>,
    is_local: bool,
    counter: Arc<Counter>,
    waiting: VecDeque<Shipment>,
    /// Pieces of files, at most one of each.
    loads: BTreeMap<Turn, Load>,
    /// Since when they have been waiting for their turn on the line, and since when they have it.
    since: Option<Instant>,
    begun: Option<Instant>,
    /// Parcels that were carried since the beginning.
    number: i32,
}

/// Writes down what a stream carries.
fn label(text: &Bytes) -> Bytes {
    let mut label = BytesMut::with_capacity(2 + text.len());
    label.put_u8(PARCEL);
    label.put_u8(text.len().min(LABEL) as u8);
    label.put_slice(&text[..text.len().min(LABEL)]);
    label.freeze()
}

impl Courier {
    pub(crate) const fn new(
        connection: Connection,
        gauge: Arc<Gauge>,
        line: Arc<Line>,
        is_local: bool,
        counter: Arc<Counter>,
    ) -> Self {
        Self {
            connection,
            gauge,
            line,
            is_local,
            counter,
            waiting: VecDeque::new(),
            loads: BTreeMap::new(),
            since: None,
            begun: None,
            number: 0,
        }
    }

    /// Works until the connection ends or nobody has orders any more.
    pub(crate) async fn run(mut self, mut orders: mpsc::UnboundedReceiver<Order>) {
        let mut meter = Meter::new(Arc::clone(&self.gauge), Instant::now());
        let who = self.connection.stable_id();
        let mut exact: Option<Precision> = None;
        loop {
            while let Ok(order) = orders.try_recv() {
                self.take(order);
            }
            if self.waiting.is_empty() && self.loads.is_empty() {
                self.line.leave(who);
                let order = tokio::select! {
                    order = orders.recv() => order,
                    () = tokio::time::sleep(EXACT), if exact.is_some() => {
                        exact = None;
                        continue;
                    }
                };
                match order {
                    Some(order) => self.take(order),
                    None => return,
                }
                continue;
            }
            exact.get_or_insert_with(Precision::new);
            // What fits into a packet next to the numbers of the stream.
            let packet = self.connection.max_datagram_size().unwrap_or(1200) - NUMBERS;
            let urgency = if self.waiting.is_empty() {
                Urgency::Patient
            } else {
                Urgency::Urgent
            };
            let now = Instant::now();
            let packets = meter.packets(now, packet, urgency);
            if packets == 0 {
                // The others do not have to wait for that.
                self.line.leave(who);
                let pause = meter.wait(packet, urgency);
                let news = self.gauge.news();
                tokio::select! {
                    () = news => {}
                    () = tokio::time::sleep(pause) => {}
                    order = orders.recv() => match order {
                        Some(order) => self.take(order),
                        None => return,
                    },
                }
                continue;
            }
            // Whoever begins to wait again every time never has a turn.
            let since = self.waiting.front().map(|shipment| shipment.since);
            let since = since.unwrap_or_else(|| *self.since.get_or_insert(now));
            let is_near = self.gauge.is_near(self.is_local);
            let turn = self.line.turn(now, who, is_near, since, packet, urgency);
            let packets = match turn {
                Ok(turn) => packets.min(turn),
                Err(pause) => {
                    let order = tokio::select! {
                        () = tokio::time::sleep(pause) => continue,
                        order = orders.recv() => order,
                    };
                    match order {
                        Some(order) => self.take(order),
                        None => return,
                    }
                    continue;
                }
            };
            let most = packets.saturating_mul(packet).min(PIECE);
            if urgency == Urgency::Urgent {
                match self.hand_over(most).await {
                    Ok(size) => {
                        meter.spend(size, urgency);
                        self.line.spend(is_near, size, size.div_ceil(packet));
                        self.gauge.record.pass(Way::Up, record::pictures(size));
                    }
                    Err(error) => {
                        tracing::debug!(%error, "parcels can no longer be sent");
                        return;
                    }
                }
                continue;
            }
            // Should the other side not take any more of a file, a picture still gets by.
            let order = tokio::select! {
                biased;
                size = self.load(most) => {
                    let begun = *self.begun.get_or_insert(now);
                    if now.saturating_duration_since(begun) >= SHIFT {
                        (self.since, self.begun) = (None, None);
                    }
                    meter.spend(size, urgency);
                    self.line.spend(is_near, size, size.div_ceil(packet));
                    self.gauge.record.pass(Way::Up, record::files(size));
                    continue;
                }
                order = orders.recv() => order,
            };
            match order {
                Some(order) => self.take(order),
                None => return,
            }
        }
    }

    fn take(&mut self, order: Order) {
        let (lane, stays, new) = match order {
            Order::Clear(lane) => (Some(lane), None, None),
            Order::Trim(lane) => {
                let oldest = self.waiting.iter().find(|shipment| shipment.lane == lane);
                (Some(lane), oldest.map(|shipment| shipment.since), None)
            }
            Order::Carry {
                lane,
                parcel,
                since,
                clears,
            } => {
                let shipment = Shipment {
                    lane,
                    stream: None,
                    left: parcel.content,
                    label: label(&parcel.label),
                    since,
                };
                (clears.then_some(lane), None, Some(shipment))
            }
            Order::Load(turn, load) => {
                self.loads.insert(turn, load);
                return;
            }
        };
        let mut dropped = 0;
        if let Some(lane) = lane {
            self.waiting.retain_mut(|shipment| {
                if shipment.lane != lane || Some(shipment.since) == stays {
                    return true;
                }
                dropped += shipment.size();
                if let Some(stream) = &mut shipment.stream {
                    // The other side stops waiting for the rest.
                    drop(stream.reset(VarInt::from_u32(0)));
                }
                false
            });
        }
        self.waiting.extend(new);
        self.counter.take(dropped, self.oldest());
    }

    fn oldest(&self) -> Option<Oldest> {
        let since = self.waiting.front()?.since;
        let together = self.waiting.iter().take_while(|other| other.since == since);
        let bytes = together.map(Shipment::size).sum();
        Some(Oldest { since, bytes })
    }

    /// Hands over some of the file whose turn it is and returns how much that was. May be
    /// interrupted, which leaves everything as it was.
    async fn load(&mut self, most: usize) -> usize {
        let Some(mut entry) = self.loads.first_entry() else {
            return 0;
        };
        let load = entry.get_mut();
        let mut piece = [load.left.slice(..most.min(load.left.len()))];
        let size = match load.stream.write_chunks(&mut piece).await {
            Ok(written) => written.bytes,
            Err(error) => {
                // Usually nobody wants it any more.
                if !matches!(error, WriteError::Stopped(_)) {
                    tracing::debug!(%error, "a file can no longer be sent");
                }
                entry.remove();
                return 0;
            }
        };
        load.left.advance(size);
        if load.left.is_empty() {
            let load = entry.remove();
            if let Err(mut stream) = load.back.send(load.stream) {
                // Nobody has the rest any more. That must not look like the end.
                drop(stream.reset(VarInt::from_u32(0)));
            }
        }
        size
    }

    /// Hands over the next piece of the oldest parcel and returns its size.
    async fn hand_over(&mut self, most: usize) -> Result<usize, WriteError> {
        let Some(shipment) = self.waiting.front_mut() else {
            return Ok(0);
        };
        let stream = if let Some(stream) = &mut shipment.stream {
            stream
        } else {
            let stream = self.connection.open_uni().await?;
            // Older pictures go first.
            self.number = (self.number + 1) % PRIORITY;
            drop(stream.set_priority(PRIORITY - self.number));
            shipment.stream.insert(stream)
        };
        let mut size = 0;
        if !shipment.label.is_empty() {
            let label = std::mem::take(&mut shipment.label);
            size += label.len();
            stream.write_chunk(label).await?;
        }
        let piece = shipment.left.split_to(most.min(shipment.left.len()));
        size += piece.len();
        if !piece.is_empty() {
            stream.write_chunk(piece).await?;
        }
        if shipment.left.is_empty() {
            // Only fails for streams that are already closed.
            drop(stream.finish());
            self.waiting.pop_front();
        }
        self.counter.take(size, self.oldest());
        Ok(size)
    }
}
