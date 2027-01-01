//! Files: how they are cut into parts, listed and asked for.
//!
//! A file is known by the BLAKE3 hash of its content. BLAKE3 is a tree, so this hash
//! also follows from the hashes of the parts of a file. Whoever knows those can check
//! every part on its own, no matter who has sent it and in which order they arrive.
//!
//! A folder is known by the hash of its [`Listing`], which names everything in it
//! together with the hashes of all parts.

use std::ops::Range;

use blake3::Hasher;
use blake3::hazmat::{ChainingValue, HasherExt, Mode};
use blake3::hazmat::{merge_subtrees_non_root, merge_subtrees_root};
use serde::{Deserialize, Serialize};

use crate::id::{BlobHash, OpId, PartHash};

/// Files that a folder can have at most, with everything in it.
pub const MAX_FILES: usize = 1_000_000;
/// Folders that can be inside of each other.
pub const MAX_DEPTH: usize = 100;
/// Bytes of a listing.
pub const MAX_LISTING: usize = 256 * 1024 * 1024;
/// The smallest part.
const SMALLEST: u64 = 256 * 1024;
/// The largest part.
const LARGEST: u64 = 16 * 1024 * 1024;
/// Something larger is cut into larger parts instead of more of them, unless they
/// would become larger than the largest.
const PARTS: u64 = 1 << 18;

/// How something is cut into parts. All of them have the same size, except for the
/// last one of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut(u64);

impl Cut {
    /// How something of this size is cut. For a folder, that is the size of
    /// everything in it.
    #[must_use]
    pub fn of(total: u64) -> Self {
        let part = total.div_ceil(PARTS).min(LARGEST).next_power_of_two();
        Self(part.max(SMALLEST))
    }

    /// Bytes of a part.
    #[must_use]
    pub const fn part(self) -> u64 {
        self.0
    }

    /// Number of parts that a file of this size has. An empty one has none.
    #[must_use]
    pub const fn count(self, size: u64) -> u64 {
        size.div_ceil(self.0)
    }

    /// Where a part is in a file of this size.
    #[must_use]
    pub fn range(self, size: u64, part: u64) -> Range<u64> {
        let at = |part: u64| part.saturating_mul(self.0).min(size);
        at(part)..at(part.saturating_add(1))
    }

    /// The hash of a part that begins at `offset` of a file of this size.
    ///
    /// # Panics
    ///
    /// Panics when no part begins there or when this is not all of it.
    #[must_use]
    pub fn hash(self, size: u64, offset: u64, part: &[u8]) -> PartHash {
        assert_eq!(offset % self.0, 0, "parts begin at multiples of their size");
        assert_eq!(
            part.len() as u64,
            self.0.min(size - offset),
            "only complete parts have a hash"
        );
        if size <= self.0 {
            // The only one, which has the hash of the whole.
            return PartHash::from_bytes(*blake3::hash(part).as_bytes());
        }
        let mut hasher = Hasher::new();
        hasher.set_input_offset(offset);
        hasher.update(part);
        PartHash::from_bytes(hasher.finalize_non_root())
    }
}

/// The hash of a file that consists of these parts.
#[must_use]
pub fn hash_of(parts: &[PartHash]) -> BlobHash {
    match parts {
        [] => BlobHash::of(&[]),
        [only] => BlobHash::from_bytes(*only.as_bytes()),
        parts => {
            let (left, right) = parts.split_at(left(parts.len()));
            let hash = merge_subtrees_root(&merge(left), &merge(right), Mode::Hash);
            BlobHash::from_bytes(*hash.as_bytes())
        }
    }
}

/// The left side of a tree is always complete.
const fn left(parts: usize) -> usize {
    parts.next_power_of_two() / 2
}

fn merge(parts: &[PartHash]) -> ChainingValue {
    match parts {
        [only] => *only.as_bytes(),
        parts => {
            let (left, right) = parts.split_at(left(parts.len()));
            merge_subtrees_non_root(&merge(left), &merge(right), Mode::Hash)
        }
    }
}

/// A folder inside of another one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    /// The folder it is in: 0 for the outermost one, otherwise the position in the
    /// listing plus one. Folders come after the one they are in.
    pub parent: u32,
    /// Its name.
    pub name: String,
}

/// A file with everything that is needed to check it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// The folder it is in, numbered like [`Folder::parent`].
    pub folder: u32,
    /// Its name.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether it can be started like a program, where files know that.
    pub is_program: bool,
    /// The hashes of its parts.
    pub parts: Vec<PartHash>,
}

/// Everything that belongs to a folder, or a single file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The folders inside.
    pub folders: Vec<Folder>,
    /// The files, in the order in which their parts are counted.
    pub files: Vec<File>,
}

