//! Chat history, contacts and search, kept in a local SQLite database.
//!
//! The database holds the replicated operation log of every conversation plus
//! tables derived from it. Applying the same operations in any order leads to
//! the same derived state, so all members of a group end up seeing the same
//! conversation no matter whom they synchronised with, or when.
//!
//! Nothing is kept for ever unless somebody wants that: [`Store::prune`] forgets what is
//! too old, and leaves a note about it so that it does not come back and nobody can claim
//! that something else was there.

mod apply;
mod audit;
mod charter;
mod copy;
mod dates;
mod files;
mod govern;
mod groups;
mod judge;
mod keep;
mod log;
mod migrate;
mod origin;
mod search;
mod view;
mod votes;

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use lanlah_wire::clock::Clock;
use lanlah_wire::control::{Holdings, Profile, Stretch, Style};
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::{Identity, IdentityError, random_nonce};
use lanlah_wire::nameplate::Nameplate;
use lanlah_wire::op::{Body, Context, Header, Known, Op, OpError, SignedOp, Timestamp};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::groups::Groups;
use crate::keep::Tidying;
use crate::log::{Hole, Place, Stored, kind};

pub use crate::audit::Audit;
pub use crate::charter::{
    Charter, Exception, Exile, Moment, Office, Reason, Refusal, Role, SILENCE, Verdict,
};
pub use crate::copy::{Brought, duplicate};
pub use crate::dates::ClockNote;
pub use crate::files::{Attached, Holding, Picked, Sought, Standing, Whereabouts};
pub use crate::groups::{Decree, Effect};
pub use crate::keep::{Keep, LAST, Pruned, Usage, Wishes};
pub use crate::log::{Chain, Doubt, Flaw, Knot};
pub use crate::origin::{Arrival, Origin, Tie, Tied};
pub use crate::search::fold;
pub use crate::view::{
    Access, Content, Conversation, Dealt, Entry, Forgotten, Interest, Kind, Move, Original,
    Preview, Quote, Reaction, Version,
};
pub use crate::votes::{Matter, Outcome, Proposal, Rules, Vote};

/// Version stored in the database header, bumped with every migration.
const SCHEMA_VERSION: i64 = 3;
/// How long one connection waits for another one that is writing.
const PATIENCE: Duration = Duration::from_secs(5);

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
    /// This person may not do that in this group.
    #[error("not allowed in this group: {0:?}")]
    NotAllowed(Refusal),
    /// No randomness for a new group.
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

/// Result alias for this crate.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// What applying an operation changed, so that a view can be refreshed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
pub struct Change {
    /// The conversation affected.
    pub conversation: ConversationId,
    /// The timeline entry that was added or modified.
    pub entry: Option<OpId>,
    /// Whether that entry is new.
    pub added: bool,
    /// Whether the name, look or members of the conversation changed.
    pub conversation_changed: bool,
    /// Whether files came with that entry, or may have gone with it.
    pub has_files: bool,
    /// Whether it is known better now when others were written.
    pub has_new_dates: bool,
    /// Whether others that were here already count now, or do not count any more.
    pub has_shifted: bool,
    /// Messages with files among those that count now.
    pub revived: Vec<OpId>,
}

/// Outcome of offering a received operation to the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inserted {
    /// It was new and has been applied.
    Applied(Change),
    /// It was already held, or is too old to be kept.
    Known,
    /// Earlier operations by the same author are missing. Synchronise first.
    Gap,
    /// The author has no business in this conversation, at least not yet.
    Refused,
    /// The author has written something else with the same number.
    Conflict,
}

/// Operations that somebody does not have any more, right before one that they hand over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Claim {
    /// Which ones.
    pub stretch: Stretch,
    /// The fingerprint of the last one.
    pub id: OpId,
    /// When it was written.
    pub time: Timestamp,
}

