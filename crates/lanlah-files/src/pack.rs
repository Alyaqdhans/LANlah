//! Gets a file or a folder ready for others: lists what is in it and works out the hashes
//! of all parts.
//!
//! Nothing is copied. Whoever wants to have it gets it straight from where it is.

use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

use lanlah_punctual::Turn;
use lanlah_wire::file::{self, Cut, Folder, Listing, MAX_DEPTH, MAX_FILES};
use lanlah_wire::id::{BlobHash, PartHash};

use crate::system::{is_program, read_at};
use crate::{Progress, names};

/// Bytes that are read at once, unless a part is larger.
const ROW: u64 = 1024 * 1024;
/// Threads that read and calculate at most. More of them only help with very fast disks,
/// and somebody may be playing a game.
const THREADS: usize = 4;

/// Something could not be made ready for others.
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    /// It is not there, or LANlah may not read it.
    #[error("{path} cannot be read: {source}")]
    Unreadable {
        /// What cannot be read. For a folder, that may be something in it.
        path: PathBuf,
        /// Why not.
        source: io::Error,
    },
    /// Somebody else is still writing it.
    #[error("{0} changed while it was read")]
    Changed(PathBuf),
    /// The folder contains more than LANlah can send at once.
    #[error("there is too much in this folder")]
    TooMuch,
    /// The user has changed their mind.
    #[error("it was called off")]
    Cancelled,
}

/// Something that others can have now.
#[derive(Debug)]
pub struct Packed {
    /// Its name.
    pub name: String,
    /// The hash of the file, or of the listing of the folder.
    pub hash: BlobHash,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Everything in it, with the hashes of all parts.
    pub listing: Listing,
}

/// Reads a file or a folder with everything in it. Takes as long as the disk needs for that,
/// and uses some threads of its own.
///
/// # Errors
///
/// Fails when something cannot be read or changes in the meantime, or when it is called off.
pub fn pack(path: &Path, progress: &Progress) -> Result<Packed, PackError> {
    let unreadable = |source| PackError::Unreadable {
        path: path.to_owned(),
        source,
    };
    let metadata = fs::metadata(path).map_err(unreadable)?;
    let is_folder = metadata.is_dir();
    // The path may end with dots, or be nothing but a drive.
    let name = path.file_name().map(ToOwned::to_owned).or_else(|| {
        let full = fs::canonicalize(path).ok()?;
        full.file_name().map(ToOwned::to_owned)
    });
    let name = names::clean_name(&name.unwrap_or_default().to_string_lossy());
    let mut found = Found::default();
    if is_folder {
        found.explore(path, progress)?;
    } else {
        found.add(0, name.clone(), path.to_owned(), &metadata);
    }
    let Found { mut listing, paths } = found;
    let size = listing.size();
    progress.expect(size);
    calculate(&mut listing, &paths, progress)?;
    let hash = if is_folder {
        BlobHash::of(&listing.encode())
    } else {
        file::hash_of(&listing.files[0].parts)
    };
    Ok(Packed {
        name,
        hash,
        is_folder,
        listing,
    })
}

/// What was found in a folder.
#[derive(Default)]
struct Found {
    listing: Listing,
    /// Where the files are.
    paths: Vec<PathBuf>,
}

impl Found {
    fn add(&mut self, folder: u32, name: String, path: PathBuf, metadata: &Metadata) {
        self.listing.files.push(file::File {
            folder,
            name,
            size: metadata.len(),
            is_program: is_program(metadata),
            parts: Vec::new(),
        });
        self.paths.push(path);
    }

