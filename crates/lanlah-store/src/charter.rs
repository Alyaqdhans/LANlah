//! What holds in a group at some moment: its roles, who has which, and what is an exception.
//!
//! These are the rules that everybody applies on their own. Nothing in here knows about the
//! database or about the order in which something has arrived, see [`govern`](crate::govern)
//! for that.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use lanlah_wire::id::PeerId;
use lanlah_wire::op::{MAX_MEMBERS, Timestamp};
use lanlah_wire::order::{GroupKind, Limit, MAX_ROLES, Order, Right, Rights, RoleId, Until};

/// For how long nobody may have heard of an owner before somebody else can become one.
pub const SILENCE: std::time::Duration = std::time::Duration::from_hours(30 * 24);

/// When somebody would like to know something. Some things only hold for a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// What time it is.
    pub time: Timestamp,
    /// Since when somebody takes part in the voice who may decide about it, if there is one.
    pub voice: Option<Timestamp>,
}

impl Moment {
    /// A time at which nobody talks.
    #[must_use]
    pub const fn at(time: Timestamp) -> Self {
        Self { time, voice: None }
    }
}

/// Whether something still holds that was decided at `since`.
fn holds(until: Until, since: Timestamp, moment: Moment) -> bool {
    match until {
        Until::Changed => true,
        Until::Time(end) => moment.time <= end,
        Until::Voice => moment.voice.is_some_and(|began| began <= since),
    }
}

/// A role as it is at some moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    /// Which one it is.
    pub id: RoleId,
    /// How it is called. Empty if nobody has given a name to a role that every group has.
    pub name: String,
    /// Where it stands. The higher, the more people are below it.
    pub rank: u32,
    /// What it may do.
    pub rights: Rights,
    /// How many seconds should pass between two messages, or 0. Everybody makes sure of that on
    /// their own computer.
    pub pause: u32,
    /// How large a file may be, in mebibytes, or 0 if that does not matter.
    pub size: u32,
}

impl Role {
    fn usual(id: RoleId) -> Self {
        Self {
            id,
            name: String::new(),
            rank: id.usual_rank(),
            rights: id.usual_rights(),
            pause: 0,
            size: 0,
        }
    }
}

/// Something that somebody may or may not do, no matter what their role says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exception {
    /// What it is about.
    pub rights: Rights,
    /// Whether they may do it.
    pub is_allowed: bool,
    /// For how long.
    pub until: Until,
    /// Who has decided that. Nobody alone if it was a vote.
    pub by: Option<PeerId>,
    /// When.
    pub since: Timestamp,
}

/// Somebody has had to leave and cannot be added again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exile {
    /// For how long.
    pub until: Until,
    /// Who has decided that. Nobody alone if it was a vote.
    pub by: Option<PeerId>,
    /// When.
    pub since: Timestamp,
}

/// What is known about somebody in a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Office {
    /// Whether they are a member.
    pub is_member: bool,
    /// Their role. Whoever leaves loses it.
    pub role: RoleId,
    /// Since when they are an owner. Whoever has been one for longer stands above the others.
    pub owner_since: Option<Timestamp>,
    /// The newest one stands at the end, and goes before all others as long as it holds.
    pub exceptions: Vec<Exception>,
    /// Whether they are kept out.
    pub exile: Option<Exile>,
}

impl Default for Office {
    fn default() -> Self {
        Self {
            is_member: false,
            role: RoleId::MEMBER,
            owner_since: None,
            exceptions: Vec::new(),
            exile: None,
        }
    }
}

impl Office {
    /// Notes an exception, and forgets those that it takes the place of.
    fn except(&mut self, rights: Rights, new: Option<Exception>, until: Until) {
        for old in &mut self.exceptions {
            let is_replaced = match (until, old.until) {
                (Until::Changed, _) | (Until::Voice, Until::Voice) => true,
                (Until::Time(new), Until::Time(old)) => new >= old,
                // When a voice is over, or a time has passed, the one before holds again.
                _ => false,
            };
            if is_replaced {
                old.rights = old.rights.without(rights);
            }
        }
        self.exceptions.extend(new);
        self.exceptions.retain(|one| !one.rights.is_empty());
    }

    /// The exception that decides about a right at some moment.
    #[must_use]
    pub fn exception(&self, right: Right, moment: Moment) -> Option<&Exception> {
        let mut newest = self.exceptions.iter().rev();
        newest.find(|one| one.rights.has(right) && holds(one.until, one.since, moment))
    }

