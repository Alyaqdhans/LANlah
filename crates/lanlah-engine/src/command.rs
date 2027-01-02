//! What an interface can ask for.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use lanlah_audio::{Crate, Recording, Sound};
use lanlah_files::PartSet;
use lanlah_pictures::Raw;
use lanlah_seal::Password;
use lanlah_store::{Interest, Keep, PeerPreferences};
use lanlah_wire::card::Card;
use lanlah_wire::control::Presence;
use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Rule, Timestamp};
use lanlah_wire::order::{GroupKind, Order, Rights, Until};

use crate::settings::Settings;
use crate::{Size, Target};

/// The list of plugins, as people pass it on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    /// When it was made, in milliseconds since 1970.
    pub made: u64,
    /// All of it, with its signature.
    pub content: Arc<[u8]>,
}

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

/// Files that were picked out of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    /// Which ones, by their position in the listing.
    pub files: PartSet,
    /// How many bytes they have.
    pub size: u64,
}

/// Something the user wants to happen.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Command {
    /// Lets two people who are not in the same network reach each other through this computer for as
    /// long as LANlah runs, or does not. For longer than that, it belongs into the settings.
    Bridge((PeerId, PeerId), bool),
    /// Apply and store new settings.
    Configure(Box<Settings>),
    /// Change whether the user can be reached.
    SetPresence(Presence),
    /// Store local choices about somebody.
    SetPreferences(PeerId, PeerPreferences),
    /// Remove somebody who cannot be seen from all lists, together with the conversation with them.
    /// They are back as soon as they can be seen again.
    Forget(PeerId),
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
        /// What everybody may do in it at first.
        kind: GroupKind,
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
        /// Files that were [attached](Self::Attach) and are ready.
        files: Vec<u64>,
    },
    /// Send a message that a plugin draws. Whoever does not have it sees the text.
    Deal {
        /// Where.
        conversation: ConversationId,
        /// What stands there instead.
        text: String,
        /// What the plugin draws.
        card: Card,
    },
    /// Do something with a card.
    Move {
        /// Where it is.
        conversation: ConversationId,
        /// The message with the card.
        message: OpId,
        /// What is done, as its plugin writes it.
        data: Vec<u8>,
    },
    /// Get a file or folder ready to be sent.
    Attach {
        /// The number it is called by from then on. The interface chooses it.
        draft: u64,
        /// Where it is going to be sent.
        conversation: ConversationId,
        /// Where it is.
        path: PathBuf,
    },
    /// Get a picture ready to be sent that was copied from somewhere.
    Paste {
        /// The number it is called by from then on.
        draft: u64,
        /// Where it is going to be sent.
        conversation: ConversationId,
        /// What it is called, without an ending.
        name: String,
        /// What it looks like.
        picture: Arc<Raw>,
    },
    /// Take a part out of a film on this computer, and get that ready to be sent. Nothing is
    /// encoded again, so it begins where the film [can begin](crate::Screening::keys), at or before
    /// the time.
    Cut {
        /// The number it is called by from then on.
        draft: u64,
        /// Where it is going to be sent.
        conversation: ConversationId,
        /// Where the film is.
        path: PathBuf,
        /// What the part is called, without an ending.
        name: String,
        /// From when to when it goes, in microseconds.
        times: (i64, i64),
        /// Roughly how many bytes that is.
        size: u64,
    },
    /// Do not send a file after all.
    Detach(u64),
    /// Fetch something that was sent, or go on with it.
    Fetch {
        /// What.
        of: AttachmentId,
        /// Where to, with its name. Without it, small files are kept by LANlah and large ones
        /// end up in the folder for downloads.
        to: Option<PathBuf>,
        /// Whether that is all right even if it takes more room than large files may.
        anyway: bool,
        /// Which files of a folder. From now on, these are wanted and no others, but those that
        /// are here stay. Without it, it goes on with what was picked before, or all of it.
        pick: Option<Pick>,
    },
    /// Let something wait that is on its way.
    Pause(AttachmentId),
    /// Do not fetch something after all, and remove what has arrived of it. If files were
    /// picked out of a folder, those that are here completely stay.
    Cancel(AttachmentId),
    /// Ask the sender of a large file for it.
    AskFor(AttachmentId),
    /// Decide whether somebody gets a large file that they have missed.
    Give {
        /// The file.
        of: AttachmentId,
        /// Who asks for it.
        peer: PeerId,
        /// Whether they get it.
        agrees: bool,
    },
    /// Tell everything there is to know about how these files get around, and from now on
    /// about no others.
    ShowDetails(Vec<AttachmentId>),
    /// Tell what is in this folder and what is here of it, and from now on about no other one.
    /// Nothing of it is fetched for that.
    LookInside(Option<AttachmentId>),
    /// Copy something that is here to another place. A JPEG XL that is going to be called PNG
    /// becomes one.
    SaveAs(AttachmentId, PathBuf),
    /// The same for a single file of a folder.
    SaveOne {
        /// The folder.
        of: AttachmentId,
        /// The position of the file in the listing.
        file: usize,
        /// Where to, with its name.
        to: PathBuf,
    },
    /// Watch a film that was sent, from a time on in microseconds. Whatever is not here comes while
    /// it is being watched. There is only one at a time, and [`Event::Film`](crate::Event::Film)
    /// says what becomes of it.
    Watch(AttachmentId, i64),
    /// The same for a file on this computer.
    WatchFile(PathBuf, i64),
    /// Close the film.
    StopWatching,
    /// Remove a file from this computer. The message stays.
    RemoveFile(AttachmentId),
    /// Removes everything that LANlah keeps by itself from this computer.
    RemoveFiles,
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
    /// Say what the user wants to be told about a conversation.
    SetInterest(ConversationId, Interest),
    /// Clear a conversation on this device only.
    Clear(ConversationId),
    /// Decide how long messages of a conversation are kept on this device, or leave that to
    /// the settings and the group.
    SetKeep(ConversationId, Option<Keep>),
    /// Decide something about the people in a group: all of it or nothing.
    Order(ConversationId, Vec<Order>),
    /// Let the group vote on something about its people.
    Suggest(ConversationId, Vec<Order>),
    /// Remove somebody from a group, and make sure that nobody adds them again. Without a word
    /// about how long, they can come back.
    KeepOut {
        /// The group.
        conversation: ConversationId,
        /// Who it is.
        peer: PeerId,
        /// For how long.
        until: Option<Until>,
    },
    /// Raise a hand, because the user would like to do something that they may not do, or put it
    /// down again if there is nothing.
    RaiseHand(ConversationId, Rights),
    /// Say to somebody who raises a hand that this is not the time for it.
    LowerHand(ConversationId, PeerId),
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
    /// Find out where a message comes from, and what holds it in its place.
    LoadOrigin(OpId),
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
    /// Let these work on the own voice, instead of whatever does so at the moment.
    Fit(Crate),
    /// Play these instead of the usual sounds. Without any, all of them are the usual ones.
    Dub(HashMap<Sound, Recording>),
    /// Let the user hear one of the sounds.
    Chime(Sound),
    /// Pass this list of plugins on to people nearby who would like to have it.
    Catalogue(Option<Packed>),
    /// Look for microphones and speakers.
    ListDevices,
    /// Show something to everybody in the voice of the user, instead of whatever
    /// is shown. The settings say how good it is.
    StartShow(Target),
    /// Show nothing any more.
    EndShow,
    /// Watch what somebody shows. Says how large it is seen, in pixels: up to 480 it is a small
    /// picture, and everybody else gets all of it. It can be sent again when that changes.
    WatchShow(PeerId, Size),
    /// Do not watch what somebody shows any more.
    LeaveShow(PeerId),
    /// Write everything the user needs to go on with LANlah on another computer into a file
    /// that only opens with a password.
    TakeAlong {
        /// The password.
        password: Password,
        /// Where the file goes.
        to: PathBuf,
    },
    /// Say goodbye and stop.
    Quit,
}
