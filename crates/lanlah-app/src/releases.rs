//! Which version of LANlah is the newest one.
//!
//! At every start, once a day and when somebody presses a button, LANlah asks the page of the
//! project on GitHub, which answers with the address of the newest release. Then it can also ask
//! what is new in it. Nothing about the user is part of these questions, but GitHub sees where
//! they come from. The user can switch that off, and then LANlah asks nobody on the internet for
//! anything by itself. A newer version is only fetched if they want to have it.

use std::fmt::{self, Write as _};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ::aws_lc_rs::digest;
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
/// The same for a package, and how long nothing of it may arrive.
const LARGEST: u64 = 512 << 20;
const SILENCE: Duration = Duration::from_secs(30);
/// Where the project says which package is genuine.
const SUMS: &str = "SHA256SUMS.txt";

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
    #[error(transparent)]
    Disk(#[from] io::Error),
    #[error("this is not the package that the project has published")]
    Strange,
}

fn agent() -> Agent {
    agent_with(PATIENCE, None)
}

/// Follows links to other places if there is a number of them that is fine.
fn agent_with(patience: Duration, links: Option<u32>) -> Agent {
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
        .timeout_global(links.is_none().then_some(patience))
        .timeout_connect(Some(patience))
        .timeout_recv_response(Some(patience))
        // Where the release is says enough.
        .max_redirects(links.unwrap_or(0))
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

/// Fetches a package of a version into a folder, and says how much of it is here. If it is not
/// exactly what the project has published, nothing stays. This waits until all of it is here.
pub(crate) fn fetch(
    version: Version,
    name: &str,
    folder: &Path,
    share: impl Fn(f32),
) -> Result<PathBuf, AskError> {
    let agent = agent_with(SILENCE, Some(5));
    let place = format!(
        "{}/releases/download/v{version}",
        env!("CARGO_PKG_REPOSITORY")
    );
    let mut sums = agent.get(format!("{place}/{SUMS}")).call()?;
    let sums = sums.body_mut().with_config().limit(MOST).read_to_string()?;
    let sum = sum_of(&sums, name).ok_or(AskError::Nothing)?;

    let answer = agent.get(format!("{place}/{name}")).call()?;
    let size = answer.body().content_length();
    let mut body = answer
        .into_body()
        .into_with_config()
        .limit(LARGEST)
        .reader();
    std::fs::create_dir_all(folder)?;
    let path = folder.join(name);
    let written = write_down(&mut body, &path, |here| {
        share(
            size.map_or(0.0, |size| here as f32 / size.max(1) as f32)
                .min(1.0),
        );
    });
    match written {
        Ok(own) if own == sum => Ok(path),
        other => {
            // It must not be opened by mistake.
            let _ = std::fs::remove_file(&path);
            Err(other.map_or_else(AskError::Disk, |_strange| AskError::Strange))
        }
    }
}

/// Writes everything into a file and returns its sum.
fn write_down(from: &mut impl Read, path: &Path, here: impl Fn(u64)) -> io::Result<String> {
    let mut file = std::fs::File::create(path)?;
    let mut sum = digest::Context::new(&digest::SHA256);
    let mut part = vec![0; 1 << 16];
    let mut all = 0;
    loop {
        let length = from.read(&mut part)?;
        if length == 0 {
            break;
        }
        sum.update(&part[..length]);
        file.write_all(&part[..length])?;
        all += length as u64;
        here(all);
    }
    file.sync_all()?;
    let sum = sum.finish();
    Ok(sum.as_ref().iter().fold(String::new(), |mut text, byte| {
        // Writing into a text never fails.
        let _ = write!(text, "{byte:02x}");
        text
    }))
}

/// The sum of a package in a list of all of them, one per line and in front of its name.
fn sum_of(sums: &str, name: &str) -> Option<String> {
    let mut lines = sums.lines().filter_map(|line| line.split_once(' '));
    let (sum, _) = lines.find(|(_, other)| other.trim_start_matches([' ', '*']) == name)?;
    let is_sum = sum.len() == 64 && sum.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_sum.then(|| sum.to_ascii_lowercase())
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

    #[test]
    fn only_what_the_project_has_published_has_the_right_sum() {
        // Of "abc", as everybody can look up.
        let sum = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let sums = format!(
            "{}  other.msi\n{sum} *some.msi\nabc  short.msi\n",
            "0".repeat(64)
        );
        assert_eq!(sum_of(&sums, "some.msi").as_deref(), Some(sum));
        assert_eq!(sum_of(&sums, "short.msi"), None);
        assert_eq!(sum_of(&sums, "none.msi"), None);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("some.msi");
        assert_eq!(write_down(&mut &b"abc"[..], &path, |_| {}).unwrap(), sum);
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert_ne!(write_down(&mut &b"abd"[..], &path, |_| {}).unwrap(), sum);
    }

    #[test]
    #[ignore = "needs the internet"]
    fn a_package_arrives_whole() {
        let folder = tempfile::tempdir().unwrap();
        let name = "lanlah_1.0.0_arm64.deb";
        let last = std::cell::Cell::new(0.0);
        let path = fetch(version("1.0.0"), name, folder.path(), |share| {
            last.set(share)
        })
        .unwrap();
        assert_eq!(std::fs::metadata(path).unwrap().len(), 20_508_480);
        assert!((last.get() - 1.0).abs() < f32::EPSILON);
        assert!(fetch(version("1.0.0"), "none.deb", folder.path(), |_| {}).is_err());
    }
}