    /// What they may do with this role at some moment, except for what needs a vote.
    pub(crate) fn rights(&self, role: Option<&Role>, moment: Moment) -> Rights {
        let mut rights = role.map_or(Rights::NONE, |role| role.rights);
        for one in &self.exceptions {
            if holds(one.until, one.since, moment) {
                rights = if one.is_allowed {
                    rights.with(one.rights)
                } else {
                    rights.without(one.rights)
                };
            }
        }
        rights
    }

    /// How high they stand with this role.
    pub(crate) fn level(&self, peer: PeerId, role: Option<&Role>) -> Level {
        let level = Level::of(role.map_or(0, |role| role.rank.into()));
        match self.owner_since {
            Some(since) => Level {
                since: Reverse((since, peer)),
                ..level
            },
            None => level,
        }
    }

    /// Whether they are kept out at some moment.
    #[must_use]
    pub fn is_exiled(&self, moment: Moment) -> bool {
        let exile = self.exile.as_ref();
        exile.is_some_and(|exile| holds(exile.until, exile.since, moment))
    }

    fn leave(&mut self) {
        self.is_member = false;
        self.role = RoleId::MEMBER;
        self.owner_since = None;
    }
}

/// How high somebody stands. Only whoever stands higher can decide something about them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Level {
    rank: u64,
    /// Only matters among owners.
    since: Reverse<(Timestamp, PeerId)>,
}

impl Level {
    const NOBODY: PeerId = PeerId::from_bytes([0; 32]);

    /// What the whole group has decided stands above everybody.
    pub(crate) const VOTE: Self = Self::of(u32::MAX as u64 + 1);

    const fn of(rank: u64) -> Self {
        Self {
            rank,
            since: Reverse((Timestamp::from_raw(0), Self::NOBODY)),
        }
    }
}

/// Who decides something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    Member(PeerId),
    /// More than half of those who can vote.
    Vote,
}

impl By {
    pub(crate) const fn peer(self) -> Option<PeerId> {
        match self {
            Self::Member(peer) => Some(peer),
            Self::Vote => None,
        }
    }
}

/// Why somebody may not do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// They are not a member, or not any more.
    Outside,
    /// They do not have the right for it.
    Lacks(Right),
    /// The group has to vote on it.
    NeedsVote(Right),
    /// It is about somebody or a role that does not stand below them.
    TooHigh,
    /// They would give away rights that they do not have themselves.
    Generous,
    /// They are kept out.
    Exiled,
    /// They still have to wait for so many seconds before the next message.
    TooSoon(u32),
    /// Their files may only have so many mebibytes.
    TooLarge(u32),
    /// Somebody has taken the power for it away from them at the same moment.
    Overruled,
    /// It is about something that does not exist, or changes nothing that can be changed.
    Pointless,
}

/// Where it comes from that somebody may or may not do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Their role says so.
    Role(RoleId),
    /// There is an exception for them.
    Exception(Exception),
    /// Nobody can do that without a vote.
    Vote,
    /// They are not a member.
    Outside,
}

/// Whether somebody may do something, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Whether they may.
    pub is_allowed: bool,
    /// Where that comes from.
    pub reason: Reason,
}

/// What somebody needs for something that they do: these rights, and to stand above this level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Demand {
    pub(crate) rights: Rights,
    pub(crate) above: Option<Level>,
}

impl Demand {
    fn also(&mut self, rights: impl Into<Rights>, above: Option<Level>) {
        self.rights = self.rights.with(rights.into());
        self.above = self.above.max(above);
    }

    /// Whether this is enough for it.
    pub(crate) fn is_met(&self, rights: Rights, level: Option<Level>) -> bool {
        rights.covers(self.rights) && self.above.is_none_or(|above| level > Some(above))
    }
}

/// Who may do what in a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Charter {
    /// Who has started the group.
    pub founder: PeerId,
    /// What kind of group it is.
    pub kind: GroupKind,
    /// Its name.
    pub name: String,
    /// The emoji that is its picture, or nothing.
    pub emblem: String,
    /// What cannot be done without a vote.
    pub by_vote: Rights,
    roles: BTreeMap<RoleId, Role>,
    offices: BTreeMap<PeerId, Office>,
}

