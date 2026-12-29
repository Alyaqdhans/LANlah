//! Finds other people on the attached networks.
//!
//! Every client *calls* out regularly: a tiny datagram to the broadcast address
//! and a multicast group of each network, and directly to Tailscale peers and to
//! addresses the user entered. Whoever hears a call *answers* the caller directly,
//! so two people meet even when only one of them can receive broadcasts.
//!
//! Beacons are hints, not proof. A forged one leads to a handshake that fails.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;

use lanlah_wire::id::PeerId;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};

use crate::networks::{self, Network, NetworkKind};
use crate::{Config, netbird, tailscale};

/// Multicast group for beacons, from the range reserved for private use.
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 76, 65);
/// How often the list of attached networks is compared with reality.
const REFRESH: Duration = Duration::from_secs(5);
/// Pauses between the first calls after something changed.
const EAGER: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];
/// Pause between calls once things have settled.
const STEADY: Duration = Duration::from_secs(10);
/// Every how many calls Tailscale and entered addresses are looked up again.
const LOOKUP_EVERY: u32 = 3;
/// How often one person gets an answer at most.
const ANSWER_GAP: Duration = Duration::from_millis(500);
/// Bookkeeping about answers is pruned beyond this size.
const ANSWERS: usize = 1024;

/// What a beacon asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Whoever hears this should answer.
    Call,
    /// Replies to a call.
    Answer,
}

/// Announces where a peer accepts connections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Beacon {
    kind: Kind,
    port: u16,
    peer: PeerId,
}

impl Beacon {
    const MAGIC: [u8; 7] = *b"LANlah\x01";
    const LEN: usize = Self::MAGIC.len() + 1 + 2 + 32;

    fn encode(self) -> [u8; Self::LEN] {
        let mut bytes = [0; Self::LEN];
        bytes[..7].copy_from_slice(&Self::MAGIC);
        bytes[7] = match self.kind {
            Kind::Call => 0,
            Kind::Answer => 1,
        };
        bytes[8..10].copy_from_slice(&self.port.to_le_bytes());
        bytes[10..].copy_from_slice(self.peer.as_bytes());
        bytes
    }

    /// Reads a beacon. Trailing bytes are left for future versions.
    fn decode(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(&Self::MAGIC)?;
        let (&kind, rest) = rest.split_first()?;
        let (port, rest) = rest.split_first_chunk::<2>()?;
        Some(Self {
            kind: match kind {
                0 => Kind::Call,
                1 => Kind::Answer,
                _ => return None,
            },
            port: u16::from_le_bytes(*port),
            peer: PeerId::from_slice(rest.get(..32)?)?,
        })
    }
}

/// What discovery tells the mesh.
#[derive(Debug)]
pub(crate) enum Report {
    /// The attached networks changed.
    Networks(Vec<Network>),
    /// Somebody claims to accept connections at an address.
    Sighted(PeerId, SocketAddr),
    /// The user does that themselves, but not here.
    Twin(SocketAddr),
}

/// A beacon as it arrived.
struct Heard {
    beacon: Beacon,
    from: SocketAddr,
    socket: Arc<UdpSocket>,
}

/// A socket together with the task that listens on it.
struct Ear {
    socket: Arc<UdpSocket>,
    listener: JoinHandle<()>,
}

impl Ear {
    fn listen(socket: UdpSocket, heard: mpsc::Sender<Heard>) -> Self {
        let socket = Arc::new(socket);
        let listener = tokio::spawn(listen(Arc::clone(&socket), heard));
        Self { socket, listener }
    }

