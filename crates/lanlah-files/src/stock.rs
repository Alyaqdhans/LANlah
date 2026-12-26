//! What this computer has of something that was sent.
//!
//! Parts arrive in any order and from several people. Each of them is checked before it is
//! written to where it belongs, and can be handed on right after that. A file has another
//! name until all of it is there, so nobody opens half of one.

use std::collections::{BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bytes::Bytes;
use lanlah_wire::file::{Cut, Listing};
use serde::{Deserialize, Serialize};

use crate::names::{Names, unfinished};
use crate::system::{allow_holes, make_program, mark_as_foreign, read_at, write_at};
use crate::{PartSet, free_path, free_space};

/// Files that stay open.
const OPEN: usize = 8;
/// How often a file is given its final name when somebody else is just looking at it. The
/// pauses get longer and add up to five seconds.
const TRIES: u32 = 14;

/// Something went wrong with what this computer has.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StockError {
    /// What somebody has sent is not what it should be.
    #[error("a part is damaged")]
    Damaged,
    /// This part is not here.
    #[error("this part is not here")]
    Missing,
    /// The user or a program has changed the file.
    #[error("the file has changed")]
    Changed,
    /// The disk is full.
    #[error("there is not enough space on the disk")]
    Full,
    /// The disk cannot have files as large as this one.
    #[error("the file is too large for this disk")]
    TooLarge,
    /// Something else is wrong with the disk.
    #[error(transparent)]
    Disk(io::Error),
}

impl From<io::Error> for StockError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::Full,
            ErrorKind::FileTooLarge => Self::TooLarge,
            _ => Self::Disk(error),
        }
    }
}

/// Whose files these are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// Those of the user, where nothing is ever changed.
    Own,
    /// Somebody has sent them. Their names may be different on this computer.
    Others,
}

/// What has to be written down so that receiving can go on after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    have: PartSet,
    /// Whether nothing came after it.
    is_last: bool,
}

impl Bookmark {
    /// Which share of everything has arrived, from 0 to 1.
    #[must_use]
    pub fn share(&self) -> f64 {
        self.have.count() as f64 / self.have.size().max(1) as f64
    }

    /// The parts that have arrived.
    #[must_use]
    pub const fn have(&self) -> &PartSet {
        &self.have
    }
}

/// Where a part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Spot {
    file: usize,
    offset: u64,
    length: usize,
}

/// A file that is open.
#[derive(Clone, Debug)]
struct Handle {
    of: usize,
    file: Arc<File>,
    is_writable: bool,
}

#[derive(Debug)]
struct State {
    /// The file or folder. That of a file can still change in the end.
    root: PathBuf,
    have: PartSet,
    /// How many parts every file lacks. Those with their final name have none.
    missing: Vec<Option<u64>>,
    /// How many files do not have their final name.
    unfinished: usize,
    /// Open files, the ones used last at the end.
    open: VecDeque<Handle>,
    /// Those that are not needed any more. Closing them can take long, because a virus
    /// scanner may read all of what was written, so nobody else must wait for that.
    closing: Vec<Handle>,
    /// Files that were written since the last bookmark.
    fresh: BTreeSet<usize>,
    /// Files that began to arrive before the last start. They are checked once more in the
    /// end, because nobody knows what has happened to them in the meantime.
    old: BTreeSet<usize>,
}

/// What this computer has of a file or a folder.
#[derive(Debug)]
pub struct Stock {
    listing: Arc<Listing>,
    is_folder: bool,
    cut: Cut,
    /// The number of the first part of every file, and in the end that of all parts.
    firsts: Vec<u64>,
    names: Names,
    state: Mutex<State>,
    /// How many files are about to get their final name.
    finishing: AtomicUsize,
}

impl Stock {
    /// Something that is complete.
    #[must_use]
    pub fn complete(listing: Arc<Listing>, root: PathBuf, is_folder: bool, origin: Origin) -> Self {
        let names = match origin {
            Origin::Own => Names::default(),
            Origin::Others => Names::for_others(&listing),
        };
        let mut stock = Self::new(listing, root, is_folder, names);
        let state = stock
            .state
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        state.have = PartSet::all(state.have.size());
        state.missing.fill(None);
        state.unfinished = 0;
        stock
    }