/// An operation that somebody hands over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handed {
    /// The operation.
    pub op: Op,
    /// What they say about those right before it, if they do not have them any more.
    pub claim: Option<Claim>,
    /// Who it is, which is not always who wrote it. Nobody if it does not matter.
    pub via: Option<PeerId>,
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
    /// How soon what they show is seen, if it is not up to them.
    pub show_style: Option<Style>,
    /// Do not list them until they can be seen again.
    pub removed: bool,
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
            show_style: None,
            removed: false,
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
    /// Their name as they have signed it, if it has come this far.
    pub nameplate: Option<Nameplate>,
    /// The number of the colour that their line has, if they have ever said so.
    pub tint: Option<u8>,
}

/// The local database.
#[derive(Debug)]
pub struct Store {
    db: Connection,
    me: PeerId,
    /// What the user wants for all conversations.
    wishes: Wishes,
    clock: Clock,
    /// What holds in every group.
    groups: Groups,
    tidying: Tidying,
    /// Messages with files that nobody could have fetched yet.
    taken_over: Vec<OpId>,
    /// Whether the user has their identity on another computer as well.
    is_shared: bool,
}

/// What everything has to know that applies operations.
#[derive(Clone, Copy, Debug)]
struct Scope<'a> {
    me: PeerId,
    /// What holds in every group.
    groups: &'a Groups,
    /// Whether the user is just writing them. Then they have to count.
    is_own: bool,
    /// What the user wants for all conversations.
    wishes: Wishes,
    now: Timestamp,
    /// Whether that is known to be right.
    is_sure: bool,
    /// Who hands them over, unless they are written here.
    via: Option<PeerId>,
}

impl<'a> Scope<'a> {
    fn new(me: PeerId, groups: &'a Groups, wishes: Wishes, clock: &Clock) -> Self {
        Self {
            me,
            groups,
            is_own: false,
            wishes,
            now: clock.now(),
            is_sure: clock.is_sure(),
            via: None,
        }
    }
}

impl Store {
    /// Opens the database at `path`, creating it if needed.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be used or belongs to a newer version.
    pub fn open(path: &Path, me: PeerId) -> Result<Self> {
        let db = Connection::open(path)?;
        // Without this, the file would never become smaller. It only has an effect before
        // there is anything in it.
        db.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        // Readers never block the writer, and a power cut can lose the last
        // moments but never corrupts the file.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        // What has been deleted is overwritten and not just marked.
        db.pragma_update(None, "secure_delete", "ON")?;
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
        db.busy_timeout(PATIENCE)?;
        db.set_prepared_statement_cache_capacity(128);
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let mut taken_over = Vec::new();
        match version {
            0 => {
                let tx = db.transaction()?;
                tx.execute_batch(include_str!("schema.sql"))?;
                tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
                tx.commit()?;
            }
            1 => taken_over = migrate::from_1(&mut db, me)?,
            2 => taken_over = migrate::from_2(&mut db, me)?,
            SCHEMA_VERSION => {}
            _ => return Err(StoreError::TooNew),
        }
        migrate::add_columns(&mut db)?;
        log::peer_row(&db, me)?;
        migrate::read_more(&mut db, me)?;
        migrate::forget_monologue(&mut db, me)?;
        let is_shared = copy::settle(&db, &mut taken_over)?;
        Ok(Self {
            db,
            me,
            wishes: Wishes::default(),
            clock: Clock::default(),
            groups: Groups::default(),
            tidying: Tidying::default(),
            taken_over,
            is_shared,
        })
    }

    /// Messages whose files are not here because nobody could have fetched them before: a
    /// version that did not know what to do with files has written them down, or they come
    /// from another computer. There are only some at the first start after that.
    pub fn taken_over(&mut self) -> Vec<OpId> {
        std::mem::take(&mut self.taken_over)
    }

    /// Whether the user may also have written something on another computer.
    #[must_use]
    pub const fn is_shared(&self) -> bool {
        self.is_shared
    }

