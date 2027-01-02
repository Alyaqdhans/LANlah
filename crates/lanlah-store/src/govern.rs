//! What follows from everything that has been decided in a group.
//!
//! Everybody goes through the same operations in the same order, which is that of their places,
//! and applies the same [rules](crate::charter). So all come to the same result, no matter in
//! which order the operations have arrived.
//!
//! Two people can decide something at the same moment without knowing about each other. For
//! most of it, the order is enough. But if somebody loses a power, they could still pretend to
//! have used it before. So an operation that takes something away also says how much of
//! everybody its author has seen. Whatever somebody has done with a power that they lose, and
//! that was not seen yet, has no effect. If two people take something away from each other,
//! the one who stands higher counts.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use lanlah_wire::id::{OpId, PeerId};
use lanlah_wire::op::{Body, Known, Timestamp, VOTING};
use lanlah_wire::order::{Order, Right, Rights, RoleId};

use crate::charter::{By, Charter, Demand, Level, Moment, Office, Refusal, Role};
use crate::votes::{Count, Matter, Outcome, Proposal, Rules};

/// An operation about a group, and all that matters about it.
#[derive(Clone, Debug)]
pub(crate) struct Act {
    pub(crate) id: OpId,
    pub(crate) author: PeerId,
    pub(crate) seq: u64,
    pub(crate) place: Timestamp,
    /// When it was written, as its author has signed it. Guesses are different for everybody.
    pub(crate) date: Timestamp,
    /// How much of everybody its author had seen. Versions before 0.8.0 do not say that.
    pub(crate) known: Option<Known>,
    pub(crate) body: Body,
}

impl Act {
    const fn key(&self) -> (Timestamp, PeerId, u64) {
        (self.place, self.author, self.seq)
    }
}

/// What has become of an operation about a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    /// It counts.
    Done,
    /// It would count, but nothing is different because of it. There is no reason to show it.
    Idle,
    /// Its author was not allowed to do that.
    Refused(Refusal),
    /// Its author was losing the power for it at the same moment.
    Overruled,
}

/// Since when somebody is a member, or is not any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Presence {
    pub(crate) is_present: bool,
    pub(crate) time: Timestamp,
    /// Who has added or removed them.
    pub(crate) by: PeerId,
}

/// Something that somebody has done with a power.
#[derive(Clone, Copy, Debug)]
struct Used {
    id: OpId,
    author: PeerId,
    seq: u64,
    /// How high they stood.
    level: Level,
    demand: Demand,
}

/// Somebody has lost a power. What they do with it from then on does not count, and neither does
/// what they had done with it unseen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cut {
    /// The last number that was seen.
    after: u64,
    /// Where it has happened. Everything behind that is judged by what holds there anyway.
    place: Timestamp,
    /// How high whoever has decided it stood. Nobody can undo what somebody above them has done.
    by: Level,
    /// What they could still do, and how high they stood from then on. Nothing if they were not
    /// members any more.
    rights: Rights,
    level: Option<Level>,
    /// Whether it is also about what they have said, because they are kept out.
    is_strict: bool,
}

/// Something that does not hold, because somebody above its author did not know about it.
#[derive(Clone, Copy, Debug)]
struct Clash {
    used: OpId,
    by: Level,
    /// Who that was. Nobody if it was a vote.
    author: Option<PeerId>,
}

/// Somebody says afterwards how much of somebody else holds.
#[derive(Clone, Copy, Debug)]
struct Hold {
    author: PeerId,
    seq: u64,
    peer: PeerId,
    up_to: u64,
}

/// Somebody whose operations have to be judged again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Suspect {
    pub(crate) peer: PeerId,
    /// Only those with a higher number.
    pub(crate) after: u64,
    /// Only those behind this place.
    pub(crate) since: Timestamp,
}

/// What an operation has changed about others that are here already.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Shift {
    /// Whatever stands behind this place has to be judged again.
    pub(crate) from: Option<Timestamp>,
    /// So does more by these people.
    pub(crate) suspects: Vec<Suspect>,
}

impl From<Timestamp> for Shift {
    fn from(place: Timestamp) -> Self {
        Self {
            from: Some(place),
            suspects: Vec::new(),
        }
    }
}

