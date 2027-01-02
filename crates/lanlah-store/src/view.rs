//! Read models: conversations and timelines as an interface wants to show them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lanlah_wire::card::Card;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Attachment, Body, Message, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::govern::Group;
use crate::log::kind::{self, SHOWN};
use crate::log::{conversation_row, known_peer, own_number};
use crate::{Arrival, Charter, Keep, Matter, Proposal, Result, Store, StoreError, keep, search};

/// Characters kept of a message when it is quoted or previewed.
const EXCERPT: usize = 120;

/// Columns every timeline query selects, in the order [`Raw::read`] reads them.
const ENTRY: &str = concat!(
    "op.n, op.id, conversation.id, peer.id, op.time, COALESCE(op.date, op.time), op.kind,
     op.tail, edit.tail, COALESCE(state.deleted, 0), COALESCE(state.pinned, 0),
     op.conversation, ",
    own_number!(),
    ", op.arrived, via.id"
);
/// Where they come from.
const FROM: &str = "op JOIN conversation ON conversation.n = op.conversation
    JOIN peer ON peer.n = op.author LEFT JOIN state ON state.message = op.n
    LEFT JOIN op AS edit ON edit.n = state.edit LEFT JOIN peer AS via ON via.n = op.via";

/// What kind of conversation it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Between this user and one other person.
    Direct(PeerId),
    /// A named group.
    Group {
        /// Who created it.
        owner: PeerId,
        /// Its name.
        name: String,
        /// Emoji shown as its picture, possibly empty.
        emblem: String,
        /// Who may do what in it.
        charter: Arc<Charter>,
    },
}

impl Kind {
    /// Who may do what, if it is a group.
    #[must_use]
    pub const fn charter(&self) -> Option<&Arc<Charter>> {
        match self {
            Self::Direct(_) => None,
            Self::Group { charter, .. } => Some(charter),
        }
    }
}

/// How much of a conversation somebody may be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Everything.
    Full,
    /// What happened while they were a member, including their removal.
    Until(Timestamp),
    /// Nothing at all.
    Nothing,
}

impl Access {
    /// Whether something written at `time` may be handed over.
    #[must_use]
    pub fn covers(self, time: Timestamp) -> bool {
        match self {
            Self::Full => true,
            Self::Until(end) => time <= end,
            Self::Nothing => false,
        }
    }
}

/// What the user wants to be told about a conversation while they do something else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Interest {
    /// Everything that happens there.
    #[default]
    Everything,
    /// Only what is meant for them, such as answers to what they have written.
    Personal,
    /// Nothing at all.
    Nothing,
}

impl Interest {
    /// Older versions only know whether it is zero.
    pub(crate) const fn to_raw(self) -> i64 {
        match self {
            Self::Everything => 0,
            Self::Nothing => 1,
            Self::Personal => 2,
        }
    }

    const fn from_raw(raw: i64) -> Self {
        match raw {
            0 => Self::Everything,
            2 => Self::Personal,
            _ => Self::Nothing,
        }
    }
}

/// The newest thing said in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Who said it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// The beginning of the text.
    pub text: String,
    /// Names of the files sent along.
    pub files: Vec<String>,
    /// What they have proposed, if it is no message.
    pub matter: Option<Matter>,
}

/// A conversation as listed in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Its identifier.
    pub id: ConversationId,
    /// Direct or group.
    pub kind: Kind,
    /// Current members, including this user.
    pub members: Vec<PeerId>,
    /// Everybody who has ever been a member, in the order in which they came. It is the same for
    /// everybody, so it tells people with the same name apart.
    pub everybody: Vec<PeerId>,
    /// Whether this user is (still) a member.
    pub joined: bool,
    /// Newest message, if there is one.
    pub preview: Option<Preview>,
    /// Messages and proposals by others and missed calls since this user last read
    /// the conversation.
    pub unread: u32,
    /// How far this user has read.
    pub read_up_to: Timestamp,
    /// What the user wants to be told about it.
    pub interest: Interest,
    /// Whether it is hidden from the list.
    pub hidden: bool,
    /// When something last happened, for sorting.
    pub latest: Timestamp,
    /// Whether there was something before the first message, and why it is gone.
    pub forgotten: Option<Forgotten>,
    /// How many times something in it did not fit together, see [`crate::Chain::flaws`].
    pub flaws: u32,
    /// When this user can write the next message, if they have to wait for that.
    pub waits_until: Option<Timestamp>,
}

