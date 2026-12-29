//! A plugin as a file, `*.lanlah`.
//!
//! It is a `.tar.gz` with a `plugin.toml` and whatever else belongs to it. The last file in it is
//! the signature of its author, over everything else. So nobody can change a plugin on its way,
//! and an update has to come from the same author. That says nothing about whether it is good.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use blake3::Hasher;
use data_encoding::HEXLOWER;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::identity::{Identity, Signature};
use serde::{Deserialize, Serialize};
use tar::{Archive, Builder, EntryType, Header};

use crate::looks;
use crate::manifest::Manifest;

/// The ending of these files.
pub const ENDING: &str = "lanlah";
/// The largest file that anybody looks at.
pub const MAX_FILE: u64 = 64 << 20;
/// The most that comes out of it.
const MAX_CONTENT: u64 = 256 << 20;
/// Most files in it.
const MAX_COUNT: usize = 500;
/// Longest name of a file in it.
const MAX_NAME: usize = 200;

/// Where everything stands.
const MANIFEST: &str = "plugin.toml";
const SIGNATURE: &str = "signature.toml";
/// What runs, if anything does.
pub(crate) const CODE: &str = "plugin.wasm";
/// Everything in these belongs to a plugin.
pub(crate) const FOLDERS: [&str; 4] = ["looks", "fonts", "sounds", "languages"];
/// Keeps signatures of plugins apart from those of everything else.
const CONTEXT: &[u8] = b"LANlah plugin, version 1\n";

/// A file is not a plugin.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PackageError {
    /// It cannot be read.
    #[error("the file cannot be read: {0}")]
    File(#[from] io::Error),
    /// It is something else, or damaged.
    #[error("this is not a plugin: {0}")]
    Malformed(String),
    /// It is larger than anybody needs, or there is too much in it.
    #[error("the plugin is too large")]
    TooLarge,
    /// Its `plugin.toml` says something that does not make sense.
    #[error("{0}")]
    Manifest(String),
    /// Something that should be packed is not there.
    #[error("{0} cannot be read: {1}")]
    Missing(PathBuf, io::Error),
    /// Somebody has changed it since its author has signed it.
    #[error("the signature does not fit")]
    Forged,
}

/// Who has signed it, as it stands in the package.
#[derive(Debug, Serialize, Deserialize)]
struct Seal {
    author: String,
    signature: String,
}

/// A plugin that was read and checked.
#[derive(Clone, Debug)]
pub struct Package {
    /// What it says about itself.
    pub manifest: Manifest,
    /// Its name, and who has signed it.
    pub id: PluginId,
    /// The hash of everything in it.
    pub hash: [u8; 32],
    /// How large the file is that it came in.
    pub size: u64,
    files: BTreeMap<String, Vec<u8>>,
}

/// Whether a file in a package can be called like this. That leaves nothing to be decided by
/// whoever unpacks it: no way out of the folder, and the same name on every system.
fn is_file_name(name: &str) -> bool {
    let is_part = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    name.len() <= MAX_NAME && name.split('/').all(is_part)
}

