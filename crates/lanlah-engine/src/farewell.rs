//! Removes everything that LANlah keeps on a computer.
//!
//! The folder may be one that somebody has chosen, with other things in it. So everything goes
//! by its name, and a folder only if nothing else is in it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use lanlah_store::{Store, Whereabouts};
use lanlah_wire::identity::Identity;

use crate::depot::{Rack, rack, trim};
use crate::luggage::{BEFORE, READY, beside, insist};
use crate::{Lock, Paths};

/// Removes a file, if it is there.
fn remove(file: &Path) -> io::Result<()> {
    insist(|| match fs::remove_file(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    })
}

/// Removes a folder, unless there is something in it.
pub(crate) fn leave(folder: &Path) -> io::Result<()> {
    insist(|| match fs::remove_dir(folder) {
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        result => result,
    })
}

/// Everything in a folder, or nothing if there is no such folder.
fn names_in(folder: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let names = entries.map(|entry| Ok(entry?.file_name().into_string().ok()));
    let names: io::Result<Vec<_>> = names.collect();
    Ok(names?.into_iter().flatten().collect())
}

/// What had only begun to arrive in the folder for downloads is of no use to anybody without
/// LANlah. Files that are complete belong to the user.
fn drop_unfinished(paths: &Paths) {
    let open = || {
        let identity = Identity::from_pkcs8(&fs::read(paths.identity()).ok()?).ok()?;
        let store = Store::read_only(&paths.history(), identity.peer()).ok()?;
        store.unfinished().ok()
    };
    let rack = Rack::new(paths.files());
    for holding in open().unwrap_or_default() {
        if holding.place == Whereabouts::Saved {
            trim(&rack, &holding);
        }
    }
}

/// Removes all plugins with everything that they have kept. Other things can be in a folder with
/// this name as well, so only those go that contain a plugin.
fn clear_plugins(folder: &Path) -> io::Result<()> {
    for name in names_in(folder)? {
        let path = folder.join(&name);
        let is_plugin = ["plugin.lanlah", "state.toml", "gone"]
            .iter()
            .any(|file| path.join(file).is_file());
        // Files on their way out or in, and pictures that somebody has looked at.
        let is_passage = ["outbox", "coming", "pictures"].contains(&&*name) && path.is_dir();
        if is_plugin || is_passage {
            insist(|| fs::remove_dir_all(&path))?;
        }
    }
    for name in ["author.key", "programs.toml", "list.json", "list.sig"] {
        remove(&folder.join(name))?;
        remove(&folder.join(name).with_extension("new"))?;
    }
    leave(folder)
}

/// Removes what LANlah has written into its folders. Who the user is goes last, so that they
/// are still themselves if this is interrupted.
fn clear(paths: &Paths) -> io::Result<()> {
    rack::clear(&paths.files())?;
    let logs = paths.logs();
    for name in names_in(&logs)? {
        let day = name.strip_prefix("lanlah.");
        if day.is_some_and(|day| day.strip_suffix(".log").is_some()) {
            remove(&logs.join(name))?;
        }
    }
    leave(&logs)?;
    clear_plugins(&paths.plugins())?;
    for name in ["command-line.key", "door.txt"] {
        remove(&paths.data().join(name))?;
    }
    let history = paths.history();
    for ending in ["-wal", "-shm", "-journal", ".copy", ".copy-journal"] {
        remove(&beside(&history, ending))?;
    }
    let ready = paths.data().join(READY);
    let files = [
        history,
        ready,
        paths.window(),
        paths.icon(),
        paths.settings(),
        paths.identity(),
    ];
    for file in files {
        remove(&file)?;
        // That is what some of them are called until they are complete, or once they are not
        // right any more.
        for ending in ["new", "damaged"] {
            remove(&file.with_extension(ending))?;
        }
    }
    Ok(())
}