/// Why the beginning of a conversation is not here any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forgotten {
    /// The user has cleared it.
    Cleared,
    /// Others did not have it any more when this user came.
    Before,
    /// Messages are only kept for so long.
    Old(Keep),
}

/// The message another message answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    /// The quoted message.
    pub id: OpId,
    /// What it says, unless it was deleted or has not arrived yet.
    pub original: Option<Original>,
}

/// The gist of a quoted message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    /// Who said it.
    pub author: PeerId,
    /// Where it stands in the conversation.
    pub place: Timestamp,
    /// The beginning of the text.
    pub text: String,
    /// Names of the files sent along.
    pub files: Vec<String>,
}

/// One emoji and the people who chose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    /// The emoji.
    pub emoji: String,
    /// Who reacted, first come first served.
    pub peers: Vec<PeerId>,
}

/// Something that somebody has done with a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// Who it was.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// What they have done. Only the plugin of the card can read that.
    pub data: Vec<u8>,
}

/// A card, and everything that was done with it. Going through all of that in this order leads
/// everybody to the same result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dealt {
    /// The card as it was sent.
    pub card: Card,
    /// What has happened since, oldest first.
    pub moves: Vec<Move>,
}

/// What a timeline entry shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A message.
    Message {
        /// Its text.
        text: String,
        /// What it answers.
        reply: Option<Quote>,
        /// Files sent along.
        attachments: Vec<Attachment>,
        /// Whether the text was changed after sending.
        edited: bool,
        /// What a plugin draws instead of the text, and what was done with it.
        card: Option<Dealt>,
    },
    /// A message that was removed.
    Deleted,
    /// Something that happened to the group.
    Event(Body),
    /// Somebody proposed something, and this is how the vote is going.
    Proposal(Proposal),
}

/// What a message said at some point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// Since when.
    pub time: Timestamp,
    /// The text.
    pub text: String,
}

/// One entry in a conversation's timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its identifier.
    pub id: OpId,
    /// The conversation it belongs to.
    pub conversation: ConversationId,
    /// Where it stands there, which is behind everything that its author had seen. Whatever is
    /// about the order of entries goes by this and not by the time.
    pub place: Timestamp,
    /// Who caused it.
    pub author: PeerId,
    /// When, as far as anybody can tell. If the clock of somebody was wrong, that can be
    /// earlier than for the entry before.
    pub time: Timestamp,
    /// What it shows.
    pub content: Content,
    /// Whether it is pinned.
    pub pinned: bool,
    /// Reactions, in order of first use.
    pub reactions: Vec<Reaction>,
    /// Its number among everything that its author has done in this conversation.
    pub seq: u64,
    /// How it got here. Nothing if it was written here, or if nobody knows.
    pub arrival: Option<Arrival>,
}

/// An entry as stored, before quotes and reactions are looked up.
struct Raw {
    row: i64,
    id: [u8; 16],
    conversation: [u8; 16],
    author: [u8; 32],
    place: i64,
    time: i64,
    kind: i64,
    tail: Vec<u8>,
    edit: Option<Vec<u8>>,
    deleted: bool,
    pinned: bool,
    conversation_row: i64,
    seq: i64,
    arrived: Option<i64>,
    via: Option<[u8; 32]>,
}

impl Raw {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            row: row.get(0)?,
            id: row.get(1)?,
            conversation: row.get(2)?,
            author: row.get(3)?,
            place: row.get(4)?,
            time: row.get(5)?,
            kind: row.get(6)?,
            tail: row.get(7)?,
            edit: row.get(8)?,
            deleted: row.get(9)?,
            pinned: row.get(10)?,
            conversation_row: row.get(11)?,
            seq: row.get(12)?,
            arrived: row.get(13)?,
            via: row.get(14)?,
        })
    }

    /// The message as it is now, unless it was deleted.
    fn message(&self) -> Option<Message> {
        let Some(Body::Posted(mut message)) = Body::read(&self.tail).filter(|_| !self.deleted)
        else {
            return None;
        };
        if let Some(Body::Edited { text, .. }) = self.edit.as_deref().and_then(Body::read) {
            message.text = text;
        }
        Some(message)
    }
}

