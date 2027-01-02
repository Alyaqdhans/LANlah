//! Signed operations: the replicated log behind every conversation.
//!
//! Each author numbers their own operations in a conversation 1, 2, 3 and so on.
//! Two peers compare the highest number they hold per author to find out exactly
//! what the other is missing, and because every operation carries its author's
//! signature, a missing one can be fetched from *any* member, not just its author.
//!
//! Every operation also names the ones before it, see [`Links`]. So nobody can change
//! the past, not even their own, once somebody else has built on it.

use std::fmt;
use std::ops::Range;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::card::{Card, MAX_MOVE};
use crate::file::BEHIND;
use crate::id::{BlobHash, ConversationId, OpId, PeerId, Stub};
use crate::identity::{Identity, Signature};
use crate::order::{MAX_ORDERS, Order};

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
/// Largest [trailer](Playbill::trailer) of a film, in bytes.
pub const MAX_TRAILER: u32 = 4 * 1024 * 1024;
/// Most operations by others that one names. There is seldom more than one that nobody
/// else has named, and what does not fit is named by the next.
pub const MAX_SEEN: usize = 12;
/// Most authors of whom an operation says how far they are known.
pub const MAX_KNOWN: usize = 256;
/// How long members can vote on a proposal.
pub const VOTING: Duration = Duration::from_hours(72);
/// Longest time messages can be kept for, in days, other than for ever.
pub const MAX_DAYS: u32 = 36_500;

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

    /// This time, or just after `latest` if that is not earlier.
    #[must_use]
    pub fn after(self, latest: Self) -> Self {
        self.max(Self(latest.0 + 1))
    }

    /// This time and so many milliseconds.
    #[must_use]
    pub const fn shifted(self, millis: i64) -> Self {
        Self::from_millis(self.as_millis().saturating_add_signed(millis))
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

/// What can be shown of a picture before it has arrived. It is what the `preview` of an
/// [image](Media::Image) contains.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glimpse {
    /// Its colours, as a [ThumbHash](https://evanw.github.io/thumbhash/).
    #[serde(with = "serde_bytes")]
    pub blur: Vec<u8>,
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
    /// Whether only those get it who are there when it is sent. Everybody else has to ask its
    /// sender. That keeps large files from being kept by everybody.
    ///
    /// It stands [behind the message](Extra), so versions before 0.5.0 can still read that.
    #[serde(skip)]
    pub is_once: bool,
    /// What is known about it if it is a film. It stands [behind the message](Extra) as well, so
    /// versions before 1.1.0 show a file.
    #[serde(skip)]
    pub film: Option<Playbill>,
}

/// What is known about a film before any of it has arrived. Nothing of that has to be right: it is
/// only what its sender says, and everybody finds out when they watch it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playbill {
    /// How long it is, in milliseconds, or 0 if nobody knows.
    pub length: u64,
    /// What everybody sees of it, in pixels from left to right.
    pub width: u32,
    /// The same from top to bottom.
    pub height: u32,
    /// An encoded [`Glimpse`], possibly empty.
    #[serde(with = "serde_bytes")]
    pub preview: Vec<u8>,
    /// A [small file](crate::file::Trailer) that shows what it looks like from the beginning to the
    /// end, by its hash and its size in bytes. It was sent with the message as well, [behind the
    /// film](crate::file::AttachmentId::trailer).
    pub trailer: Option<(BlobHash, u32)>,
}

impl Playbill {
    /// Whether there can be a film like that. Nobody has to believe in any other.
    #[must_use]
    pub fn is_possible(&self) -> bool {
        const LONGEST: u64 = 1000 * 60 * 60 * 24 * 100;
        const MOST: u32 = 65_536;

        let is_side = |side: u32| (1..=MOST).contains(&side);
        self.length <= LONGEST
            && is_side(self.width)
            && is_side(self.height)
            && self.preview.len() <= MAX_PREVIEW
            && self.trailer.is_none_or(|(_, size)| size <= MAX_TRAILER)
    }
}

/// What stands in front of the [`Playbill`]s of a message, behind its card. Versions before 1.1.0
/// look for a card there, and would throw away a message with one that makes no sense. So this
/// cannot be read as one: first comes what they take for a key, and then a name that is longer than
/// any message.
const PLAYBILLS: &[u8; 37] = b"LANlah films since version 1.1.0\xff\xff\xff\xff\x0f";

/// What stands between a [`Body`] and its [`Links`]. Versions before 0.5.0 skip it, and so do
/// later ones with whatever they do not know. It is left out if there is nothing in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Extra {
    /// Positions of the attachments that are only sent once.
    #[serde(with = "serde_bytes")]
    once: Vec<u8>,
    /// When the operation was written, in milliseconds since the Unix epoch, unless that is
    /// what the header says.
    date: Option<u64>,
}

impl Extra {
    fn is_empty(&self) -> bool {
        self.once.is_empty() && self.date.is_none()
    }
}

/// How much of everybody somebody has seen: the number of their newest operation, by the
/// beginning of their identifier. Whoever is missing was not known.
///
/// Whatever is about a group says that since version 0.8.0, behind its [`Extra`], even if
/// nobody else has written anything yet. When somebody loses a right, it shows which of their
/// operations were known by then. The [links](Links) say that as well, but only as long as
/// everything in between is still kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known(Vec<(Stub, u64)>);

