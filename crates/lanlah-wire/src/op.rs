//! Signed operations: the replicated log behind every conversation.
//!
//! Each author numbers their own operations in a conversation 1, 2, 3 and so on.
//! Two peers compare the highest number they hold per author to find out exactly
//! what the other is missing, and because every operation carries its author's
//! signature, a missing one can be fetched from *any* member, not just its author.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::id::{BlobHash, ConversationId, OpId, PeerId};
use crate::identity::{Identity, Signature};

/// Longest message text, in characters.
pub const MAX_TEXT: usize = 8_000;
/// Longest group or display name, in characters.
pub const MAX_NAME: usize = 48;
/// Longest reaction, in bytes. Enough for any emoji sequence.
pub const MAX_EMOJI: usize = 64;
/// Most attachments on one message.
pub const MAX_ATTACHMENTS: usize = 10;
/// Most people in one group.
pub const MAX_MEMBERS: usize = 100;
/// Longest file name, in characters.
pub const MAX_FILE_NAME: usize = 255;
/// Largest preview of an image that is part of a message, in bytes.
pub const MAX_PREVIEW: usize = 1_024;

/// Bits of a [`Timestamp`] reserved for ordering within one millisecond.
const COUNTER_BITS: u32 = 16;

/// A hybrid logical timestamp.
///
/// It reads as wall-clock time but never runs backwards within a conversation,
/// so a reply always sorts after the message it answers even when the two
/// computers disagree about the time.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Timestamp(u64);

impl Timestamp {
    /// The current wall-clock time.
    #[must_use]
    pub fn now() -> Self {
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Self::from_millis(elapsed.as_millis() as u64)
    }

    /// The current time, or just after `latest` if the clock is behind it.
    #[must_use]
    pub fn after(latest: Self) -> Self {
        Self::now().max(Self(latest.0 + 1))
    }

    /// Builds a timestamp from milliseconds since the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis << COUNTER_BITS)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        self.0 >> COUNTER_BITS
    }

    /// The raw ordered value, for storage.
    #[must_use]
    pub const fn as_raw(self) -> u64 {
        self.0
    }

    /// Rebuilds a timestamp from [`Timestamp::as_raw`].
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Time elapsed since `earlier`, or zero.
    #[must_use]
    pub const fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.as_millis().saturating_sub(earlier.as_millis()))
    }
}

/// The small version of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Miniature {
    /// Hash of its content.
    pub hash: BlobHash,
    /// Size in bytes.
    pub size: u32,
}

/// What can be shown of a picture before it has arrived. It is what the `preview` of an
/// [image](Media::Image) contains.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glimpse {
    /// Its colours, as a [ThumbHash](https://evanw.github.io/thumbhash/).
    #[serde(with = "serde_bytes")]
    pub blur: Vec<u8>,
    /// A small version, which is fetched on its own.
    pub miniature: Option<Miniature>,
    /// Whether it moves.
    pub is_animated: bool,
}

impl Glimpse {
    /// Writes it down.
    ///
    /// # Panics
    ///
    /// Never in practice: it is plain data.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        postcard::to_stdvec(self).expect("a glimpse is plain data")
    }

    /// Reads it. Whatever cannot be read shows nothing.
    #[must_use]
    pub fn decode(preview: &[u8]) -> Self {
        postcard::from_bytes(preview).unwrap_or_default()
    }
}

/// What kind of file an attachment is, with enough detail to lay it out before
/// its content has arrived. New variants are only ever added at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    /// Any file without a preview.
    File,
    /// A still or animated image.
    Image {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// An encoded [`Glimpse`], possibly empty.
        #[serde(with = "serde_bytes")]
        preview: Vec<u8>,
    },
    /// Recorded sound.
    Audio {
        /// Length in milliseconds.
        duration_ms: u32,
    },
    /// A folder with everything in it.
    Folder {
        /// Number of files, including those in folders inside.
        files: u32,
    },
}