    async fn send(&self, beacon: Beacon, to: SocketAddrV4) {
        if let Err(error) = self.socket.send_to(&beacon.encode(), to).await {
            tracing::trace!(%error, %to, "a beacon could not be sent");
        }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

async fn listen(socket: Arc<UdpSocket>, heard: mpsc::Sender<Heard>) {
    let mut buffer = [0; 256];
    loop {
        match socket.recv_from(&mut buffer).await {
            Ok((length, from)) => {
                let Some(beacon) = Beacon::decode(&buffer[..length]) else {
                    continue;
                };
                let socket = Arc::clone(&socket);
                let message = Heard {
                    beacon,
                    from,
                    socket,
                };
                if heard.send(message).await.is_err() {
                    return;
                }
            }
            // Windows reports unreachable destinations of earlier datagrams here.
            Err(error) => {
                tracing::trace!(%error, "a beacon could not be received");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        }
    }
}

/// The discovery task.
pub(crate) struct Discovery {
    me: PeerId,
    /// Where the mesh accepts connections.
    port: u16,
    config: watch::Receiver<Arc<Config>>,
    reports: mpsc::Sender<Report>,
    heard: mpsc::Sender<Heard>,
    /// The well-known port, shared with other users of this computer.
    common: Option<(u16, Ear)>,
    joined: HashSet<Ipv4Addr>,
    attached: Vec<Network>,
    /// One socket per usable network, so that each beacon leaves through it.
    stations: Vec<(Network, Ear)>,
    /// Addresses that are called directly.
    direct: watch::Sender<Vec<SocketAddrV4>>,
    answered: HashMap<PeerId, Instant>,
}

impl Discovery {
    /// Runs until the configuration sender is dropped.
    pub(crate) async fn run(
        me: PeerId,
        port: u16,
        config: watch::Receiver<Arc<Config>>,
        reports: mpsc::Sender<Report>,
    ) {
        let (heard, mut hearing) = mpsc::channel(256);
        let this = Self {
            me,
            port,
            config,
            reports,
            heard,
            common: None,
            joined: HashSet::new(),
            attached: Vec::new(),
            stations: Vec::new(),
            direct: watch::Sender::new(Vec::new()),
            answered: HashMap::new(),
        };
        this.serve(&mut hearing).await;
    }

    async fn serve(mut self, hearing: &mut mpsc::Receiver<Heard>) {
        let mut refresh = tokio::time::interval(REFRESH);
        refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut calls = 0_u32;
        let mut next_call = Instant::now();
        loop {
            tokio::select! {
                _ = refresh.tick() => {
                    if self.refresh().await {
                        calls = 0;
                        next_call = Instant::now();
                    }
                }
                () = tokio::time::sleep_until(next_call) => {
                    if calls.is_multiple_of(LOOKUP_EVERY) {
                        self.look_up();
                    }
                    self.call().await;
                    let pause = EAGER.get(calls as usize).copied().unwrap_or(STEADY);
                    calls = calls.saturating_add(1);
                    next_call = Instant::now() + pause;
                }
                Some(heard) = hearing.recv() => self.hear(heard).await,
                changed = self.config.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    self.refresh().await;
                    calls = 0;
                    next_call = Instant::now();
                }
            }
        }
    }

    /// Brings the sockets in line with the attached networks and the
    /// configuration. Returns whether anything changed.
    async fn refresh(&mut self) -> bool {
        let config = Arc::clone(&self.config.borrow_and_update());
        let attached = match tokio::task::spawn_blocking(networks::attached).await {
            Ok(Ok(attached)) => attached,
            Ok(Err(error)) => {
                tracing::warn!(%error, "the network adapters could not be listed");
                return false;
            }
            Err(_cancelled) => return false,
        };

        let mut changed = false;
        if self
            .common
            .as_ref()
            .is_none_or(|(port, _)| *port != config.discovery_port)
        {
            self.joined.clear();
            self.common = match shared_socket(config.discovery_port) {
                Ok(socket) => {
                    changed = true;
                    let ear = Ear::listen(socket, self.heard.clone());
                    Some((config.discovery_port, ear))
                }
                Err(error) => {
                    tracing::warn!(%error, port = config.discovery_port, "calls cannot be heard");
                    None
                }
            };
        }

        let usable = |network: &Network| !config.ignored_networks.contains(&network.name);
        let before = self.stations.len();
        self.stations
            .retain(|(network, _)| usable(network) && attached.contains(network));
        changed |= self.stations.len() != before;
        for network in attached.iter().filter(|network| usable(network)) {
            if self.stations.iter().any(|(known, _)| known == network) {
                continue;
            }
            match station_socket(network.address) {
                Ok(socket) => {
                    changed = true;
                    let ear = Ear::listen(socket, self.heard.clone());
                    self.stations.push((network.clone(), ear));
                }
                Err(error) => {
                    tracing::debug!(%error, network = %network.name, "a network cannot be used");
                }
            }
        }
        self.join_groups();

        if attached != self.attached {
            tracing::info!(networks = ?attached, "attached networks changed");
            self.attached.clone_from(&attached);
            self.report(Report::Networks(attached)).await;
        }
        changed
    }

    fn join_groups(&mut self) {
        let Some((_, common)) = &self.common else {
            return;
        };
        let current: HashSet<Ipv4Addr> = self
            .stations
            .iter()
            .map(|(network, _)| network.address)
            .collect();
        for gone in self.joined.difference(&current) {
            // The adapter may already have vanished together with its membership.
            drop(common.socket.leave_multicast_v4(GROUP, *gone));
        }
        self.joined = current
            .into_iter()
            .filter(|address| {
                self.joined.contains(address)
                    || common.socket.join_multicast_v4(GROUP, *address).is_ok()
            })
            .collect();
    }

    /// Finds out in the background which addresses to call directly.
    fn look_up(&self) {
        let config = Arc::clone(&self.config.borrow());
        let is_on = |kind| {
            let mut networks = self.stations.iter().map(|(network, _)| network.kind);
            config.visible && networks.any(|other| other == kind)
        };
        let on_tailscale = is_on(NetworkKind::Tailscale);
        let on_netbird = is_on(NetworkKind::NetBird);
        let direct = self.direct.clone();
        tokio::spawn(async move {
            let mut peers = Vec::new();
            if on_tailscale {
                peers.extend(tailscale::peers().await);
            }
            if on_netbird {
                peers.extend(netbird::peers().await);
            }
            let port = config.discovery_port;
            let mut addresses: Vec<_> = peers
                .into_iter()
                .map(|peer| SocketAddrV4::new(peer, port))
                .collect();
            for entry in &config.manual {
                addresses.extend(resolve(entry, config.discovery_port).await);
            }
            direct.send_replace(addresses);
        });
    }

    async fn call(&self) {
        let config = Arc::clone(&self.config.borrow());
        let beacon = Beacon {
            kind: Kind::Call,
            port: self.port,
            peer: self.me,
        };
        if config.visible {
            for (network, ear) in &self.stations {
                let Some(broadcast) = network.broadcast() else {
                    continue;
                };
                for address in [broadcast, Ipv4Addr::BROADCAST, GROUP] {
                    let to = SocketAddrV4::new(address, config.discovery_port);
                    ear.send(beacon, to).await;
                }
            }
        }
        // Calling from the well-known port to the well-known port lets the calls
        // of both sides open the way through two closed firewalls.
        if let Some((_, common)) = &self.common {
            let direct = self.direct.borrow().clone();
            for address in direct {
                common.send(beacon, address).await;
            }
        }
    }

    async fn hear(&mut self, heard: Heard) {
        let Heard {
            beacon,
            from,
            socket,
        } = heard;
        let config = Arc::clone(&self.config.borrow());
        if beacon.port == 0 || config.ignores(&self.attached, from.ip()) {
            return;
        }
        let address = SocketAddr::new(from.ip().to_canonical(), beacon.port);
        if beacon.peer == self.me {
            // What was sent to everybody also comes back.
            if beacon.port != self.port || !self.is_here(address.ip()).await {
                self.report(Report::Twin(address)).await;
            }
            return;
        }
        if !config.admits(beacon.peer) {
            return;
        }
        if beacon.kind == Kind::Call && self.may_answer(beacon.peer) {
            let answer = Beacon {
                kind: Kind::Answer,
                port: self.port,
                peer: self.me,
            };
            if let Err(error) = socket.send_to(&answer.encode(), from).await {
                tracing::debug!(%error, %from, "a call could not be answered");
            }
        }
        self.report(Report::Sighted(beacon.peer, address)).await;
    }

    /// Whether an address belongs to this computer.
    async fn is_here(&self, address: IpAddr) -> bool {
        let has = |networks: &[Network]| networks.iter().any(|own| own.address == address);
        if address.is_loopback() || has(&self.attached) {
            return true;
        }
        // It may have got another one a moment ago.
        let now = tokio::task::spawn_blocking(networks::attached).await;
        !matches!(now, Ok(Ok(networks)) if !has(&networks))
    }

    /// Several copies of one call arrive over broadcast and multicast; one
    /// answer is enough.
    fn may_answer(&mut self, peer: PeerId) -> bool {
        let now = Instant::now();
        if self.answered.len() > ANSWERS {
            self.answered.retain(|_, at| now - *at < ANSWER_GAP);
        }
        let last = self.answered.insert(peer, now);
        let too_soon = last.is_some_and(|at| now - at < ANSWER_GAP);
        if too_soon && let Some(last) = last {
            self.answered.insert(peer, last);
        }
        !too_soon
    }

    async fn report(&self, report: Report) {
        // The mesh only goes away when everything shuts down.
        drop(self.reports.send(report).await);
    }
}

/// Turns something the user typed into addresses to call.
async fn resolve(entry: &str, default_port: u16) -> Vec<SocketAddrV4> {
    let entry = entry.trim();
    if entry.is_empty() {
        return Vec::new();
    }
    let with_port = if entry.contains(':') {
        entry.to_owned()
    } else {
        format!("{entry}:{default_port}")
    };
    match tokio::net::lookup_host(&with_port).await {
        Ok(addresses) => addresses
            .filter_map(|address| match address.ip().to_canonical() {
                IpAddr::V4(ip) => Some(SocketAddrV4::new(ip, address.port())),
                IpAddr::V6(_) => None,
            })
            .collect(),
        Err(error) => {
            tracing::debug!(%error, entry, "an entered address could not be resolved");
            Vec::new()
        }
    }
}

fn datagram_socket() -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_nonblocking(true)?;
    socket.set_broadcast(true)?;
    Ok(socket)
}

/// The well-known port. Several users of one computer can listen on it at once.
fn shared_socket(port: u16) -> io::Result<UdpSocket> {
    let socket = datagram_socket()?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "solaris"), not(target_os = "illumos")))]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port).into())?;
    UdpSocket::from_std(socket.into())
}

