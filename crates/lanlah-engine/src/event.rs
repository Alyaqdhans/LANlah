//! What the engine tells an interface.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lanlah_audio::{Devices, Effort, Level, Reception, Side, Trouble};
use lanlah_files::{PartSet, Places};
use lanlah_net::{Network, NetworkKind, Record};
use lanlah_store::{
    Audit, Chain, Conversation, Decree, Entry, Keep, Origin, PeerPreferences, PeerRecord, Proposal,
    Refusal, Rules, Standing, Usage, Version, Whereabouts,
};
use lanlah_wire::clock::Clock;
use lanlah_wire::control::{Availability, Hand, Presence, Profile};
use lanlah_wire::file::{AttachmentId, Held, Listing};
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Attachment, Timestamp};
use lanlah_wire::order::Rights;

use crate::settings::Wire;
use crate::{FileTrouble, FilmPreview, Part, Progress, Screening, Serving, Shows, VideoError};
use crate::{Voices, Way};

/// How somebody is connected.
#[derive(Clone, Debug)]
pub struct Connection {
    /// Where they are.
    pub address: SocketAddr,
    /// The kind of network that leads there.
    pub kind: NetworkKind,
    /// Whoever hands everything on, if they are not in the same network. Then, the address means
    /// nothing.
    pub through: Option<PeerId>,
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
    /// The colour of their line, if they have ever said so.
    pub wire: Option<Wire>,
    /// How they are connected right now.
    pub connection: Option<Connection>,
    /// Version of their client.
    pub version: Option<String>,
    /// How far their clock is ahead of the right time, or of the time that the user goes by if
    /// nobody knows which one is right, in milliseconds. Versions before 0.5.0 do not say.
    pub ahead: Option<i64>,
    /// When others could see last that they were there. That may be earlier than they left, if they
    /// have hidden before.
    pub last_seen: Timestamp,
}

impl Person {
    pub(crate) fn stranger(id: PeerId) -> Self {
        Self {
            id,
            profile: Profile::default(),
            presence: Presence::default(),
            preferences: PeerPreferences::default(),
            wire: None,
            connection: None,
            version: None,
            ahead: None,
            last_seen: Timestamp::default(),
        }
    }

    pub(crate) fn remembered(record: &PeerRecord) -> Self {
        let mut person = Self::stranger(record.id);
        if !record.profile.name.is_empty() {
            person.profile = record.profile.clone();
        }
        person.preferences = record.preferences.clone();
        person.wire = record.tint.and_then(Wire::from_number);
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
    /// What time it is, even if the clock of this computer is wrong.
    pub clock: Clock,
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
    /// What can be voted on at the moment, oldest first.
    pub open: Vec<Proposal>,
    /// Everything that was decided about the people in a group, newest first.
    pub decrees: Vec<Decree>,
    /// What does not count because the user has taken a power away from somebody and had not
    /// heard of it yet. They can say that it holds after all.
    pub overruled: Vec<Decree>,
    /// When an owner of the group has written something there for the last time.
    pub owners_heard: Option<Timestamp>,
}

/// How much room everything takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// Bytes that everything written takes on the disk.
    pub size: u64,
    /// Bytes that files take which LANlah keeps by itself.
    pub kept: u64,
    /// Bytes that files take which the user wanted to have, most of them large.
    pub saved: u64,
    /// Bytes that are left of films which the user has only watched.
    pub watched: u64,
    /// What every conversation has to do with that, the largest first.
    pub usage: Vec<Usage>,
}

/// What has become of something that was sent, on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileState {
    /// It is not here, but it can be fetched.
    Away,
    /// It was only sent to those who were there, and the user was not one of them.
    Missed,
    /// The user has asked its sender for it.
    Asked,
    /// Its sender does not want to send it again.
    Refused,
    /// It is fetched as soon as somebody is there who has it.
    Waiting(Way),
    /// It is on its way.
    Arriving(Way),
    /// The user wants the rest to wait.
    Paused(Way),
    /// All of it is here, or whatever the user has [picked](FileInfo::picked) out of it.
    Here {
        /// Where it is.
        path: PathBuf,
        /// Whose it is.
        place: Whereabouts,
    },
    /// It cannot be used, or not go on.
    Failed(FileTrouble),
}

