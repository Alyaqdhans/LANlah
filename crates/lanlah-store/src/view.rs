//! Read models: conversations and timelines as an interface wants to show them.

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Attachment, Body, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, StoreError, search};

/// Characters kept of a message when it is quoted or previewed.
const EXCERPT: usize = 120;

/// Columns every timeline query selects, in the order [`entry`] reads them.
const ENTRY: &str = "id, conversation, author, time, event, text, reply_to, attachments, edited, \
                     deleted, pinned";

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
    },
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

/// The newest thing said in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Who said it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// The beginning of the text.
    pub text: String,
    /// Number of files sent along.
    pub attachments: usize,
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
    /// Whether this user is (still) a member.
    pub joined: bool,
    /// Newest message, if there is one.
    pub preview: Option<Preview>,
    /// Messages by others and missed calls since this user last read the
    /// conversation.
    pub unread: u32,
    /// How far this user has read.
    pub read_up_to: Timestamp,
    /// Whether notifications are silenced.
    pub muted: bool,
    /// Whether it is hidden from the list.
    pub hidden: bool,
    /// When something last happened, for sorting.
    pub latest: Timestamp,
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
    /// When.
    pub time: Timestamp,
    /// The beginning of the text.
    pub text: String,
}

/// One emoji and the people who chose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    /// The emoji.
    pub emoji: String,
    /// Who reacted, first come first served.
    pub peers: Vec<PeerId>,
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
    },
    /// A message that was removed.
    Deleted,
    /// Something that happened to the group.
    Event(Body),
}

/// One entry in a conversation's timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its identifier.
    pub id: OpId,
    /// The conversation it belongs to.
    pub conversation: ConversationId,
    /// Who caused it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// What it shows.
    pub content: Content,
    /// Whether it is pinned.
    pub pinned: bool,
    /// Reactions, in order of first use.
    pub reactions: Vec<Reaction>,
}

/// An entry as stored, before quotes and reactions are looked up.
struct Raw {
    id: [u8; 16],
    conversation: [u8; 16],
    author: [u8; 32],
    time: i64,
    event: Option<Vec<u8>>,
    text: String,
    reply_to: Option<[u8; 16]>,
    attachments: Option<Vec<u8>>,
    edited: i64,
    deleted: bool,
    pinned: bool,
}

impl Raw {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            conversation: row.get(1)?,
            author: row.get(2)?,
            time: row.get(3)?,
            event: row.get(4)?,
            text: row.get(5)?,
            reply_to: row.get(6)?,
            attachments: row.get(7)?,
            edited: row.get(8)?,
            deleted: row.get(9)?,
            pinned: row.get(10)?,
        })
    }
}

fn excerpt(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .take(EXCERPT)
        .collect()
}

