//! Servers on the internet, as far as a plugin has named them and the user has allowed that.

use std::collections::BTreeSet;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rustls::crypto::aws_lc_rs;
use ureq::Agent;
use ureq::http::{HeaderMap, Method, Uri};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::types::{Fault, Request, Response};

/// How long an answer may take.
const PATIENCE: Duration = Duration::from_secs(30);
/// The most that anybody gets to hear.
const MOST: u64 = 8 << 20;
/// Servers that send somebody on, one after the other.
const TURNS: usize = 5;
/// What a plugin cannot say in its own name.
const RESERVED: [&str; 6] = [
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "user-agent",
    "proxy-authorization",
];

/// Gets a file for LANlah itself, of up to `most` bytes. Whoever keeps it may send us on, but only
/// over TLS.
pub(crate) fn download(address: &str, most: u64) -> Result<Vec<u8>, ureq::Error> {
    let question = agent().get(address).config().max_redirects(4);
    let mut answer = question.http_status_as_error(true).build().call()?;
    answer.body_mut().with_config().limit(most).read_to_vec()
}

fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let security = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(aws_lc_rs::default_provider()))
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        Agent::config_builder()
            .tls_config(security)
            .https_only(true)
            .user_agent("LANlah plugin")
            .timeout_global(Some(PATIENCE))
            // Every single one is looked at before anybody goes there.
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into()
    })
}

/// Whether an address belongs to this computer or to the network around it. Nothing there has
/// a name on the internet, except to fool somebody.
fn is_inside(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                // Those of Tailscale and of carriers, and those of Radmin VPN.
                || (a == 100 && (64..128).contains(&b))
                || a == 26
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

/// Whether a plugin can go to an address: over TLS, to a server that it has named.
fn check(address: &Uri, servers: &BTreeSet<String>) -> Result<String, Fault> {
    let is_plain = address.port().is_none_or(|port| port.as_u16() == 443);
    let has_user = address
        .authority()
        .is_some_and(|authority| authority.as_str().contains('@'));
    if address.scheme_str() != Some("https") || !is_plain || has_user {
        return Err(Fault::wrong("an address begins with https://"));
    }
    let server = address.host().unwrap_or_default().to_ascii_lowercase();
    if servers.contains(&server) {
        Ok(server)
    } else {
        Err(Fault::wrong(format!("plugin.toml does not name {server}")))
    }
}

/// The server that an address leads to, if a plugin can go there.
pub(crate) fn server(address: &str, servers: &BTreeSet<String>) -> Result<String, Fault> {
    let address = address.parse();
    let address = address.map_err(|_odd| Fault::wrong("this is not an address"))?;
    check(&address, servers)
}

/// Asks a server for something, and waits for the answer.
pub(crate) fn fetch(request: Request, servers: &BTreeSet<String>) -> Result<Response, Fault> {
    let method: Method = match request.method.as_str() {
        "GET" => Method::GET,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "PATCH" => Method::PATCH,
        "DELETE" => Method::DELETE,
        _ => return Err(Fault::wrong("method: GET, POST, PUT, PATCH or DELETE")),
    };
    let mut address: Uri = request
        .address
        .parse()
        .map_err(|_odd| Fault::wrong("this is not an address"))?;
    let mut method = method;
    let mut body = request.body;
    for _ in 0..TURNS {
        let server = check(&address, servers)?;
        let mut places = (server.as_str(), 443)
            .to_socket_addrs()
            .map_err(Fault::failed)?;
        if places.any(|place| is_inside(place.ip())) {
            return Err(Fault::failed(format!(
                "{server} leads into the own network"
            )));
        }
        let mut question = ureq::http::Request::builder()
            .method(method.clone())
            .uri(&address);
        for (name, value) in &request.headers {
            if !RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
                question = question.header(name, value);
            }
        }
        let question = question.body(body.clone()).map_err(Fault::failed)?;
        let answer = agent().run(question).map_err(Fault::failed)?;
        let status = answer.status();
        let next = answer.headers().get("location");
        if let Some(next) = next.filter(|_| status.is_redirection()) {
            let next = next.to_str().map_err(Fault::failed)?;
            address = follow(&address, next)?;
            if !matches!(status.as_u16(), 307 | 308) {
                (method, body) = (Method::GET, Vec::new());
            }
            continue;
        }
        let headers = headers(answer.headers());
        let body = answer.into_body().into_with_config();
        let body = body.limit(MOST).read_to_vec().map_err(Fault::failed)?;
        return Ok(Response {
            status: status.as_u16(),
            headers,
            body,
        });
    }
    Err(Fault::failed("one server leads to the next without end"))
}

/// Where a server sends somebody on to.
fn follow(from: &Uri, to: &str) -> Result<Uri, Fault> {
    let address = if to.starts_with('/') && !to.starts_with("//") {
        let server = from.host().unwrap_or_default();
        format!("https://{server}{to}")
    } else {
        to.to_owned()
    };
    address
        .parse()
        .map_err(|_odd| Fault::failed("the server leads nowhere"))
}

fn headers(all: &HeaderMap) -> Vec<(String, String)> {
    let all = all.iter().take(100);
    let readable = all.filter_map(|(name, value)| {
        let value = value.to_str().ok()?;
        Some((name.to_string(), value.to_owned()))
    });
    readable.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_only_gets_where_it_said_it_would_go() {
        let servers = BTreeSet::from(["api.example.org".to_owned()]);
        let is_fine = |address: &str| check(&address.parse().unwrap(), &servers).is_ok();
        assert!(is_fine("https://api.example.org/v1?x=1"));
        assert!(is_fine("https://API.example.org:443/"));
        for bad in [
            "http://api.example.org/",
            "https://example.org/",
            "https://evil.org/api.example.org",
            "https://api.example.org.evil.org/",
            "https://api.example.org:8443/",
            "https://api.example.org@evil.org/",
            "https://user@api.example.org/",
        ] {
            assert!(!is_fine(bad), "{bad}");
        }
        let from: Uri = "https://api.example.org/a".parse().unwrap();
        let to = |place| follow(&from, place).unwrap().to_string();
        assert_eq!(to("/b"), "https://api.example.org/b");
        // That is looked at like everything else.
        assert_eq!(to("https://evil.org/"), "https://evil.org/");
    }

    #[test]
    fn nobody_gets_into_the_own_network() {
        for inside in [
            "127.0.0.1",
            "192.168.1.1",
            "10.0.0.1",
            "172.16.0.1",
            "169.254.1.1",
            "0.0.0.0",
            "100.100.1.1",
            "26.1.2.3",
            "::1",
            "fe80::1",
            "fd7a::1",
            "::ffff:192.168.1.1",
        ] {
            assert!(is_inside(inside.parse().unwrap()), "{inside}");
        }
        for outside in ["1.1.1.1", "140.82.121.4", "2606:4700::1111"] {
            assert!(!is_inside(outside.parse().unwrap()), "{outside}");
        }
    }
}
