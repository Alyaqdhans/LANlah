//! Keeps one connection to every reachable person.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use lanlah_wire::id::PeerId;
use lanlah_wire::identity::Identity;
use quinn::TokioRuntime;
use quinn::{
    ClientConfig, Connection, Endpoint, EndpointConfig, RecvStream, ServerConfig, TransportConfig,
};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::sync::{Semaphore, mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::detour::{Detours, Tunnel, is_detour};
use crate::discovery::{Discovery, Report};
use crate::flow::{self, Gauge};
use crate::line::Line;
use crate::link::{self, Closing, Farewell, Link};
use crate::networks::{self, Network, NetworkKind};
use crate::record::Record;
use crate::{Config, Event, NetError, tls};

/// How many ports after the configured one are tried.
const PORTS: u16 = 10;
/// Time to hear about better ways to reach somebody before dialing.
const GATHER: Duration = Duration::from_millis(250);
/// Head start of the side that dials first.
const HEAD_START: Duration = Duration::from_millis(1500);
/// Pause between dialing one address and the next one in parallel.
const STAGGER: Duration = Duration::from_millis(300);
/// How long a single address may take to answer.
const DIAL_PATIENCE: Duration = Duration::from_secs(4);
/// Longest pause between attempts to reach somebody.
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// Pause after being turned away.
const REFUSED_BACKOFF: Duration = Duration::from_secs(300);
/// A fresh sighting shortens the pause between attempts to this.
const SIGHTED_BACKOFF: Duration = Duration::from_secs(10);
/// Addresses that did not work and were not seen for this long are forgotten.
const STALE: Duration = Duration::from_secs(600);
/// Two connections made within this time are the result of both sides dialing.
pub(crate) const SIMULTANEOUS: Duration = Duration::from_secs(5);
/// How long to wait for the better one of two simultaneous connections.
const GRACE: Duration = Duration::from_secs(2);
/// Addresses remembered per person.
const CANDIDATES: usize = 8;
/// Handshakes that may be in progress at once.
const HANDSHAKES: usize = 64;

/// What the actor reacts to besides discovery.
enum Input {
    Learn(PeerId, SocketAddr),
    Forget(PeerId),
    /// Somebody can be reached through somebody else, or not any more.
    Detour {
        peer: PeerId,
        through: PeerId,
        is_open: bool,
    },
    Configure(Box<Config>),
    Met {
        connection: Connection,
        gauge: Arc<Gauge>,
        /// The control stream when the other side dialed, `None` when we did.
        incoming: Option<RecvStream>,
    },
    Missed(PeerId),
    Lost(PeerId, usize, Farewell),
    Quit(oneshot::Sender<()>),
}

/// Keeps one connection to every reachable person.
///
/// Dropping the handle ends all connections abruptly; [`Mesh::quit`] says
/// goodbye first.
#[derive(Debug)]
pub struct Mesh {
    inputs: mpsc::UnboundedSender<Input>,
    port: u16,
    line: Arc<Line>,
    detours: Arc<Detours>,
}

impl Mesh {
    /// Opens the network port and starts looking for people. Must be called
    /// within a Tokio runtime.
    ///
    /// # Errors
    ///
    /// Fails when no port can be opened or the identity cannot be used.
    pub fn start(
        identity: &Identity,
        config: Config,
    ) -> Result<(Self, mpsc::Receiver<Event>), NetError> {
        let (server, client) = tls::configs(identity)?;
        let server = ServerConfig::with_crypto(server);
        let client = ClientConfig::new(client);

        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server.clone()),
            bind(config.port)?,
            Arc::new(TokioRuntime),
        )?;
        let port = endpoint.local_addr()?.port();
        let detours = Arc::<Detours>::default();
        let tunnel = Endpoint::new_with_abstract_socket(
            EndpointConfig::default(),
            Some(server.clone()),
            Arc::new(Tunnel(Arc::clone(&detours))),
            Arc::new(TokioRuntime),
        )?;
        tracing::info!(port, me = %identity.peer(), "listening for connections");

        let (inputs, queue) = mpsc::unbounded_channel();
        let (events, receiver) = mpsc::channel(1024);
        let (reports, sightings) = mpsc::channel(256);
        let config = watch::Sender::new(Arc::new(config));
        tokio::spawn(Discovery::run(
            identity.peer(),
            port,
            config.subscribe(),
            reports,
        ));
        tokio::spawn(accept(
            endpoint.clone(),
            server.clone(),
            inputs.clone(),
            flow::transport,
        ));
        tokio::spawn(accept(tunnel.clone(), server, inputs.clone(), flow::detour));
        let line = Arc::default();
        let actor = Actor {
            me: identity.peer(),
            endpoint,
            tunnel,
            client,
            config,
            attached: Vec::new(),
            routes: HashMap::new(),
            events,
            inputs: inputs.downgrade(),
            line: Arc::clone(&line),
            detours: Arc::clone(&detours),
        };
        tokio::spawn(actor.run(queue, sightings));
        let mesh = Self {
            inputs,
            port,
            line,
            detours,
        };
        Ok((mesh, receiver))
    }

    /// The port that accepts connections.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The line that everything leaves through.
    #[must_use]
    pub fn line(&self) -> Arc<Line> {
        Arc::clone(&self.line)
    }

    /// Replaces the configuration. A different connection port only takes
    /// effect after a restart.
    pub fn configure(&self, config: Config) {
        self.input(Input::Configure(Box::new(config)));
    }

    /// Passes on where somebody may be reached.
    pub fn learn(&self, peer: PeerId, address: SocketAddr) {
        self.input(Input::Learn(peer, address));
    }

    /// Does not look for somebody any more where they have been, unless they are connected.
    pub fn forget(&self, peer: PeerId) {
        self.input(Input::Forget(peer));
    }

    /// Passes on that somebody can be reached `through` somebody else who is connected directly,
    /// or that this has come to an end.
    pub fn detour(&self, peer: PeerId, through: PeerId, is_open: bool) {
        self.input(Input::Detour {
            peer,
            through,
            is_open,
        });
    }

    /// Hands on everything between two people who are connected directly to this user, but not to
    /// each other. Nobody can read it here. Returns what has passed lately: up is what goes to the
    /// one with the higher identity.
    #[must_use]
    pub fn bridge(&self, a: PeerId, b: PeerId) -> Arc<Record> {
        self.detours.bridge(a, b)
    }

    /// Does not hand anything on between two people any more.
    pub fn unbridge(&self, a: PeerId, b: PeerId) {
        self.detours.unbridge(a, b);
    }

    /// Hands on no more than so many bytes per second for others.
    pub fn set_bridge_limit(&self, limit: Option<f64>) {
        self.detours.limit.set_limit(limit);
    }

    /// Says goodbye to everybody and closes the network port.
    pub async fn quit(self) {
        let (done, wait) = oneshot::channel();
        self.input(Input::Quit(done));
        drop(tokio::time::timeout(Duration::from_secs(2), wait).await);
    }

    fn input(&self, input: Input) {
        // The actor only ends together with this handle.
        drop(self.inputs.send(input));
    }
}

