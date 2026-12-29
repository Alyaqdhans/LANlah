//! The list of plugins that others have shared: what is in it, and how safe every one of them is.
//!
//! Whoever keeps the list signs it, and every plugin in it. So it does not matter who passes them
//! on: the website of the project, if the user allows LANlah to ask there, or somebody nearby.
//! GitHub builds these plugins from their public source, tries them and rates them, see
//! `docs/plugins.md`. What this list says about a plugin is about exactly that file.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use data_encoding::HEXLOWER;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use lanlah_engine::Paths;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::identity::{Identity, Signature};
use serde::{Deserialize, Serialize};

use crate::manifest::{Words, version};
use crate::needs::Need;
use crate::package::{MAX_FILE, Package, PackageError, write_whole};
use crate::web;

/// Who signs the list and every plugin in it.
const KEEPER: &str = "lzndutfpcl6ejnycr6ebmx6rf5hvee447juh3exepbfja3727ota";
/// Where the newest list is, with its signature next to it.
const PLACE: &str = "https://alyaqdhans.github.io/LANlah-plugins/";
/// What people see there.
pub const PAGE: &str = "https://alyaqdhans.github.io/LANlah/plugins/";
/// Keeps signatures of the list apart from those of everything else.
const CONTEXT: &[u8] = b"LANlah list of plugins, version 1\n";
/// The largest list that anybody looks at.
pub const MAX_LIST: usize = 4 << 20;
/// Most plugins in it.
const MAX_OFFERS: usize = 10_000;
/// The version of the list that this LANlah understands.
const FORMAT: u32 = 1;

/// The list cannot be used, or a plugin from it.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MarketError {
    /// Nobody answers.
    #[error("nobody answers: {0}")]
    Web(String),
    /// It was not signed by whoever keeps it, or was changed after that.
    #[error("the signature does not fit")]
    Forged,
    /// It cannot be read.
    #[error("the list cannot be read: {0}")]
    Malformed(String),
    /// A newer LANlah is needed for it.
    #[error("this list is for a newer version of LANlah")]
    TooNew,
    /// What has come is not what the list describes.
    #[error("this is not the plugin that the list describes")]
    Other,
    /// It is no plugin.
    #[error(transparent)]
    Package(#[from] PackageError),
    /// There is no room for it.
    #[error("it cannot be stored: {0}")]
    File(#[from] std::io::Error),
}

/// Why a plugin has a part of its points, or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    /// How many it has.
    pub points: u8,
    /// How many there are for that.
    pub most: u8,
    /// Why.
    pub why: Words,
}

/// How safe a plugin is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    /// From 0 to 10.
    pub points: u8,
    /// Where they come from.
    pub reasons: Vec<Reason>,
}

/// A plugin in the list, in its newest version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// How it is called everywhere.
    pub id: String,
    /// Three numbers.
    pub version: String,
    /// What people call it.
    pub name: Words,
    /// What it is good for.
    pub about: Words,
    /// One of the icons of LANlah.
    #[serde(default)]
    pub icon: Option<String>,
    /// Who has made it, as they call themselves.
    pub author: String,
    /// The licence, as an SPDX expression.
    pub license: String,
    /// The page with exactly the source that it was built from.
    pub source: String,
    /// Where the file is.
    pub file: String,
    /// The hash of everything in it.
    pub hash: String,
    /// How large the file is, in bytes.
    pub size: u64,
    /// What it needs, by the names in `plugin.toml`.
    #[serde(default)]
    pub needs: Vec<String>,
    /// The servers that it talks to.
    #[serde(default)]
    pub web: BTreeSet<String>,
    /// What it brings, such as `colours`, `noise` or `card`.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// How safe it is.
    pub rating: Rating,
    /// When its first version has come into the list, in milliseconds since 1970.
    pub added: u64,
    /// How many people like it. That says nothing about safety.
    #[serde(default)]
    pub stars: u32,
    /// Why nobody can add it at the moment, if that is so.
    #[serde(default)]
    pub rests: Option<Words>,
}

impl Offer {
    /// What it needs, as far as this LANlah knows that.
    pub fn needs(&self) -> impl Iterator<Item = Need> {
        let all = Need::ALL.into_iter();
        all.filter(|need| self.needs.iter().any(|name| name == need.name()))
    }

    /// Whether it is newer than another version.
    #[must_use]
    pub fn is_newer_than(&self, other: &str) -> bool {
        version(&self.version) > version(other)
    }

    /// How LANlah knows it once it is there.
    #[must_use]
    pub fn plugin(&self) -> PluginId {
        PluginId {
            author: keeper(),
            name: self.id.clone(),
        }
    }
}

