//! Looking into a folder that was sent, and picking files out of it.
//!
//! There may be a million files in it. So whatever takes a while for all of them happens in the
//! background, and a set of files is a few bits for each of them. Files are known by their
//! place on the screen, where everything in a folder follows each other.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use iced::Task;
use lanlah_engine::wire::file::{AttachmentId, File, Listing, hash_of};
use lanlah_engine::wire::op::Media;
use lanlah_engine::{Command, FileState, PartSet, Pick, clean_name};

use super::dialog::{self, Question};
use super::files::{choose_place, is_program, open_outside, outside, save_as, show};
use super::{App, MAX_QUERY, Message};
use crate::ui::field::Draft;

/// The answer usually comes in less than this. Nothing is shown before that.
const MOMENT: Duration = Duration::from_millis(400);
/// If there are no more rows than this, all folders are open from the start.
const FEW: usize = 16;
/// Nobody has to search among fewer files than this.
const MANY: usize = 12;

/// Something about the folder that the user looks into.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Looks into a folder.
    Look(AttachmentId),
    /// That was enough.
    Close,
    /// Nobody has said yet what is in it.
    Wait(AttachmentId),
    /// Everything in it is in order.
    Grown(AttachmentId, Arc<Tree>),
    /// Opens or closes a folder in it.
    Unfold(u32),
    /// Picks something, or does not want it after all.
    Toggle(Row),
    /// Files whose names contain what was searched for.
    Found(String, Vec<u32>),
    /// Fetches what was picked.
    Fetch,
    /// The user has decided where to.
    FetchTo(AttachmentId, Pick, PathBuf),
    /// Opens a file that is here.
    Open(u32),
    /// The same, although it is a program.
    OpenProgram(u32),
    /// Shows a file in its folder.
    Reveal(u32),
    /// Copies a file to another place.
    SaveAs(u32),
    /// The user has decided where to put it.
    Save(AttachmentId, usize, PathBuf),
}

/// What a row is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// Everything at once, or everything that was found.
    All,
    /// A folder, by its number.
    Folder(u32),
    /// A file, by its place.
    File(u32),
}

/// A folder in the one that was sent, or that one itself.
#[derive(Debug, Default)]
struct Branch {
    /// In how many others it is.
    depth: usize,
    /// The folders in it, in alphabetical order.
    folders: Vec<u32>,
    /// The places of all files in it, no matter how deep they are. Its own ones come last.
    all: Range<u32>,
    own: Range<u32>,
}

/// Everything in a folder, in the order in which it is shown.
#[derive(Debug)]
pub(crate) struct Tree {
    listing: Arc<Listing>,
    /// The outermost one comes first, like in the listing.
    branches: Vec<Branch>,
    /// Which file is at which place.
    files: Vec<u32>,
    /// How many bytes the files before a place have, and in the end all of them.
    sizes: Vec<u64>,
    /// The number of the first part of every file in the listing, and in the end of all parts.
    firsts: Vec<u64>,
}

/// The number at the beginning of a text, without zeros in front of it, and what follows.
fn number(text: &str) -> (&str, &str) {
    let end = text.find(|letter: char| !letter.is_ascii_digit());
    let (digits, rest) = text.split_at(end.unwrap_or(text.len()));
    (digits.trim_start_matches('0'), rest)
}

