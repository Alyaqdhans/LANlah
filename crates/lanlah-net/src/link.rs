//! A live, authenticated connection to one person.

use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use lanlah_wire::control::Control;
use lanlah_wire::frame;
use lanlah_wire::id::PeerId;
use quinn::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use tokio::sync::{Mutex, mpsc};
use tokio::time::Instant;

use crate::detour::{Detours, PASSED};
use crate::flow::{
    Backlog, Counter, Courier, Gauge, Hearing, LABEL, LARGEST, Order, PARCEL, Parcel, Passing,
    STEPS, View,
};
use crate::line::{FILLER, Line};
use crate::networks::NetworkKind;
use crate::record::{self, Record, Way};
use crate::{Answer, Event, Hangup, Question, Reply, tls};

/// First byte of a unidirectional stream that carries control messages.
const CONTROL: u8 = 0;
/// Control messages that may wait for a slow peer before it is cut off.
const OUTBOX: usize = 4096;
/// How long a new connection may take to start talking.
const PATIENCE: Duration = Duration::from_secs(5);
/// Control messages go out before anything else.
const PRIORITY: i32 = i32::MAX;
/// Parcels that may wait until somebody looks at them.
const SHELF: usize = 64;
/// Bytes of parcels that somebody may have begun to send without finishing them. Even
/// the largest pictures of several shows stay far below that.
const UNFINISHED: usize = 48 * 1024 * 1024;
/// What is handed on and not larger than this never waits, because it may belong to a voice.
const QUICK: usize = 700;

/// Why a connection ended, as told to the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closing {
    /// A connection attempt that lost the race and was simply dropped.
    Abandoned,
    /// The application is quitting.
    Leaving,
    /// Another connection to the same person is used instead.
    Duplicate,
    /// The other side does not want to talk to us.
    Refused,
    /// The other side broke the rules of the protocol or stopped reading.
    Misbehaved,
}

impl Closing {
    const ALL: [Self; 5] = [
        Self::Abandoned,
        Self::Leaving,
        Self::Duplicate,
        Self::Refused,
        Self::Misbehaved,
    ];

    pub(crate) fn code(self) -> VarInt {
        VarInt::from_u32(self as u32)
    }

    fn from_code(code: VarInt) -> Option<Self> {
        Self::ALL.into_iter().find(|closing| closing.code() == code)
    }
}

/// Why somebody is no longer connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Farewell {
    /// They quit.
    Left,
    /// They do not want to be connected to this user.
    Refused,
    /// The connection was replaced or lost a race against another one.
    Superseded,
    /// Nothing was heard from them for a while.
    TimedOut,
    /// The connection failed.
    Broken,
}

impl From<&ConnectionError> for Farewell {
    fn from(error: &ConnectionError) -> Self {
        match error {
            ConnectionError::ApplicationClosed(frame) => {
                match Closing::from_code(frame.error_code) {
                    Some(Closing::Leaving) => Self::Left,
                    Some(Closing::Refused) => Self::Refused,
                    Some(Closing::Duplicate | Closing::Abandoned) => Self::Superseded,
                    Some(Closing::Misbehaved) | None => Self::Broken,
                }
            }
            ConnectionError::TimedOut => Self::TimedOut,
            _ => Self::Broken,
        }
    }
}

/// How well a connection performs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quality {
    /// Time a packet takes to the other side and back.
    pub round_trip: Duration,
    /// How much of that packets spend waiting in queues while something large is
    /// being sent.
    pub queue: Duration,
    /// Packets sent since the connection was made.
    pub sent: u64,
    /// Packets that never arrived.
    pub lost: u64,
}

struct Inner {
    peer: PeerId,
    connection: Connection,
    gauge: Arc<Gauge>,
    line: Arc<Line>,
    detours: Arc<Detours>,
    /// Whoever hands everything on, if the two have no network in common.
    through: Option<PeerId>,
    kind: NetworkKind,
    dialed: bool,
    since: Instant,
    outbox: mpsc::Sender<Bytes>,
    courier: mpsc::UnboundedSender<Order>,
    backlog: Arc<Counter>,
    shelf: Mutex<mpsc::Receiver<Parcel>>,
    /// Questions that were received.
    questions: AtomicU64,
}

/// What [`drive`] needs besides the link itself.
pub(crate) struct Ends {
    outbox: mpsc::Receiver<Bytes>,
    orders: mpsc::UnboundedReceiver<Order>,
    shelf: mpsc::Sender<Parcel>,
}