impl Known {
    /// Notes the newest operation of everybody.
    pub fn new(newest: impl IntoIterator<Item = (PeerId, u64)>) -> Self {
        let newest = newest.into_iter().take(MAX_KNOWN);
        Self(newest.map(|(peer, seq)| (peer.stub(), seq)).collect())
    }

    /// Nobody may fill the disks of others with it.
    const fn is_absurd(&self) -> bool {
        self.0.len() > MAX_KNOWN
    }

    /// The number of the newest operation by somebody that was known, or 0.
    #[must_use]
    pub fn of(&self, peer: PeerId) -> u64 {
        let stub = peer.stub();
        let found = self.0.iter().find(|(known, _)| *known == stub);
        found.map_or(0, |(_, seq)| *seq)
    }
}

/// What an author signs together with the body of an operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// When it is written. The time in its header can be later, but not earlier.
    pub date: Timestamp,
    /// How much of everybody they have seen, if it is about a group.
    pub known: Option<Known>,
    /// What it builds on.
    pub links: Links,
}

/// Everything that stands behind the header of an operation, except for its links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// What it does.
    pub body: Body,
    /// When it was written, if that is not what the header says.
    pub date: Option<Timestamp>,
    /// How much of everybody its author had seen, if they say that.
    pub known: Option<Known>,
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
    /// What a plugin draws instead of the text. It stands behind the [`Extra`], so versions
    /// before 0.8.0 show the text.
    #[serde(skip)]
    pub card: Option<Card>,
}

impl Message {
    /// Everything that was sent with it, and the trailers of films as files of their own, each with
    /// its [position](crate::file::AttachmentId::position).
    pub fn files(&self) -> impl Iterator<Item = (u8, Attachment)> {
        let files = (0_u8..).zip(&self.attachments);
        let trailers = files.clone().filter_map(|(position, file)| {
            let (hash, size) = file.film.as_ref()?.trailer?;
            let trailer = Attachment {
                hash,
                // Nobody ever sees that.
                name: "trailer".to_owned(),
                size: size.into(),
                media: Media::File,
                is_once: false,
                film: None,
            };
            Some((position | BEHIND, trailer))
        });
        let files = files.map(|(position, file)| (position, file.clone()));
        files.chain(trailers)
    }

    /// Reads what stands behind the card. Whatever makes no sense is left out, because older
    /// versions accept the message as well.
    fn read_playbills(&mut self, data: &[u8]) {
        let Some(data) = data.strip_prefix(PLAYBILLS) else {
            return;
        };
        let Ok((films, _unknown)) = postcard::take_from_bytes::<Vec<(u8, Playbill)>>(data) else {
            return;
        };
        for (position, film) in films {
            if let Some(file) = self.attachments.get_mut(usize::from(position))
                && film.is_possible()
            {
                file.film = Some(film);
            }
        }
    }
}

/// What everybody in a group agrees on. New variants are only ever added at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Rule {
    /// For how many days messages are kept, or for ever.
    Keep(Option<u32>),
    /// How much room files that everybody keeps may take, in mebibytes.
    Room(u32),
    /// From which size on a file is only sent once, in mebibytes.
    Large(u32),
    /// Whether the last messages stay, however old they are. Since 1.1.0.
    Last(bool),
}

