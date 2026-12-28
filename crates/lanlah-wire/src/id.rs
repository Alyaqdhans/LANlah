//! Identifiers used across the protocol.

use std::fmt;
use std::str::FromStr;

use data_encoding::{BASE32_NOPAD, HEXLOWER};
use serde::{Deserialize, Serialize};

/// The text given for an identifier is malformed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("malformed identifier")]
pub struct ParseIdError;

macro_rules! identifier {
    ($(#[$meta:meta])* $name:ident, $len:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name([u8; $len]);

        impl $name {
            /// Wraps raw bytes.
            #[must_use]
            pub const fn from_bytes(bytes: [u8; $len]) -> Self {
                Self(bytes)
            }

            /// Returns the raw bytes.
            #[must_use]
            pub const fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }

            /// Reads an identifier from a slice of exactly the right length.
            #[must_use]
            pub fn from_slice(bytes: &[u8]) -> Option<Self> {
                bytes.try_into().ok().map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&BASE32_NOPAD.encode(&self.0).to_ascii_lowercase())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let text = self.to_string();
                write!(f, "{}({})", stringify!($name), &text[..8])
            }
        }

        impl FromStr for $name {
            type Err = ParseIdError;

            fn from_str(text: &str) -> Result<Self, ParseIdError> {
                BASE32_NOPAD
                    .decode(text.trim().to_ascii_uppercase().as_bytes())
                    .ok()
                    .and_then(|bytes| Self::from_slice(&bytes))
                    .ok_or(ParseIdError)
            }
        }
    };
}

identifier!(
    /// A person, identified by their Ed25519 public key.
    PeerId,
    32
);
identifier!(
    /// A chat group or a direct conversation between two people.
    ConversationId,
    16
);
identifier!(
    /// A signed operation in a conversation log, identified by its content.
    OpId,
    16
);
identifier!(
    /// A file or image, identified by the BLAKE3 hash of its content.
    BlobHash,
    32
);
identifier!(
    /// The hash of a part of a file. Together with the others, it leads to the hash of
    /// the whole, see [`file`](crate::file).
    PartHash,
    32
);

identifier!(
    /// The beginning of a [`PeerId`]. That is enough to tell those apart who take part in the
    /// same thing, and takes less room.
    Stub,
    8
);

impl PeerId {
    /// The beginning of it.
    #[must_use]
    pub fn stub(&self) -> Stub {
        Stub(std::array::from_fn(|place| self.0[place]))
    }

    /// A short, human-comparable form such as `k3fa-9q2m`.
    ///
    /// It is meant for telling two people with the same name apart, not for
    /// authentication.
    #[must_use]
    pub fn short(&self) -> String {
        let text = self.to_string();
        format!("{}-{}", &text[..4], &text[4..8])
    }
}

impl ConversationId {
    /// The conversation between exactly two people.
    ///
    /// Both sides compute the same value, so a direct conversation never has to
    /// be negotiated.
    #[must_use]
    pub fn direct(a: PeerId, b: PeerId) -> Self {
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        let mut hasher = blake3::Hasher::new_derive_key("lanlah 2026 direct conversation");
        hasher.update(low.as_bytes());
        hasher.update(high.as_bytes());
        let mut id = [0; 16];
        hasher.finalize_xof().fill(&mut id);
        Self(id)
    }
}

impl ConversationId {
    /// The group started by `owner` with a random `nonce`.
    ///
    /// Deriving the identifier from its owner means nobody can claim to have
    /// created someone else's group.
    #[must_use]
    pub fn group(owner: PeerId, nonce: &[u8; 16]) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key("lanlah 2026 group conversation");
        hasher.update(owner.as_bytes());
        hasher.update(nonce);
        let mut id = [0; 16];
        hasher.finalize_xof().fill(&mut id);
        Self(id)
    }
}

impl OpId {
    /// Derives the identifier of an operation from its encoded bytes.
    #[must_use]
    pub fn of(encoded: &[u8]) -> Self {
        let mut id = [0; 16];
        blake3::Hasher::new()
            .update(encoded)
            .finalize_xof()
            .fill(&mut id);
        Self(id)
    }
}

impl BlobHash {
    /// Hashes content that is already in memory.
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        Self(*blake3::hash(content).as_bytes())
    }

    /// The same digits that programs such as `b3sum` print.
    #[must_use]
    pub fn digits(&self) -> String {
        HEXLOWER.encode(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_look_like_those_of_other_programs() {
        // What the authors of BLAKE3 say about nothing at all.
        let digits = BlobHash::of(&[]).digits();
        assert_eq!(
            digits,
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
    }

    #[test]
    fn text_form_round_trips() {
        let peer = PeerId::from_bytes([7; 32]);
        assert_eq!(peer.to_string().parse(), Ok(peer));
        assert_eq!("nonsense!".parse::<PeerId>(), Err(ParseIdError));
    }

    #[test]
    fn direct_conversation_is_symmetric() {
        let a = PeerId::from_bytes([1; 32]);
        let b = PeerId::from_bytes([2; 32]);
        let c = PeerId::from_bytes([3; 32]);
        assert_eq!(ConversationId::direct(a, b), ConversationId::direct(b, a));
        assert_ne!(ConversationId::direct(a, b), ConversationId::direct(a, c));
    }
}