impl Shift {
    fn since(&mut self, place: Timestamp) {
        self.from = Some(self.from.map_or(place, |from| from.min(place)));
    }
}

/// Values of something, and since which place each of them has been there.
type Past<T> = Vec<(Timestamp, T)>;

/// The value that something had right before a place.
fn before<T>(past: &Past<T>, place: Timestamp) -> Option<&T> {
    let count = past.partition_point(|(since, _)| *since < place);
    past.get(count.checked_sub(1)?).map(|(_, value)| value)
}

/// What everything together leads to.
#[derive(Clone, Debug, Default)]
struct State {
    /// What holds now. Nothing as long as nobody has started the group.
    charter: Option<Arc<Charter>>,
    /// The last change to name or picture: where it stands, and whose it is.
    look: Option<(Timestamp, PeerId)>,
    presences: BTreeMap<PeerId, Presence>,
    offices: HashMap<PeerId, Past<Office>>,
    roles: HashMap<RoleId, Past<Role>>,
    cuts: HashMap<PeerId, Vec<Cut>>,
    used: Vec<Used>,
    counts: Vec<Count>,
    /// Where they are in that list.
    numbers: HashMap<OpId, usize>,
    fates: HashMap<OpId, Fate>,
}

/// A group, with everything that was ever decided in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Group {
    /// In the order of their places.
    acts: Vec<Act>,
    holds: Vec<Hold>,
    /// What does not hold although its author could do it, and who has decided that.
    overruled: HashMap<OpId, Option<PeerId>>,
    state: State,
    /// What everything would have led to before that was known, round by round.
    rounds: Vec<Round>,
}

/// One round of working out what holds.
#[derive(Clone, Debug)]
struct Round {
    /// What did not hold in it.
    overruled: HashMap<OpId, Option<PeerId>>,
    state: State,
}

/// Whose decision it is, and what they knew.
struct Decision<'a> {
    by: By,
    /// Whoever has written the operation that has decided it.
    author: PeerId,
    seq: u64,
    place: Timestamp,
    date: Timestamp,
    known: Option<&'a Known>,
}

impl Group {
    /// Goes through everything that has been decided in a group.
    pub(crate) fn new(mut acts: Vec<Act>) -> Self {
        acts.sort_by_key(Act::key);
        let mut group = Self {
            holds: acts.iter().flat_map(holds).collect(),
            acts,
            ..Self::default()
        };
        group.work_out();
        group
    }

    /// Something else has been decided.
    pub(crate) fn push(&mut self, act: Act) -> Shift {
        let place = act.place;
        let new = holds(&act);
        let mut old = State {
            cuts: self.state.cuts.clone(),
            presences: self.state.presences.clone(),
            ..State::default()
        };
        let is_newest = self.acts.last().is_none_or(|last| last.key() < act.key());
        if is_newest && new.is_empty() {
            // It only comes on top of everything else if nothing is in doubt because of it, and
            // nothing would have been in any earlier round. Otherwise, those who begin from
            // nothing would come to another result.
            let mut is_clear = true;
            for round in &mut self.rounds {
                let clashes = round.state.step(&act, &self.holds, &round.overruled);
                is_clear &= clashes.is_empty();
            }
            let clashes = self.state.step(&act, &self.holds, &self.overruled);
            is_clear &= clashes.is_empty();
            self.acts.push(act);
            if is_clear {
                return Shift {
                    suspects: self.state.suspects(&old),
                    ..Shift::from(place)
                };
            }
        } else {
            let at = self.acts.partition_point(|other| other.key() < act.key());
            self.holds.extend(new);
            self.acts.insert(at, act);
        }
        old.fates = std::mem::take(&mut self.state.fates);
        old.counts = std::mem::take(&mut self.state.counts);
        old.numbers = std::mem::take(&mut self.state.numbers);
        self.work_out();
        let mut shift = self.compare(&old);
        shift.since(place);
        shift
    }