/// A plugin that does harm. LANlah stops it wherever it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Harm {
    /// How it is called in the list, or with the key of its author if it never was in there.
    pub plugin: String,
    /// The versions that do so. All of them if there is none here.
    #[serde(default)]
    pub versions: Vec<String>,
    /// What it does.
    pub why: Words,
}

/// The list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Market {
    /// How the list is written.
    pub format: u32,
    /// When it was made, in milliseconds since 1970. A newer one takes the place of an older one.
    pub made: u64,
    /// Everything in it.
    pub plugins: Vec<Offer>,
    /// What nobody should have.
    #[serde(default)]
    pub harmful: Vec<Harm>,
}

fn keeper() -> PeerId {
    let keeper = KEEPER.parse();
    keeper.unwrap_or_else(|_odd| unreachable!("a test makes sure that this is a key"))
}

impl Market {
    /// Reads a list, whoever has made it.
    ///
    /// # Errors
    ///
    /// Fails if it is none, or if a newer LANlah is needed for it.
    pub fn read(content: &[u8]) -> Result<Self, MarketError> {
        #[derive(Deserialize)]
        struct Head {
            format: u32,
        }

        let odd = |error: serde_json::Error| MarketError::Malformed(error.to_string());
        let head: Head = serde_json::from_slice(content).map_err(odd)?;
        if head.format > FORMAT {
            return Err(MarketError::TooNew);
        }
        let market: Self = serde_json::from_slice(content).map_err(odd)?;
        let is_sound = |offer: &Offer| {
            let points = offer.rating.reasons.iter().map(|reason| reason.points);
            version(&offer.version).is_some()
                && offer.file.starts_with("https://")
                && offer.source.starts_with("https://")
                && offer.rating.points <= 10
                && points.sum::<u8>() == offer.rating.points
        };
        if market.plugins.len() > MAX_OFFERS {
            return Err(MarketError::Malformed("there is too much in it".to_owned()));
        }
        if let Some(odd) = market.plugins.iter().find(|offer| !is_sound(offer)) {
            return Err(MarketError::Malformed(format!("{} makes no sense", odd.id)));
        }
        Ok(market)
    }

    /// A plugin by its name.
    #[must_use]
    pub fn offer(&self, id: &str) -> Option<&Offer> {
        self.plugins.iter().find(|offer| offer.id == id)
    }

    /// The offer that this plugin came from. One with the same name from somewhere else has
    /// nothing to do with it.
    #[must_use]
    pub fn origin(&self, plugin: &PluginId) -> Option<&Offer> {
        self.offer(&plugin.name)
            .filter(|_| plugin.author == keeper())
    }

    /// Why nobody should have this version of a plugin, if that is so.
    #[must_use]
    pub fn harm(&self, plugin: &PluginId, version: &str) -> Option<&Harm> {
        let whole = plugin.to_string();
        let is_listed = plugin.author == keeper();
        self.harmful.iter().find(|harm| {
            let is_it = harm.plugin == whole || is_listed && harm.plugin == plugin.name;
            is_it && (harm.versions.is_empty() || harm.versions.iter().any(|one| one == version))
        })
    }
}

/// A list together with the signature of its keeper, as it is passed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// What it says.
    pub content: Vec<u8>,
    /// The signature, in hexadecimal digits.
    pub signature: String,
}

/// Signs a list, for whoever keeps one.
#[must_use]
pub fn sign(content: &[u8], keeper: &Identity) -> String {
    let signature = keeper.sign(&[CONTEXT, content].concat());
    HEXLOWER.encode(signature.as_bytes())
}

impl Signed {
    /// Reads the list if its keeper has signed exactly this.
    ///
    /// # Errors
    ///
    /// Fails if somebody has changed it, or if it cannot be read.
    pub fn open(&self) -> Result<Market, MarketError> {
        self.open_by(&keeper())
    }

    fn open_by(&self, keeper: &PeerId) -> Result<Market, MarketError> {
        if self.content.len() > MAX_LIST {
            return Err(MarketError::Malformed("it is too large".to_owned()));
        }
        let signature = HEXLOWER.decode(self.signature.trim().as_bytes()).ok();
        let signature = signature.and_then(|bytes| Signature::from_slice(&bytes));
        let signature = signature.ok_or(MarketError::Forged)?;
        if !signature.verify(keeper, &[CONTEXT, &self.content].concat()) {
            return Err(MarketError::Forged);
        }
        Market::read(&self.content)
    }

    /// Packs the list for others. Its signature stands in the first line.
    #[must_use]
    pub fn pack(&self) -> Vec<u8> {
        let mut packer = GzEncoder::new(Vec::new(), Compression::best());
        let parts = [self.signature.trim().as_bytes(), b"\n", &self.content];
        let written = parts.iter().try_for_each(|part| packer.write_all(part));
        // There is always room in memory.
        written.and_then(|()| packer.finish()).unwrap_or_default()
    }

