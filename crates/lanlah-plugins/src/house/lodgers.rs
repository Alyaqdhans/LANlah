//! How a plugin is kept, and whether it runs.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use lanlah_engine::wire::card::PluginId;
use serde::{Deserialize, Serialize};

use super::{Candidate, Mood, Source};
use crate::author::Stamp;
use crate::guest::{Handle, Talents};
use crate::manifest::Manifest;
use crate::needs::{Grants, Need};
use crate::package::{Package, write_whole};
use crate::status::Status;

/// Where everything of a plugin is. The engine knows these names as well, because they go along to
/// another computer and are removed together with LANlah.
pub(super) const PACKAGE: &str = "plugin.lanlah";
const STATE: &str = "state.toml";
/// Marks what could not be removed yet.
pub(super) const GONE: &str = "gone";

/// What is written down about a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct State {
    pub(super) is_on: bool,
    /// When it was added, in milliseconds since 1970.
    pub(super) added: u64,
    #[serde(default)]
    pub(super) source: Source,
    #[serde(default)]
    pub(super) grants: Grants,
}

/// What happens to a plugin once it has ended.
pub(super) enum Then {
    /// Nothing.
    Rest,
    /// It starts again.
    Again,
    /// Another version takes its place.
    Replace(Box<Candidate>, Grants),
    /// It is removed.
    Leave,
}

/// Whether a plugin runs.
pub(super) enum Life {
    Off,
    /// It has nothing that would have to run.
    Quiet,
    /// It starts as soon as the window has said what holds.
    Waiting,
    Runs {
        number: u64,
        handle: Handle,
        /// Nothing until it has started.
        talents: Option<Talents>,
    },
    Ends {
        number: u64,
        then: Then,
    },
    Broken(String),
}

pub(super) struct Lodger {
    pub(super) manifest: Arc<Manifest>,
    pub(super) files: Arc<BTreeMap<String, Vec<u8>>>,
    /// Until it is needed. After that, it is read again.
    pub(super) code: Option<Vec<u8>>,
    pub(super) hash: [u8; 32],
    pub(super) size: u64,
    pub(super) folder: PathBuf,
    pub(super) state: State,
    /// The same as in `state`, for the threads.
    pub(super) grants: Arc<RwLock<Grants>>,
    pub(super) status: Arc<Status>,
    pub(super) life: Life,
    /// How the folder looked in which its author works on it, the last time that it was taken
    /// over, and the last time that somebody looked.
    pub(super) stamps: [Stamp; 2],
}

impl Lodger {
    pub(super) fn new(package: Package, folder: PathBuf, state: State) -> Self {
        let (manifest, hash, size) = (
            Arc::new(package.manifest.clone()),
            package.hash,
            package.size,
        );
        let (code, files) = package.into_parts();
        Self {
            grants: Arc::new(RwLock::new(state.grants.clone())),
            manifest,
            files: Arc::new(files),
            code,
            hash,
            size,
            folder,
            state,
            status: Arc::default(),
            life: Life::Off,
            stamps: <_>::default(),
        }
    }

    pub(super) fn write(&self) {
        let written = toml::to_string(&self.state)
            .map_err(std::io::Error::other)
            .and_then(|text| write_whole(&self.folder.join(STATE), text.as_bytes()));
        if let Err(error) = written {
            tracing::warn!(folder = ?self.folder, %error, "a plugin forgets what was set");
        }
    }

    /// Whether anything of it has to run by itself.
    pub(super) fn has_life(&self) -> bool {
        let manifest = &self.manifest;
        let only_works_on_voices = manifest.hears.is_empty()
            && manifest.button.is_empty()
            && manifest.command.is_empty()
            && manifest.panel.is_empty()
            && manifest.page.is_none()
            && manifest.key.is_empty()
            && manifest.card.is_empty()
            && manifest.needs.keys().all(|need| *need == Need::OwnVoice);
        !manifest.is_plain() && !only_works_on_voices
    }

    pub(super) fn mood(&self) -> Mood {
        match &self.life {
            Life::Off => Mood::Off,
            Life::Quiet => Mood::Quiet,
            Life::Waiting | Life::Ends { .. } | Life::Runs { talents: None, .. } => Mood::Busy,
            Life::Runs {
                talents: Some(talents),
                ..
            } => Mood::Here(*talents),
            Life::Broken(why) => Mood::Broken(why.clone()),
        }
    }
}

/// What the folder of a plugin is called. Two authors can use the same name.
pub(super) fn folder_name(id: &PluginId) -> String {
    let author = id.author.to_string();
    let stub: String = author.chars().take(8).collect();
    format!("{}-{stub}", id.name)
}

/// Reads a plugin that was here before.
pub(super) fn open(folder: &Path) -> Result<(PluginId, Lodger), String> {
    let state = fs::read_to_string(folder.join(STATE)).map_err(|error| error.to_string())?;
    let state: State = toml::from_str(&state).map_err(|error| error.to_string())?;
    let package = Package::open(&folder.join(PACKAGE)).map_err(|error| error.to_string())?;
    let id = package.id.clone();
    if folder.file_name() != Some(folder_name(&id).as_ref()) {
        return Err("this is the folder of another plugin".to_owned());
    }
    Ok((id, Lodger::new(package, folder.to_owned(), state)))
}

/// Reads the code of a plugin once more. It has to be the same as before.
pub(super) fn read_code(lodger: &Lodger) -> Result<Vec<u8>, String> {
    let package = Package::open(&lodger.folder.join(PACKAGE)).map_err(|error| error.to_string())?;
    if package.hash != lodger.hash {
        return Err("somebody has changed it".to_owned());
    }
    package
        .into_parts()
        .0
        .ok_or_else(|| "it has no code".to_owned())
}

/// Removes everything of a plugin. What is still in use is removed later.
pub(super) fn clear(folder: &Path) {
    // Nobody should find half of a plugin after that.
    drop(fs::write(folder.join(GONE), ""));
    if let Err(error) = fs::remove_dir_all(folder) {
        tracing::debug!(?folder, %error, "a plugin is removed later");
        drop(fs::write(folder.join(GONE), ""));
    }
}