    /// Lists everything in a folder, always in the same order. Links are followed, unless
    /// they lead to somewhere further up.
    fn explore(&mut self, root: &Path, progress: &Progress) -> Result<(), PackError> {
        // Folders to look into, with their number and how deep they are.
        let mut open = vec![(root.to_owned(), 0_u32, 0_usize)];
        while let Some((path, number, depth)) = open.pop() {
            let unreadable = |source| PackError::Unreadable {
                path: path.clone(),
                source,
            };
            let mut entries = fs::read_dir(&path)
                .and_then(Iterator::collect::<io::Result<Vec<_>>>)
                .map_err(unreadable)?;
            entries.sort_by_key(fs::DirEntry::file_name);
            let first = open.len();
            for entry in entries {
                if progress.is_cancelled() {
                    return Err(PackError::Cancelled);
                }
                let path = entry.path();
                let kind = entry.file_type().map_err(unreadable)?;
                let metadata = if kind.is_symlink() {
                    match fs::metadata(&path) {
                        Ok(metadata) if !(metadata.is_dir() && leads_up(&path)) => metadata,
                        _ => {
                            tracing::debug!(?path, "a link that leads nowhere is left out");
                            continue;
                        }
                    }
                } else {
                    entry.metadata().map_err(unreadable)?
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                if metadata.is_dir() {
                    if depth + 1 > MAX_DEPTH || self.listing.folders.len() == MAX_FILES {
                        return Err(PackError::TooMuch);
                    }
                    self.listing.folders.push(Folder {
                        parent: number,
                        name,
                    });
                    let number = self.listing.folders.len() as u32;
                    open.push((path, number, depth + 1));
                } else if metadata.is_file() {
                    if self.listing.files.len() == MAX_FILES {
                        return Err(PackError::TooMuch);
                    }
                    self.add(number, name, path, &metadata);
                }
            }
            // The first one is looked into next.
            open[first..].reverse();
        }
        Ok(())
    }
}

/// Whether a link to a folder leads to one that it is in itself.
fn leads_up(link: &Path) -> bool {
    let target = fs::canonicalize(link);
    let place = link.parent().map(fs::canonicalize);
    match (target, place) {
        (Ok(target), Some(Ok(place))) => place.starts_with(target),
        _ => true,
    }
}

/// Some parts of a file that follow each other.
struct Row {
    file: usize,
    first: u64,
    count: u64,
}

/// Works out the hashes of all parts.
fn calculate(
    listing: &mut Listing,
    paths: &[PathBuf],
    progress: &Progress,
) -> Result<(), PackError> {
    let cut = listing.cut();
    let at_once = (ROW / cut.part()).max(1);
    let mut rows = Vec::new();
    let mut hashes = Vec::with_capacity(listing.files.len());
    for (file, found) in listing.files.iter().enumerate() {
        let parts = cut.count(found.size);
        rows.extend((0..parts).step_by(at_once as usize).map(|first| Row {
            file,
            first,
            count: at_once.min(parts - first),
        }));
        hashes.push(vec![PartHash::from_bytes([0; 32]); parts as usize]);
    }

    let next = AtomicUsize::new(0);
    let has_failed = AtomicUsize::new(0);
    let threads = thread::available_parallelism().map_or(1, |count| count.get().div_ceil(2));
    let threads = threads.min(THREADS).min(rows.len());
    let (done, results) = mpsc::channel();
    let work = || {
        // Reading a large file should not disturb a voice or a game.
        Turn::Late.take();
        let mut buffer = Vec::new();
        let mut open: Option<(usize, File)> = None;
        while let Some(row) = rows.get(next.fetch_add(1, Ordering::Relaxed)) {
            if progress.is_cancelled() || has_failed.load(Ordering::Relaxed) > 0 {
                return Err(PackError::Cancelled);
            }
            let size = listing.files[row.file].size;
            let hashes = hash_row(cut, size, row, &paths[row.file], &mut buffer, &mut open);
            if hashes.is_err() {
                has_failed.fetch_add(1, Ordering::Relaxed);
            }
            progress.advance(buffer.len() as u64);
            // Somebody listens until all threads have ended.
            drop(done.send((row, hashes?)));
        }
        Ok(())
    };
    thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                let worker = thread::Builder::new().name("lanlah-pack".to_owned());
                worker.spawn_scoped(scope, work)
            })
            .collect();
        let mut result = Ok(());
        for worker in workers {
            let outcome = match worker {
                Ok(worker) => worker.join().unwrap_or(Err(PackError::Cancelled)),
                Err(source) => Err(PackError::Unreadable {
                    path: PathBuf::new(),
                    source,
                }),
            };
            // Those who stop because of a failure say nothing about it.
            if result.is_ok() || matches!(result, Err(PackError::Cancelled)) {
                result = outcome.and(result);
            }
        }
        result
    })?;
    for (row, found) in results.try_iter() {
        let first = row.first as usize;
        hashes[row.file][first..first + found.len()].copy_from_slice(&found);
    }
    for (file, hashes) in listing.files.iter_mut().zip(hashes) {
        file.parts = hashes;
    }
    if progress.is_cancelled() {
        return Err(PackError::Cancelled);
    }
    Ok(())
}

