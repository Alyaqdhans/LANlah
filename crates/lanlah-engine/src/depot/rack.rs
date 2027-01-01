//! Where LANlah keeps files by itself, and what it knows about those that lie elsewhere.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io};

use lanlah_files::{Bookmark, Origin, PartSet, Progress, Stock, StockError, short_name};
use lanlah_store::{Holding, Whereabouts};
use lanlah_wire::file::{Cut, Listing, MAX_LISTING, hash_of};
use lanlah_wire::id::{BlobHash, PartHash};
use lanlah_wire::op::Timestamp;

use crate::farewell::leave;
use crate::files::write_atomically;
use crate::luggage::insist;

/// The longest name of a file that is kept here. Together with the folder, it is short
/// enough for programs that cannot open long paths.
const NAME: usize = 120;
/// Folder with what is in all files that are cut into parts.
const LISTINGS: &str = "listings";
/// The least number of a folder. The data can lie where somebody has folders of their own, and
/// those may be called `2024` or `cafe`.
const LEAST: u64 = 1 << 44;

/// What has to be known about a file to make sense of its listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    pub(crate) hash: BlobHash,
    pub(crate) is_folder: bool,
    pub(crate) size: u64,
}

impl Kind {
    /// What follows from the hash alone, because there is only one part.
    fn whole(self) -> Option<Listing> {
        let parts = match Cut::of(self.size).count(self.size) {
            0 if self.hash == BlobHash::of(&[]) => Vec::new(),
            1 => vec![PartHash::from_bytes(*self.hash.as_bytes())],
            _ => return None,
        };
        let is_file = !self.is_folder;
        is_file
            .then(|| Listing::file("", self.size, parts))
            .flatten()
    }

    /// Reads what somebody says is in it. Returns nothing if that is not true.
    pub(super) fn read(self, content: &[u8]) -> Option<Listing> {
        if self.is_folder {
            let is_right = BlobHash::of(content) == self.hash;
            let listing = is_right.then(|| Listing::decode(content)).flatten()?;
            return (listing.size() == self.size).then_some(listing);
        }
        let (parts, rest) = content.as_chunks::<32>();
        let parts: Vec<PartHash> = parts.iter().copied().map(PartHash::from_bytes).collect();
        let is_right = rest.is_empty() && hash_of(&parts) == self.hash;
        is_right
            .then(|| Listing::file("", self.size, parts))
            .flatten()
    }

    /// Bytes of its listing at most.
    pub(super) fn listing_size(self) -> usize {
        if self.is_folder {
            MAX_LISTING
        } else {
            Cut::of(self.size).count(self.size) as usize * 32
        }
    }
}

impl From<&Holding> for Kind {
    fn from(holding: &Holding) -> Self {
        Self {
            hash: holding.hash,
            is_folder: holding.is_folder,
            size: holding.size,
        }
    }
}

/// How others get to know what is in a file or folder.
pub(super) fn written(listing: &Listing, is_folder: bool) -> Vec<u8> {
    if is_folder {
        return listing.encode();
    }
    let parts = listing.files.iter().flat_map(|file| &file.parts);
    parts.flat_map(|part| *part.as_bytes()).collect()
}

/// The folder with everything that LANlah keeps by itself. Every file has a folder of its own
/// in there.
#[derive(Clone, Debug)]
pub(crate) struct Rack {
    root: PathBuf,
    /// The number of the last folder.
    last: Arc<AtomicU64>,
}

impl Rack {
    pub(crate) fn new(root: PathBuf) -> Self {
        // A clock that was turned back must not lead to a folder that exists.
        let folders = fs::read_dir(&root).into_iter().flatten().flatten();
        let numbers = folders.filter_map(|entry| number_of(&entry.file_name()));
        let last = numbers.fold(Timestamp::now().as_raw().max(LEAST), u64::max);
        Self {
            root,
            last: Arc::new(AtomicU64::new(last)),
        }
    }

    /// A place for a file with this name, where nothing has ever been.
    pub(crate) fn place(&self, name: &str) -> PathBuf {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.root
            .join(format!("{number:x}"))
            .join(short_name(name, NAME))
    }

    /// Everything that is made after this has a higher number.
    pub(crate) fn last(&self) -> u64 {
        self.last.load(Ordering::Relaxed)
    }

