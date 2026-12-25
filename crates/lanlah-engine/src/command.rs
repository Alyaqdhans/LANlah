//! What an interface can ask for.

use std::net::SocketAddr;

use lanlah_store::PeerPreferences;
use lanlah_wire::control::Presence;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::Timestamp;

use crate::settings::Settings;
use crate::{Fidelity, Size, Target};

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
    /// Show something to everybody in the voice of the user.
    StartShow(Target, Fidelity),
    /// Change how good that is at most.
    ChangeShow(Fidelity),
    /// Show nothing any more.
    EndShow,
    /// Watch what somebody shows. Says how large it is shown, in pixels, and can
    /// be sent again when that changes.
    WatchShow(PeerId, Size),
    /// Do not watch what somebody shows any more.
    LeaveShow(PeerId),
    /// Start or stop reporting how well connections perform.
    Watch(bool),
    /// Say goodbye and stop.
    Quit,
}
