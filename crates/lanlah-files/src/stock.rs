//! What this computer has of something that was sent.
//!
//! Parts arrive in any order and from several people. Each of them is checked before it is
//! written to where it belongs, and can be handed on right after that. A file has another
//! name until all of it is there, so nobody opens half of one.
//!
//! Of a folder, some files are enough. The others can come later, or never.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bytes::Bytes;
use lanlah_wire::file::{Cut, Listing};
use serde::{Deserialize, Serialize};

use crate::names::{Names, is_unfinished, unfinished};
use crate::system::{allow_holes, make_program, mark_as_foreign, read_at, write_at};
use crate::{PartSet, free_path, free_space};

/// Files that stay open.
const OPEN: usize = 8;
/// How often a file is given its final name, or deleted, when somebody else is just looking at
/// it. The pauses get longer and add up to five seconds.
const TRIES: u32 = 14;
/// Bytes of two files that are compared at once.
const BLOCK: usize = 256 * 1024;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    have: PartSet,
    /// Whether nothing came after it.
    is_last: bool,
    /// How many bytes that is. Versions before 0.7.0 did not write that down.
    size: Option<u64>,
}

impl Bookmark {
    /// How it is stored.
    ///
    /// # Panics
    ///
    /// Never in practice: bookmarks are plain data.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let data = postcard::to_stdvec(&(&self.have, self.is_last));
        let data = data.expect("bookmarks are plain data");
        match &self.size {
            Some(size) => postcard::to_extend(size, data).expect("bookmarks are plain data"),
            None => data,
        }
    }

    /// Reads one that was stored, maybe by an earlier version.
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let ((have, is_last), rest) = postcard::take_from_bytes(data).ok()?;
        Some(Self {
            have,
            is_last,
            size: postcard::from_bytes(rest).ok(),
        })
    }

    /// How many bytes have arrived of something that has `total` of them.
    #[must_use]
    pub fn size(&self, total: u64) -> u64 {
        // Parts can have different sizes, so this is only a guess.
        let share = self.have.count() as f64 / self.have.size().max(1) as f64;
        self.size.unwrap_or((total as f64 * share) as u64)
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
    /// The files that are wanted, if that is not all of them. Those that are here always are.
    wanted: Option<PartSet>,
    /// How many files do not have their final name.
    unfinished: usize,
    /// How many of them are wanted.
    awaited: usize,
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
    /// Whether all of it was deleted. Whatever is still being written then comes too late.
    is_gone: bool,
}

