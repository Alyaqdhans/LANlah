//! Messages exchanged on the control stream of a connection.

use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::file::{AttachmentId, Held};
use crate::id::{BlobHash, ConversationId, OpId, PeerId, Stub};
use crate::nameplate::Nameplate;
use crate::op::{MAX_NAME, SignedOp, Timestamp};
use crate::order::Rights;
use crate::show::Codecs;

/// Longest "about me" text and status note, in characters.
pub const MAX_ABOUT: usize = 190;
/// The most people who hand pieces of a show to each other.
pub const MAX_CIRCLE: usize = 128;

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

/// The newest operation by somebody in a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    /// Who wrote it.
    pub author: PeerId,
    /// Its number.
    pub seq: u64,
    /// Its fingerprint. If two people have different ones for the same number, somebody
    /// has told them different things.
    pub id: OpId,
}

/// What one side holds of a conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    /// The conversation.
    pub conversation: ConversationId,
    /// The newest operation of everybody who has ever written there.
    pub heads: Vec<Head>,
}

impl State {
    /// A short code that is the same for everybody who holds the same operations. Two people
    /// can read it to each other.
    #[must_use]
    pub fn code(&self) -> [u8; 8] {
        let mut heads: Vec<&Head> = self.heads.iter().collect();
        heads.sort_unstable_by_key(|head| head.author);
        let mut hasher = blake3::Hasher::new_derive_key("lanlah 2026 state of a conversation");
        hasher.update(self.conversation.as_bytes());
        for head in heads {
            hasher.update(head.author.as_bytes());
            hasher.update(&head.seq.to_le_bytes());
            hasher.update(head.id.as_bytes());
        }
        let mut code = [0; 8];
        hasher.finalize_xof().fill(&mut code);
        code
    }
}

/// Operations by one author that follow each other. Both ends belong to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Stretch {
    /// Who wrote them.
    pub author: PeerId,
    /// The first number.
    pub first: u64,
    /// The last one.
    pub last: u64,
}

impl Stretch {
    /// How many operations there are.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.last.saturating_sub(self.first).saturating_add(1)
    }
}

/// Something out of the log of a conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Piece {
    /// An operation.
    Op(SignedOp),
    /// Operations that the sender does not keep any more, because they are too old or
    /// have been deleted. What follows by the same author proves that there were so many.
    Gone {
        /// Which ones.
        stretch: Stretch,
        /// The fingerprint of the last one, which the next one names.
        id: OpId,
        /// When the last one was written.
        time: Timestamp,
    },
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

/// How soon something is seen that somebody shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    /// At once as long as people talk to each other. Otherwise it is held back for as long as
    /// that helps on an uneven connection.
    #[default]
    Automatic,
    /// Always at once.
    Quick,
    /// About a second later, so that nothing stands still and large pictures have their time.
    Clear,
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
    /// Width of the place it is seen in, in pixels. Up to 480 on both sides, it is only a small
    /// picture. Everybody else gets all of it, no matter how large their window is.
    pub width: u16,
    /// Height of that place.
    pub height: u16,
    /// Whether they want to hear it as well.
    pub hears: bool,
    /// The codecs that they can show without effort.
    pub codecs: Codecs,
}

impl Watching {
    /// Whether there is any place in which it can be seen.
    #[must_use]
    pub const fn sees(&self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// The same for somebody who cannot see it at the moment, for instance because their
    /// window is behind another one. They need no pictures until they say that they do.
    ///
    /// Versions before 0.6.0 know nothing about that.
    #[must_use]
    pub const fn unseen(self) -> Self {
        Self {
            width: 0,
            height: 0,
            ..self
        }
    }
}

/// Somebody would like to do something that they may not do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hand {
    /// Where.
    pub conversation: ConversationId,
    /// What they would like to do. Nothing if they do not want that any more.
    pub wants: Rights,
    /// Since when. Whoever has been waiting for the longest time comes first.
    pub since: Timestamp,
}

/// Those who watch a show and can hand [pieces](crate::piece) of its pictures to each other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Circle {
    /// Which show.
    pub show: u32,
    /// Counts these lists.
    pub round: u32,
    /// Everybody, at most [`MAX_CIRCLE`]. Nobody as soon as that is not needed any more. Their
    /// lines are measured one after the other, in this order.
    pub peers: Vec<Stub>,
    /// So many of them get pieces from the others, those at the beginning. The rest gets whole
    /// pictures, because somebody has no way to them.
    pub count: u16,
    /// Whether pictures could be better if somebody could send more.
    pub is_wanted: bool,
}