    /// Finds out what everything together leads to.
    ///
    /// Whoever stands higher counts first. So it begins with those who took something away and
    /// stand above all others, leaves out what does not hold because of them, and goes on with
    /// the next ones, until nothing is in doubt any more.
    fn work_out(&mut self) {
        self.overruled.clear();
        self.rounds.clear();
        let mut ceiling: Option<Level> = None;
        loop {
            self.state = State::default();
            let mut clashes = Vec::new();
            for act in &self.acts {
                clashes.extend(self.state.step(act, &self.holds, &self.overruled));
            }
            clashes.retain(|clash| ceiling.is_none_or(|ceiling| clash.by < ceiling));
            let Some(highest) = clashes.iter().map(|clash| clash.by).max() else {
                return;
            };
            self.rounds.push(Round {
                overruled: self.overruled.clone(),
                state: std::mem::take(&mut self.state),
            });
            let first = clashes.iter().filter(|clash| clash.by == highest);
            self.overruled
                .extend(first.map(|clash| (clash.used, clash.author)));
            ceiling = Some(highest);
        }
    }

    /// What is different from before, as far as it matters for others.
    fn compare(&self, old: &State) -> Shift {
        let mut shift = Shift::default();
        for act in &self.acts {
            let fate = |state: &State| state.fates.get(&act.id).copied();
            if fate(old) != fate(&self.state) {
                shift.since(act.place);
                break;
            }
        }
        // A vote can end somewhere else because of somebody whose word was not known yet.
        for count in &self.state.counts {
            let before = old.numbers.get(&count.id).map(|at| &old.counts[*at]);
            let is_same = before.is_some_and(|before| {
                (before.outcome, before.decided) == (count.outcome, count.decided)
            });
            if matches!(count.matter, Matter::Orders(_)) && !is_same {
                shift.since(count.decided);
                if let Some(before) = before {
                    shift.since(before.decided);
                }
            }
        }
        shift.suspects = self.state.suspects(old);
        shift
    }

    // --- Looking ----------------------------------------------------------------------------

    /// What holds now.
    pub(crate) fn charter(&self) -> Option<&Arc<Charter>> {
        self.state.charter.as_ref()
    }

    /// The last change to name or picture: where it stands, and whose it is.
    pub(crate) fn look(&self) -> Option<(Timestamp, PeerId)> {
        self.state.look
    }

    /// Since when everybody is a member or not any more who has ever been mentioned.
    pub(crate) fn presences(&self) -> impl Iterator<Item = (PeerId, Presence)> {
        let presences = self.state.presences.iter();
        presences.map(|(peer, presence)| (*peer, *presence))
    }

    /// Everybody who has ever been a member, in the order in which they came for the first time. It
    /// is the same for everybody, and whoever goes keeps their place.
    pub(crate) fn everybody(&self) -> Vec<PeerId> {
        let mut known = BTreeSet::new();
        let mut everybody = Vec::with_capacity(self.state.presences.len());
        let done = |act: &&Act| matches!(self.fate(act.id), Some(Fate::Done | Fate::Idle));
        for act in self.acts.iter().filter(done) {
            let (first, others) = match &act.body {
                Body::GroupCreated { members, .. } => (Some(&act.author), members),
                Body::MembersAdded { peers } => (None, peers),
                _ => continue,
            };
            let new = first.into_iter().chain(others);
            everybody.extend(new.filter(|peer| known.insert(**peer)));
        }
        everybody
    }

    /// What has become of an operation about the group.
    pub(crate) fn fate(&self, id: OpId) -> Option<Fate> {
        self.state.fates.get(&id).copied()
    }

    /// Everything that was decided, oldest first.
    pub(crate) fn acts(&self) -> &[Act] {
        &self.acts
    }

    /// Everything that was ever proposed, oldest first, as far as it `is_wanted`.
    pub(crate) fn proposals(
        &self,
        now: Timestamp,
        is_wanted: impl Fn(OpId, Outcome) -> bool,
    ) -> Vec<Proposal> {
        let counts = self.state.counts.iter();
        let wanted = counts.filter_map(|count| {
            let outcome = count.outcome_at(now);
            is_wanted(count.id, outcome).then(|| count.finish(outcome))
        });
        wanted.collect()
    }

    /// The rules that the group has agreed on.
    pub(crate) fn rules(&self) -> Rules {
        Rules::of(&self.state.counts)
    }