/// What was sent along is called.
fn names(message: &Message) -> Vec<String> {
    let files = message.attachments.iter();
    files.map(|file| file.name.clone()).collect()
}

/// The beginning of a text, on a single line. It shows if there was more.
pub(crate) fn excerpt(text: &str) -> String {
    let end = text.char_indices().nth(EXCERPT).map(|(end, _)| end);
    let start = end.map_or(text, |end| text[..end].trim_end());
    let line = start
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c });
    line.chain(end.map(|_| '…')).collect()
}

impl Store {
    /// All conversations this user is or was part of, most recently active
    /// first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn conversations(&self) -> Result<Vec<Conversation>> {
        let ids: Vec<[u8; 16]> = self
            .db
            .prepare_cached(
                "SELECT id FROM conversation AS c
                 WHERE peer IS NOT NULL
                    OR EXISTS (SELECT 1 FROM member WHERE conversation = c.n AND peer = ?1)
                 ORDER BY active DESC, created DESC",
            )?
            .query_map([known_peer(&self.db, self.me)?], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let mut conversations = Vec::with_capacity(ids.len());
        for id in ids {
            conversations.extend(self.conversation(ConversationId::from_bytes(id))?);
        }
        Ok(conversations)
    }

    /// One conversation, or `None` if it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn conversation(&self, id: ConversationId) -> Result<Option<Conversation>> {
        type Fields = (
            i64,
            Option<[u8; 32]>,
            Option<[u8; 32]>,
            String,
            String,
            i64,
            i64,
            i64,
            bool,
            i64,
            i64,
        );
        let fields: Option<Fields> = self
            .db
            .prepare_cached(
                "SELECT c.n, other.id, owner.id, name, emblem, active, read_up_to, muted, hidden,
                        created, cleared
                 FROM conversation AS c LEFT JOIN peer AS other ON other.n = c.peer
                 LEFT JOIN peer AS owner ON owner.n = c.owner
                 WHERE c.id = ?1",
            )?
            .query_row([id.as_bytes()], |row| row.try_into())
            .optional()?;
        let Some((
            row,
            peer,
            owner,
            name,
            emblem,
            active,
            read_up_to,
            interest,
            hidden,
            created,
            cleared,
        )) = fields
        else {
            return Ok(None);
        };

        let (kind, members, everybody) = match (peer, owner) {
            (Some(peer), _) => {
                let peer = PeerId::from_bytes(peer);
                let both = vec![self.me, peer];
                // Both of them have come at the same time.
                let mut everybody = both.clone();
                everybody.sort_unstable();
                (Kind::Direct(peer), both, everybody)
            }
            (None, Some(owner)) => {
                let owner = PeerId::from_bytes(owner);
                let group = self.groups.get(&self.db, row)?;
                let group = group.as_deref().ok_or(StoreError::Damaged)?;
                let charter = group.charter().ok_or(StoreError::Damaged)?;
                let kind = Kind::Group {
                    owner,
                    name,
                    emblem,
                    charter: Arc::clone(charter),
                };
                (kind, self.members(row)?, group.everybody())
            }
            (None, None) => return Err(StoreError::Damaged),
        };

        let unread = self
            .db
            .prepare_cached(
                "SELECT COUNT(*) FROM op LEFT JOIN state ON message = n
                 WHERE conversation = ?1 AND time > ?2 AND kind IN (1, 3, 5, -6)
                   AND author <> COALESCE(?3, 0) AND COALESCE(deleted, 0) = 0",
            )?
            .query_row(
                params![row, read_up_to, known_peer(&self.db, self.me)?],
                |row| row.get(0),
            )?;