/// What somebody can do for the others who watch a show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Help {
    /// Which show.
    pub show: u32,
    /// The list of people that the ways belong to.
    pub round: u32,
    /// Bytes per second that they can send for it.
    pub free: u64,
    /// The way to everybody on the list. Nothing for themselves, and for whoever they are not
    /// connected to.
    pub ways: Vec<Option<Way>>,
}

/// How the connection from somebody to somebody else is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Way {
    /// Bytes per second that it can take.
    pub rate: u64,
    /// Bytes that wait for it.
    pub waiting: u32,
    /// For how many milliseconds the first of them have been waiting.
    pub age: u16,
}

/// What is said about a way to somebody whom one cannot connect to, because they are in another
/// network. It leads through somebody who is connected to both and hands everything on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bridge {
    /// The sender is connected to that person as well, and has not introduced the two to each
    /// other with `Contacts`. Only the one with the lower identity hears that, and chooses if there
    /// are several who could help.
    Possible {
        /// Whether their user has agreed to hand everything on. Otherwise, they are asked.
        is_agreed: bool,
    },
    /// The sender cannot connect to that person, so the receiver should hand everything on.
    Wanted,
    /// The receiver does not have to do that, or not any more.
    Unwanted,
    /// The sender hands everything on from now on. Both hear that.
    Open,
    /// The sender does not, or not any more.
    Closed,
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
    /// gets a picture without asking for it, or while they [cannot see it](Watching::sees).
    Watch(Option<Watching>),
    /// The sender has missed pictures of this show and needs one that does not
    /// build on them.
    Refresh(u32),
    /// What the sender holds of conversations that both sides share. It takes the place of
    /// `Sync` since 0.4.0: whoever lacks something asks for it, so one can ask several people
    /// for different parts and knows how much is still to come.
    States(Vec<State>),
    /// Asks for operations.
    Fetch {
        /// The conversation.
        conversation: ConversationId,
        /// Which ones.
        stretches: Vec<Stretch>,
    },
    /// Hands over what was asked for, as far as the sender has it and may.
    Pieces {
        /// The conversation.
        conversation: ConversationId,
        /// In an order that can be applied one by one.
        pieces: Vec<Piece>,
        /// Whether this was all.
        is_last: bool,
    },
    /// Attachments that the sender still needs something of, or wants to see spread. Whoever
    /// has some of them answers with `Holds`, and again whenever they have more.
    Seek(Vec<AttachmentId>),
    /// What the sender has of an attachment that the receiver looks for.
    Holds {
        /// The attachment.
        of: AttachmentId,
        /// What they have of it.
        parts: Held,
    },
    /// The sender has missed a large file and would like to have it. The receiver has sent
    /// it and decides.
    Ask(AttachmentId),
    /// Who may have a large file at the moment. Its author tells everybody on this list, so
    /// that they can hand parts of it to each other, and whoever is not on it any more or has
    /// asked in vain.
    Allow {
        /// The file.
        of: AttachmentId,
        /// Everybody who may have it.
        peers: Vec<PeerId>,
    },
    /// What the clock of the sender's computer says. Everybody tells everybody else when they
    /// connect and whenever there is something new about it, so all of them can find out whose
    /// clock is wrong.
    Time {
        /// The time.
        now: Timestamp,
        /// Whether it has agreed with the clocks of others before, and has gone on evenly
        /// since.
        is_proven: bool,
    },
    /// What the sender shows is too much for their line, so those who watch it should hand it
    /// to each other. Everybody on the list hears about it, and whoever is not on it any more
    /// gets an empty one.
    Circle(Circle),
    /// What the sender can do for the others who watch what the receiver shows. While pieces
    /// arrive, that is said about twenty times a second. Whoever says nothing gets none.
    Help(Help),
    /// Pieces of a picture have not arrived, and a lot of later pictures have.
    Miss {
        /// Which show.
        show: u32,
        /// The number of the picture.
        picture: u32,
        /// Which pieces, one bit for each. The lowest one is the first piece.
        pieces: u32,
    },
    /// The sender has missed pictures, but still has some older ones that were
    /// [kept](crate::show::Caption::is_kept). A picture that builds on one of them is enough.
    /// It takes the place of `Refresh` since 0.7.0 whenever there are any.
    Repair {
        /// Which show.
        show: u32,
        /// The layer of the pictures.
        layer: u8,
        /// Their numbers, at most eight, the newest one first.
        have: Vec<u32>,
    },
    /// How the sender would like others to see what they show, if those do not choose anything
    /// themselves. Without this message, it is up to them. Since 0.7.0.
    Style {
        /// Which show.
        show: u32,
        /// What they would like.
        style: Style,
    },
    /// For how long the sender holds back what the receiver shows. So much later may something
    /// arrive without anybody noticing. Since 0.7.0.
    Patience {
        /// Which show.
        show: u32,
        /// Milliseconds. Zero as soon as everything is seen at once again.
        wait: u16,
    },
    /// The sender raises a hand, or puts it down again. Every member hears about it, and whoever
    /// may decide about it can allow it. That is an [order](crate::order::Order) like any other.
    /// Since 0.8.0.
    Hand(Hand),
    /// The sender may decide about it, and does not want to allow it now. So this hand goes down
    /// for everybody. Since 0.8.0.
    Lower {
        /// Where.
        conversation: ConversationId,
        /// Who has raised it.
        peer: PeerId,
    },
    /// Something about the list of plugins that people share. Since 0.8.0.
    Catalogue(Catalogue),
    /// The people in all groups that both sides are in, and when each of them has written the name
    /// that the sender knows. That is zero if the sender knows none. Whoever has a newer one
    /// answers with `Names`. Since 1.0.0.
    Known(Vec<(PeerId, Timestamp)>),
    /// What some of these people call themselves. Since 1.0.0.
    Names(Vec<Nameplate>),
    /// Something about a way to this person that leads through one of both sides. Since 1.0.0.
    Bridge(PeerId, Bridge),
    /// Who watches what the sender shows. Everybody who hears of a show gets this as well, and
    /// again whenever it has changed, at most once a second. Since 1.1.0.
    Watchers {
        /// Which show.
        show: u32,
        /// At most [`MAX_CIRCLE`] people, no matter whether they look at it at the moment.
        peers: Vec<PeerId>,
    },
    /// Which colour the line of the sender has, so that others can give it to their letter. Every
    /// colour has a number, and whoever does not know one leaves the letter as it is. Since 1.1.0.
    Tint(u8),
}