/// Opens the first free port, for both IP versions where possible.
fn bind(first: u16) -> io::Result<std::net::UdpSocket> {
    let open = if bind_both(0).is_ok() {
        bind_both
    } else {
        bind_v4
    };
    let mut last = None;
    for port in (first..first.saturating_add(PORTS)).chain([0]) {
        // Windows lets an IPv4 socket share the port of somebody else's dual
        // socket, so falling back per port would steal their traffic.
        match open(port) {
            Ok(socket) => {
                // Bursts of video fit into larger buffers; the default is fine too.
                for result in [
                    socket.set_recv_buffer_size(4 * 1024 * 1024),
                    socket.set_send_buffer_size(4 * 1024 * 1024),
                ] {
                    if let Err(error) = result {
                        tracing::debug!(%error, "the socket buffers keep their default size");
                    }
                }
                return Ok(socket.into());
            }
            Err(error) => {
                tracing::debug!(%error, port, "a port is taken");
                last = Some(error);
            }
        }
    }
    Err(last.unwrap_or_else(|| io::ErrorKind::AddrInUse.into()))
}

fn bind_both(port: u16) -> io::Result<Socket> {
    // Windows and macOS do not mind if somebody else has the port for IPv4 already, and then
    // everything that is meant for us goes to them. Whoever asks for that alone finds out, and
    // nobody else gets it in the meantime. Linux looks at both by itself.
    let guard = cfg!(any(windows, target_os = "macos"))
        .then(|| bind_v4(port))
        .transpose()?;
    let port = match &guard {
        Some(guard) => guard.local_addr()?.as_socket().map_or(port, |a| a.port()),
        None => port,
    };
    let socket = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_only_v6(false)?;
    socket.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)).into())?;
    Ok(socket)
}