    /// Goes by another clock than that of the computer.
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    #[cfg(test)]
    fn scope(&self) -> Scope<'_> {
        Scope::new(self.me, &self.groups, self.wishes, &self.clock)
    }

    /// Writes a new operation by this user.
    ///
    /// # Errors
    ///
    /// Fails when the user is not a member or may not do that, the body exceeds protocol limits
    /// or the database cannot be written.
    pub fn append(
        &mut self,
        identity: &Identity,
        conversation: ConversationId,
        body: Body,
    ) -> Result<(Op, Change)> {
        self.write(identity, conversation, body, true)
    }

    /// Writes a new operation, whether or not it counts, like somebody who does not care.
    #[cfg(test)]
    fn pretend(
        &mut self,
        identity: &Identity,
        conversation: ConversationId,
        body: Body,
    ) -> Result<(Op, Change)> {
        self.write(identity, conversation, body, false)
    }

    fn write(
        &mut self,
        identity: &Identity,
        conversation: ConversationId,
        body: Body,
        has_to_count: bool,
    ) -> Result<(Op, Change)> {
        let written = self.write_down(identity, conversation, body, has_to_count);
        if written.is_err() {
            // It may have been about the group, and does not hold after all.
            self.groups.forget();
        }
        written
    }

    fn write_down(
        &mut self,
        identity: &Identity,
        conversation: ConversationId,
        body: Body,
        is_own: bool,
    ) -> Result<(Op, Change)> {
        let scope = Scope {
            is_own,
            ..Scope::new(self.me, &self.groups, self.wishes, &self.clock)
        };
        let tx = self.db.transaction()?;
        let known: Option<(i64, i64)> = tx
            .prepare_cached("SELECT n, latest FROM conversation WHERE id = ?1")?
            .query_row([conversation.as_bytes()], |row| row.try_into())
            .optional()?;
        let creates = matches!(body, Body::GroupCreated { .. });
        if known.is_none() != creates {
            return Err(StoreError::NotMember);
        }
        let (row, latest) = known.unwrap_or_default();
        let place = Place {
            conversation: row,
            author: log::peer_row(&tx, scope.me)?,
        };
        let time = scope.now.after(Timestamp::from_raw(latest as u64));
        let newest = log::tip(&tx, place)?;
        let before = log::leap(&tx, place, newest, time)?;
        let header = Header {
            conversation,
            author: scope.me,
            seq: before.map_or(0, |tip| tip.seq as u64) + 1,
            time,
        };
        // Somebody whose clock is ahead decides on the place, but not on the time.
        let date = if scope.is_to_come(header.time) {
            scope.now
        } else {
            header.time
        };
        let known = match body.is_about_the_group() {
            true if creates => Some(Known::default()),
            true => Some(log::known(&tx, place)?),
            false => None,
        };
        let context = Context {
            date,
            known,
            links: log::links(&tx, place, newest, before)?,
        };
        let op = Op::sign_in(context, header, body, identity)?;
        let change = record(&tx, &scope, &op, before)?;
        // Otherwise that has happened already.
        let has_leapt = |newest: &log::Tip| before.is_some_and(|tip| tip.seq > newest.seq);
        if let Some(newest) = newest.filter(has_leapt) {
            settle(&tx, &scope, place, newest.seq)?;
        }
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
        let now = self.clock.now();
        let tx = self.db.transaction()?;
        apply::create_direct(&tx, id, peer, now)?;
        tx.execute(
            "UPDATE conversation SET hidden = 0 WHERE id = ?1",
            [id.as_bytes()],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Makes sure that there is a place for a direct conversation, without showing it.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn expect_direct(&mut self, peer: PeerId) -> Result<()> {
        let id = ConversationId::direct(self.me, peer);
        if log::conversation_row(&self.db, id)?.is_none() {
            let now = self.clock.now();
            let tx = self.db.transaction()?;
            apply::create_direct(&tx, id, peer, now)?;
            tx.execute(
                "UPDATE conversation SET hidden = 1 WHERE id = ?1",
                [id.as_bytes()],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Whether an operation is here, or was and is not wanted any more.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn holds(&self, conversation: ConversationId, author: PeerId, seq: u64) -> Result<bool> {
        let (Some(conversation), Some(author)) = (
            log::conversation_row(&self.db, conversation)?,
            log::known_peer(&self.db, author)?,
        ) else {
            return Ok(false);
        };
        let place = Place {
            conversation,
            author,
        };
        let seq = i64::try_from(seq).unwrap_or(i64::MAX);
        let is_reached = log::tip(&self.db, place)?.is_some_and(|tip| tip.seq >= seq);
        Ok(is_reached && log::hole_at(&self.db, place, seq)?.is_none_or(|hole| hole.is_own))
    }

    /// Offers an operation received from another peer.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written. A refused or premature
    /// operation is not an error; see [`Inserted`].
    pub fn insert(&mut self, op: &Op, via: Option<PeerId>) -> Result<Inserted> {
        let all = self.insert_all(&[Handed {
            op: op.clone(),
            claim: None,
            via,
        }])?;
        Ok(all.into_iter().next().unwrap_or(Inserted::Known))
    }

    /// Offers several operations at once, which is a lot faster.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn insert_all(&mut self, ops: &[Handed]) -> Result<Vec<Inserted>> {
        let scope = Scope::new(self.me, &self.groups, self.wishes, &self.clock);
        let tx = self.db.transaction()?;
        let mut outcomes = Vec::with_capacity(ops.len());
        for Handed { op, claim, via } in ops {
            let scope = Scope { via: *via, ..scope };
            outcomes.push(insert(&tx, &scope, op, claim.as_ref()));
        }
        let outcomes: Result<Vec<Inserted>> = outcomes.into_iter().collect();
        let outcomes = outcomes.and_then(|outcomes| {
            tx.commit()?;
            Ok(outcomes)
        });
        if outcomes.is_err() {
            // Nothing of that was written down.
            self.groups.forget();
        }
        outcomes
    }

    /// Summarises what this side holds of a conversation, for versions before 0.4.0.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn holdings(&self, conversation: ConversationId) -> Result<Holdings> {
        let state = self.state(conversation, Access::Full)?;
        let heads = state.heads.iter().map(|head| (head.author, head.seq));
        Ok(Holdings {
            conversation,
            heads: heads.collect(),
        })
    }

    /// The oldest operations the other side lacks, at most `limit` of them. This is for
    /// versions before 0.4.0, which cannot be told that something is gone.
    ///
    /// They are ordered so that applying them one by one never meets an
    /// operation whose author has not been introduced yet.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn missing(&self, theirs: &Holdings, limit: usize) -> Result<Vec<(Header, SignedOp)>> {
        let id = theirs.conversation;
        let Some(row) = log::conversation_row(&self.db, id)? else {
            return Ok(Vec::new());
        };
        let mut statement = self.db.prepare_cached(&format!(
            "SELECT {} FROM op JOIN peer ON peer.n = op.author
             WHERE conversation = ?1 AND author = ?2 AND seq > ?3 ORDER BY seq LIMIT ?4",
            Stored::COLUMNS
        ))?;
        let mut found = Vec::new();
        for head in self.state(id, Access::Full)?.heads {
            let heads = &mut theirs.heads.iter();
            let known = heads.find(|(peer, _)| *peer == head.author);
            let known = known.map_or(0, |(_, seq)| *seq);
            if known >= head.seq {
                continue;
            }
            let Some(author) = log::known_peer(&self.db, head.author)? else {
                continue;
            };
            let rows = statement
                .query_map(params![row, author, known as i64, limit as i64], |row| {
                    Stored::read(id, row)
                })?;
            for (stored, next) in rows.zip(known + 1..) {
                let stored = stored?;
                // They could not do anything with what comes after a gap.
                let Some(signed) = stored.signed()?.filter(|_| stored.header.seq == next) else {
                    break;
                };
                found.push((stored.header, signed));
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

    /// Remembers what the user wants to be told about a conversation.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn set_interest(&mut self, conversation: ConversationId, interest: Interest) -> Result<()> {
        self.db.execute(
            "UPDATE conversation SET muted = ?2 WHERE id = ?1",
            params![conversation.as_bytes(), interest.to_raw()],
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
            // Others are only mentioned somewhere.
            .prepare_cached(
                "SELECT id, profile, preferences, last_seen, address, nameplate, tint FROM peer
                 WHERE last_seen > 0 OR preferences <> '{}' OR nameplate IS NOT NULL",
            )?;
        let peers = statement
            .query_map([], |row| {
                let profile: String = row.get(1)?;
                let preferences: String = row.get(2)?;
                let address: Option<String> = row.get(4)?;
                let nameplate: Option<Vec<u8>> = row.get(5)?;
                Ok(PeerRecord {
                    id: PeerId::from_bytes(row.get(0)?),
                    profile: serde_json::from_str(&profile).unwrap_or_default(),
                    preferences: serde_json::from_str(&preferences).unwrap_or_default(),
                    last_seen: Timestamp::from_raw(row.get::<_, i64>(3)? as u64),
                    address: address.and_then(|text| text.parse().ok()),
                    nameplate: nameplate.and_then(|bytes| postcard::from_bytes(&bytes).ok()),
                    tint: row.get(6)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(peers)
    }

    /// Remembers what a person looks like, where they were reached, and when they were seen last.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn save_peer(
        &mut self,
        id: PeerId,
        profile: &Profile,
        address: Option<SocketAddr>,
        last_seen: Timestamp,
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
                last_seen.as_raw() as i64,
                address.map(|a| a.to_string()),
            ])?;
        Ok(())
    }

    /// Remembers which colour the line of somebody has.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn save_tint(&mut self, id: PeerId, tint: u8) -> Result<()> {
        self.db
            .prepare_cached("UPDATE peer SET tint = ?2 WHERE id = ?1")?
            .execute(params![id.as_bytes(), tint])?;
        Ok(())
    }

    /// Remembers what a person calls themselves, whoever has passed it on.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn save_nameplate(&mut self, plate: &Nameplate) -> Result<()> {
        let profile = serde_json::to_string(&plate.profile);
        let profile = profile.map_err(|_unrepresentable| StoreError::Damaged)?;
        let signed = postcard::to_stdvec(plate).map_err(|_unrepresentable| StoreError::Damaged)?;
        self.db
            .prepare_cached(
                "INSERT INTO peer (id, profile, nameplate) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET profile = excluded.profile,
                     nameplate = excluded.nameplate",
            )?
            .execute(params![plate.peer.as_bytes(), profile, signed])?;
        Ok(())
    }

    /// Everybody who is or was in a group that `peer` is in, and whether they still are.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn companions(&self, peer: PeerId) -> Result<Vec<(PeerId, bool)>> {
        let companions = self
            .db
            .prepare_cached(
                "SELECT peer.id, max(other.present) FROM peer
                 JOIN member AS other ON other.peer = peer.n
                 JOIN member AS own ON own.conversation = other.conversation
                 WHERE own.present AND own.peer = (SELECT n FROM peer WHERE id = ?1)
                 GROUP BY peer.n ORDER BY peer.id",
            )?
            .query_map([peer.as_bytes()], |row| {
                Ok((PeerId::from_bytes(row.get(0)?), row.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        Ok(companions)
    }

    /// Forgets somebody the user has never talked to: how they look, where they were reached and when,
    /// and every choice about them. Returns false if they have written something that is still here
    /// or are in a group, because nobody could read that without their name.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn forget_peer(&mut self, id: PeerId) -> Result<bool> {
        let tx = self.db.transaction()?;
        let Some(peer) = log::known_peer(&tx, id)? else {
            return Ok(true);
        };
        // A place for messages that nobody has written is of no use without them.
        tx.execute(
            "DELETE FROM conversation AS own WHERE peer = ?1
                 AND NOT EXISTS (SELECT 1 FROM op WHERE op.conversation = own.n)
                 AND NOT EXISTS (SELECT 1 FROM log WHERE log.conversation = own.n)
                 AND NOT EXISTS (SELECT 1 FROM gone WHERE gone.conversation = own.n)
                 AND NOT EXISTS (SELECT 1 FROM expected WHERE expected.conversation = own.n)",
            [peer],
        )?;
        let gone = tx.execute(
            "DELETE FROM peer WHERE n = ?1
                 AND NOT EXISTS (SELECT 1 FROM conversation WHERE peer = ?1 OR owner = ?1)
                 AND NOT EXISTS (SELECT 1 FROM op WHERE author = ?1 OR via = ?1)
                 AND NOT EXISTS (SELECT 1 FROM log WHERE author = ?1)
                 AND NOT EXISTS (SELECT 1 FROM gone WHERE author = ?1)
                 AND NOT EXISTS (SELECT 1 FROM flaw WHERE author = ?1)
                 AND NOT EXISTS (SELECT 1 FROM member WHERE peer = ?1)
                 AND NOT EXISTS (SELECT 1 FROM reaction WHERE author = ?1)
                 AND NOT EXISTS (SELECT 1 FROM standing WHERE peer = ?1)",
            [peer],
        )?;
        tx.commit()?;
        Ok(gone > 0)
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

/// Offers an operation to the log.
fn insert(db: &Connection, scope: &Scope<'_>, op: &Op, claim: Option<&Claim>) -> Result<Inserted> {
    let header = op.header();
    let seq = i64::try_from(header.seq).map_err(|_absurd| OpError::OutOfLimits)?;
    let place = match (
        log::conversation_row(db, header.conversation)?,
        log::known_peer(db, header.author)?,
    ) {
        (Some(conversation), Some(author)) => Some(Place {
            conversation,
            author,
        }),
        _ => None,
    };
    let before = match place {
        Some(place) => log::tip(db, place)?,
        None => None,
    };
    let newest = before.map_or(0, |tip| tip.seq);

    if let Some(place) = place.filter(|_| seq <= newest) {
        let known: Option<[u8; 16]> = db
            .prepare_cached(
                "SELECT id FROM op WHERE conversation = ?1 AND author = ?2 AND seq = ?3",
            )?
            .query_row([place.conversation, place.author, seq], |row| row.get(0))
            .optional()?;
        if let Some(known) = known {
            if known == *op.id().as_bytes() {
                return Ok(Inserted::Known);
            }
            log::doubt(db, place, header.seq, Doubt::Split, scope.now)?;
            return Ok(Inserted::Conflict);
        }
        // Somebody still had what a third person did not have any more.
        let (groups, wishes) = (scope.groups, scope.wishes);
        let limit = keep::too_old(db, groups, place.conversation, wishes, scope.now)?;
        let is_over = limit.is_over(op.date(), header.time);
        let hole = log::hole_at(db, place, seq)?;
        let Some(hole) = hole.filter(|hole| !hole.is_own && !is_over) else {
            return Ok(Inserted::Known);
        };
        if !apply::is_admissible(db, scope, op)? {
            return Ok(Inserted::Refused);
        }
        log::split(db, place, hole, op)?;
        return Ok(Inserted::Applied(record(db, scope, op, before)?));
    }

    if seq != newest + 1 {
        // The number of this operation is signed, so there must have been that many. What it
        // says about the one before has to fit as well.
        let claim = claim.filter(|claim| {
            let stretch = claim.stretch;
            let previous = op.links().and_then(|links| links.previous);
            stretch.author == header.author
                && stretch.first as i64 <= newest + 1
                && stretch.last.saturating_add(1) == header.seq
                && previous.is_none_or(|previous| previous == claim.id)
        });
        let Some(claim) = claim else {
            return Ok(Inserted::Gap);
        };
        if !apply::is_admissible(db, scope, op)? {
            return Ok(Inserted::Refused);
        }
        let place = Place {
            conversation: log::conversation_row(db, header.conversation)?
                .ok_or(StoreError::NotMember)?,
            author: log::peer_row(db, header.author)?,
        };
        let hole = Hole {
            first: newest + 1,
            last: seq - 1,
            id: claim.id,
            time: claim.time.as_raw() as i64,
            is_own: false,
        };
        log::dig(db, place, hole)?;
        let last = log::Tip {
            seq: hole.last,
            id: hole.id,
            time: hole.time.min(header.time.as_raw() as i64 - 1),
        };
        let change = record(db, scope, op, Some(last))?;
        if let Some(before) = before {
            settle(db, scope, place, before.seq)?;
        }
        return Ok(Inserted::Applied(change));
    }
    if !apply::is_admissible(db, scope, op)? {
        return Ok(Inserted::Refused);
    }
    Ok(Inserted::Applied(record(db, scope, op, before)?))
}

/// Writes an operation down that belongs there, and applies it.
fn record(db: &Connection, scope: &Scope<'_>, op: &Op, before: Option<log::Tip>) -> Result<Change> {
    let change = apply::apply(db, scope, op)?;
    let header = op.header();
    let place = Place {
        conversation: log::conversation_row(db, header.conversation)?
            .ok_or(StoreError::NotMember)?,
        author: log::peer_row(db, header.author)?,
    };
    log::tie(db, place, op, before, scope.now)?;
    if let Some(before) = before {
        // In a hole, it is this one that has another one behind it.
        settle(db, scope, place, before.seq.min(header.seq as i64))?;
    }
    Ok(change)
}

/// An operation is not the newest of its author, or not any more. If its content has been
/// deleted or it is too old, it does not have to wait any longer.
fn settle(db: &Connection, scope: &Scope<'_>, place: Place, seq: i64) -> Result<()> {
    type Fields = (i64, [u8; 16], i64, i64, bool, Option<[u8; 16]>);
    let found: Option<Fields> = db
        .prepare_cached(
            "SELECT op.n, op.id, op.time, op.kind, COALESCE(state.deleted, 0), op.target
             FROM op LEFT JOIN state ON state.message = op.n
             WHERE conversation = ?1 AND author = ?2 AND seq = ?3",
        )?
        .query_row([place.conversation, place.author, seq], |row| {
            row.try_into()
        })
        .optional()?;
    let Some((row, id, time, kind, is_deleted, target)) = found else {
        return Ok(());
    };
    match (kind, target) {
        (kind::ANCHOR, _) => {
            keep::drop(db, row)?;
            let hole = Hole {
                first: seq,
                last: seq,
                id: OpId::from_bytes(id),
                time,
                is_own: true,
            };
            log::dig(db, place, hole)?;
        }
        (kind::MESSAGE, _) if is_deleted => apply::forget_content(db, OpId::from_bytes(id))?,
        (kind::MOVE, Some(target)) => {
            // What was done with a card goes together with it.
            let target = OpId::from_bytes(target);
            if apply::is_deleted(db, place.conversation, target)? {
                apply::forget_content(db, target)?;
            }
        }
        (kind::EDIT, Some(target)) => {
            let group = scope.groups.get(db, place.conversation)?;
            let target = OpId::from_bytes(target);
            apply::forget_versions(db, group.as_deref(), place.conversation, target)?;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests;
