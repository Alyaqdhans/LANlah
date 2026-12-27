use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::HEXLOWER;
use proptest::prelude::*;

use super::*;
use crate::header::Header;

/// Little enough for a test.
const WORK: u8 = 4;
const CHUNK: usize = 64 * 1024;

fn seal(content: &[u8], password: &str) -> Vec<u8> {
    let password = Password::new(password);
    let mut sealer = Sealer::with_work(Vec::new(), &password, WORK).unwrap();
    // Nobody writes everything at once.
    for piece in content.chunks(50_000) {
        sealer.write_all(piece).unwrap();
    }
    sealer.finish().unwrap()
}

fn open(sealed: &[u8], password: &str) -> Result<Vec<u8>, SealError> {
    let mut content = Vec::new();
    let mut opener = Opener::new(sealed, &Password::new(password))?;
    match opener.read_to_end(&mut content) {
        Ok(_) => Ok(content),
        Err(error) => Err(error
            .downcast::<SealError>()
            .unwrap_or_else(SealError::File)),
    }
}

fn some(size: usize) -> Vec<u8> {
    (0..size).map(|byte| (byte * byte / 7) as u8).collect()
}

#[test]
fn what_was_locked_comes_out_again() {
    for size in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 5 * CHUNK + 77] {
        let content = some(size);
        let sealed = seal(&content, "قهوة و cables");
        assert!(open(&sealed, "قهوة و cables").unwrap() == content, "{size}");
        let wrong = open(&sealed, "قهوة و cable");
        assert!(matches!(wrong, Err(SealError::Password)), "{size}");
    }
}

#[test]
fn every_file_has_a_key_of_its_own() {
    let (a, b) = (seal(b"hello", "same"), seal(b"hello", "same"));
    let end = a.len().min(b.len());
    let same = a[..end].iter().zip(&b).filter(|(a, b)| a == b).count();
    // The lines around the numbers are the same, and a few bytes by chance.
    assert!(same < 60, "{same}");
}

#[test]
fn nothing_can_be_cut_off_or_changed() {
    let content = some(2 * CHUNK + 1000);
    let sealed = seal(&content, "word");
    let start = sealed.windows(4).position(|text| text == b"\n---").unwrap() + 49;
    for end in [
        0,
        10,
        start - 1,
        start + 15,
        start + 16,
        start + 17 + CHUNK,
        start + 16 + CHUNK + 16,
        start + 16 + 2 * (CHUNK + 16),
        sealed.len() - 1,
    ] {
        assert!(open(&sealed[..end], "word").is_err(), "{end}");
    }
    for place in [
        start - 4,
        start + 3,
        start + 20,
        start + CHUNK + 40,
        sealed.len() - 1,
    ] {
        let mut changed = sealed.clone();
        changed[place] ^= 1;
        assert!(open(&changed, "word").is_err(), "{place}");
    }
    // Two chunks trade places.
    let mut swapped = sealed.clone();
    let (first, second) = swapped[start + 16..].split_at_mut(CHUNK + 16);
    first.swap_with_slice(&mut second[..CHUNK + 16]);
    assert!(matches!(open(&swapped, "word"), Err(SealError::Damaged)));
    let longer = [&sealed[..], b"more"].concat();
    assert!(matches!(open(&longer, "word"), Err(SealError::Damaged)));
}

#[test]
fn nobody_reads_a_password_in_a_log() {
    let password = Password::new("secret");
    assert!(!format!("{password:?}").contains("secret"));
}

/// One of the files that everybody who reads this format is tested with. They come from
/// <https://github.com/C2SP/CCTV/tree/main/age>. The lines named `identity` are left out: their
/// keys are public and nothing here needs them, but they look like secrets that got out.
struct Sample {
    facts: HashMap<String, String>,
    file: Vec<u8>,
}

impl Sample {
    fn read(path: &Path) -> Self {
        let all = std::fs::read(path).unwrap();
        let end = all.windows(2).position(|ends| ends == b"\n\n").unwrap();
        let facts = std::str::from_utf8(&all[..end]).unwrap();
        let facts = facts.lines().map(|line| {
            let (name, value) = line.split_once(": ").unwrap();
            (name.to_owned(), value.to_owned())
        });
        let facts: HashMap<_, _> = facts.collect();
        let mut file = all[end + 2..].to_vec();
        if facts.contains_key("compressed") {
            file = miniz_oxide::inflate::decompress_to_vec_zlib(&file).unwrap();
        }
        Self { facts, file }
    }

    fn fact(&self, name: &str) -> &str {
        self.facts.get(name).map_or("", String::as_str)
    }

    /// Opens it, and says what comes of it in the words of the samples.
    fn outcome(&self) -> (&'static str, Vec<u8>) {
        let begun = if let Some(password) = self.facts.get("passphrase") {
            Opener::new(&self.file[..], &Password::new(password.clone()))
        } else {
            // It is locked with a key, but the header and the content are the same.
            let key = HEXLOWER.decode(self.fact("file key").as_bytes()).unwrap();
            let key = Zeroizing::new(key.try_into().unwrap());
            Opener::with_key(&self.file[..], |header: &Header| {
                header.check(&key).map(|()| key)
            })
        };
        let mut content = Vec::new();
        let outcome = match begun {
            Ok(mut opener) => match opener.read_to_end(&mut content) {
                Ok(_) => "success",
                Err(_) => "payload failure",
            },
            Err(SealError::Unknown | SealError::TooHard) => "header failure",
            Err(SealError::Password | SealError::OtherKey) => "no match",
            Err(SealError::Damaged) => "HMAC failure",
            Err(error) => panic!("{error}"),
        };
        (outcome, content)
    }
}

#[test]
fn it_reads_the_format_as_everybody_else_does() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/age");
    let mut count = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let sample = Sample::read(&path);
        let (outcome, content) = sample.outcome();
        assert_eq!(outcome, sample.fact("expect"), "{name}");
        if let Some(expected) = sample.facts.get("payload") {
            let hash = HEXLOWER.encode(digest(&SHA256, &content).as_ref());
            assert_eq!(&hash, expected, "{name}");
        }
        count += 1;
    }
    assert!(count > 60, "{count}");
}

proptest! {
    #[test]
    fn nonsense_is_refused(content in proptest::collection::vec(any::<u8>(), 0..400)) {
        prop_assert!(open(&content, "word").is_err());
        let begun = [b"age-encryption.org/v1\n-> scrypt ", &content[..]].concat();
        prop_assert!(open(&begun, "word").is_err());
    }
}
