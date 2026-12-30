//! The networks this computer is attached to.

use std::io;
use std::net::{IpAddr, Ipv4Addr};

use if_addrs::IfAddr;

/// What carries a network. The order is the order of preference when the same
/// person can be reached in several ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetworkKind {
    /// This computer talking to itself.
    Loopback,
    /// Cable or Wi-Fi.
    Local,
    /// Tailscale or a compatible control server.
    Tailscale,
    /// `NetBird`.
    NetBird,
    /// `ZeroTier`.
    ZeroTier,
    /// Any other tunnel, such as `WireGuard` or `OpenVPN`.
    Tunnel,
    /// Radmin VPN.
    Radmin,
    /// `LogMeIn` Hamachi.
    Hamachi,
    /// Networks between this computer and its virtual machines or containers.
    Virtual,
    /// None of them. Somebody who is in both networks hands everything on.
    Detour,
}

/// Address ranges that identify a virtual LAN whatever its adapter is called.
const RANGES: [(Ipv4Addr, u8, NetworkKind); 3] = [
    (Ipv4Addr::new(26, 0, 0, 0), 8, NetworkKind::Radmin),
    (Ipv4Addr::new(25, 0, 0, 0), 8, NetworkKind::Hamachi),
    (Ipv4Addr::new(100, 64, 0, 0), 10, NetworkKind::Tailscale),
];

/// Parts of adapter names, in lower case, that identify what is behind them.
const NAMES: [(&str, NetworkKind); 26] = [
    ("radmin", NetworkKind::Radmin),
    ("tailscale", NetworkKind::Tailscale),
    ("netbird", NetworkKind::NetBird),
    // Has addresses like Tailscale, but nothing else in common with it.
    ("cloudflare", NetworkKind::Tunnel),
    ("hamachi", NetworkKind::Hamachi),
    ("zerotier", NetworkKind::ZeroTier),
    ("vmware", NetworkKind::Virtual),
    ("vmnet", NetworkKind::Virtual),
    ("virtualbox", NetworkKind::Virtual),
    ("vboxnet", NetworkKind::Virtual),
    ("vethernet", NetworkKind::Virtual),
    ("hyper-v", NetworkKind::Virtual),
    ("docker", NetworkKind::Virtual),
    ("podman", NetworkKind::Virtual),
    ("virbr", NetworkKind::Virtual),
    ("veth", NetworkKind::Virtual),
    ("br-", NetworkKind::Virtual),
    ("wsl", NetworkKind::Virtual),
    ("wireguard", NetworkKind::Tunnel),
    ("openvpn", NetworkKind::Tunnel),
    ("nordlynx", NetworkKind::Tunnel),
    ("vpn", NetworkKind::Tunnel),
    ("utun", NetworkKind::Tunnel),
    ("tun", NetworkKind::Tunnel),
    ("tap", NetworkKind::Tunnel),
    ("ppp", NetworkKind::Tunnel),
];

impl NetworkKind {
    /// Classifies a network by the name of its adapter and its address.
    fn classify(name: &str, address: Ipv4Addr) -> Self {
        if address.is_loopback() {
            return Self::Loopback;
        }
        let name = name.to_lowercase();
        let known = NAMES.iter().find(|(part, _)| name.contains(part));
        let by_name = match known {
            // What `NetBird` calls its adapter, on a Mac and everywhere else.
            _ if name == "wt0" || name == "utun100" => Some(Self::NetBird),
            Some((_, kind)) => Some(*kind),
            None if name.starts_with("zt") => Some(Self::ZeroTier),
            None if name.starts_with("wg") => Some(Self::Tunnel),
            None => None,
        };
        // A Mac calls all tunnels alike, so the address says more about them.
        let is_vague = by_name.is_none() || (name.starts_with("utun") && name != "utun100");
        let by_range = Self::by_range(address).filter(|_| is_vague);
        by_range.or(by_name).unwrap_or(Self::Local)
    }

    fn by_range(address: Ipv4Addr) -> Option<Self> {
        RANGES
            .iter()
            .find(|(range, prefix, _)| same_network(*range, address, *prefix))
            .map(|(_, _, kind)| *kind)
    }
}

/// One address of this computer and the network behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// The name the operating system shows for the adapter.
    pub name: String,
    /// What carries the network.
    pub kind: NetworkKind,
    /// This computer's address in the network.
    pub address: Ipv4Addr,
    /// Length of the network prefix in bits.
    pub prefix: u8,
}

impl Network {
    /// Whether `address` belongs to this network.
    #[must_use]
    pub fn contains(&self, address: Ipv4Addr) -> bool {
        // Tailscale hands out single addresses; the peers are the whole range.
        if self.kind == NetworkKind::Tailscale {
            return NetworkKind::by_range(address) == Some(NetworkKind::Tailscale);
        }
        same_network(self.address, address, self.prefix)
    }

    /// Address that reaches everyone in the network, if it has one.
    #[must_use]
    pub fn broadcast(&self) -> Option<Ipv4Addr> {
        (self.prefix <= 30)
            .then(|| Ipv4Addr::from_bits(self.address.to_bits() | !mask(self.prefix)))
    }
}

fn mask(prefix: u8) -> u32 {
    u32::MAX
        .checked_shl(32 - u32::from(prefix.min(32)))
        .unwrap_or(0)
}

