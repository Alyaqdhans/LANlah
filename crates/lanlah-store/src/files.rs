//! Files that were sent with messages, and what is on this computer of them.
//!
//! The database only knows where they are. A file is known by the hash of its content, so one
//! that was sent twice is there once.

use std::collections::HashMap;

use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::{BlobHash, ConversationId, OpId, PeerId};
use lanlah_wire::op::{Attachment, Body, Message, Timestamp};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::log::peer_row;
use crate::{Result, Store, StoreError};

/// Where the content of a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Whereabouts {
    /// It is the original of the user, who has sent it. Nobody else may touch it.
    Own,
    /// LANlah keeps it by itself, and may remove it again.
    Kept,
    /// The user wanted to have it in one of their folders, where it belongs to them.
    Saved,
    /// The user has only watched it. LANlah keeps what has come of it for a while, so nothing has to
    /// come twice. Versions before 1.1.0 take it for an original, which they never touch.
    Watched,
}

impl Whereabouts {
    const fn code(self) -> i64 {
        match self {
            Self::Own => 0,
            Self::Kept => 1,
            Self::Saved => 2,
            Self::Watched => 3,
        }
    }

    const fn from_code(code: i64) -> Self {
        match code {
            1 => Self::Kept,
            2 => Self::Saved,
            3 => Self::Watched,
            _ => Self::Own,
        }
    }
}

/// How somebody stands to a file that is only sent once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Standing {
    /// They may have it.
    Allowed,
    /// They have missed it and ask for it.
    Asks,
    /// They have asked in vain.
    Refused,
    /// They have got it.
    Served,
}

impl Standing {
    const fn code(self) -> i64 {
        match self {
            Self::Allowed => 0,
            Self::Asks => 1,
            Self::Refused => 2,
            Self::Served => 3,
        }
    }

    const fn from_code(code: i64) -> Self {
        match code {
            0 => Self::Allowed,
            1 => Self::Asks,
            3 => Self::Served,
            _ => Self::Refused,
        }
    }
}

/// What the user has picked out of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    /// Which files, in whatever way the owner of this database writes that down.
    pub files: Vec<u8>,
    /// How many bytes they have.
    pub size: u64,
    /// Whether all of them are here. The rest waits until the user wants more.
    pub is_here: bool,
}

/// What is on this computer of a file or folder, or is going to be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holding {
    /// The hash of its content, or of the listing of a folder.
    pub hash: BlobHash,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Its size in bytes.
    pub size: u64,
    /// Whose it is.
    pub place: Whereabouts,
    /// Where it is, or where it is going to be.
    pub path: String,
    /// What has arrived so far, in whatever way the owner of this database writes that down.
    /// Empty if that is nothing, and `None` once all of it is there.
    pub bookmark: Option<Vec<u8>>,
    /// What the user wants to have of a folder, if that is not all of it.
    pub picked: Option<Picked>,
    /// Whether the user wants the rest to wait.
    pub is_paused: bool,
    /// When anybody last looked at it.
    pub used: Timestamp,
}

impl Holding {
    const COLUMNS: &str = "content.hash, is_folder, size, place, path, bookmark, is_paused, used,
         picked, picked_size, is_settled";

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            hash: BlobHash::from_bytes(row.get(0)?),
            is_folder: row.get(1)?,
            size: row.get::<_, i64>(2)? as u64,
            place: Whereabouts::from_code(row.get(3)?),
            path: row.get(4)?,
            bookmark: row.get(5)?,
            is_paused: row.get(6)?,
            used: Timestamp::from_raw(row.get::<_, i64>(7)? as u64),
            picked: match row.get(8)? {
                Some(files) => Some(Picked {
                    files,
                    size: row.get::<_, i64>(9)? as u64,
                    is_here: row.get(10)?,
                }),
                None => None,
            },
        })
    }

    /// Whether all of it is there.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.bookmark.is_none()
    }

    /// Whether everything is there that the user wants to have of it.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.is_complete() || self.picked.as_ref().is_some_and(|picked| picked.is_here)
    }

    /// How many bytes it takes as soon as that is so.
    #[must_use]
    pub fn room(&self) -> u64 {
        let picked = self.picked.as_ref();
        picked.map_or(self.size, |picked| picked.size)
    }
}

/// A file that is wanted, and one of the messages it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sought {
    /// The hash of its content.
    pub hash: BlobHash,
    /// Where it was sent.
    pub of: AttachmentId,
    /// The conversation of that message.
    pub conversation: ConversationId,
    /// Where it stands there.
    pub place: Timestamp,
}

/// Something that was sent with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    /// The conversation of the message.
    pub conversation: ConversationId,
    /// Where the message stands there.
    pub place: Timestamp,
    /// Who has sent it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// The file.
    pub file: Attachment,
}

