//! What a group has agreed on.
//!
//! Members propose rules and vote on them. Whether a proposal has been accepted follows from
//! the operations alone, so everybody comes to the same result, no matter in which order
//! they have heard of the votes.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Body, Rule, Timestamp, VOTING};
use rusqlite::Connection;

use crate::log;
use crate::{Keep, Result, Store};

/// How a vote has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It is still going on.
    Open,
    /// More than half of the members agreed, since this time.
    Accepted(Timestamp),
    /// So many disagreed that it cannot be accepted any more.
    Rejected,
    /// Too few have voted in time.
    Expired,
}

/// What somebody thinks of a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vote {
    /// Who it is.
    pub peer: PeerId,
    /// Whether they agree.
    pub agrees: bool,
    /// When they said so.
    pub time: Timestamp,
}

/// A rule that somebody has proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Its identifier.
    pub id: OpId,
    /// Where it stands in the conversation.
    pub place: Timestamp,
    /// Who proposed it.
    pub author: PeerId,
    /// When.
    pub time: Timestamp,
    /// The rule.
    pub rule: Rule,
    /// Until when everybody can vote.
    pub ends: Timestamp,
    /// Who agrees, the author included.
    pub agree: Vec<PeerId>,
    /// Who does not.
    pub disagree: Vec<PeerId>,
    /// Who could vote as well, but has not done so.
    pub undecided: Vec<PeerId>,
    /// Everybody's last word, whoever came first at the beginning.
    pub votes: Vec<Vote>,
    /// How it has ended.
    pub outcome: Outcome,
}

impl Proposal {
    /// How many people can vote.
    #[must_use]
    pub const fn voters(&self) -> usize {
        self.agree.len() + self.disagree.len() + self.undecided.len()
    }

    /// How many have to agree.
    #[must_use]
    pub const fn needed(&self) -> usize {
        self.voters() / 2 + 1
    }
}

/// The rules of a group. What nobody has decided on is missing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rules {
    /// For how long messages are kept.
    pub keep: Option<Keep>,
    /// How much room files that everybody keeps may take, in mebibytes.
    pub room: Option<u32>,
    /// From which size on a file is only sent once, in mebibytes.
    pub large: Option<u32>,
}

/// A vote while it is being counted. The members are shared by all proposals between which
/// nobody came or left, or a group with many of both would take a lot of memory.
struct Count {
    id: OpId,
    place: Timestamp,
    author: PeerId,
    time: Timestamp,
    rule: Rule,
    ends: Timestamp,
    members: Rc<BTreeSet<PeerId>>,
    /// Who has voted, whoever did so last at the end.
    votes: Vec<Vote>,
    outcome: Outcome,
    /// Where the vote stands that has decided it.
    decided: Timestamp,
}

impl Count {
    /// Counts a vote, and finds out whether that decides it. Whoever was not a member when it
    /// was proposed has none.
    fn vote(&mut self, voter: PeerId, agrees: bool, time: Timestamp, place: Timestamp) {
        if self.outcome != Outcome::Open || time > self.ends || !self.members.contains(&voter) {
            return;
        }
        self.decided = place;
        self.votes.retain(|vote| vote.peer != voter);
        self.votes.push(Vote {
            peer: voter,
            agrees,
            time,
        });
        let agree = self.votes.iter().filter(|vote| vote.agrees).count();
        let disagree = self.votes.len() - agree;
        let needed = self.members.len() / 2 + 1;
        if agree >= needed {
            self.outcome = Outcome::Accepted(time);
        } else if self.members.len() - disagree < needed {
            self.outcome = Outcome::Rejected;
        }
    }

    fn finish(self) -> Proposal {
        let who = |wanted: bool| {
            let votes = self.votes.iter().filter(|vote| vote.agrees == wanted);
            votes.map(|vote| vote.peer).collect::<Vec<_>>()
        };
        let has_voted = |peer: &&PeerId| self.votes.iter().any(|vote| vote.peer == **peer);
        let undecided = self.members.iter().filter(|peer| !has_voted(peer));
        Proposal {
            id: self.id,
            place: self.place,
            author: self.author,
            time: self.time,
            rule: self.rule,
            ends: self.ends,
            agree: who(true),
            disagree: who(false),
            undecided: undecided.copied().collect(),
            votes: self.votes,
            outcome: self.outcome,
        }
    }
}

