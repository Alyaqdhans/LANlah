//! Small files next to the database: the key, the settings and the lock.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::Path;

use lanlah_wire::identity::Identity;

use crate::settings::Settings;
use crate::{Paths, StartError};

/// Keeps a second client from using the same data for as long as it exists.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

impl Lock {
    /// Claims the data in `paths`, creating the folders if needed.
    ///
    /// # Errors
    ///
    /// Fails when another client is using the data or the folders cannot be
    /// written.
    pub fn claim(paths: &Paths) -> Result<Self, StartError> {
        paths.create()?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(paths.lock())?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(StartError::AlreadyRunning),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

/// Loads the settings. A missing file means a first start; damaged parts fall
/// back to their defaults, and a copy of a damaged file is kept next to it.
#[must_use]
pub fn load_settings(paths: &Paths) -> Settings {
    let file = paths.settings();
    match fs::read_to_string(&file) {
        Ok(text) => {
            let (settings, is_damaged) = Settings::from_toml(&text);
            if is_damaged && let Err(error) = fs::copy(&file, file.with_extension("damaged")) {
                tracing::warn!(%error, "the damaged settings could not be kept");
            }
            settings
        }
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(%error, "the settings could not be read");
            }
            Settings::default()
        }
    }
}

/// Loads the identity, or creates one on the first start.
pub(crate) fn load_identity(path: &Path) -> Result<Identity, StartError> {
    match fs::read(path) {
        Ok(pkcs8) => Ok(Identity::from_pkcs8(&pkcs8)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let identity = Identity::generate()?;
            write_atomically(path, identity.as_pkcs8())?;
            tracing::info!(me = %identity.peer(), "created a new identity");
            Ok(identity)
        }
        Err(error) => Err(error.into()),
    }
}

/// Replaces a file in one step, so that a crash leaves either the old or the new
/// content. On Unix only the owner may read it.
pub(crate) fn write_atomically(path: &Path, content: &[u8]) -> io::Result<()> {
    let unfinished = path.with_extension("new");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&unfinished)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&unfinished, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.key");
        let first = load_identity(&path).unwrap().peer();
        assert_eq!(load_identity(&path).unwrap().peer(), first);
    }

    #[test]
    fn a_damaged_identity_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.key");
        fs::write(&path, b"garbage").unwrap();
        assert!(matches!(load_identity(&path), Err(StartError::Identity(_))));
        assert_eq!(fs::read(&path).unwrap(), b"garbage");
    }

    #[test]
    fn damaged_settings_are_kept_next_to_the_new_ones() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::within(dir.path());
        assert_eq!(load_settings(&paths), Settings::default());
        fs::write(
            paths.settings(),
            "[profile]\nname = \"Rayan\"\nabout = nothing",
        )
        .unwrap();
        assert_eq!(load_settings(&paths), Settings::default());
        let kept = fs::read_to_string(dir.path().join("settings.damaged")).unwrap();
        assert!(kept.contains("Rayan"));
    }

    #[test]
    fn data_is_used_by_one_client_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::within(dir.path());
        let first = Lock::claim(&paths).unwrap();
        assert!(matches!(
            Lock::claim(&paths),
            Err(StartError::AlreadyRunning)
        ));
        drop(first);
        Lock::claim(&paths).unwrap();
    }
}