impl Rule {
    /// Whether two rules are about the same thing, so that the later one replaces the other.
    #[must_use]
    pub fn is_about_the_same(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    const fn is_within_limits(self) -> bool {
        match self {
            Self::Keep(None) | Self::Room(_) | Self::Last(_) => true,
            Self::Keep(Some(days)) => days > 0 && days <= MAX_DAYS,
            Self::Large(mebibytes) => mebibytes > 0,
        }
    }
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
    /// The author called the other person of a direct conversation, or was the last one in the
    /// voice of a group. Written when the call is over.
    Called {
        /// How long they talked in seconds, or `None` when nobody answered.
        seconds: Option<u32>,
    },
    /// Proposes a rule for the group. Its author agrees with it, and it holds as soon as
    /// more than half of the members do.
    Proposed {
        /// The rule.
        rule: Rule,
    },
    /// Votes on a proposal. The latest vote of a member counts.
    Voted {
        /// The proposal.
        target: OpId,
        /// Whether the author agrees.
        agrees: bool,
    },
    /// Decides something about the people in the group: all of it, or nothing if the author
    /// may not do one of these things. Since 0.8.0.
    Ordered {
        /// What is decided, one after the other.
        orders: Vec<Order>,
    },
    /// Proposes to decide something. Its author agrees with it, and it is done as soon as more
    /// than half of those agree who can vote on it. Since 0.8.0.
    Suggested {
        /// What should be decided.
        orders: Vec<Order>,
    },
    /// Does something with a message that a plugin draws, for instance ticks something on a
    /// list. Since 0.8.0.
    Moved {
        /// The message with the [`Card`].
        target: OpId,
        /// What is done. Only the plugin knows how to read that.
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
}

impl Written {
    /// Reads what is stored of an operation, see [`SignedOp::parts`].
    #[must_use]
    pub fn read(tail: &[u8]) -> Option<Self> {
        Self::split(tail).map(|(written, _rest)| written)
    }

    /// Reads what is known of an operation, and returns everything that follows the body as
    /// well.
    fn split(tail: &[u8]) -> Option<(Self, &[u8])> {
        let (mut body, rest) = postcard::take_from_bytes::<Body>(tail).ok()?;
        let extra = &rest[..Links::find(rest).map_or(rest.len(), |links| links.start)];
        let (extra, more) = postcard::take_from_bytes::<Extra>(extra).unwrap_or_default();
        if let Body::Posted(message) = &mut body {
            for position in extra.once {
                if let Some(file) = message.attachments.get_mut(usize::from(position)) {
                    file.is_once = true;
                }
            }
        }
        let mut known = None;
        if let Body::Posted(message) = &mut body {
            let (card, more) = postcard::take_from_bytes::<Card>(more)
                .map_or((None, more), |(card, more)| (Some(card), more));
            message.card = card;
            message.read_playbills(more);
        } else if let Ok((found, _unknown)) = postcard::take_from_bytes::<Known>(more) {
            known = Some(found);
        }
        let written = Self {
            body,
            date: extra.date.map(Timestamp::from_millis),
            known,
        };
        Some((written, rest))
    }
}

impl Body {
    /// Reads the body of an operation out of what is stored of it, see [`SignedOp::parts`].
    #[must_use]
    pub fn read(tail: &[u8]) -> Option<Self> {
        Written::read(tail).map(|written| written.body)
    }

    /// Writes what stands behind the body.
    fn write_extra(
        &self,
        date: Option<Timestamp>,
        known: Option<&Known>,
        encoded: &mut Vec<u8>,
    ) -> Result<(), OpError> {
        let (files, card) = match self {
            Self::Posted(message) => (message.attachments.as_slice(), message.card.as_ref()),
            _ => (&[][..], None),
        };
        let once = files.iter().enumerate().filter(|(_, file)| file.is_once);
        let extra = Extra {
            once: once.map(|(position, _)| position as u8).collect(),
            date: date.map(Timestamp::as_millis),
        };
        let mut write = |bytes: Result<Vec<u8>, postcard::Error>| {
            encoded.extend(bytes.map_err(|_rejected| OpError::Malformed)?);
            Ok(())
        };
        let films = files.iter().enumerate();
        let films =
            films.filter_map(|(position, file)| Some((position as u8, file.film.as_ref()?)));
        let films: Vec<(u8, &Playbill)> = films.collect();
        if !extra.is_empty() || known.is_some() || card.is_some() || !films.is_empty() {
            write(postcard::to_stdvec(&extra))?;
        }
        // Nothing has both of them: messages are not about the group.
        if let Some(card) = card {
            write(postcard::to_stdvec(card))?;
        } else if let Some(known) = known {
            write(postcard::to_stdvec(known))?;
        }
        if !films.is_empty() {
            write(Ok(PLAYBILLS.to_vec()))?;
            write(postcard::to_stdvec(&films))?;
        }
        Ok(())
    }

    /// The message this operation modifies, if any.
    #[must_use]
    pub const fn target(&self) -> Option<OpId> {
        match self {
            Self::Edited { target, .. }
            | Self::Deleted { target }
            | Self::Reacted { target, .. }
            | Self::Pinned { target, .. }
            | Self::Moved { target, .. }
            | Self::Voted { target, .. } => Some(*target),
            Self::GroupCreated { .. }
            | Self::GroupChanged { .. }
            | Self::MembersAdded { .. }
            | Self::MemberRemoved { .. }
            | Self::Posted(_)
            | Self::Called { .. }
            | Self::Proposed { .. }
            | Self::Ordered { .. }
            | Self::Suggested { .. } => None,
        }
    }

    /// Whether it says who is in a group and what its rules are. That is never forgotten.
    #[must_use]
    pub const fn is_about_the_group(&self) -> bool {
        matches!(
            self,
            Self::GroupCreated { .. }
                | Self::GroupChanged { .. }
                | Self::MembersAdded { .. }
                | Self::MemberRemoved { .. }
                | Self::Proposed { .. }
                | Self::Voted { .. }
                | Self::Ordered { .. }
                | Self::Suggested { .. }
        )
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
                            && file.film.as_ref().is_none_or(Playbill::is_possible)
                            && match &file.media {
                                Media::Image { preview, .. } => preview.len() <= MAX_PREVIEW,
                                Media::File | Media::Audio { .. } | Media::Folder { .. } => true,
                            }
                    })
                    && message.card.as_ref().is_none_or(Card::is_within_limits)
            }
            Self::Moved { data, .. } => data.len() <= MAX_MOVE,
            Self::Edited { text: new, .. } => !new.trim().is_empty() && text(new, MAX_TEXT),
            Self::Reacted { emoji, .. } => !emoji.is_empty() && emoji.len() <= MAX_EMOJI,
            Self::Proposed { rule } => rule.is_within_limits(),
            Self::Ordered { orders } => {
                let is_fine = |order: &Order| !order.needs_vote() && order.is_within_limits();
                (1..=MAX_ORDERS).contains(&orders.len()) && orders.iter().all(is_fine)
            }
            Self::Suggested { orders } => {
                let is_fine = |order: &Order| !order.is_passing() && order.is_within_limits();
                (1..=MAX_ORDERS).contains(&orders.len()) && orders.iter().all(is_fine)
            }
            Self::MemberRemoved { .. }
            | Self::Deleted { .. }
            | Self::Pinned { .. }
            | Self::Called { .. }
            | Self::Voted { .. } => true,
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
    /// Where it stands in the conversation, which is behind everything that its author had
    /// seen. Usually that is when it was written. See [`Op::date`].
    pub time: Timestamp,
}

