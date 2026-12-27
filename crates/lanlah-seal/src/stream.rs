//! The content of a file, in chunks that are encrypted one by one.

use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};

use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce};
use zeroize::Zeroizing;

use crate::header::{self, FileKey, Header, TAG, WORK};
use crate::{Password, SealError};

/// Bytes of the content that are encrypted together.
const CHUNK: usize = 64 * 1024;

/// The key of the content, and the number of the next chunk.
struct Cipher {
    key: LessSafeKey,
    number: u64,
}

impl Cipher {
    fn new(key: &FileKey, salt: &[u8; 16]) -> Self {
        Self {
            key: header::cipher(&header::derive(key, salt, b"payload")),
            number: 0,
        }
    }

    /// Every chunk has a nonce of its own, and the last one says that it is.
    fn nonce(&self, is_last: bool) -> Nonce {
        let mut nonce = [0; 12];
        nonce[3..11].copy_from_slice(&self.number.to_be_bytes());
        nonce[11] = is_last.into();
        Nonce::assume_unique_for_key(nonce)
    }
}

/// Encrypts everything that is written to it. What it has written is only a file once it is
/// [finished](Self::finish).
pub struct Sealer<W: Write> {
    to: W,
    cipher: Cipher,
    chunk: Vec<u8>,
}

impl<W: Write> fmt::Debug for Sealer<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sealer").finish_non_exhaustive()
    }
}

impl<W: Write> Sealer<W> {
    /// Begins a file that opens with this password. That takes about a second.
    ///
    /// # Errors
    ///
    /// Fails when nothing can be written.
    pub fn new(to: W, password: &Password) -> Result<Self, SealError> {
        Self::with_work(to, password, WORK)
    }

    pub(crate) fn with_work(mut to: W, password: &Password, work: u8) -> Result<Self, SealError> {
        let key = Zeroizing::new(header::random()?);
        let salt = header::random()?;
        to.write_all(&header::write(&key, password, work)?)?;
        to.write_all(&salt)?;
        Ok(Self {
            to,
            cipher: Cipher::new(&key, &salt),
            chunk: Vec::with_capacity(CHUNK + TAG),
        })
    }

    fn seal(&mut self, is_last: bool) -> io::Result<()> {
        let nonce = self.cipher.nonce(is_last);
        self.cipher
            .key
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut self.chunk)
            .map_err(|_unspecified| io::Error::other("a chunk cannot be encrypted"))?;
        self.cipher.number += 1;
        self.to.write_all(&self.chunk)?;
        self.chunk.clear();
        Ok(())
    }

    /// Writes the end, without which nobody can tell that this was all.
    ///
    /// # Errors
    ///
    /// Fails when nothing can be written.
    pub fn finish(mut self) -> io::Result<W> {
        self.seal(true)?;
        self.to.flush()?;
        Ok(self.to)
    }
}

impl<W: Write> Write for Sealer<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.chunk.len() == CHUNK && !buf.is_empty() {
            // Now it is known that it was not the last one.
            self.seal(false)?;
        }
        let count = buf.len().min(CHUNK - self.chunk.len());
        self.chunk.extend_from_slice(&buf[..count]);
        Ok(count)
    }

    /// Whatever is not a whole chunk yet waits for the rest.
    fn flush(&mut self) -> io::Result<()> {
        self.to.flush()
    }
}

/// Reads what is in a file that was locked with a password.
///
/// Everything that comes out of it is what was put in, but only at the end is it known that
/// this was all.
pub struct Opener<R: Read> {
    from: BufReader<R>,
    cipher: Cipher,
    /// What was decrypted last, and how much of it was handed out.
    chunk: Zeroizing<Vec<u8>>,
    given: usize,
    is_over: bool,
}

impl<R: Read> fmt::Debug for Opener<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opener").finish_non_exhaustive()
    }
}

impl<R: Read> Opener<R> {
    /// Tries a password. That takes about a second.
    ///
    /// # Errors
    ///
    /// Fails when the password is wrong, or when this is something else.
    pub fn new(from: R, password: &Password) -> Result<Self, SealError> {
        Self::with_key(from, |header| header.unlock(password))
    }

    pub(crate) fn with_key(
        from: R,
        unlock: impl FnOnce(&Header) -> Result<FileKey, SealError>,
    ) -> Result<Self, SealError> {
        let mut from = BufReader::with_capacity(CHUNK, from);
        let header = Header::read(&mut from)?;
        let key = unlock(&header)?;
        let mut salt = [0; 16];
        from.read_exact(&mut salt).map_err(cut_off)?;
        Ok(Self {
            from,
            cipher: Cipher::new(&key, &salt),
            chunk: Zeroizing::default(),
            given: 0,
            is_over: false,
        })
    }

    /// Decrypts the next chunk.
    fn open(&mut self) -> Result<(), SealError> {
        let mut sealed = Vec::with_capacity(CHUNK + TAG);
        let limit = (CHUNK + TAG) as u64;
        self.from.by_ref().take(limit).read_to_end(&mut sealed)?;
        let Some((content, tag)) = sealed.split_last_chunk::<TAG>() else {
            return Err(SealError::Damaged);
        };
        // An empty one can only be the whole content.
        if content.is_empty() && self.cipher.number > 0 {
            return Err(SealError::Damaged);
        }
        // A whole one is usually followed by others.
        let ends: &[bool] = if content.len() == CHUNK {
            &[false, true]
        } else {
            &[true]
        };
        self.chunk.resize(content.len(), 0);
        self.given = 0;
        for is_last in ends {
            let nonce = self.cipher.nonce(*is_last);
            let opened = self.cipher.key.open_separate_gather(
                nonce,
                Aad::empty(),
                content,
                tag,
                &mut self.chunk,
            );
            if opened.is_ok() {
                self.cipher.number += 1;
                self.is_over = *is_last;
                return Ok(());
            }
        }
        self.chunk.clear();
        Err(SealError::Damaged)
    }
}

/// The file ends before there is any content.
fn cut_off(error: io::Error) -> SealError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        SealError::Unknown
    } else {
        error.into()
    }
}

impl<R: Read> Read for Opener<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.given == self.chunk.len() {
            if !self.is_over {
                self.open()?;
            } else if self.from.fill_buf()?.is_empty() {
                return Ok(0);
            } else {
                // Nothing may follow the last one.
                return Err(SealError::Damaged.into());
            }
        }
        let rest = &self.chunk[self.given..];
        let count = rest.len().min(buf.len());
        buf[..count].copy_from_slice(&rest[..count]);
        self.given += count;
        Ok(count)
    }
}
