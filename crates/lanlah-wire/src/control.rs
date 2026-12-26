//! Messages exchanged on the control stream of a connection.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::file::{AttachmentId, Held};
use crate::id::{BlobHash, ConversationId, PeerId};
use crate::op::{MAX_NAME, SignedOp, Timestamp};
use crate::show::Codecs;

/// Longest "about me" text and status note, in characters.
pub const MAX_ABOUT: usize = 190;

/// How someone presents themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Display name.
    pub name: String,
    /// Free text about the person.
    pub about: String,
    /// Picture, fetched by hash.
    pub avatar: Option<BlobHash>,
}

impl Profile {
    /// Trims fields to the protocol limits so that a careless or hostile peer
    /// cannot disturb the interface.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.name = clean(&self.name, MAX_NAME);
        self.about = clean(&self.about, MAX_ABOUT);
        self
    }
}

/// Whether someone wants to be reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Availability {
    /// At the computer.
    #[default]
    Online,
    /// Away for a while.
    Idle,
    /// Does not want to be disturbed.
    Busy,
    /// Connected, but wishes to be shown as offline.
    Hidden,
}

/// Availability plus an optional note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    /// Whether the person wants to be reached.
    pub availability: Availability,
    /// Free text shown next to the name.
    pub note: String,
}

impl Presence {
    /// Trims the note to the protocol limits.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.note = clean(&self.note, MAX_ABOUT);
        self
    }
}

/// First message in both directions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// Version of the application, for display.
    pub version: String,
    /// Who is speaking.
    pub profile: Profile,
    /// Whether they want to be reached.
    pub presence: Presence,
    /// Whether others may be told where to find them.
    pub discoverable: bool,
}

/// What one side holds of a conversation: the highest sequence number per author.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holdings {
    /// The conversation.
    pub conversation: ConversationId,
    /// Highest contiguous sequence number held, per author.
    pub heads: Vec<(PeerId, u64)>,
}

/// Where a mutual contact can be reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    /// The person.
    pub peer: PeerId,
    /// Address their client currently answers on.
    pub address: SocketAddr,
}

/// How somebody takes part in the voice of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Participation {
    /// The conversation. Others only hear about those they are members of.
    pub conversation: ConversationId,
    /// Since when.
    pub since: Timestamp,
    /// Whether their microphone is off.
    pub is_muted: bool,
    /// Whether they hear nobody.
    pub is_deafened: bool,
}

/// What somebody can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    /// A whole screen.
    Screen,
    /// The window of a program.
    Window,
}

/// Something that somebody shows to everybody in the same voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    /// Tells it apart from what the same person has shown before.
    pub id: u32,
    /// The conversation whose voice it belongs to.
    pub conversation: ConversationId,
    /// Since when.
    pub since: Timestamp,
    /// What it shows.
    pub subject: Subject,
    /// Whether there is something to hear as well.
    pub has_sound: bool,
}

/// How somebody watches a show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Watching {
    /// Which show.
    pub show: u32,
    /// Width of the place it is shown in, in pixels. More would be wasted.
    pub width: u16,
    /// Height of that place.
    pub height: u16,
    /// Whether they want to hear it as well.
    pub hears: bool,
    /// The codecs that they can show without effort.
    pub codecs: Codecs,
}

/// A control message. New variants are only ever added at the end; peers skip
/// variants they do not know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Control {
    /// Opens the conversation between two clients.
    Hello(Hello),
    /// The sender changed their profile.
    Profile(Profile),
    /// The sender changed their presence.
    Presence(Presence),
    /// Compares logs. The receiver answers with whatever the sender lacks.
    Sync {
        /// What the sender holds of the conversations both sides share.
        holdings: Vec<Holdings>,
        /// Set when this answers another `Sync`, so that two peers never
        /// bounce comparisons back and forth.
        reply: bool,
    },
    /// Hands over operations.
    Ops {
        /// The operations, in an order that can be applied one by one.
        ops: Vec<SignedOp>,
        /// Set when there is more to come. The receiver asks for the rest by
        /// comparing logs again, so nobody is flooded with old history.
        more: bool,
    },
    /// The sender is writing in a conversation.
    Typing(ConversationId),
    /// The sender has read a conversation up to a point.
    Seen {
        /// The conversation.
        conversation: ConversationId,
        /// Time of the newest message they have read.
        up_to: Timestamp,
    },
    /// Introduces people the sender is connected to. Networks that do not carry
    /// broadcasts, such as Tailscale, grow into a full mesh this way.
    Contacts(Vec<Contact>),
    /// The sender joined or left a voice, or changed how they take part. In a
    /// direct conversation, joining before the other one is a call.
    Voice(Option<Participation>),
    /// The sender does not want to answer the call in a direct conversation.
    Decline(ConversationId),
    /// The sender shows something, or nothing any more.
    Show(Option<Show>),
    /// The sender watches what the receiver shows, or does not any more. Nobody
    /// gets a picture without asking for it.
    Watch(Option<Watching>),
    /// The sender has missed pictures of this show and needs one that does not
    /// build on them.
    Refresh(u32),
    /// All attachments that the sender still needs something of. Whoever has some of
    /// it answers with `Holds`, and again whenever they have more.
    Seek(Vec<AttachmentId>),
    /// What the sender has of an attachment that the receiver looks for.
    Holds {
        /// The attachment.
        of: AttachmentId,
        /// What they have of it.
        parts: Held,
    },
}

/// Strips control characters, trims and shortens user-provided text.
#[must_use]
pub fn clean(text: &str, limit: usize) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame;

    #[test]
    fn unknown_messages_are_skipped() {
        assert_eq!(frame::decode::<Control>(&[250, 1, 2, 3]), None);
    }

    #[test]
    fn hostile_profiles_are_tamed() {
        let profile = Profile {
            name: format!("  a\u{7}b\n{}", "c".repeat(500)),
            about: String::new(),
            avatar: None,
        }
        .sanitized();
        assert_eq!(profile.name.chars().count(), MAX_NAME);
        assert!(profile.name.starts_with("abc"));
    }
}