    /// Something that begins to arrive, in a place where nothing is yet.
    ///
    /// # Errors
    ///
    /// Fails when there is no space for it or when nothing can be written there.
    pub fn begin(
        listing: Arc<Listing>,
        root: PathBuf,
        is_folder: bool,
    ) -> Result<Self, StockError> {
        if let Some(folder) = root.parent() {
            fs::create_dir_all(folder)?;
            if free_space(folder).is_some_and(|free| free < listing.size()) {
                return Err(StockError::Full);
            }
        }
        let names = Names::for_others(&listing);
        let stock = Self::new(listing, root, is_folder, names);
        stock.lay_out()?;
        Ok(stock)
    }

    /// Goes on with something that has begun to arrive. Whatever has disappeared in the
    /// meantime counts as missing again.
    ///
    /// # Errors
    ///
    /// Fails when nothing can be written there.
    pub fn resume(
        listing: Arc<Listing>,
        root: PathBuf,
        is_folder: bool,
        bookmark: &Bookmark,
    ) -> Result<Self, StockError> {
        let names = Names::for_others(&listing);
        let mut stock = Self::new(listing, root, is_folder, names);
        if bookmark.have.size() == stock.parts() {
            stock.look_for(bookmark);
        }
        stock.lay_out()?;
        Ok(stock)
    }

    fn new(listing: Arc<Listing>, root: PathBuf, is_folder: bool, names: Names) -> Self {
        let cut = listing.cut();
        let mut firsts = Vec::with_capacity(listing.files.len() + 1);
        let mut parts = 0;
        firsts.push(0);
        for file in &listing.files {
            parts += file.parts.len() as u64;
            firsts.push(parts);
        }
        let missing = listing.files.iter();
        let state = State {
            root,
            have: PartSet::none(parts),
            missing: missing.map(|file| Some(file.parts.len() as u64)).collect(),
            unfinished: listing.files.len(),
            open: VecDeque::new(),
            closing: Vec::new(),
            fresh: BTreeSet::new(),
            old: BTreeSet::new(),
        };
        Self {
            is_folder,
            cut,
            firsts,
            names,
            state: Mutex::new(state),
            finishing: AtomicUsize::new(0),
            listing,
        }
    }

    /// Works with the state. Files are closed once others can do so as well.
    fn with<T>(&self, run: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let result = run(&mut state);
        let closing = std::mem::take(&mut state.closing);
        drop(state);
        drop(closing);
        result
    }

    // --- What there is --------------------------------------------------------

    /// Everything that belongs to it.
    #[must_use]
    pub const fn listing(&self) -> &Arc<Listing> {
        &self.listing
    }

    /// Whether it is a folder.
    #[must_use]
    pub const fn is_folder(&self) -> bool {
        self.is_folder
    }

    /// Where it is.
    #[must_use]
    pub fn root(&self) -> PathBuf {
        self.with(|state| state.root.clone())
    }

    /// Where it can be found while it is still arriving.
    #[must_use]
    pub fn place(&self) -> PathBuf {
        self.with(|state| {
            if self.is_folder || state.missing.first() == Some(&None) {
                state.root.clone()
            } else {
                unfinished(&state.root)
            }
        })
    }

    /// How many parts there are at all.
    #[must_use]
    pub fn parts(&self) -> u64 {
        self.firsts[self.listing.files.len()]
    }

    /// The parts that are here.
    #[must_use]
    pub fn have(&self) -> PartSet {
        self.with(|state| state.have.clone())
    }