impl Charter {
    /// What holds right after somebody has started a group.
    pub(crate) fn new(
        founder: PeerId,
        place: Timestamp,
        name: String,
        emblem: String,
        members: &[PeerId],
    ) -> Self {
        let built_in = [RoleId::OWNER, RoleId::ADMIN, RoleId::MEMBER];
        let member = Office {
            is_member: true,
            ..Office::default()
        };
        let mut offices: BTreeMap<PeerId, Office> =
            members.iter().map(|peer| (*peer, member.clone())).collect();
        let owner = Office {
            role: RoleId::OWNER,
            owner_since: Some(place),
            ..member
        };
        offices.insert(founder, owner);
        Self {
            founder,
            kind: GroupKind::Friends,
            name,
            emblem,
            by_vote: Rights::NONE,
            roles: built_in.map(|id| (id, Role::usual(id))).into(),
            offices,
        }
    }

    // --- Looking ----------------------------------------------------------------------------

    /// All roles, the highest one first.
    #[must_use]
    pub fn roles(&self) -> Vec<&Role> {
        let mut roles: Vec<&Role> = self.roles.values().collect();
        roles.sort_by_key(|role| (Reverse(role.rank), role.id));
        roles
    }

    /// One of them, if it exists.
    #[must_use]
    pub fn role(&self, id: RoleId) -> Option<&Role> {
        self.roles.get(&id)
    }

    /// What is known about somebody. Nothing if they never had anything to do with the group.
    #[must_use]
    pub fn office(&self, peer: PeerId) -> Option<&Office> {
        self.offices.get(&peer)
    }

    /// Everybody who has or had something to do with the group.
    pub fn offices(&self) -> impl Iterator<Item = (PeerId, &Office)> {
        self.offices.iter().map(|(peer, office)| (*peer, office))
    }

    /// Whether somebody is a member.
    #[must_use]
    pub fn is_member(&self, peer: PeerId) -> bool {
        self.office(peer).is_some_and(|office| office.is_member)
    }

    /// The role of somebody.
    #[must_use]
    pub fn role_of(&self, peer: PeerId) -> RoleId {
        let office = self.office(peer);
        office.map_or(RoleId::MEMBER, |office| office.role)
    }

    /// Everybody who is an owner, whoever has been one for the longest time first.
    #[must_use]
    pub fn owners(&self) -> Vec<PeerId> {
        let mut owners: Vec<(Option<Timestamp>, PeerId)> = self
            .offices()
            .filter(|(_, office)| office.is_member && office.role == RoleId::OWNER)
            .map(|(peer, office)| (office.owner_since, peer))
            .collect();
        owners.sort_unstable();
        owners.into_iter().map(|(_, peer)| peer).collect()
    }

    /// When something is over next that only holds for a time.
    #[must_use]
    pub fn next_end(&self, now: Timestamp) -> Option<Timestamp> {
        let ends = self.offices.values().flat_map(|office| {
            let exceptions = office.exceptions.iter().map(|one| one.until);
            exceptions.chain(office.exile.map(|exile| exile.until))
        });
        let ends = ends.filter_map(|until| match until {
            Until::Time(end) if end >= now => Some(end),
            _ => None,
        });
        ends.min()
    }

    /// Whether anybody has ever decided something about roles or rights, so that versions before
    /// 0.8.0 do not know what holds.
    #[must_use]
    pub fn is_special(&self) -> bool {
        let is_usual = |role: &Role| *role == Role::usual(role.id);
        let is_like_before = |(peer, office): (PeerId, &Office)| {
            let role = if peer == self.founder && office.is_member {
                RoleId::OWNER
            } else {
                RoleId::MEMBER
            };
            office.role == role && office.exceptions.is_empty() && office.exile.is_none()
        };
        self.kind != GroupKind::Friends
            || !self.by_vote.is_empty()
            || !self.roles.values().all(is_usual)
            || !self.offices().all(is_like_before)
    }

    /// Whether somebody may do something at some moment, and why.
    #[must_use]
    pub fn verdict(&self, peer: PeerId, right: Right, moment: Moment) -> Verdict {
        let verdict = |is_allowed, reason| Verdict { is_allowed, reason };
        let Some(office) = self.office(peer).filter(|office| office.is_member) else {
            return verdict(false, Reason::Outside);
        };
        if self.by_vote.has(right) {
            return verdict(false, Reason::Vote);
        }
        if let Some(exception) = office.exception(right, moment) {
            return verdict(exception.is_allowed, Reason::Exception(*exception));
        }
        let role = self.role(office.role);
        let is_allowed = role.is_some_and(|role| role.rights.has(right));
        verdict(is_allowed, Reason::Role(office.role))
    }