    /// Takes what somebody has passed on out of its wrapping. That says nothing about whether it
    /// can be believed.
    ///
    /// # Errors
    ///
    /// Fails if this is something else, or if there is too much in it.
    pub fn unpack(packed: &[u8]) -> Result<Self, MarketError> {
        let odd = |error: std::io::Error| MarketError::Malformed(error.to_string());
        let mut whole = Vec::new();
        let limit = MAX_LIST as u64 + 200;
        GzDecoder::new(packed)
            .take(limit)
            .read_to_end(&mut whole)
            .map_err(odd)?;
        let line = whole.iter().position(|byte| *byte == b'\n');
        let line = line.ok_or(MarketError::Forged)?;
        let content = whole.split_off(line + 1);
        let signature = String::from_utf8(whole).map_err(|_odd| MarketError::Forged)?;
        let signature = signature.trim().to_owned();
        Ok(Self { content, signature })
    }

    fn places(paths: &Paths) -> [PathBuf; 2] {
        let folder = paths.data().join("plugins");
        [folder.join("list.json"), folder.join("list.sig")]
    }

    /// The list that was here the last time.
    #[must_use]
    pub fn load(paths: &Paths) -> Option<Self> {
        let [content, signature] = Self::places(paths);
        Some(Self {
            content: fs::read(content).ok()?,
            signature: fs::read_to_string(signature).ok()?,
        })
    }

    /// Keeps it for the next time.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub fn store(&self, paths: &Paths) -> std::io::Result<()> {
        let [content, signature] = Self::places(paths);
        fs::create_dir_all(content.parent().unwrap_or(&content))?;
        write_whole(&content, &self.content)?;
        write_whole(&signature, self.signature.as_bytes())
    }

    /// Asks the website for the newest list, and waits for the answer. Nothing if it is the one
    /// that is `known` already.
    ///
    /// # Errors
    ///
    /// Fails if nobody answers. What has come is only believed once it was [opened](Self::open).
    pub fn fetch(known: Option<&Self>) -> Result<Option<Self>, MarketError> {
        let ask = |name: &str| {
            let answer = web::download(&format!("{PLACE}{name}"), MAX_LIST as u64);
            answer.map_err(|error| MarketError::Web(error.to_string()))
        };
        // It is short, and says whether there is anything new.
        let signature = String::from_utf8(ask("index.sig")?).map_err(|_odd| MarketError::Forged)?;
        let signature = signature.trim().to_owned();
        if known.is_some_and(|known| known.signature.trim() == signature) {
            return Ok(None);
        }
        let content = ask("index.json")?;
        Ok(Some(Self { content, signature }))
    }
}

/// Gets a plugin and puts it into a file, if it is exactly what the list describes. This waits for
/// the answer.
///
/// # Errors
///
/// Fails if nobody answers, or if something else comes.
pub fn get(offer: &Offer, folder: &Path) -> Result<PathBuf, MarketError> {
    let bytes = web::download(&offer.file, MAX_FILE);
    let bytes = bytes.map_err(|error| MarketError::Web(error.to_string()))?;
    check(offer, &bytes, &keeper())?;
    fs::create_dir_all(folder)?;
    let path = folder.join(format!("{}.lanlah", offer.id));
    write_whole(&path, &bytes)?;
    Ok(path)
}