/// Some of the files in a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portion {
    /// How many they are.
    pub files: u64,
    /// How many bytes they have.
    pub size: u64,
}

/// What there is to know about something that was sent, apart from what its message says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    /// What has become of it.
    pub state: FileState,
    /// What the user has picked out of a folder, if that is not all of it.
    pub picked: Option<Portion>,
    /// Who may have it, asks for it or has got it, if it is only sent once.
    pub standings: Vec<(PeerId, Standing)>,
    /// How it comes in while the user [watches](crate::Command::Watch) it, if it is not here.
    pub watched: Option<Way>,
    /// Whether it was here and has made room for others.
    pub made_room: bool,
}

/// What goes from one person to another of something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handover {
    /// Bytes since LANlah was started.
    pub bytes: u64,
    /// Bytes per second at the moment.
    pub speed: u64,
    /// Parts that are on their way, given as the first one and how many there are.
    pub rows: Vec<(u64, u64)>,
}

/// Somebody else who has something, gets it, or can have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partner {
    /// Who it is.
    pub peer: PeerId,
    /// What they have of it, as far as they have said.
    pub held: Held,
    /// What comes from them.
    pub gives: Handover,
    /// What goes to them.
    pub takes: Handover,
}

/// Everything there is to know about how something gets around.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDetails {
    /// How many parts it has. For a folder, that is not always known.
    pub parts: Option<u64>,
    /// How many bytes a part has, except for the last one of a file.
    pub part: u64,
    /// What is here of it.
    pub held: Held,
    /// For how long it has been on its way since LANlah was started.
    pub time: Duration,
    /// Everybody else it concerns.
    pub people: Vec<Partner>,
}

/// What is in a folder, and what is here of it.
#[derive(Clone, Debug)]
pub struct Inside {
    /// The folder.
    pub of: AttachmentId,
    /// Everything in it. Nothing as long as nobody has said what that is.
    pub listing: Option<Arc<Listing>>,
    /// Whether somebody is about to say so. Otherwise, nobody is there who knows.
    pub is_coming: bool,
    /// Where all of that is on this computer, or is going to be. Nothing if none of it was
    /// ever wanted.
    pub places: Option<Places>,
    /// The parts that are here, counted through all files.
    pub have: PartSet,
    /// The files that the user wants to have, whether or not they are here.
    pub wanted: PartSet,
}

/// Something about the film that the user watches.
#[derive(Clone, Debug)]
pub enum FilmNews {
    /// It is open. That is the one that was sent, or a file of the user.
    Opened(Option<AttachmentId>, Arc<Screening>),
    /// Its [state](Screening::state) is another one.
    Changed,
    /// What a film on this computer looks like. That is told again as soon as more is known.
    Seen(PathBuf, Arc<FilmPreview>),
    /// It cannot be watched, or not any more.
    Failed(Option<AttachmentId>, FileTrouble),
}

/// How far something is that the user is about to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draft {
    /// It is being read.
    Packing(Way),
    /// It can be sent, and this is where it is.
    Ready(Box<Attachment>, PathBuf),
    /// It cannot be sent.
    Failed(FileTrouble),
}

/// Which file something is about, and where it was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileNote {
    /// The file.
    pub of: AttachmentId,
    /// Its name.
    pub name: String,
    /// The conversation.
    pub conversation: ConversationId,
    /// Where its message stands there.
    pub place: Timestamp,
}