fn bind_v4(port: u16) -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    Ok(socket)
}

/// Completes the handshakes of people who dial us.
async fn accept(
    endpoint: Endpoint,
    server: ServerConfig,
    inputs: mpsc::UnboundedSender<Input>,
    transport: fn(&Arc<Gauge>) -> TransportConfig,
) {
    let slots = Arc::new(Semaphore::new(HANDSHAKES));
    while let Some(incoming) = endpoint.accept().await {
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            incoming.ignore();
            continue;
        };
        let inputs = inputs.clone();
        let gauge = Arc::default();
        let mut server = server.clone();
        server.transport_config(Arc::new(transport(&gauge)));
        tokio::spawn(async move {
            let _slot = slot;
            let handshake = async {
                let connection = incoming.accept_with(Arc::new(server)).ok()?.await.ok()?;
                let stream = link::control_stream(&connection).await?;
                Some((connection, stream))
            };
            if let Ok(Some((connection, stream))) =
                tokio::time::timeout(DIAL_PATIENCE * 2, handshake).await
            {
                let incoming = Some(stream);
                // Fails only while shutting down.
                drop(inputs.send(Input::Met {
                    connection,
                    gauge,
                    incoming,
                }));
            }
        });
    }
}

/// Tries all addresses, the most promising first, and returns the first
/// connection that is made.
async fn dial(
    (endpoint, tunnel): (Endpoint, Endpoint),
    client: ClientConfig,
    peer: PeerId,
    addresses: Vec<SocketAddr>,
) -> Option<(Connection, Arc<Gauge>)> {
    let mut attempts = JoinSet::new();
    for (position, address) in addresses.into_iter().enumerate() {
        let mut client = client.clone();
        let gauge = Arc::default();
        let (endpoint, transport) = if is_detour(&address) {
            (tunnel.clone(), flow::detour(&gauge))
        } else {
            (endpoint.clone(), flow::transport(&gauge))
        };
        client.transport_config(Arc::new(transport));
        attempts.spawn(async move {
            tokio::time::sleep(STAGGER * position as u32).await;
            let connecting = endpoint
                .connect_with(client, address, &tls::server_name(peer))
                .ok()?;
            match tokio::time::timeout(DIAL_PATIENCE, connecting).await {
                Ok(Ok(connection)) => Some((connection, gauge)),
                Ok(Err(error)) => {
                    tracing::debug!(%error, %address, ?peer, "an address did not work");
                    None
                }
                Err(_elapsed) => None,
            }
        });
    }
    while let Some(attempt) = attempts.join_next().await {
        if let Ok(Some(made)) = attempt {
            return Some(made);
        }
    }
    None
}

/// An address somebody may be reached at.
#[derive(Debug)]
struct Candidate {
    address: SocketAddr,
    kind: NetworkKind,
    seen: Instant,
}

/// Everything known about reaching one person.
#[derive(Debug)]
struct Route {
    candidates: Vec<Candidate>,
    link: Option<Link>,
    dialing: bool,
    failures: u32,
    /// When to dial next. While they are being dialed, that is because of an address which was
    /// found in the meantime.
    due: Option<Instant>,
    last_attempt: Option<Instant>,
    /// Set while the better one of two simultaneous connections is awaited.
    grace: Option<Instant>,
}

impl Route {
    const fn new() -> Self {
        Self {
            candidates: Vec::new(),
            link: None,
            dialing: false,
            failures: 0,
            due: None,
            last_attempt: None,
            grace: None,
        }
    }