/// A live, authenticated connection to one person. Clones share the connection.
#[derive(Clone)]
pub struct Link(Arc<Inner>);

/// The same for somebody who does not want to keep it alive.
#[derive(Clone, Debug)]
pub(crate) struct WeakLink(Weak<Inner>);

impl WeakLink {
    pub(crate) fn upgrade(&self) -> Option<Link> {
        self.0.upgrade().map(Link)
    }
}

impl fmt::Debug for Inner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Inner")
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Link")
            .field("peer", &self.0.peer)
            .field("address", &self.address())
            .field("kind", &self.0.kind)
            .field("dialed", &self.0.dialed)
            .finish_non_exhaustive()
    }
}

impl Link {
    /// Wraps a connection that finished its handshake. The returned half feeds
    /// [`drive`].
    pub(crate) fn new(
        peer: PeerId,
        connection: Connection,
        gauge: Arc<Gauge>,
        (line, detours): (Arc<Line>, Arc<Detours>),
        kind: NetworkKind,
        dialed: bool,
    ) -> (Self, Ends) {
        let through = detours.through(canonical(connection.remote_address()));
        let (outbox, letters) = mpsc::channel(OUTBOX);
        let (courier, orders) = mpsc::unbounded_channel();
        let (parcels, shelf) = mpsc::channel(SHELF);
        let inner = Inner {
            peer,
            connection,
            gauge,
            line,
            detours,
            through,
            kind,
            dialed,
            since: Instant::now(),
            outbox,
            courier,
            backlog: Arc::default(),
            shelf: Mutex::new(shelf),
            questions: AtomicU64::new(0),
        };
        let ends = Ends {
            outbox: letters,
            orders,
            shelf: parcels,
        };
        (Self(Arc::new(inner)), ends)
    }

    /// Who is on the other side.
    #[must_use]
    pub fn peer(&self) -> PeerId {
        self.0.peer
    }

    /// Distinguishes this connection from earlier ones to the same person.
    #[must_use]
    pub fn id(&self) -> usize {
        self.0.connection.stable_id()
    }

    /// Whoever hands everything on between the two, if they have no network in common.
    #[must_use]
    pub fn through(&self) -> Option<PeerId> {
        self.0.through
    }

    pub(crate) fn downgrade(&self) -> WeakLink {
        WeakLink(Arc::downgrade(&self.0))
    }