/// A file offered with a message. The content is fetched separately, by hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// Hash of the content. For a folder, that of its [listing](crate::file::Listing).
    pub hash: BlobHash,
    /// File name as shown to people.
    pub name: String,
    /// Size in bytes. For a folder, that of all files in it.
    pub size: u64,
    /// Kind of content.
    pub media: Media,
}

/// The content of a chat message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Text, in the lightweight markup described in the user guide.
    pub text: String,
    /// The message this one answers.
    pub reply_to: Option<OpId>,
    /// Files sent along.
    pub attachments: Vec<Attachment>,
}

/// What an operation does. New variants are only ever added at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Body {
    /// Starts a group. Its author becomes the owner.
    GroupCreated {
        /// Random value that, together with the author, determines the group's
        /// identifier. Nobody else can create an operation for the same group.
        nonce: [u8; 16],
        /// Name of the group.
        name: String,
        /// Emoji shown as the group picture, possibly empty.
        emblem: String,
        /// Initial members besides the author.
        members: Vec<PeerId>,
    },
    /// Changes how a group looks.
    GroupChanged {
        /// New name, if it changed.
        name: Option<String>,
        /// New emblem, if it changed.
        emblem: Option<String>,
    },
    /// Brings people into a group.
    MembersAdded {
        /// The people added.
        peers: Vec<PeerId>,
    },
    /// Removes someone, or records that the author left.
    MemberRemoved {
        /// The person who is no longer a member.
        peer: PeerId,
    },
    /// Says something.
    Posted(Message),
    /// Replaces the text of the author's own message.
    Edited {
        /// The message to change.
        target: OpId,
        /// Its new text.
        text: String,
    },
    /// Removes a message for everyone.
    Deleted {
        /// The message to remove.
        target: OpId,
    },
    /// Adds or withdraws a reaction.
    Reacted {
        /// The message reacted to.
        target: OpId,
        /// The emoji.
        emoji: String,
        /// `true` to add, `false` to withdraw.
        on: bool,
    },
    /// Pins or unpins a message.
    Pinned {
        /// The message.
        target: OpId,
        /// `true` to pin, `false` to unpin.
        on: bool,
    },
    /// The author called the other person of a direct conversation. Written when
    /// the call is over.
    Called {
        /// How long they talked in seconds, or `None` when nobody answered.
        seconds: Option<u32>,
    },
}

impl Body {
    /// The message this operation modifies, if any.
    #[must_use]
    pub const fn target(&self) -> Option<OpId> {
        match self {
            Self::Edited { target, .. }
            | Self::Deleted { target }
            | Self::Reacted { target, .. }
            | Self::Pinned { target, .. } => Some(*target),
            Self::GroupCreated { .. }
            | Self::GroupChanged { .. }
            | Self::MembersAdded { .. }
            | Self::MemberRemoved { .. }
            | Self::Posted(_)
            | Self::Called { .. } => None,
        }
    }

    fn is_within_limits(&self) -> bool {
        let text = |value: &str, limit: usize| value.chars().nth(limit).is_none();
        let name = |value: &str| !value.trim().is_empty() && text(value, MAX_NAME);
        match self {
            Self::GroupCreated {
                name: title,
                emblem,
                members,
                ..
            } => name(title) && emblem.len() <= MAX_EMOJI && members.len() < MAX_MEMBERS,
            Self::GroupChanged {
                name: title,
                emblem,
            } => {
                title.as_deref().is_none_or(name)
                    && emblem.as_ref().is_none_or(|e| e.len() <= MAX_EMOJI)
            }
            Self::MembersAdded { peers } => !peers.is_empty() && peers.len() < MAX_MEMBERS,
            Self::Posted(message) => {
                let has_content =
                    !message.text.trim().is_empty() || !message.attachments.is_empty();
                has_content
                    && text(&message.text, MAX_TEXT)
                    && message.attachments.len() <= MAX_ATTACHMENTS
                    && message.attachments.iter().all(|file| {
                        !file.name.is_empty()
                            && text(&file.name, MAX_FILE_NAME)
                            && match &file.media {
                                Media::Image { preview, .. } => preview.len() <= MAX_PREVIEW,
                                Media::File | Media::Audio { .. } | Media::Folder { .. } => true,
                            }
                    })
            }
            Self::Edited { text: new, .. } => !new.trim().is_empty() && text(new, MAX_TEXT),
            Self::Reacted { emoji, .. } => !emoji.is_empty() && emoji.len() <= MAX_EMOJI,
            Self::MemberRemoved { .. }
            | Self::Deleted { .. }
            | Self::Pinned { .. }
            | Self::Called { .. } => true,
        }
    }
}

