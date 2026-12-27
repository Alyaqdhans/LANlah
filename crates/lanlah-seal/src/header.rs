//! The first lines of a file: how the key of its content is locked, as text.

use std::io::{self, BufRead};

use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::hmac;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use data_encoding::BASE64_NOPAD;
use scrypt::Params;
use zeroize::Zeroizing;

use crate::{Password, SealError};

const VERSION: &[u8] = b"age-encryption.org/v1";
const LABEL: &[u8] = b"age-encryption.org/v1/scrypt";
const KIND: &str = "scrypt";
/// Letters in a line of a stanza. The last one is shorter.
const COLUMNS: usize = 64;
/// Bytes of a header at most. A real one with a password has less than 200.
const LONGEST: usize = 64 * 1024;
/// How hard it is to try a password, as the logarithm of the effort to the base two.
pub(crate) const WORK: u8 = 18;
/// Nobody should wait longer than for this. It takes 1 GiB of memory.
const MOST_WORK: u32 = 20;
/// Bytes of a tag that proves that something was encrypted with a key.
pub(crate) const TAG: usize = 16;

/// The key of a file. It is another one for every file, and is what the password locks.
pub(crate) type FileKey = Zeroizing<[u8; 16]>;

/// Fills something with random bytes.
pub(crate) fn random<const N: usize>() -> Result<[u8; N], SealError> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_unspecified| SealError::Random)?;
    Ok(bytes)
}

/// A key for a single purpose that follows from that of the file.
pub(crate) fn derive(key: &FileKey, salt: &[u8], purpose: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut derived = Zeroizing::new([0; 32]);
    Salt::new(HKDF_SHA256, salt)
        .extract(&key[..])
        .expand(&[purpose], HKDF_SHA256)
        .and_then(|output| output.fill(&mut derived[..]))
        .expect("32 bytes are never too many");
    derived
}

/// Gets a key ready to encrypt or decrypt with.
pub(crate) fn cipher(key: &[u8; 32]) -> LessSafeKey {
    let key = UnboundKey::new(&CHACHA20_POLY1305, key).expect("the key has the right length");
    LessSafeKey::new(key)
}

/// What a password locks the key of a file with.
fn wrap(password: &Password, salt: &[u8; 16], work: u8) -> LessSafeKey {
    let parameters = Params::new(work, 8, 1).expect("the effort has a limit");
    let mut key = Zeroizing::new([0; 32]);
    let salt = [LABEL, salt].concat();
    scrypt::scrypt(password.as_bytes(), &salt, &parameters, &mut key[..])
        .expect("32 bytes are never too many");
    cipher(&key)
}

/// Proves that nobody has changed the header since.
fn sign(key: &FileKey, header: &[u8]) -> hmac::Tag {
    let key = hmac::Key::new(hmac::HMAC_SHA256, &derive(key, &[], b"header")[..]);
    hmac::sign(&key, header)
}

/// The nonce does not matter here, because every key is only used once.
fn once() -> Nonce {
    Nonce::assume_unique_for_key([0; 12])
}

/// Locks the key of a file with a password. Returns the header.
pub(crate) fn write(key: &FileKey, password: &Password, work: u8) -> Result<Vec<u8>, SealError> {
    let salt = random()?;
    let mut body = key.to_vec();
    wrap(password, &salt, work)
        .seal_in_place_append_tag(once(), Aad::empty(), &mut body)
        .map_err(|_unspecified| SealError::Random)?;
    let mut header = VERSION.to_vec();
    let salt = BASE64_NOPAD.encode(&salt);
    let body = BASE64_NOPAD.encode(&body);
    // The body is shorter than a line.
    header.extend(format!("\n-> {KIND} {salt} {work}\n{body}\n---").as_bytes());
    let tag = BASE64_NOPAD.encode(sign(key, &header).as_ref());
    header.extend(format!(" {tag}\n").as_bytes());
    Ok(header)
}

/// A way to unlock the key of the file.
#[derive(Debug, Default)]
struct Stanza {
    arguments: Vec<String>,
    body: Vec<u8>,
}

/// Everything before the content.
#[derive(Debug)]
pub(crate) struct Header {
    stanzas: Vec<Stanza>,
    /// Everything that was signed.
    signed: Vec<u8>,
    tag: Vec<u8>,
}