/// Removes who the user is, their messages, their settings, and all files that LANlah keeps by
/// itself. What they have downloaded stays. Nobody may be using any of it, which the lock is
/// for.
///
/// # Errors
///
/// Fails when something cannot be removed. Whatever is left can be removed later.
pub fn remove_everything(paths: &Paths, lock: Lock) -> io::Result<()> {
    drop_unfinished(paths);
    // What has come from another computer, and what was here before that.
    for name in names_in(paths.data())? {
        let folder = paths.data().join(&name);
        if (name.starts_with(BEFORE) || folder == paths.arriving()) && folder.is_dir() {
            clear(&Paths::within(&folder))?;
            leave(&folder)?;
        }
    }
    clear(paths)?;
    drop(lock);
    remove(&paths.lock())?;
    leave(paths.downloads())?;
    let settings = paths.settings();
    for folder in settings.parent().into_iter().chain([paths.data()]) {
        leave(folder)?;
        // On Windows, both are in a folder of their own.
        let around = folder.parent().filter(|_| cfg!(windows));
        if let Some(around) = around.filter(|around| around.ends_with("LANlah")) {
            leave(around)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, name: &str) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }

    /// Everything that a client could have written, without the one that is running.
    fn fill(folder: &Path) {
        let hash = lanlah_wire::id::BlobHash::of(b"x");
        let names = [
            "identity.key".to_owned(),
            "settings.toml".to_owned(),
            "settings.damaged".to_owned(),
            "history.db".to_owned(),
            "history.db-wal".to_owned(),
            "history.db-shm".to_owned(),
            "window.toml".to_owned(),
            "icon.png".to_owned(),
            "logs/lanlah.2026-12-28.log".to_owned(),
            "files/19b64f1a2c0000/map.png".to_owned(),
            "files/19b64f1a2c0001/notes/one.txt".to_owned(),
            format!("files/listings/{hash}"),
            format!("files/listings/{hash}.new"),
            "command-line.key".to_owned(),
            "door.txt".to_owned(),
            "plugins/author.key".to_owned(),
            "plugins/programs.toml".to_owned(),
            "plugins/list.json".to_owned(),
            "plugins/list.sig".to_owned(),
            "plugins/outbox/7/map.png".to_owned(),
            "plugins/coming/dice.lanlah".to_owned(),
            "plugins/pictures/1.png".to_owned(),
            "plugins/dice-zfqv4akv/plugin.lanlah".to_owned(),
            "plugins/dice-zfqv4akv/state.toml".to_owned(),
            "plugins/dice-zfqv4akv/keep.db-wal".to_owned(),
            "plugins/four-zfqv4akv/gone".to_owned(),
        ];
        for name in names {
            write(folder, &name);
        }
    }

    #[test]
    fn nothing_is_left() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("my LANlah");
        let paths = Paths::within(&root);
        fill(&root);
        fill(&root.join("before"));
        fill(&root.join("before (2)"));
        fill(&root.join("arriving"));
        write(&root, "arriving/ready");
        fs::create_dir_all(paths.downloads()).unwrap();
        let lock = Lock::claim(&paths).unwrap();
        remove_everything(&paths, lock).unwrap();
        assert!(!root.exists());
        // It can start anew after that, and be removed again.
        let lock = Lock::claim(&paths).unwrap();
        remove_everything(&paths, lock).unwrap();
        assert!(!root.exists());
    }

    #[test]
    fn whatever_belongs_to_the_user_stays() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let paths = Paths::within(root);
        fill(root);
        let own = [
            "my notes.txt",
            "files/2024/beach.jpg",
            "files/listings/shopping.txt",
            "logs/ship.log",
            "before/school.txt",
            "downloads/film.mkv",
            "plugins/drill/holes.txt",
        ];
        for name in own {
            write(root, name);
        }
        let lock = Lock::claim(&paths).unwrap();
        remove_everything(&paths, lock).unwrap();
        for name in own {
            assert!(root.join(name).exists(), "{name}");
        }
        let left = |folder: &str| fs::read_dir(root.join(folder)).unwrap().count();
        assert_eq!(
            ["", "files", "files/listings", "logs", "plugins"].map(left),
            [6, 2, 1, 1, 1]
        );
    }
}
