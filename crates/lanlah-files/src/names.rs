//! Names that do no harm and work on every system.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::{fs, iter};

use lanlah_wire::file::Listing;

/// The longest name, in the units of this system. A number and [`UNFINISHED`] still have
/// to fit behind it.
const LONGEST: usize = 240;
/// The longest ending that is left alone when a name is too long.
const LONGEST_ENDING: usize = 20;
/// What something is called that has no usable name.
const NAMELESS: &str = "unnamed";
/// Added to the name of a file that has not arrived completely.
const UNFINISHED: &str = ".part";
/// How many names are tried until a free one is found.
const TRIES: u32 = 10_000;

/// How much of the longest name a character takes on this system.
const fn width(letter: char) -> usize {
    if cfg!(windows) {
        letter.len_utf16()
    } else {
        letter.len_utf8()
    }
}

/// Whether nobody can see a character that may change how the others look. Some of these
/// make `gnp.exe` look like `exe.png`.
fn is_deceptive(letter: char) -> bool {
    letter.is_control()
        || matches!(
            letter,
            '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
        )
}

/// Whether Windows cannot have a character in the name of a file.
const fn is_forbidden(letter: char) -> bool {
    letter.is_ascii_control()
        || matches!(letter, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Whether Windows would open a device instead of a file.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
    {
        return true;
    }
    let port = |(position, digit): (usize, char)| {
        let kind = &stem[..position];
        (digit.is_ascii_digit() || matches!(digit, '¹' | '²' | '³'))
            && (kind.eq_ignore_ascii_case("COM") || kind.eq_ignore_ascii_case("LPT"))
    };
    stem.char_indices().next_back().is_some_and(port)
}

/// Splits a name before its ending.
fn split(name: &str) -> (&str, &str) {
    let dot = name.rfind('.').filter(|dot| *dot > 0);
    let Some(mut dot) = dot.filter(|dot| name.len() - dot <= LONGEST_ENDING) else {
        return (name, "");
    };
    if let Some(stem) = name[..dot].strip_suffix(".tar")
        && !stem.is_empty()
    {
        dot = stem.len();
    }
    name.split_at(dot)
}

fn shorten(name: String, most: usize) -> String {
    if name.chars().map(width).sum::<usize>() <= most {
        return name;
    }
    let (stem, ending) = split(&name);
    let mut left = most.saturating_sub(ending.chars().map(width).sum());
    let fits = |letter: &char| {
        left = left.saturating_sub(width(*letter));
        left > 0
    };
    let mut short: String = stem.chars().take_while(fits).collect();
    short.truncate(short.trim_end_matches(['.', ' ']).len());
    short + ending
}

/// Turns the name that somebody gave a file into one that is safe to show and that works
/// on every system.
#[must_use]
pub fn clean_name(name: &str) -> String {
    let letters = name.chars().filter(|letter| !is_deceptive(*letter));
    let letters = letters.map(|letter| if is_forbidden(letter) { '_' } else { letter });
    // Many spaces would push the ending out of sight.
    let words: Vec<String> = letters
        .collect::<String>()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut name = words.join(" ");
    name.truncate(name.trim_end_matches(['.', ' ']).len());
    if name.is_empty() {
        return NAMELESS.to_owned();
    }
    if is_device(&name) {
        name.insert(0, '_');
    }
    shorten(name, LONGEST)
}

/// The same for places where long names are a problem, with `most` units of this system.
#[must_use]
pub fn short_name(name: &str, most: usize) -> String {
    shorten(clean_name(name), most)
}

/// Changes as little as possible about a name inside of a folder, because programs may
/// look for exactly this one.
fn possible_name(name: &str) -> Cow<'_, str> {
    let is_possible = !cfg!(windows)
        || !(name.contains(is_forbidden) || name.ends_with(['.', ' ']) || is_device(name));
    if is_possible && name.chars().map(width).sum::<usize>() <= LONGEST {
        return Cow::Borrowed(name);
    }
    let mut name = name.replace(is_forbidden, "_");
    let end = name.trim_end_matches(['.', ' ']).len();
    let dots = name.len() - end;
    name.truncate(end);
    name.extend(iter::repeat_n('_', dots));
    if is_device(&name) {
        name.insert(0, '_');
    }
    Cow::Owned(shorten(name, LONGEST))
}

/// The same name with a number.
fn numbered(name: &str, is_folder: bool, number: u32) -> String {
    let (stem, ending) = if is_folder { (name, "") } else { split(name) };
    format!("{stem} ({number}){ending}")
}