fn decode_attachments(encoded: Option<&[u8]>) -> Result<Vec<Attachment>> {
    encoded.map_or(Ok(Vec::new()), |bytes| {
        postcard::from_bytes(bytes).map_err(|_rejected| StoreError::Damaged)
    })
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
                    OR EXISTS (SELECT 1 FROM member WHERE conversation = c.id AND peer = ?1)
                 ORDER BY latest DESC, created DESC",
            )?
            .query_map([self.me.as_bytes()], |row| row.get(0))?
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
            Option<[u8; 32]>,
            Option<[u8; 32]>,
            String,
            String,
            i64,
            i64,
            bool,
            bool,
            i64,
            i64,
        );
        let fields: Option<Fields> = self
            .db
            .prepare_cached(
                "SELECT peer, owner, name, emblem, latest, read_up_to, muted, hidden, created, cleared
                 FROM conversation WHERE id = ?1",
            )?
            .query_row([id.as_bytes()], |row| row.try_into())
            .optional()?;
        let Some((peer, owner, name, emblem, latest, read_up_to, muted, hidden, created, cleared)) =
            fields
        else {
            return Ok(None);
        };

        let (kind, members) = match (peer, owner) {
            (Some(peer), _) => {
                let peer = PeerId::from_bytes(peer);
                (Kind::Direct(peer), vec![self.me, peer])
            }
            (None, Some(owner)) => {
                let owner = PeerId::from_bytes(owner);
                let kind = Kind::Group {
                    owner,
                    name,
                    emblem,
                };
                (kind, self.members(id)?)
            }
            (None, None) => return Err(StoreError::Damaged),
        };

        let missed = postcard::to_stdvec(&Body::Called { seconds: None })
            .map_err(|_unrepresentable| StoreError::Damaged)?;
        let unread = self
            .db
            .prepare_cached(
                "SELECT COUNT(*) FROM message WHERE conversation = ?1 AND time > ?2 AND author <> ?3
                 AND (event IS NULL OR event = ?4) AND deleted = 0",
            )?
            .query_row(
                params![id.as_bytes(), read_up_to, self.me.as_bytes(), missed],
                |row| row.get(0),
            )?;

        Ok(Some(Conversation {
            id,
            kind,
            joined: members.contains(&self.me),
            members,
            preview: self.preview(id, cleared)?,
            unread,
            read_up_to: Timestamp::from_raw(read_up_to as u64),
            muted,
            hidden,
            latest: Timestamp::from_raw(latest.max(created) as u64),
        }))
    }

    /// Current members of a group, in the order they joined.
    fn members(&self, group: ConversationId) -> Result<Vec<PeerId>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT peer FROM member WHERE conversation = ?1 AND present = 1 ORDER BY time, peer",
            )?
            .query_map([group.as_bytes()], |row| {
                row.get(0).map(PeerId::from_bytes)
            })?
            .collect::<Result<_, _>>()?)
    }

    /// The newest message of a conversation, shortened for a list.
    fn preview(&self, conversation: ConversationId, cleared: i64) -> Result<Option<Preview>> {
        type Fields = ([u8; 32], i64, String, Option<Vec<u8>>);
        let newest: Option<Fields> = self
            .db
            .prepare_cached(
                "SELECT author, time, text, attachments FROM message
                 WHERE conversation = ?1 AND event IS NULL AND deleted = 0 AND time > ?2
                 ORDER BY time DESC LIMIT 1",
            )?
            .query_row(params![conversation.as_bytes(), cleared], |row| {
                row.try_into()
            })
            .optional()?;
        let Some((author, time, text, attachments)) = newest else {
            return Ok(None);
        };
        Ok(Some(Preview {
            author: PeerId::from_bytes(author),
            time: Timestamp::from_raw(time as u64),
            text: excerpt(&text),
            attachments: decode_attachments(attachments.as_deref())?.len(),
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
        let membership: Option<(bool, i64)> = self
            .db
            .prepare_cached(
                "SELECT present, time FROM member WHERE conversation = ?1 AND peer = ?2
                 UNION ALL
                 SELECT 1, 0 FROM conversation WHERE id = ?1 AND peer IS NOT NULL AND ?2 = ?3",
            )?
            .query_row(
                params![conversation.as_bytes(), peer.as_bytes(), self.me.as_bytes()],
                |row| row.try_into(),
            )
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
                 UNION ALL SELECT conversation FROM member WHERE peer = ?1",
            )?
            .query_map([peer.as_bytes()], |row| {
                row.get(0).map(ConversationId::from_bytes)
            })?
            .collect::<Result<_, _>>()?;
        Ok(ids)
    }

    /// Up to `limit` entries older than `before`, oldest first.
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
        let mut entries = self.select(
            &format!(
                "SELECT {ENTRY} FROM message
                 WHERE conversation = ?1 AND time < ?2
                   AND time > (SELECT cleared FROM conversation WHERE id = ?1)
                 ORDER BY time DESC, id DESC LIMIT ?3"
            ),
            params![conversation.as_bytes(), before, limit as i64],
        )?;
        entries.reverse();
        Ok(entries)
    }

    /// Up to `limit` entries newer than `after`, oldest first.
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
        self.select(
            &format!(
                "SELECT {ENTRY} FROM message
                 WHERE conversation = ?1 AND time > ?2
                   AND time > (SELECT cleared FROM conversation WHERE id = ?1)
                 ORDER BY time, id LIMIT ?3"
            ),
            params![conversation.as_bytes(), after.as_raw() as i64, limit as i64],
        )
    }

    /// One timeline entry, or `None` if it does not exist.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn entry(&self, id: OpId) -> Result<Option<Entry>> {
        let found = self.select(
            &format!("SELECT {ENTRY} FROM message WHERE id = ?1"),
            [id.as_bytes()],
        )?;
        Ok(found.into_iter().next())
    }

    /// Pinned messages, newest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn pinned(&self, conversation: ConversationId) -> Result<Vec<Entry>> {
        self.select(
            &format!(
                "SELECT {ENTRY} FROM message WHERE conversation = ?1 AND pinned = 1
                 ORDER BY pin_time DESC"
            ),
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
        let scope = conversation.map(|id| *id.as_bytes());
        let visible = "deleted = 0 AND (?2 IS NULL OR conversation = ?2)
             AND time > (SELECT cleared FROM conversation c WHERE c.id = message.conversation)
             ORDER BY time DESC LIMIT ?3";
        if let Some(expression) = search::expression(query) {
            self.select(
                &format!(
                    "SELECT {ENTRY} FROM message
                     WHERE n IN (SELECT rowid FROM message_text WHERE message_text MATCH ?1)
                       AND {visible}"
                ),
                params![expression, scope, limit as i64],
            )
        } else {
            let folded = search::fold(query.trim());
            if folded.is_empty() {
                return Ok(Vec::new());
            }
            self.select(
                &format!(
                    "SELECT {ENTRY} FROM message
                     WHERE n IN (SELECT rowid FROM message_text WHERE instr(text, ?1) > 0)
                       AND {visible}"
                ),
                params![folded, scope, limit as i64],
            )
        }
    }

    fn select(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Entry>> {
        let raw: Vec<Raw> = self
            .db
            .prepare_cached(sql)?
            .query_map(params, Raw::read)?
            .collect::<Result<_, _>>()?;
        raw.into_iter().map(|raw| self.complete(raw)).collect()
    }

    fn complete(&self, raw: Raw) -> Result<Entry> {
        let id = OpId::from_bytes(raw.id);
        let conversation = ConversationId::from_bytes(raw.conversation);
        let content = if let Some(event) = raw.event {
            Content::Event(postcard::from_bytes(&event).map_err(|_rejected| StoreError::Damaged)?)
        } else if raw.deleted {
            Content::Deleted
        } else {
            Content::Message {
                text: raw.text,
                reply: match raw.reply_to {
                    Some(id) => Some(self.quote(conversation, OpId::from_bytes(id))?),
                    None => None,
                },
                attachments: decode_attachments(raw.attachments.as_deref())?,
                edited: raw.edited > 0,
            }
        };
        Ok(Entry {
            id,
            conversation,
            author: PeerId::from_bytes(raw.author),
            time: Timestamp::from_raw(raw.time as u64),
            content,
            pinned: raw.pinned,
            reactions: self.reactions(id)?,
        })
    }

    /// The quoted message, which must not come from another conversation.
    fn quote(&self, conversation: ConversationId, id: OpId) -> Result<Quote> {
        let original = self
            .db
            .prepare_cached(
                "SELECT author, time, text FROM message
                 WHERE id = ?1 AND conversation = ?2 AND event IS NULL AND deleted = 0",
            )?
            .query_row(params![id.as_bytes(), conversation.as_bytes()], |row| {
                Ok(Original {
                    author: PeerId::from_bytes(row.get(0)?),
                    time: Timestamp::from_raw(row.get::<_, i64>(1)? as u64),
                    text: excerpt(&row.get::<_, String>(2)?),
                })
            })
            .optional()?;
        Ok(Quote { id, original })
    }

    fn reactions(&self, message: OpId) -> Result<Vec<Reaction>> {
        let mut statement = self.db.prepare_cached(
            "SELECT emoji, author FROM reaction WHERE message = ?1 AND present = 1 ORDER BY time",
        )?;
        let rows = statement.query_map([message.as_bytes()], |row| {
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
