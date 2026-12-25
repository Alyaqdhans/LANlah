//! Chat history, contacts and search, kept in a local SQLite database.
//!
//! The database holds the replicated operation log of every conversation plus
//! tables derived from it. Applying the same operations in any order leads to
//! the same derived state, so all members of a group end up seeing the same
//! conversation no matter whom they synchronised with, or when.

mod apply;
mod search;
mod view;

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use lanlah_wire::control::{Holdings, Profile};
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::{Identity, IdentityError, random_nonce};
use lanlah_wire::op::{Body, Header, Op, OpError, SignedOp, Timestamp};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

pub use crate::view::{
    Access, Content, Conversation, Entry, Kind, Original, Preview, Quote, Reaction,
};

/// Version stored in the database header, bumped with every migration.
const SCHEMA_VERSION: i64 = 1;

/// Something went wrong with the local database.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite reported an error.
    #[error("the database failed: {0}")]
    Database(#[from] rusqlite::Error),
    /// A stored value no longer decodes.
    #[error("stored data is damaged")]
    Damaged,
    /// The file belongs to a newer version of LANlah.
    #[error("the database was written by a newer version of LANlah")]
    TooNew,
    /// The operation is not valid.
    #[error(transparent)]
    Invalid(#[from] OpError),
    /// This person is not a member of the conversation.
    #[error("not a member of this conversation")]
    NotMember,
    /// No randomness for a new group.
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

/// Result alias for this crate.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// What applying an operation changed, so that a view can be refreshed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    /// The conversation affected.
    pub conversation: ConversationId,
    /// The timeline entry that was added or modified.
    pub entry: Option<OpId>,
    /// Whether that entry is new.
    pub added: bool,
    /// Whether the name, look or members of the conversation changed.
    pub conversation_changed: bool,
}

/// Outcome of offering a received operation to the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    /// It was new and has been applied.
    Applied(Change),
    /// It was already held.
    Known,
    /// Earlier operations by the same author are missing. Synchronise first.
    Gap,
    /// The author has no business in this conversation.
    Refused,
}

/// Local choices about a person. They are never sent to anyone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "all combinations are possible"
)]
pub struct PeerPreferences {
    /// A name only this user sees.
    pub nickname: Option<String>,
    /// Ignore this person entirely.
    pub blocked: bool,
    /// Keep this person at the top of lists.
    pub favorite: bool,
    /// Playback volume of their voice, where 1.0 is unchanged.
    pub volume: f32,
    /// Do not play their voice.
    pub muted: bool,
    /// Playback volume of what they show, where 1.0 is unchanged.
    pub show_volume: f32,
    /// Do not play what they show.
    pub show_muted: bool,
}

impl PeerPreferences {
    /// How loud their voice is played, from 0 to 2.
    #[must_use]
    pub fn voice(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume.clamp(0.0, 2.0)
        }
    }

    /// How loud the sound of what they show is played, from 0 to 2.
    #[must_use]
    pub fn show(&self) -> f32 {
        if self.show_muted {
            0.0
        } else {
            self.show_volume.clamp(0.0, 2.0)
        }
    }
}

impl Default for PeerPreferences {
    fn default() -> Self {
        Self {
            nickname: None,
            blocked: false,
            favorite: false,
            volume: 1.0,
            muted: false,
            show_volume: 1.0,
            show_muted: false,
        }
    }
}

/// Everything remembered about a person.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerRecord {
    /// Who it is.
    pub id: PeerId,
    /// Their profile when they were last online.
    pub profile: Profile,
    /// Local choices about them.
    pub preferences: PeerPreferences,
    /// When they were last online.
    pub last_seen: Timestamp,
    /// Where they were last reached.
    pub address: Option<SocketAddr>,
}

/// The local database.
#[derive(Debug)]
pub struct Store {
    db: Connection,
    me: PeerId,
}

impl Store {
    /// Opens the database at `path`, creating it if needed.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be used or belongs to a newer version.
    pub fn open(path: &Path, me: PeerId) -> Result<Self> {
        let db = Connection::open(path)?;
        // Readers never block the writer, and a power cut can lose the last
        // moments but never corrupts the file.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(db, me)
    }