    /// Whether somebody may do something at some moment.
    #[must_use]
    pub fn may(&self, peer: PeerId, right: Right, moment: Moment) -> bool {
        self.verdict(peer, right, moment).is_allowed
    }

    /// Everything that somebody may do at some moment.
    #[must_use]
    pub fn rights_of(&self, peer: PeerId, moment: Moment) -> Rights {
        match self.office(peer).filter(|office| office.is_member) {
            Some(office) => self.mandate(office, moment).without(self.by_vote),
            None => Rights::NONE,
        }
    }

    /// What somebody may do for as long as people talk, and not any longer.
    #[must_use]
    pub fn lent(&self, peer: PeerId, moment: Moment) -> Rights {
        let afterwards = Moment {
            voice: None,
            ..moment
        };
        let usual = self.rights_of(peer, afterwards);
        self.rights_of(peer, moment).without(usual)
    }

    /// What somebody could do if nothing needed a vote.
    fn mandate(&self, office: &Office, moment: Moment) -> Rights {
        office.rights(self.role(office.role), moment)
    }

    /// Whether the first person stands above the second one, so that they can decide something
    /// about them.
    #[must_use]
    pub fn is_above(&self, peer: PeerId, other: PeerId) -> bool {
        self.is_member(peer) && self.level(By::Member(peer)) > self.level(By::Member(other))
    }

    /// Whether somebody stands above everybody who has this role.
    #[must_use]
    pub fn is_above_role(&self, peer: PeerId, role: RoleId) -> bool {
        self.is_member(peer) && self.level(By::Member(peer)) > self.role_level(role)
    }

    fn role_level(&self, role: RoleId) -> Level {
        Level::of(self.role(role).map_or(0, |role| role.rank.into()))
    }

    pub(crate) fn level(&self, by: By) -> Level {
        let By::Member(peer) = by else {
            return Level::VOTE;
        };
        self.office(peer).map_or(Level::of(0), |office| {
            office.level(peer, self.role(office.role))
        })
    }

    /// Who can vote on something. If nobody may, everybody can, or there would never be an
    /// owner again after the last one has left.
    pub(crate) fn voters(&self, moment: Moment) -> Vec<PeerId> {
        let members = || self.offices().filter(|(_, office)| office.is_member);
        let may_vote = |peer| self.may(peer, Right::Vote, moment);
        let voters: Vec<PeerId> = members()
            .map(|(peer, _)| peer)
            .filter(|peer| may_vote(*peer))
            .collect();
        if voters.is_empty() {
            return members().map(|(peer, _)| peer).collect();
        }
        voters
    }

    // --- Deciding ---------------------------------------------------------------------------

    /// Finds out whether somebody may decide all of this, without doing it.
    ///
    /// # Errors
    ///
    /// Says what is in the way of the first thing that they may not decide.
    pub fn allows(&self, peer: PeerId, orders: &[Order], moment: Moment) -> Result<(), Refusal> {
        let mut after = self.clone();
        after.follow(By::Member(peer), orders, moment).map(drop)
    }

    /// Finds out whether somebody can propose something: some orders, or a rule for everybody.
    ///
    /// # Errors
    ///
    /// Says what is in the way of it.
    pub fn may_propose(
        &self,
        peer: PeerId,
        orders: Option<&[Order]>,
        moment: Moment,
    ) -> Result<(), Refusal> {
        if !self.is_member(peer) {
            return Err(Refusal::Outside);
        }
        let orders = orders.unwrap_or(&[]);
        let may = |peer| self.may(peer, Right::Propose, moment);
        // Without that, nobody could take over a group in which only its owner could propose
        // something, and has left.
        let is_election = orders
            .iter()
            .any(|order| matches!(order, Order::Elect { .. }));
        let nobody_may = || !self.offices().any(|(peer, _)| may(peer));
        let may_now = may(peer) || is_election && nobody_may();
        if !may_now {
            return Err(Refusal::Lacks(Right::Propose));
        }
        let mut after = self.clone();
        after.follow(By::Vote, orders, moment).map(drop)
    }

