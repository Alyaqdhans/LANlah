//! What a group has agreed on.
//!
//! Members propose something and vote on it. Whether it has been accepted follows from the
//! operations alone, so everybody comes to the same result, no matter in which order they have
//! heard of the votes. [`govern`](crate::govern) goes through all of them.

use std::collections::BTreeSet;
use std::sync::Arc;

use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::{Rule, Timestamp};
use lanlah_wire::order::Order;

use crate::{Keep, Result, Store};

/// How a vote has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It is still going on.
    Open,
    /// More than half of those who can vote agreed, since this time.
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

/// What a vote is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matter {
    /// A rule for everybody.
    Rule(Rule),
    /// Something about the people in the group, which nobody can decide alone.
    Orders(Vec<Order>),
}

/// Something that somebody has proposed.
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
    /// What it is about.
    pub matter: Matter,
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

    /// Whether somebody can vote on it.
    #[must_use]
    pub fn is_voter(&self, peer: PeerId) -> bool {
        let mut voters = self.agree.iter().chain(&self.disagree);
        voters.any(|voter| *voter == peer) || self.undecided.contains(&peer)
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
    /// Whether the last messages stay, however old they are.
    pub last: Option<bool>,
}

impl Rules {
    /// What holds after all votes. The one that was decided last counts.
    pub(crate) fn of(counts: &[Count]) -> Self {
        let is_accepted = |count: &&Count| matches!(count.outcome, Outcome::Accepted(_));
        let mut accepted: Vec<&Count> = counts.iter().filter(is_accepted).collect();
        accepted.sort_by_key(|count| (count.decided, count.id));
        let mut rules = Self::default();
        for count in accepted {
            match count.matter {
                Matter::Rule(rule @ Rule::Keep(_)) => rules.keep = Keep::from_rule(rule),
                Matter::Rule(Rule::Room(mebibytes)) => rules.room = Some(mebibytes),
                Matter::Rule(Rule::Large(mebibytes)) => rules.large = Some(mebibytes),
                Matter::Rule(Rule::Last(stay)) => rules.last = Some(stay),
                _ => {}
            }
        }
        rules
    }
}

/// A vote while it is being counted.
#[derive(Clone, Debug)]
pub(crate) struct Count {
    pub(crate) id: OpId,
    pub(crate) place: Timestamp,
    pub(crate) author: PeerId,
    pub(crate) time: Timestamp,
    pub(crate) matter: Matter,
    pub(crate) ends: Timestamp,
    /// Shared by all proposals on which the same people can vote, or a group with many of both
    /// would take a lot of memory.
    pub(crate) voters: Arc<BTreeSet<PeerId>>,
    /// Who has voted, whoever did so last at the end.
    pub(crate) votes: Vec<Vote>,
    pub(crate) outcome: Outcome,
    /// Where the vote stands that has decided it.
    pub(crate) decided: Timestamp,
}

impl Count {
    /// Counts a vote, and finds out whether that decides it. Whoever could not vote when it was
    /// proposed still cannot. Returns whether it has just been accepted.
    pub(crate) fn vote(
        &mut self,
        voter: PeerId,
        agrees: bool,
        time: Timestamp,
        place: Timestamp,
    ) -> bool {
        if self.outcome != Outcome::Open || time > self.ends || !self.voters.contains(&voter) {
            return false;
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
        let needed = self.voters.len() / 2 + 1;
        if agree >= needed {
            self.outcome = Outcome::Accepted(time);
        } else if self.voters.len() - disagree < needed {
            self.outcome = Outcome::Rejected;
        }
        matches!(self.outcome, Outcome::Accepted(_))
    }

    /// How it stands at some time.
    pub(crate) fn outcome_at(&self, now: Timestamp) -> Outcome {
        if self.outcome == Outcome::Open && now > self.ends {
            Outcome::Expired
        } else {
            self.outcome
        }
    }

    pub(crate) fn finish(&self, outcome: Outcome) -> Proposal {
        let who = |wanted: bool| {
            let votes = self.votes.iter().filter(|vote| vote.agrees == wanted);
            votes.map(|vote| vote.peer).collect::<Vec<_>>()
        };
        let has_voted = |peer: &&PeerId| self.votes.iter().any(|vote| vote.peer == **peer);
        let undecided = self.voters.iter().filter(|peer| !has_voted(peer));
        Proposal {
            id: self.id,
            place: self.place,
            author: self.author,
            time: self.time,
            matter: self.matter.clone(),
            ends: self.ends,
            agree: who(true),
            disagree: who(false),
            undecided: undecided.copied().collect(),
            votes: self.votes.clone(),
            outcome,
        }
    }
}

impl Store {
    /// Everything that was ever proposed in a group, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn proposals(&self, conversation: ConversationId) -> Result<Vec<Proposal>> {
        let group = self.group(conversation)?;
        let now = self.clock.now();
        Ok(group.map_or_else(Vec::new, |group| group.proposals(now, |_, _| true)))
    }

    /// What the members of a group can vote on at the moment, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn open_proposals(&self, conversation: ConversationId) -> Result<Vec<Proposal>> {
        let is_open = |_, outcome| outcome == Outcome::Open;
        let group = self.group(conversation)?;
        let now = self.clock.now();
        Ok(group.map_or_else(Vec::new, |group| group.proposals(now, is_open)))
    }

    /// The rules of a group.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn rules(&self, conversation: ConversationId) -> Result<Rules> {
        let group = self.group(conversation)?;
        Ok(group.map_or_else(Rules::default, |group| group.rules()))
    }
}