    /// What was true about somebody right before a place.
    fn office_at(&self, peer: PeerId, place: Timestamp) -> Option<&Office> {
        before(self.state.offices.get(&peer)?, place)
    }

    fn role_at(&self, office: &Office, place: Timestamp) -> Option<&Role> {
        let past = self.state.roles.get(&office.role)?;
        before(past, place).or_else(|| past.first().map(|(_, role)| role))
    }

    /// Whether somebody may say something like that. `rights` is all that they need for it.
    ///
    /// That goes by the place at which it stands. Whoever was not a member when they wrote it,
    /// but is one now, was only away.
    pub(crate) fn may_say(&self, deed: &Deed, rights: Rights) -> Result<(), Refusal> {
        let presence = self.state.presences.get(&deed.author);
        let presence = presence.ok_or(Refusal::Outside)?;
        if !presence.is_present && deed.place > presence.time {
            return Err(Refusal::Outside);
        }
        let usual = Office::default();
        let office = self.office_at(deed.author, deed.place).unwrap_or(&usual);
        let moment = Moment::at(deed.date);
        if office.is_exiled(moment) || self.is_cut(deed, None) {
            return Err(Refusal::Exiled);
        }
        let given = office.rights(self.role_at(office, deed.place), moment);
        match rights.without(given).iter().next() {
            Some(missing) => Err(Refusal::Lacks(missing)),
            None => Ok(()),
        }
    }

    /// Whether somebody may use a power, for instance on something by somebody else, whom they
    /// have to stand above then.
    pub(crate) fn may_use(
        &self,
        deed: &Deed,
        power: Right,
        over: Option<PeerId>,
    ) -> Result<(), Refusal> {
        let office = self.office_at(deed.author, deed.place);
        let office = office.filter(|office| office.is_member);
        let office = office.ok_or(Refusal::Outside)?;
        let role = self.role_at(office, deed.place);
        if !office.rights(role, Moment::at(deed.date)).has(power) {
            return Err(Refusal::Lacks(power));
        }
        let over = over.map(|peer| {
            let usual = Office::default();
            let office = self.office_at(peer, deed.place).unwrap_or(&usual);
            office.level(peer, self.role_at(office, deed.place))
        });
        let level = office.level(deed.author, role);
        if over.is_some_and(|over| level <= over) {
            return Err(Refusal::TooHigh);
        }
        let demand = Demand {
            rights: power.into(),
            above: over,
        };
        if self.is_cut(deed, Some((&demand, level))) {
            return Err(Refusal::Lacks(power));
        }
        Ok(())
    }

    /// Whether something was not known when its author lost the power for it, or was kept out.
    fn is_cut(&self, deed: &Deed, used: Option<(&Demand, Level)>) -> bool {
        let cuts = self.state.cuts.get(&deed.author);
        cuts.into_iter().flatten().any(|cut| {
            let is_unseen = deed.seq > cut.after && deed.place <= cut.place;
            is_unseen
                && match used {
                    None => cut.is_strict,
                    Some((demand, level)) => {
                        cut.by > level && !demand.is_met(cut.rights, cut.level)
                    }
                }
        })
    }

    /// How many seconds should pass between two messages of somebody, and how many mebibytes a
    /// file of theirs may have, at some place. 0 is as many as they like.
    pub(crate) fn limits_at(&self, peer: PeerId, place: Timestamp) -> (u32, u32) {
        let usual = Office::default();
        let office = self.office_at(peer, place).unwrap_or(&usual);
        let role = self.role_at(office, place);
        role.map_or((0, 0), |role| (role.pause, role.size))
    }

    /// What does not hold because `peer` took a power away without knowing about it. They can
    /// say that it holds after all.
    pub(crate) fn overruled_by(&self, peer: PeerId) -> impl Iterator<Item = &Act> {
        let acts = self.acts.iter();
        acts.filter(move |act| self.overruled.get(&act.id) == Some(&Some(peer)))
    }
}

/// Something that somebody has written, whatever it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Deed {
    pub(crate) author: PeerId,
    pub(crate) seq: u64,
    pub(crate) place: Timestamp,
    /// When it was written, as its author has signed it.
    pub(crate) date: Timestamp,
}