    fn learn(&mut self, address: SocketAddr, kind: NetworkKind) {
        let seen = Instant::now();
        self.candidates.retain(|known| known.address != address);
        self.candidates.push(Candidate {
            address,
            kind,
            seen,
        });
        self.candidates.sort_by_key(|c| (c.kind, Reverse(c.seen)));
        let mut count = 0;
        self.candidates.retain(|candidate| {
            // Ways through somebody else last until somebody ends them.
            count += usize::from(candidate.kind != NetworkKind::Detour);
            candidate.kind == NetworkKind::Detour || count <= CANDIDATES
        });
    }

    /// Plans the next attempt after somebody has heard of an address, or has seen them there.
    fn plan(&mut self, is_known: bool, is_sighted: bool, head_start: Duration) {
        let now = Instant::now();
        let soon = now + head_start;
        if !is_known {
            self.failures = 0;
        }
        self.due = match self.due {
            // That is where they are being dialed.
            None if is_known && self.dialing => None,
            None => Some(soon),
            // A new address or a sign of life is a reason to try sooner.
            Some(due) if !is_known => Some(due.min(soon)),
            Some(due) if is_sighted => {
                let earliest = self.last_attempt.map_or(now, |at| at + SIGHTED_BACKOFF);
                Some(due.min(earliest.max(soon)))
            }
            due => due,
        };
    }

    /// They are being dialed from now on.
    fn begin(&mut self) {
        self.dialing = true;
        self.due = None;
        self.last_attempt = Some(Instant::now());
    }

    /// Nobody has answered.
    fn miss(&mut self) {
        self.dialing = false;
        self.failures = self.failures.saturating_add(1);
        let pause = Duration::from_secs(1 << self.failures.min(6)).min(MAX_BACKOFF);
        let next = Instant::now() + pause;
        // What was found in the meantime does not have to wait for that.
        self.due = Some(self.due.map_or(next, |due| due.min(next)));
        let lasts = |c: &Candidate| c.kind == NetworkKind::Detour;
        let is_fresh = |c: &Candidate| c.seen.elapsed() < STALE;
        self.candidates.retain(|c| lasts(c) || is_fresh(c));
    }

    /// Whether there is a connection that leads through nobody else.
    fn is_direct(&self) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.through().is_none())
    }

    /// Where to try now. Whoever is reached through somebody else may be found directly.
    fn addresses(&self) -> Vec<SocketAddr> {
        let candidates = self.candidates.iter().map(|candidate| candidate.address);
        let has_link = self.link.is_some();
        candidates
            .filter(|address| !has_link || !is_detour(address))
            .collect()
    }

    /// When this route needs attention.
    fn wake(&self) -> Option<Instant> {
        if self.dialing || self.is_direct() {
            return self.grace;
        }
        self.due.into_iter().chain(self.grace).min()
    }
}

struct Actor {
    me: PeerId,
    endpoint: Endpoint,
    /// The same for everybody who is reached through somebody else.
    tunnel: Endpoint,
    client: ClientConfig,
    config: watch::Sender<Arc<Config>>,
    attached: Vec<Network>,
    routes: HashMap<PeerId, Route>,
    events: mpsc::Sender<Event>,
    inputs: mpsc::WeakUnboundedSender<Input>,
    line: Arc<Line>,
    detours: Arc<Detours>,
}

impl Actor {
    async fn run(
        mut self,
        mut inputs: mpsc::UnboundedReceiver<Input>,
        mut reports: mpsc::Receiver<Report>,
    ) {
        loop {
            let wake = self.routes.values().filter_map(Route::wake).min();
            tokio::select! {
                input = inputs.recv() => match input {
                    Some(Input::Quit(done)) => {
                        self.quit().await;
                        // Whoever asked may have stopped waiting.
                        let _ = done.send(());
                        return;
                    }
                    Some(input) => self.handle(input).await,
                    None => return,
                },
                Some(report) = reports.recv() => match report {
                    Report::Sighted(peer, address) => self.learn(peer, address, true),
                    Report::Twin(address) => self.emit(Event::Twin(address)).await,
                    Report::Networks(attached) => {
                        self.attached.clone_from(&attached);
                        self.try_again();
                        self.emit(Event::Networks(attached)).await;
                    }
                },
                () = sleep_until(wake) => self.attend().await,
            }
        }
    }

