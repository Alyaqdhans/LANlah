//! What somebody takes along to another computer: who they are, what they have chosen, whom
//! they know, everything that was said, and their plugins with what these keep.
//!
//! All of it is in one file that only opens with a password, see `lanlah-seal`. In there is an
//! ordinary archive (tar) with the same files as in the folder of LANlah. So whoever knows the
//! password gets everything back without LANlah as well.
//!
//! On the other computer, it takes the place of what is there at the next start. If somebody
//! has used LANlah there before, that is not lost, but lies in a folder next to it.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use lanlah_seal::{Opener, Password, SealError, Sealer};
use lanlah_store::{Brought, Store, StoreError};
use lanlah_wire::id::PeerId;
use lanlah_wire::identity::Identity;
use lanlah_wire::op::Timestamp;

use lanlah_files::free_path;

use crate::Paths;
use crate::files::{load_settings, write_atomically};
use crate::settings::Settings;

/// The names of everything in the archive.
const IDENTITY: &str = "identity.key";
const SETTINGS: &str = "settings.toml";
const HISTORY: &str = "history.db";
/// The folder with all plugins. In there, each of them has a folder of its own.
const PLUGINS: &str = "plugins";
/// What signs plugins that the user writes. Without it, nobody could update them any more.
const AUTHOR: &str = "author.key";
/// What a plugin consists of, and what it keeps.
const PACKAGE: &str = "plugin.lanlah";
const STATE: &str = "state.toml";
const KEEP: &str = "keep.db";
/// Says that everything in the folder should take its place, and which folder is for what is
/// there now. Nobody needs that if it is empty.
pub(crate) const READY: &str = "ready";
/// What such a folder is called.
pub(crate) const BEFORE: &str = "before";
/// Bytes of the key and the settings at most.
const SMALL: u64 = 1 << 20;
/// Bytes of a plugin at most, and of what it keeps.
const LARGE: u64 = 64 << 20;
/// How often a file is moved when something else is just looking at it, and the pause between.
const TRIES: u32 = 30;
const PAUSE: Duration = Duration::from_millis(100);

/// Why something cannot be taken along, or not be brought here.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LuggageError {
    /// The file does not open, or it cannot be written.
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The messages cannot be read.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// It opens, but something is missing in it.
    #[error("not everything is in this file")]
    Incomplete,
}

impl From<io::Error> for LuggageError {
    fn from(error: io::Error) -> Self {
        // What is wrong with a sealed file comes out of it like any other error.
        let error = error.downcast::<SealError>();
        Self::Seal(error.unwrap_or_else(SealError::File))
    }
}

/// Everything that is packed.
pub(crate) struct Packing {
    pub(crate) identity: Vec<u8>,
    pub(crate) settings: String,
    /// The database, which may be in use.
    pub(crate) history: PathBuf,
    /// The folder with all plugins, if there is one.
    pub(crate) plugins: PathBuf,
    pub(crate) password: Password,
    pub(crate) to: PathBuf,
}

/// Removes a file at the end, whatever has happened.
struct Scrap(PathBuf);

impl Drop for Scrap {
    fn drop(&mut self) {
        // Most of the time, there is none.
        drop(fs::remove_file(&self.0));
    }
}

/// The same path with something behind the name.
pub(crate) fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(ending);
    path.with_file_name(name)
}

