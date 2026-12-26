//! What the engine tells an interface.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use lanlah_audio::{Devices, Level, Reception, Side, Trouble};
use lanlah_net::{Network, NetworkKind, Record};
use lanlah_store::{
    Audit, Chain, Conversation, Entry, Keep, PeerPreferences, PeerRecord, Proposal, Rules, Usage,
    Version,
};
use lanlah_wire::control::{Availability, Presence, Profile};
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::Timestamp;

use crate::{Part, Progress, Shows, VideoError, Voices};

/// How somebody is connected.
#[derive(Clone, Debug)]
pub struct Connection {
    /// Where they are.
    pub address: SocketAddr,
    /// The kind of network that leads there.
    pub kind: NetworkKind,
    /// When the connection was made.
    pub since: Instant,
    /// What has happened on it in the last minutes. It keeps up with whatever happens
    /// next, so it can be looked at without asking the engine.
    pub record: Arc<Record>,
}

impl PartialEq for Connection {
    fn eq(&self, other: &Self) -> bool {
        // Every connection has a record of its own.
        Arc::ptr_eq(&self.record, &other.record)
    }
}

/// Somebody else.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// Who it is.
    pub id: PeerId,
    /// How they present themselves.
    pub profile: Profile,
    /// Whether they want to be reached.
    pub presence: Presence,
    /// Local choices about them.
    pub preferences: PeerPreferences,
    /// How they are connected right now.
    pub connection: Option<Connection>,
    /// Version of their client.
    pub version: Option<String>,
    /// When they were last connected.
    pub last_seen: Timestamp,
}

impl Person {
    pub(crate) fn stranger(id: PeerId) -> Self {
        Self {
            id,
            profile: Profile::default(),
            presence: Presence::default(),
            preferences: PeerPreferences::default(),
            connection: None,
            version: None,
            last_seen: Timestamp::default(),
        }
    }

    pub(crate) fn remembered(record: &PeerRecord) -> Self {
        let mut person = Self::stranger(record.id);
        if !record.profile.name.is_empty() {
            person.profile = record.profile.clone();
        }
        person.preferences = record.preferences.clone();
        person.last_seen = record.last_seen;
        person
    }

    /// The name to show: the user's own nickname for them, the name they chose,
    /// or a short form of their identity.
    #[must_use]
    pub fn name(&self) -> String {
        self.preferences
            .nickname
            .clone()
            .filter(|nickname| !nickname.is_empty())
            .or_else(|| (!self.profile.name.is_empty()).then(|| self.profile.name.clone()))
            .unwrap_or_else(|| self.id.short())
    }

    /// Their availability as far as they want it known, or `None` when they
    /// appear offline.
    #[must_use]
    pub fn availability(&self) -> Option<Availability> {
        (self.connection.is_some() && self.presence.availability != Availability::Hidden)
            .then_some(self.presence.availability)
    }
}

/// Everything an interface needs to get going.
#[derive(Clone, Debug)]
pub struct Ready {
    /// Who the user is.
    pub me: PeerId,
    /// Port that accepts connections.
    pub port: u16,
    /// Everybody known.
    pub people: Vec<Person>,
    /// All conversations, the most recent ones first.
    pub conversations: Vec<Conversation>,
}

/// How a conversation is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insight {
    /// The conversation.
    pub conversation: ConversationId,
    /// What holds it together.
    pub chain: Chain,
    /// How much room it takes. Nothing if there is nothing in it.
    pub usage: Option<Usage>,
    /// For how long messages are kept at the moment.
    pub keep: Keep,
    /// What the user has decided on for this conversation alone.
    pub own_keep: Option<Keep>,
    /// What the group has agreed on.
    pub rules: Rules,
    /// Everything that was ever proposed, oldest first.
    pub proposals: Vec<Proposal>,
}

/// How much room everything takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Bytes on the disk.
    pub size: u64,
    /// What every conversation has to do with that, the largest first.
    pub usage: Vec<Usage>,
}

/// Something worth telling the user in passing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// The user is not a member of the conversation (any more).
    NotMember,
    /// The text is empty or too long.
    OutOfLimits,
    /// The database reported an error.
    StorageFailed(String),
    /// The settings could not be stored.
    SettingsFailed(String),
    /// Somebody did not want to answer the call of the user.
    Declined(PeerId),
    /// Somebody did not answer the call of the user.
    NoAnswer(PeerId),
    /// Somebody uses a version of LANlah without voices.
    NoVoice(PeerId),
    /// What the user shows cannot be shown (any more).
    ShowFailed(VideoError),
    /// Others see what the user shows, but they do not hear it.
    ShowSilent(Trouble),
}

/// Something changed.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Event {
    /// The client is running.
    Ready(Box<Ready>),
    /// Somebody is new or changed.
    Person(Box<Person>),
    /// A conversation is new or changed.
    Conversation(Box<Conversation>),
    /// The user asked for this conversation; show it.
    Opened(ConversationId),
    /// Entries that were asked for, oldest first.
    History {
        /// Where they belong.
        conversation: ConversationId,
        /// The entries.
        entries: Vec<Entry>,
        /// What was asked for.
        part: Part,
        /// Whether there is something older than these entries.
        older: bool,
        /// Whether there is something newer than these entries.
        newer: bool,
    },
    /// Entries are new or changed.
    Entries {
        /// Where they belong.
        conversation: ConversationId,
        /// New ones, oldest first.
        added: Vec<Entry>,
        /// Changed ones.
        changed: Vec<Entry>,
    },
    /// So much changed that the conversation should be loaded again.
    Reload(ConversationId),
    /// Messages that were pinned, oldest first.
    Pinned(ConversationId, Vec<Entry>),
    /// Messages that match a search, newest first.
    Found {
        /// What was searched for.
        query: String,
        /// Where it was searched.
        conversation: Option<ConversationId>,
        /// The matches.
        entries: Vec<Entry>,
    },
    /// How far a conversation has caught up with what has happened while the user was away.
    /// Nothing once it is complete.
    CatchingUp(ConversationId, Option<Progress>),
    /// How a conversation is kept.
    Insight(Box<Insight>),
    /// What came of checking a conversation again.
    Audited(ConversationId, Audit),
    /// What a message has said until now, oldest first.
    Versions(OpId, Vec<Version>),
    /// How much room everything takes.
    Stored(Box<Stored>),
    /// Somebody is writing.
    Typing(ConversationId, PeerId),
    /// Somebody has read a conversation up to a point in time.
    Seen(ConversationId, PeerId, Timestamp),
    /// The networks this computer is attached to.
    Networks(Vec<Network>),
    /// Somebody joined or left a voice, is calling, or changed how they take
    /// part.
    Voices(Box<Voices>),
    /// How loud everybody in the voice of the user is, twenty times per second.
    Levels {
        /// The user.
        own: Level,
        /// Everybody else.
        others: Vec<(PeerId, Level)>,
    },
    /// How well the voices of others arrive, once per second.
    Receptions(Vec<(PeerId, Reception)>),
    /// The microphones and speakers of this computer.
    Devices(Devices),
    /// A microphone or speakers do not work, or work again.
    SoundTrouble(Side, Option<Trouble>),
    /// Somebody shows something or watches it, or does not any more.
    Shows(Box<Shows>),
    /// Something worth telling the user in passing.
    Notice(Notice),
}