/// Something worth telling the user in passing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// The user is not a member of the conversation (any more).
    NotMember,
    /// The user may not do that in this group.
    Refused(Refusal),
    /// The group lets the user do something in the voice that they could not do before, or does
    /// not any more.
    Rights {
        /// The group.
        conversation: ConversationId,
        /// What they can do now.
        gained: Rights,
        /// What they cannot do any more.
        lost: Rights,
    },
    /// Somebody has seen that the user raises a hand, but does not want to allow it now.
    NotNow(ConversationId, PeerId),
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
    /// These people use a version of LANlah that does not show files, and the user has just
    /// sent one.
    NoFiles(Vec<PeerId>),
    /// Somebody has missed a large file of the user and asks for it.
    FileWanted(PeerId, FileNote),
    /// Somebody sends a file again that the user has asked for, or does not want to.
    FileAnswered(PeerId, FileNote, bool),
    /// A file was copied to where the user wanted to have it.
    FileSaved(PathBuf),
    /// A file could not be copied there.
    FileNotSaved(PathBuf, FileTrouble),
    /// The clock of this computer is ahead by so many milliseconds, or behind if that is less
    /// than nothing. Everything goes by the clocks of the others.
    ClockWrong(i64),
    /// The clock of somebody is so many milliseconds ahead of that of this computer, and nobody
    /// can say which of them is right.
    ClocksDiffer(PeerId, i64),
    /// LANlah is running with the identity of the user on another computer as well, which has
    /// this address. The others only find one of them at a time.
    Twin(IpAddr),
}

/// Two people who are not in the same network and can only reach each other through this computer.
#[derive(Clone, Debug)]
pub struct Bridge {
    /// Who they are, the one with the lower identity first.
    pub between: (PeerId, PeerId),
    /// What has passed between them in the last minutes. Up is what goes to the second one.
    /// Nothing as long as the user has not agreed.
    pub record: Option<Arc<Record>>,
}

/// Something changed.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Event {
    /// These people can reach each other through this computer, or would like to.
    Bridges(Vec<Bridge>),
    /// The client is running.
    Ready(Box<Ready>),
    /// Somebody is new or changed.
    Person(Box<Person>),
    /// Nothing is left of somebody, or of the conversation with them.
    Forgotten(PeerId),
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
    /// What there is to know about files that belong to messages.
    Files(Vec<(AttachmentId, FileInfo)>),
    /// How files get around whose details the interface shows.
    Details(Vec<(AttachmentId, FileDetails)>),
    /// What is in the folder that the user looks into.
    Inside(Box<Inside>),
    /// How far something is that the user is about to send, by the number it was given.
    Draft(u64, Draft),
    /// A large file does not fit any more into what large files may take. The user has to
    /// decide.
    TooMuch {
        /// The file.
        of: AttachmentId,
        /// Bytes that large files take already.
        taken: u64,
        /// Bytes that they may take.
        most: u64,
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
    /// Where a message comes from, and what holds it in its place.
    Origin(Box<Origin>),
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
    /// What it takes at the moment to remove everything from the own voice that does not belong
    /// to it.
    Effort(Effort),
    /// What it takes at the moment to change the own voice, if a plugin does that.
    EffectEffort(Effort),
    /// What everybody in the same voice gets to hear from the user, whenever that changes.
    Servings(Vec<(PeerId, Serving)>),
    /// Who raises a hand because they would like to do something that they may not do, whoever has
    /// done so first at the beginning. The user can be among them.
    Hands(Vec<(PeerId, Hand)>),
    /// The microphones and speakers of this computer.
    Devices(Devices),
    /// A microphone or speakers do not work, or work again.
    SoundTrouble(Side, Option<Trouble>),
    /// Somebody shows something or watches it, or does not any more.
    Shows(Box<Shows>),
    /// Something about the film that the user watches.
    Film(FilmNews),
    /// Somebody has passed on a newer list of plugins. Nobody has looked at it yet, so its
    /// signature may be wrong.
    Catalogue(PeerId, Vec<u8>),
    /// Something worth telling the user in passing.
    Notice(Notice),
}