/// What is signed: the names, sizes and hashes of all files.
fn digest(files: &BTreeMap<String, Vec<u8>>) -> [u8; 32] {
    let mut hasher = Hasher::new();
    hasher.update(CONTEXT);
    for (name, content) in files.iter().filter(|(name, _)| *name != SIGNATURE) {
        hasher.update(&(name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update(&(content.len() as u64).to_le_bytes());
        hasher.update(blake3::hash(content).as_bytes());
    }
    hasher.finalize().into()
}

fn signed(hash: &[u8; 32]) -> Vec<u8> {
    [CONTEXT, hash].concat()
}

/// Reads everything in it into memory, as far as that is not too much.
fn unpack(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, PackageError> {
    let malformed = |error: io::Error| PackageError::Malformed(error.to_string());
    let content = GzDecoder::new(bytes).take(MAX_CONTENT + 1);
    let mut archive = Archive::new(content);
    let mut files = BTreeMap::new();
    let mut sum = 0;
    for entry in archive.entries().map_err(malformed)? {
        let mut entry = entry.map_err(malformed)?;
        match entry.header().entry_type() {
            EntryType::Regular => {}
            EntryType::Directory => continue,
            // Links could lead anywhere.
            other => return Err(PackageError::Malformed(format!("{other:?} in it"))),
        }
        let name = entry.path_bytes().into_owned();
        let name = String::from_utf8(name)
            .ok()
            .filter(|name| is_file_name(name));
        let name = name.ok_or_else(|| PackageError::Malformed("odd names of files".into()))?;
        sum += entry.size();
        if sum > MAX_CONTENT || files.len() >= MAX_COUNT {
            return Err(PackageError::TooLarge);
        }
        let mut content = Vec::new();
        entry.read_to_end(&mut content).map_err(malformed)?;
        if files.insert(name, content).is_some() {
            return Err(PackageError::Malformed("two files with one name".into()));
        }
    }
    Ok(files)
}

impl Package {
    /// Reads a plugin from a file.
    ///
    /// # Errors
    ///
    /// Fails if it is none, is too large, or was changed after it had been signed.
    pub fn open(path: &Path) -> Result<Self, PackageError> {
        Self::read(&Self::load(path)?)
    }

    /// Everything in a file, if it could be a plugin at all.
    pub(crate) fn load(path: &Path) -> Result<Vec<u8>, PackageError> {
        let file = fs::File::open(path)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// The same for what is in such a file.
    ///
    /// # Errors
    ///
    /// Fails if it is none, is too large, or was changed after it had been signed.
    pub fn read(bytes: &[u8]) -> Result<Self, PackageError> {
        if bytes.len() as u64 > MAX_FILE {
            return Err(PackageError::TooLarge);
        }
        let files = unpack(bytes)?;
        let text = |name: &str| {
            let content = files.get(name);
            let content = content.ok_or_else(|| PackageError::Malformed(format!("no {name}")))?;
            std::str::from_utf8(content)
                .map_err(|_not_text| PackageError::Malformed(format!("{name} is not text")))
        };
        let seal: Seal = toml::from_str(text(SIGNATURE)?)
            .map_err(|error| PackageError::Malformed(error.to_string()))?;
        let author: PeerId = seal.author.parse().map_err(|_odd| PackageError::Forged)?;
        let signature = HEXLOWER.decode(seal.signature.as_bytes()).ok();
        let signature = signature.and_then(|bytes| Signature::from_slice(&bytes));
        let signature = signature.ok_or(PackageError::Forged)?;
        let hash = digest(&files);
        if !signature.verify(&author, &signed(&hash)) {
            return Err(PackageError::Forged);
        }
        let manifest = Manifest::read(text(MANIFEST)?).map_err(PackageError::Manifest)?;
        let name = manifest.id.clone();
        let package = Self {
            id: PluginId { author, name },
            hash,
            size: bytes.len() as u64,
            files,
            manifest,
        };
        package.check()?;
        Ok(package)
    }

    /// Makes such a file out of a folder. Only what belongs to a plugin is taken: what
    /// `plugin.toml` names, `README.md`, licences, and the folders for looks, fonts, sounds and
    /// languages. Everything else, such as its source, stays where it is.
    ///
    /// # Errors
    ///
    /// Fails if something is missing in the folder, or if LANlah would not accept the result.
    pub fn pack(folder: &Path, author: &Identity) -> Result<Vec<u8>, PackageError> {
        let text = fs::read_to_string(folder.join(MANIFEST))?;
        let manifest = Manifest::read(&text).map_err(PackageError::Manifest)?;
        let mut files = BTreeMap::from([(MANIFEST.to_owned(), text.into_bytes())]);
        let code = match &manifest.build {
            Some(build) => folder.join(&build.code),
            None => folder.join(CODE),
        };
        if !manifest.is_plain() {
            let missing = |error| PackageError::Missing(code.clone(), error);
            files.insert(CODE.to_owned(), fs::read(&code).map_err(missing)?);
        }
        // They stay out of it, but nobody should have to hear later that one is missing.
        for picture in &manifest.picture {
            let path = folder.join(&picture.file);
            path.metadata()
                .map_err(|error| PackageError::Missing(path, error))?;
        }
        for name in FOLDERS {
            let inside = folder.join(name);
            if inside.is_dir() {
                collect(&inside, &format!("{name}/"), &mut files)?;
            }
        }
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let upper = name.to_uppercase();
            let belongs = upper.starts_with("README") || upper.starts_with("LICEN");
            if belongs && path.is_file() && is_file_name(&name) {
                files.insert(name.into_owned(), fs::read(&path)?);
            }
        }
        Self::seal(files, author)
    }

    /// The same plugin, signed by somebody else. They are its author from then on.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be packed again.
    pub fn sign(self, author: &Identity) -> Result<Vec<u8>, PackageError> {
        let mut files = self.files;
        files.remove(SIGNATURE);
        Self::seal(files, author)
    }

    fn seal(
        mut files: BTreeMap<String, Vec<u8>>,
        author: &Identity,
    ) -> Result<Vec<u8>, PackageError> {
        let hash = digest(&files);
        let seal = Seal {
            author: author.peer().to_string(),
            signature: HEXLOWER.encode(author.sign(&signed(&hash)).as_bytes()),
        };
        let seal =
            toml::to_string(&seal).map_err(|error| PackageError::File(io::Error::other(error)))?;
        files.insert(SIGNATURE.to_owned(), seal.into_bytes());

        let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::best()));
        for (name, content) in &files {
            // The same files always lead to the same package, whoever packs them and when.
            let mut header = Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_mtime(0);
            archive.append_data(&mut header, name, content.as_slice())?;
        }
        let mut zipped = archive.into_inner()?;
        zipped.flush()?;
        let bytes = zipped.finish()?;
        // Nobody should find out about a mistake only after having given it to others.
        Self::read(&bytes)?;
        Ok(bytes)
    }

    fn check(&self) -> Result<(), PackageError> {
        let has_code = self.files.contains_key(CODE);
        if !has_code && !self.manifest.is_plain() {
            let why = format!("there is no {CODE}, but plugin.toml describes what it does");
            return Err(PackageError::Manifest(why));
        }
        looks::check(&self.manifest, &self.files).map_err(PackageError::Manifest)
    }

    /// Something in it.
    #[must_use]
    pub fn file(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(Vec::as_slice)
    }

    /// What runs, if anything does.
    #[must_use]
    pub fn code(&self) -> Option<&[u8]> {
        self.file(CODE)
    }

    /// Its code, and everything else in it.
    pub(crate) fn into_parts(mut self) -> (Option<Vec<u8>>, BTreeMap<String, Vec<u8>>) {
        (self.files.remove(CODE), self.files)
    }

    /// Everything in it.
    pub fn files(&self) -> impl Iterator<Item = (&str, usize)> {
        self.files
            .iter()
            .map(|(name, file)| (name.as_str(), file.len()))
    }
}

/// Writes a file in one step, so that nobody ever finds half of it. On Unix only the owner may
/// read it.
pub(crate) fn write_whole(path: &Path, content: &[u8]) -> io::Result<()> {
    let unfinished = path.with_extension("new");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&unfinished)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&unfinished, path)
}

