//! Which version of LANlah is the newest one.
//!
//! By itself, LANlah asks nobody on the internet for anything. If the user allows it, or presses
//! a button, it asks the page of the project on GitHub, which answers with the address of the
//! newest release. Then it can also ask what is new in it. Nothing about the user is part of these
//! questions, but GitHub sees where they come from.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use lanlah_engine::VERSION;
use rustls::crypto::aws_lc_rs;
use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Where everybody finds the newest release.
pub(crate) const PLACE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest");
/// How long an answer may take, and how many bytes it may have.
const PATIENCE: Duration = Duration::from_secs(20);
const MOST: u64 = 1 << 20;

/// The number of a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) struct Version([u16; 3]);

impl Version {
    /// Understands three numbers and nothing else. Whatever says more than that is still being
    /// tried out.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut number = || {
            let part = parts.next()?;
            let is_number =
                (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
            is_number.then(|| part.parse().ok())?
        };
        let version = Self([number()?, number()?, number()?]);
        parts.next().is_none().then_some(version)
    }

    /// The one that is running.
    pub(crate) fn own() -> Option<Self> {
        Self::parse(VERSION)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Why nobody knows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AskError {
    #[error(transparent)]
    Web(#[from] ureq::Error),
    #[error("there is no release")]
    Nothing,
}

fn agent() -> Agent {
    let security = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(aws_lc_rs::default_provider()))
        // What this computer trusts is newer than what LANlah would bring along.
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(security)
        .https_only(true)
        .user_agent("LANlah")
        .timeout_global(Some(PATIENCE))
        // Where the release is says enough.
        .max_redirects(0)
        .build()
        .into()
}

/// Asks for the newest release. This waits for the answer.
pub(crate) fn ask() -> Result<Version, AskError> {
    let answer = agent().head(PLACE).call()?;
    let place = answer.headers().get("location");
    let place = place.and_then(|place| place.to_str().ok());
    place.and_then(named).ok_or(AskError::Nothing)
}

/// Asks what is new in a version and in those before it, in Arabic or in English. This waits for
/// the answer.
pub(crate) fn changes(version: Version, is_arabic: bool) -> Result<String, AskError> {
    let agent = agent();
    let files = env!("CARGO_PKG_REPOSITORY").replacen("github.com", "raw.githubusercontent.com", 1);
    let names = ["CHANGELOG.ar.md", "CHANGELOG.md"];
    for name in names.into_iter().skip(usize::from(!is_arabic)) {
        match agent.get(format!("{files}/v{version}/{name}")).call() {
            Ok(mut answer) => {
                let text = answer.body_mut().with_config().limit(MOST);
                return Ok(text.read_to_string()?);
            }
            // Then there is only the English one.
            Err(ureq::Error::StatusCode(404)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Err(AskError::Nothing)
}

/// The version at the end of the address of a release.
fn named(place: &str) -> Option<Version> {
    let (_, version) = place.rsplit_once("/v")?;
    Version::parse(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_numbers_and_not_words() {
        assert!(version("0.10.0") > version("0.9.12"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("0.6.0").to_string(), "0.6.0");
        assert!(Version::own().is_some());
        for nonsense in [
            "",
            "0.6",
            "0.6.0.1",
            "0.6.0-rc.1",
            "v0.6.0",
            "0.6.x",
            "0..6",
            "+1.0.0",
            "1.0.99999",
            "١.٠.٠",
        ] {
            assert_eq!(Version::parse(nonsense), None, "{nonsense}");
        }
    }

    #[test]
    fn the_address_of_a_release_names_it() {
        let place = "https://github.com/Alyaqdhans/LANlah/releases/tag/v0.6.1";
        assert_eq!(named(place), Some(version("0.6.1")));
        // That is where GitHub leads to if there is no release.
        assert_eq!(named("https://github.com/Alyaqdhans/LANlah/releases"), None);
    }

    #[test]
    #[ignore = "it asks GitHub"]
    fn github_knows_the_newest_one() {
        let newest = ask().unwrap();
        assert!(newest >= version("0.8.0"), "{newest}");
        // That one only says in English what is new.
        for is_arabic in [false, true] {
            let changes = changes(version("0.8.0"), is_arabic).unwrap();
            assert!(changes.contains("## 0.8.0"), "{changes}");
        }
        let nothing = changes(version("0.0.1"), true);
        assert!(matches!(nothing, Err(AskError::Nothing)));
    }
}