    /// Whether everything is here, with its final name.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.with(|state| state.unfinished == 0)
    }

    /// Whether a file is about to get its final name. That can take a while, because it may
    /// be checked once more, by LANlah or by a virus scanner.
    #[must_use]
    pub fn is_finishing(&self) -> bool {
        self.finishing.load(Ordering::Relaxed) > 0
    }

    /// Bytes of a part, or 0 if there is no such part.
    #[must_use]
    pub fn part_size(&self, part: u64) -> usize {
        self.find(part).map_or(0, |spot| spot.length)
    }

    /// The parts of a file.
    fn parts_of(&self, file: usize) -> Range<u64> {
        self.firsts[file]..self.firsts[file + 1]
    }

    fn find(&self, part: u64) -> Option<Spot> {
        if part >= self.parts() {
            return None;
        }
        // Empty files have the same first part as the one after them.
        let file = self.firsts.partition_point(|first| *first <= part) - 1;
        let size = self.listing.files[file].size;
        let range = self.cut.range(size, part - self.firsts[file]);
        Some(Spot {
            file,
            offset: range.start,
            length: (range.end - range.start) as usize,
        })
    }

    fn is_right(&self, part: u64, spot: Spot, content: &[u8]) -> bool {
        let file = &self.listing.files[spot.file];
        let expected = file.parts[(part - self.firsts[spot.file]) as usize];
        content.len() == spot.length && self.cut.hash(file.size, spot.offset, content) == expected
    }

    /// The final path of a file.
    fn path(&self, root: &Path, file: usize) -> PathBuf {
        if self.is_folder {
            self.names.file(&self.listing, root, file)
        } else {
            root.to_owned()
        }
    }

    // --- Reading --------------------------------------------------------------

    /// Reads a part and makes sure that it is still what it should be.
    ///
    /// # Errors
    ///
    /// Fails when the part is not here, has changed or cannot be read.
    pub fn read(&self, part: u64) -> Result<Bytes, StockError> {
        let spot = self.find(part).ok_or(StockError::Missing)?;
        let open = || {
            self.with(|state| {
                let is_here = state.have.contains(part);
                is_here.then(|| self.open(state, spot.file, false))
            })
        };
        let mut handle = open().ok_or(StockError::Missing)?;
        if handle
            .as_ref()
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
        {
            // Perhaps it has just been given its final name.
            thread::sleep(Duration::from_millis(20));
            handle = open().ok_or(StockError::Missing)?;
        }
        let mut content = vec![0; spot.length];
        let read = handle.and_then(|handle| read_at(&handle.file, &mut content, spot.offset));
        let error = match read {
            Ok(()) if self.is_right(part, spot, &content) => return Ok(content.into()),
            Ok(()) => StockError::Changed,
            Err(error) => match error.kind() {
                ErrorKind::NotFound => StockError::Missing,
                ErrorKind::UnexpectedEof => StockError::Changed,
                _ => error.into(),
            },
        };
        self.with(|state| state.close(|handle| handle.of == spot.file));
        Err(error)
    }

    /// Opens a file, unless it is open already.
    fn open(&self, state: &mut State, file: usize, is_writable: bool) -> io::Result<Handle> {
        let is_known = |handle: &Handle| handle.of == file && handle.is_writable >= is_writable;
        if let Some(place) = state.open.iter().position(is_known)
            && let Some(handle) = state.open.remove(place)
        {
            state.open.push_back(handle.clone());
            return Ok(handle);
        }
        let path = self.path(&state.root, file);
        let opened = if is_writable {
            let size = self.listing.files[file].size;
            let mut options = File::options();
            options.read(true).write(true).create(true).truncate(false);
            let opened = options.open(unfinished(&path))?;
            if opened.metadata()?.len() != size {
                allow_holes(&opened, true);
                opened.set_len(size)?;
            }
            opened
        } else if state.missing[file].is_some() {
            File::open(unfinished(&path))?
        } else {
            File::open(path)?
        };
        let handle = Handle {
            of: file,
            file: Arc::new(opened),
            is_writable,
        };
        if state.open.len() == OPEN {
            let oldest = state.open.pop_front();
            state.closing.extend(oldest);
        }
        state.open.push_back(handle.clone());
        Ok(handle)
    }

    /// Closes all files. They are opened again as soon as they are needed.
    pub fn rest(&self) {
        self.with(|state| state.close(|_| true));
    }

    // --- Receiving ------------------------------------------------------------

    /// Creates the folders, and the files in which nothing is.
    fn lay_out(&self) -> Result<(), StockError> {
        let root = self.root();
        if self.is_folder {
            for number in 0..=self.listing.folders.len() {
                fs::create_dir_all(self.names.folder(&self.listing, &root, number as u32))?;
            }
        }
        for (file, known) in self.listing.files.iter().enumerate() {
            if known.size > 0 {
                continue;
            }
            let mut options = File::options();
            options.write(true).create(true).truncate(false);
            let created = options.open(self.path(&root, file))?;
            if known.is_program && self.is_folder {
                make_program(&created);
            }
            self.with(|state| {
                if state.missing[file].take().is_some() {
                    state.unfinished -= 1;
                }
            });
        }
        Ok(())
    }

    /// Stores a part, unless it is damaged. Returns whether it was the last one and
    /// everything has its final name now. Can take a while when a file is complete that
    /// began to arrive before the last start.
    ///
    /// # Errors
    ///
    /// Fails when the part is not the right one or cannot be written.
    pub fn write(&self, part: u64, content: &[u8]) -> Result<bool, StockError> {
        let spot = self.find(part).ok_or(StockError::Damaged)?;
        if !self.is_right(part, spot, content) {
            return Err(StockError::Damaged);
        }
        let handle = self.with(|state| {
            let is_new = !state.have.contains(part);
            is_new.then(|| {
                state.fresh.insert(spot.file);
                self.open(state, spot.file, true)
            })
        });
        let Some(handle) = handle.transpose()? else {
            return Ok(false);
        };
        write_at(&handle.file, content, spot.offset)?;
        let is_whole = self.with(|state| {
            let is_new = state.have.insert(part);
            let missing = &mut state.missing[spot.file];
            if is_new {
                *missing = missing.map(|missing| missing.saturating_sub(1));
            }
            is_new && *missing == Some(0)
        });
        if !is_whole {
            return Ok(false);
        }
        self.finishing.fetch_add(1, Ordering::Relaxed);
        let result = self.finish(handle);
        self.finishing.fetch_sub(1, Ordering::Relaxed);
        result
    }

    /// Gives a file its final name, and returns whether it was the last one. If something is
    /// wrong with it, some of its parts are missing again instead.
    fn finish(&self, handle: Handle) -> Result<bool, StockError> {
        let file = handle.of;
        let is_old = self.with(|state| state.old.remove(&file));
        if is_old && !self.check_again(file, &handle.file) {
            return Ok(false);
        }
        let known = &self.listing.files[file];
        allow_holes(&handle.file, false);
        if known.parts.len() > 1 {
            handle.file.sync_data()?;
        }
        if known.is_program && self.is_folder {
            make_program(&handle.file);
        }
        // Programs may refuse to open a file that somebody else can still write to. The virus
        // scanner of Windows reads all of it as soon as it is closed, so that can take several
        // seconds.
        self.with(|state| state.close(|open| open.of == file && open.is_writable));
        drop(handle);

        let path = self.path(&self.root(), file);
        let from = unfinished(&path);
        let to = if self.is_folder || fs::symlink_metadata(&path).is_err() {
            path
        } else {
            // Something else has taken the name in the meantime.
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            free_path(path.parent().unwrap_or(Path::new("")), &name, false)
        };
        rename(&from, &to)?;
        let is_last = self.with(|state| {
            if !self.is_folder {
                state.root.clone_from(&to);
            }
            state.missing[file] = None;
            state.unfinished -= 1;
            state.unfinished == 0
        });
        mark_as_foreign(&to);
        Ok(is_last)
    }

    /// Reads all of a file again. Returns whether everything is right.
    fn check_again(&self, file: usize, handle: &File) -> bool {
        let mut content = Vec::new();
        let mut wrong = Vec::new();
        for part in self.parts_of(file) {
            if let Some(spot) = self.find(part) {
                content.resize(spot.length, 0);
                let is_read = read_at(handle, &mut content, spot.offset).is_ok();
                if !is_read || !self.is_right(part, spot, &content) {
                    wrong.push(part);
                }
            }
        }
        if wrong.is_empty() {
            return true;
        }
        tracing::warn!(
            parts = wrong.len(),
            "some of what had arrived has changed since"
        );
        self.with(|state| {
            for part in &wrong {
                state.have.remove(*part);
            }
            state.missing[file] = Some(wrong.len() as u64);
        });
        false
    }

    /// Finds out what is still there of what had arrived before.
    fn look_for(&mut self, bookmark: &Bookmark) {
        let mut have = PartSet::none(self.parts());
        let mut missing = Vec::with_capacity(self.listing.files.len());
        let mut old = BTreeSet::new();
        let root = self.root();
        let is_there = |path: &Path, size: u64| {
            fs::metadata(path).is_ok_and(|found| found.is_file() && found.len() == size)
        };
        for (file, known) in self.listing.files.iter().enumerate() {
            let parts = self.parts_of(file);
            let count = known.parts.len() as u64;
            missing.push(Some(count));
            let had: Vec<u64> = parts.filter(|part| bookmark.have.contains(*part)).collect();
            if had.is_empty() {
                continue;
            }
            let path = self.path(&root, file);
            if had.len() as u64 == count && is_there(&path, known.size) {
                // Small files are not brought to the disk one by one. If there was no time
                // to say goodbye, some of them may be nothing but a name.
                let is_right = count > 1 || bookmark.is_last || {
                    let spot = self.find(had[0]);
                    let content = fs::read(&path);
                    spot.zip(content.ok())
                        .is_some_and(|(spot, content)| self.is_right(had[0], spot, &content))
                };
                if is_right {
                    have.insert_row(had[0], count);
                    missing[file] = None;
                }
            } else if is_there(&unfinished(&path), known.size) {
                // The last part comes again, so that the file is checked and gets its name.
                let had = &had[..had.len().min(known.parts.len() - 1)];
                for part in had {
                    have.insert(*part);
                }
                missing[file] = Some(count - had.len() as u64);
                old.insert(file);
            }
        }
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        state.have = have;
        state.unfinished = missing.iter().flatten().count();
        state.missing = missing;
        state.old = old;
    }

    /// Writes down what has arrived, after making sure that it is on the disk. With
    /// `is_last`, nothing comes after it before the next start.
    ///
    /// # Errors
    ///
    /// Fails when the disk does.
    pub fn bookmark(&self, is_last: bool) -> io::Result<Bookmark> {
        let (have, fresh) =
            self.with(|state| (state.have.clone(), std::mem::take(&mut state.fresh)));
        for file in fresh {
            let handle = self.with(|state| {
                // Those with their final name are on the disk or small.
                let is_open = state.missing[file].is_some_and(|missing| missing > 0);
                is_open.then(|| self.open(state, file, true)).transpose()
            })?;
            if let Some(handle) = handle {
                handle.file.sync_data()?;
            }
        }
        Ok(Bookmark { have, is_last })
    }

    /// Deletes everything that has arrived, but nothing else that may be in the folder.
    pub fn discard(&self) {
        let missing = self.listing.files.iter();
        let missing = missing.map(|file| Some(file.parts.len() as u64)).collect();
        let (root, before) = self.with(|state| {
            state.have = PartSet::none(self.parts());
            state.unfinished = self.listing.files.len();
            // What is deleted does not have to be closed first, so no virus scanner reads it.
            (
                state.root.clone(),
                std::mem::replace(&mut state.missing, missing),
            )
        });
        for (file, missing) in before.into_iter().enumerate() {
            let path = self.path(&root, file);
            let path = if missing.is_none() {
                path
            } else {
                unfinished(&path)
            };
            if let Err(error) = fs::remove_file(&path)
                && error.kind() != ErrorKind::NotFound
            {
                tracing::warn!(%error, ?path, "a file could not be deleted");
            }
        }
        self.rest();
        if self.is_folder {
            // From the innermost to the outermost. Those with something else in it stay.
            for number in (0..=self.listing.folders.len()).rev() {
                let folder = self.names.folder(&self.listing, &root, number as u32);
                drop(fs::remove_dir(folder));
            }
        }
    }
}