/// Everything that an operation says about what holds after all.
fn holds(act: &Act) -> Vec<Hold> {
    let Body::Ordered { orders } = &act.body else {
        return Vec::new();
    };
    let found = orders.iter().filter_map(|order| match order {
        Order::Hold { peer, up_to } => Some(Hold {
            author: act.author,
            seq: act.seq,
            peer: *peer,
            up_to: *up_to,
        }),
        _ => None,
    });
    found.collect()
}

impl State {
    /// Whose operations have to be judged again, compared to what was true before.
    fn suspects(&self, old: &Self) -> Vec<Suspect> {
        let mut suspects = Vec::new();
        for (peer, new) in &self.presences {
            let since = match old.presences.get(peer) {
                Some(old) if old.is_present && new.is_present => continue,
                Some(old) if old.is_present => new.time,
                Some(old) if new.is_present => old.time,
                Some(old) if old.time == new.time => continue,
                Some(old) => old.time.min(new.time),
                None => Timestamp::default(),
            };
            suspects.push(Suspect {
                peer: *peer,
                after: 0,
                since,
            });
        }
        let peers: BTreeSet<PeerId> = old.cuts.keys().chain(self.cuts.keys()).copied().collect();
        for peer in peers {
            let cuts = |state: &Self| state.cuts.get(&peer).cloned().unwrap_or_default();
            let (old, new) = (cuts(old), cuts(self));
            let only = |these: &[Cut], those: &[Cut]| {
                let only = these.iter().filter(|cut| !those.contains(cut));
                only.map(|cut| cut.after).min()
            };
            let after = [only(&old, &new), only(&new, &old)];
            if let Some(after) = after.into_iter().flatten().min() {
                suspects.push(Suspect {
                    peer,
                    after,
                    since: Timestamp::default(),
                });
            }
        }
        suspects
    }

    /// Goes on with the next operation. Says what does not hold because of it.
    fn step(
        &mut self,
        act: &Act,
        holds: &[Hold],
        overruled: &HashMap<OpId, Option<PeerId>>,
    ) -> Vec<Clash> {
        self.mention(act);
        if overruled.contains_key(&act.id) {
            self.fates.insert(act.id, Fate::Overruled);
            return Vec::new();
        }
        let decision = Decision {
            by: By::Member(act.author),
            author: act.author,
            seq: act.seq,
            place: act.place,
            date: act.date,
            known: act.known.as_ref(),
        };
        let before = self.charter.clone();
        let (fate, clashes) = match self.follow(act, &decision, holds) {
            // Whoever has just been kept out is also removed, for those who do not know yet that
            // somebody can be kept out.
            Ok(clashes) if matches!(act.body, Body::MemberRemoved { .. }) => {
                let is_same = |(old, new)| Arc::ptr_eq(old, new);
                let is_idle = before
                    .as_ref()
                    .zip(self.charter.as_ref())
                    .is_some_and(is_same);
                (if is_idle { Fate::Idle } else { Fate::Done }, clashes)
            }
            Ok(clashes) => (Fate::Done, clashes),
            Err(refusal) => (Fate::Refused(refusal), Vec::new()),
        };
        self.fates.insert(act.id, fate);
        clashes
    }

    /// Whoever was added by somebody who could not do that has never been a member. But others
    /// may already have something by them.
    fn mention(&mut self, act: &Act) {
        let peers = match &act.body {
            Body::GroupCreated { members, .. } => members.as_slice(),
            Body::MembersAdded { peers } => peers,
            _ => return,
        };
        for peer in peers {
            self.presences.entry(*peer).or_insert(Presence {
                is_present: false,
                time: Timestamp::default(),
                by: act.author,
            });
        }
    }