impl Listing {
    /// A single file.
    ///
    /// Returns `None` unless the parts are those of a file with this size.
    #[must_use]
    pub fn file(name: &str, size: u64, parts: Vec<PartHash>) -> Option<Self> {
        let file = File {
            folder: 0,
            name: name.to_owned(),
            size,
            is_program: false,
            parts,
        };
        let is_complete = file.parts.len() as u64 == Cut::of(size).count(size);
        is_complete.then(|| Self {
            folders: Vec::new(),
            files: vec![file],
        })
    }

    /// The size of all files together.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// How all files are cut into parts.
    #[must_use]
    pub fn cut(&self) -> Cut {
        Cut::of(self.size())
    }

    /// Writes the listing of a folder.
    ///
    /// # Panics
    ///
    /// Never in practice: listings are plain data.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let counts = (self.folders.len() as u32, self.files.len() as u32);
        let mut data = postcard::to_stdvec(&counts).expect("listings are plain data");
        for folder in &self.folders {
            data = postcard::to_extend(folder, data).expect("listings are plain data");
        }
        for file in &self.files {
            data = postcard::to_extend(file, data).expect("listings are plain data");
        }
        data
    }

    /// Reads the listing of a folder. Returns `None` when it makes no sense.
    ///
    /// Names are only checked as far as nothing can end up outside of the folder. Not
    /// every one of them works on every system.
    #[must_use]
    pub fn decode(mut data: &[u8]) -> Option<Self> {
        fn take<'a, T: Deserialize<'a>>(data: &mut &'a [u8]) -> Option<T> {
            let (value, rest) = postcard::take_from_bytes(data).ok()?;
            *data = rest;
            Some(value)
        }

        let (folders, files): (u32, u32) = take(&mut data)?;
        if folders.max(files) as usize > MAX_FILES {
            return None;
        }
        let mut listing = Self::default();
        // How many folders each of them is inside of.
        let mut depths = vec![0];
        for _ in 0..folders {
            let folder: Folder = take(&mut data)?;
            let depth = depths.get(folder.parent as usize)? + 1;
            if depth > MAX_DEPTH || !is_harmless(&folder.name) {
                return None;
            }
            depths.push(depth);
            listing.folders.push(folder);
        }
        let mut total = 0_u64;
        for _ in 0..files {
            let file: File = take(&mut data)?;
            if file.folder > folders || !is_harmless(&file.name) {
                return None;
            }
            total = total.checked_add(file.size)?;
            listing.files.push(file);
        }
        let cut = Cut::of(total);
        let is_complete = |file: &File| file.parts.len() as u64 == cut.count(file.size);
        (data.is_empty() && listing.files.iter().all(is_complete)).then_some(listing)
    }
}

/// Whether something with this name ends up in the folder it is put into.
fn is_harmless(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', '\0'])
}

/// Names something that was sent with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AttachmentId {
    /// The message.
    pub message: OpId,
    /// The position among everything that was sent with it. The [trailer](Trailer) of a film stands
    /// [further behind](Self::trailer).
    pub position: u8,
}

/// So much further behind than a film stands its trailer.
pub(crate) const BEHIND: u8 = 128;

impl AttachmentId {
    /// The trailer that belongs to a film.
    #[must_use]
    pub const fn trailer(self) -> Self {
        Self {
            message: self.message,
            position: self.position | BEHIND,
        }
    }

    /// The film that this belongs to, if it is a trailer.
    #[must_use]
    pub const fn film(self) -> Option<Self> {
        if self.position & BEHIND == 0 {
            return None;
        }
        Some(Self {
            message: self.message,
            position: self.position & !BEHIND,
        })
    }
}

/// A small file that shows what is in a film before any of it has arrived. It is handed around like
/// every other file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trailer {
    /// A picture that says what the film is about, encoded as AV1, without anything around it.
    #[serde(with = "serde_bytes")]
    pub poster: Vec<u8>,
    /// What the film looks like at many times, encoded in the same way: small pictures of the same
    /// size, one next to the other, row by row.
    #[serde(with = "serde_bytes")]
    pub strip: Vec<u8>,
    /// How many of them a row has.
    pub columns: u16,
    /// When each of them is seen, in milliseconds.
    pub times: Vec<u32>,
}

/// What the file begins with. Whatever comes after it in a later version is skipped.
const TRAILER: &[u8; 16] = b"LANlah trailer 1";

impl Trailer {
    /// Most small pictures.
    pub const MOST: usize = 400;

