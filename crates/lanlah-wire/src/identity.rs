//! The key pair that identifies a person.

use std::fmt;

use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::id::PeerId;

/// The key material could not be created or loaded.
#[derive(Debug, Clone, thiserror::Error)]
pub enum IdentityError {
    /// The operating system's random number generator failed.
    #[error("the system random number generator is unavailable")]
    Random,
    /// The stored key is damaged or not an Ed25519 key.
    #[error("the stored identity key is invalid")]
    InvalidKey,
}

/// An Ed25519 signature.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature(#[serde(with = "serde_bytes")] [u8; 64]);

impl Signature {
    /// Returns the raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    /// Reads a signature from a slice of exactly the right length.
    #[must_use]
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    /// Checks the signature against a message and its claimed author.
    #[must_use]
    pub fn verify(&self, author: &PeerId, message: &[u8]) -> bool {
        UnparsedPublicKey::new(&ED25519, author.as_bytes())
            .verify(message, &self.0)
            .is_ok()
    }
}

impl fmt::Debug for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Signature(..)")
    }
}

/// This device's identity: an Ed25519 key pair.
///
/// There are no accounts. Whoever holds the key is the person, so the encoded
/// form must be stored where only its owner can read it.
pub struct Identity {
    pair: Ed25519KeyPair,
    pkcs8: Box<[u8]>,
    peer: PeerId,
}

impl Identity {
    /// Creates a new random identity.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot provide random numbers.
    pub fn generate() -> Result<Self, IdentityError> {
        let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_unspecified| IdentityError::Random)?;
        Self::from_pkcs8(document.as_ref())
    }

    /// Loads an identity from its PKCS#8 form.
    ///
    /// # Errors
    ///
    /// Fails when the bytes are not a valid Ed25519 key.
    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, IdentityError> {
        let pair =
            Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_rejected| IdentityError::InvalidKey)?;
        let peer =
            PeerId::from_slice(pair.public_key().as_ref()).ok_or(IdentityError::InvalidKey)?;
        Ok(Self {
            pair,
            pkcs8: pkcs8.into(),
            peer,
        })
    }

    /// The private key in PKCS#8 form, for storage.
    #[must_use]
    pub fn as_pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }

    /// The public side of this identity.
    #[must_use]
    pub const fn peer(&self) -> PeerId {
        self.peer
    }

    /// Signs a message.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> Signature {
        let signature = self.pair.sign(message);
        let mut bytes = [0; 64];
        bytes.copy_from_slice(signature.as_ref());
        Signature(bytes)
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

/// Draws a random value, used to tell a person's groups apart.
///
/// # Errors
///
/// Fails when the system cannot provide random numbers.
pub fn random_nonce() -> Result<[u8; 16], IdentityError> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_unspecified| IdentityError::Random)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_identity_is_the_same_person() {
        let identity = Identity::generate().unwrap();
        let loaded = Identity::from_pkcs8(identity.as_pkcs8()).unwrap();
        assert_eq!(identity.peer(), loaded.peer());
        assert!(loaded.sign(b"hello").verify(&identity.peer(), b"hello"));
    }

    #[test]
    fn signatures_bind_author_and_message() {
        let alice = Identity::generate().unwrap();
        let mallory = Identity::generate().unwrap();
        let signature = alice.sign(b"meet at eight");
        assert!(!signature.verify(&alice.peer(), b"meet at nine"));
        assert!(!signature.verify(&mallory.peer(), b"meet at eight"));
    }

    #[test]
    fn debug_output_hides_the_private_key() {
        let identity = Identity::generate().unwrap();
        assert!(!format!("{identity:?}").contains("pkcs8"));
    }
}