    fn follow(
        &mut self,
        act: &Act,
        decision: &Decision<'_>,
        holds: &[Hold],
    ) -> Result<Vec<Clash>, Refusal> {
        if let Body::GroupCreated {
            name,
            emblem,
            members,
            ..
        } = &act.body
        {
            if self.charter.is_some() {
                return Err(Refusal::Pointless);
            }
            let charter =
                Charter::new(act.author, act.place, name.clone(), emblem.clone(), members);
            self.look = Some((act.place, act.author));
            self.begin(charter, act);
            return Ok(Vec::new());
        }
        let old = Arc::clone(self.charter.as_ref().ok_or(Refusal::Outside)?);
        let moment = Moment::at(act.date);
        match &act.body {
            Body::Proposed { rule } => {
                old.may_propose(act.author, None, moment)?;
                return Ok(self.propose(act, Matter::Rule(*rule), &old, holds));
            }
            Body::Suggested { orders } => {
                old.may_propose(act.author, Some(orders), moment)?;
                return Ok(self.propose(act, Matter::Orders(orders.clone()), &old, holds));
            }
            Body::Voted { target, agrees } => {
                if !old.is_member(act.author) {
                    return Err(Refusal::Outside);
                }
                // What it is about may not have arrived yet.
                let Some(at) = self.numbers.get(target).copied() else {
                    return Ok(Vec::new());
                };
                let count = &mut self.counts[at];
                if count.vote(act.author, *agrees, act.date, act.place) {
                    return Ok(self.carry_out(at, decision, holds));
                }
                return Ok(Vec::new());
            }
            _ => {}
        }
        let mut charter = Charter::clone(&old);
        let demand = match &act.body {
            Body::GroupChanged { name, emblem } => {
                let (name, emblem) = (name.as_deref(), emblem.as_deref());
                let demand = charter.change_look(act.author, name, emblem, moment)?;
                self.look = Some((act.place, act.author));
                demand
            }
            Body::MembersAdded { peers } => charter.add(act.author, peers, moment)?,
            Body::MemberRemoved { peer } => charter.remove(act.author, *peer, moment)?,
            Body::Ordered { orders } => charter.follow(decision.by, orders, moment)?,
            _ => return Err(Refusal::Pointless),
        };
        self.use_power(act, &old, demand);
        Ok(self.replace(&old, charter, decision, holds))
    }

    /// Notes that somebody has used a power.
    fn use_power(&mut self, act: &Act, charter: &Charter, demand: Demand) {
        if demand != Demand::default() {
            self.used.push(Used {
                id: act.id,
                author: act.author,
                seq: act.seq,
                level: charter.level(By::Member(act.author)),
                demand,
            });
        }
    }

    /// Somebody proposes something, and agrees with it.
    fn propose(
        &mut self,
        act: &Act,
        matter: Matter,
        charter: &Charter,
        holds: &[Hold],
    ) -> Vec<Clash> {
        let moment = Moment::at(act.date);
        let demand = Demand {
            rights: Right::Propose.into(),
            above: None,
        };
        self.use_power(act, charter, demand);
        let voters: BTreeSet<PeerId> = charter.voters(moment).into_iter().collect();
        // Usually the same people can vote on many proposals.
        let same = self.counts.last().map(|count| &count.voters);
        let voters = match same.filter(|same| ***same == voters) {
            Some(same) => Arc::clone(same),
            None => Arc::new(voters),
        };
        let end = act.date.as_millis() + VOTING.as_millis() as u64;
        let mut count = Count {
            id: act.id,
            place: act.place,
            author: act.author,
            time: act.date,
            matter,
            ends: Timestamp::from_millis(end),
            voters,
            votes: Vec::new(),
            outcome: Outcome::Open,
            decided: act.place,
        };
        let is_accepted = count.vote(act.author, true, act.date, act.place);
        let at = self.counts.len();
        self.numbers.insert(act.id, at);
        self.counts.push(count);
        if !is_accepted {
            return Vec::new();
        }
        let decision = Decision {
            by: By::Vote,
            author: act.author,
            seq: act.seq,
            place: act.place,
            date: act.date,
            known: act.known.as_ref(),
        };
        self.carry_out(at, &decision, holds)
    }