/// Reads a line without its end. Everything that has been read is kept in `all`.
fn line<'a>(from: &mut impl BufRead, all: &'a mut Vec<u8>) -> Result<&'a [u8], SealError> {
    let start = all.len();
    let limit = (LONGEST - start.min(LONGEST)) as u64;
    io::Read::take(io::Read::by_ref(from), limit).read_until(b'\n', all)?;
    all[start..].strip_suffix(b"\n").ok_or(SealError::Unknown)
}

/// Everything but spaces and what cannot be seen.
fn is_plain(text: &[u8]) -> bool {
    !text.is_empty() && text.iter().all(u8::is_ascii_graphic)
}

impl Header {
    pub(crate) fn read(from: &mut impl BufRead) -> Result<Self, SealError> {
        let mut all = Vec::new();
        if line(from, &mut all)? != VERSION {
            return Err(SealError::Unknown);
        }
        let mut stanzas: Vec<Stanza> = Vec::new();
        loop {
            let before = all.len();
            let first = line(from, &mut all)?;
            if let Some(tag) = first.strip_prefix(b"--- ") {
                let tag = BASE64_NOPAD.decode(tag);
                let tag = tag.map_err(|_not_a_tag| SealError::Unknown)?;
                if stanzas.is_empty() || tag.len() != 32 {
                    return Err(SealError::Unknown);
                }
                all.truncate(before + 3);
                return Ok(Self {
                    stanzas,
                    signed: all,
                    tag,
                });
            }
            let arguments = first.strip_prefix(b"-> ").ok_or(SealError::Unknown)?;
            let mut stanza = Stanza::default();
            for argument in arguments.split(|letter| *letter == b' ') {
                if !is_plain(argument) {
                    return Err(SealError::Unknown);
                }
                let argument = String::from_utf8_lossy(argument).into_owned();
                stanza.arguments.push(argument);
            }
            let mut body = Vec::new();
            loop {
                let next = line(from, &mut all)?;
                body.extend_from_slice(next);
                match next.len() {
                    COLUMNS => {}
                    ..COLUMNS => break,
                    _ => return Err(SealError::Unknown),
                }
            }
            let body = BASE64_NOPAD.decode(&body);
            stanza.body = body.map_err(|_not_a_body| SealError::Unknown)?;
            stanzas.push(stanza);
        }
    }

    /// Unlocks the key of the file, and makes sure that the header is as it was written.
    pub(crate) fn unlock(&self, password: &Password) -> Result<FileKey, SealError> {
        let is_locked = |stanza: &Stanza| stanza.arguments[0] == KIND;
        if !self.stanzas.iter().any(is_locked) {
            return Err(SealError::OtherKey);
        }
        // If there were a second way to open it, somebody else could have made it.
        let [stanza] = &self.stanzas[..] else {
            return Err(SealError::Unknown);
        };
        let [_, salt, work] = &stanza.arguments[..] else {
            return Err(SealError::Unknown);
        };
        let salt = BASE64_NOPAD.decode(salt.as_bytes());
        let salt = salt.map_err(|_not_a_salt| SealError::Unknown)?;
        let salt: [u8; 16] = salt.try_into().map_err(|_wrong_size| SealError::Unknown)?;
        let is_number = work.bytes().all(|digit| digit.is_ascii_digit());
        if !is_number || work.starts_with('0') {
            return Err(SealError::Unknown);
        }
        let work: u32 = work.parse().map_err(|_huge| SealError::TooHard)?;
        if work > MOST_WORK {
            return Err(SealError::TooHard);
        }
        let mut key = Zeroizing::new([0; 16]);
        if stanza.body.len() != key.len() + TAG {
            return Err(SealError::Unknown);
        }
        let (locked, tag) = stanza.body.split_at(key.len());
        wrap(password, &salt, work as u8)
            .open_separate_gather(once(), Aad::empty(), locked, tag, &mut key[..])
            .map_err(|_unspecified| SealError::Password)?;
        self.check(&key)?;
        Ok(key)
    }

    /// Whether whoever wrote the header knew the key of the file.
    pub(crate) fn check(&self, key: &FileKey) -> Result<(), SealError> {
        let own = hmac::Key::new(hmac::HMAC_SHA256, &derive(key, &[], b"header")[..]);
        hmac::verify(&own, &self.signed, &self.tag).map_err(|_unspecified| SealError::Damaged)
    }
}