/// What this computer has of a file or a folder.
#[derive(Debug)]
pub struct Stock {
    listing: Arc<Listing>,
    is_folder: bool,
    cut: Cut,
    /// The number of the first part of every file, and in the end that of all parts.
    firsts: Vec<u64>,
    names: Arc<Names>,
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
        let state = stock.own_state();
        state.have = PartSet::all(state.have.size());
        state.missing.fill(None);
        state.unfinished = 0;
        state.awaited = 0;
        stock
    }

    /// Something that begins to arrive, in a place where nothing is yet. Of a folder, only the
    /// files in `choice` are wanted, or all of them.
    ///
    /// # Errors
    ///
    /// Fails when there is no space for it or when nothing can be written there.
    pub fn begin(
        listing: Arc<Listing>,
        root: PathBuf,
        is_folder: bool,
        choice: Option<&PartSet>,
    ) -> Result<Self, StockError> {
        if let Some(folder) = root.parent() {
            fs::create_dir_all(folder)?;
        }
        let names = Names::for_others(&listing);
        let mut stock = Self::new(listing, root, is_folder, names);
        stock.own_state().want(choice);
        stock.make_room()?;
        stock.lay_out()?;
        Ok(stock)
    }

    /// The same for something that may never arrive completely, because somebody only looks at it.
    /// So there does not have to be space for all of it.
    ///
    /// # Errors
    ///
    /// Fails when nothing can be written there.
    pub fn begin_loosely(listing: Arc<Listing>, root: PathBuf) -> Result<Self, StockError> {
        if let Some(folder) = root.parent() {
            fs::create_dir_all(folder)?;
        }
        let names = Names::for_others(&listing);
        let stock = Self::new(listing, root, false, names);
        stock.lay_out()?;
        Ok(stock)
    }

    /// Goes on with something that has begun to arrive. Whatever has disappeared in the
    /// meantime counts as missing again, and what has arrived of files that are not wanted any
    /// more is removed.
    ///
    /// # Errors
    ///
    /// Fails when there is no space for the rest or when nothing can be written there.
    pub fn resume(
        listing: Arc<Listing>,
        root: PathBuf,
        is_folder: bool,
        bookmark: &Bookmark,
        choice: Option<&PartSet>,
    ) -> Result<Self, StockError> {
        if let Some(folder) = root.parent() {
            fs::create_dir_all(folder)?;
        }
        let stock = Self::recall(listing, root, is_folder, bookmark, choice);
        stock.let_go();
        stock.make_room()?;
        stock.lay_out()?;
        Ok(stock)
    }

    /// The same, but only to hand out what has arrived. Nothing changes on the disk.
    #[must_use]
    pub fn recall(
        listing: Arc<Listing>,
        root: PathBuf,
        is_folder: bool,
        bookmark: &Bookmark,
        choice: Option<&PartSet>,
    ) -> Self {
        let names = Names::for_others(&listing);
        let mut stock = Self::new(listing, root, is_folder, names);
        if bookmark.have.size() == stock.parts() {
            stock.look_for(bookmark);
        }
        stock.own_state().want(choice);
        stock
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
            wanted: None,
            unfinished: listing.files.len(),
            awaited: listing.files.len(),
            open: VecDeque::new(),
            closing: Vec::new(),
            fresh: BTreeSet::new(),
            old: BTreeSet::new(),
            is_gone: false,
        };
        Self {
            is_folder,
            cut,
            firsts,
            names: Arc::new(names),
            state: Mutex::new(state),
            finishing: AtomicUsize::new(0),
            listing,
        }
    }

    /// The state, as long as nobody else knows this one.
    fn own_state(&mut self) -> &mut State {
        self.state.get_mut().unwrap_or_else(PoisonError::into_inner)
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

    /// Whether a part is here.
    #[must_use]
    pub fn has(&self, part: u64) -> bool {
        self.with(|state| state.have.contains(part))
    }

    /// How many bytes those are.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.with(|state| self.size_here(state))
    }

    /// The parts that nobody has to send any more: those that are here, and those of files
    /// that are not wanted.
    #[must_use]
    pub fn unneeded(&self) -> PartSet {
        self.with(|state| {
            let mut parts = state.have.clone();
            for (first, count) in state.wanted.iter().flat_map(PartSet::gaps) {
                let (start, end) = (first as usize, (first + count) as usize);
                let (start, end) = (self.firsts[start], self.firsts[end]);
                parts.insert_row(start, end - start);
            }
            parts
        })
    }

    /// The files that are wanted, if that is not all of them. Those that are here always are.
    #[must_use]
    pub fn choice(&self) -> Option<PartSet> {
        self.with(|state| state.wanted.clone())
    }

    /// Whether everything is here, with its final name.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.with(|state| state.unfinished == 0)
    }

    /// The same for everything that is wanted.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.with(|state| state.awaited == 0)
    }

    /// Where everything is on this computer, or is going to be.
    #[must_use]
    pub fn places(&self) -> Places {
        Places {
            listing: Arc::clone(&self.listing),
            names: Arc::clone(&self.names),
            root: self.root(),
            is_folder: self.is_folder,
        }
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

    /// How many bytes are here.
    fn size_here(&self, state: &State) -> u64 {
        let files = self.listing.files.iter().zip(&state.missing).enumerate();
        let sizes = files.map(|(file, (known, missing))| match missing {
            None => known.size,
            Some(missing) if *missing == known.parts.len() as u64 => 0,
            Some(_) => {
                let parts = self
                    .parts_of(file)
                    .filter(|part| state.have.contains(*part));
                parts.map(|part| self.part_size(part) as u64).sum()
            }
        });
        sizes.sum()
    }

    /// How many bytes all files have that are wanted and of which nothing is here. The others
    /// may have all of their space already.
    fn size_to_come(&self, state: &State) -> u64 {
        let files = self.listing.files.iter().zip(&state.missing).enumerate();
        let files = files.filter(|(file, (known, missing))| {
            **missing == Some(known.parts.len() as u64) && state.wants(*file)
        });
        files.map(|(_, (known, _))| known.size).sum()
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
        self.names.path(&self.listing, root, self.is_folder, file)
    }

    /// The folders that something wanted is in, one flag for each. The outermost one comes
    /// first.
    fn needed_folders(&self) -> Vec<bool> {
        self.with(|state| {
            let folders = &self.listing.folders;
            let mut needed = vec![state.wanted.is_none(); folders.len() + 1];
            needed[0] = true;
            for (first, count) in state.wanted.iter().flat_map(PartSet::rows) {
                for file in &self.listing.files[first as usize..(first + count) as usize] {
                    needed[file.folder as usize] = true;
                }
            }
            // Folders come after the one they are in.
            for number in (1..needed.len()).rev() {
                if needed[number] {
                    needed[folders[number - 1].parent as usize] = true;
                }
            }
            needed
        })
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

    /// Makes sure that there is space for everything that is still to come.
    fn make_room(&self) -> Result<(), StockError> {
        let (root, size) = self.with(|state| (state.root.clone(), self.size_to_come(state)));
        let folder = root.parent().unwrap_or(&root);
        if free_space(folder).is_some_and(|free| free < size) {
            return Err(StockError::Full);
        }
        Ok(())
    }

    /// Creates the folders, and the files in which nothing is.
    fn lay_out(&self) -> Result<(), StockError> {
        let root = self.root();
        if self.is_folder {
            let folders = self.needed_folders().into_iter().enumerate();
            for (number, _) in folders.filter(|(_, is_needed)| *is_needed) {
                fs::create_dir_all(self.names.folder(&self.listing, &root, number as u32))?;
            }
        }
        for (file, known) in self.listing.files.iter().enumerate() {
            if known.size > 0 || !self.with(|state| state.wants(file)) {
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
                    state.awaited -= 1;
                }
            });
        }
        Ok(())
    }

    /// From now on, only these files are wanted, or all of them if there is no `choice`. Those
    /// that are here stay. What has arrived of others is removed, so nobody may be writing any
    /// of it at the same time.
    ///
    /// # Errors
    ///
    /// Fails when there is no space for the rest or when nothing can be written there.
    pub fn choose(&self, choice: Option<&PartSet>) -> Result<(), StockError> {
        self.with(|state| state.want(choice));
        self.let_go();
        self.make_room()?;
        self.lay_out()
    }

    /// Removes what has arrived of files that are not wanted, and the folders for them.
    fn let_go(&self) {
        let unwanted = self.with(|state| {
            let wanted = state.wanted.clone()?;
            let files = wanted
                .gaps()
                .flat_map(|(first, count)| first..first + count);
            let unwanted: Vec<_> = files.map(|file| file as usize).collect();
            for file in &unwanted {
                let parts = self.parts_of(*file);
                let count = parts.end - parts.start;
                if state.missing[*file] != Some(count) {
                    state.have.remove_row(parts.start, count);
                    state.missing[*file] = Some(count);
                }
                state.fresh.remove(file);
                state.old.remove(file);
            }
            state.close(|handle| !wanted.contains(handle.of as u64));
            Some(unwanted)
        });
        let Some(unwanted) = unwanted else {
            return;
        };
        // There may be a million files, so only what is really there is looked at.
        let root = self.root();
        let folder = |number: usize| self.names.folder(&self.listing, &root, number as u32);
        let mut exists = vec![true];
        for (number, known) in (1..).zip(&self.listing.folders) {
            exists.push(exists[known.parent as usize] && folder(number).is_dir());
        }
        let there = || (0..exists.len()).filter(|number| exists[*number]);
        let mut left = HashSet::new();
        for number in there() {
            let entries = fs::read_dir(folder(number)).into_iter().flatten().flatten();
            let paths = entries.map(|entry| entry.path());
            left.extend(paths.filter(|path| is_unfinished(path)));
        }
        let files = &self.listing.files;
        let unwanted = unwanted.into_iter().filter(|_| !left.is_empty());
        for file in unwanted.filter(|file| exists[files[*file].folder as usize]) {
            let path = unfinished(&self.path(&root, file));
            if left.contains(&path)
                && let Err(error) = fs::remove_file(&path)
            {
                tracing::warn!(%error, ?path, "a file could not be deleted");
            }
        }
        let needed = self.needed_folders();
        for number in there().rev().filter(|number| !needed[*number]) {
            // Those with something else in it stay.
            drop(fs::remove_dir(folder(number)));
        }
    }

    /// Stores a part, unless it is damaged. Returns whether it was the last one that is wanted
    /// and everything has its final name now. Can take a while when a file is complete that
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
            let is_new = !state.have.contains(part) && state.wants(spot.file);
            (is_new && !state.is_gone).then(|| {
                state.fresh.insert(spot.file);
                self.open(state, spot.file, true)
            })
        });
        let Some(handle) = handle.transpose()? else {
            return Ok(false);
        };
        write_at(&handle.file, content, spot.offset)?;
        let is_whole = self.with(|state| {
            if state.is_gone {
                return false;
            }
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
        let mut to = path;
        if let Ok(found) = fs::symlink_metadata(&to)
            && !(found.is_file() && adds_nothing(&to, &from))
        {
            // Something else has taken the name in the meantime. Whoever looks into a folder
            // expects everything in it under its own name, so there the other one gets a new
            // one.
            let free = free_beside(&to, found.is_dir());
            if self.is_folder {
                rename(&to, &free)?;
            } else {
                to = free;
            }
        }
        rename(&from, &to)?;
        let is_last = self.with(|state| {
            if !self.is_folder {
                state.root.clone_from(&to);
            }
            state.missing[file] = None;
            state.unfinished -= 1;
            state.awaited -= 1;
            state.awaited == 0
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
            if had.is_empty() && count > 0 {
                continue;
            }
            let path = self.path(&root, file);
            if count == 0 {
                missing[file] = (!is_there(&path, 0)).then_some(0);
                continue;
            }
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
        let state = self.own_state();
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
        let (have, size, fresh) = self.with(|state| {
            let fresh = std::mem::take(&mut state.fresh);
            (state.have.clone(), self.size_here(state), fresh)
        });
        for file in fresh {
            let handle = self.with(|state| {
                // Those with their final name are on the disk or small.
                let is_open = state.missing[file].is_some_and(|missing| missing > 0);
                let handle = (is_open && !state.is_gone).then(|| self.open(state, file, true));
                handle.transpose()
            })?;
            if let Some(handle) = handle {
                handle.file.sync_data()?;
            }
        }
        Ok(Bookmark {
            have,
            is_last,
            size: Some(size),
        })
    }

    /// The same at once, because a busy disk can take long. As long as the computer goes on
    /// running, nothing is missing then. Otherwise that is found in the end, when everything that
    /// began to arrive before the last start is checked once more.
    #[must_use]
    pub fn hasty_bookmark(&self) -> Bookmark {
        self.with(|state| Bookmark {
            have: state.have.clone(),
            is_last: false,
            size: Some(self.size_here(state)),
        })
    }

    /// Copies a single file of a folder to another place, and makes sure that all of it is
    /// right. Returns where it is, because something else may have the name already.
    ///
    /// # Errors
    ///
    /// Fails when the file is not here, has changed, or cannot be written there.
    pub fn save(&self, file: usize, to: &Path) -> Result<PathBuf, StockError> {
        let known = self.listing.files.get(file).ok_or(StockError::Missing)?;
        if self.with(|state| state.missing[file].is_some()) {
            return Err(StockError::Missing);
        }
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
            if free_space(folder).is_some_and(|free| free < known.size) {
                return Err(StockError::Full);
            }
        }
        // Something else may have the name already.
        let to = free_beside(to, false);
        let from = unfinished(&to);
        let write = || {
            let mut copy = File::create(&from)?;
            for part in self.parts_of(file) {
                copy.write_all(&self.read(part)?)?;
            }
            if known.is_program {
                make_program(&copy);
            }
            Ok(())
        };
        let written = write().and_then(|()| Ok(rename(&from, &to)?));
        if let Err(error) = written {
            drop(fs::remove_file(&from));
            return Err(error);
        }
        mark_as_foreign(&to);
        Ok(to)
    }

    /// Deletes everything that has arrived, but nothing else that may be in the folder. Nothing
    /// can be stored any more after that.
    pub fn discard(&self) {
        let folders = self.needed_folders();
        let missing = self.listing.files.iter();
        let missing = missing.map(|file| Some(file.parts.len() as u64)).collect();
        let (root, before, wanted) = self.with(|state| {
            state.is_gone = true;
            state.have = PartSet::none(self.parts());
            state.unfinished = self.listing.files.len();
            let wanted = state.wanted.clone();
            state.awaited = wanted
                .as_ref()
                .map_or(state.unfinished, |wanted| wanted.count() as usize);
            // What is deleted does not have to be closed first, so no virus scanner reads it.
            (
                state.root.clone(),
                std::mem::replace(&mut state.missing, missing),
                wanted,
            )
        });
        for (file, missing) in before.into_iter().enumerate() {
            if wanted
                .as_ref()
                .is_some_and(|wanted| !wanted.contains(file as u64))
            {
                continue;
            }
            let path = self.path(&root, file);
            let path = if missing.is_none() {
                path
            } else {
                unfinished(&path)
            };
            if let Err(error) = insist(|| fs::remove_file(&path))
                && error.kind() != ErrorKind::NotFound
            {
                tracing::warn!(%error, ?path, "a file could not be deleted");
            }
        }
        self.rest();
        if self.is_folder {
            // From the innermost to the outermost. Those with something else in it stay.
            let folders = folders.into_iter().enumerate().rev();
            for (number, _) in folders.filter(|(_, is_needed)| *is_needed) {
                let folder = self.names.folder(&self.listing, &root, number as u32);
                drop(fs::remove_dir(folder));
            }
        }
    }
}

impl State {
    /// Whether a file is wanted.
    fn wants(&self, file: usize) -> bool {
        let wanted = self.wanted.as_ref();
        wanted.is_none_or(|wanted| wanted.contains(file as u64))
    }

    /// From now on, these files are wanted, or all of them. Those that are here always are.
    fn want(&mut self, choice: Option<&PartSet>) {
        self.wanted = choice.and_then(|choice| {
            let mut wanted = PartSet::none(self.missing.len() as u64);
            for (first, count) in choice.rows() {
                wanted.insert_row(first, count);
            }
            for (file, missing) in (0..).zip(&self.missing) {
                if missing.is_none() {
                    wanted.insert(file);
                }
            }
            (!wanted.is_complete()).then_some(wanted)
        });
        let files = self.missing.iter().enumerate();
        let awaited = files.filter(|(file, missing)| missing.is_some() && self.wants(*file));
        self.awaited = awaited.count();
    }

    /// Closes some of the files, but only after nobody has to wait for that any more.
    fn close(&mut self, is_done: impl Fn(&Handle) -> bool) {
        let (done, open) = self.open.drain(..).partition(is_done);
        self.open = open;
        self.closing.extend::<VecDeque<_>>(done);
    }
}

/// Where everything in a folder is on this computer, or is going to be.
#[derive(Clone, Debug)]
pub struct Places {
    listing: Arc<Listing>,
    names: Arc<Names>,
    root: PathBuf,
    is_folder: bool,
}

impl Places {
    /// The folder itself.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// One of the files, by its position in the listing.
    #[must_use]
    pub fn file(&self, file: usize) -> Option<PathBuf> {
        let is_known = file < self.listing.files.len();
        is_known.then(|| {
            self.names
                .path(&self.listing, &self.root, self.is_folder, file)
        })
    }
}

/// A path next to another one where nothing is yet, with almost the same name.
fn free_beside(path: &Path, is_folder: bool) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    free_path(path.parent().unwrap_or(Path::new("")), &name, is_folder)
}