    /// Opens a database that lives only in memory.
    ///
    /// # Errors
    ///
    /// Fails when SQLite cannot be initialised.
    pub fn in_memory(me: PeerId) -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?, me)
    }

    fn prepare(mut db: Connection, me: PeerId) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.set_prepared_statement_cache_capacity(64);
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0 => {
                let tx = db.transaction()?;
                tx.execute_batch(include_str!("schema.sql"))?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            SCHEMA_VERSION => {}
            _ => return Err(StoreError::TooNew),
        }
        Ok(Self { db, me })
    }

    /// Writes a new operation by this user.
    ///
    /// # Errors
    ///
    /// Fails when the user is not a member, the body exceeds protocol limits or
    /// the database cannot be written.
    pub fn append(
        &mut self,
        identity: &Identity,
        conversation: ConversationId,
        body: Body,
    ) -> Result<(Op, Change)> {
        let me = self.me;
        let tx = self.db.transaction()?;
        let latest = tx
            .prepare_cached("SELECT latest FROM conversation WHERE id = ?1")?
            .query_row([conversation.as_bytes()], |row| row.get::<_, i64>(0))
            .optional()?;
        let creates = matches!(body, Body::GroupCreated { .. });
        if latest.is_none() != creates {
            return Err(StoreError::NotMember);
        }
        let header = Header {
            conversation,
            author: me,
            seq: head(&tx, conversation, me)? + 1,
            time: Timestamp::after(Timestamp::from_raw(latest.unwrap_or(0) as u64)),
        };
        if !creates && !apply::may_act(&tx, &header)? {
            return Err(StoreError::NotMember);
        }
        let op = Op::sign(header, body, identity)?;
        let change = record(&tx, me, &op)?;
        tx.commit()?;
        Ok((op, change))
    }

    /// Starts a group and returns its first operation.
    ///
    /// # Errors
    ///
    /// Fails when the name or member list exceeds protocol limits or the
    /// database cannot be written.
    pub fn create_group(
        &mut self,
        identity: &Identity,
        name: String,
        emblem: String,
        members: Vec<PeerId>,
    ) -> Result<(Op, Change)> {
        let nonce = random_nonce()?;
        let conversation = ConversationId::group(self.me, &nonce);
        let members = members
            .into_iter()
            .filter(|peer| *peer != self.me)
            .collect();
        self.append(
            identity,
            conversation,
            Body::GroupCreated {
                nonce,
                name,
                emblem,
                members,
            },
        )
    }

    /// Makes sure the direct conversation with `peer` exists and is listed.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn open_direct(&mut self, peer: PeerId) -> Result<ConversationId> {
        let id = ConversationId::direct(self.me, peer);
        let tx = self.db.transaction()?;
        apply::create_direct(&tx, id, peer, Timestamp::now())?;
        tx.execute(
            "UPDATE conversation SET hidden = 0 WHERE id = ?1",
            [id.as_bytes()],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Offers an operation received from another peer.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written. A refused or premature
    /// operation is not an error; see [`Inserted`].
    pub fn insert(&mut self, op: &Op) -> Result<Inserted> {
        let me = self.me;
        let header = op.header();
        let tx = self.db.transaction()?;
        let head = head(&tx, header.conversation, header.author)?;
        if header.seq <= head {
            return Ok(Inserted::Known);
        }
        if header.seq != head + 1 {
            return Ok(Inserted::Gap);
        }
        if !apply::is_admissible(&tx, me, op)? {
            return Ok(Inserted::Refused);
        }
        let change = record(&tx, me, op)?;
        tx.commit()?;
        Ok(Inserted::Applied(change))
    }

    /// Summarises what this side holds of a conversation.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn holdings(&self, conversation: ConversationId) -> Result<Holdings> {
        let mut statement = self.db.prepare_cached(
            "SELECT author, MAX(seq) FROM op WHERE conversation = ?1 GROUP BY author",
        )?;
        let heads = statement
            .query_map([conversation.as_bytes()], |row| {
                Ok((
                    PeerId::from_bytes(row.get(0)?),
                    row.get::<_, i64>(1)? as u64,
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Holdings {
            conversation,
            heads,
        })
    }

    /// The oldest operations the other side lacks, at most `limit` of them.
    ///
    /// They are ordered so that applying them one by one never meets an
    /// operation whose author has not been introduced yet.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn missing(&self, theirs: &Holdings, limit: usize) -> Result<Vec<(Header, SignedOp)>> {
        let ours = self.holdings(theirs.conversation)?;
        let mut statement = self.db.prepare_cached(
            "SELECT signed FROM op WHERE conversation = ?1 AND author = ?2 AND seq > ?3
             ORDER BY seq LIMIT ?4",
        )?;
        let mut found = Vec::new();
        for (author, head) in ours.heads {
            let known = theirs
                .heads
                .iter()
                .find(|(peer, _)| *peer == author)
                .map_or(0, |(_, n)| *n);
            if known >= head {
                continue;
            }
            let rows = statement.query_map(
                params![
                    theirs.conversation.as_bytes(),
                    author.as_bytes(),
                    known as i64,
                    limit as i64
                ],
                |row| row.get::<_, Vec<u8>>(0),
            )?;
            for signed in rows {
                let op = apply::decode(&signed?)?;
                found.push((*op.header(), op.signed().clone()));
            }
        }
        found.sort_by_key(|(header, _)| (header.time, header.author, header.seq));
        found.truncate(limit);
        Ok(found)
    }

    /// Records how far this user has read a conversation.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn mark_read(&mut self, conversation: ConversationId, up_to: Timestamp) -> Result<()> {
        self.db
            .prepare_cached(
                "UPDATE conversation SET read_up_to = MAX(read_up_to, ?2) WHERE id = ?1",
            )?
            .execute(params![conversation.as_bytes(), up_to.as_raw() as i64])?;
        Ok(())
    }

    /// Silences or unsilences notifications of a conversation.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn set_muted(&mut self, conversation: ConversationId, muted: bool) -> Result<()> {
        self.db.execute(
            "UPDATE conversation SET muted = ?2 WHERE id = ?1",
            params![conversation.as_bytes(), muted],
        )?;
        Ok(())
    }

    /// Clears a conversation on this device and hides it until something new
    /// happens in it. Other members keep their copies.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn clear(&mut self, conversation: ConversationId) -> Result<()> {
        self.db.execute(
            "UPDATE conversation SET cleared = latest, read_up_to = latest, hidden = 1 WHERE id = ?1",
            [conversation.as_bytes()],
        )?;
        Ok(())
    }

    /// Everyone ever met.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn peers(&self) -> Result<Vec<PeerRecord>> {
        let mut statement = self
            .db
            .prepare_cached("SELECT id, profile, preferences, last_seen, address FROM peer")?;
        let peers = statement
            .query_map([], |row| {
                let profile: String = row.get(1)?;
                let preferences: String = row.get(2)?;
                let address: Option<String> = row.get(4)?;
                Ok(PeerRecord {
                    id: PeerId::from_bytes(row.get(0)?),
                    profile: serde_json::from_str(&profile).unwrap_or_default(),
                    preferences: serde_json::from_str(&preferences).unwrap_or_default(),
                    last_seen: Timestamp::from_raw(row.get::<_, i64>(3)? as u64),
                    address: address.and_then(|text| text.parse().ok()),
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(peers)
    }

    /// Remembers what a person looks like and where they were reached.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn save_peer(
        &mut self,
        id: PeerId,
        profile: &Profile,
        address: Option<SocketAddr>,
    ) -> Result<()> {
        let profile =
            serde_json::to_string(profile).map_err(|_unrepresentable| StoreError::Damaged)?;
        self.db
            .prepare_cached(
                "INSERT INTO peer (id, profile, last_seen, address) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET profile = excluded.profile,
                     last_seen = excluded.last_seen,
                     address = COALESCE(excluded.address, address)",
            )?
            .execute(params![
                id.as_bytes(),
                profile,
                Timestamp::now().as_raw() as i64,
                address.map(|a| a.to_string()),
            ])?;
        Ok(())
    }

    /// Stores local choices about a person.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn save_preferences(&mut self, id: PeerId, preferences: &PeerPreferences) -> Result<()> {
        let preferences =
            serde_json::to_string(preferences).map_err(|_unrepresentable| StoreError::Damaged)?;
        self.db
            .prepare_cached(
                "INSERT INTO peer (id, preferences) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET preferences = excluded.preferences",
            )?
            .execute(params![id.as_bytes(), preferences])?;
        Ok(())
    }
}

