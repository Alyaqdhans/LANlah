//! A live, authenticated connection to one person.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use lanlah_wire::control::Control;
use lanlah_wire::frame;
use lanlah_wire::id::PeerId;
use quinn::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::flow::Gauge;
use crate::networks::NetworkKind;
use crate::{Event, tls};

/// First byte of a unidirectional stream that carries control messages.
const CONTROL: u8 = 0;
/// Control messages that may wait for a slow peer before it is cut off.
const OUTBOX: usize = 4096;
/// How long a new connection may take to start talking.
const PATIENCE: Duration = Duration::from_secs(5);
/// Control messages go out before anything else.
const PRIORITY: i32 = 100;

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
    kind: NetworkKind,
    dialed: bool,
    since: Instant,
    outbox: mpsc::Sender<Bytes>,
}

/// A live, authenticated connection to one person. Clones share the connection.
#[derive(Clone)]
pub struct Link(Arc<Inner>);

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
        kind: NetworkKind,
        dialed: bool,
    ) -> (Self, mpsc::Receiver<Bytes>) {
        let (outbox, queue) = mpsc::channel(OUTBOX);
        let inner = Inner {
            peer,
            connection,
            gauge,
            kind,
            dialed,
            since: Instant::now(),
            outbox,
        };
        (Self(Arc::new(inner)), queue)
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

    /// The address the other side is reached at.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        canonical(self.0.connection.remote_address())
    }

    /// The kind of network the connection runs over.
    #[must_use]
    pub fn kind(&self) -> NetworkKind {
        self.0.kind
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

    /// Sends something small that is worth nothing when it comes late, such as a
    /// piece of a voice. It overtakes everything else, and it may get lost.
    pub fn send_quickly(&self, data: Bytes) {
        if let Err(error) = self.0.connection.send_datagram(data) {
            tracing::trace!(%error, peer = ?self.0.peer, "a packet was not sent");
        }
    }

    /// Waits for the next thing that was sent with [`Link::send_quickly`].
    /// Returns nothing when the connection has ended.
    pub async fn receive_quickly(&self) -> Option<Bytes> {
        self.0.connection.read_datagram().await.ok()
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
    queue: mpsc::Receiver<Bytes>,
    events: mpsc::Sender<Event>,
) -> Farewell {
    let connection = link.0.connection.clone();
    let writer = tokio::spawn(write(connection.clone(), queue));
    let reader = tokio::spawn(read(link, incoming, events));
    let error = connection.closed().await;
    tracing::debug!(%error, "a connection ended");
    writer.abort();
    reader.abort();
    Farewell::from(&error)
}

async fn write(connection: Connection, mut queue: mpsc::Receiver<Bytes>) {
    let work = async {
        let mut stream: SendStream = connection.open_uni().await?;
        // Only fails for streams that are already closed.
        drop(stream.set_priority(PRIORITY));
        stream.write_all(&[CONTROL]).await?;
        while let Some(frame) = queue.recv().await {
            stream.write_chunk(frame).await?;
        }
        Ok::<(), quinn::WriteError>(())
    };
    if let Err(error) = work.await {
        tracing::debug!(%error, "control messages can no longer be sent");
    }
}

async fn read(link: Link, incoming: Option<RecvStream>, events: mpsc::Sender<Event>) {
    let stream = match incoming {
        Some(stream) => Some(stream),
        None => control_stream(&link.0.connection).await,
    };
    let Some(mut stream) = stream else {
        link.close(Closing::Misbehaved);
        return;
    };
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
            Ok(Some(chunk)) => buffer.extend_from_slice(&chunk.bytes),
            Ok(None) | Err(_) => return,
        }
    }
}