    /// Whether somebody has a right for what they are about to do.
    fn need(&self, by: By, right: Right, moment: Moment) -> Result<(), Refusal> {
        let By::Member(peer) = by else {
            // Votes only decide about what nobody can decide alone.
            return if self.by_vote.has(right) {
                Ok(())
            } else {
                Err(Refusal::Lacks(right))
            };
        };
        match self.verdict(peer, right, moment) {
            Verdict {
                is_allowed: true, ..
            } => Ok(()),
            Verdict {
                reason: Reason::Vote,
                ..
            } => Err(Refusal::NeedsVote(right)),
            Verdict {
                reason: Reason::Outside,
                ..
            } => Err(Refusal::Outside),
            Verdict { .. } => Err(Refusal::Lacks(right)),
        }
    }

    /// Whether somebody stands above a level.
    fn reach(&self, by: By, level: Level) -> Result<(), Refusal> {
        if self.level(by) > level {
            Ok(())
        } else {
            Err(Refusal::TooHigh)
        }
    }

    /// Whether somebody has all rights that they are about to hand out.
    fn own(&self, by: By, rights: Rights, moment: Moment) -> Result<(), Refusal> {
        let By::Member(peer) = by else {
            return Ok(());
        };
        let office = self.office(peer).ok_or(Refusal::Outside)?;
        if self.mandate(office, moment).covers(rights) {
            Ok(())
        } else {
            Err(Refusal::Generous)
        }
    }

