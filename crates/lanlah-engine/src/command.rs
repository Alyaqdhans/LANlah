//! What an interface can ask for.

use std::net::SocketAddr;

use lanlah_store::{Keep, PeerPreferences};
use lanlah_wire::control::Presence;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Rule, Timestamp};

use crate::settings::Settings;
use crate::{Size, Target};

/// Which part of a conversation to load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The end.
    Newest,
    /// What comes right before a point in time.
    Before(Timestamp),
    /// What comes right after a point in time.
    After(Timestamp),
    /// Both sides of a point in time.
    Around(Timestamp),
    /// Everything between two points in time, which belong to it. If that is too much, only
    /// the beginning of it.
    Between(Timestamp, Timestamp),
}

/// Something the user wants to happen.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Command {
    /// Apply and store new settings.
    Configure(Box<Settings>),
    /// Change whether the user can be reached.
    SetPresence(Presence),
    /// Store local choices about somebody.
    SetPreferences(PeerId, PeerPreferences),
    /// Try to reach somebody at an address.
    Introduce(PeerId, SocketAddr),
    /// Open the direct conversation with somebody.
    OpenDirect(PeerId),
    /// Start a group.
    CreateGroup {
        /// Its name.
        name: String,
        /// Emoji shown as its picture, possibly empty.
        emblem: String,
        /// Everybody besides the user.
        members: Vec<PeerId>,
    },
    /// Change how a group looks.
    ChangeGroup {
        /// The group.
        conversation: ConversationId,
        /// New name, if it changes.
        name: Option<String>,
        /// New emblem, if it changes.
        emblem: Option<String>,
    },
    /// Bring people into a group.
    AddMembers(ConversationId, Vec<PeerId>),
    /// Take somebody out of a group, or leave it.
    RemoveMember(ConversationId, PeerId),
    /// Say something.
    Post {
        /// Where.
        conversation: ConversationId,
        /// What.
        text: String,
        /// The message this answers.
        reply_to: Option<OpId>,
    },
    /// Change the text of one's own message.
    Edit(ConversationId, OpId, String),
    /// Remove a message for everyone.
    Delete(ConversationId, OpId),
    /// Add or withdraw a reaction.
    React {
        /// Where.
        conversation: ConversationId,
        /// The message.
        message: OpId,
        /// The emoji.
        emoji: String,
        /// `true` to add, `false` to withdraw.
        on: bool,
    },
    /// Pin or unpin a message.
    Pin(ConversationId, OpId, bool),
    /// Load a part of a conversation.
    Load(ConversationId, Part),
    /// Load the pinned messages of a conversation.
    LoadPinned(ConversationId),
    /// Search messages, in one conversation or everywhere.
    Search(String, Option<ConversationId>),
    /// The user has read a conversation up to a point in time.
    MarkRead(ConversationId, Timestamp),
    /// Silence or unsilence a conversation.
    SetMuted(ConversationId, bool),
    /// Clear a conversation on this device only.
    Clear(ConversationId),
    /// Decide how long messages of a conversation are kept on this device, or leave that to
    /// the settings and the group.
    SetKeep(ConversationId, Option<Keep>),
    /// Propose a rule to a group.
    Propose(ConversationId, Rule),
    /// Vote on a proposal.
    Vote {
        /// The group.
        conversation: ConversationId,
        /// The proposal.
        proposal: OpId,
        /// Whether the user agrees.
        agrees: bool,
    },
    /// Find out how a conversation is kept: its chain, its rules and how much room it takes.
    Inspect(ConversationId),
    /// Check every signature and every link of a conversation again.
    Audit(ConversationId),
    /// Load what a message has said until now.
    LoadVersions(OpId),
    /// Find out how much room everything takes.
    Measure,
    /// The user is writing in a conversation.
    Typing(ConversationId),
    /// Take part in the voice of a conversation. In a direct conversation this
    /// calls the other one, or answers.
    JoinVoice(ConversationId),
    /// Leave the voice.
    LeaveVoice,
    /// Do not answer the call of somebody.
    Decline(PeerId),
    /// Switch the microphone off or on.
    Mute(bool),
    /// Stop hearing others, or hear them again.
    Deafen(bool),
    /// The key to talk was pressed or released, where the system does not say it
    /// by itself.
    PressToTalk(bool),
    /// Start or stop hearing oneself, to try the microphone.
    TryMicrophone(bool),
    /// Look for microphones and speakers.
    ListDevices,
    /// Show something to everybody in the voice of the user, instead of whatever
    /// is shown. The settings say how good it is.
    StartShow(Target),
    /// Show nothing any more.
    EndShow,
    /// Watch what somebody shows. Says how large it is shown, in pixels, and can
    /// be sent again when that changes.
    WatchShow(PeerId, Size),
    /// Do not watch what somebody shows any more.
    LeaveShow(PeerId),
    /// Say goodbye and stop.
    Quit,
}