/// Whether there is nothing in an old file that is not in the new one as well. A computer that
/// stops at the wrong moment can leave files behind that are too short or full of zeros.
fn adds_nothing(old: &Path, new: &Path) -> bool {
    let compare = || -> io::Result<bool> {
        let (old, new) = (File::open(old)?, File::open(new)?);
        let size = old.metadata()?.len();
        if size > new.metadata()?.len() {
            return Ok(false);
        }
        let (mut before, mut after) = (vec![0; BLOCK], vec![0; BLOCK]);
        for offset in (0..size).step_by(BLOCK) {
            let length = (size - offset).min(BLOCK as u64) as usize;
            read_at(&old, &mut before[..length], offset)?;
            read_at(&new, &mut after[..length], offset)?;
            let mut bytes = before[..length].iter().zip(&after[..length]);
            if !bytes.all(|(old, new)| old == new || *old == 0) {
                return Ok(false);
            }
        }
        Ok(true)
    };
    compare().unwrap_or(false)
}

/// Renames a file, also if somebody else is just looking at it.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    insist(|| fs::rename(from, to))
}

/// Does something with a file, also if somebody else is just looking at it.
fn insist(deed: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let mut tries = 1;
    loop {
        let result = deed();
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
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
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
        let again = Stock::begin(Arc::clone(&sender.listing), next.clone(), true, None).unwrap();
        assert!(send(&stock, &again, 0..parts));
        assert_same(&next);
    }

    #[test]
    fn damaged_parts_are_refused() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root, true, None).unwrap();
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
        let stock = Stock::begin(listing, root.clone(), false, None).unwrap();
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
    fn nothing_comes_back_after_it_was_deleted() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
        let (_, large) = choose(&sender, &["large.bin"]);
        send(&sender.stock, &stock, large[..2].iter().copied());
        assert!(root.join("data/large.bin.part").exists());
        stock.discard();
        assert!(!root.exists());
        // Something was still on its way, and something else wants to note how far it has come.
        assert!(!send(&sender.stock, &stock, 0..stock.parts()));
        assert_eq!(stock.bookmark(true).unwrap().have().count(), 0);
        assert!(!root.exists());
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
            let stock =
                Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
            send(&sender.stock, &stock, [0, 2, 3, 5, 8]);
            let bookmark = stock.bookmark(is_last).unwrap();
            // Came after the bookmark, so nobody knows about it.
            send(&sender.stock, &stock, [6]);
            drop(stock);

            assert_eq!(
                Bookmark::decode(&bookmark.encode()).as_ref(),
                Some(&bookmark)
            );
            let resume = |bookmark| {
                let listing = Arc::clone(&sender.listing);
                Stock::resume(listing, root.clone(), true, bookmark, None).unwrap()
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
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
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
        let stock = Stock::resume(listing, root.clone(), true, &bookmark, None).unwrap();
        assert!(!send(&sender.stock, &stock, [0, last]));
        assert!(path.exists() && !stock.is_complete());
        let missing = stock.have().next_missing(0).unwrap();
        assert_eq!(missing, parts.start + 600_000 / 262_144);
        assert!(send(&sender.stock, &stock, [missing]));
        assert_same(&root);
        // Whoever has written something else there keeps it.
        assert_eq!(fs::read(root.join("read me (2).txt")).unwrap(), b"short");
    }

    /// There was no time to wait for the disk, and then the power was gone.
    #[test]
    fn what_never_reached_the_disk_comes_again() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
        let mut files = sender.listing.files.iter();
        let large = files.position(|file| file.size == 1_500_000).unwrap();
        let parts = stock.parts_of(large);
        let last = parts.end - 1;
        let others = (0..stock.parts()).filter(|part| *part != last);
        send(&sender.stock, &stock, others);
        let bookmark = stock.hasty_bookmark();
        assert_eq!(bookmark.have(), &stock.have());
        drop(stock);
        let path = root.join("data/large.bin.part");
        let file = File::options().write(true).open(path).unwrap();
        write_at(&file, &vec![0; 262_144], 262_144).unwrap();
        drop(file);

        let listing = Arc::clone(&sender.listing);
        let stock = Stock::resume(listing, root.clone(), true, &bookmark, None).unwrap();
        // That is only noticed once all of it seems to be there.
        assert!(!send(&sender.stock, &stock, [last]));
        assert_eq!(stock.have().next_missing(0), Some(parts.start + 1));
        assert!(send(&sender.stock, &stock, [parts.start + 1]));
        assert_same(&root);
    }

    #[test]
    fn a_name_without_content_is_noticed_after_a_crash() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
        send(&sender.stock, &stock, [0]);
        let bookmark = stock.bookmark(false).unwrap();
        drop(stock);
        fs::write(root.join("read me.txt"), [0; 40]).unwrap();
        let listing = Arc::clone(&sender.listing);
        let stock = Stock::resume(listing, root.clone(), true, &bookmark, None).unwrap();
        assert_eq!(stock.have().count(), 0);
        assert!(!stock.is_complete());
        // There is nothing in it that anybody could miss.
        assert!(send(&sender.stock, &stock, 0..stock.parts()));
        assert_same(&root);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
    }

    #[test]
    fn nothing_is_left_but_what_belongs_to_somebody_else() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        for has_guest in [false, true] {
            let stock =
                Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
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

    /// The files of the sender with these names, as a choice, and all of their parts.
    fn choose(sender: &Sender, names: &[&str]) -> (PartSet, Vec<u64>) {
        let files = &sender.listing.files;
        let mut choice = PartSet::none(files.len() as u64);
        let mut parts = Vec::new();
        for (file, known) in files.iter().enumerate() {
            if names.contains(&known.name.as_str()) {
                choice.insert(file as u64);
                parts.extend(sender.stock.parts_of(file));
            }
        }
        assert_eq!(choice.count(), names.len() as u64);
        (choice, parts)
    }

    /// Everything in a folder, with its path from there.
    fn all_in(root: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut open = vec![root.to_owned()];
        while let Some(folder) = open.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                found.push(name.replace('\\', "/"));
                if path.is_dir() {
                    open.push(path);
                }
            }
        }
        found.sort();
        found
    }

    #[test]
    fn some_files_of_a_folder_are_enough() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let listing = || Arc::clone(&sender.listing);
        let (some, parts) = choose(&sender, &["نص.txt", "nothing"]);
        let stock = Stock::begin(listing(), root.clone(), true, Some(&some)).unwrap();
        assert_eq!(stock.choice(), Some(some.clone()));
        assert!(!stock.is_settled());
        assert_eq!(stock.unneeded().count(), stock.parts() - parts.len() as u64);
        assert!(send(&sender.stock, &stock, parts.clone()));
        assert!(stock.is_settled() && !stock.is_complete());
        assert!(stock.unneeded().is_complete());
        assert_eq!(all_in(&root), ["data", "data/نص.txt", "nothing"]);
        assert_eq!((stock.size(), stock.have().count()), (262_144, 1));
        // Nobody has asked for this one.
        assert!(!send(&sender.stock, &stock, [0]));
        assert_eq!(stock.have().count(), 1);

        // They can be handed on without touching anything, also after a restart.
        let bookmark = stock.bookmark(true).unwrap();
        assert_eq!(bookmark.size(0), 262_144);
        drop(stock);
        let known = Stock::recall(listing(), root.clone(), true, &bookmark, Some(&some));
        assert_eq!(
            known.read(parts[0]).unwrap(),
            sender.stock.read(parts[0]).unwrap()
        );
        assert!(known.is_settled());
        drop(known);
        fs::remove_dir_all(&root).unwrap();
        let gone = Stock::recall(listing(), root.clone(), true, &bookmark, Some(&some));
        assert_eq!(gone.have().count(), 0);
        assert!(!root.exists());
    }

    #[test]
    fn a_choice_can_change_at_any_time() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let listing = || Arc::clone(&sender.listing);
        let stock = Stock::begin(listing(), root.clone(), true, None).unwrap();
        let (_, large) = choose(&sender, &["large.bin"]);
        let (_, first) = choose(&sender, &["read me.txt"]);
        send(
            &sender.stock,
            &stock,
            first.iter().copied().chain(large[..3].iter().copied()),
        );
        assert!(root.join("data/large.bin.part").exists());

        // What is here stays, and nothing is left of what is not wanted any more.
        let (some, parts) = choose(&sender, &["b"]);
        stock.choose(Some(&some)).unwrap();
        assert!(!stock.is_settled());
        assert_eq!(stock.have().rows().collect::<Vec<_>>(), [(first[0], 1)]);
        assert_eq!(stock.choice().unwrap().count(), 3);
        assert!(!root.join("data/large.bin.part").exists());
        assert!(send(&sender.stock, &stock, parts));
        let here = ["data", "data/more", "data/more/b", "nothing", "read me.txt"];
        assert_eq!(all_in(&root), here);

        // More of it can come later, and in the end all of it.
        let (_, rest) = choose(&sender, &["a"]);
        let bookmark = stock.bookmark(true).unwrap();
        drop(stock);
        let (more, _) = choose(&sender, &["a", "b"]);
        let stock = Stock::resume(listing(), root.clone(), true, &bookmark, Some(&more)).unwrap();
        assert!(send(&sender.stock, &stock, rest));
        stock.choose(None).unwrap();
        assert!(!stock.is_settled() && stock.choice().is_none());
        assert!(send(&sender.stock, &stock, 0..stock.parts()));
        assert!(stock.is_complete());
        assert_same(&root);
    }

    #[test]
    fn a_choice_is_kept_when_everything_goes() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let (some, parts) = choose(&sender, &["a", "large.bin"]);
        let listing = Arc::clone(&sender.listing);
        let stock = Stock::begin(listing, root.clone(), true, Some(&some)).unwrap();
        send(&sender.stock, &stock, parts[..4].iter().copied());
        // The disk was full before anything could be written.
        fs::write(root.join("data/more/b.part"), "").unwrap();
        fs::write(root.join("data/mine.part"), "mine").unwrap();
        let (none, _) = choose(&sender, &[]);
        stock.choose(Some(&none)).unwrap();
        assert!(stock.is_settled());
        assert_eq!(all_in(&root), ["data", "data/mine.part"]);
        stock.discard();
        assert_eq!(all_in(&root), ["data", "data/mine.part"]);
    }

    #[test]
    fn nothing_of_the_user_is_lost() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let (some, parts) = choose(&sender, &["a"]);
        let listing = Arc::clone(&sender.listing);
        let stock = Stock::begin(listing, root.clone(), true, Some(&some)).unwrap();
        send(&sender.stock, &stock, parts);
        fs::write(root.join("read me.txt"), "my own words").unwrap();
        fs::create_dir(root.join("data/large.bin")).unwrap();
        // It is the same, or as much of it as had come to the disk.
        fs::write(root.join("data/نص.txt"), &content(262_144, 3)[..5000]).unwrap();
        fs::write(root.join("data/more/b"), [0; 9]).unwrap();
        stock.choose(None).unwrap();
        assert!(send(&sender.stock, &stock, 0..stock.parts()));
        for (seed, (name, size)) in FILES.iter().enumerate() {
            let found = fs::read(root.join(name)).unwrap();
            assert!(found == content(*size, seed), "{name}");
        }
        assert_eq!(
            fs::read(root.join("read me (2).txt")).unwrap(),
            b"my own words"
        );
        assert!(root.join("data/large.bin (2)").is_dir());
        assert_eq!(fs::read_dir(root.join("data")).unwrap().count(), 4);
        assert_eq!(fs::read_dir(root.join("data/more")).unwrap().count(), 2);
    }

    #[test]
    fn a_single_file_can_be_saved_elsewhere() {
        let sender = sender();
        let file = |name| {
            let mut files = sender.listing.files.iter();
            files.position(|file| file.name == name).unwrap()
        };
        let to = sender.folder.path().join("elsewhere/copy.bin");
        for (number, name) in ["copy.bin", "copy (2).bin"].iter().enumerate() {
            let saved = sender.stock.save(file("large.bin"), &to).unwrap();
            assert_eq!(saved, to.with_file_name(name), "{number}");
            assert!(fs::read(saved).unwrap() == content(1_500_000, 2));
        }
        let places = sender.stock.places();
        assert_eq!(
            places.file(file("b")).unwrap(),
            sender.stock.root().join("data/more/b")
        );
        assert_eq!(places.file(99), None);
        // What is not right is not copied.
        fs::write(places.file(file("b")).unwrap(), "changed").unwrap();
        assert!(matches!(
            sender.stock.save(file("b"), &to),
            Err(StockError::Changed)
        ));
        assert_eq!(all_in(to.parent().unwrap()), ["copy (2).bin", "copy.bin"]);
    }

    #[test]
    fn bookmarks_of_earlier_versions_can_be_read() {
        let mut have = PartSet::none(10);
        have.insert_row(2, 5);
        let data = postcard::to_stdvec(&(have.clone(), true)).unwrap();
        let bookmark = Bookmark::decode(&data).unwrap();
        assert_eq!((bookmark.have(), bookmark.size(3000)), (&have, 1500));
        assert_eq!(bookmark.encode(), data);
        assert_eq!(Bookmark::decode(&[]), None);
    }

    #[test]
    fn several_people_can_send_at_once() {
        let sender = sender();
        let root = sender.folder.path().join("arrived");
        let stock = Stock::begin(Arc::clone(&sender.listing), root.clone(), true, None).unwrap();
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
            file.write_all(&block).unwrap();
        }
        drop(file);
        let listing = Arc::new(pack(&path, &Progress::default()).unwrap().listing);
        let from = Stock::complete(Arc::clone(&listing), path, false, Origin::Own);
        let to = Stock::begin(listing, folder.path().join("there.bin"), false, None).unwrap();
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