/// Highest sequence number held for an author, or zero.
fn head(tx: &Transaction<'_>, conversation: ConversationId, author: PeerId) -> Result<u64> {
    let head: Option<i64> = tx
        .prepare_cached("SELECT MAX(seq) FROM op WHERE conversation = ?1 AND author = ?2")?
        .query_row(params![conversation.as_bytes(), author.as_bytes()], |row| {
            row.get(0)
        })?;
    Ok(head.unwrap_or(0) as u64)
}

/// Appends an operation to the log and applies it.
fn record(tx: &Transaction<'_>, me: PeerId, op: &Op) -> Result<Change> {
    let header = op.header();
    let signed =
        postcard::to_stdvec(op.signed()).map_err(|_unrepresentable| StoreError::Damaged)?;
    let target = op.body().and_then(Body::target);
    tx.prepare_cached(
        "INSERT INTO op (id, conversation, author, seq, time, target, signed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?
    .execute(params![
        op.id().as_bytes(),
        header.conversation.as_bytes(),
        header.author.as_bytes(),
        header.seq as i64,
        header.time.as_raw() as i64,
        target.map(|id| *id.as_bytes()),
        signed,
    ])?;
    let change = apply::apply(tx, me, op)?;
    tx.prepare_cached("UPDATE conversation SET latest = MAX(latest, ?2) WHERE id = ?1")?
        .execute(params![
            header.conversation.as_bytes(),
            header.time.as_raw() as i64
        ])?;
    Ok(change)
}

#[cfg(test)]
mod tests;
