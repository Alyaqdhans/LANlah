//! Finds peers on Tailscale, which carries neither broadcast nor multicast.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

use serde::Deserialize;

use crate::tools;

/// Places the command line tool is installed to, besides `PATH`.
const TOOLS: &[&str] = if cfg!(windows) {
    &[r"C:\Program Files\Tailscale\tailscale.exe"]
} else if cfg!(target_os = "macos") {
    &[
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/usr/local/bin/tailscale",
        "/opt/homebrew/bin/tailscale",
    ]
} else {
    &["/usr/bin/tailscale", "/usr/sbin/tailscale"]
};

#[derive(Deserialize)]
struct Status {
    #[serde(rename = "Peer", default)]
    peers: Option<HashMap<String, Node>>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(rename = "TailscaleIPs", default)]
    addresses: Option<Vec<IpAddr>>,
    #[serde(rename = "Online", default)]
    online: bool,
}

/// Addresses of the other computers in the tailnet that are online.
pub(crate) async fn peers() -> Vec<Ipv4Addr> {
    online(&tools::status("tailscale", TOOLS).await)
}

fn online(status: &[u8]) -> Vec<Ipv4Addr> {
    let Ok(status) = serde_json::from_slice::<Status>(status) else {
        return Vec::new();
    };
    status
        .peers
        .into_iter()
        .flatten()
        .filter(|(_, node)| node.online)
        .flat_map(|(_, node)| node.addresses.unwrap_or_default())
        .filter_map(|address| match address {
            IpAddr::V4(address) => Some(address),
            IpAddr::V6(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_online_peers_are_listed() {
        let status = br#"{
            "Version": "1.90.0", "BackendState": "Running",
            "Self": {"TailscaleIPs": ["100.64.0.1"], "Online": true},
            "Peer": {
                "nodekey:a": {"HostName": "desk", "TailscaleIPs": ["100.64.0.2", "fd7a:115c:a1e0::2"], "Online": true},
                "nodekey:b": {"HostName": "old", "TailscaleIPs": ["100.64.0.3"], "Online": false},
                "nodekey:c": {"HostName": "shared", "TailscaleIPs": null, "Online": true}
            }
        }"#;
        assert_eq!(online(status), [Ipv4Addr::new(100, 64, 0, 2)]);
    }

    #[test]
    fn a_stopped_tailscale_has_no_peers() {
        let nobody: [Ipv4Addr; 0] = [];
        assert_eq!(online(br#"{"BackendState":"Stopped","Peer":null}"#), nobody);
        assert_eq!(online(b"not running"), nobody);
    }
}