    /// Does what the group has decided by a vote, unless that makes no sense any more.
    fn carry_out(&mut self, at: usize, decision: &Decision<'_>, holds: &[Hold]) -> Vec<Clash> {
        let (Matter::Orders(orders), Some(old)) = (&self.counts[at].matter, &self.charter) else {
            return Vec::new();
        };
        let (orders, old) = (orders.clone(), Arc::clone(old));
        let mut charter = Charter::clone(&old);
        let moment = Moment::at(decision.date);
        if charter.follow(By::Vote, &orders, moment).is_err() {
            return Vec::new();
        }
        let has_look = orders
            .iter()
            .any(|order| matches!(order, Order::Look { .. }));
        if has_look {
            self.look = Some((decision.place, decision.author));
        }
        let decision = Decision {
            by: By::Vote,
            ..*decision
        };
        self.replace(&old, charter, &decision, holds)
    }

    /// Everything begins with this.
    fn begin(&mut self, charter: Charter, act: &Act) {
        for (peer, office) in charter.offices() {
            let past = self.offices.entry(peer).or_default();
            past.push((act.place, office.clone()));
            let presence = Presence {
                is_present: office.is_member,
                time: act.place,
                by: act.author,
            };
            self.presences.insert(peer, presence);
        }
        for role in charter.roles() {
            let past = self.roles.entry(role.id).or_default();
            past.push((act.place, role.clone()));
        }
        self.charter = Some(Arc::new(charter));
    }

    /// Notes what is different now, and finds out what does not hold because of it.
    fn replace(
        &mut self,
        old: &Charter,
        new: Charter,
        decision: &Decision<'_>,
        holds: &[Hold],
    ) -> Vec<Clash> {
        if *old == new {
            return Vec::new();
        }
        let place = decision.place;
        for (peer, office) in new.offices() {
            let before = old.office(peer);
            if before == Some(office) {
                continue;
            }
            let past = self.offices.entry(peer).or_default();
            past.push((place, office.clone()));
            if before.is_some_and(|before| before.is_member) != office.is_member {
                let presence = Presence {
                    is_present: office.is_member,
                    time: place,
                    by: decision.author,
                };
                self.presences.insert(peer, presence);
            }
        }
        for role in new.roles() {
            if old.role(role.id) != Some(role) {
                let past = self.roles.entry(role.id).or_default();
                past.push((place, role.clone()));
            }
        }
        let clashes = self.cut(old, &new, decision, holds);
        self.charter = Some(Arc::new(new));
        clashes
    }

    /// Notes who has lost a power, and finds out what they have done with it that was not known.
    fn cut(
        &mut self,
        old: &Charter,
        new: &Charter,
        decision: &Decision<'_>,
        holds: &[Hold],
    ) -> Vec<Clash> {
        let Some(known) = decision.known else {
            return Vec::new();
        };
        let moment = Moment::at(decision.date);
        let by = old.level(decision.by);
        let mut clashes = Vec::new();
        for (peer, office) in new.offices() {
            if decision.by == By::Member(peer) {
                continue;
            }
            let powers = |charter: &Charter| {
                let rights = charter.rights_of(peer, moment).within(Rights::POWERS);
                let is_member = charter.is_member(peer);
                let level = is_member.then(|| charter.level(By::Member(peer)));
                (rights, level)
            };
            let (before, after) = (powers(old), powers(new));
            let exile = |office: Option<&Office>| office.and_then(|office| office.exile);
            let is_strict =
                office.exile.is_some() && exile(Some(office)) != exile(old.office(peer));
            if after.0.covers(before.0) && after.1 >= before.1 && !is_strict {
                continue;
            }
            // Whoever has decided that may have learned more since.
            let later = holds.iter().filter(|hold| {
                hold.author == decision.author && hold.seq > decision.seq && hold.peer == peer
            });
            let seen = later.map(|hold| hold.up_to).max().unwrap_or(0);
            let cut = Cut {
                after: known.of(peer).max(seen),
                place: decision.place,
                by,
                rights: after.0,
                level: after.1,
                is_strict,
            };
            self.cuts.entry(peer).or_default().push(cut);
            let unseen = self.used.iter().filter(|used| {
                used.author == peer
                    && used.seq > cut.after
                    && by > used.level
                    && !used.demand.is_met(cut.rights, cut.level)
            });
            clashes.extend(unseen.map(|used| Clash {
                used: used.id,
                by,
                author: decision.by.peer(),
            }));
        }
        clashes
    }
}