        Ok(Some(Conversation {
            id,
            kind,
            joined: members.contains(&self.me),
            members,
            everybody,
            preview: self.preview(row, cleared)?,
            unread,
            read_up_to: Timestamp::from_raw(read_up_to as u64),
            interest: Interest::from_raw(interest),
            hidden,
            latest: Timestamp::from_raw(active.max(created) as u64),
            waits_until: self.waits_until(row)?,
            forgotten: self.forgotten(row, cleared)?,
            flaws: self
                .db
                .prepare_cached("SELECT COUNT(*) FROM flaw WHERE conversation = ?1")?
                .query_row([row], |row| row.get(0))?,
        }))
    }

    /// When this user can write the next message, if their role is not supposed to write that
    /// often.
    fn waits_until(&self, conversation: i64) -> Result<Option<Timestamp>> {
        let group = self.groups.get(&self.db, conversation)?;
        let charter = group.as_deref().and_then(Group::charter);
        let role = charter.and_then(|charter| charter.role(charter.role_of(self.me)));
        let Some(pause) = role.map(|role| role.pause).filter(|pause| *pause > 0) else {
            return Ok(None);
        };
        let last: Option<i64> = self
            .db
            .prepare_cached(
                "SELECT COALESCE(date, time) FROM op
                 WHERE conversation = ?1 AND author = ?2 AND kind = 1 ORDER BY seq DESC LIMIT 1",
            )?
            .query_row(
                params![conversation, known_peer(&self.db, self.me)?],
                |row| row.get(0),
            )
            .optional()?;
        let next =
            last.map(|last| Timestamp::from_raw(last as u64).shifted(i64::from(pause) * 1000));
        Ok(next.filter(|next| *next > self.clock.now()))
    }

    /// Why a part of a conversation is missing before the first message that is there, if that is
    /// so. Of several reasons, the one that says the most counts.
    fn forgotten(&self, conversation: i64, cleared: i64) -> Result<Option<Forgotten>> {
        let reason: Option<i64> = self
            .db
            .prepare_cached(
                "WITH first AS (SELECT COALESCE(
                     (SELECT time FROM op WHERE conversation = ?1 AND kind > 0 AND kind = 1
                      ORDER BY time LIMIT 1), 9223372036854775807) AS time)
                 SELECT MAX(reason) FROM (
                     SELECT CASE WHEN gone.time <= ?3 THEN 0 ELSE 1 + is_own END AS reason
                     FROM gone, first WHERE conversation = ?1 AND gone.time < first.time
                     UNION ALL SELECT CASE WHEN op.time <= ?3 THEN 0 ELSE 2 END
                     FROM first, log JOIN op USING (conversation, author, seq)
                     WHERE conversation = ?1 AND kind = ?2 AND op.time < first.time)",
            )?
            .query_row(params![conversation, kind::ANCHOR, cleared], |row| {
                row.get(0)
            })?;
        Ok(match reason {
            None => None,
            Some(0) => Some(Forgotten::Cleared),
            Some(1) => Some(Forgotten::Before),
            Some(_) => {
                let keep = keep::keep(&self.db, &self.groups, conversation, self.wishes)?;
                Some(Forgotten::Old(keep))
            }
        })
    }

    /// Current members of a group, in the order they joined.
    fn members(&self, group: i64) -> Result<Vec<PeerId>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT peer.id FROM member JOIN peer ON peer.n = member.peer
                 WHERE conversation = ?1 AND present = 1 ORDER BY time, peer.id",
            )?
            .query_map([group], |row| row.get(0).map(PeerId::from_bytes))?
            .collect::<Result<_, _>>()?)
    }

    /// The newest message of a conversation, shortened for a list.
    fn preview(&self, conversation: i64, cleared: i64) -> Result<Option<Preview>> {
        let newest = self
            .db
            .prepare_cached(&format!(
                "SELECT {ENTRY} FROM {FROM}
                 WHERE op.conversation = ?1 AND op.kind IN (1, 5, -6)
                   AND op.time > ?2 AND COALESCE(state.deleted, 0) = 0
                 ORDER BY op.time DESC, op.id DESC LIMIT 1"
            ))?
            .query_row([conversation, cleared], Raw::read)
            .optional()?;
        let Some(raw) = newest else {
            return Ok(None);
        };
        let matter = match Body::read(&raw.tail) {
            Some(Body::Proposed { rule }) => Some(Matter::Rule(rule)),
            Some(Body::Suggested { orders }) => Some(Matter::Orders(orders)),
            _ => None,
        };
        let message = raw.message().unwrap_or_default();
        Ok(Some(Preview {
            author: PeerId::from_bytes(raw.author),
            time: Timestamp::from_raw(raw.time as u64),
            text: excerpt(&message.text),
            files: names(&message),
            matter,
        }))
    }

    /// How much of a conversation `peer` may be given.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn access(&self, conversation: ConversationId, peer: PeerId) -> Result<Access> {
        // Holds even before anything was said.
        if conversation == ConversationId::direct(self.me, peer) {
            return Ok(Access::Full);
        }
        let (Some(row), Some(somebody)) = (
            conversation_row(&self.db, conversation)?,
            known_peer(&self.db, peer)?,
        ) else {
            return Ok(Access::Nothing);
        };
        let membership: Option<(bool, i64)> = self
            .db
            .prepare_cached(
                "SELECT present, time FROM member WHERE conversation = ?1 AND peer = ?2
                 UNION ALL SELECT 1, 0 FROM conversation WHERE n = ?1 AND peer IS NOT NULL AND ?3",
            )?
            .query_row(params![row, somebody, peer == self.me], |row| {
                row.try_into()
            })
            .optional()?;
        Ok(match membership {
            Some((true, _)) => Access::Full,
            Some((false, left)) => Access::Until(Timestamp::from_raw(left as u64)),
            None => Access::Nothing,
        })
    }

    /// Conversations that `peer` is or was part of together with this user.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn shared_with(&self, peer: PeerId) -> Result<Vec<ConversationId>> {
        let ids = self
            .db
            .prepare_cached(
                "SELECT id FROM conversation WHERE peer = ?1
                 UNION ALL SELECT conversation.id FROM member
                 JOIN conversation ON conversation.n = member.conversation
                 WHERE member.peer = ?1",
            )?
            .query_map([known_peer(&self.db, peer)?], |row| {
                row.get(0).map(ConversationId::from_bytes)
            })?
            .collect::<Result<_, _>>()?;
        Ok(ids)
    }

    /// About `limit` entries older than `before`, oldest first. If several were written at
    /// the same moment, none of them is left out, so there can be a few more.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn timeline(
        &self,
        conversation: ConversationId,
        before: Option<Timestamp>,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let before = before.map_or(i64::MAX, |time| time.as_raw() as i64);
        let row = conversation_row(&self.db, conversation)?;
        let mut entries = self.select(
            &format!(
                "op.conversation = ?1 AND {SHOWN}
                 AND op.time < ?2 AND op.time > conversation.cleared
                 AND op.time >= COALESCE((SELECT time FROM op
                     WHERE conversation = ?1 AND {SHOWN} AND time < ?2
                     ORDER BY time DESC LIMIT 1 OFFSET ?3), 0)
                 ORDER BY op.time DESC, op.id DESC"
            ),
            params![row, before, limit.saturating_sub(1) as i64],
        )?;
        entries.reverse();
        Ok(entries)
    }

    /// About `limit` entries newer than `after`, oldest first. As above, there can be a few
    /// more.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn newer(
        &self,
        conversation: ConversationId,
        after: Timestamp,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let found: Option<(i64, i64)> = self
            .db
            .prepare_cached("SELECT n, cleared FROM conversation WHERE id = ?1")?
            .query_row([conversation.as_bytes()], |row| row.try_into())
            .optional()?;
        let Some((row, cleared)) = found else {
            return Ok(Vec::new());
        };
        self.select(
            &format!(
                "op.conversation = ?1 AND {SHOWN} AND op.time > ?2
                 AND op.time <= COALESCE((SELECT time FROM op
                     WHERE conversation = ?1 AND {SHOWN} AND time > ?2
                     ORDER BY time LIMIT 1 OFFSET ?3), ?4)
                 ORDER BY op.time, op.id"
            ),
            params![
                row,
                cleared.max(after.as_raw() as i64),
                limit.saturating_sub(1) as i64,
                i64::MAX
            ],
        )
    }

    /// Whether there are entries before and after two points in time.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn goes_on(
        &self,
        conversation: ConversationId,
        before: Timestamp,
        after: Timestamp,
    ) -> Result<(bool, bool)> {
        let is_there = |condition: &str, time: Timestamp| -> Result<bool> {
            Ok(self
                .db
                .prepare_cached(&format!(
                    "SELECT 1 FROM op JOIN conversation ON conversation.n = op.conversation
                     WHERE conversation.id = ?1 AND {SHOWN} AND time > cleared AND {condition}"
                ))?
                .exists(params![conversation.as_bytes(), time.as_raw() as i64])?)
        };
        Ok((
            is_there("time < ?2", before)?,
            is_there("time > ?2", after)?,
        ))
    }

    /// One timeline entry, or `None` if it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn entry(&self, id: OpId) -> Result<Option<Entry>> {
        let found = self.select(&format!("op.id = ?1 AND {SHOWN}"), [id.as_bytes()])?;
        Ok(found.into_iter().next())
    }

    /// What a message has said until now, oldest first. The last one is what it says today.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn versions(&self, message: OpId) -> Result<Vec<Version>> {
        let found: Vec<(i64, Vec<u8>)> = self
            .db
            .prepare_cached(
                "SELECT COALESCE(date, time), tail FROM op AS changed
                 WHERE (id = ?1 AND kind = 1) OR (target = ?1 AND kind = -4
                     AND author = (SELECT author FROM op WHERE id = ?1))
                 ORDER BY time",
            )?
            .query_map([message.as_bytes()], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let versions = found.into_iter().filter_map(|(time, tail)| {
            let text = match Body::read(&tail)? {
                Body::Posted(message) => message.text,
                Body::Edited { text, .. } => text,
                _ => return None,
            };
            Some(Version {
                time: Timestamp::from_raw(time as u64),
                text,
            })
        });
        Ok(versions.collect())
    }

    /// Pinned messages, newest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn pinned(&self, conversation: ConversationId) -> Result<Vec<Entry>> {
        self.select(
            "conversation.id = ?1 AND op.kind = 1
             AND op.n IN (SELECT message FROM state WHERE pinned = 1)
             ORDER BY state.pin_time DESC, op.time DESC, op.id DESC",
            [conversation.as_bytes()],
        )
    }

    /// Messages that contain every word of `query`, newest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn search(
        &self,
        query: &str,
        conversation: Option<ConversationId>,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let words = search::words(query);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        // The index only knows which messages could be meant. Without it, all of them could.
        let expression = search::expression(&words);
        let scope = conversation.map(|id| *id.as_bytes());
        let candidates = if expression.is_some() {
            "op.n IN (SELECT rowid FROM message_text WHERE message_text MATCH ?1)"
        } else {
            "?1 IS NULL"
        };
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {ENTRY} FROM {FROM}
             WHERE {candidates} AND op.kind = 1
               AND COALESCE(state.deleted, 0) = 0
               AND (?2 IS NULL OR conversation.id = ?2) AND op.time > conversation.cleared
             ORDER BY COALESCE(op.date, op.time) DESC, op.id DESC"
        ))?;
        let mut rows = statement.query(params![expression, scope])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let raw = Raw::read(row)?;
            let Some(message) = raw.message() else {
                continue;
            };
            let names = message.attachments.iter().map(|file| file.name.as_str());
            let parts: Vec<&str> = std::iter::once(message.text.as_str())
                .chain(names)
                .collect();
            let text = search::fold(&parts.join("\n"));
            if words.iter().all(|word| text.contains(word.as_str())) {
                found.push(raw);
                if found.len() == limit {
                    break;
                }
            }
        }
        self.complete_all(&found)
    }

    fn select(&self, condition: &str, params: impl rusqlite::Params) -> Result<Vec<Entry>> {
        let raw: Vec<Raw> = self
            .db
            .prepare_cached(&format!("SELECT {ENTRY} FROM {FROM} WHERE {condition}"))?
            .query_map(params, Raw::read)?
            .collect::<Result<_, _>>()?;
        self.complete_all(&raw)
    }

    fn complete_all(&self, all: &[Raw]) -> Result<Vec<Entry>> {
        // Counting votes means going through all of them, so that happens once.
        let mut proposals: HashMap<i64, Vec<Proposal>> = HashMap::new();
        let shown: HashSet<OpId> = all.iter().map(|raw| OpId::from_bytes(raw.id)).collect();
        for raw in all {
            let is_proposal = matches!(raw.kind, kind::PROPOSAL | kind::MOTION);
            if is_proposal && !proposals.contains_key(&raw.conversation_row) {
                let row = raw.conversation_row;
                let is_shown = |id, _| shown.contains(&id);
                let now = self.clock.now();
                let group = self.groups.get(&self.db, row)?;
                let votes = group.map(|group| group.proposals(now, is_shown));
                proposals.insert(row, votes.unwrap_or_default());
            }
        }
        all.iter()
            .map(|raw| {
                let votes = proposals.get(&raw.conversation_row);
                self.complete(raw, votes.map_or(&[], Vec::as_slice))
            })
            .collect()
    }

    fn complete(&self, raw: &Raw, proposals: &[Proposal]) -> Result<Entry> {
        let id = OpId::from_bytes(raw.id);
        let content = if raw.deleted {
            Content::Deleted
        } else if raw.kind == kind::MESSAGE {
            let message = raw.message().ok_or(StoreError::Damaged)?;
            Content::Message {
                text: message.text,
                reply: match message.reply_to {
                    Some(id) => Some(self.quote(raw.conversation_row, id)?),
                    None => None,
                },
                attachments: message.attachments,
                edited: raw.edit.is_some(),
                card: match message.card {
                    Some(card) => Some(Dealt {
                        card,
                        moves: self.moves(raw.conversation_row, id)?,
                    }),
                    None => None,
                },
            }
        } else {
            let mut own = proposals.iter();
            match own.find(|proposal| proposal.id == id) {
                Some(proposal) => Content::Proposal(proposal.clone()),
                None => Content::Event(Body::read(&raw.tail).ok_or(StoreError::Damaged)?),
            }
        };
        Ok(Entry {
            id,
            conversation: ConversationId::from_bytes(raw.conversation),
            place: Timestamp::from_raw(raw.place as u64),
            author: PeerId::from_bytes(raw.author),
            time: Timestamp::from_raw(raw.time as u64),
            content,
            pinned: raw.pinned,
            reactions: self.reactions(raw.row)?,
            seq: raw.seq as u64,
            arrival: Arrival::read(raw.arrived, raw.via),
        })
    }

    /// Everything that was done with a card.
    fn moves(&self, conversation: i64, card: OpId) -> Result<Vec<Move>> {
        type Fields = ([u8; 32], i64, Vec<u8>);
        let found: Vec<Fields> = self
            .db
            .prepare_cached(
                "SELECT peer.id, COALESCE(op.date, op.time), op.tail
                 FROM op JOIN peer ON peer.n = op.author
                 WHERE op.target = ?1 AND +op.conversation = ?2 AND op.kind = -9
                 ORDER BY op.time, op.id",
            )?
            .query_map(params![card.as_bytes(), conversation], |row| row.try_into())?
            .collect::<Result<_, _>>()?;
        let moves = found.into_iter().filter_map(|(author, time, tail)| {
            let Some(Body::Moved { data, .. }) = Body::read(&tail) else {
                return None;
            };
            Some(Move {
                author: PeerId::from_bytes(author),
                time: Timestamp::from_raw(time as u64),
                data,
            })
        });
        Ok(moves.collect())
    }

    /// The quoted message, which must not come from another conversation.
    fn quote(&self, conversation: i64, id: OpId) -> Result<Quote> {
        let found = self
            .db
            .prepare_cached(&format!(
                "SELECT {ENTRY} FROM {FROM}
                 WHERE op.id = ?1 AND op.conversation = ?2 AND op.kind = 1"
            ))?
            .query_row(params![id.as_bytes(), conversation], Raw::read)
            .optional()?;
        let original = found.and_then(|raw| {
            let message = raw.message()?;
            Some(Original {
                author: PeerId::from_bytes(raw.author),
                place: Timestamp::from_raw(raw.place as u64),
                text: excerpt(&message.text),
                files: names(&message),
            })
        });
        Ok(Quote { id, original })
    }

    fn reactions(&self, message: i64) -> Result<Vec<Reaction>> {
        let mut statement = self.db.prepare_cached(
            "SELECT emoji, peer.id FROM reaction JOIN peer ON peer.n = author
             WHERE message = ?1 AND present = 1 ORDER BY time, peer.id, emoji",
        )?;
        let rows = statement.query_map([message], |row| {
            Ok((row.get::<_, String>(0)?, PeerId::from_bytes(row.get(1)?)))
        })?;
        let mut reactions: Vec<Reaction> = Vec::new();
        for row in rows {
            let (emoji, peer) = row?;
            match reactions
                .iter_mut()
                .find(|reaction| reaction.emoji == emoji)
            {
                Some(reaction) => reaction.peers.push(peer),
                None => reactions.push(Reaction {
                    emoji,
                    peers: vec![peer],
                }),
            }
        }
        Ok(reactions)
    }
}