/// Where an operation belongs in its conversation's log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// The conversation.
    pub conversation: ConversationId,
    /// Who wrote it.
    pub author: PeerId,
    /// Position in the author's own sequence, starting at 1.
    pub seq: u64,
    /// When it was written.
    pub time: Timestamp,
}

/// An operation was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpError {
    /// The bytes do not decode.
    #[error("the operation is malformed")]
    Malformed,
    /// The author did not sign these bytes.
    #[error("the signature does not match the author")]
    BadSignature,
    /// A field exceeds the protocol limits.
    #[error("the operation exceeds the protocol limits")]
    OutOfLimits,
}

/// An encoded operation with its author's signature, as stored and sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedOp {
    encoded: Bytes,
    signature: Signature,
}

impl fmt::Debug for SignedOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SignedOp")
            .field(&OpId::of(&self.encoded))
            .finish()
    }
}

impl SignedOp {
    /// Bytes the operation occupies in a message, rounded up.
    #[must_use]
    pub fn size(&self) -> usize {
        self.encoded.len() + 80
    }

    /// Checks limits and signature, and decodes the operation.
    ///
    /// # Errors
    ///
    /// Fails when the operation is damaged, forged or oversized.
    pub fn verify(self) -> Result<Op, OpError> {
        let (header, rest) = postcard::take_from_bytes::<Header>(&self.encoded)
            .map_err(|_rejected| OpError::Malformed)?;
        if !self.signature.verify(&header.author, &self.encoded) {
            return Err(OpError::BadSignature);
        }
        Self::open(header, rest, &self)
    }

    /// Decodes an operation that was verified before it was stored.
    ///
    /// # Errors
    ///
    /// Fails when the stored bytes are damaged.
    pub fn trust(self) -> Result<Op, OpError> {
        let (header, rest) = postcard::take_from_bytes::<Header>(&self.encoded)
            .map_err(|_rejected| OpError::Malformed)?;
        Self::open(header, rest, &self)
    }

    fn open(header: Header, rest: &[u8], signed: &Self) -> Result<Op, OpError> {
        // A body from a newer version decodes to `None`. It is kept and passed
        // on, so members who can read it still receive it.
        let body = postcard::from_bytes::<Body>(rest).ok();
        if header.seq == 0 || body.as_ref().is_some_and(|body| !body.is_within_limits()) {
            return Err(OpError::OutOfLimits);
        }
        Ok(Op {
            id: OpId::of(&signed.encoded),
            header,
            body,
            signed: signed.clone(),
        })
    }
}

/// A decoded operation whose signature has been checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Op {
    id: OpId,
    header: Header,
    body: Option<Body>,
    signed: SignedOp,
}

impl Op {
    /// Creates and signs an operation.
    ///
    /// # Errors
    ///
    /// Fails when the body exceeds the protocol limits.
    ///
    /// # Panics
    ///
    /// Panics when the header names a different author than `identity`.
    pub fn sign(header: Header, body: Body, identity: &Identity) -> Result<Self, OpError> {
        assert_eq!(
            header.author,
            identity.peer(),
            "operations are signed by their author"
        );
        if header.seq == 0 || !body.is_within_limits() {
            return Err(OpError::OutOfLimits);
        }
        let encoded: Bytes = postcard::to_stdvec(&(&header, &body))
            .map_err(|_rejected| OpError::Malformed)?
            .into();
        let signature = identity.sign(&encoded);
        Ok(Self {
            id: OpId::of(&encoded),
            header,
            body: Some(body),
            signed: SignedOp { encoded, signature },
        })
    }