/// Notes which files belong to a message, together with the trailers of films.
pub(crate) fn attach(db: &Connection, row: i64, message: &Message) -> Result<()> {
    for (position, file) in message.files() {
        db.prepare_cached(
            "INSERT OR REPLACE INTO attachment (message, position, hash) VALUES (?1, ?2, ?3)",
        )?
        .execute(params![row, position, file.hash.as_bytes()])?;
    }
    Ok(())
}

/// A message has no files any more.
pub(crate) fn detach(db: &Connection, row: i64) -> Result<()> {
    for sql in [
        "DELETE FROM attachment WHERE message = ?1",
        "DELETE FROM standing WHERE message = ?1",
    ] {
        db.prepare_cached(sql)?.execute([row])?;
    }
    Ok(())
}

/// The row of the message that something was sent with, unless it has been deleted.
fn message_row(db: &Connection, of: AttachmentId) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached(
            "SELECT message FROM attachment JOIN op ON op.n = message
             WHERE op.id = ?1 AND position = ?2",
        )?
        .query_row(params![of.message.as_bytes(), of.position], |row| {
            row.get(0)
        })
        .optional()?)
}

impl Store {
    /// What was sent with a message, unless it has been deleted.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn attached(&self, of: AttachmentId) -> Result<Option<Attached>> {
        type Fields = ([u8; 16], [u8; 32], i64, i64, Vec<u8>);
        let found: Option<Fields> = self
            .db
            .prepare_cached(
                "SELECT conversation.id, peer.id, op.time, COALESCE(op.date, op.time), op.tail
                 FROM op
                 JOIN conversation ON conversation.n = op.conversation
                 JOIN peer ON peer.n = op.author
                 JOIN attachment ON attachment.message = op.n AND attachment.position = ?2
                 WHERE op.id = ?1 AND op.kind = 1",
            )?
            .query_row(params![of.message.as_bytes(), of.position], |row| {
                row.try_into()
            })
            .optional()?;
        let Some((conversation, author, place, time, tail)) = found else {
            return Ok(None);
        };
        let Some(Body::Posted(message)) = Body::read(&tail) else {
            return Err(StoreError::Damaged);
        };
        let mut files = message.files();
        let file = files.find(|(position, _)| *position == of.position);
        let (_, file) = file.ok_or(StoreError::Damaged)?;
        Ok(Some(Attached {
            conversation: ConversationId::from_bytes(conversation),
            place: Timestamp::from_raw(place as u64),
            author: PeerId::from_bytes(author),
            time: Timestamp::from_raw(time as u64),
            file,
        }))
    }

    /// Every message that a file belongs to, the newest one first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn attachments_of(&self, hash: BlobHash) -> Result<Vec<AttachmentId>> {
        let found = self
            .db
            .prepare_cached(
                "SELECT op.id, position FROM attachment JOIN op ON op.n = message
                 WHERE hash = ?1 AND kind = 1 ORDER BY time DESC, op.id DESC, position",
            )?
            .query_map([hash.as_bytes()], |row| {
                Ok(AttachmentId {
                    message: OpId::from_bytes(row.get(0)?),
                    position: row.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(found)
    }

    /// What is here of a file.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn holding(&self, hash: BlobHash) -> Result<Option<Holding>> {
        Ok(self
            .db
            .prepare_cached(&format!(
                "SELECT {} FROM content WHERE hash = ?1",
                Holding::COLUMNS
            ))?
            .query_row([hash.as_bytes()], Holding::read)
            .optional()?)
    }

    /// Notes what is here of a file.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn hold(&mut self, holding: &Holding) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT OR REPLACE INTO content
                     (hash, is_folder, size, place, path, bookmark, is_paused, used,
                      picked, picked_size, is_settled)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![
                holding.hash.as_bytes(),
                holding.is_folder,
                holding.size as i64,
                holding.place.code(),
                holding.path,
                holding.bookmark,
                holding.is_paused,
                holding.used.as_raw() as i64,
                holding.picked.as_ref().map(|picked| &picked.files),
                holding.picked.as_ref().map(|picked| picked.size as i64),
                holding.picked.as_ref().is_some_and(|picked| picked.is_here),
            ])?;
        self.db
            .prepare_cached("DELETE FROM dropped WHERE hash = ?1")?
            .execute([holding.hash.as_bytes()])?;
        Ok(())
    }

    /// Notes that a file was here and has made room for others, so that its messages can say so.
    /// That is over as soon as it is here again.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn note_dropped(&mut self, hash: BlobHash) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR IGNORE INTO dropped (hash) VALUES (?1)")?
            .execute([hash.as_bytes()])?;
        Ok(())
    }

    /// Whether a file was here and has made room for others.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn was_dropped(&self, hash: BlobHash) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached("SELECT 1 FROM dropped WHERE hash = ?1")?
            .exists([hash.as_bytes()])?)
    }

    /// Nobody asks any more about files whose messages are gone as well.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn forget_dropped(&mut self) -> Result<()> {
        self.db.execute(
            "DELETE FROM dropped WHERE NOT EXISTS (
                 SELECT 1 FROM attachment WHERE attachment.hash = dropped.hash)",
            [],
        )?;
        Ok(())
    }

    /// Somebody has looked at a file.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn mark_used(&mut self, hash: BlobHash, now: Timestamp) -> Result<()> {
        self.db
            .prepare_cached("UPDATE content SET used = MAX(used, ?2) WHERE hash = ?1")?
            .execute(params![hash.as_bytes(), now.as_raw() as i64])?;
        Ok(())
    }

    /// Forgets that a file is here. The file itself is not touched.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn release(&mut self, hash: BlobHash) -> Result<()> {
        self.db
            .prepare_cached("DELETE FROM content WHERE hash = ?1")?
            .execute([hash.as_bytes()])?;
        Ok(())
    }

    /// Files that do not belong to any message any more.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn orphans(&self) -> Result<Vec<Holding>> {
        self.holdings_where(
            "NOT EXISTS (SELECT 1 FROM attachment WHERE attachment.hash = content.hash)",
        )
    }

    /// Files of which something is missing that the user wants to have.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn unfinished(&self) -> Result<Vec<Holding>> {
        self.holdings_where("bookmark IS NOT NULL AND is_settled = 0")
    }

    /// Everything that is on this computer, or is going to be.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn all_holdings(&self) -> Result<Vec<Holding>> {
        self.holdings_where("1")
    }

    /// Everything that is wanted and has not arrived completely, with all messages it belongs
    /// to. What is new comes first. `only` looks for a single file.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn sought(&self, only: Option<BlobHash>, most: usize) -> Result<Vec<Sought>> {
        let only = only.map(|hash| *hash.as_bytes());
        Ok(self
            .db
            .prepare_cached(
                "SELECT attachment.hash, op.id, position, conversation.id, op.time
                 FROM content JOIN attachment USING (hash) JOIN op ON op.n = message
                 JOIN conversation ON conversation.n = op.conversation
                 WHERE bookmark IS NOT NULL AND is_paused = 0 AND is_settled = 0 AND kind = 1
                   AND (?1 IS NULL OR attachment.hash = ?1)
                 ORDER BY used DESC, attachment.hash, op.time DESC LIMIT ?2",
            )?
            .query_map(params![only, most as i64], |row| {
                Ok(Sought {
                    hash: BlobHash::from_bytes(row.get(0)?),
                    of: AttachmentId {
                        message: OpId::from_bytes(row.get(1)?),
                        position: row.get(2)?,
                    },
                    conversation: ConversationId::from_bytes(row.get(3)?),
                    place: Timestamp::from_raw(row.get::<_, i64>(4)? as u64),
                })
            })?
            .collect::<Result<_, _>>()?)
    }

    /// Everything that the user has only watched, what was watched last first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn watched(&self) -> Result<Vec<Holding>> {
        let code = Whereabouts::Watched.code();
        self.holdings_where(&format!("place = {code} ORDER BY used DESC, hash"))
    }

    /// How many bytes all files in some kind of place take, whether or not they have arrived
    /// completely.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn size_of(&self, place: Whereabouts) -> Result<u64> {
        let size: i64 = self
            .db
            .prepare_cached(
                "SELECT COALESCE(SUM(COALESCE(picked_size, size)), 0) FROM content
                 WHERE place = ?1",
            )?
            .query_row([place.code()], |row| row.get(0))?;
        Ok(size as u64)
    }

    /// Files that are too many, so they have to go: all that LANlah keeps by itself may take
    /// `most` bytes together, and in every group as much as it has agreed on, or `usual` bytes.
    /// What was not used for the longest time goes first, and what belongs to a pinned message
    /// at the very end.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn excess(&self, most: u64, usual: u64) -> Result<Vec<Holding>> {
        let groups = self.rooms(usual)?;
        let kept = Whereabouts::Kept.code();
        let least = groups.values().copied().fold(most, u64::min);
        if self.size_of(Whereabouts::Kept)? <= least {
            return Ok(Vec::new());
        }

        // The conversations of every file. Private ones have no limit of their own.
        let mut places: HashMap<[u8; 32], Vec<i64>> = HashMap::new();
        let mut query = self.db.prepare_cached(
            "SELECT DISTINCT content.hash, op.conversation FROM content
             JOIN attachment USING (hash) JOIN op ON op.n = attachment.message WHERE place = ?1",
        )?;
        let mut rows = query.query([kept])?;
        while let Some(row) = rows.next()? {
            places.entry(row.get(0)?).or_default().push(row.get(1)?);
        }
        let all = self.holdings_where(&format!(
            "place = {kept} ORDER BY EXISTS (
                 SELECT 1 FROM attachment JOIN state USING (message)
                 WHERE attachment.hash = content.hash AND pinned = 1
             ) DESC, used DESC, hash"
        ))?;
        let mut total = 0_u64;
        let mut totals: HashMap<i64, u64> = HashMap::new();
        let mut excess = Vec::new();
        for holding in all {
            // One group that has room for it is enough.
            let homes = places
                .get(holding.hash.as_bytes())
                .map_or(&[][..], |own| own);
            let fits = |home: &i64| {
                let taken = totals.get(home).copied().unwrap_or(0);
                let most = groups.get(home).copied().unwrap_or(u64::MAX);
                taken.saturating_add(holding.room()) <= most
            };
            if total.saturating_add(holding.room()) > most || !homes.iter().any(fits) {
                excess.push(holding);
                continue;
            }
            total += holding.room();
            for home in homes {
                *totals.entry(*home).or_default() += holding.room();
            }
        }
        excess.reverse();
        Ok(excess)
    }

    /// How many bytes files may take in every group.
    fn rooms(&self, usual: u64) -> Result<HashMap<i64, u64>> {
        let groups: Vec<i64> = self
            .db
            .prepare_cached("SELECT n FROM conversation WHERE peer IS NULL")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let room = |group| {
            let group_of = self.groups.get(&self.db, group)?;
            let room = group_of.and_then(|group| group.rules().room);
            Ok((
                group,
                room.map_or(usual, |mebibytes| u64::from(mebibytes) << 20),
            ))
        };
        groups.into_iter().map(room).collect()
    }

    fn holdings_where(&self, condition: &str) -> Result<Vec<Holding>> {
        Ok(self
            .db
            .prepare_cached(&format!(
                "SELECT {} FROM content WHERE {condition}",
                Holding::COLUMNS
            ))?
            .query_map([], Holding::read)?
            .collect::<Result<_, _>>()?)
    }

    // --- What is only sent once ----------------------------------------------------------

    /// Notes how somebody stands to a file that is only sent once, or that they have nothing
    /// to do with it any more.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be written.
    pub fn set_standing(
        &mut self,
        of: AttachmentId,
        peer: PeerId,
        standing: Option<Standing>,
    ) -> Result<()> {
        let Some(message) = message_row(&self.db, of)? else {
            return Ok(());
        };
        let tx = self.db.transaction()?;
        let peer = peer_row(&tx, peer)?;
        if let Some(standing) = standing {
            tx.prepare_cached("INSERT OR REPLACE INTO standing VALUES (?1, ?2, ?3, ?4)")?
                .execute(params![message, of.position, peer, standing.code()])?;
        } else {
            tx.prepare_cached(
                "DELETE FROM standing WHERE message = ?1 AND position = ?2 AND peer = ?3",
            )?
            .execute(params![message, of.position, peer])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// How everybody stands to a file that is only sent once, as far as that is known here.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn standings(&self, of: AttachmentId) -> Result<Vec<(PeerId, Standing)>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT peer.id, state FROM standing JOIN op ON op.n = message
                 JOIN peer ON peer.n = standing.peer
                 WHERE op.id = ?1 AND position = ?2 ORDER BY peer.id",
            )?
            .query_map(params![of.message.as_bytes(), of.position], |row| {
                let peer = PeerId::from_bytes(row.get(0)?);
                Ok((peer, Standing::from_code(row.get(1)?)))
            })?
            .collect::<Result<_, _>>()?)
    }

    /// What an author has sent only once and somebody has something to do with, the newest
    /// first, and how that person stands to it.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn standings_between(
        &self,
        author: PeerId,
        peer: PeerId,
        most: usize,
    ) -> Result<Vec<(AttachmentId, Standing)>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT op.id, position, state FROM standing JOIN op ON op.n = message
                 WHERE op.author = (SELECT n FROM peer WHERE id = ?1)
                   AND standing.peer = (SELECT n FROM peer WHERE id = ?2)
                 ORDER BY op.time DESC, op.id DESC, position LIMIT ?3",
            )?
            .query_map(
                params![author.as_bytes(), peer.as_bytes(), most as i64],
                |row| {
                    let of = AttachmentId {
                        message: OpId::from_bytes(row.get(0)?),
                        position: row.get(1)?,
                    };
                    Ok((of, Standing::from_code(row.get(2)?)))
                },
            )?
            .collect::<Result<_, _>>()?)
    }
}