/// Takes everything in a folder.
fn collect(
    folder: &Path,
    before: &str,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), PackageError> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    found.sort();
    for path in found {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let name = format!("{before}{name}");
        if path.is_dir() {
            collect(&path, &format!("{name}/"), files)?;
        } else {
            if !is_file_name(&name) {
                return Err(PackageError::Manifest(format!(
                    "{name}: only letters, digits, `-`, `_` and `.` in the names of files"
                )));
            }
            files.insert(name, fs::read(&path)?);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type Files = BTreeMap<String, Vec<u8>>;

    const PLAIN: &str = r#"
id = "sea"
version = "1.0.0"
interface = "0.8"
name = "Sea"
about = "Colours of the sea"
author = "Rayan"
license = "CC0-1.0"

[[colours]]
name = "sea"
label = "Sea"
file = "looks/sea.toml"
"#;

    const SEA: &str = "
[light]
sheet = '#e3ecec'
ink = '#10201f'
line = '#1f6f78'

[dark]
sheet = '#13201f'
ink = '#e4eeee'
line = '#6cc5cd'
";

    fn files() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            (MANIFEST.to_owned(), PLAIN.into()),
            ("looks/sea.toml".to_owned(), SEA.into()),
        ])
    }

    /// Packs files without looking at what LANlah would say about them.
    fn zip(files: &[(&str, &[u8], EntryType)]) -> Vec<u8> {
        let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for (name, content, kind) in files {
            let mut header = Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_entry_type(*kind);
            // `append_data` would refuse some of these names.
            let bytes = &mut header.as_gnu_mut().unwrap().name;
            bytes[..name.len()].copy_from_slice(name.as_bytes());
            header.set_cksum();
            archive.append(&header, *content).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_plugin_arrives_as_it_was_signed() {
        let author = Identity::generate().unwrap();
        let bytes = Package::seal(files(), &author).unwrap();
        assert_eq!(bytes, Package::seal(files(), &author).unwrap());
        let package = Package::read(&bytes).unwrap();
        assert_eq!(
            (package.id.author, &*package.id.name),
            (author.peer(), "sea")
        );
        assert_eq!(package.file("looks/sea.toml"), Some(SEA.as_bytes()));
        assert_eq!(package.code(), None);

        // The same from a folder, where a few things do not belong to it.
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("looks")).unwrap();
        for (name, content) in files() {
            fs::write(folder.path().join(name), content).unwrap();
        }
        fs::write(folder.path().join("looks/.secret"), "key").unwrap();
        fs::write(folder.path().join("notes.txt"), "mine").unwrap();
        fs::create_dir(folder.path().join("src")).unwrap();
        fs::write(folder.path().join("src/lib.rs"), "code").unwrap();
        fs::write(folder.path().join(SIGNATURE), "old").unwrap();
        assert_eq!(Package::pack(folder.path(), &author).unwrap(), bytes);
        let path = folder.path().join("sea.lanlah");
        fs::write(&path, &bytes).unwrap();
        assert_eq!(Package::open(&path).unwrap().hash, package.hash);

        // Somebody else can sign it, and it is theirs then.
        let other = Identity::generate().unwrap();
        let (hash, theirs) = (package.hash, package.sign(&other).unwrap());
        let theirs = Package::read(&theirs).unwrap();
        assert_eq!((theirs.id.author, theirs.hash), (other.peer(), hash));
    }

    #[test]
    fn whoever_makes_a_mistake_hears_of_it_first() {
        let author = Identity::generate().unwrap();
        let wood = "[[sounds]]\nname = 'wood'\nlabel = 'Wood'\nfile = 'sounds/wood'\n";
        let letters = "[[fonts]]\nname = 'big'\nlabel = 'Big'\ntext = ['fonts/big.ttf']\n";
        let more = |text: &str| Some(format!("{PLAIN}\n{text}").into_bytes());
        let mistakes: [(&str, Option<Vec<u8>>, &str); 8] = [
            ("looks/sea.toml", None, "there is no looks/sea.toml"),
            (
                "looks/sea.toml",
                Some(b"line = 'red'".to_vec()),
                "looks/sea.toml: ",
            ),
            (MANIFEST, more(wood), "there is nothing in sounds/wood"),
            (MANIFEST, more(letters), "there is no fonts/big.ttf"),
            (
                MANIFEST,
                more(&wood.replace("sounds/wood", "../wood")),
                "belongs into the folder sounds/",
            ),
            (
                MANIFEST,
                more(&letters.replace("text", "code").replace("fonts/", "looks/")),
                "belongs into the folder fonts/",
            ),
            (
                MANIFEST,
                more("[[fonts]]\nname = 'none'\nlabel = 'None'\n"),
                "there is no file in it",
            ),
            (
                MANIFEST,
                more("[[language]]\nname = 'fr'\nlabel = 'x'\nfile = 'looks/sea.toml'\n"),
                "belongs into the folder languages/",
            ),
        ];
        for (name, content, why) in mistakes {
            let mut files = files();
            match content {
                Some(content) => drop(files.insert(name.to_owned(), content)),
                None => drop(files.remove(name)),
            }
            let error = Package::seal(files, &author).unwrap_err().to_string();
            assert!(error.contains(why), "{why}: {error}");
        }
        let with = |name: &str, content: &[u8], text| {
            let mut files = files();
            files.insert(name.to_owned(), content.to_vec());
            files.insert(MANIFEST.to_owned(), more(text).unwrap());
            Package::seal(files, &author).map(drop)
        };
        with("fonts/big.ttf", b"\0\x01\0\0", letters).unwrap();
        with("fonts/big.ttf", b"<html>", letters).unwrap_err();
        let tone = [b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0", &[1, 0, 1, 0][..]].concat();
        let tone = [&tone[..], &[0x80, 0xbb, 0, 0, 0, 0x77, 1, 0, 2, 0, 16, 0]].concat();
        let tone = [&tone[..], b"data\xff\xff\xff\xffabcdefgh"].concat();
        with("sounds/wood/join.wav", &tone, wood).unwrap();
        for (name, content) in [
            ("sounds/wood/joined.wav", &tone[..]),
            ("sounds/wood/join.mp3", &tone[..]),
            ("sounds/wood/join.wav", &tone[..20]),
        ] {
            let error = with(name, content, wood).unwrap_err().to_string();
            assert!(error.contains(name), "{error}");
        }
    }

    #[test]
    fn whatever_was_changed_is_refused() {
        let author = Identity::generate().unwrap();
        let bytes = Package::seal(files(), &author).unwrap();
        let honest = unpack(&bytes).unwrap();
        let seal = honest[SIGNATURE].clone();
        let with = |change: &dyn Fn(&mut Files)| {
            let mut files = honest.clone();
            change(&mut files);
            let files: Vec<_> = files
                .iter()
                .map(|(name, content)| (name.as_str(), content.as_slice(), EntryType::Regular))
                .collect();
            Package::read(&zip(&files))
        };
        with(&|_| {}).unwrap();
        let is_forged = |result| matches!(result, Err(PackageError::Forged));
        assert!(is_forged(with(&|files| {
            files.insert("looks/sea.toml".into(), SEA.replace('6', "7").into());
        })));
        assert!(is_forged(with(&|files| {
            files.insert("more.toml".into(), Vec::new());
        })));
        // Somebody else cannot take over the name of the author.
        let other = Identity::generate().unwrap();
        let theirs = unpack(&Package::seal(files(), &other).unwrap()).unwrap();
        let theirs = String::from_utf8(theirs[SIGNATURE].clone()).unwrap();
        let mixed = theirs.replace(&other.peer().to_string(), &author.peer().to_string());
        assert_ne!(mixed.as_bytes(), seal);
        assert!(is_forged(with(&|files| {
            files.insert(SIGNATURE.into(), mixed.clone().into_bytes());
        })));
        assert!(matches!(
            with(&|files| drop(files.remove(SIGNATURE))),
            Err(PackageError::Malformed(_))
        ));
    }

    #[test]
    fn nothing_gets_out_of_the_package() {
        for name in [
            "../x",
            "/etc/passwd",
            "a/../b",
            "C:x",
            "a\\b",
            ".hidden",
            "con ",
            "a//b",
        ] {
            assert!(!is_file_name(name), "{name}");
            let bytes = zip(&[(name, b"x", EntryType::Regular)]);
            let result = Package::read(&bytes);
            assert!(matches!(result, Err(PackageError::Malformed(_))), "{name}");
        }
        for kind in [EntryType::Symlink, EntryType::Link, EntryType::Char] {
            let bytes = zip(&[("x", b"", kind)]);
            assert!(matches!(
                Package::read(&bytes),
                Err(PackageError::Malformed(_))
            ));
        }
        let twice = zip(&[
            ("x", b"1", EntryType::Regular),
            ("x", b"2", EntryType::Regular),
        ]);
        assert!(matches!(
            Package::read(&twice),
            Err(PackageError::Malformed(_))
        ));
        assert!(matches!(
            Package::read(b"hello"),
            Err(PackageError::Malformed(_))
        ));
    }

    #[test]
    fn a_small_file_cannot_become_a_huge_one() {
        // A tar that says that it has a file of 300 MiB, and zeros that weigh next to nothing.
        let mut header = Header::new_gnu();
        header.set_path("bomb").unwrap();
        header.set_size(300 << 20);
        header.set_cksum();
        let mut zipped = GzEncoder::new(Vec::new(), Compression::fast());
        zipped.write_all(header.as_bytes()).unwrap();
        let zeros = vec![0; 1 << 20];
        for _ in 0..300 {
            zipped.write_all(&zeros).unwrap();
        }
        let bytes = zipped.finish().unwrap();
        assert!(bytes.len() < 4 << 20);
        assert!(matches!(Package::read(&bytes), Err(PackageError::TooLarge)));
        let many: Vec<String> = (0..=MAX_COUNT).map(|n| format!("f{n}")).collect();
        let many: Vec<_> = many
            .iter()
            .map(|n| (n.as_str(), &b""[..], EntryType::Regular))
            .collect();
        assert!(matches!(
            Package::read(&zip(&many)),
            Err(PackageError::TooLarge)
        ));
    }

    #[test]
    fn code_can_come_from_somewhere_else() {
        let author = Identity::generate().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let plugin = folder.path().join("dive");
        fs::create_dir(&plugin).unwrap();
        let text = format!(
            "{}\n[build]\ncode = '../target/dive.wasm'\n[[command]]\nname = 'dive'\nabout = 'x'\n",
            PLAIN.replace(
                "[[colours]]\nname = \"sea\"\nlabel = \"Sea\"\nfile = \"looks/sea.toml\"\n",
                ""
            )
        );
        fs::write(plugin.join(MANIFEST), text).unwrap();
        fs::write(plugin.join("LICENSE"), "free").unwrap();
        let missing = Package::pack(&plugin, &author);
        assert!(matches!(missing, Err(PackageError::Missing(..))));
        fs::create_dir(folder.path().join("target")).unwrap();
        fs::write(folder.path().join("target/dive.wasm"), "code").unwrap();
        let package = Package::read(&Package::pack(&plugin, &author).unwrap()).unwrap();
        assert_eq!(package.code(), Some(&b"code"[..]));
        let names: Vec<_> = package.files().map(|(name, _)| name).collect();
        assert_eq!(names, ["LICENSE", MANIFEST, CODE, SIGNATURE]);
    }

    #[test]
    fn code_is_missed_where_something_should_happen() {
        let author = Identity::generate().unwrap();
        let mut files = files();
        let text = format!("{PLAIN}\n[[command]]\nname = 'dive'\nabout = 'Dives'\n");
        files.insert(MANIFEST.into(), text.into_bytes());
        let error = Package::seal(files.clone(), &author).unwrap_err();
        assert!(error.to_string().contains(CODE), "{error}");
        files.insert(CODE.into(), b"\0asm".to_vec());
        Package::seal(files, &author).unwrap();
    }
}