fn check(offer: &Offer, bytes: &[u8], keeper: &PeerId) -> Result<(), MarketError> {
    let package = Package::read(bytes)?;
    let is_it = package.id.author == *keeper
        && package.id.name == offer.id
        && package.manifest.version == offer.version
        && HEXLOWER.encode(&package.hash) == offer.hash;
    is_it.then_some(()).ok_or(MarketError::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{
        "format": 1,
        "made": 1798500000000,
        "something": "that only newer ones know",
        "plugins": [{
            "id": "dice",
            "version": "1.2.0",
            "name": { "en": "Dice", "ar": "نرد" },
            "about": "Rolls dice",
            "author": "Rayan",
            "license": "MIT",
            "source": "https://github.com/rayan/dice/tree/0123456",
            "file": "https://github.com/x/y/releases/download/dice-1.2.0/dice.lanlah",
            "hash": "00",
            "size": 48000,
            "needs": ["write", "teleport"],
            "kinds": ["card"],
            "rating": {
                "points": 6,
                "reasons": [
                    { "points": 4, "most": 4, "why": "x" },
                    { "points": 2, "most": 6, "why": { "en": "y" } }
                ]
            },
            "added": 1798000000000
        }],
        "harmful": [
            { "plugin": "bad", "versions": ["1.0.1"], "why": "It sends your messages away" },
            { "plugin": "lzndutfpcl6ejnycr6ebmx6rf5hvee447juh3exepbfja3727ota", "why": "x" }
        ]
    }"#;

    #[test]
    fn a_list_says_everything_about_its_plugins() {
        let market = Market::read(LIST.as_bytes()).unwrap();
        let dice = market.offer("dice").unwrap();
        assert_eq!((dice.name.say("ar"), dice.rating.points), ("نرد", 6));
        // Whatever this LANlah does not know yet is left out.
        assert_eq!(dice.needs().collect::<Vec<_>>(), [Need::Write]);
        assert!(dice.is_newer_than("1.1.9") && !dice.is_newer_than("1.2.0"));
        assert!(dice.is_newer_than("1.2.0-odd"));
        assert_eq!(market.origin(&dice.plugin()), Some(dice));
        let mut other = dice.plugin();
        other.author = Identity::generate().unwrap().peer();
        assert_eq!(market.origin(&other), None);

        let bad = PluginId {
            name: "bad".to_owned(),
            ..dice.plugin()
        };
        assert!(market.harm(&bad, "1.0.1").is_some() && market.harm(&bad, "1.0.2").is_none());
        // Another one with that name has done nothing.
        let other = PluginId {
            name: "bad".to_owned(),
            ..other
        };
        assert!(market.harm(&other, "1.0.1").is_none());
        let whole = LIST.replace("\"bad\"", &format!("\"{other}\""));
        let market = Market::read(whole.as_bytes()).unwrap();
        assert!(market.harm(&other, "1.0.1").is_some());

        for (from, to) in [
            ("\"format\": 1", "\"format\": 2"),
            ("\"points\": 6,", "\"points\": 7,"),
            ("https://github.com/x/", "http://github.com/x/"),
            ("1.2.0\"", "1.2\""),
            ("\"id\": \"dice\",", ""),
        ] {
            Market::read(LIST.replacen(from, to, 1).as_bytes()).unwrap_err();
        }
    }

    #[test]
    fn only_the_keeper_can_change_the_list() {
        assert_eq!(keeper().to_string(), KEEPER);
        let key = Identity::generate().unwrap();
        let signed = Signed {
            content: LIST.as_bytes().to_vec(),
            signature: format!("{}\n", sign(LIST.as_bytes(), &key)),
        };
        signed.open_by(&key.peer()).unwrap();
        assert!(matches!(signed.open(), Err(MarketError::Forged)));
        let mut other = signed.clone();
        other.content[20] ^= 1;
        assert!(matches!(
            other.open_by(&key.peer()),
            Err(MarketError::Forged)
        ));
        other = signed.clone();
        other.signature = "hello".to_owned();
        assert!(matches!(
            other.open_by(&key.peer()),
            Err(MarketError::Forged)
        ));

        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::within(folder.path());
        assert_eq!(Signed::load(&paths), None);
        signed.store(&paths).unwrap();
        assert_eq!(Signed::load(&paths), Some(signed.clone()));

        // Whoever passes it on changes nothing about it.
        let wrapped = signed.pack();
        assert!(wrapped.len() < LIST.len());
        Signed::unpack(&wrapped)
            .unwrap()
            .open_by(&key.peer())
            .unwrap();
        for odd in [&b"hello"[..], &wrapped[..40], &[]] {
            Signed::unpack(odd).unwrap_err();
        }
        // Something small cannot become something huge.
        let mut packer = GzEncoder::new(Vec::new(), Compression::fast());
        for _ in 0..200 {
            packer.write_all(&vec![b'x'; 1 << 20]).unwrap();
        }
        Signed::unpack(&packer.finish().unwrap()).unwrap_err();
    }

    #[test]
    fn whatever_comes_has_to_be_what_the_list_describes() {
        let key = Identity::generate().unwrap();
        let place = tempfile::tempdir().unwrap();
        let folder = place.path().join("dice");
        crate::starter::create(crate::starter::Kind::Look, &folder).unwrap();
        let bytes = Package::pack(&folder, &key).unwrap();
        let package = Package::read(&bytes).unwrap();
        let mut offer = Market::read(LIST.as_bytes()).unwrap().plugins.remove(0);
        offer.hash = HEXLOWER.encode(&package.hash);
        "0.1.0".clone_into(&mut offer.version);
        check(&offer, &bytes, &key.peer()).unwrap();
        let odd = |offer: &Offer, keeper: PeerId| {
            matches!(check(offer, &bytes, &keeper), Err(MarketError::Other))
        };
        assert!(odd(&offer, keeper()));
        "0.1.1".clone_into(&mut offer.version);
        assert!(odd(&offer, key.peer()));
        "0.1.0".clone_into(&mut offer.version);
        "other".clone_into(&mut offer.id);
        assert!(odd(&offer, key.peer()));
    }
}
