//! Finds peers on `NetBird`, which carries neither broadcast nor multicast.

use std::net::Ipv4Addr;

use serde::Deserialize;

use crate::tools;

/// Places the command line tool is installed to, besides `PATH`.
const TOOLS: &[&str] = if cfg!(windows) {
    &[r"C:\Program Files\Netbird\netbird.exe"]
} else {
    &[
        "/usr/bin/netbird",
        "/usr/local/bin/netbird",
        "/opt/homebrew/bin/netbird",
    ]
};

/// `NetBird` only connects to a computer once there is something to send, so nobody knows
/// whether the others are there. Up to this many of them are called all the same. In the network
/// of a company, that would connect everybody with everybody.
const STRANGERS: usize = 50;

#[derive(Deserialize)]
struct Status {
    peers: Peers,
}

#[derive(Deserialize)]
struct Peers {
    /// Nothing instead of an empty list.
    #[serde(default)]
    details: Option<Vec<Node>>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(rename = "netbirdIp", default)]
    address: String,
    #[serde(default)]
    status: String,
}

/// Addresses of the other computers in the network that may be there.
pub(crate) async fn peers() -> Vec<Ipv4Addr> {
    reachable(&tools::status("netbird", TOOLS).await)
}

fn reachable(status: &[u8]) -> Vec<Ipv4Addr> {
    let Ok(status) = serde_json::from_slice::<Status>(status) else {
        return Vec::new();
    };
    let nodes = status.peers.details.unwrap_or_default();
    let is_small = nodes.len() <= STRANGERS;
    let nodes = nodes
        .iter()
        .filter(|node| is_small || node.status == "Connected");
    // Some versions write the length of the network behind the address.
    let address = |node: &Node| node.address.split('/').next()?.parse().ok();
    nodes.filter_map(address).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(nodes: &str) -> String {
        format!(
            r#"{{"peers":{{"total":3,"connected":1,"details":{nodes}}},
                "cliVersion":"0.86.0","daemonStatus":"Connected","netbirdIp":"100.92.1.1/16"}}"#
        )
    }

    #[test]
    fn everybody_who_may_be_there_is_listed() {
        let nodes = r#"[
            {"fqdn":"desk.netbird.cloud","netbirdIp":"100.92.1.2","status":"Connected"},
            {"fqdn":"linux.netbird.cloud","netbirdIp":"100.92.1.3/16","status":"Idle"},
            {"fqdn":"new.netbird.cloud","netbirdIp":"","status":"Connecting"}
        ]"#;
        let expected = [Ipv4Addr::new(100, 92, 1, 2), Ipv4Addr::new(100, 92, 1, 3)];
        assert_eq!(reachable(status(nodes).as_bytes()), expected);
    }

    #[test]
    fn in_a_large_network_nobody_is_woken_up() {
        let node =
            |number, status| format!(r#"{{"netbirdIp":"100.92.2.{number}","status":"{status}"}}"#);
        let mut nodes: Vec<_> = (1..=60).map(|number| node(number, "Idle")).collect();
        nodes.push(node(77, "Connected"));
        let nodes = format!("[{}]", nodes.join(","));
        let expected = [Ipv4Addr::new(100, 92, 2, 77)];
        assert_eq!(reachable(status(&nodes).as_bytes()), expected);
    }

    #[test]
    fn a_stopped_netbird_has_no_peers() {
        let nobody: [Ipv4Addr; 0] = [];
        assert_eq!(reachable(status("null").as_bytes()), nobody);
        assert_eq!(reachable(b"Daemon status: NeedsLogin"), nobody);
    }
}