    /// The address the other side is reached at. It means nothing if the way leads
    /// [through](Self::through) somebody.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        canonical(self.0.connection.remote_address())
    }

    /// The kind of network the connection runs over.
    #[must_use]
    pub fn kind(&self) -> NetworkKind {
        self.0.kind
    }

    /// Whether the network is one inside of a building or of a computer.
    fn is_local(&self) -> bool {
        use NetworkKind::{Local, Loopback, Virtual};
        matches!(self.0.kind, Local | Loopback | Virtual)
    }

    /// Whether they are so close that what is sent to them does not need the line that all
    /// others share.
    #[must_use]
    pub fn is_near(&self) -> bool {
        self.0.gauge.is_near(self.is_local())
    }

    /// What everything leaves through.
    pub(crate) fn outlet(&self) -> (Connection, Arc<Line>, bool) {
        let line = Arc::clone(&self.0.line);
        (self.0.connection.clone(), line, self.is_near())
    }

    /// How long a packet takes there and back without any queue.
    pub(crate) fn shortest(&self) -> Duration {
        self.0.gauge.read().shortest
    }

    /// Whether this side made the connection.
    pub(crate) fn dialed(&self) -> bool {
        self.0.dialed
    }

    /// Time since the connection was made.
    #[must_use]
    pub fn age(&self) -> Duration {
        self.0.since.elapsed()
    }

    /// How well the connection performs.
    #[must_use]
    pub fn quality(&self) -> Quality {
        let path = self.0.connection.stats().path;
        Quality {
            round_trip: path.rtt,
            queue: self.0.gauge.read().queue,
            sent: path.sent_packets,
            lost: path.lost_packets,
        }
    }

    /// What has happened on the connection in the last minutes. It keeps up with whatever
    /// happens next.
    #[must_use]
    pub fn record(&self) -> Arc<Record> {
        Arc::clone(&self.0.gauge.record)
    }

    fn note(&self, way: Way, traffic: record::Traffic) {
        self.0.gauge.record.pass(way, traffic);
    }

    /// Sends something small that is worth nothing when it comes late, such as a
    /// piece of a voice. It overtakes everything else, and it may get lost.
    pub fn send_quickly(&self, data: Bytes) {
        let size = data.len();
        match self.0.connection.send_datagram(data) {
            Ok(()) => {
                self.0.line.spend(self.is_near(), size, 1);
                self.note(Way::Up, record::sound(size));
            }
            Err(error) => {
                tracing::trace!(%error, peer = ?self.0.peer, "a packet was not sent");
            }
        }
    }

    /// How many bytes fit into one [`Link::send_quickly`].
    #[must_use]
    pub fn room(&self) -> usize {
        self.0.connection.max_datagram_size().unwrap_or_default()
    }

    /// Waits for the next thing that was sent with [`Link::send_quickly`].
    /// Returns nothing when the connection has ended.
    pub async fn receive_quickly(&self) -> Option<Bytes> {
        loop {
            let data = self.0.connection.read_datagram().await.ok()?;
            if data.first() != Some(&PASSED) {
                self.note(Way::Down, record::sound(data.len()));
                return Some(data);
            }
            // Nobody hands something on that has already been handed on.
            if self.0.through.is_none() {
                self.0.detours.arrive(self.0.peer, data);
            }
        }
    }

    /// Sends a packet, or `part` of one, that this person hands on or gets from somebody else.
    /// If it `is_own`, it belongs to a connection of the user, which has kept its pace already.
    pub(crate) fn hand_on(&self, data: Bytes, part: u8, is_own: bool) {
        if !is_own {
            self.note(Way::Up, record::passed(data.len()));
        }
        if part == 0 && data.len() <= QUICK {
            if !is_own {
                self.0.line.spend(self.is_near(), data.len(), 1);
            }
            // Like in any other network, it can get lost.
            drop(self.0.connection.send_datagram(data));
            return;
        }
        let since = std::time::Instant::now();
        let passing = Passing {
            data,
            since,
            is_own,
        };
        drop(self.0.courier.send(Order::Pass(passing)));
    }

    /// Sends a picture. It leaves as soon as the network can take it without
    /// making a voice wait, after all other pictures that were sent before.
    ///
    /// Pictures of a `lane` build on each other. If one of them `clears` it, it does not need any
    /// other, so what is still waiting there is dropped. All parts of a picture are sent at the
    /// same time, which is `now`.
    pub fn send_picture(&self, lane: u64, parcel: Parcel, now: std::time::Instant, clears: bool) {
        let size = parcel.label.len() + 2 + parcel.content.len();
        self.0.backlog.add(size, now);
        let order = Order::Carry {
            lane,
            parcel,
            since: now,
            clears,
        };
        // Nobody works any more once the connection has ended.
        drop(self.0.courier.send(order));
    }

    /// Forgets all pictures of a lane that have not left yet.
    pub fn clear_pictures(&self, lane: u64) {
        drop(self.0.courier.send(Order::Clear(lane)));
    }

    /// The same, but the oldest one goes on its way. Whoever gets nothing finished never gets
    /// anything.
    pub fn trim_pictures(&self, lane: u64) {
        drop(self.0.courier.send(Order::Trim(lane)));
    }

    /// How the connection is doing for somebody who gets pictures.
    #[must_use]
    pub fn view(&self) -> View {
        View {
            rate: self.rate(),
            backlog: self.backlog(),
            wait: Duration::ZERO,
        }
    }

    /// What was sent with [`Link::send_picture`] and has not left yet.
    #[must_use]
    pub fn backlog(&self) -> Backlog {
        self.0.backlog.read()
    }

    /// How the connection is doing for somebody who hears something, of which every step
    /// needs so many bits per second.
    #[must_use]
    pub fn hearing(&self, needs: [f64; STEPS], is_active: bool) -> Hearing {
        let path = self.0.connection.stats().path;
        Hearing {
            needs,
            round_trip: path.rtt,
            sent: path.sent_packets,
            lost: path.lost_packets,
            rate: self.0.gauge.limit(Instant::now().into_std()),
            is_active,
        }
    }

    /// How many bytes per second the network can take at the moment without
    /// making anything wait.
    #[must_use]
    pub fn rate(&self) -> f64 {
        self.0.gauge.read().average_rate()
    }

    /// Waits for the next parcel from the other side. They can overtake each
    /// other. Returns nothing when the connection has ended.
    pub async fn receive_parcel(&self) -> Option<Parcel> {
        self.0.shelf.lock().await.recv().await
    }

    /// Says whether files that are sent to this person hold back from now on, because
    /// somebody shows something. Voices go first in any case.
    pub fn set_gently(&self, gently: bool) {
        self.0.gauge.set_gently(gently);
    }

    /// Asks for something large. The answer comes piece by piece and never makes anything
    /// else wait.
    ///
    /// # Errors
    ///
    /// Fails when the connection has ended.
    pub async fn ask(&self, question: Bytes) -> Result<Reply, Hangup> {
        let ask = async {
            let (mut stream, reply) = self.0.connection.open_bi().await?;
            // Only fails for streams that are already closed.
            drop(stream.set_priority(PRIORITY - 1));
            stream.write_chunk(question).await?;
            drop(stream.finish());
            Ok::<_, quinn::WriteError>(reply)
        };
        let stream = ask.await.map_err(|_gone| Hangup)?;
        let record = self.record();
        Ok(Reply { stream, record })
    }

    /// Waits for the next question from the other side. Returns nothing when the
    /// connection has ended.
    pub async fn receive_question(&self) -> Option<Question> {
        let (stream, content) = self.0.connection.accept_bi().await.ok()?;
        let number = self.0.questions.fetch_add(1, Ordering::Relaxed);
        let answer = Answer::new(stream, number, self.0.courier.clone());
        Some(Question { content, answer })
    }

    /// Queues a message. It is dropped silently when the connection has ended.
    pub fn send(&self, message: &Control) {
        self.send_encoded(frame::encode(message));
    }

    /// Queues a message that was encoded once for several people.
    pub fn send_encoded(&self, frame: Bytes) {
        if let Err(mpsc::error::TrySendError::Full(_)) = self.0.outbox.try_send(frame) {
            tracing::warn!(peer = ?self.0.peer, "a peer stopped reading and was disconnected");
            self.close(Closing::Misbehaved);
        }
    }

    /// Ends the connection. One that has already ended keeps its reason.
    pub(crate) fn close(&self, closing: Closing) {
        if self.0.connection.close_reason().is_none() {
            self.0.connection.close(closing.code(), b"");
        }
    }
}