fn hash_row(
    cut: Cut,
    size: u64,
    row: &Row,
    path: &Path,
    buffer: &mut Vec<u8>,
    open: &mut Option<(usize, File)>,
) -> Result<Vec<PartHash>, PackError> {
    let unreadable = |source: io::Error| {
        if source.kind() == io::ErrorKind::UnexpectedEof {
            // It has become shorter.
            return PackError::Changed(path.to_owned());
        }
        PackError::Unreadable {
            path: path.to_owned(),
            source,
        }
    };
    let file = match open.take().filter(|(file, _)| *file == row.file) {
        Some((_, file)) => file,
        None => File::open(path).map_err(unreadable)?,
    };
    let (_, file) = open.insert((row.file, file));
    let start = cut.range(size, row.first).start;
    let end = cut.range(size, row.first + row.count - 1).end;
    buffer.resize((end - start) as usize, 0);
    read_at(file, buffer, start).map_err(unreadable)?;
    let parts = buffer.chunks(cut.part() as usize).enumerate();
    Ok(parts
        .map(|(index, part)| cut.hash(size, start + index as u64 * cut.part(), part))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, name: &str, size: usize) -> PathBuf {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let content: Vec<u8> = (0..size).map(|n| (n * n / 251 + size) as u8).collect();
        fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn a_file_has_the_hash_of_its_content() {
        let folder = tempfile::tempdir().unwrap();
        for size in [0, 1, 262_144, 262_145, 5_000_000] {
            let path = write(folder.path(), &format!("{size}.bin"), size);
            let progress = Progress::default();
            let packed = pack(&path, &progress).unwrap();
            assert_eq!(packed.hash, BlobHash::of(&fs::read(&path).unwrap()));
            assert_eq!(packed.name, format!("{size}.bin"));
            assert!(!packed.is_folder);
            assert_eq!(packed.listing.size(), size as u64);
            assert_eq!(
                (progress.done(), progress.total()),
                (size as u64, size as u64)
            );
        }
    }

    #[test]
    fn a_folder_is_listed_the_same_way_every_time() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("game 1.2");
        for (name, size) in [
            ("b.txt", 5),
            ("a/two.bin", 700_000),
            ("a/one.bin", 0),
            ("a/deep/x", 3),
            ("c/y", 4),
        ] {
            write(&root, name, size);
        }
        fs::create_dir(root.join("empty")).unwrap();
        let packed = pack(&root, &Progress::default()).unwrap();
        assert!(packed.is_folder);
        assert_eq!(packed.name, "game 1.2");
        let folders = packed.listing.folders.iter();
        let folders: Vec<_> = folders.map(|f| (f.parent, f.name.as_str())).collect();
        assert_eq!(folders, [(0, "a"), (0, "c"), (0, "empty"), (1, "deep")]);
        let files = packed.listing.files.iter();
        let files: Vec<_> = files
            .map(|f| (f.folder, f.name.as_str(), f.size, f.parts.len()))
            .collect();
        assert_eq!(
            files,
            [
                (0, "b.txt", 5, 1),
                (1, "one.bin", 0, 0),
                (1, "two.bin", 700_000, 3),
                (4, "x", 3, 1),
                (2, "y", 4, 1),
            ]
        );
        let encoded = packed.listing.encode();
        assert_eq!(BlobHash::of(&encoded), packed.hash);
        assert_eq!(Listing::decode(&encoded).unwrap(), packed.listing);
        assert_eq!(pack(&root, &Progress::default()).unwrap().hash, packed.hash);
    }

    #[test]
    fn whatever_cannot_be_read_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let missing = folder.path().join("missing");
        let error = pack(&missing, &Progress::default()).unwrap_err();
        assert!(matches!(error, PackError::Unreadable { path, .. } if path == missing));
    }

    #[test]
    fn it_can_be_called_off() {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), "x/large", 3_000_000);
        for path in ["x", "x/large"] {
            let progress = Progress::default();
            progress.cancel();
            let result = pack(&folder.path().join(path), &progress);
            assert!(matches!(result, Err(PackError::Cancelled)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_in_circles() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("root");
        write(&root, "a/file", 9);
        write(folder.path(), "outside/other", 7);
        symlink("..", root.join("a/up")).unwrap();
        symlink("nowhere", root.join("broken")).unwrap();
        symlink("a/file", root.join("same")).unwrap();
        symlink(folder.path().join("outside"), root.join("there")).unwrap();
        fs::set_permissions(root.join("a/file"), fs::Permissions::from_mode(0o755)).unwrap();
        let listing = pack(&root, &Progress::default()).unwrap().listing;
        let names: Vec<_> = listing.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["same", "file", "other"]);
        assert!(listing.files[1].is_program && !listing.files[2].is_program);
        let folders: Vec<_> = listing.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(folders, ["a", "there"]);
    }

    /// `cargo test --profile fast -p lanlah-files speed -- --ignored --show-output`, with the
    /// path of something large in `WHAT`.
    #[test]
    #[ignore = "says how fast this computer is"]
    fn speed_of_packing() {
        let path = std::env::var("WHAT").unwrap();
        for _ in 0..3 {
            let progress = Progress::default();
            let began = std::time::Instant::now();
            let packed = pack(Path::new(&path), &progress).unwrap();
            let seconds = began.elapsed().as_secs_f64();
            println!(
                "{} files, {:.2} GB in {seconds:.2} s: {:.0} MB/s",
                packed.listing.files.len(),
                progress.done() as f64 / 1e9,
                progress.done() as f64 / seconds / 1e6
            );
        }
    }
}