/// Counts the votes of a conversation, oldest proposal first.
fn tally(db: &Connection, conversation: i64) -> Result<Vec<Count>> {
    type Fields = ([u8; 16], [u8; 32], i64, i64, Vec<u8>);
    // Everybody has to come to the same result, so only what somebody has signed counts and
    // no guess about when that was.
    let ops: Vec<Fields> = db
        .prepare_cached(
            "SELECT op.id, peer.id, op.time,
                    CASE WHEN is_guess THEN op.time ELSE COALESCE(op.date, op.time) END, op.tail
             FROM op JOIN peer ON peer.n = op.author
             WHERE conversation = ?1 AND kind IN (2, 5, -1) ORDER BY time, peer.id, seq",
        )?
        .query_map([conversation], |row| row.try_into())?
        .collect::<Result<_, _>>()?;
    let mut members: Rc<BTreeSet<PeerId>> = Rc::default();
    let mut counts: Vec<Count> = Vec::new();
    let mut numbers: HashMap<OpId, usize> = HashMap::new();
    for (id, author, place, time, tail) in ops {
        let Some(body) = Body::read(&tail) else {
            continue;
        };
        let author = PeerId::from_bytes(author);
        let place = Timestamp::from_raw(place as u64);
        let time = Timestamp::from_raw(time as u64);
        match body {
            Body::GroupCreated { members: first, .. } => {
                let members = Rc::make_mut(&mut members);
                members.extend(first);
                members.insert(author);
            }
            Body::MembersAdded { peers } => Rc::make_mut(&mut members).extend(peers),
            Body::MemberRemoved { peer } => {
                Rc::make_mut(&mut members).remove(&peer);
            }
            // Without members, there would be nobody to disagree.
            Body::Proposed { rule } if members.contains(&author) => {
                let id = OpId::from_bytes(id);
                let mut count = Count {
                    id,
                    place,
                    author,
                    time,
                    rule,
                    ends: Timestamp::from_millis(time.as_millis() + VOTING.as_millis() as u64),
                    members: Rc::clone(&members),
                    votes: Vec::new(),
                    outcome: Outcome::Open,
                    decided: place,
                };
                count.vote(author, true, time, place);
                numbers.insert(id, counts.len());
                counts.push(count);
            }
            Body::Voted { target, agrees } => {
                if let Some(number) = numbers.get(&target) {
                    counts[*number].vote(author, agrees, time, place);
                }
            }
            _ => {}
        }
    }
    Ok(counts)
}

/// Counts the votes of a conversation, oldest proposal first. Only what `is_wanted` is
/// returned.
pub(crate) fn count(
    db: &Connection,
    conversation: i64,
    now: Timestamp,
    is_wanted: impl Fn(OpId, Outcome) -> bool,
) -> Result<Vec<Proposal>> {
    let wanted = tally(db, conversation)?
        .into_iter()
        .filter_map(|mut count| {
            if count.outcome == Outcome::Open && now > count.ends {
                count.outcome = Outcome::Expired;
            }
            is_wanted(count.id, count.outcome).then(|| count.finish())
        });
    Ok(wanted.collect())
}

/// What holds in a conversation at the moment.
pub(crate) fn rules(db: &Connection, conversation: i64) -> Result<Rules> {
    let mut accepted = tally(db, conversation)?;
    accepted.retain(|count| matches!(count.outcome, Outcome::Accepted(_)));
    accepted.sort_by_key(|count| (count.decided, count.id));
    let mut rules = Rules::default();
    for Count { rule, .. } in accepted {
        match rule {
            Rule::Keep(_) => rules.keep = Keep::from_rule(rule),
            Rule::Room(mebibytes) => rules.room = Some(mebibytes),
            Rule::Large(mebibytes) => rules.large = Some(mebibytes),
            _ => {}
        }
    }
    Ok(rules)
}

impl Store {
    /// Everything that was ever proposed in a group, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn proposals(&self, conversation: ConversationId) -> Result<Vec<Proposal>> {
        match log::conversation_row(&self.db, conversation)? {
            Some(row) => count(&self.db, row, self.clock.now(), |_, _| true),
            None => Ok(Vec::new()),
        }
    }

    /// What the members of a group can vote on at the moment, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn open_proposals(&self, conversation: ConversationId) -> Result<Vec<Proposal>> {
        let is_open = |_, outcome| outcome == Outcome::Open;
        match log::conversation_row(&self.db, conversation)? {
            Some(row) => count(&self.db, row, self.clock.now(), is_open),
            None => Ok(Vec::new()),
        }
    }

    /// The rules of a group.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn rules(&self, conversation: ConversationId) -> Result<Rules> {
        match log::conversation_row(&self.db, conversation)? {
            Some(row) => rules(&self.db, row),
            None => Ok(Rules::default()),
        }
    }
}