/// Writes everything into a file. Returns how many bytes it has.
pub(crate) fn pack(packing: &Packing) -> Result<u64, LuggageError> {
    let copy = Scrap(beside(&packing.history, ".copy"));
    drop(fs::remove_file(&copy.0));
    Store::copy(&packing.history, &copy.0)?;

    // Whoever looks at the file sees all of it or nothing.
    let unfinished = Scrap(beside(&packing.to, ".part"));
    let file = BufWriter::new(File::create(&unfinished.0)?);
    let mut archive = tar::Builder::new(Sealer::new(file, &packing.password)?);
    let mut add = |name: &str, size: u64, content: &mut dyn Read| {
        let mut header = tar::Header::new_ustar();
        header.set_size(size);
        header.set_mode(0o600);
        header.set_mtime(Timestamp::now().as_millis() / 1000);
        archive.append_data(&mut header, name, content)
    };
    let small = [
        (IDENTITY, &packing.identity[..]),
        (SETTINGS, packing.settings.as_bytes()),
    ];
    for (name, mut content) in small {
        add(name, content.len() as u64, &mut content)?;
    }
    let mut add_file = |name: &str, path: &Path| {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        add(name, size, &mut file)
    };
    add_file(HISTORY, &copy.0)?;
    let author = packing.plugins.join(AUTHOR);
    if author.is_file() {
        add_file(&format!("{PLUGINS}/{AUTHOR}"), &author)?;
    }
    for plugin in fs::read_dir(&packing.plugins).into_iter().flatten() {
        let folder = plugin?.path();
        let name = folder.file_name().and_then(|name| name.to_str());
        let Some(name) = name.filter(|_| folder.join(PACKAGE).is_file()) else {
            continue;
        };
        for file in [PACKAGE, STATE] {
            add_file(&format!("{PLUGINS}/{name}/{file}"), &folder.join(file))?;
        }
        let keep = folder.join(KEEP);
        if keep.is_file() {
            let copy = Scrap(beside(&keep, ".copy"));
            drop(fs::remove_file(&copy.0));
            lanlah_store::duplicate(&keep, &copy.0)?;
            add_file(&format!("{PLUGINS}/{name}/{KEEP}"), &copy.0)?;
        }
    }
    let file = archive.into_inner()?.finish()?;
    let file = file.into_inner().map_err(io::IntoInnerError::into_error)?;
    file.sync_all()?;
    let size = file.metadata()?.len();
    drop(file);
    fs::rename(&unfinished.0, &packing.to)?;
    Ok(size)
}

/// Somebody who wants to go on here, and what they bring along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guest {
    /// Who they are.
    pub me: PeerId,
    /// How they call themselves.
    pub name: String,
    /// Their conversations and messages.
    pub brought: Brought,
}

/// Opens a file from another computer and makes sure that everything in it can be used. It
/// takes a moment, and nothing changes here until [`welcome`] and the next start.
///
/// # Errors
///
/// Fails when the password is wrong, when the file is damaged or from a newer version, or when
/// there is no room for it.
pub fn unpack(from: &Path, password: &Password, paths: &Paths) -> Result<Guest, LuggageError> {
    let folder = paths.arriving();
    turn_away(paths)?;
    fs::create_dir_all(&folder)?;
    let opened = open(from, password, paths, &folder);
    if opened.is_err() {
        // Whatever went wrong before matters more.
        drop(turn_away(paths));
    }
    opened
}

/// Where something of a plugin goes. Nothing if it is none of what can come along.
fn place_of_plugin(name: &[u8]) -> Option<PathBuf> {
    let name = std::str::from_utf8(name).ok()?;
    let mut parts = name.strip_prefix(PLUGINS)?.strip_prefix('/')?.split('/');
    let place = match (parts.next()?, parts.next(), parts.next()) {
        (AUTHOR, None, _) => Path::new(PLUGINS).join(AUTHOR),
        (plugin, Some(file @ (PACKAGE | STATE | KEEP)), None) => {
            let is_name = (1..=60).contains(&plugin.len())
                && plugin
                    .bytes()
                    .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'));
            is_name.then(|| Path::new(PLUGINS).join(plugin).join(file))?
        }
        _ => return None,
    };
    Some(place)
}

fn open(
    from: &Path,
    password: &Password,
    paths: &Paths,
    folder: &Path,
) -> Result<Guest, LuggageError> {
    let opener = Opener::new(BufReader::new(File::open(from)?), password)?;
    let mut archive = tar::Archive::new(opener);
    let (mut identity, mut settings, mut has_history) = (None, None, false);
    // Those of whoever is here now have to go, even if nobody brings any.
    fs::create_dir(folder.join(PLUGINS))?;
    for entry in archive.entries()? {
        let mut entry = entry?;
        // Newer versions may have more, and nothing gets to choose where it goes.
        match entry.path_bytes().as_ref() {
            name if name == IDENTITY.as_bytes() => {
                let mut key = Vec::new();
                entry.by_ref().take(SMALL).read_to_end(&mut key)?;
                identity = Some(key);
            }
            name if name == SETTINGS.as_bytes() => {
                let mut text = String::new();
                entry.by_ref().take(SMALL).read_to_string(&mut text)?;
                settings = Some(text);
            }
            name if name == HISTORY.as_bytes() => {
                let mut history = File::create(folder.join(HISTORY))?;
                io::copy(&mut entry, &mut history)?;
                history.sync_all()?;
                has_history = true;
            }
            name => {
                if let Some(place) = place_of_plugin(name) {
                    let place = folder.join(place);
                    if let Some(around) = place.parent() {
                        fs::create_dir_all(around)?;
                    }
                    let mut file = File::create(place)?;
                    io::copy(&mut entry.by_ref().take(LARGE), &mut file)?;
                    file.sync_all()?;
                }
            }
        }
    }
    // Only the end proves that nothing was cut off.
    io::copy(&mut archive.into_inner(), &mut io::sink())?;

    let (Some(identity), Some(settings), true) = (identity, settings, has_history) else {
        return Err(LuggageError::Incomplete);
    };
    let me = Identity::from_pkcs8(&identity).map_err(|_damaged| LuggageError::Incomplete)?;
    let me = me.peer();
    let brought = Store::inspect(&folder.join(HISTORY), me)?;
    let (settings, _) = Settings::from_toml(&settings);
    let settings = settings.moved_to(&load_settings(paths));
    write_atomically(&folder.join(IDENTITY), &identity)?;
    write_atomically(&folder.join(SETTINGS), settings.to_toml().as_bytes())?;
    Ok(Guest {
        me,
        name: settings.profile.name,
        brought,
    })
}