    /// There is another network than before, or one is back. Whoever could not be reached may be
    /// there now, so nobody waits for their turn.
    fn try_again(&mut self) {
        let now = Instant::now();
        let away = self.routes.values_mut().filter(|route| !route.is_direct());
        for route in away.filter(|route| !route.candidates.is_empty()) {
            route.failures = 0;
            route.due = Some(now);
        }
    }

    async fn handle(&mut self, input: Input) {
        match input {
            // Others cannot know what an address means that only exists here.
            Input::Learn(_, address) if is_detour(&address) => {}
            Input::Learn(peer, address) => self.learn(peer, address, false),
            Input::Forget(peer) => {
                let is_here = |route: &Route| route.link.is_some();
                if !self.routes.get(&peer).is_some_and(is_here) {
                    self.routes.remove(&peer);
                }
            }
            Input::Detour {
                peer,
                through,
                is_open: true,
            } => {
                let address = self.detours.find(peer, through);
                self.learn(peer, address, false);
            }
            Input::Detour { peer, through, .. } => self.end_detour(peer, through).await,
            Input::Configure(config) => self.configure(*config).await,
            Input::Met {
                connection,
                gauge,
                incoming,
            } => self.meet(connection, gauge, incoming).await,
            Input::Missed(peer) => {
                if let Some(route) = self.routes.get_mut(&peer) {
                    route.miss();
                }
            }
            Input::Lost(peer, id, farewell) => self.lose(peer, id, farewell).await,
            Input::Quit(_) => {}
        }
    }

    async fn configure(&mut self, config: Config) {
        let before = self.config.send_replace(Arc::new(config));
        let config = Arc::clone(&self.config.borrow());
        let now = Instant::now();
        for (peer, route) in &mut self.routes {
            // The user did not want to have anything to do with them until now. They have been
            // told so, and do not try again for a while.
            if !before.admits(*peer) && config.admits(*peer) {
                route.due = Some(now);
            }
        }
        let unwanted: Vec<Link> = self
            .routes
            .values()
            .filter_map(|route| route.link.clone())
            .filter(|link| {
                !config.admits(link.peer()) || config.ignores(&self.attached, link.address().ip())
            })
            .collect();
        for link in unwanted {
            // If they are welcome again later, this is where they can be found.
            if let Some(route) = self.routes.get_mut(&link.peer()) {
                route.learn(link.address(), link.kind());
            }
            link.close(Closing::Refused);
            self.lose(link.peer(), link.id(), Farewell::Refused).await;
        }
    }

    /// Remembers an address, and plans to dial it when there is no connection.
    fn learn(&mut self, peer: PeerId, address: SocketAddr, sighted: bool) {
        let config = Arc::clone(&self.config.borrow());
        let address = link::canonical(address);
        if peer == self.me
            || !config.admits(peer)
            || config.ignores(&self.attached, address.ip())
            || address.port() == 0
        {
            return;
        }
        let kind = self.kind_towards(address);
        let route = self.routes.entry(peer).or_insert_with(Route::new);
        let known = route.candidates.iter().any(|c| c.address == address);
        route.learn(address, kind);
        let head_start = if self.me < peer { GATHER } else { HEAD_START };
        route.plan(known, sighted, head_start);
    }

    /// Dials everybody who is due and gives up on connections that never came.
    async fn attend(&mut self) {
        let now = Instant::now();
        let mut gone = Vec::new();
        for (&peer, route) in &mut self.routes {
            if route.grace.is_some_and(|grace| grace <= now) {
                route.grace = None;
                if route.link.is_none() {
                    gone.push(peer);
                }
            }
            let due = route.due.is_some_and(|due| due <= now);
            if !due || route.dialing || route.is_direct() {
                continue;
            }
            let addresses = route.addresses();
            if addresses.is_empty() {
                route.due = None;
                continue;
            }
            route.begin();
            let endpoints = (self.endpoint.clone(), self.tunnel.clone());
            let attempt = dial(endpoints, self.client.clone(), peer, addresses);
            let inputs = self.inputs.clone();
            tokio::spawn(async move {
                let input = attempt
                    .await
                    .map_or(Input::Missed(peer), |(connection, gauge)| Input::Met {
                        connection,
                        gauge,
                        incoming: None,
                    });
                if let Some(inputs) = inputs.upgrade() {
                    drop(inputs.send(input));
                }
            });
        }
        for peer in gone {
            let farewell = Farewell::Superseded;
            self.emit(Event::Down { peer, farewell }).await;
        }
    }