/// Compares texts like somebody who reads them: 9 comes before 10, and it does not matter
/// whether letters are large or small.
fn by_reading(mut left: &str, mut right: &str) -> Ordering {
    loop {
        let (Some(a), Some(b)) = (left.chars().next(), right.chars().next()) else {
            return left.len().cmp(&right.len());
        };
        let order = if a.is_ascii_digit() && b.is_ascii_digit() {
            let (first, second);
            (first, left) = number(left);
            (second, right) = number(right);
            // Without zeros in front of it, the longer one is the larger one.
            let order = first.len().cmp(&second.len());
            order.then_with(|| first.cmp(second))
        } else {
            left = &left[a.len_utf8()..];
            right = &right[b.len_utf8()..];
            a.to_lowercase().cmp(b.to_lowercase())
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// Compares names of files or folders. Their endings only count if everything else is the
/// same.
fn by_name(one: &str, other: &str) -> Ordering {
    fn split(name: &str) -> (&str, &str) {
        let parts = name.rsplit_once('.');
        parts
            .filter(|(stem, _)| !stem.is_empty())
            .unwrap_or((name, ""))
    }

    let ((one_stem, one_ending), (stem, ending)) = (split(one), split(other));
    by_reading(one_stem, stem)
        .then_with(|| by_reading(one_ending, ending))
        .then_with(|| one.cmp(other))
}

impl Tree {
    /// Puts everything in order. Takes about a second for a million files.
    pub(crate) fn grow(listing: Arc<Listing>) -> Self {
        let mut branches = vec![Branch::default()];
        for (number, folder) in (1..).zip(&listing.folders) {
            let depth = branches[folder.parent as usize].depth + 1;
            branches.push(Branch {
                depth,
                ..Branch::default()
            });
            branches[folder.parent as usize].folders.push(number);
        }
        let name = |number: &u32| listing.folders[*number as usize - 1].name.as_str();
        for branch in &mut branches {
            branch.folders.sort_by(|a, b| by_name(name(a), name(b)));
        }

        // How many files every folder has itself, and then where they are.
        let mut counts = vec![0_u32; branches.len()];
        for file in &listing.files {
            counts[file.folder as usize] += 1;
        }
        let mut next = 0;
        settle(&mut branches, &counts, 0, &mut next);
        let mut free: Vec<u32> = branches.iter().map(|branch| branch.own.start).collect();
        let mut files = vec![0; listing.files.len()];
        for (number, file) in (0..).zip(&listing.files) {
            let place = &mut free[file.folder as usize];
            files[*place as usize] = number;
            *place += 1;
        }
        let name = |number: &u32| listing.files[*number as usize].name.as_str();
        for branch in &branches {
            let own = &mut files[branch.own.start as usize..branch.own.end as usize];
            own.sort_by(|a, b| by_name(name(a), name(b)));
        }

        let sum = |sum: &mut u64, size: u64| {
            let before = *sum;
            *sum += size;
            Some(before)
        };
        let sizes = files.iter().map(|file| listing.files[*file as usize].size);
        let parts = listing.files.iter().map(|file| file.parts.len() as u64);
        let sizes = sizes.chain([0]).scan(0, sum).collect();
        let firsts = parts.chain([0]).scan(0, sum).collect();
        Self {
            listing,
            branches,
            files,
            sizes,
            firsts,
        }
    }

    /// How many files there are.
    pub(crate) fn len(&self) -> usize {
        self.files.len()
    }

    /// How many bytes some files have.
    fn size(&self, files: &PartSet) -> u64 {
        let rows = files.rows();
        rows.map(|(first, count)| self.sizes[(first + count) as usize] - self.sizes[first as usize])
            .sum()
    }

    /// A file, by its place.
    fn file(&self, place: u32) -> &File {
        &self.listing.files[self.files[place as usize] as usize]
    }

    /// The names of the folders around something, from the outermost to the innermost one.
    fn path(&self, folder: u32) -> Vec<&str> {
        let mut names = Vec::new();
        let mut folder = folder as usize;
        while folder > 0 {
            let known = &self.listing.folders[folder - 1];
            names.push(known.name.as_str());
            folder = known.parent as usize;
        }
        names.reverse();
        names
    }

    /// The places of all files with this in their names, or in that of a folder around them.
    pub(crate) fn find(&self, query: &str) -> Vec<u32> {
        let query = query.trim().to_lowercase();
        let has = |name: &str| name.to_lowercase().contains(&query);
        let mut is_found = vec![false; self.branches.len()];
        for (number, folder) in (1..).zip(&self.listing.folders) {
            is_found[number] = is_found[folder.parent as usize] || has(&folder.name);
        }
        let places = 0..self.files.len() as u32;
        let found = places.filter(|place| {
            let file = self.file(*place);
            is_found[file.folder as usize] || has(&file.name)
        });
        found.collect()
    }
}

/// Gives a folder and everything in it their places.
fn settle(branches: &mut [Branch], counts: &[u32], folder: usize, next: &mut u32) {
    let start = *next;
    for number in 0..branches[folder].folders.len() {
        let inner = branches[folder].folders[number] as usize;
        settle(branches, counts, inner, next);
    }
    let own = *next..*next + counts[folder];
    *next = own.end;
    branches[folder].all = start..own.end;
    branches[folder].own = own;
}

/// Rows that follow each other.
#[derive(Clone, Debug)]
enum Stretch {
    One(Row),
    /// The files at these places, which are in so many folders.
    Files(Range<u32>, usize),
}

/// All rows of the list.
#[derive(Debug, Default)]
struct Rows {
    /// Every stretch with the number of its first row.
    stretches: Vec<(usize, Stretch)>,
    count: usize,
}

impl Rows {
    fn push(&mut self, stretch: Stretch) {
        let length = match &stretch {
            Stretch::One(_) => 1,
            Stretch::Files(files, _) => files.len(),
        };
        if length > 0 {
            self.stretches.push((self.count, stretch));
            self.count += length;
        }
    }

    /// Lists what is in a folder, and in all folders in it that are open.
    fn list(&mut self, tree: &Tree, open: &HashSet<u32>, folder: u32) {
        let branch = &tree.branches[folder as usize];
        for inner in &branch.folders {
            self.push(Stretch::One(Row::Folder(*inner)));
            if open.contains(inner) {
                self.list(tree, open, *inner);
            }
        }
        self.push(Stretch::Files(branch.own.clone(), branch.depth));
    }
}

/// What was searched for, and what was found.
#[derive(Debug)]
struct Finding {
    query: String,
    places: Vec<u32>,
    set: PartSet,
}

/// Whether something in a row is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// All of it is here.
    Here,
    /// Nothing of it was picked.
    Free,
    /// Some of it was picked.
    Partly,
    /// All of it was picked, as far as it is not here.
    Picked,
}

/// The folder that the user looks into.
#[derive(Debug)]
pub(crate) struct Inside {
    pub(crate) of: AttachmentId,
    name: String,
    /// What the engine has said last.
    news: Option<Box<lanlah_engine::Inside>>,
    pub(crate) tree: Option<Arc<Tree>>,
    /// Whether it takes longer than a moment until somebody says what is in it.
    is_slow: bool,
    here: PartSet,
    /// What is on its way.
    coming: PartSet,
    /// What should be, once the user agrees.
    picked: PartSet,
    /// The folders that are open.
    open: HashSet<u32>,
    pub(crate) query: Draft,
    found: Option<Finding>,
    rows: Rows,
    /// How often there was another list. Everyone begins at its top.
    pub(crate) list: u64,
}

impl Inside {
    fn new(of: AttachmentId, name: String) -> Self {
        let nothing = || PartSet::none(0);
        Self {
            of,
            name,
            news: None,
            tree: None,
            is_slow: false,
            here: nothing(),
            coming: nothing(),
            picked: nothing(),
            open: HashSet::new(),
            query: Draft::new(MAX_QUERY),
            found: None,
            rows: Rows::default(),
            list: 0,
        }
    }

    /// Whether there is anything to see.
    pub(crate) const fn is_visible(&self) -> bool {
        self.tree.is_some() || self.is_slow
    }

    /// Whether there is enough in it to search for something.
    pub(crate) fn has_many(&self) -> bool {
        self.tree.as_ref().is_some_and(|tree| tree.len() >= MANY)
    }

    /// Whether somebody is about to say what is in it.
    pub(crate) fn is_coming(&self) -> bool {
        let news = self.news.as_ref();
        news.is_none_or(|news| news.is_coming || news.listing.is_some())
    }

    /// Takes in what is in the folder.
    fn plant(&mut self, tree: Arc<Tree>) {
        let files = tree.len() as u64;
        self.picked = PartSet::none(files);
        self.coming = PartSet::none(files);
        // Nobody has to open everything in a small folder, or one after the other of those with
        // nothing but another one in them.
        if tree.branches.len() + tree.len() <= FEW {
            self.open = (0..tree.branches.len() as u32).collect();
        }
        let mut folder = &tree.branches[0];
        while let ([only], true) = (&folder.folders[..], folder.own.is_empty()) {
            self.open.insert(*only);
            folder = &tree.branches[*only as usize];
        }
        self.tree = Some(tree);
        self.take_stock();
        self.lay_out();
        self.list += 1;
    }

    /// Finds out what is here, what is on its way, and what is still picked.
    fn take_stock(&mut self) {
        let (Some(tree), Some(news)) = (&self.tree, &self.news) else {
            return;
        };
        let files = tree.len() as u64;
        let is_untouched = self.picked == self.coming;
        (self.here, self.coming) = (PartSet::none(files), PartSet::none(files));
        if news.have.is_complete() && news.wanted.is_complete() {
            self.here = PartSet::all(files);
        } else if news.wanted.count() > 0 {
            for (place, file) in (0..).zip(&tree.files) {
                let file = *file as usize;
                let parts = tree.firsts[file]..tree.firsts[file + 1];
                let count = parts.end - parts.start;
                if !news.wanted.contains(file as u64) {
                } else if news.have.count_in(parts) == count {
                    self.here.insert(place);
                } else {
                    self.coming.insert(place);
                }
            }
        }
        if is_untouched {
            self.picked = self.coming.clone();
        } else {
            self.picked.remove_all(&self.here);
        }
    }

    /// Finds out which rows there are.
    fn lay_out(&mut self) {
        let Some(tree) = &self.tree else {
            return;
        };
        let mut rows = Rows::default();
        if let Some(found) = &self.found {
            if !found.places.is_empty() {
                rows.push(Stretch::One(Row::All));
            }
            rows.count += found.places.len();
        } else if tree.len() > 0 || tree.branches.len() > 1 {
            rows.push(Stretch::One(Row::All));
            rows.list(tree, &self.open, 0);
        }
        self.rows = rows;
    }

    pub(crate) const fn row_count(&self) -> usize {
        self.rows.count
    }

    /// What is in a row, and in how many folders that is.
    pub(crate) fn row(&self, index: usize) -> (Row, usize) {
        if let Some(found) = &self.found {
            let place = index
                .checked_sub(1)
                .and_then(|index| found.places.get(index));
            return (place.map_or(Row::All, |place| Row::File(*place)), 0);
        }
        let stretches = &self.rows.stretches;
        let after = stretches.partition_point(|(first, _)| *first <= index);
        let Some((first, stretch)) = after.checked_sub(1).map(|place| &stretches[place]) else {
            return (Row::All, 0);
        };
        match stretch {
            Stretch::One(row) => {
                let depth = match (row, &self.tree) {
                    (Row::Folder(folder), Some(tree)) => tree.branches[*folder as usize].depth - 1,
                    _ => 0,
                };
                (*row, depth)
            }
            Stretch::Files(files, depth) => {
                (Row::File(files.start + (index - first) as u32), *depth)
            }
        }
    }

    /// Whether the user has searched for something, and that was found.
    pub(crate) const fn is_searching(&self) -> bool {
        self.found.is_some()
    }

    pub(crate) fn is_open(&self, folder: u32) -> bool {
        self.open.contains(&folder)
    }

    /// The name of the folder itself.
    pub(crate) fn name_of_folder(&self) -> String {
        clean_name(&self.name)
    }

    /// The name of a file or folder, the way it can be shown.
    pub(crate) fn name_of(&self, row: Row) -> String {
        let Some(tree) = &self.tree else {
            return String::new();
        };
        clean_name(match row {
            Row::All => &self.name,
            Row::Folder(folder) => &tree.listing.folders[folder as usize - 1].name,
            Row::File(place) => &tree.file(place).name,
        })
    }

    /// The folders that a file is in.
    pub(crate) fn path_of(&self, place: u32) -> Vec<String> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let path = tree.path(tree.file(place).folder).into_iter();
        path.map(clean_name).collect()
    }

    /// The places of what is in a row. Everything that was found may lie anywhere.
    fn places(&self, row: Row) -> Range<u64> {
        let Some(tree) = &self.tree else {
            return 0..0;
        };
        let places = match row {
            Row::All => 0..tree.len() as u32,
            Row::Folder(folder) => tree.branches[folder as usize].all.clone(),
            Row::File(place) => place..place + 1,
        };
        places.start.into()..places.end.into()
    }

    /// How many files are in a row, and how many bytes they have.
    pub(crate) fn amount(&self, row: Row) -> (usize, u64) {
        let Some(tree) = &self.tree else {
            return (0, 0);
        };
        if let (Row::All, Some(found)) = (row, &self.found) {
            return (found.places.len(), tree.size(&found.set));
        }
        let Range { start, end } = self.places(row);
        let (start, end) = (start as usize, end as usize);
        (end - start, tree.sizes[end] - tree.sizes[start])
    }

    pub(crate) fn mark(&self, row: Row) -> Mark {
        let (files, here, picked) = if let (Row::All, Some(found)) = (row, &self.found) {
            let count = |set: &PartSet| {
                let mut both = found.set.clone();
                both.remove_all(set);
                found.set.count() - both.count()
            };
            (found.set.count(), count(&self.here), count(&self.picked))
        } else {
            let places = self.places(row);
            let count = |set: &PartSet| set.count_in(places.clone());
            (
                places.end - places.start,
                count(&self.here),
                count(&self.picked),
            )
        };
        match picked {
            _ if here == files => Mark::Here,
            0 => Mark::Free,
            _ if picked == files - here => Mark::Picked,
            _ => Mark::Partly,
        }
    }

    /// How much is here of something that is not complete, from 0 to 1. Nothing if that is
    /// nothing, and not going to be more.
    pub(crate) fn share(&self, row: Row) -> Option<f32> {
        let Row::File(place) = row else {
            let places = self.places(row);
            let here = self.here.count_in(places.clone());
            // What was found has nothing to do with each other.
            let is_one = !(row == Row::All && self.is_searching());
            let share = here as f32 / (places.end - places.start).max(1) as f32;
            return (here > 0 && is_one).then_some(share);
        };
        let (tree, news) = (self.tree.as_ref()?, self.news.as_ref()?);
        if !self.coming.contains(place.into()) {
            return None;
        }
        let file = tree.files[place as usize] as usize;
        let parts = tree.firsts[file]..tree.firsts[file + 1];
        let count = parts.end - parts.start;
        Some(news.have.count_in(parts) as f32 / count.max(1) as f32)
    }

    /// Picks something, or takes that back if all of it is picked already.
    fn toggle(&mut self, row: Row) {
        let is_picked = self.mark(row) == Mark::Picked;
        if let (Row::All, Some(found)) = (row, &self.found) {
            if is_picked {
                self.picked.remove_all(&found.set);
            } else {
                self.picked.insert_all(&found.set);
            }
        } else {
            let places = self.places(row);
            let count = places.end - places.start;
            if is_picked {
                self.picked.remove_row(places.start, count);
            } else {
                self.picked.insert_row(places.start, count);
            }
        }
        self.picked.remove_all(&self.here);
    }

    /// How many files are here.
    pub(crate) const fn count_here(&self) -> u64 {
        self.here.count()
    }

    /// How many files are picked that are not here, and how many bytes they have.
    pub(crate) fn sum(&self) -> (usize, u64) {
        let size = self.tree.as_ref().map_or(0, |tree| tree.size(&self.picked));
        (self.picked.count() as usize, size)
    }

    /// Whether there is anything to fetch that is not on its way already.
    pub(crate) fn is_new(&self) -> bool {
        self.picked.count() > 0 && self.picked != self.coming
    }

    /// Everything that should be here, for the engine.
    fn pick(&self) -> Option<Pick> {
        let tree = self.tree.as_ref()?;
        let mut all = self.picked.clone();
        all.insert_all(&self.here);
        let mut files = PartSet::none(tree.len() as u64);
        for place in all.rows().flat_map(|(first, count)| first..first + count) {
            files.insert(tree.files[place as usize].into());
        }
        let size = tree.size(&all);
        Some(Pick { files, size })
    }

    /// Where a file is, if it is here.
    fn file_here(&self, place: u32) -> Option<PathBuf> {
        let is_here = self.here.contains(place.into());
        let file = self.tree.as_ref()?.files[place as usize] as usize;
        let places = self.news.as_ref()?.places.as_ref();
        places.filter(|_| is_here)?.file(file)
    }

    /// The BLAKE3 hash of a file.
    pub(crate) fn hash(&self, place: u32) -> Option<String> {
        let tree = self.tree.as_ref()?;
        Some(hash_of(&tree.file(place).parts).digits())
    }

    /// Looks for files with this name in the background.
    fn search(&mut self) -> Task<Message> {
        let query = self.query.text();
        if query.trim().is_empty() {
            if self.found.take().is_some() {
                self.lay_out();
                self.list += 1;
            }
            return Task::none();
        }
        let Some(tree) = self.tree.clone() else {
            return Task::none();
        };
        let work = tokio::task::spawn_blocking(move || {
            let places = tree.find(&query);
            (query, places)
        });
        Task::perform(work, |found| {
            let (query, places) = found.unwrap_or_default();
            Message::Inside(Action::Found(query, places))
        })
    }

    /// Takes in what was found, unless something else is searched for by now.
    fn hear_found(&mut self, query: String, places: Vec<u32>) {
        if query != self.query.text() || query.trim().is_empty() {
            return;
        }
        let mut set = PartSet::none(self.tree.as_ref().map_or(0, |tree| tree.len()) as u64);
        for place in &places {
            set.insert((*place).into());
        }
        self.list += u64::from(
            self.found
                .as_ref()
                .is_none_or(|before| before.query != query),
        );
        self.found = Some(Finding { query, places, set });
        self.lay_out();
    }
}

impl App {
    pub(super) fn handle_inside(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        match action {
            Action::Look(of) => return self.look_into(of),
            Action::Close => self.leave_inside(),
            Action::Wait(of) => {
                if let Some(inside) = self.inside.as_mut().filter(|inside| inside.of == of) {
                    inside.is_slow = true;
                }
            }
            Action::Grown(of, tree) => {
                if let Some(inside) = self.inside.as_mut().filter(|inside| inside.of == of) {
                    inside.plant(tree);
                }
            }
            Action::Unfold(folder) => {
                if let Some(inside) = &mut self.inside {
                    if !inside.open.remove(&folder) {
                        inside.open.insert(folder);
                    }
                    inside.lay_out();
                }
                return Task::none();
            }
            Action::Toggle(row) => {
                if let Some(inside) = &mut self.inside {
                    inside.toggle(row);
                }
                return Task::none();
            }
            Action::Found(query, places) => {
                if let Some(inside) = &mut self.inside {
                    inside.hear_found(query, places);
                }
                return Task::none();
            }
            Action::Fetch => return self.fetch_picked(),
            Action::FetchTo(of, pick, path) => self.fetch(of, Some(path), Some(pick)),
            Action::Open(place) => {
                let inside = self.inside.as_ref();
                let found = inside.and_then(|inside| Some((inside.of, inside.file_here(place)?)));
                let Some((of, path)) = found else {
                    return Task::none();
                };
                let is_own = self
                    .attachment(of)
                    .is_none_or(|(_, author)| author == self.me);
                if is_program(&path) && !is_own {
                    let question = Question::OpenProgramInside(place);
                    return self.handle_dialog(dialog::Action::Ask(question));
                }
                return open_outside(path);
            }
            Action::OpenProgram(place) => {
                let inside = self.inside.as_ref();
                if let Some(path) = inside.and_then(|inside| inside.file_here(place)) {
                    return open_outside(path);
                }
            }
            Action::Reveal(place) => {
                let inside = self.inside.as_ref();
                if let Some(path) = inside.and_then(|inside| inside.file_here(place)) {
                    return outside(move || show(&path));
                }
            }
            Action::SaveAs(place) => {
                let Some(inside) = &self.inside else {
                    return Task::none();
                };
                let Some(tree) = &inside.tree else {
                    return Task::none();
                };
                let (of, file) = (inside.of, tree.files[place as usize] as usize);
                let name = inside.name_of(Row::File(place));
                return save_as(name, &self.downloads(), move |path| {
                    Message::Inside(Action::Save(of, file, path))
                });
            }
            Action::Save(of, file, to) => self.send(Command::SaveOne { of, file, to }),
        }
        self.refocus()
    }

    /// Asks what is in a folder. It is shown as soon as somebody has said so.
    fn look_into(&mut self, of: AttachmentId) -> Task<Message> {
        let Some((file, _)) = self.attachment(of) else {
            return Task::none();
        };
        if !matches!(file.media, Media::Folder { .. }) {
            return Task::none();
        }
        self.inside = Some(Inside::new(of, file.name.clone()));
        self.send(Command::LookInside(Some(of)));
        Task::perform(tokio::time::sleep(MOMENT), move |()| {
            Message::Inside(Action::Wait(of))
        })
    }

    pub(super) fn leave_inside(&mut self) {
        if self.inside.take().is_some() {
            self.send(Command::LookInside(None));
        }
    }

    /// Something is new about the folder that the user looks into.
    pub(super) fn hear_inside(&mut self, news: Box<lanlah_engine::Inside>) -> Task<Message> {
        let inside = self.inside.as_mut();
        let Some(inside) = inside.filter(|inside| inside.of == news.of) else {
            return Task::none();
        };
        let knew = inside
            .news
            .as_ref()
            .is_some_and(|news| news.listing.is_some());
        let listing = news.listing.clone().filter(|_| !knew);
        inside.news = Some(news);
        inside.take_stock();
        let Some(listing) = listing else {
            return Task::none();
        };
        let of = inside.of;
        let work = tokio::task::spawn_blocking(move || Arc::new(Tree::grow(listing)));
        Task::perform(work, move |tree| match tree {
            Ok(tree) => Message::Inside(Action::Grown(of, tree)),
            Err(_stopped) => Message::Inside(Action::Close),
        })
    }

    /// Whether whatever is typed is searched for in the folder.
    pub(super) fn searches_inside(&self) -> bool {
        self.inside.as_ref().is_some_and(Inside::has_many)
    }

    /// The user searches for something in the folder.
    pub(super) fn search_inside(&mut self) -> Task<Message> {
        self.inside.as_mut().map_or_else(Task::none, Inside::search)
    }

    fn fetch_picked(&mut self) -> Task<Message> {
        let inside = self.inside.as_ref().filter(|inside| inside.is_new());
        let Some((of, pick)) = inside.and_then(|inside| Some((inside.of, inside.pick()?))) else {
            return Task::none();
        };
        self.leave_inside();
        // Whatever comes later goes to the rest of it.
        let is_nowhere = self
            .files
            .info(of)
            .is_none_or(|info| info.state == FileState::Away);
        if self.settings.files.choose
            && is_nowhere
            && let Some((file, _)) = self.attachment(of)
        {
            return choose_place(file, &self.downloads(), move |path| {
                Message::Inside(Action::FetchTo(of, pick.clone(), path))
            });
        }
        self.fetch(of, None, Some(pick));
        self.refocus()
    }
}

#[cfg(test)]
mod tests {
    use lanlah_engine::wire::file::{Cut, Folder};
    use lanlah_engine::wire::id::{OpId, PartHash};

    use super::*;

    /// A folder with files of these sizes, in the order in which somebody has listed them.
    fn listing(files: &[(&str, u64)]) -> Arc<Listing> {
        let mut listing = Listing::default();
        let mut known: Vec<String> = vec![String::new()];
        for (path, size) in files {
            let mut folder = 0;
            let mut names: Vec<&str> = path.split('/').collect();
            let name = names.pop().unwrap();
            for (depth, inner) in names.iter().enumerate() {
                let path = names[..=depth].join("/");
                let place = known.iter().position(|known| *known == path);
                folder = place.unwrap_or_else(|| {
                    listing.folders.push(Folder {
                        parent: folder as u32,
                        name: (*inner).to_owned(),
                    });
                    known.push(path);
                    known.len() - 1
                });
            }
            let parts = Cut::of(1).count(*size) as usize;
            listing.files.push(File {
                folder: folder as u32,
                name: name.to_owned(),
                size: *size,
                is_program: false,
                parts: vec![PartHash::from_bytes([1; 32]); parts],
            });
        }
        Arc::new(listing)
    }

    fn of() -> AttachmentId {
        AttachmentId {
            message: OpId::from_bytes([1; 16]),
            position: 0,
        }
    }

    /// What the engine says if these files are here and those are wanted, by their positions.
    fn news(listing: &Arc<Listing>, here: &[u64], wanted: &[u64]) -> Box<lanlah_engine::Inside> {
        let counts = listing.files.iter().map(|file| file.parts.len() as u64);
        let mut have = PartSet::none(counts.clone().sum());
        let mut first = 0;
        for (file, count) in (0..).zip(counts) {
            if here.contains(&file) {
                have.insert_row(first, count);
            }
            first += count;
        }
        let mut files = PartSet::none(listing.files.len() as u64);
        for file in here.iter().chain(wanted) {
            files.insert(*file);
        }
        Box::new(lanlah_engine::Inside {
            of: of(),
            listing: Some(Arc::clone(listing)),
            is_coming: false,
            places: None,
            have,
            wanted: files,
        })
    }

    fn look(listing: &Arc<Listing>, here: &[u64], wanted: &[u64]) -> Inside {
        let mut inside = Inside::new(of(), "game".to_owned());
        inside.news = Some(news(listing, here, wanted));
        inside.plant(Arc::new(Tree::grow(Arc::clone(listing))));
        inside
    }

    /// All rows, with as many spaces in front of them as they are deep.
    fn rows(inside: &Inside) -> Vec<String> {
        let rows = (0..inside.row_count()).map(|index| inside.row(index));
        rows.map(|(row, depth)| format!("{}{}", " ".repeat(depth), inside.name_of(row)))
            .collect()
    }

    const FILES: [(&str, u64); 9] = [
        ("read me.txt", 40),
        ("maps/10.bin", 600_000),
        ("maps/9.bin", 500_000),
        ("maps/old/City.bin", 1000),
        ("maps/old/city 2.bin", 2000),
        ("Sounds/intro.ogg", 7000),
        ("Sounds/نشيد.ogg", 8000),
        ("Sounds/empty", 0),
        ("a.txt", 5),
    ];

    #[test]
    fn names_are_ordered_like_somebody_reads_them() {
        let mut names = [
            "b", "a10", "A9", "a 1", "é", "a010", "a9b", "", "10", "9", "ملف", "a10b", "Z",
        ];
        names.sort_by(|a, b| by_name(a, b));
        assert_eq!(
            names,
            [
                "", "9", "10", "a 1", "A9", "a9b", "a010", "a10", "a10b", "b", "Z", "é", "ملف"
            ]
        );
        assert_eq!(by_name("x1", "x1"), Ordering::Equal);
        assert_eq!(by_name("City.bin", "city 2.bin"), Ordering::Less);
        assert_eq!(by_name("v1.10", "v1.9"), Ordering::Greater);
        let long = "9".repeat(60);
        assert_eq!(by_name(&long, &format!("1{long}")), Ordering::Less);
    }

    #[test]
    fn everything_has_its_place() {
        let listing = listing(&FILES);
        let mut inside = look(&listing, &[], &[]);
        let all = [
            "game",
            "maps",
            " old",
            "  City.bin",
            "  city 2.bin",
            " 9.bin",
            " 10.bin",
            "Sounds",
            " empty",
            " intro.ogg",
            " نشيد.ogg",
            "a.txt",
            "read me.txt",
        ];
        assert_eq!(rows(&inside), all, "a small folder is open from the start");
        inside.open.clear();
        inside.lay_out();
        assert_eq!(
            rows(&inside),
            ["game", "maps", "Sounds", "a.txt", "read me.txt"]
        );
        let (maps, _) = inside.row(1);
        assert_eq!(inside.amount(maps), (4, 1_103_000));
        assert_eq!(inside.amount(Row::All), (9, 1_118_045));
        inside.open.insert(1);
        inside.lay_out();
        assert_eq!(rows(&inside)[..3], ["game", "maps", " old"]);
        assert_eq!(inside.path_of(0), ["maps", "old"]);
    }

    #[test]
    fn folders_with_only_one_in_them_are_open() {
        let files: Vec<_> = (0..30).map(|n| format!("only/inner/{n}")).collect();
        let files: Vec<_> = files.iter().map(|name| (name.as_str(), 1)).collect();
        let inside = look(&listing(&files), &[], &[]);
        assert_eq!(inside.row_count(), 33);
        assert_eq!(rows(&inside)[..4], ["game", "only", " inner", "  0"]);
        let nothing = look(&listing(&[]), &[], &[]);
        assert_eq!(nothing.row_count(), 0);
    }

    #[test]
    fn whole_folders_can_be_picked() {
        let listing = listing(&FILES);
        // One of the maps is here, and another one is on its way.
        let mut inside = look(&listing, &[2], &[3]);
        let row = |inside: &Inside, name: &str| {
            let rows = (0..inside.row_count()).map(|index| inside.row(index).0);
            let mut rows = rows.filter(|row| *row != Row::All);
            rows.find(|row| inside.name_of(*row) == name).unwrap()
        };
        let (maps, old) = (row(&inside, "maps"), row(&inside, "old"));
        let city = row(&inside, "City.bin");
        let nine = row(&inside, "9.bin");
        assert_eq!((inside.mark(nine), inside.share(nine)), (Mark::Here, None));
        assert_eq!((inside.share(maps), inside.share(old)), (Some(0.25), None));
        assert_eq!(inside.mark(city), Mark::Picked);
        assert_eq!(
            (inside.mark(maps), inside.mark(Row::All)),
            (Mark::Partly, Mark::Partly)
        );
        assert_eq!(inside.sum(), (1, 1000));
        assert!(!inside.is_new());

        inside.toggle(maps);
        assert_eq!(
            (inside.mark(maps), inside.mark(old)),
            (Mark::Picked, Mark::Picked)
        );
        assert_eq!(inside.sum(), (3, 603_000));
        assert!(inside.is_new());
        // What is here belongs to what the engine is told.
        let pick = inside.pick().unwrap();
        assert_eq!(pick.files.rows().collect::<Vec<_>>(), [(1, 4)]);
        assert_eq!(pick.size, 1_103_000);
        inside.toggle(old);
        assert_eq!(inside.sum(), (1, 600_000));
        inside.toggle(old);
        inside.toggle(maps);
        assert_eq!(inside.sum(), (0, 0));
        assert!(!inside.is_new());
        inside.toggle(Row::All);
        assert!(inside.pick().unwrap().files.is_complete());
    }

    #[test]
    fn what_arrives_is_not_picked_any_more() {
        let listing = listing(&FILES);
        let mut inside = look(&listing, &[], &[0, 1]);
        assert_eq!(inside.sum(), (2, 600_040));
        inside.news = Some(news(&listing, &[0], &[1]));
        inside.take_stock();
        // The user has not changed anything, so it is as the engine says.
        assert_eq!(inside.sum(), (1, 600_000));
        assert_eq!(inside.count_here(), 1);
        let sounds = Row::Folder(3);
        inside.toggle(sounds);
        inside.news = Some(news(&listing, &[0, 5], &[1]));
        inside.take_stock();
        assert_eq!(inside.sum(), (3, 608_000), "this choice counts more");
        assert_eq!(inside.mark(sounds), Mark::Picked);
        inside.news = Some(news(&listing, &[0, 5, 6, 7, 1], &[]));
        inside.take_stock();
        assert_eq!((inside.sum(), inside.mark(sounds)), ((0, 0), Mark::Here));
    }

    #[test]
    fn files_can_be_found() {
        let listing = listing(&FILES);
        let mut inside = look(&listing, &[], &[]);
        let tree = Arc::clone(inside.tree.as_ref().unwrap());
        let find = |inside: &mut Inside, query: &str| {
            inside.query.set(query);
            inside.hear_found(query.to_owned(), tree.find(query));
            rows(inside)
        };
        assert_eq!(find(&mut inside, " CITY")[1..], ["City.bin", "city 2.bin"]);
        inside.toggle(Row::All);
        assert_eq!(inside.sum(), (2, 3000));
        assert_eq!(inside.mark(Row::All), Mark::Picked);
        // Everything in a folder with this name counts as well.
        assert_eq!(find(&mut inside, "old").len(), 3);
        assert_eq!(find(&mut inside, "نشيد").len(), 2);
        assert_eq!(inside.mark(Row::All), Mark::Free);
        assert_eq!(find(&mut inside, "nowhere"), Vec::<String>::new());
        // Somebody has written on in the meantime.
        inside.query.set("nowhere else");
        inside.hear_found("nowhere".to_owned(), vec![1]);
        assert_eq!(inside.row_count(), 0);
        inside.query.set("");
        drop(inside.search());
        assert_eq!(inside.row_count(), 13);
        assert_eq!(inside.sum(), (2, 3000));
    }

    /// `cargo test --profile fast -p lanlah-app speed_of_a_large_folder -- --ignored
    /// --show-output`, with the number of files in `FILES`.
    #[test]
    #[ignore = "says how fast this computer is"]
    fn speed_of_a_large_folder() {
        let count = std::env::var("FILES").ok();
        let count = count.map_or(1_000_000, |count| count.parse::<usize>().unwrap());
        let mut large = Listing::default();
        for folder in 0..count / 100 {
            large.folders.push(Folder {
                parent: (folder as u32).saturating_sub(1) / 8,
                name: format!("folder {}", folder * 7919 % 10_007),
            });
        }
        for file in 0..count {
            large.files.push(File {
                folder: (file * 31 % (count / 100)) as u32,
                name: format!("file {}.dat", file * 7919 % 1_000_003),
                size: 1000,
                is_program: false,
                parts: vec![PartHash::from_bytes([1; 32])],
            });
        }
        let large = Arc::new(large);
        let time = |what: &str, start: std::time::Instant| {
            println!("{what}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        };
        let start = std::time::Instant::now();
        let tree = Arc::new(Tree::grow(Arc::clone(&large)));
        time("putting everything in order", start);
        let start = std::time::Instant::now();
        println!("{} files", tree.find("99").len());
        time("searching", start);
        let half: Vec<u64> = (0..count as u64).step_by(2).collect();
        let mut inside = Inside::new(of(), String::new());
        let mut all = PartSet::none(count as u64);
        for file in &half {
            all.insert(*file);
        }
        inside.news = Some(Box::new(lanlah_engine::Inside {
            have: all.clone(),
            wanted: all,
            ..*news(&listing(&[]), &[], &[])
        }));
        let start = std::time::Instant::now();
        inside.plant(tree);
        time("finding out what is here", start);
        let start = std::time::Instant::now();
        inside.toggle(Row::All);
        time("picking everything", start);
        let start = std::time::Instant::now();
        println!("{:?}, {:?}", inside.sum(), inside.mark(Row::Folder(1)));
        time("adding everything up", start);
        let start = std::time::Instant::now();
        println!("{} files", inside.pick().unwrap().files.count());
        time("telling the engine", start);
    }
}