    /// Content-derived identifier.
    #[must_use]
    pub const fn id(&self) -> OpId {
        self.id
    }

    /// Position in the log.
    #[must_use]
    pub const fn header(&self) -> &Header {
        &self.header
    }

    /// What it does, or `None` if it comes from a newer version of LANlah.
    #[must_use]
    pub const fn body(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    /// The form to store and send.
    #[must_use]
    pub const fn signed(&self) -> &SignedOp {
        &self.signed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(identity: &Identity, seq: u64) -> Header {
        Header {
            conversation: ConversationId::from_bytes([9; 16]),
            author: identity.peer(),
            seq,
            time: Timestamp::now(),
        }
    }

    fn message(text: &str) -> Body {
        Body::Posted(Message {
            text: text.into(),
            ..Message::default()
        })
    }

    #[test]
    fn signed_operation_round_trips() {
        let identity = Identity::generate().unwrap();
        let op = Op::sign(header(&identity, 1), message("مرحبا 👋"), &identity).unwrap();
        let wire = postcard::to_stdvec(op.signed()).unwrap();
        let received: SignedOp = postcard::from_bytes(&wire).unwrap();
        assert_eq!(received.verify().unwrap(), op);
    }

    #[test]
    fn tampering_is_detected() {
        let identity = Identity::generate().unwrap();
        let op = Op::sign(header(&identity, 1), message("pay 10"), &identity).unwrap();
        let mut forged = op.signed().encoded.to_vec();
        let last = forged.len() - 3;
        forged[last] ^= 1;
        let forged = SignedOp {
            encoded: forged.into(),
            signature: op.signed().signature,
        };
        assert!(matches!(
            forged.verify(),
            Err(OpError::BadSignature | OpError::Malformed)
        ));
    }

    #[test]
    fn operations_from_the_future_are_kept_but_opaque() {
        let identity = Identity::generate().unwrap();
        let mut encoded = postcard::to_stdvec(&header(&identity, 1)).unwrap();
        encoded.extend_from_slice(&[200, 1, 42]);
        let signature = identity.sign(&encoded);
        let op = SignedOp {
            encoded: encoded.into(),
            signature,
        }
        .verify()
        .unwrap();
        assert_eq!(op.body(), None);
    }

    #[test]
    fn limits_apply_to_local_and_remote_operations() {
        let identity = Identity::generate().unwrap();
        let long = "x".repeat(MAX_TEXT + 1);
        for body in [message(""), message("   "), message(&long)] {
            assert_eq!(
                Op::sign(header(&identity, 1), body, &identity).unwrap_err(),
                OpError::OutOfLimits
            );
        }
        Op::sign(
            header(&identity, 1),
            message(&"ع".repeat(MAX_TEXT)),
            &identity,
        )
        .unwrap();
    }

    #[test]
    fn glimpses_fit_into_a_message() {
        let glimpse = Glimpse {
            blur: vec![7; 25],
            miniature: Some(Miniature {
                hash: BlobHash::of(b"small"),
                size: 90_000,
            }),
            is_animated: true,
        };
        let preview = glimpse.encode();
        assert!(preview.len() < MAX_PREVIEW / 8, "{} bytes", preview.len());
        assert_eq!(Glimpse::decode(&preview), glimpse);
        assert_eq!(Glimpse::decode(&[]), Glimpse::default());
        assert_eq!(Glimpse::decode(&[200, 1]), Glimpse::default());
    }

    #[test]
    fn time_never_runs_backwards() {
        let ahead = Timestamp::from_millis(Timestamp::now().as_millis() + 60_000);
        assert!(Timestamp::after(ahead) > ahead);
        assert_eq!(Timestamp::from_millis(1_234).as_millis(), 1_234);
    }
}