/// How an operation is tied to those before it.
///
/// Its author signs this together with everything else. Whoever changes something in the
/// past, leaves it out or slips something in would have to change all operations that build
/// on it, and those are signed by others. It is what holds a blockchain together, without
/// anybody having to prove any work.
///
/// Versions before 0.4.0 do not have it. They ignore it, because it follows the part that
/// they read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Links {
    /// The operation by the same author with the number before.
    pub previous: Option<OpId>,
    /// The newest operations by others that the author had seen, except for those that
    /// another one names already.
    pub seen: Vec<OpId>,
}

impl Links {
    /// They stand at the very end, followed by their length, so that they can also be found
    /// behind a body that is not known.
    fn write(&self, encoded: &mut Vec<u8>) -> Result<(), OpError> {
        let start = encoded.len();
        let own = postcard::to_stdvec(self).map_err(|_rejected| OpError::Malformed)?;
        encoded.extend_from_slice(&own);
        let length = encoded.len() - start;
        encoded.push(u8::try_from(length).map_err(|_too_long| OpError::OutOfLimits)?);
        Ok(())
    }

    /// Reads them from what follows the header. Versions before 0.4.0 did not write any, but
    /// what they wrote can look like it.
    #[must_use]
    pub fn read(tail: &[u8]) -> Option<Self> {
        let place = Self::find(tail)?;
        let (links, rest) = postcard::take_from_bytes::<Self>(&tail[place]).ok()?;
        (rest.is_empty() && links.seen.len() <= MAX_SEEN).then_some(links)
    }

    /// Where they are, without their length.
    fn find(tail: &[u8]) -> Option<Range<usize>> {
        let (length, before) = tail.split_last()?;
        let start = before.len().checked_sub(usize::from(*length))?;
        Some(start..before.len())
    }

    /// Everything that is named.
    pub fn all(&self) -> impl Iterator<Item = OpId> {
        self.previous.into_iter().chain(self.seen.iter().copied())
    }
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
        let (header, tail) = self.split()?;
        if !self.signature.verify(&header.author, &self.encoded) {
            return Err(OpError::BadSignature);
        }
        let tail = tail.to_vec();
        Self::open(header, &tail, self)
    }

    /// Decodes an operation that was verified before it was stored.
    ///
    /// # Errors
    ///
    /// Fails when the stored bytes are damaged.
    pub fn trust(self) -> Result<Op, OpError> {
        let (header, tail) = self.split()?;
        let tail = tail.to_vec();
        Self::open(header, &tail, self)
    }

    /// The header, and everything behind it.
    fn split(&self) -> Result<(Header, &[u8]), OpError> {
        let (header, tail) = postcard::take_from_bytes::<Header>(&self.encoded)
            .map_err(|_rejected| OpError::Malformed)?;
        // Numbers can be written in more than one way. Only one of them survives being put
        // together again, see `assemble`.
        let length = self.encoded.len() - tail.len();
        let is_usual = postcard::to_stdvec(&header).is_ok_and(|own| own == self.encoded[..length]);
        if is_usual {
            Ok((header, tail))
        } else {
            Err(OpError::Malformed)
        }
    }

    /// Everything behind the header, and the signature. Together with the header, this is all
    /// that has to be stored.
    ///
    /// # Errors
    ///
    /// Fails when the operation is damaged.
    pub fn parts(&self) -> Result<(&[u8], &Signature), OpError> {
        let (_, tail) = self.split()?;
        Ok((tail, &self.signature))
    }

    /// Puts an operation together again from its [`parts`](Self::parts).
    ///
    /// # Errors
    ///
    /// Fails when the header cannot be encoded, which never happens.
    pub fn assemble(header: &Header, tail: &[u8], signature: Signature) -> Result<Self, OpError> {
        let mut encoded = postcard::to_stdvec(header).map_err(|_rejected| OpError::Malformed)?;
        encoded.extend_from_slice(tail);
        Ok(Self {
            encoded: encoded.into(),
            signature,
        })
    }

    fn open(header: Header, tail: &[u8], signed: Self) -> Result<Op, OpError> {
        let (written, links) = match Written::split(tail) {
            // This is where older versions stop.
            Some((written, [])) => (Some(written), None),
            Some((written, rest)) => (Some(written), Links::read(rest)),
            // A body from a newer version decodes to `None`. It is kept and passed
            // on, so members who can read it still receive it.
            None => (None, Links::read(tail)),
        };
        let (body, date, known) = match written {
            Some(written) => (Some(written.body), written.date, written.known),
            None => (None, None, None),
        };
        let is_absurd = known.as_ref().is_some_and(Known::is_absurd);
        let is_odd = |body: &Body| !body.is_within_limits();
        if header.seq == 0 || is_absurd || body.as_ref().is_some_and(is_odd) {
            return Err(OpError::OutOfLimits);
        }
        Ok(Op {
            id: OpId::of(&signed.encoded),
            header,
            date: date.filter(|date| *date < header.time),
            known,
            body,
            links,
            signed,
        })
    }
}

/// Signatures that are not worth more than one processor core.
const FEW: usize = 32;
/// Cores that check signatures at most. Something else may be running as well.
const CORES: usize = 4;