/// A socket whose datagrams leave through the network `address` belongs to.
fn station_socket(address: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = datagram_socket()?;
    socket.bind(&SocketAddrV4::new(address, 0).into())?;
    socket.set_multicast_if_v4(&address)?;
    socket.set_multicast_loop_v4(true)?;
    UdpSocket::from_std(socket.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beacons_survive_the_wire_and_leave_room_to_grow() {
        let beacon = Beacon {
            kind: Kind::Answer,
            port: 47_101,
            peer: PeerId::from_bytes([9; 32]),
        };
        let mut bytes = beacon.encode().to_vec();
        assert_eq!(Beacon::decode(&bytes), Some(beacon));
        bytes.extend_from_slice(b"from the future");
        assert_eq!(Beacon::decode(&bytes), Some(beacon));
        assert_eq!(Beacon::decode(&bytes[..20]), None);
        assert_eq!(
            Beacon::decode(b"something else entirely, longer than a beacon"),
            None
        );
    }

    #[tokio::test]
    async fn entered_addresses_may_name_a_port() {
        let v4 = |a, b, c, d, port| SocketAddrV4::new(Ipv4Addr::new(a, b, c, d), port);
        assert_eq!(
            resolve(" 26.1.2.3 ", 47_100).await,
            [v4(26, 1, 2, 3, 47_100)]
        );
        assert_eq!(
            resolve("10.0.0.9:5000", 47_100).await,
            [v4(10, 0, 0, 9, 5000)]
        );
        assert_eq!(resolve("", 47_100).await, []);
    }
}
