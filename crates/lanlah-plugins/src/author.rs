//! For whoever writes plugins: the key that signs them, and folders in which somebody works.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::Path;

use lanlah_engine::Paths;
use lanlah_engine::wire::identity::Identity;

use crate::manifest::Manifest;
use crate::package::write_whole;

/// The key of the user for plugins. It is made when it is needed for the first time, and has
/// nothing to do with who they are to other people.
///
/// # Errors
///
/// Fails when it cannot be read or written. A damaged one is never replaced, because nobody
/// could update their plugins with another one.
pub fn key(paths: &Paths) -> io::Result<Identity> {
    let path = paths.data().join("plugins").join("author.key");
    match fs::read(&path) {
        Ok(pkcs8) => Identity::from_pkcs8(&pkcs8).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let key = Identity::generate().map_err(io::Error::other)?;
            fs::create_dir_all(path.parent().unwrap_or(&path))?;
            write_whole(&path, key.as_pkcs8())?;
            Ok(key)
        }
        Err(error) => Err(error),
    }
}

/// How a folder looks at the moment, to notice when somebody has changed something in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stamp(u64);

impl Stamp {
    /// Looks at everything that ends up in the package of a plugin, and nowhere else. Whoever
    /// writes one has a lot more in there.
    pub(crate) fn of(folder: &Path) -> Self {
        let text = fs::read_to_string(folder.join("plugin.toml")).unwrap_or_default();
        let build = Manifest::read(&text)
            .ok()
            .and_then(|manifest| manifest.build);
        let code = build.map_or_else(|| "plugin.wasm".to_owned(), |build| build.code);
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        if let Ok(about) = folder.join(code).metadata() {
            about.len().hash(&mut hasher);
            about.modified().ok().hash(&mut hasher);
        }
        for inside in ["looks", "sounds", "languages"] {
            walk(&folder.join(inside), 4, &mut hasher);
        }
        Self(hasher.finish())
    }
}

/// Looks at everything in a folder, whose names and times matter.
fn walk(folder: &Path, depth: usize, hasher: &mut DefaultHasher) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Those do not end up in the package either.
        if name.starts_with('.') {
            continue;
        }
        path.hash(hasher);
        if let Ok(about) = path.metadata() {
            if about.is_dir() && depth > 0 {
                walk(&path, depth - 1, hasher);
            } else {
                about.len().hash(hasher);
                about.modified().ok().hash(hasher);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_stays_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::within(folder.path());
        let first = key(&paths).unwrap().peer();
        assert_eq!(key(&paths).unwrap().peer(), first);
        let path = folder.path().join("plugins/author.key");
        fs::write(&path, "damaged").unwrap();
        key(&paths).unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
    }

    #[test]
    fn a_change_in_a_folder_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("plugin.toml"), "a").unwrap();
        let before = Stamp::of(folder.path());
        assert_eq!(Stamp::of(folder.path()), before);
        fs::write(folder.path().join("notes.txt"), "x").unwrap();
        assert_eq!(Stamp::of(folder.path()), before);
        fs::create_dir(folder.path().join("looks")).unwrap();
        fs::write(folder.path().join("looks/sea.toml"), "x").unwrap();
        let after = Stamp::of(folder.path());
        assert_ne!(after, before);
        fs::write(folder.path().join("looks/sea.toml"), "xy").unwrap();
        assert_ne!(Stamp::of(folder.path()), after);
    }
}