    /// Decides what happens with a connection that finished its handshake.
    async fn meet(
        &mut self,
        connection: Connection,
        gauge: Arc<Gauge>,
        incoming: Option<RecvStream>,
    ) {
        let dialed = incoming.is_none();
        let Some(peer) = link::authenticated(&connection) else {
            connection.close(Closing::Misbehaved.code(), b"");
            return;
        };
        let address = link::canonical(connection.remote_address());
        let config = Arc::clone(&self.config.borrow());
        let welcome =
            peer != self.me && config.admits(peer) && !config.ignores(&self.attached, address.ip());
        let route = self.routes.entry(peer).or_insert_with(Route::new);
        if dialed {
            route.dialing = false;
        }
        if !welcome {
            connection.close(Closing::Refused.code(), b"");
            return;
        }
        let is_detour = is_detour(&address);
        if let Some(existing) = &route.link {
            // Nobody needs a way through somebody else next to a direct one.
            if is_detour && existing.through().is_none() {
                connection.close(Closing::Duplicate.code(), b"");
                return;
            }
            // Nobody dials while connected, so a newer connection normally means
            // that the other side lost the older one. The exception is both sides
            // dialing at once, where both keep the one made by the lower id.
            let is_alike = existing.through().is_some() == is_detour;
            let crossed = is_alike && existing.dialed() != dialed && existing.age() < SIMULTANEOUS;
            let existing_is_preferred = existing.dialed() == (self.me < peer);
            if crossed && existing_is_preferred {
                connection.close(Closing::Duplicate.code(), b"");
                return;
            }
            existing.close(Closing::Duplicate);
        }

        let kind = if is_detour {
            NetworkKind::Detour
        } else {
            networks::kind_towards(&self.attached, address.ip())
        };
        tracing::info!(?peer, %address, ?kind, dialed, "connected");
        let shared = (Arc::clone(&self.line), Arc::clone(&self.detours));
        let (link, queue) = Link::new(peer, connection, gauge, shared, kind, dialed);
        if dialed {
            route.learn(address, kind);
        }
        if !is_detour {
            self.detours.meet(&link);
        }
        route.link = Some(link.clone());
        route.failures = 0;
        // Meanwhile, a direct way may be found.
        route.due = is_detour.then(|| Instant::now() + MAX_BACKOFF);
        route.grace = None;
        self.emit(Event::Up(link.clone())).await;

        let (events, inputs) = (self.events.clone(), self.inputs.clone());
        tokio::spawn(async move {
            let id = link.id();
            let farewell = link::drive(link, incoming, queue, events).await;
            if let Some(inputs) = inputs.upgrade() {
                drop(inputs.send(Input::Lost(peer, id, farewell)));
            }
        });
    }

    async fn lose(&mut self, peer: PeerId, id: usize, farewell: Farewell) {
        let Some(route) = self.routes.get_mut(&peer) else {
            return;
        };
        if route.link.as_ref().is_none_or(|link| link.id() != id) {
            return;
        }
        tracing::info!(?peer, ?farewell, "disconnected");
        let was_direct = route.is_direct();
        route.link = None;
        let now = Instant::now();
        let head_start = if self.me < peer { GATHER } else { HEAD_START };
        route.due = match farewell {
            // They will call when they are back.
            Farewell::Left => None,
            Farewell::Refused => Some(now + REFUSED_BACKOFF),
            Farewell::Superseded | Farewell::TimedOut | Farewell::Broken => Some(now + head_start),
        };
        if farewell == Farewell::Superseded {
            route.grace = Some(now + GRACE);
        } else {
            self.emit(Event::Down { peer, farewell }).await;
        }
        if was_direct {
            self.detours.part(peer);
            // Whoever was reached through them is gone as well.
            let behind = self.routes.iter().filter_map(|(other, route)| {
                let is_behind = |address| self.detours.through(address) == Some(peer);
                let mut candidates = route.candidates.iter();
                candidates.any(|c| is_behind(c.address)).then_some(*other)
            });
            for other in behind.collect::<Vec<_>>() {
                Box::pin(self.end_detour(other, peer)).await;
            }
        }
    }