/// The largest list of plugins that anybody passes on, packed.
pub const MAX_CATALOGUE: usize = 1024 * 1024;

/// What somebody says about the list of plugins. Whoever keeps that list has signed it, so it does
/// not matter who passes it on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Catalogue {
    /// They have one that was made at this time, in milliseconds since 1970.
    Have(u64),
    /// They would like to have the one of the receiver.
    Want,
    /// This is theirs, packed together with its signature. Up to [`MAX_CATALOGUE`] bytes.
    Here(#[serde(with = "serde_bytes")] Vec<u8>),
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
    fn what_everybody_can_do_is_said_with_few_bytes() {
        let way = |rate| Way {
            rate,
            waiting: 0,
            age: 0,
        };
        let help = Help {
            show: 1 << 30,
            round: 7,
            free: 1_500_000,
            ways: (0..20)
                .map(|number| (number != 3).then(|| way(2_000_000 + number)))
                .collect(),
        };
        let message = Control::Help(help);
        let data = frame::encode(&message);
        // That is said again and again.
        assert!(data.len() < 150, "{}", data.len());
        assert_eq!(frame::decode(&data[4..]), Some(message));
    }

    #[test]
    fn whoever_has_the_same_history_has_the_same_code() {
        let head = |author, seq, id| Head {
            author: PeerId::from_bytes([author; 32]),
            seq,
            id: OpId::from_bytes([id; 16]),
        };
        let state = |heads: &[Head]| State {
            conversation: ConversationId::from_bytes([1; 16]),
            heads: heads.to_vec(),
        };
        let (a, b) = (head(1, 5, 7), head(2, 9, 8));
        let code = state(&[a, b]).code();
        assert_eq!(code, state(&[b, a]).code());
        for other in [vec![a], vec![a, head(2, 9, 9)], vec![a, head(2, 10, 8)]] {
            assert_ne!(code, state(&other).code());
        }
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