    /// The role that somebody wants to change something about, if they may.
    fn role_for(
        &mut self,
        by: By,
        id: RoleId,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<&mut Role, Refusal> {
        self.need(by, Right::Roles, moment)?;
        if self.role(id).is_none() {
            return Err(Refusal::Pointless);
        }
        let level = self.role_level(id);
        self.reach(by, level)?;
        demand.also(Right::Roles, Some(level));
        self.roles.get_mut(&id).ok_or(Refusal::Pointless)
    }

    /// Does what somebody has decided, or none of it. Says what was needed for it.
    pub(crate) fn follow(
        &mut self,
        by: By,
        orders: &[Order],
        moment: Moment,
    ) -> Result<Demand, Refusal> {
        let mut demand = Demand::default();
        let mut after = self.clone();
        for order in orders {
            after.obey(by, order, moment, &mut demand)?;
        }
        *self = after;
        Ok(demand)
    }

    fn obey(
        &mut self,
        by: By,
        order: &Order,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<(), Refusal> {
        match order {
            Order::Kind(kind) => {
                self.need(by, Right::Roles, moment)?;
                self.reach(by, self.role_level(RoleId::MEMBER))?;
                demand.also(Right::Roles, None);
                self.kind = *kind;
            }
            Order::Name { .. }
            | Order::Rank { .. }
            | Order::Allow { .. }
            | Order::Limit { .. }
            | Order::End(_) => self.arrange(by, order, moment, demand)?,
            Order::Give { peer, role } => self.give(by, *peer, *role, moment, demand)?,
            Order::Except {
                peer,
                rights,
                is_allowed,
                until,
            } => {
                let new = is_allowed.map(|is_allowed| Exception {
                    rights: *rights,
                    is_allowed,
                    until: *until,
                    by: by.peer(),
                    since: moment.time,
                });
                self.except(by, *peer, *rights, moment, demand)?;
                if *is_allowed == Some(true) {
                    self.own(by, *rights, moment)?;
                }
                let office = self.offices.get_mut(peer).ok_or(Refusal::Pointless)?;
                office.except(*rights, new, *until);
            }
            Order::KeepOut { peer, until } => {
                self.need(by, Right::Restrict, moment)?;
                demand.also(Right::Restrict, None);
                self.touch(by, *peer, demand)?;
                let office = self.offices.entry(*peer).or_default();
                office.exile = until.map(|until| Exile {
                    until,
                    by: by.peer(),
                    since: moment.time,
                });
                if until.is_some() {
                    office.leave();
                }
            }
            Order::ByVote { rights, is_needed } => {
                self.need(by, Right::Roles, moment)?;
                // This also takes something away from every owner.
                if by != By::Vote && !self.is_owner(by) {
                    return Err(Refusal::TooHigh);
                }
                demand.also(Right::Roles, None);
                self.by_vote = if *is_needed {
                    self.by_vote.with(*rights)
                } else {
                    self.by_vote.without(*rights)
                };
            }
            // This is about what was decided before, see `govern.rs`.
            Order::Hold { .. } => {}
            Order::Add(peers) => {
                self.need(by, Right::Add, moment)?;
                self.join(peers, moment);
            }
            Order::Remove(peer) => {
                self.need(by, Right::Remove, moment)?;
                let office = self.offices.get_mut(peer);
                let office = office.filter(|office| office.is_member);
                office.ok_or(Refusal::Pointless)?.leave();
            }
            Order::Look { name, emblem } => {
                self.need(by, Right::Look, moment)?;
                self.look(name.as_deref(), emblem.as_deref());
            }
            Order::Elect { peer, silent_since } => {
                let has_waited = moment.time.since(*silent_since) >= SILENCE;
                if by != By::Vote || !self.owners().is_empty() && !has_waited {
                    return Err(Refusal::NeedsVote(Right::Roles));
                }
                self.crown(*peer, moment.time)?;
            }
            // Newer versions know what that is. They would not be here without it.
            _ => return Err(Refusal::Pointless),
        }
        Ok(())
    }

    /// Changes something about a role.
    fn arrange(
        &mut self,
        by: By,
        order: &Order,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<(), Refusal> {
        match order {
            Order::Name { role, name } => {
                if self.role(*role).is_none() {
                    self.found(by, *role, moment, demand)?;
                }
                if *role == RoleId::OWNER && self.is_owner(by) {
                    // Nobody stands above them.
                    self.need(by, Right::Roles, moment)?;
                    demand.also(Right::Roles, None);
                } else {
                    self.role_for(by, *role, moment, demand)?;
                }
                if let Some(role) = self.roles.get_mut(role) {
                    role.name.clone_from(name);
                }
            }
            Order::Rank { role, rank } => {
                let level = Level::of((*rank).into());
                self.reach(by, level)?;
                self.role_for(by, *role, moment, demand)?.rank = *rank;
                demand.also(Rights::NONE, Some(level));
            }
            Order::Allow {
                role,
                rights,
                is_allowed,
            } => {
                let given = self.role_for(by, *role, moment, demand)?.rights;
                let rights = if *is_allowed {
                    self.own(by, *rights, moment)?;
                    given.with(*rights)
                } else {
                    given.without(*rights)
                };
                if let Some(role) = self.roles.get_mut(role) {
                    role.rights = rights;
                }
            }
            Order::Limit { role, limit } => {
                let role = self.role_for(by, *role, moment, demand)?;
                match *limit {
                    Limit::Pause(seconds) => role.pause = seconds,
                    Limit::Size(mebibytes) => role.size = mebibytes,
                }
            }
            Order::End(id) => {
                self.role_for(by, *id, moment, demand)?;
                self.roles.remove(id);
                for office in self.offices.values_mut() {
                    if office.role == *id {
                        office.role = RoleId::MEMBER;
                    }
                }
            }
            _ => return Err(Refusal::Pointless),
        }
        Ok(())
    }

    /// Whether somebody may make an exception from some rights for somebody else.
    fn except(
        &self,
        by: By,
        peer: PeerId,
        rights: Rights,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<(), Refusal> {
        let guard = |all: Rights, right: Right| all.with(right.guard().into());
        let mut guards = rights.iter().fold(Rights::NONE, guard);
        if !Rights::KNOWN.covers(rights) {
            guards = guards.with(Right::Roles.into());
        }
        for guard in guards.iter() {
            self.need(by, guard, moment)?;
        }
        demand.also(guards, None);
        self.touch(by, peer, demand)
    }

    /// Makes a new role that stands below whoever makes it.
    fn found(
        &mut self,
        by: By,
        id: RoleId,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<(), Refusal> {
        self.need(by, Right::Roles, moment)?;
        if id.is_built_in() || self.roles.len() >= MAX_ROLES {
            return Err(Refusal::Pointless);
        }
        let below = u32::try_from(self.level(by).rank / 2).unwrap_or(u32::MAX);
        let role = Role {
            rank: id.usual_rank().min(below),
            ..Role::usual(id)
        };
        if role.rank == 0 {
            return Err(Refusal::TooHigh);
        }
        demand.also(Right::Roles, Some(Level::of(role.rank.into())));
        self.roles.insert(id, role);
        Ok(())
    }

    fn give(
        &mut self,
        by: By,
        peer: PeerId,
        id: RoleId,
        moment: Moment,
        demand: &mut Demand,
    ) -> Result<(), Refusal> {
        let role = self.role(id).ok_or(Refusal::Pointless)?;
        let (rights, level) = (role.rights, self.role_level(id));
        if !self.is_member(peer) {
            return Err(Refusal::Pointless);
        }
        let own = self.role_level(self.role_of(peer));
        let is_step_down = by == By::Member(peer) && level < own;
        if !is_step_down {
            self.need(by, Right::Roles, moment)?;
            demand.also(Right::Roles, None);
            self.touch(by, peer, demand)?;
            if id == RoleId::OWNER {
                // Owners are the only ones who can have somebody next to them.
                if by != By::Vote && !self.is_owner(by) {
                    return Err(Refusal::TooHigh);
                }
                return self.crown(peer, moment.time);
            }
            self.reach(by, level)?;
            demand.also(Rights::NONE, Some(level));
            if id != RoleId::MEMBER {
                self.own(by, rights, moment)?;
            }
        }
        let office = self.offices.get_mut(&peer).ok_or(Refusal::Pointless)?;
        office.role = id;
        office.owner_since = None;
        Ok(())
    }

    /// Somebody becomes an owner. The others have been one for longer.
    fn crown(&mut self, peer: PeerId, time: Timestamp) -> Result<(), Refusal> {
        let latest = self
            .offices
            .values()
            .filter_map(|office| office.owner_since);
        let after = latest.max().map_or(time, |latest| time.after(latest));
        let office = self.offices.get_mut(&peer);
        let office = office.filter(|office| office.is_member);
        let office = office.ok_or(Refusal::Pointless)?;
        if office.role != RoleId::OWNER {
            office.role = RoleId::OWNER;
            office.owner_since = Some(after);
        }
        Ok(())
    }

    fn is_owner(&self, by: By) -> bool {
        by.peer().is_some_and(|peer| {
            let office = self.office(peer);
            office.is_some_and(|office| office.is_member && office.role == RoleId::OWNER)
        })
    }

    /// Whether somebody may decide something about somebody else at all.
    fn touch(&self, by: By, peer: PeerId, demand: &mut Demand) -> Result<(), Refusal> {
        let level = self.level(By::Member(peer));
        self.reach(by, level)?;
        demand.also(Rights::NONE, Some(level));
        Ok(())
    }

    // --- What versions before 0.8.0 know as well ---------------------------------------------

    /// Somebody adds people. Whoever is kept out stays outside.
    pub(crate) fn add(
        &mut self,
        by: PeerId,
        peers: &[PeerId],
        moment: Moment,
    ) -> Result<Demand, Refusal> {
        self.need(By::Member(by), Right::Add, moment)?;
        self.join(peers, moment);
        let mut demand = Demand::default();
        demand.also(Right::Add, None);
        Ok(demand)
    }

    fn join(&mut self, peers: &[PeerId], moment: Moment) {
        for peer in peers {
            let members = self.offices.values().filter(|office| office.is_member);
            if members.count() >= MAX_MEMBERS {
                return;
            }
            let office = self.offices.entry(*peer).or_default();
            office.is_member |= !office.is_exiled(moment);
        }
    }

    /// Somebody removes somebody, or leaves.
    pub(crate) fn remove(
        &mut self,
        by: PeerId,
        peer: PeerId,
        moment: Moment,
    ) -> Result<Demand, Refusal> {
        let mut demand = Demand::default();
        if by != peer {
            self.need(By::Member(by), Right::Remove, moment)?;
            demand.also(Right::Remove, None);
            self.touch(By::Member(by), peer, &mut demand)?;
        }
        if let Some(office) = self.offices.get_mut(&peer) {
            office.leave();
        }
        Ok(demand)
    }

    /// Somebody changes the name or the picture.
    pub(crate) fn change_look(
        &mut self,
        by: PeerId,
        name: Option<&str>,
        emblem: Option<&str>,
        moment: Moment,
    ) -> Result<Demand, Refusal> {
        self.need(By::Member(by), Right::Look, moment)?;
        self.look(name, emblem);
        let mut demand = Demand::default();
        demand.also(Right::Look, None);
        Ok(demand)
    }

    fn look(&mut self, name: Option<&str>, emblem: Option<&str>) {
        if let Some(name) = name {
            name.clone_into(&mut self.name);
        }
        if let Some(emblem) = emblem {
            emblem.clone_into(&mut self.emblem);
        }
    }
}