    /// Somebody cannot be reached through somebody else any more.
    async fn end_detour(&mut self, peer: PeerId, through: PeerId) {
        let address = self.detours.find(peer, through);
        self.detours.forget(peer, through);
        let Some(route) = self.routes.get_mut(&peer) else {
            return;
        };
        route
            .candidates
            .retain(|candidate| candidate.address != address);
        let link = route.link.clone();
        if let Some(link) = link.filter(|link| link.through() == Some(through)) {
            link.close(Closing::Abandoned);
            self.lose(peer, link.id(), Farewell::Broken).await;
        }
    }

    fn kind_towards(&self, address: SocketAddr) -> NetworkKind {
        if is_detour(&address) {
            NetworkKind::Detour
        } else {
            networks::kind_towards(&self.attached, address.ip())
        }
    }

    async fn quit(&mut self) {
        for route in self.routes.values() {
            if let Some(link) = &route.link {
                link.close(Closing::Leaving);
            }
        }
        // First whoever hears it through somebody else.
        self.tunnel.close(Closing::Leaving.code(), b"");
        drop(tokio::time::timeout(Duration::from_millis(300), self.tunnel.wait_idle()).await);
        self.endpoint.close(Closing::Leaving.code(), b"");
        let goodbye = self.endpoint.wait_idle();
        drop(tokio::time::timeout(Duration::from_millis(500), goodbye).await);
    }

    async fn emit(&self, event: Event) {
        // The receiver only goes away when everything shuts down.
        drop(self.events.send(event).await);
    }
}

async fn sleep_until(wake: Option<Instant>) {
    match wake {
        Some(wake) => tokio::time::sleep_until(wake).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::net::UdpSocket;

    use super::*;

    #[test]
    fn a_new_way_does_not_wait_for_an_old_one() {
        let place = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let pause = |route: &Route| route.due.map(|due| due - Instant::now());
        let mut route = Route::new();
        route.learn(place(1), NetworkKind::Local);
        route.plan(false, true, GATHER);
        assert!(pause(&route) <= Some(GATHER));
        // The longer nobody answers, the longer it takes until the next attempt.
        for _ in 0..5 {
            route.begin();
            route.plan(true, true, GATHER);
            assert_eq!(route.due, None);
            route.miss();
        }
        assert!(pause(&route) > Some(Duration::from_secs(30)));
        // Now there is another way, while they are being dialed at the old address.
        route.begin();
        route.learn(place(2), NetworkKind::Detour);
        route.plan(false, false, GATHER);
        route.plan(true, true, GATHER);
        route.miss();
        assert!(pause(&route) <= Some(GATHER));
        // If that does not work either, it does not count as the sixth time.
        route.begin();
        route.miss();
        assert!(pause(&route) < Some(Duration::from_secs(5)));
    }

    /// Otherwise, somebody else would get what is meant for us, and nobody would notice.
    #[test]
    fn nobody_else_has_the_same_port() {
        let port = |socket: &UdpSocket| socket.local_addr().unwrap().port();
        let open = |_| UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let others: Vec<UdpSocket> = (0..60).map(open).collect();
        let taken: HashSet<u16> = others.iter().map(port).collect();
        // By chance, that used to happen to one of 300 on macOS.
        for _ in 0..3000 {
            assert!(!taken.contains(&port(&bind(0).unwrap())));
        }
        // Whoever wants a certain one gets another one.
        let ours = bind(port(&others[0])).unwrap();
        assert!(!taken.contains(&port(&ours)));
        // Everything that is sent there arrives.
        let there = (Ipv4Addr::LOCALHOST, port(&ours));
        others[1].send_to(b"hello", there).unwrap();
        ours.set_read_timeout(Some(DIAL_PATIENCE)).unwrap();
        let mut buffer = [0; 8];
        let (size, _) = ours.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..size], b"hello");
        // Neither can two of us have the same one.
        assert_ne!(port(&bind(port(&ours)).unwrap()), port(&ours));
    }
}