fn same_network(a: Ipv4Addr, b: Ipv4Addr, prefix: u8) -> bool {
    (a.to_bits() ^ b.to_bits()) & mask(prefix) == 0
}

/// Lists the networks this computer is attached to right now, without loopback.
///
/// # Errors
///
/// Fails when the operating system cannot list its adapters.
pub fn attached() -> io::Result<Vec<Network>> {
    let mut networks: Vec<Network> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter(|adapter| adapter.is_oper_up() && !adapter.is_loopback())
        .filter_map(|adapter| {
            let IfAddr::V4(v4) = &adapter.addr else {
                return None;
            };
            Some(Network {
                kind: NetworkKind::classify(&adapter.name, v4.ip),
                address: v4.ip,
                prefix: v4.prefixlen,
                name: adapter.name,
            })
        })
        .collect();
    networks.sort_by(|a, b| (a.kind, &a.name, a.address).cmp(&(b.kind, &b.name, b.address)));
    Ok(networks)
}

/// Finds the network that leads to `address`.
#[must_use]
pub fn towards(networks: &[Network], address: IpAddr) -> Option<&Network> {
    let IpAddr::V4(address) = address.to_canonical() else {
        return None;
    };
    networks
        .iter()
        .filter(|network| network.contains(address))
        .max_by_key(|network| network.prefix)
}

/// What kind of network leads to `address`, judging by the address alone when it
/// is not part of an attached network.
#[must_use]
pub fn kind_towards(networks: &[Network], address: IpAddr) -> NetworkKind {
    let address = address.to_canonical();
    if address.is_loopback() {
        return NetworkKind::Loopback;
    }
    if let Some(network) = towards(networks, address) {
        return network.kind;
    }
    match address {
        IpAddr::V4(address) => NetworkKind::by_range(address).unwrap_or(NetworkKind::Tunnel),
        IpAddr::V6(_) => NetworkKind::Local,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(name: &str, address: [u8; 4], prefix: u8) -> Network {
        let address = Ipv4Addr::from(address);
        Network {
            name: name.to_owned(),
            kind: NetworkKind::classify(name, address),
            address,
            prefix,
        }
    }

    #[test]
    fn virtual_lans_are_recognised() {
        let kind = |name, address| network(name, address, 24).kind;
        assert_eq!(kind("Radmin VPN", [26, 1, 2, 3]), NetworkKind::Radmin);
        assert_eq!(kind("Ethernet 5", [26, 1, 2, 3]), NetworkKind::Radmin);
        assert_eq!(kind("tailscale0", [100, 100, 1, 1]), NetworkKind::Tailscale);
        assert_eq!(kind("utun4", [100, 100, 1, 1]), NetworkKind::Tailscale);
        assert_eq!(kind("utun4", [10, 0, 0, 2]), NetworkKind::Tunnel);
        assert_eq!(kind("utun100", [100, 92, 1, 1]), NetworkKind::NetBird);
        assert_eq!(kind("wt0", [100, 92, 1, 1]), NetworkKind::NetBird);
        assert_eq!(kind("CloudflareWARP", [100, 96, 0, 7]), NetworkKind::Tunnel);
        assert_eq!(kind("ztabcdef", [10, 147, 1, 1]), NetworkKind::ZeroTier);
        assert_eq!(kind("wg0", [10, 0, 0, 2]), NetworkKind::Tunnel);
        assert_eq!(
            kind("VMware Network Adapter VMnet8", [192, 168, 9, 1]),
            NetworkKind::Virtual
        );
        assert_eq!(kind("Wi-Fi", [192, 168, 1, 7]), NetworkKind::Local);
        assert_eq!(kind("enp3s0", [10, 1, 1, 7]), NetworkKind::Local);
    }

    #[test]
    fn broadcast_addresses_follow_the_prefix() {
        assert_eq!(
            network("Wi-Fi", [192, 168, 1, 7], 24).broadcast(),
            Some(Ipv4Addr::new(192, 168, 1, 255))
        );
        assert_eq!(
            network("Radmin VPN", [26, 9, 8, 7], 8).broadcast(),
            Some(Ipv4Addr::new(26, 255, 255, 255))
        );
        assert_eq!(
            network("tailscale0", [100, 100, 1, 1], 32).broadcast(),
            None
        );
    }

    #[test]
    fn addresses_are_matched_to_the_closest_network() {
        let networks = [
            network("Office", [10, 0, 0, 5], 8),
            network("Lab", [10, 1, 0, 5], 16),
            network("tailscale0", [100, 100, 1, 1], 32),
        ];
        let name = |ip: [u8; 4]| towards(&networks, IpAddr::from(ip)).map(|n| n.name.as_str());
        assert_eq!(name([10, 1, 7, 7]), Some("Lab"));
        assert_eq!(name([10, 9, 7, 7]), Some("Office"));
        assert_eq!(name([100, 70, 1, 1]), Some("tailscale0"));
        assert_eq!(name([8, 8, 8, 8]), None);
        assert_eq!(
            kind_towards(&networks, IpAddr::from([26, 1, 1, 1])),
            NetworkKind::Radmin
        );
    }

    #[test]
    fn this_computer_can_list_its_networks() {
        let networks = attached().unwrap();
        assert!(
            networks
                .iter()
                .all(|network| !network.address.is_loopback())
        );
    }
}