/// Lets a guest whose file was [opened](unpack) move in at the next start. If it `keeps` what
/// is there now, that goes into a folder of its own.
///
/// # Errors
///
/// Fails when that cannot be written down.
pub fn welcome(paths: &Paths, keeps: bool) -> io::Result<()> {
    let before = free_path(paths.data(), BEFORE, true);
    let before = before.file_name().filter(|_| keeps).unwrap_or_default();
    write_atomically(&paths.arriving().join(READY), before.as_encoded_bytes())
}

/// Forgets a guest who has not moved in yet.
///
/// # Errors
///
/// Fails when what they have brought cannot be removed.
pub fn turn_away(paths: &Paths) -> io::Result<()> {
    match fs::remove_dir_all(paths.arriving()) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Lets a [welcome](welcome) guest take the place of whoever was here. Call this before
/// anything else is read, and only with a [lock](crate::Lock). Returns whether there was one.
///
/// If this is interrupted, it goes on the next time.
///
/// # Errors
///
/// Fails when files cannot be moved. Then some of them may be those of the guest already.
pub fn move_in(paths: &Paths) -> io::Result<bool> {
    let folder = paths.arriving();
    let before = match fs::read_to_string(folder.join(READY)) {
        // Nobody but LANlah writes that, so it is the name of a folder.
        Ok(name) => Some(name).filter(|name| name.starts_with(BEFORE)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let before = before.map(|name| paths.data().join(name));
    if let Some(before) = &before {
        fs::create_dir_all(before)?;
    }
    let (history, files) = (paths.history(), paths.files());
    // What belongs to the database without being the database goes first, and what decides who
    // the user is goes last.
    let own = [
        (beside(&history, "-wal"), None),
        (beside(&history, "-shm"), None),
        (files, None),
        (paths.plugins(), Some(PLUGINS)),
        (history, Some(HISTORY)),
        (paths.settings(), Some(SETTINGS)),
        (paths.identity(), Some(IDENTITY)),
    ];
    for (place, arriving) in own {
        let arriving = arriving.map(|name| folder.join(name));
        if arriving.as_ref().is_some_and(|arriving| !arriving.exists()) {
            // This one has moved already.
            continue;
        }
        if place.exists() {
            let name = place.file_name().unwrap_or_default();
            match &before {
                Some(before) => insist(|| fs::rename(&place, before.join(name)))?,
                None if place.is_dir() => insist(|| fs::remove_dir_all(&place))?,
                None => insist(|| fs::remove_file(&place))?,
            }
        }
        if let Some(arriving) = arriving {
            insist(|| fs::rename(&arriving, &place))?;
        }
    }
    insist(|| fs::remove_dir_all(&folder))?;
    Ok(true)
}

/// Does something with a file, again if something else is just looking at it. Programs that
/// look for viruses do that with everything new.
pub(crate) fn insist(work: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match work() {
            Err(error) if tries < TRIES && error.kind() != io::ErrorKind::NotFound => {
                tracing::debug!(%error, "something cannot be moved yet");
                tries += 1;
                thread::sleep(PAUSE);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use lanlah_wire::id::ConversationId;
    use lanlah_wire::op::{Body, Message};

    use super::*;

    /// Somebody with a history of so many messages.
    fn home(name: &str, messages: usize) -> (tempfile::TempDir, Paths, Identity) {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::within(folder.path());
        paths.create().unwrap();
        let identity = Identity::generate().unwrap();
        fs::write(paths.identity(), identity.as_pkcs8()).unwrap();
        let mut settings = Settings::default();
        name.clone_into(&mut settings.profile.name);
        settings.voice.volume = 80;
        settings.voice.microphone = Some(format!("that of {name}"));
        fs::write(paths.settings(), settings.to_toml()).unwrap();
        let mut store = Store::open(&paths.history(), identity.peer()).unwrap();
        for number in 0..messages {
            say(&mut store, &identity, &format!("message {number}"));
        }
        (folder, paths, identity)
    }

    fn say(store: &mut Store, identity: &Identity, text: &str) {
        let chat = store.open_direct(PeerId::from_bytes([7; 32])).unwrap();
        let message = Message {
            text: text.to_owned(),
            ..Message::default()
        };
        let body = Body::Posted(message);
        store.append(identity, chat, body).unwrap();
    }

    fn packing(paths: &Paths, identity: &Identity, to: PathBuf) -> Packing {
        Packing {
            identity: identity.as_pkcs8().to_vec(),
            settings: fs::read_to_string(paths.settings()).unwrap(),
            history: paths.history(),
            plugins: paths.plugins(),
            password: Password::new("word"),
            to,
        }
    }

    /// Adds a plugin that keeps something, and may be running.
    fn add_plugin(paths: &Paths, name: &str) -> Store {
        let folder = paths.plugins().join(name);
        fs::create_dir_all(&folder).unwrap();
        for file in [PACKAGE, STATE, "code-1.ready"] {
            fs::write(folder.join(file), name).unwrap();
        }
        fs::write(paths.plugins().join(AUTHOR), "key").unwrap();
        // Any database will do.
        Store::open(&folder.join(KEEP), PeerId::from_bytes([7; 32])).unwrap()
    }

    fn count(paths: &Paths, me: PeerId) -> usize {
        let store = Store::open(&paths.history(), me).unwrap();
        let chat = ConversationId::direct(me, PeerId::from_bytes([7; 32]));
        store.timeline(chat, None, 100).unwrap().len()
    }

    #[test]
    fn somebody_moves_from_one_computer_to_another() {
        let (_old, old_paths, anna) = home("Anna", 4);
        let (new, new_paths, bob) = home("Bob", 2);
        // Anna is still writing, and that is not part of the database yet.
        let mut busy = Store::open(&old_paths.history(), anna.peer()).unwrap();
        say(&mut busy, &anna, "one more");
        assert!(beside(&old_paths.history(), "-wal").exists());
        let _busy = add_plugin(&old_paths, "dice-abcdefgh");
        drop(add_plugin(&new_paths, "four-abcdefgh"));
        let file = new.path().join("Anna.lanlah");
        let size = pack(&packing(&old_paths, &anna, file.clone())).unwrap();
        assert_eq!(size, fs::metadata(&file).unwrap().len());
        // Nothing else is left behind.
        assert!(!beside(&file, ".part").exists());
        assert!(!beside(&old_paths.history(), ".copy").exists());
        let dice = old_paths.plugins().join("dice-abcdefgh");
        assert!(!dice.join("keep.db.copy").exists());

        let wrong = unpack(&file, &Password::new("wrong"), &new_paths);
        assert!(matches!(
            wrong,
            Err(LuggageError::Seal(SealError::Password))
        ));
        assert!(!new_paths.arriving().exists());
        assert!(!move_in(&new_paths).unwrap());
        let guest = unpack(&file, &Password::new("word"), &new_paths).unwrap();
        assert_eq!((guest.me, &*guest.name), (anna.peer(), "Anna"));
        assert_eq!(guest.brought.messages, 5);
        // Nobody has said yet that this is what they want.
        assert!(!move_in(&new_paths).unwrap());
        assert_eq!(count(&new_paths, bob.peer()), 2);

        welcome(&new_paths, true).unwrap();
        fs::create_dir_all(new_paths.files().join("1a")).unwrap();
        assert!(move_in(&new_paths).unwrap());
        assert!(!move_in(&new_paths).unwrap());
        assert!(!new_paths.arriving().exists() && !new_paths.files().exists());
        assert_eq!(count(&new_paths, anna.peer()), 5);
        let key = fs::read(new_paths.identity()).unwrap();
        assert_eq!(key, anna.as_pkcs8());
        let settings = load_settings(&new_paths);
        assert_eq!(
            (&*settings.profile.name, settings.voice.volume),
            ("Anna", 80)
        );
        // What was compiled there is of no use here.
        let dice = new_paths.plugins().join("dice-abcdefgh");
        let mut brought: Vec<_> = fs::read_dir(&dice)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        brought.sort();
        assert_eq!(brought, [KEEP, PACKAGE, STATE]);
        assert!(new_paths.plugins().join(AUTHOR).exists());
        assert!(!new_paths.plugins().join("four-abcdefgh").exists());
        // Her microphone is somewhere else.
        assert_eq!(settings.voice.microphone.as_deref(), Some("that of Bob"));

        // Bob can still have everything back.
        let before = Paths::within(&new.path().join(BEFORE));
        assert_eq!(fs::read(before.identity()).unwrap(), bob.as_pkcs8());
        assert_eq!(count(&before, bob.peer()), 2);
        assert!(before.files().join("1a").exists());
        assert!(before.plugins().join("four-abcdefgh").exists());
    }

    #[test]
    fn nothing_of_a_plugin_chooses_where_it_goes() {
        let place = |name: &str| place_of_plugin(name.as_bytes());
        let dice = Path::new(PLUGINS).join("dice-abc").join(PACKAGE);
        assert_eq!(place("plugins/dice-abc/plugin.lanlah"), Some(dice));
        assert_eq!(
            place("plugins/author.key"),
            Some(Path::new(PLUGINS).join(AUTHOR))
        );
        for odd in [
            "plugins",
            "plugins/",
            "plugins/../identity.key",
            "plugins/../plugin.lanlah",
            "plugins/dice/../plugin.lanlah",
            "plugins/dice/other.txt",
            "plugins/dice/deep/keep.db",
            "plugins/C:/keep.db",
            "plugins/a\\b/keep.db",
            "plugins/author.key/keep.db",
            "/plugins/dice/keep.db",
            "pluginsdice/keep.db",
        ] {
            assert_eq!(place(odd), None, "{odd}");
        }
    }

    #[test]
    fn it_goes_on_after_an_interruption() {
        let (_old, old_paths, anna) = home("Anna", 5);
        let (new, new_paths, _) = home("", 0);
        let file = new.path().join("Anna.lanlah");
        pack(&packing(&old_paths, &anna, file.clone())).unwrap();
        unpack(&file, &Password::new("word"), &new_paths).unwrap();
        welcome(&new_paths, false).unwrap();
        // The computer was switched off after the first of three.
        for ending in ["", "-wal", "-shm"] {
            drop(fs::remove_file(beside(&new_paths.history(), ending)));
        }
        fs::rename(new_paths.arriving().join(HISTORY), new_paths.history()).unwrap();
        assert!(move_in(&new_paths).unwrap());
        assert_eq!(count(&new_paths, anna.peer()), 5);
        assert_eq!(load_settings(&new_paths).profile.name, "Anna");
        // There was nothing worth keeping.
        assert!(!new.path().join(BEFORE).exists());
    }

    #[test]
    fn nothing_half_moves_in() {
        let (_old, old_paths, anna) = home("Anna", 1);
        let (new, new_paths, bob) = home("Bob", 2);
        let file = new.path().join("Anna.lanlah");
        pack(&packing(&old_paths, &anna, file.clone())).unwrap();
        let whole = fs::read(&file).unwrap();
        let word = Password::new("word");
        let refused = |content: &[u8]| {
            fs::write(&file, content).unwrap();
            let error = unpack(&file, &word, &new_paths).unwrap_err();
            assert!(!new_paths.arriving().exists());
            error
        };
        let error = refused(&whole[..whole.len() - 20]);
        assert!(
            matches!(error, LuggageError::Seal(SealError::Damaged)),
            "{error:?}"
        );
        let mut changed = whole.clone();
        changed[whole.len() / 2] ^= 1;
        let error = refused(&changed);
        assert!(
            matches!(error, LuggageError::Seal(SealError::Damaged)),
            "{error:?}"
        );
        let error = refused(b"something else");
        assert!(
            matches!(error, LuggageError::Seal(SealError::Unknown)),
            "{error:?}"
        );
        // The key of one person and the messages of another do not go together.
        let mut mixed = packing(&old_paths, &bob, file.clone());
        pack(&mixed).unwrap();
        assert!(matches!(
            unpack(&file, &word, &new_paths),
            Err(LuggageError::Store(StoreError::Damaged))
        ));
        mixed.history = new_paths.data().join("nothing");
        pack(&mixed).unwrap_err();
        assert!(!beside(&file, ".part").exists());
        assert_eq!(count(&new_paths, bob.peer()), 2);
    }
}