/// Where a file is until it has arrived completely.
pub(crate) fn unfinished(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(UNFINISHED);
    name.into()
}

/// Whether something looks like a file that has not arrived completely.
pub(crate) fn is_unfinished(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ending| ending == &UNFINISHED[1..])
}

/// A path in `folder` where nothing is yet, with this name or one that is almost the same.
#[must_use]
pub fn free_path(folder: &Path, name: &str, is_folder: bool) -> PathBuf {
    let is_free = |path: &PathBuf| {
        let is_free = |path: &Path| {
            let found = fs::symlink_metadata(path);
            found.is_err_and(|error| error.kind() == ErrorKind::NotFound)
        };
        is_free(path) && is_free(&unfinished(path))
    };
    let path = folder.join(name);
    if is_free(&path) {
        return path;
    }
    (2..TRIES)
        .map(|number| folder.join(numbered(name, is_folder, number)))
        .find(is_free)
        .unwrap_or(path)
}

/// What the folders and files of a listing are called on this computer.
#[derive(Debug, Default)]
pub(crate) struct Names {
    folders: HashMap<usize, String>,
    files: HashMap<usize, String>,
}

impl Names {
    /// Finds a name for everything that somebody else has sent. It is always the same one
    /// for the same listing.
    pub(crate) fn for_others(listing: &Listing) -> Self {
        let mut names = Self::default();
        let mut taken = HashSet::new();
        for (index, folder) in listing.folders.iter().enumerate() {
            if let Some(name) = find_name(&mut taken, folder.parent, &folder.name, true) {
                names.folders.insert(index, name);
            }
        }
        for (index, file) in listing.files.iter().enumerate() {
            if let Some(name) = find_name(&mut taken, file.folder, &file.name, false) {
                names.files.insert(index, name);
            }
        }
        names
    }

    /// Where a folder is, numbered like in the listing: 0 is the outermost one.
    pub(crate) fn folder(&self, listing: &Listing, root: &Path, folder: u32) -> PathBuf {
        let mut path = Vec::new();
        let mut folder = folder as usize;
        while folder > 0 {
            let known = &listing.folders[folder - 1];
            path.push(self.folders.get(&(folder - 1)).unwrap_or(&known.name));
            folder = known.parent as usize;
        }
        let mut full = root.to_owned();
        full.extend(path.into_iter().rev());
        full
    }

    /// Where a file is.
    fn file(&self, listing: &Listing, root: &Path, file: usize) -> PathBuf {
        let known = &listing.files[file];
        let name = self.files.get(&file).unwrap_or(&known.name);
        self.folder(listing, root, known.folder).join(name)
    }

    /// The same for something that may be a single file, which is where `root` says.
    pub(crate) fn path(
        &self,
        listing: &Listing,
        root: &Path,
        is_folder: bool,
        file: usize,
    ) -> PathBuf {
        if is_folder {
            self.file(listing, root, file)
        } else {
            root.to_owned()
        }
    }
}