    /// The folder that belongs to nothing but this file.
    fn folder<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        let folder = path.parent()?;
        (folder.parent()? == self.root && folder.file_name()? != LISTINGS).then_some(folder)
    }

    /// Whether a file is kept in here.
    pub(crate) fn has(&self, path: &Path) -> bool {
        self.folder(path).is_some()
    }

    /// Removes a file that is kept here. Nothing happens to any other.
    pub(crate) fn clear(&self, path: &Path) {
        let Some(folder) = self.folder(path) else {
            return;
        };
        if let Err(error) = fs::remove_dir_all(folder)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "a file could not be removed");
        }
    }

    fn listing(&self, hash: BlobHash) -> PathBuf {
        self.root.join(LISTINGS).join(hash.to_string())
    }

    /// Finds out what is in a file, as far as that is known here.
    pub(super) fn load(&self, kind: Kind) -> Option<Listing> {
        kind.whole()
            .or_else(|| kind.read(&fs::read(self.listing(kind.hash)).ok()?))
    }

    /// Remembers what is in a file.
    pub(super) fn save(&self, kind: Kind, listing: &Listing) -> io::Result<()> {
        if kind.whole().is_some() {
            return Ok(());
        }
        let path = self.listing(kind.hash);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        write_atomically(&path, &written(listing, kind.is_folder))
    }

    /// Opens something, so that whatever is there of it can be handed out. Nothing changes on
    /// the disk.
    pub(super) fn open(&self, holding: &Holding) -> Result<Stock, StockError> {
        let listing = self.load(holding.into()).ok_or(StockError::Missing)?;
        let (listing, path) = (Arc::new(listing), PathBuf::from(&holding.path));
        if let Some(bookmark) = &holding.bookmark {
            let bookmark = Bookmark::decode(bookmark).ok_or(StockError::Missing)?;
            let picked = picked(holding);
            let picked = picked.as_ref();
            return Ok(Stock::recall(
                listing,
                path,
                holding.is_folder,
                &bookmark,
                picked,
            ));
        }
        let origin = match holding.place {
            Whereabouts::Own => Origin::Own,
            Whereabouts::Kept | Whereabouts::Saved | Whereabouts::Watched => Origin::Others,
        };
        Ok(Stock::complete(listing, path, holding.is_folder, origin))
    }

    /// Removes whatever nobody knows any more. Something may be left if there was no time to
    /// say goodbye. Folders with a number after `last` are too new for that.
    pub(super) fn tidy(&self, paths: &HashSet<PathBuf>, hashes: &HashSet<BlobHash>, last: u64) {
        let folders: HashSet<&Path> = paths.iter().filter_map(|path| self.folder(path)).collect();
        for entry in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            let path = entry.path();
            let is_old = number_of(&entry.file_name()).is_some_and(|number| number <= last);
            if is_old && !folders.contains(path.as_path()) {
                self.clear(&path.join("any"));
            }
        }
        let listings = fs::read_dir(self.root.join(LISTINGS));
        for entry in listings.into_iter().flatten().flatten() {
            let hash = entry.file_name().to_str().map(str::parse::<BlobHash>);
            if !matches!(hash, Some(Ok(hash)) if hashes.contains(&hash)) {
                // It is only a matter of a few bytes.
                drop(fs::remove_file(entry.path()));
            }
        }
    }
}

/// Which files of a folder the user wants to have, if that is not all of them.
pub(crate) fn picked(holding: &Holding) -> Option<PartSet> {
    let picked = holding.picked.as_ref()?;
    // Whoever has picked something does not want to have everything instead.
    Some(postcard::from_bytes(&picked.files).unwrap_or_else(|_| PartSet::none(0)))
}

/// Removes everything that LANlah has kept in a folder, but nothing else that may be there.
pub(crate) fn clear(root: &Path) -> io::Result<()> {
    let list = |folder: &Path| match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?.collect::<io::Result<Vec<_>>>(),
    };
    for entry in list(root)? {
        let path = entry.path();
        if number_of(&entry.file_name()).is_some() && path.is_dir() {
            insist(|| fs::remove_dir_all(&path))?;
        }
    }
    let listings = root.join(LISTINGS);
    for entry in list(&listings)? {
        // Those that were not written completely have an ending.
        let path = entry.path();
        let hash = path
            .file_stem()
            .and_then(OsStr::to_str)
            .map(str::parse::<BlobHash>);
        if matches!(hash, Some(Ok(_))) {
            insist(|| fs::remove_file(&path))?;
        }
    }
    leave(&listings)?;
    leave(root)
}

/// The number of a folder, unless it is called something else.
fn number_of(name: &OsStr) -> Option<u64> {
    let name = name.to_str()?;
    let number = u64::from_str_radix(name, 16).ok()?;
    (number >= LEAST && name == format!("{number:x}")).then_some(number)
}

/// Copies whatever is there of something to another place, and makes sure that every part of
/// it is right.
pub(super) fn copy(
    from: &Stock,
    to: PathBuf,
    progress: &Progress,
) -> Result<Option<Stock>, StockError> {
    let listing = Arc::clone(from.listing());
    let copy = Stock::begin(listing, to, from.is_folder(), from.choice().as_ref())?;
    let have = from.have();
    for part in have.rows().flat_map(|(first, count)| first..first + count) {
        if progress.is_cancelled() {
            copy.discard();
            return Ok(None);
        }
        copy.write(part, &from.read(part)?)?;
    }
    copy.rest();
    Ok(Some(copy))
}