impl State {
    /// Closes some of the files, but only after nobody has to wait for that any more.
    fn close(&mut self, is_done: impl Fn(&Handle) -> bool) {
        let (done, open) = self.open.drain(..).partition(is_done);
        self.open = open;
        self.closing.extend::<VecDeque<_>>(done);
    }
}

/// Renames a file, also if somebody else is just looking at it.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 1;
    loop {
        let result = fs::rename(from, to);
        let is_busy = result.as_ref().is_err_and(|error| {
            // Sharing violation, lock violation, and what is made of them now and then.
            cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
        });
        if !is_busy || tries == TRIES {
            return result;
        }
        thread::sleep(Duration::from_millis(50) * tries);
        tries += 1;
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::{Progress, pack};

    /// Something to send: a folder with files of all kinds.
    struct Sender {
        folder: TempDir,
        listing: Arc<Listing>,
        stock: Stock,
    }

    fn content(size: usize, seed: usize) -> Vec<u8> {
        (0..size)
            .map(|n| (n * 31 / 7 + n / 1000 + seed) as u8)
            .collect()
    }

    const FILES: [(&str, usize); 6] = [
        ("read me.txt", 40),
        ("nothing", 0),
        ("data/large.bin", 1_500_000),
        ("data/نص.txt", 262_144),
        ("data/more/a", 1),
        ("data/more/b", 262_145),
    ];

    fn sender() -> Sender {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("things");
        fs::create_dir_all(root.join("data/more")).unwrap();
        fs::create_dir_all(root.join("empty")).unwrap();
        for (seed, (name, size)) in FILES.iter().enumerate() {
            fs::write(root.join(name), content(*size, seed)).unwrap();
        }
        let listing = pack(&root, &Progress::default()).unwrap().listing;
        let listing = Arc::new(Listing::decode(&listing.encode()).unwrap());
        let stock = Stock::complete(Arc::clone(&listing), root, true, Origin::Own);
        Sender {
            folder,
            listing,
            stock,
        }
    }

    fn assert_same(root: &Path) {
        for (seed, (name, size)) in FILES.iter().enumerate() {
            let found = fs::read(root.join(name)).unwrap();
            assert!(found == content(*size, seed), "{name}");
        }
        assert!(root.join("empty").is_dir());
        let entries = fs::read_dir(root.join("data")).unwrap();
        assert_eq!(entries.count(), 3, "something is left over");
    }

    /// Hands over some parts. Returns whether one of them was the last one.
    fn send(from: &Stock, to: &Stock, parts: impl IntoIterator<Item = u64>) -> bool {
        let write = |part| to.write(part, &from.read(part).unwrap()).unwrap();
        let ends = parts.into_iter().map(write).filter(|is_last| *is_last);
        let count = ends.count();
        assert!(count <= 1);
        count == 1
    }

    #[test]
    fn a_folder_arrives_in_any_order() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
        let parts = stock.parts();
        assert_eq!(parts, 1 + 6 + 1 + 1 + 2);
        assert!(!stock.is_complete());
        // The other way round, and every second one first.
        let order: Vec<_> = (0..parts)
            .rev()
            .step_by(2)
            .chain((0..parts).rev())
            .collect();
        assert!(send(&sender.stock, &stock, order));
        assert!(stock.is_complete() && stock.have().is_complete());
        assert_same(&root);
        // It can be handed on.
        let next = sender.folder.path().join("again");
        let again = Stock::begin(Arc::clone(&sender.listing), next.clone(), true).unwrap();
        assert!(send(&stock, &again, 0..parts));
        assert_same(&next);
    }

    #[test]
    fn damaged_parts_are_refused() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root, true).unwrap();
        let mut wrong = sender.stock.read(1).unwrap().to_vec();
        wrong[100] ^= 1;
        assert!(matches!(stock.write(1, &wrong), Err(StockError::Damaged)));
        assert!(matches!(
            stock.write(1, &wrong[1..]),
            Err(StockError::Damaged)
        ));
        assert!(matches!(stock.write(99, &wrong), Err(StockError::Damaged)));
        assert!(matches!(stock.read(1), Err(StockError::Missing)));
        assert_eq!(stock.have().count(), 0);
        assert_eq!((stock.part_size(1), stock.part_size(99)), (262_144, 0));
    }

    #[test]
    fn half_of_a_file_has_another_name() {
        let sender = sender();
        let file = sender.folder.path().join("things/data/large.bin");
        let packed = pack(&file, &Progress::default()).unwrap();
        let listing = Arc::new(packed.listing);
        let own = Stock::complete(Arc::clone(&listing), file.clone(), false, Origin::Own);
        let root = sender.folder.path().join("large.bin");
        let stock = Stock::begin(listing, root.clone(), false).unwrap();
        assert!(!send(&own, &stock, [3, 0]));
        assert!(!root.exists());
        assert_eq!(stock.place(), sender.folder.path().join("large.bin.part"));
        assert_eq!(stock.read(3).unwrap(), own.read(3).unwrap());
        // Something else takes the name, and must not be lost.
        fs::write(&root, "precious").unwrap();
        assert!(send(&own, &stock, 0..stock.parts()));
        assert_eq!(fs::read(&root).unwrap(), b"precious");
        let arrived = sender.folder.path().join("large (2).bin");
        assert_eq!(
            (stock.root(), stock.place()),
            (arrived.clone(), arrived.clone())
        );
        assert!(fs::read(arrived).unwrap() == fs::read(file).unwrap());
        assert!(!sender.folder.path().join("large.bin.part").exists());
    }

    #[test]
    fn own_files_that_change_are_not_handed_out() {
        let sender = sender();
        let root = sender.stock.root();
        let mut content = fs::read(root.join("data/large.bin")).unwrap();
        content[300_000] ^= 1;
        fs::write(root.join("data/large.bin"), &content).unwrap();
        fs::remove_file(root.join("data/more/a")).unwrap();
        let state: Vec<_> = (0..sender.stock.parts())
            .map(|part| match sender.stock.read(part) {
                Ok(_) => 'x',
                Err(StockError::Changed) => 'c',
                Err(StockError::Missing) => 'm',
                Err(error) => panic!("{error}"),
            })
            .collect();
        assert_eq!(state.iter().filter(|state| **state == 'c').count(), 1);
        assert_eq!(state.iter().filter(|state| **state == 'm').count(), 1);
    }

    #[test]
    fn receiving_goes_on_after_a_restart() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        for is_last in [true, false] {
            let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
            send(&sender.stock, &stock, [0, 2, 3, 5, 8]);
            let bookmark = stock.bookmark(is_last).unwrap();
            // Came after the bookmark, so nobody knows about it.
            send(&sender.stock, &stock, [6]);
            drop(stock);

            let bookmark: Bookmark =
                postcard::from_bytes(&postcard::to_stdvec(&bookmark).unwrap()).unwrap();
            let resume = |bookmark| {
                let listing = Arc::clone(&sender.listing);
                Stock::resume(listing, root.clone(), true, bookmark).unwrap()
            };
            let stock = resume(&bookmark);
            assert_eq!(stock.have().count(), 5);
            assert!(!stock.is_complete());
            let missing: Vec<_> = (0..stock.parts())
                .filter(|part| !stock.have().contains(*part))
                .collect();
            assert!(send(&sender.stock, &stock, missing));
            assert_same(&root);
            // Nothing is missing any more.
            let bookmark = stock.bookmark(true).unwrap();
            drop(stock);
            assert!(resume(&bookmark).is_complete());
            fs::remove_dir_all(&root).unwrap();
            assert_eq!(resume(&bookmark).have().count(), 0);
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn what_was_changed_in_the_meantime_comes_again() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
        // Everything except for the last part of the large file.
        let large = sender
            .listing
            .files
            .iter()
            .position(|f| f.size == 1_500_000);
        let parts = stock.parts_of(large.unwrap());
        let last = parts.end - 1;
        send(
            &sender.stock,
            &stock,
            (0..stock.parts()).filter(|part| *part != last),
        );
        let bookmark = stock.bookmark(true).unwrap();
        drop(stock);
        let path = root.join("data/large.bin.part");
        let file = File::options().write(true).open(&path).unwrap();
        write_at(&file, b"oops", 600_000).unwrap();
        drop(file);
        fs::write(root.join("read me.txt"), "short").unwrap();

        let listing = Arc::clone(&sender.listing);
        let stock = Stock::resume(listing, root.clone(), true, &bookmark).unwrap();
        assert!(!send(&sender.stock, &stock, [0, last]));
        assert!(path.exists() && !stock.is_complete());
        let missing = stock.have().next_missing(0).unwrap();
        assert_eq!(missing, parts.start + 600_000 / 262_144);
        assert!(send(&sender.stock, &stock, [missing]));
        assert_same(&root);
    }

    #[test]
    fn a_name_without_content_is_noticed_after_a_crash() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
        send(&sender.stock, &stock, [0]);
        let bookmark = stock.bookmark(false).unwrap();
        drop(stock);
        fs::write(root.join("read me.txt"), [0; 40]).unwrap();
        let listing = Arc::clone(&sender.listing);
        let stock = Stock::resume(listing, root, true, &bookmark).unwrap();
        assert_eq!(stock.have().count(), 0);
        assert!(!stock.is_complete());
    }

    #[test]
    fn nothing_is_left_but_what_belongs_to_somebody_else() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        for has_guest in [false, true] {
            let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
            send(&sender.stock, &stock, [0, 2, 9]);
            if has_guest {
                fs::write(root.join("data/mine.txt"), "mine").unwrap();
            }
            stock.discard();
            assert_eq!(root.exists(), has_guest);
            assert_eq!(stock.have().count(), 0);
        }
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        assert_eq!(fs::read_dir(root.join("data")).unwrap().count(), 1);
    }

    #[test]
    fn several_people_can_send_at_once() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true).unwrap();
        let ends = thread::scope(|scope| {
            let threads: Vec<_> = (0..4)
                .map(|shift| {
                    let (from, to) = (&sender.stock, &stock);
                    scope.spawn(move || {
                        let parts = to.parts();
                        let order = (0..parts).map(|part| (part + shift * 3) % parts);
                        let ends = order.map(|part| to.write(part, &from.read(part).unwrap()));
                        ends.filter(|end| *end.as_ref().unwrap()).count()
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .sum::<usize>()
        });
        assert_eq!(ends, 1);
        assert_same(&root);
    }

    /// `cargo test --profile fast -p lanlah-files receiving -- --ignored --show-output`, with the
    /// size in megabytes in `SIZE`, and how many of them arrive in a second in `PACE`.
    #[test]
    #[ignore = "says how fast this computer is"]
    fn speed_of_receiving() {
        let number = |name, usual| {
            let given = std::env::var(name).ok();
            given.map_or(usual, |text| text.parse::<u64>().unwrap())
        };
        let (size, pace) = (number("SIZE", 1000), number("PACE", 120));
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("large.bin");
        let mut file = File::create(&path).unwrap();
        let mut block = content(1_000_000, 1);
        for number in 0..size {
            block[..8].copy_from_slice(&number.to_le_bytes());
            io::Write::write_all(&mut file, &block).unwrap();
        }
        drop(file);
        let listing = Arc::new(pack(&path, &Progress::default()).unwrap().listing);
        let from = Stock::complete(Arc::clone(&listing), path, false, Origin::Own);
        let to = Stock::begin(listing, folder.path().join("there.bin"), false).unwrap();
        let began = std::time::Instant::now();
        let next = std::sync::atomic::AtomicU64::new(0);
        let receive = || {
            loop {
                let part = next.fetch_add(1, Ordering::Relaxed);
                if part >= from.parts() {
                    return;
                }
                let bytes = part * from.part_size(0) as u64;
                let due = Duration::from_secs_f64(bytes as f64 / (pace as f64 * 1e6));
                thread::sleep(due.saturating_sub(began.elapsed()));
                let content = from.read(part).unwrap();
                let start = std::time::Instant::now();
                if to.write(part, &content).unwrap() {
                    let end = start.elapsed().as_secs_f64();
                    println!("all of it had come {end:.2} s before the end");
                }
            }
        };
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(receive);
            }
        });
        let seconds = began.elapsed().as_secs_f64();
        println!(
            "{size} MB in {seconds:.2} s: {:.0} MB/s",
            size as f64 / seconds
        );
    }
}