/// Checks and decodes many operations at once. That takes a while, so it is shared between
/// several processor cores.
#[must_use]
pub fn verify_all(ops: Vec<SignedOp>) -> Vec<Result<Op, OpError>> {
    if ops.len() <= FEW {
        return ops.into_iter().map(SignedOp::verify).collect();
    }
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let share = ops.len().div_ceil(cores.clamp(1, CORES));
    let check = |part: &[SignedOp]| -> Vec<Result<Op, OpError>> {
        part.iter().cloned().map(SignedOp::verify).collect()
    };
    std::thread::scope(|scope| {
        let parts = ops.chunks(share);
        let threads: Vec<_> = parts
            .map(|part| (part.len(), scope.spawn(move || check(part))))
            .collect();
        let checked = threads.into_iter().flat_map(|(count, thread)| {
            // Nothing in there panics. If it did, these would be treated like damaged ones.
            let lost = || vec![Err(OpError::Malformed); count];
            thread.join().unwrap_or_else(|_panic| lost())
        });
        checked.collect()
    })
}

/// A decoded operation whose signature has been checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Op {
    id: OpId,
    header: Header,
    /// When it was written, if that is not what the header says.
    date: Option<Timestamp>,
    known: Option<Known>,
    body: Option<Body>,
    links: Option<Links>,
    signed: SignedOp,
}

impl Op {
    /// Creates and signs an operation that is written at the time that its header says.
    ///
    /// # Errors
    ///
    /// Fails when the body exceeds the protocol limits.
    ///
    /// # Panics
    ///
    /// Panics when the header names a different author than `identity`.
    pub fn sign(
        header: Header,
        body: Body,
        links: Links,
        identity: &Identity,
    ) -> Result<Self, OpError> {
        let context = Context {
            date: header.time,
            links,
            ..Context::default()
        };
        Self::sign_in(context, header, body, identity)
    }