pub(crate) fn canonical(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

/// The person that proved their identity during the handshake.
pub(crate) fn authenticated(connection: &Connection) -> Option<PeerId> {
    let keys = connection
        .peer_identity()?
        .downcast::<Vec<rustls::pki_types::CertificateDer<'static>>>()
        .ok()?;
    tls::peer_of(keys.first()?)
}

/// Waits for the control stream of the other side.
///
/// A dialing side only opens it on the connection it decided to keep, so an
/// accepted connection counts from this point on.
pub(crate) async fn control_stream(connection: &Connection) -> Option<RecvStream> {
    let open = async {
        let mut stream = connection.accept_uni().await.ok()?;
        let mut kind = [0; 1];
        stream.read_exact(&mut kind).await.ok()?;
        (kind[0] == CONTROL).then_some(stream)
    };
    tokio::time::timeout(PATIENCE, open).await.ok().flatten()
}

/// Moves control messages in both directions until the connection ends, and
/// returns why it did.
pub(crate) async fn drive(
    link: Link,
    incoming: Option<RecvStream>,
    ends: Ends,
    events: mpsc::Sender<Event>,
) -> Farewell {
    let connection = link.0.connection.clone();
    let writer = tokio::spawn(write(link.clone(), ends.outbox));
    let (gauge, backlog) = (Arc::clone(&link.0.gauge), Arc::clone(&link.0.backlog));
    let lines = (Arc::clone(&link.0.line), Arc::clone(&link.0.detours));
    let courier = Courier::new(connection.clone(), gauge, lines, link.is_local(), backlog);
    let courier = tokio::spawn(courier.run(ends.orders));
    let reader = tokio::spawn(read(link, incoming, ends.shelf, events));
    let error = connection.closed().await;
    tracing::debug!(%error, "a connection ended");
    writer.abort();
    courier.abort();
    reader.abort();
    Farewell::from(&error)
}

async fn write(link: Link, mut queue: mpsc::Receiver<Bytes>) {
    let work = async {
        let mut stream: SendStream = link.0.connection.open_uni().await?;
        // Only fails for streams that are already closed.
        drop(stream.set_priority(PRIORITY));
        stream.write_all(&[CONTROL]).await?;
        while let Some(frame) = queue.recv().await {
            let size = frame.len();
            stream.write_chunk(frame).await?;
            link.note(Way::Up, record::messages(size));
        }
        Ok::<(), quinn::WriteError>(())
    };
    if let Err(error) = work.await {
        tracing::debug!(%error, "control messages can no longer be sent");
    }
}

async fn read(
    link: Link,
    incoming: Option<RecvStream>,
    shelf: mpsc::Sender<Parcel>,
    events: mpsc::Sender<Event>,
) {
    let stream = match incoming {
        Some(stream) => Some(stream),
        None => control_stream(&link.0.connection).await,
    };
    let Some(stream) = stream else {
        link.close(Closing::Misbehaved);
        return;
    };
    tokio::join!(
        read_messages(link.clone(), stream, events),
        unpack(&link, shelf),
    );
}

/// Receives parcels until the connection ends. Each of them comes in a stream of
/// its own.
async fn unpack(link: &Link, shelf: mpsc::Sender<Parcel>) {
    let unfinished = Arc::new(AtomicUsize::new(0));
    while let Ok(stream) = link.0.connection.accept_uni().await {
        let (shelf, record) = (shelf.clone(), link.record());
        let mut space = Space {
            all: Arc::clone(&unfinished),
            own: 0,
        };
        tokio::spawn(async move {
            // Whatever does not arrive completely was given up by the sender.
            if let Some(parcel) = open(stream, &mut space, &record).await {
                drop(shelf.send(parcel).await);
            }
        });
    }
}

/// The memory that a parcel takes until somebody looks at it.
struct Space {
    /// That of all parcels of the same person.
    all: Arc<AtomicUsize>,
    own: usize,
}

impl Space {
    /// Takes some more. Returns whether there was enough left.
    fn take(&mut self, bytes: usize) -> bool {
        self.own += bytes;
        self.all.fetch_add(bytes, Ordering::Relaxed) + bytes <= UNFINISHED
    }
}

impl Drop for Space {
    fn drop(&mut self) {
        self.all.fetch_sub(self.own, Ordering::Relaxed);
    }
}

async fn open(mut stream: RecvStream, space: &mut Space, record: &Record) -> Option<Parcel> {
    let mut head = [0; 2];
    stream.read_exact(&mut head).await.ok()?;
    if head[0] != PARCEL {
        // Something that a later version sends.
        return None;
    }
    let mut label = [0; LABEL];
    let label = &mut label[..usize::from(head[1])];
    stream.read_exact(label).await.ok()?;
    if label == FILLER {
        // They only want to know how long it takes.
        while stream.read_chunk(LARGEST, true).await.ok()?.is_some() {}
        return None;
    }
    let mut content = BytesMut::new();
    while let Some(chunk) = stream.read_chunk(LARGEST, true).await.ok()? {
        let bytes = chunk.bytes;
        record.pass(Way::Down, record::pictures(bytes.len()));
        if content.len() + bytes.len() > LARGEST || !space.take(bytes.len()) {
            tracing::debug!("a parcel is too large");
            return None;
        }
        content.extend_from_slice(&bytes);
    }
    Some(Parcel {
        label: Bytes::copy_from_slice(label),
        content: content.freeze(),
    })
}

async fn read_messages(link: Link, mut stream: RecvStream, events: mpsc::Sender<Event>) {
    let mut buffer = BytesMut::new();
    loop {
        loop {
            match frame::split(&mut buffer) {
                Ok(Some(body)) => {
                    let Some(message) = frame::decode::<Control>(&body) else {
                        tracing::debug!(peer = ?link.peer(), "skipped an unknown message");
                        continue;
                    };
                    let link = link.clone();
                    if events.send(Event::Message { link, message }).await.is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, peer = ?link.peer(), "a peer was disconnected");
                    link.close(Closing::Misbehaved);
                    return;
                }
            }
        }
        match stream.read_chunk(64 * 1024, true).await {
            Ok(Some(chunk)) => {
                link.note(Way::Down, record::messages(chunk.bytes.len()));
                buffer.extend_from_slice(&chunk.bytes);
            }
            Ok(None) | Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_can_fill_the_memory_of_others() {
        let all = Arc::<AtomicUsize>::default();
        let space = || Space {
            all: Arc::clone(&all),
            own: 0,
        };
        let mut parcels = [space(), space(), space()];
        assert!(parcels.iter_mut().all(|parcel| parcel.take(LARGEST)));
        assert!(!space().take(1));
        drop(parcels);
        assert!(space().take(LARGEST));
        assert_eq!(all.load(Ordering::Relaxed), 0);
    }
}