    /// The content of the file.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let content = postcard::to_stdvec(self).unwrap_or_default();
        [&TRAILER[..], &content].concat()
    }

    /// Reads the content of a file. Returns nothing if it cannot be a trailer.
    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let data = data.strip_prefix(TRAILER)?;
        let (trailer, _unknown) = postcard::take_from_bytes::<Self>(data).ok()?;
        let count = trailer.times.len();
        let is_possible = count <= Self::MOST
            && (1..=count.max(1)).contains(&usize::from(trailer.columns))
            && trailer.times.is_sorted();
        is_possible.then_some(trailer)
    }
}

/// What somebody has of an attachment. The parts of a folder are counted through all of
/// its files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Held {
    /// Nothing at all.
    #[default]
    Nothing,
    /// All of it.
    Everything,
    /// Rows of parts, given as the first one and how many there are.
    Rows(Vec<(u64, u64)>),
}

/// What somebody asks for in a stream of its own. The answer comes back in the same
/// stream: a byte that says whether there is one, then everything that was asked for.
///
/// New variants are only ever added at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Request {
    /// The listing of a folder, or the hashes of the parts of a file.
    Listing(AttachmentId),
    /// Parts that follow each other.
    Parts {
        /// Of what.
        of: AttachmentId,
        /// The first one.
        first: u64,
        /// How many.
        count: u32,
        /// Whether to hold back, because somebody shows something to whoever asks.
        gently: bool,
    },
}

impl Request {
    /// What it is about.
    #[must_use]
    pub const fn attachment(&self) -> AttachmentId {
        match self {
            Self::Listing(of) | Self::Parts { of, .. } => *of,
        }
    }
}