    /// Creates and signs an operation together with everything that belongs to it.
    ///
    /// # Errors
    ///
    /// Fails when the body exceeds the protocol limits.
    ///
    /// # Panics
    ///
    /// Panics when the header names a different author than `identity`.
    pub fn sign_in(
        context: Context,
        header: Header,
        body: Body,
        identity: &Identity,
    ) -> Result<Self, OpError> {
        assert_eq!(
            header.author,
            identity.peer(),
            "operations are signed by their author"
        );
        let Context { date, known, links } = context;
        let is_absurd = links.seen.len() > MAX_SEEN || known.as_ref().is_some_and(Known::is_absurd);
        if header.seq == 0 || is_absurd || !body.is_within_limits() {
            return Err(OpError::OutOfLimits);
        }
        let mut encoded =
            postcard::to_stdvec(&(&header, &body)).map_err(|_rejected| OpError::Malformed)?;
        // Older versions only know the header.
        let date = (date < header.time).then(|| Timestamp::from_millis(date.as_millis()));
        body.write_extra(date, known.as_ref(), &mut encoded)?;
        links.write(&mut encoded)?;
        let encoded = Bytes::from(encoded);
        let signature = identity.sign(&encoded);
        Ok(Self {
            id: OpId::of(&encoded),
            header,
            date,
            known,
            body: Some(body),
            links: Some(links),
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

    /// When it was written, as far as its author could tell.
    ///
    /// What the header says can be later, because it is always behind everything that the
    /// author had seen. If one computer in a conversation has a clock that is ahead, that is
    /// true for everything that is written after it.
    #[must_use]
    pub fn date(&self) -> Timestamp {
        self.date.unwrap_or(self.header.time)
    }

    /// How much of everybody its author had seen. Only what is about a group says that, and not
    /// before version 0.8.0.
    #[must_use]
    pub const fn known(&self) -> Option<&Known> {
        self.known.as_ref()
    }

    /// What it does, or `None` if it comes from a newer version of LANlah.
    #[must_use]
    pub const fn body(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    /// What it says about the ones before it, or `None` if it comes from a version before
    /// 0.4.0.
    #[must_use]
    pub const fn links(&self) -> Option<&Links> {
        self.links.as_ref()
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
    use crate::card::{MAX_CARD, PluginId};
    use crate::order::{Right, RoleId, Until};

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

    fn links() -> Links {
        Links {
            previous: Some(OpId::from_bytes([3; 16])),
            seen: vec![OpId::from_bytes([4; 16]); 2],
        }
    }

    /// What versions before 0.4.0 write and read.
    fn sign_like_before(header: &Header, body: &Body, identity: &Identity) -> SignedOp {
        let encoded = postcard::to_stdvec(&(header, body)).unwrap();
        let signature = identity.sign(&encoded);
        SignedOp {
            encoded: encoded.into(),
            signature,
        }
    }

    #[test]
    fn older_versions_understand_everything_but_the_links() {
        let identity = Identity::generate().unwrap();
        let header = header(&identity, 1);
        let op = Op::sign(header, message("hi"), links(), &identity).unwrap();
        // They decode the body like this and ignore what follows.
        let (_, rest) = postcard::take_from_bytes::<Header>(&op.signed().encoded).unwrap();
        assert_eq!(postcard::from_bytes::<Body>(rest).ok(), Some(message("hi")));

        let older = sign_like_before(&header, &message("hi"), &identity);
        let older = older.verify().unwrap();
        assert_eq!((older.body(), older.links()), (Some(&message("hi")), None));
        assert_eq!(op.links(), Some(&links()));
    }

    #[test]
    fn older_versions_skip_what_is_only_sent_once() {
        let identity = Identity::generate().unwrap();
        let file = |name: &str, is_once| Attachment {
            hash: BlobHash::of(name.as_bytes()),
            name: name.to_owned(),
            size: 7,
            media: Media::File,
            is_once,
            film: None,
        };
        let body = |is_once| {
            Body::Posted(Message {
                attachments: vec![file("a", false), file("b", is_once), file("c", is_once)],
                ..Message::default()
            })
        };
        for is_once in [false, true] {
            let header = header(&identity, 1);
            let op = Op::sign(header, body(is_once), links(), &identity).unwrap();
            let again = op.signed().clone().verify().unwrap();
            assert_eq!(again, op);
            assert_eq!(again.links(), Some(&links()));
            let (tail, _) = op.signed().parts().unwrap();
            assert_eq!(Body::read(tail), Some(body(is_once)));
            // This is how version 0.4 reads it.
            let (older, rest) = postcard::take_from_bytes::<Body>(tail).unwrap();
            assert_eq!(older, body(false));
            assert_eq!(Links::read(rest), Some(links()));
            // And this is what has nothing behind it.
            let older = sign_like_before(&header, &body(is_once), &identity);
            assert_eq!(older.verify().unwrap().body(), Some(&body(false)));
        }
    }

    #[test]
    fn older_versions_skip_cards() {
        let identity = Identity::generate().unwrap();
        let (now, ahead) = (Timestamp::from_millis(1_000), Timestamp::from_millis(9_000));
        let header = Header {
            time: ahead,
            ..header(&identity, 1)
        };
        let card = Card {
            plugin: PluginId {
                author: PeerId::from_bytes([5; 32]),
                name: "list".into(),
            },
            kind: "to-do".into(),
            data: b"milk\nbread".to_vec(),
        };
        let body = |card| {
            Body::Posted(Message {
                text: "- [ ] milk\n- [ ] bread".into(),
                card,
                ..Message::default()
            })
        };
        for date in [now, ahead] {
            let context = Context {
                date,
                links: links(),
                ..Context::default()
            };
            let op = Op::sign_in(context, header, body(Some(card.clone())), &identity).unwrap();
            assert_eq!(op.signed().clone().verify().unwrap(), op);
            assert_eq!((op.date(), op.links()), (date, Some(&links())));
            let (tail, _) = op.signed().parts().unwrap();
            assert_eq!(Body::read(tail), Some(body(Some(card.clone()))));
            // This is how versions before 0.8.0 read it.
            let (older, rest) = postcard::take_from_bytes::<Body>(tail).unwrap();
            assert_eq!(older, body(None));
            let (extra, _) = postcard::take_from_bytes::<Extra>(rest).unwrap();
            let said = extra.date.map_or(ahead, Timestamp::from_millis);
            assert_eq!((said, extra.once), (date, Vec::new()));
        }
        let sign = |body| Op::sign(header, body, links(), &identity).map(drop);
        let with = |change: fn(&mut Card)| {
            let mut card = card.clone();
            change(&mut card);
            sign(body(Some(card)))
        };
        assert_eq!(with(|_| {}), Ok(()));
        assert_eq!(with(|card| card.data = vec![0; MAX_CARD]), Ok(()));
        for odd in [
            with(|card| card.data = vec![0; MAX_CARD + 1]),
            with(|card| card.kind = "To do".into()),
            with(|card| card.plugin.name = "../list".into()),
        ] {
            assert_eq!(odd, Err(OpError::OutOfLimits));
        }
        let moved = |length| {
            sign(Body::Moved {
                target: OpId::from_bytes([1; 16]),
                data: vec![1; length],
            })
        };
        assert_eq!(moved(MAX_MOVE), Ok(()));
        assert_eq!(moved(MAX_MOVE + 1), Err(OpError::OutOfLimits));
    }

    #[test]
    fn older_versions_take_films_for_files() {
        let identity = Identity::generate().unwrap();
        let header = header(&identity, 1);
        let film = Playbill {
            length: 95_000,
            width: 1920,
            height: 1080,
            preview: vec![7; 28],
            trailer: Some((BlobHash::of(b"trailer"), 90_000)),
        };
        let file = |name: &str, film: Option<&Playbill>| Attachment {
            hash: BlobHash::of(name.as_bytes()),
            name: name.to_owned(),
            size: 5_000_000,
            media: Media::File,
            is_once: false,
            film: film.cloned(),
        };
        let card = Card {
            plugin: PluginId {
                author: PeerId::from_bytes([5; 32]),
                name: "list".into(),
            },
            kind: "to-do".into(),
            data: b"milk".to_vec(),
        };
        let body = |film: Option<&Playbill>, card: Option<&Card>| {
            Body::Posted(Message {
                text: "look".into(),
                attachments: vec![file("notes.txt", None), file("holiday.mp4", film)],
                card: card.cloned(),
                ..Message::default()
            })
        };
        for card in [None, Some(&card)] {
            let op = Op::sign(header, body(Some(&film), card), links(), &identity).unwrap();
            assert_eq!(op.signed().clone().verify().unwrap(), op);
            assert_eq!(op.links(), Some(&links()));
            let (tail, _) = op.signed().parts().unwrap();
            assert_eq!(Body::read(tail), Some(body(Some(&film), card)));
            // This is how versions from 0.8.0 to 1.0.3 read it. What they take for a card has to be
            // none, because they would not accept the message with an impossible one.
            let (older, rest) = postcard::take_from_bytes::<Body>(tail).unwrap();
            assert_eq!(older, body(None, None));
            let rest = &rest[..Links::find(rest).unwrap().start];
            let (_, more) = postcard::take_from_bytes::<Extra>(rest).unwrap();
            let found = postcard::take_from_bytes::<Card>(more).ok();
            assert_eq!(found.map(|(card, _)| card).as_ref(), card);
        }

        // The trailer is a file of its own, which has nothing to do with how many others there are.
        let Body::Posted(message) = body(Some(&film), None) else {
            unreachable!()
        };
        let files: Vec<_> = message.files().collect();
        let positions: Vec<u8> = files.iter().map(|(position, _)| *position).collect();
        assert_eq!(positions, [0, 1, 129]);
        assert_eq!(files[2].1.hash, BlobHash::of(b"trailer"));
        assert_eq!(files[2].1.size, 90_000);

        // Nobody can send a film that cannot be, and if somebody does so anyway, it is a file.
        let odd = Playbill {
            width: 0,
            ..film.clone()
        };
        let signed = Op::sign(header, body(Some(&odd), None), links(), &identity);
        assert_eq!(signed.map(drop), Err(OpError::OutOfLimits));
        let mut message = Message {
            attachments: vec![file("holiday.mp4", None)],
            ..Message::default()
        };
        let read = |message: &mut Message, films: &[(u8, Playbill)]| {
            let films = postcard::to_stdvec(films).unwrap();
            message.read_playbills(&[&PLAYBILLS[..], &films].concat());
            message.attachments[0].film.clone()
        };
        assert_eq!(read(&mut message, &[(0, odd), (9, film.clone())]), None);
        message.read_playbills(b"something else");
        message.read_playbills(PLAYBILLS);
        assert_eq!(message.attachments[0].film, None);
        assert_eq!(read(&mut message, &[(0, film.clone())]), Some(film));
    }

    #[test]
    fn older_versions_skip_the_date() {
        let identity = Identity::generate().unwrap();
        let (now, ahead) = (Timestamp::from_millis(1_000), Timestamp::from_millis(9_000));
        let header = Header {
            time: ahead,
            ..header(&identity, 1)
        };
        let sign_at = |date, body| {
            let context = Context {
                date,
                links: links(),
                ..Context::default()
            };
            Op::sign_in(context, header, body, &identity).unwrap()
        };
        let bodies = [message("hi"), Body::Called { seconds: Some(7) }];
        for body in bodies {
            let op = sign_at(now, body.clone());
            assert_eq!((op.date(), op.header().time), (now, ahead));
            assert_eq!(op.signed().clone().verify().unwrap(), op);
            let (tail, _) = op.signed().parts().unwrap();
            let (older, rest) = postcard::take_from_bytes::<Body>(tail).unwrap();
            assert_eq!((older, Links::read(rest)), (body.clone(), Some(links())));

            // If there is nothing special about it, it is as before.
            let usual = Op::sign(header, body.clone(), links(), &identity).unwrap();
            assert_eq!(usual.date(), ahead);
            assert!(usual.signed().size() < op.signed().size());
            let late = sign_at(Timestamp::from_millis(10_000), body);
            assert_eq!(late, usual);
        }
    }

    #[test]
    fn older_versions_skip_what_was_known() {
        let identity = Identity::generate().unwrap();
        let (now, ahead) = (Timestamp::from_millis(1_000), Timestamp::from_millis(9_000));
        let header = Header {
            time: ahead,
            ..header(&identity, 1)
        };
        let peer = |number| PeerId::from_bytes([number; 32]);
        let known = Known::new([(peer(1), 7), (peer(2), 300)]);
        assert_eq!([1, 2, 3].map(|number| known.of(peer(number))), [7, 300, 0]);
        let body = Body::MemberRemoved { peer: peer(1) };
        // To know nobody is something else than not to say anything about that.
        for (date, known) in [
            (now, known.clone()),
            (ahead, known),
            (ahead, Known::default()),
        ] {
            let known = Some(known);
            let context = Context {
                date,
                known: known.clone(),
                links: links(),
            };
            let op = Op::sign_in(context, header, body.clone(), &identity).unwrap();
            assert_eq!((op.date(), op.known()), (date, known.as_ref()));
            assert_eq!(op.signed().clone().verify().unwrap(), op);
            let (tail, _) = op.signed().parts().unwrap();
            let written = Written::read(tail).unwrap();
            assert_eq!((written.body, written.known), (body.clone(), known.clone()));
            // This is how versions from 0.5 to 0.7 read it.
            let (older, rest) = postcard::take_from_bytes::<Body>(tail).unwrap();
            let (extra, _) = postcard::take_from_bytes::<Extra>(rest).unwrap();
            assert_eq!(older, body);
            let said = extra.date.map_or(ahead, Timestamp::from_millis);
            assert_eq!((said, extra.once), (date, Vec::new()));
            assert_eq!(Links::read(rest), Some(links()));
        }
        let older = Op::sign(header, body, links(), &identity).unwrap();
        assert_eq!(older.signed().clone().verify().unwrap().known(), None);
        let many = (0..=255_u8).flat_map(|a| [(peer(a), 1), (peer(a), 2)]);
        assert_eq!(Known::new(many).0.len(), MAX_KNOWN);
    }

    #[test]
    fn orders_belong_where_they_make_sense() {
        let identity = Identity::generate().unwrap();
        let sign = |body| Op::sign(header(&identity, 1), body, links(), &identity).map(drop);
        let peer = identity.peer();
        let give = Order::Give {
            peer,
            role: RoleId::ADMIN,
        };
        let listen = Order::Except {
            peer,
            rights: Right::Speak.into(),
            is_allowed: Some(false),
            until: Until::Voice,
        };
        let ordered = |orders| sign(Body::Ordered { orders });
        let suggested = |orders| sign(Body::Suggested { orders });
        assert_eq!(ordered(vec![give.clone(), listen.clone()]), Ok(()));
        assert_eq!(suggested(vec![give.clone(), Order::Remove(peer)]), Ok(()));
        // Nobody removes somebody like that alone, and no vote is as short as a voice.
        for refused in [
            ordered(vec![give.clone(), Order::Remove(peer)]),
            suggested(vec![listen]),
            ordered(Vec::new()),
            suggested(Vec::new()),
            ordered(vec![give; MAX_ORDERS + 1]),
        ] {
            assert_eq!(refused, Err(OpError::OutOfLimits));
        }
    }

    #[test]
    fn links_are_found_behind_a_body_from_the_future() {
        let identity = Identity::generate().unwrap();
        let mut encoded = postcard::to_stdvec(&header(&identity, 1)).unwrap();
        encoded.extend_from_slice(&[200, 1, 42, 7, 7]);
        links().write(&mut encoded).unwrap();
        let signature = identity.sign(&encoded);
        let op = SignedOp {
            encoded: encoded.into(),
            signature,
        };
        let op = op.verify().unwrap();
        assert_eq!((op.body(), op.links()), (None, Some(&links())));
    }

    #[test]
    fn operations_can_be_taken_apart() {
        let identity = Identity::generate().unwrap();
        let op = Op::sign(header(&identity, 300), message("سلام"), links(), &identity).unwrap();
        let (tail, signature) = op.signed().parts().unwrap();
        let again = SignedOp::assemble(op.header(), tail, *signature).unwrap();
        assert_eq!(again.verify().unwrap(), op);

        // The number 1 in two bytes instead of one would not survive that.
        let header = header(&identity, 1);
        let start = postcard::to_stdvec(&(header.conversation, header.author)).unwrap();
        let mut odd = start.clone();
        odd.extend_from_slice(&[0x81, 0]);
        odd.extend_from_slice(&postcard::to_stdvec(&(header.time, message("x"))).unwrap());
        let signature = identity.sign(&odd);
        let odd = SignedOp {
            encoded: odd.into(),
            signature,
        };
        assert_eq!(odd.verify().unwrap_err(), OpError::Malformed);
    }

    #[test]
    fn many_are_checked_in_order() {
        let identity = Identity::generate().unwrap();
        let ops: Vec<Op> = (1..=100)
            .map(|seq| {
                let text = message(&seq.to_string());
                Op::sign(header(&identity, seq), text, links(), &identity).unwrap()
            })
            .collect();
        let mut signed: Vec<SignedOp> = ops.iter().map(|op| op.signed().clone()).collect();
        signed[70].signature = signed[71].signature;
        let checked = verify_all(signed);
        assert_eq!(checked.len(), 100);
        for (number, (checked, op)) in checked.iter().zip(&ops).enumerate() {
            if number == 70 {
                assert_eq!(checked, &Err(OpError::BadSignature));
            } else {
                assert_eq!(checked.as_ref(), Ok(op));
            }
        }
    }

    #[test]
    fn there_is_always_room_for_the_links() {
        let most = Links {
            previous: Some(OpId::from_bytes([255; 16])),
            seen: vec![OpId::from_bytes([255; 16]); MAX_SEEN],
        };
        let mut encoded = Vec::new();
        most.write(&mut encoded).unwrap();
        assert_eq!(Links::read(&encoded), Some(most));
        for nonsense in [&[][..], &[0], &[9], &[1, 1, 200], &[0, 200, 2]] {
            assert_eq!(Links::read(nonsense), None, "{nonsense:?}");
        }
    }

    #[test]
    fn signed_operation_round_trips() {
        let identity = Identity::generate().unwrap();
        let op = Op::sign(
            header(&identity, 1),
            message("مرحبا 👋"),
            links(),
            &identity,
        )
        .unwrap();
        let wire = postcard::to_stdvec(op.signed()).unwrap();
        let received: SignedOp = postcard::from_bytes(&wire).unwrap();
        assert_eq!(received.verify().unwrap(), op);
    }

    #[test]
    fn tampering_is_detected() {
        let identity = Identity::generate().unwrap();
        let op = Op::sign(header(&identity, 1), message("pay 10"), links(), &identity).unwrap();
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
                Op::sign(header(&identity, 1), body, links(), &identity).unwrap_err(),
                OpError::OutOfLimits
            );
        }
        Op::sign(
            header(&identity, 1),
            message(&"ع".repeat(MAX_TEXT)),
            links(),
            &identity,
        )
        .unwrap();
    }

    #[test]
    fn glimpses_fit_into_a_message() {
        let glimpse = Glimpse { blur: vec![7; 25] };
        let preview = glimpse.encode();
        assert!(preview.len() < MAX_PREVIEW / 8, "{} bytes", preview.len());
        assert_eq!(Glimpse::decode(&preview), glimpse);
        assert_eq!(Glimpse::decode(&[]), Glimpse::default());
        assert_eq!(Glimpse::decode(&[200, 1]), Glimpse::default());
    }

    #[test]
    fn time_never_runs_backwards() {
        let now = Timestamp::now();
        let (ahead, behind) = (now.shifted(60_000), now.shifted(-60_000));
        assert!(now.after(ahead) > ahead);
        assert_eq!(
            (now.after(ahead).since(ahead), now.after(behind)),
            (Duration::ZERO, now)
        );
        assert_eq!(Timestamp::from_millis(1_234).as_millis(), 1_234);
        assert_eq!(Timestamp::from_millis(5).shifted(-9), Timestamp::default());
    }
}
