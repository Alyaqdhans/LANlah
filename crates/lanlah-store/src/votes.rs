//! What a group has agreed on.
//!
//! Members propose rules and vote on them. Whether a proposal has been accepted follows from
//! the operations alone, so everybody comes to the same result, no matter in which order
//! they have heard of the votes.

use std::collections::BTreeSet;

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

/// A rule that somebody has proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Its identifier.
    pub id: OpId,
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

/// Counts all votes of a conversation, oldest proposal first.
pub(crate) fn count(db: &Connection, conversation: i64, now: Timestamp) -> Result<Vec<Proposal>> {
    type Fields = ([u8; 16], [u8; 32], i64, Vec<u8>);
    let ops: Vec<Fields> = db
        .prepare_cached(
            "SELECT op.id, peer.id, op.time, op.tail FROM op JOIN peer ON peer.n = op.author
             WHERE conversation = ?1 AND kind IN (2, 5, -1) ORDER BY time, peer.id, seq",
        )?
        .query_map([conversation], |row| row.try_into())?
        .collect::<Result<_, _>>()?;
    let mut members: BTreeSet<PeerId> = BTreeSet::new();
    let mut proposals: Vec<Proposal> = Vec::new();
    for (id, author, time, tail) in ops {
        let Some(body) = Body::read(&tail) else {
            continue;
        };
        let author = PeerId::from_bytes(author);
        let time = Timestamp::from_raw(time as u64);
        match body {
            Body::GroupCreated { members: first, .. } => {
                members.extend(first);
                members.insert(author);
            }
            Body::MembersAdded { peers } => members.extend(peers),
            Body::MemberRemoved { peer } => {
                members.remove(&peer);
            }
            // Without members, there would be nobody to disagree.
            Body::Proposed { rule } if members.contains(&author) => {
                let ends = Timestamp::from_millis(time.as_millis() + VOTING.as_millis() as u64);
                let mut proposal = Proposal {
                    id: OpId::from_bytes(id),
                    author,
                    time,
                    rule,
                    ends,
                    agree: Vec::new(),
                    disagree: Vec::new(),
                    undecided: members.iter().copied().collect(),
                    outcome: Outcome::Open,
                };
                vote(&mut proposal, author, true, time);
                proposals.push(proposal);
            }
            Body::Voted { target, agrees } => {
                let voted = proposals.iter_mut().find(|proposal| proposal.id == target);
                if let Some(proposal) = voted
                    && proposal.outcome == Outcome::Open
                    && time <= proposal.ends
                {
                    vote(proposal, author, agrees, time);
                }
            }
            _ => {}
        }
    }
    for proposal in &mut proposals {
        if proposal.outcome == Outcome::Open && now > proposal.ends {
            proposal.outcome = Outcome::Expired;
        }
    }
    Ok(proposals)
}

/// Counts a vote, and finds out whether that decides it. Whoever was not a member when it was
/// proposed has none.
fn vote(proposal: &mut Proposal, voter: PeerId, agrees: bool, time: Timestamp) {
    let sides = [
        &mut proposal.agree,
        &mut proposal.disagree,
        &mut proposal.undecided,
    ];
    let mut may_vote = false;
    for side in sides {
        if let Some(position) = side.iter().position(|peer| *peer == voter) {
            side.remove(position);
            may_vote = true;
        }
    }
    if !may_vote {
        return;
    }
    // Whoever votes stands behind those who have done so before.
    if agrees {
        proposal.agree.push(voter);
    } else {
        proposal.disagree.push(voter);
    }
    let needed = proposal.needed();
    if proposal.agree.len() >= needed {
        proposal.outcome = Outcome::Accepted(time);
    } else if proposal.voters() - proposal.disagree.len() < needed {
        proposal.outcome = Outcome::Rejected;
    }
}

/// What holds in a conversation at the moment.
pub(crate) fn rules(db: &Connection, conversation: i64) -> Result<Rules> {
    let mut accepted: Vec<(Timestamp, OpId, Rule)> = count(db, conversation, Timestamp::now())?
        .into_iter()
        .filter_map(|proposal| match proposal.outcome {
            Outcome::Accepted(since) => Some((since, proposal.id, proposal.rule)),
            _ => None,
        })
        .collect();
    accepted.sort_by_key(|(since, id, _)| (*since, *id));
    let mut rules = Rules::default();
    for (_, _, rule) in accepted {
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
            Some(row) => count(&self.db, row, Timestamp::now()),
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