/// The first byte of an answer to a [`Request`] when the rest follows.
pub const COMING: u8 = 1;
/// The only byte of an answer when there is nothing.
pub const MISSING: u8 = 0;

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn trailers_stand_behind_their_films() {
        let film = AttachmentId {
            message: OpId::from_bytes([3; 16]),
            position: 2,
        };
        assert_eq!(film.trailer().position, 130);
        assert_eq!(film.trailer().film(), Some(film));
        assert_eq!(film.film(), None);

        let trailer = Trailer {
            poster: vec![1; 900],
            strip: vec![2; 5000],
            columns: 10,
            times: (0..32).map(|number| number * 1000).collect(),
        };
        let mut file = trailer.encode();
        assert_eq!(Trailer::decode(&file), Some(trailer.clone()));
        // A later version may say more.
        file.extend(b"more");
        assert_eq!(Trailer::decode(&file), Some(trailer.clone()));
        assert_eq!(Trailer::decode(&file[..700]), None);
        assert_eq!(Trailer::decode(b"something else"), None);
        let odd = |columns, times| {
            let odd = Trailer {
                columns,
                times,
                ..trailer.clone()
            };
            Trailer::decode(&odd.encode()).is_some()
        };
        assert!(odd(1, Vec::new()) && odd(2, vec![0, 9]));
        assert!(!odd(0, vec![0, 9]) && !odd(3, vec![0, 9]) && !odd(1, vec![9, 0]));
        assert!(!odd(9, vec![5; Trailer::MOST + 1]));
    }

    /// Something that does not repeat itself.
    fn content(size: usize) -> Vec<u8> {
        let mut content = vec![0; size];
        Hasher::new().finalize_xof().fill(&mut content);
        content
    }

    fn parts_of(cut: Cut, content: &[u8]) -> Vec<PartHash> {
        let size = content.len() as u64;
        let parts = content.chunks(cut.part() as usize).enumerate();
        parts
            .map(|(index, part)| cut.hash(size, index as u64 * cut.part(), part))
            .collect()
    }

    #[test]
    fn the_hash_follows_from_those_of_the_parts() {
        let part = SMALLEST as usize;
        let content = content(9 * part);
        for size in [
            0,
            1,
            part - 1,
            part,
            part + 1,
            2 * part,
            2 * part + 1,
            3 * part,
            5 * part - 1,
            8 * part + 1024,
            9 * part,
        ] {
            let content = &content[..size];
            let cut = Cut::of(size as u64);
            let parts = parts_of(cut, content);
            assert_eq!(parts.len() as u64, cut.count(size as u64));
            assert_eq!(hash_of(&parts), BlobHash::of(content), "{size} bytes");
        }
    }

    #[test]
    fn a_changed_part_is_noticed() {
        let mut content = content(3 * SMALLEST as usize + 5);
        let size = content.len() as u64;
        let cut = Cut::of(size);
        let before = parts_of(cut, &content);
        content[SMALLEST as usize + 7] ^= 1;
        let after = parts_of(cut, &content);
        let is_same = before.iter().zip(&after).map(|(a, b)| a == b);
        assert!(is_same.eq([true, false, true, true]));
        assert_ne!(hash_of(&before), hash_of(&after));
    }

    #[test]
    fn large_things_have_large_parts() {
        const GIB: u64 = 1 << 30;
        assert_eq!(Cut::of(0).part(), SMALLEST);
        assert_eq!(Cut::of(64 * GIB).part(), SMALLEST);
        assert_eq!(Cut::of(64 * GIB + 1).part(), 2 * SMALLEST);
        assert_eq!(Cut::of(4096 * GIB).part(), LARGEST);
        assert_eq!(Cut::of(u64::MAX).part(), LARGEST);
        let cut = Cut::of(700_000);
        assert_eq!(cut.count(700_000), 3);
        assert_eq!(cut.range(700_000, 0), 0..262_144);
        assert_eq!(cut.range(700_000, 2), 524_288..700_000);
        assert_eq!(cut.range(700_000, 3), 700_000..700_000);
        assert!(cut.range(700_000, u64::MAX).is_empty());
    }

    fn listing() -> Listing {
        let content = content(300_000);
        let cut = Cut::of(300_000);
        let folder = |parent, name: &str| Folder {
            parent,
            name: name.to_owned(),
        };
        let file = |folder, name: &str, content: &[u8]| File {
            folder,
            name: name.to_owned(),
            size: content.len() as u64,
            is_program: name.ends_with("run"),
            parts: parts_of(cut, content),
        };
        Listing {
            folders: vec![folder(0, "صور"), folder(1, "2026"), folder(0, "empty")],
            files: vec![
                file(0, "run", &content[..10]),
                file(2, "large", &content[10..]),
                file(3, "nothing", &[]),
            ],
        }
    }

    #[test]
    fn listings_survive_the_way() {
        let listing = listing();
        assert_eq!(listing.size(), 300_000);
        assert_eq!(Listing::decode(&listing.encode()), Some(listing));
        assert_eq!(
            Listing::decode(&Listing::default().encode()),
            Some(Listing::default())
        );
    }

    #[test]
    fn nothing_leaves_its_folder() {
        for name in ["", ".", "..", "../up", "a/b", "a\\b", "C:\\x", "a\0"] {
            let mut listing = listing();
            name.clone_into(&mut listing.files[0].name);
            assert_eq!(Listing::decode(&listing.encode()), None, "{name:?}");
            let mut listing = self::listing();
            name.clone_into(&mut listing.folders[0].name);
            assert_eq!(Listing::decode(&listing.encode()), None, "{name:?}");
        }
        listing_with(|listing| listing.files[0].folder = 4);
        listing_with(|listing| listing.folders[0].parent = 1);
        listing_with(|listing| listing.folders[1].parent = 3);
        listing_with(|listing| listing.files[1].size += 1_000_000);
        listing_with(|listing| listing.files[1].parts.clear());
        listing_with(|listing| listing.files[2].size = u64::MAX);
    }

    /// Makes sure that a listing with this change is refused.
    fn listing_with(change: impl FnOnce(&mut Listing)) {
        let mut listing = listing();
        change(&mut listing);
        assert_eq!(Listing::decode(&listing.encode()), None);
    }

    #[test]
    fn folders_are_not_endless() {
        let deep = |depth: u32| Listing {
            folders: (0..depth)
                .map(|parent| Folder {
                    parent,
                    name: "x".to_owned(),
                })
                .collect(),
            files: Vec::new(),
        };
        assert!(Listing::decode(&deep(MAX_DEPTH as u32).encode()).is_some());
        assert!(Listing::decode(&deep(MAX_DEPTH as u32 + 1).encode()).is_none());
        // Announces far more than there is.
        let data = postcard::to_stdvec(&(u32::MAX, 0_u32)).unwrap();
        assert_eq!(Listing::decode(&data), None);
    }

    #[test]
    fn a_file_needs_the_right_number_of_parts() {
        let parts = parts_of(Cut::of(300_000), &content(300_000));
        assert!(Listing::file("a", 300_000, parts.clone()).is_some());
        assert!(Listing::file("a", 200_000, parts.clone()).is_none());
        assert!(Listing::file("a", 600_000, parts).is_none());
        assert!(Listing::file("a", 0, Vec::new()).is_some());
    }

    proptest! {
        #[test]
        fn damage_never_panics(data in prop::collection::vec(any::<u8>(), 0..200)) {
            let _ = Listing::decode(&data);
            let _ = postcard::from_bytes::<Request>(&data);
            let _ = postcard::from_bytes::<Held>(&data);
        }

        #[test]
        fn every_byte_is_in_one_part(size in 0_u64..10_000_000) {
            let cut = Cut::of(size);
            let mut end = 0;
            for part in 0..cut.count(size) {
                let range = cut.range(size, part);
                prop_assert_eq!(range.start, end);
                prop_assert!(!range.is_empty());
                end = range.end;
            }
            prop_assert_eq!(end, size);
        }
    }
}