/// How a path is written down.
pub(crate) fn text_of(path: &Path) -> Result<String, StockError> {
    let text = path.to_str().map(str::to_owned);
    text.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidFilename).into())
}

#[cfg(test)]
mod tests {
    use lanlah_files::pack;

    use super::*;

    #[test]
    fn only_what_is_kept_here_is_ever_removed() {
        let home = tempfile::tempdir().unwrap();
        let rack = Rack::new(home.path().join("files"));
        let kept: Vec<PathBuf> = (0..3).map(|_| rack.place("../a photo.png")).collect();
        for path in &kept {
            assert!(path.ends_with(".._a photo.png"), "{path:?}");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        let own = home.path().join("mine.txt");
        fs::write(&own, "x").unwrap();
        let folders = ["2024", "cafe", "00001a2b3c4d5e6f", "1A2B3C4D5E6F7"];
        let folders = folders.map(|name| home.path().join("files").join(name));
        for folder in &folders {
            fs::create_dir(folder).unwrap();
        }
        for path in [
            own.clone(),
            home.path().join("files/mine.txt"),
            home.path().join("files/listings/x"),
            home.path().to_owned(),
            PathBuf::new(),
        ] {
            rack.clear(&path);
        }
        assert!(own.exists() && kept.iter().all(|path| path.exists()));
        rack.clear(&kept[0]);
        let is_there: Vec<bool> = kept.iter().map(|path| path.exists()).collect();
        assert_eq!(is_there, [false, true, true]);
        let known = HashSet::from([kept[2].clone()]);
        let last = rack.last();
        let new = rack.place("new");
        fs::create_dir(new.parent().unwrap()).unwrap();
        rack.tidy(&known, &HashSet::new(), last);
        assert!(new.parent().unwrap().exists());
        let is_there: Vec<bool> = kept.iter().map(|path| path.exists()).collect();
        assert_eq!(is_there, [false, false, true]);
        assert!(folders.iter().all(|folder| folder.exists()));
    }

    #[test]
    fn listings_are_only_believed_if_they_are_true() {
        let home = tempfile::tempdir().unwrap();
        let rack = Rack::new(home.path().join("files"));
        let folder = home.path().join("a folder");
        fs::create_dir(&folder).unwrap();
        for (name, size) in [("small", 9), ("large", 700_000), ("empty", 0)] {
            fs::write(folder.join(name), vec![7; size]).unwrap();
        }
        for path in [&folder, &folder.join("large")] {
            let packed = pack(path, &Progress::default()).unwrap();
            let kind = Kind {
                hash: packed.hash,
                is_folder: packed.is_folder,
                size: packed.listing.size(),
            };
            assert_eq!(rack.load(kind), None);
            rack.save(kind, &packed.listing).unwrap();
            let loaded = rack.load(kind).unwrap();
            assert_eq!(loaded.files.len(), packed.listing.files.len());
            let content = written(&packed.listing, packed.is_folder);
            assert!(content.len() <= kind.listing_size());
            assert!(kind.read(&content).is_some());
            assert_eq!(kind.read(&content[1..]), None);
            // The size of a file only shows once its last part has arrived.
            let size = kind.size + 300_000;
            assert_eq!(Kind { size, ..kind }.read(&content), None);
        }
        // These need nothing but their hash.
        for name in ["small", "empty"] {
            let packed = pack(&folder.join(name), &Progress::default()).unwrap();
            let kind = Kind {
                hash: packed.hash,
                is_folder: false,
                size: packed.listing.size(),
            };
            let loaded = rack.load(kind).unwrap();
            assert_eq!(loaded.files[0].parts, packed.listing.files[0].parts);
        }
    }

    #[test]
    fn a_copy_is_checked_on_the_way() {
        let home = tempfile::tempdir().unwrap();
        let rack = Rack::new(home.path().join("files"));
        let path = home.path().join("large");
        fs::write(&path, vec![7; 700_000]).unwrap();
        let progress = Progress::default();
        let packed = pack(&path, &progress).unwrap();
        let own = |listing| Stock::complete(Arc::new(listing), path.clone(), false, Origin::Own);
        let own = own(packed.listing);
        let copied = copy(&own, rack.place("large"), &progress).unwrap();
        let place = copied.unwrap().root();
        assert_eq!(fs::read(place).unwrap(), fs::read(&path).unwrap());

        fs::write(&path, vec![8; 700_000]).unwrap();
        own.rest();
        let copied = copy(&own, rack.place("large"), &progress);
        assert!(matches!(copied, Err(StockError::Changed)));
        progress.cancel();
        assert!(
            copy(&own, rack.place("large"), &progress)
                .unwrap()
                .is_none()
        );
    }
}
