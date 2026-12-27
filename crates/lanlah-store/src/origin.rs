//! Where an operation comes from, and what holds it in its place.

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::Signature;
use lanlah_wire::op::{Body, Timestamp};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::log::{LEFT_OUT, Stored, own_number};
use crate::{Result, Store, StoreError, view};

/// How something got here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// When, by the clock that everything here goes by.
    pub time: Timestamp,
    /// Who has handed it over. That is not always who wrote it.
    pub via: PeerId,
}

impl Arrival {
    pub(crate) fn read(time: Option<i64>, via: Option<[u8; 32]>) -> Option<Self> {
        Some(Self {
            time: Timestamp::from_raw(time? as u64),
            via: PeerId::from_bytes(via?),
        })
    }
}

/// What is known about an operation that another one names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tied {
    /// Who wrote it.
    pub author: PeerId,
    /// Its number among everything that its author has done in this conversation.
    pub seq: u64,
    /// Where it stands in the conversation.
    pub place: Timestamp,
    /// The beginning of its text, if it is a message. Others only change something.
    pub text: Option<String>,
}

/// An operation that another one names, and so holds in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tie {
    /// Its identifier.
    pub id: OpId,
    /// Nothing if it is not here.
    pub known: Option<Tied>,
}

/// Everything about an operation that has nothing to do with what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Its identifier, which is also the fingerprint of everything in it.
    pub id: OpId,
    /// Who wrote it.
    pub author: PeerId,
    /// Its number among everything that its author has done in this conversation.
    pub seq: u64,
    /// How many operations stand before it, whether or not they are still here.
    pub before: u64,
    /// How many follow.
    pub after: u64,
    /// When it was written, as far as anybody can tell.
    pub time: Timestamp,
    /// How it got here. Nothing if it was written here, or if nobody knows.
    pub arrival: Option<Arrival>,
    /// Bytes that it takes on its way from one computer to another. Nothing if its content was
    /// deleted, as for the rest.
    pub size: Option<u64>,
    /// What its author has signed it with.
    pub signature: Option<Signature>,
    /// Whether that fits, which has just been checked again.
    pub is_genuine: bool,
    /// What its author had done and seen before. Versions before 0.4.0 did not say that.
    pub names: Vec<Tie>,
}

/// What somebody names.
fn tie(db: &Connection, id: OpId) -> Result<Tie> {
    type Fields = ([u8; 32], i64, i64, i64, Vec<u8>);
    let found: Option<Fields> = db
        .prepare_cached(concat!(
            "SELECT peer.id, ",
            own_number!(),
            ", op.time, kind, tail FROM op JOIN peer ON peer.n = author WHERE op.id = ?1"
        ))?
        .query_row([id.as_bytes()], |row| row.try_into())
        .optional()?;
    let known = found.map(|(author, seq, place, kind, tail)| Tied {
        author: PeerId::from_bytes(author),
        seq: seq as u64,
        place: Timestamp::from_raw(place as u64),
        text: match Body::read(&tail) {
            Some(Body::Posted(message)) if kind > 0 => Some(view::excerpt(&message.text)),
            _ => None,
        },
    });
    Ok(Tie { id, known })
}

impl Store {
    /// Everything about how an operation is kept, or nothing if it is not here.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn origin(&self, id: OpId) -> Result<Option<Origin>> {
        type Rest = (Option<i64>, Option<[u8; 32]>, i64, i64, i64);
        let read = |row: &Row<'_>| -> rusqlite::Result<(Stored, Rest)> {
            let conversation = ConversationId::from_bytes(row.get(6)?);
            let rest = (
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
                row.get(10)?,
                row.get(11)?,
            );
            Ok((Stored::read(conversation, row)?, rest))
        };
        let found = self
            .db
            .prepare_cached(&format!(
                "SELECT {}, conversation.id, arrived, via.id, COALESCE(op.date, op.time),
                        op.conversation, {}
                 FROM op JOIN peer ON peer.n = op.author
                 JOIN conversation ON conversation.n = op.conversation
                 LEFT JOIN peer AS via ON via.n = op.via WHERE op.id = ?1",
                Stored::COLUMNS,
                own_number!()
            ))?
            .query_row([id.as_bytes()], read)
            .optional()?;
        let Some((stored, (arrived, via, time, conversation, seq))) = found else {
            return Ok(None);
        };
        let place = stored.header.time.as_raw() as i64;
        let count = |sql: &str| -> Result<u64> {
            let mut statement = self.db.prepare_cached(sql)?;
            let facts = params![conversation, place, LEFT_OUT.as_bytes()];
            let count = statement.query_row(facts, |row| row.get(0));
            Ok(count.map(|count: i64| count as u64)?)
        };
        let before = count(
            "SELECT (SELECT COUNT(*) FROM op WHERE conversation = ?1 AND time < ?2)
                  + (SELECT COALESCE(SUM(last - first + 1), 0) FROM gone
                     WHERE conversation = ?1 AND time < ?2 AND id <> ?3)",
        )?;
        let after = count(
            "SELECT (SELECT COUNT(*) FROM op WHERE conversation = ?1 AND time > ?2)
                  + (SELECT COALESCE(SUM(last - first + 1), 0) FROM gone
                     WHERE conversation = ?1 AND time > ?2 AND id <> ?3)",
        )?;
        let mut origin = Origin {
            id,
            author: stored.header.author,
            seq: seq as u64,
            before,
            after,
            time: Timestamp::from_raw(time as u64),
            arrival: Arrival::read(arrived, via),
            size: None,
            signature: None,
            is_genuine: false,
            names: Vec::new(),
        };
        let Some(signed) = stored.signed()? else {
            return Ok(Some(origin));
        };
        let size = postcard::to_stdvec(&signed).map_err(|_rejected| StoreError::Damaged)?;
        origin.size = Some(size.len() as u64);
        origin.signature = Signature::from_slice(&stored.signature);
        let Ok(op) = signed.verify() else {
            return Ok(Some(origin));
        };
        origin.is_genuine = op.id() == id;
        let links = op.links().cloned().unwrap_or_default();
        let previous = links.previous.filter(|id| *id != LEFT_OUT);
        let names = previous.into_iter().chain(links.seen);
        origin.names = names.map(|id| tie(&self.db, id)).collect::<Result<_>>()?;
        Ok(Some(origin))
    }
}
