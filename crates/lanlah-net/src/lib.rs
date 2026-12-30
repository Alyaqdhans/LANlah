//! Peer discovery and the encrypted mesh between LANlah clients.
//!
//! [`Mesh`] keeps one QUIC connection to every reachable person. There is no
//! server: clients find each other with [`discovery`], prove their identity with
//! the key that *is* their [`PeerId`] and then talk directly.
//!
//! Exactly one connection survives per pair. The side with the lower id dials
//! first; the other side follows a moment later in case a firewall only lets its
//! own calls through.

mod detour;
mod discovery;
mod flow;
mod line;
mod link;
mod mesh;
mod netbird;
mod networks;
mod question;
mod record;
mod tailscale;
mod tls;
mod tools;

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};
use std::io;
use std::net::{IpAddr, SocketAddr};

use lanlah_wire::control::Control;
use lanlah_wire::id::PeerId;

pub use crate::flow::{
    Backlog, Cut, Deal, Director, Ear, Fresh, Hearing, LAYERS, LOOK, Parcel, Part, Place, Probe,
    REMAINS, Reach, STEPS, Seat, Stuck, Upload, View, Waste, conduct, need,
};
pub use crate::line::{Line, measure};
pub use crate::link::{Farewell, Link, Quality};
pub use crate::mesh::Mesh;
pub use crate::networks::{Network, NetworkKind, attached, kind_towards};
pub use crate::question::{Answer, Hangup, Question, Reply};
pub use crate::record::{Past, Record, Second, Summary, Traffic};

/// Port that beacons are sent to unless configured otherwise.
///
/// The range 47101 to 47556 is not assigned to anyone by IANA.
pub const DISCOVERY_PORT: u16 = 47_101;
/// First port that is tried for connections unless configured otherwise.
pub const CONNECTION_PORT: u16 = 47_110;

/// The mesh could not be started.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NetError {
    /// No UDP port could be opened.
    #[error("no network port could be opened")]
    Bind(#[from] io::Error),
    /// The identity cannot be used for encryption.
    #[error("the identity was rejected by the encryption library")]
    Identity(#[from] rustls::Error),
    /// The encryption library lacks a mandatory cipher.
    #[error("the encryption library lacks a mandatory cipher")]
    Cipher(#[from] quinn::crypto::rustls::NoInitialCipherSuite),
}

/// How the mesh behaves. Everything except the connection port can change while
/// it is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// First port to try for connections.
    pub port: u16,
    /// Port that beacons are sent to. Must be the same for everybody.
    pub discovery_port: u16,
    /// Let strangers on the same networks find this user.
    pub visible: bool,
    /// Names of networks that must not be used.
    pub ignored_networks: BTreeSet<String>,
    /// Addresses or host names to call directly, optionally with a port.
    pub manual: Vec<String>,
    /// People who may connect even when this user is not visible.
    pub known: HashSet<PeerId>,
    /// People who may never connect.
    pub blocked: HashSet<PeerId>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: CONNECTION_PORT,
            discovery_port: DISCOVERY_PORT,
            visible: true,
            ignored_networks: BTreeSet::new(),
            manual: Vec::new(),
            known: HashSet::new(),
            blocked: HashSet::new(),
        }
    }
}

impl Config {
    /// Whether `peer` may connect to this user.
    fn admits(&self, peer: PeerId) -> bool {
        !self.blocked.contains(&peer) && (self.visible || self.known.contains(&peer))
    }

    /// Whether `address` lies in a network the user switched off.
    fn ignores(&self, attached: &[Network], address: IpAddr) -> bool {
        !self.ignored_networks.is_empty()
            && networks::towards(attached, address)
                .is_some_and(|network| self.ignored_networks.contains(&network.name))
    }
}

/// Something happened in the mesh.
#[derive(Debug)]
#[non_exhaustive]
pub enum Event {
    /// Somebody is connected. When they already were, this link replaces the
    /// previous one.
    Up(Link),
    /// Somebody is no longer connected.
    Down {
        /// Who it was.
        peer: PeerId,
        /// Why the connection ended.
        farewell: Farewell,
    },
    /// Somebody sent a message.
    Message {
        /// The connection it arrived on.
        link: Link,
        /// The message.
        message: Control,
    },
    /// The networks this computer is attached to changed.
    Networks(Vec<Network>),
    /// Somewhere else, somebody else uses the identity of the user, who is hopefully the user
    /// themselves. Nobody knows which of both to connect to. That is said every time it is
    /// noticed.
    Twin(SocketAddr),
}