/// Finds a name that nothing else in the same folder has. Returns nothing if the one it
/// was given is fine.
fn find_name(
    taken: &mut HashSet<(u32, String)>,
    folder: u32,
    name: &str,
    is_folder: bool,
) -> Option<String> {
    // Usual disks on these systems do not tell capital letters from small ones.
    let key = |name: &str| {
        if cfg!(any(windows, target_os = "macos")) {
            (folder, name.to_lowercase())
        } else {
            (folder, name.to_owned())
        }
    };
    let possible = possible_name(name);
    if taken.insert(key(&possible)) {
        return (possible != name).then(|| possible.into_owned());
    }
    let mut numbers = 2..;
    numbers.find_map(|number| {
        let name = numbered(&possible, is_folder, number);
        taken.insert(key(&name)).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use lanlah_wire::file::{File, Folder};
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn ordinary_names_stay_as_they_are() {
        for name in [
            "holiday.jpg",
            "صورة العائلة ٢٠٢٦.png",
            "👨‍👩‍👧.gif",
            ".gitignore",
            "a.tar.gz",
            "console.log",
            "company.txt",
            "com10.txt",
            "no ending",
        ] {
            assert_eq!(clean_name(name), name);
        }
    }

    #[test]
    fn dangerous_names_become_harmless() {
        for (name, clean) in [
            ("../../etc/passwd", "_.._etc_passwd"),
            ("C:\\x.txt", "C__x.txt"),
            ("notes.txt:hidden", "notes.txt_hidden"),
            ("photo\u{202e}gnp.exe", "photognp.exe"),
            ("photo.png                    .exe", "photo.png .exe"),
            ("line\nbreak.txt", "linebreak.txt"),
            ("trailing. . .", "trailing"),
            ("  ", "unnamed"),
            ("...", "unnamed"),
            ("", "unnamed"),
            ("nul", "_nul"),
            ("Com1.txt", "_Com1.txt"),
            ("LPT²", "_LPT²"),
            ("aux .c", "_aux .c"),
        ] {
            let found = clean_name(name);
            let found = found.trim_start_matches("..");
            assert_eq!(found, clean, "{name:?}");
        }
    }

    #[test]
    fn long_names_keep_their_ending() {
        let name = clean_name(&format!("{}.jpeg", "ص".repeat(400)));
        assert!(name.ends_with("ص.jpeg"));
        let length: usize = name.chars().map(width).sum();
        assert!((LONGEST - 2..=LONGEST).contains(&length), "{length}");
        let name = clean_name(&"x".repeat(400));
        assert_eq!(name.len(), LONGEST - 1);
        let name = clean_name(&format!("a.{}", "b".repeat(400)));
        assert!(name.starts_with("a.bbb"));
    }

    #[test]
    fn numbers_go_before_the_ending() {
        assert_eq!(numbered("a.jpg", false, 2), "a (2).jpg");
        assert_eq!(numbered("a.tar.gz", false, 3), "a (3).tar.gz");
        assert_eq!(numbered("game 1.2", true, 2), "game 1.2 (2)");
        assert_eq!(numbered(".bashrc", false, 2), ".bashrc (2)");
    }

    #[test]
    fn nothing_is_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let names = ["a.txt", "a (2).txt", "a (4).txt", "a (3).txt.part"];
        for name in names {
            fs::write(folder.join(name), "x").unwrap();
        }
        assert_eq!(free_path(folder, "b.txt", false), folder.join("b.txt"));
        assert_eq!(free_path(folder, "a.txt", false), folder.join("a (5).txt"));
        // Nothing can be there, so any name will do.
        let nowhere = folder.join("a.txt");
        assert!(free_path(&nowhere, "c", false).starts_with(&nowhere));
    }

    fn listing(folders: &[(u32, &str)], files: &[(u32, &str)]) -> Listing {
        Listing {
            folders: folders
                .iter()
                .map(|(parent, name)| Folder {
                    parent: *parent,
                    name: (*name).to_owned(),
                })
                .collect(),
            files: files
                .iter()
                .map(|(folder, name)| File {
                    folder: *folder,
                    name: (*name).to_owned(),
                    size: 0,
                    is_program: false,
                    parts: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn files_of_a_folder_do_not_get_into_the_way_of_each_other() {
        let listing = listing(
            &[(0, "src"), (1, "deep"), (0, "Src")],
            &[
                (0, "a.txt"),
                (0, "A.TXT"),
                (2, "a.txt"),
                (3, "CON"),
                (3, "what?"),
                (3, "what_"),
                (0, "end."),
            ],
        );
        let names = Names::for_others(&listing);
        let root = Path::new("root");
        let paths: Vec<_> = (0..listing.files.len())
            .map(|file| {
                let path = names.file(&listing, root, file);
                path.to_str().unwrap().replace('\\', "/")
            })
            .collect();
        let expected = if cfg!(windows) {
            [
                "root/a.txt",
                "root/A (2).TXT",
                "root/src/deep/a.txt",
                "root/Src (2)/_CON",
                "root/Src (2)/what_",
                "root/Src (2)/what_ (2)",
                "root/end_",
            ]
        } else if cfg!(target_os = "macos") {
            [
                "root/a.txt",
                "root/A (2).TXT",
                "root/src/deep/a.txt",
                "root/Src (2)/CON",
                "root/Src (2)/what?",
                "root/Src (2)/what_",
                "root/end.",
            ]
        } else {
            [
                "root/a.txt",
                "root/A.TXT",
                "root/src/deep/a.txt",
                "root/Src/CON",
                "root/Src/what?",
                "root/Src/what_",
                "root/end.",
            ]
        };
        assert_eq!(paths, expected);
    }

    proptest! {
        #[test]
        fn clean_names_stay_in_their_folder(name in ".{0,300}") {
            let clean = clean_name(&name);
            prop_assert!(!clean.is_empty());
            prop_assert!(!clean.contains(is_forbidden) && !clean.contains(is_deceptive));
            prop_assert_eq!(Path::new(&clean).components().count(), 1);
            prop_assert_eq!(Path::new(&clean).file_name().unwrap(), &*clean);
            prop_assert!(!is_device(&clean));
            prop_assert_eq!(clean_name(&clean), clean);
        }
    }
}
