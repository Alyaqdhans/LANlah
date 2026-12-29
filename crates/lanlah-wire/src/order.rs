//! Who may do what in a group: rights, roles, and what is decided about them.
//!
//! Nobody watches over a group. Its members sign [`Order`]s like everything else, and everybody
//! applies the same rules to them, so all come to the same result.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::id::PeerId;
use crate::identity::{IdentityError, random_nonce};
use crate::op::{MAX_EMOJI, MAX_MEMBERS, MAX_NAME, Timestamp};

/// Most roles in one group.
pub const MAX_ROLES: usize = 32;
/// Most orders in one operation.
pub const MAX_ORDERS: usize = 64;

/// Something that not everybody may do in a group. New ones are only ever added at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Right {
    /// Write messages, and change the own ones.
    Write,
    /// Send files.
    SendFiles,
    /// React to messages.
    React,
    /// Mention everybody at once.
    MentionAll,
    /// Pin messages.
    Pin,
    /// Delete what others have written.
    DeleteOthers,
    /// Add people.
    Add,
    /// Remove people.
    Remove,
    /// Keep somebody out, or from writing.
    Restrict,
    /// Change the name and the picture of the group.
    Look,
    /// Change roles, what they may do, and who has which.
    Roles,
    /// Propose a rule.
    Propose,
    /// Vote on what somebody has proposed.
    Vote,
    /// Take part in the voice.
    Join,
    /// Be heard there.
    Speak,
    /// Hear the others there.
    Hear,
    /// Decide who is heard.
    Mute,
    /// Decide who hears the others.
    Deafen,
    /// Watch what others show.
    Watch,
    /// Show something.
    Show,
    /// Decide who shows something.
    EndShows,
    /// Bring plugins along that write in the group.
    Plugins,
}

impl Right {
    /// All of them.
    pub const ALL: [Self; 22] = [
        Self::Write,
        Self::SendFiles,
        Self::React,
        Self::MentionAll,
        Self::Pin,
        Self::DeleteOthers,
        Self::Add,
        Self::Remove,
        Self::Restrict,
        Self::Look,
        Self::Roles,
        Self::Propose,
        Self::Vote,
        Self::Join,
        Self::Speak,
        Self::Hear,
        Self::Mute,
        Self::Deafen,
        Self::Watch,
        Self::Show,
        Self::EndShows,
        Self::Plugins,
    ];

    /// The right that somebody needs to make an exception from this one for somebody else.
    #[must_use]
    pub const fn guard(self) -> Self {
        match self {
            Self::Join | Self::Speak => Self::Mute,
            Self::Hear => Self::Deafen,
            Self::Watch | Self::Show => Self::EndShows,
            Self::Write | Self::SendFiles | Self::React | Self::MentionAll => Self::Restrict,
            _ => Self::Roles,
        }
    }
}

/// Some rights. Those of newer versions are kept, although nobody here knows what they mean.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rights(u64);

impl Rights {
    /// None at all.
    pub const NONE: Self = Self(0);
    /// All of them, also those that do not exist yet.
    pub const ALL: Self = Self(u64::MAX);
    /// What everybody may do in a group in which nobody has decided anything. Versions before
    /// 0.8.0 know nothing else.
    pub const USUAL: Self = Self::of(&[
        Right::Write,
        Right::SendFiles,
        Right::React,
        Right::MentionAll,
        Right::Pin,
        Right::Add,
        Right::Look,
        Right::Propose,
        Right::Vote,
        Right::Join,
        Right::Speak,
        Right::Hear,
        Right::Watch,
        Right::Show,
        Right::Plugins,
    ]);
    /// Those that this version knows.
    pub const KNOWN: Self = Self::of(&Right::ALL);
    /// With these, somebody does something to others or to the whole group, and not only says
    /// something.
    pub const POWERS: Self = Self::of(&[
        Right::Pin,
        Right::DeleteOthers,
        Right::Add,
        Right::Remove,
        Right::Restrict,
        Right::Look,
        Right::Roles,
        Right::Propose,
        Right::Mute,
        Right::Deafen,
        Right::EndShows,
    ]);
    /// Those that can need a [vote](Order::ByVote).
    pub const VOTABLE: Self = Self::of(&[
        Right::Add,
        Right::Remove,
        Right::Restrict,
        Right::Look,
        Right::Roles,
    ]);
    /// Those that are about a voice and what people show in it. Nothing of that is ever written
    /// down, so it only matters who has them at the moment.
    pub const LIVE: Self = Self::of(&[
        Right::Join,
        Right::Speak,
        Right::Hear,
        Right::Watch,
        Right::Show,
    ]);

    /// Exactly these.
    #[must_use]
    pub const fn of(rights: &[Right]) -> Self {
        let mut bits = 0;
        let mut at = 0;
        while at < rights.len() {
            bits |= 1 << rights[at] as u32;
            at += 1;
        }
        Self(bits)
    }

    /// Whether this one is among them.
    #[must_use]
    pub const fn has(self, right: Right) -> bool {
        self.0 & (1 << right as u32) != 0
    }

    /// Whether all of the others are among them.
    #[must_use]
    pub const fn covers(self, others: Self) -> bool {
        others.0 & !self.0 == 0
    }

    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// These and the others.
    #[must_use]
    pub const fn with(self, others: Self) -> Self {
        Self(self.0 | others.0)
    }

    /// These, but not the others.
    #[must_use]
    pub const fn without(self, others: Self) -> Self {
        Self(self.0 & !others.0)
    }

    /// Those that are among both.
    #[must_use]
    pub const fn within(self, others: Self) -> Self {
        Self(self.0 & others.0)
    }

    /// One after the other, as far as this version knows them.
    pub fn iter(self) -> impl Iterator<Item = Right> {
        Right::ALL.into_iter().filter(move |right| self.has(*right))
    }
}

impl From<Right> for Rights {
    fn from(right: Right) -> Self {
        Self::of(&[right])
    }
}

impl fmt::Debug for Rights {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::ALL {
            return f.write_str("Rights::ALL");
        }
        f.debug_set().entries(self.iter()).finish()
    }
}

/// A role in a group. Everybody has exactly one.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct RoleId(u32);

impl RoleId {
    /// May do everything, and stands above all others. Whoever starts a group has it.
    pub const OWNER: Self = Self(0);
    /// Looks after the group together with the owners.
    pub const ADMIN: Self = Self(1);
    /// Everybody else. What this role may do holds for whoever is new.
    pub const MEMBER: Self = Self(2);

    /// Numbers below this one belong to roles that every group has.
    const FIRST: u32 = 16;

    /// A role that does not exist yet.
    ///
    /// # Errors
    ///
    /// Fails when the system has no randomness.
    pub fn random() -> Result<Self, IdentityError> {
        let chance = u32::from_le_bytes(*random_nonce()?.first_chunk().unwrap_or(&[0; 4]));
        Ok(Self(chance.max(Self::FIRST)))
    }

    /// Whether every group has it, and nobody can remove it.
    #[must_use]
    pub const fn is_built_in(self) -> bool {
        self.0 < Self::FIRST
    }

    /// Where it stands if nobody has decided on that. Whoever has a role with a higher number
    /// stands above others.
    #[must_use]
    pub const fn usual_rank(self) -> u32 {
        match self {
            Self::OWNER => u32::MAX,
            Self::ADMIN => 1 << 30,
            Self::MEMBER => 0,
            _ => 1 << 29,
        }
    }

    /// What it may do if nobody has decided on that.
    #[must_use]
    pub const fn usual_rights(self) -> Rights {
        match self {
            Self::OWNER | Self::ADMIN => Rights::ALL,
            _ => Rights::USUAL,
        }
    }
}

/// How much somebody may do of something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Limit {
    /// How many seconds have to pass between two messages. With 0, nobody has to wait.
    Pause(u32),
    /// How large a file may be, in mebibytes. With 0, they may be as large as they like.
    Size(u32),
}

impl Limit {
    /// The longest pause, which is a week.
    pub const MAX_PAUSE: u32 = 7 * 24 * 60 * 60;
}

/// For how long something holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Until {
    /// Until somebody decides something else.
    Changed,
    /// Until this time.
    Time(Timestamp),
    /// As long as the voice goes on in which it was decided. When everybody has left who could
    /// decide about it and was there at that time, that voice is over.
    Voice,
}

/// What kind of group it is. That says what everybody may do in the beginning, and how the
/// roles are called that every group has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroupKind {
    /// Everybody may do the same, except that somebody looks after the group.
    #[default]
    Friends,
    /// Nobody stands above the others. Whatever is about people needs a vote.
    Equals,
    /// One speaks, shows something and writes, and the others can ask to do that as well.
    Class,
    /// Some write, and all others read.
    News,
}

impl GroupKind {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Friends, Self::Equals, Self::Class, Self::News];

    /// What everybody may do in it.
    #[must_use]
    pub const fn rights(self) -> Rights {
        let listens = Rights::of(&[Right::React, Right::Join, Right::Hear, Right::Watch]);
        match self {
            Self::Friends | Self::Equals => Rights::USUAL,
            Self::Class => listens,
            Self::News => listens.with(Rights::of(&[Right::Add])),
        }
    }

    /// What `founder` decides right after having started such a group.
    #[must_use]
    pub fn orders(self, founder: PeerId) -> Vec<Order> {
        let mut orders = Vec::new();
        if self == Self::Friends {
            return orders;
        }
        orders.push(Order::Kind(self));
        let taken = Rights::USUAL.without(self.rights());
        if !taken.is_empty() {
            orders.push(Order::Allow {
                role: RoleId::MEMBER,
                rights: taken,
                is_allowed: false,
            });
        }
        if self == Self::Equals {
            orders.push(Order::ByVote {
                rights: Rights::of(&[Right::Remove, Right::Restrict, Right::Roles]),
                is_needed: true,
            });
            orders.push(Order::Give {
                peer: founder,
                role: RoleId::MEMBER,
            });
        }
        orders
    }
}

/// Something that is decided about the people in a group. New variants are only ever added at
/// the end.
///
/// The [guide to the protocol](https://github.com/Alyaqdhans/LANlah/blob/main/docs/protocol.md#roles-and-rights)
/// says who may give which order, and `lanlah-store` makes sure of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Order {
    /// What kind of group it is.
    Kind(GroupKind),
    /// How a role is called. If there was none, there is one now.
    Name {
        /// The role.
        role: RoleId,
        /// Its name. Roles that every group has get their usual one back when it is empty.
        name: String,
    },
    /// Where a role stands among the others.
    Rank {
        /// The role.
        role: RoleId,
        /// The higher this number, the higher it stands.
        rank: u32,
    },
    /// What a role may do, or may not do any more.
    Allow {
        /// The role.
        role: RoleId,
        /// What it is about. All other rights stay as they are.
        rights: Rights,
        /// Whether they may do that.
        is_allowed: bool,
    },
    /// How much a role may do of something.
    Limit {
        /// The role.
        role: RoleId,
        /// The limit.
        limit: Limit,
    },
    /// A role exists no longer. Whoever had it is a member like all others.
    End(RoleId),
    /// Somebody gets a role instead of the one they had.
    Give {
        /// Who it is.
        peer: PeerId,
        /// The role.
        role: RoleId,
    },
    /// Somebody may or may not do something, no matter what their role says.
    Except {
        /// Who it is.
        peer: PeerId,
        /// What it is about.
        rights: Rights,
        /// Whether they may do that. Without a word, it is up to their role again.
        is_allowed: Option<bool>,
        /// For how long.
        until: Until,
    },
    /// Somebody has to leave and nobody can add them again, or they can come back.
    KeepOut {
        /// Who it is.
        peer: PeerId,
        /// For how long. Nothing if they can come back.
        until: Option<Until>,
    },
    /// Some rights need a vote. Then nobody has them alone, not even an owner.
    ByVote {
        /// Which ones.
        rights: Rights,
        /// Whether they need one.
        is_needed: bool,
    },
    /// What somebody has done holds after all. When they lost a role or a right because of the
    /// author, the author did not know about it yet.
    Hold {
        /// Who has done it.
        peer: PeerId,
        /// The number of the last operation that holds.
        up_to: u64,
    },
    /// Adds people, after a vote.
    Add(Vec<PeerId>),
    /// Removes somebody, after a vote.
    Remove(PeerId),
    /// Changes the name or the picture of the group, after a vote.
    Look {
        /// The new name, if it changes.
        name: Option<String>,
        /// The new picture, if it changes.
        emblem: Option<String>,
    },
    /// Somebody becomes an owner, after a vote, because there has been no word from any owner.
    Elect {
        /// Who it is.
        peer: PeerId,
        /// When the last owner did something for the last time.
        silent_since: Timestamp,
    },
}

impl Order {
    /// Whether it can only come from a vote.
    #[must_use]
    pub const fn needs_vote(&self) -> bool {
        matches!(
            self,
            Self::Add(_) | Self::Remove(_) | Self::Look { .. } | Self::Elect { .. }
        )
    }

    /// Whether it is only about the voice that goes on at the moment. Then nobody needs to know
    /// about it later.
    #[must_use]
    pub const fn is_passing(&self) -> bool {
        matches!(
            self,
            Self::Except {
                until: Until::Voice,
                ..
            }
        )
    }

    pub(crate) fn is_within_limits(&self) -> bool {
        let is_short = |text: &str| text.chars().nth(MAX_NAME).is_none();
        match self {
            Self::Name { role, name } => {
                is_short(name) && (role.is_built_in() || !name.trim().is_empty())
            }
            Self::Rank { role, rank } => {
                *role != RoleId::OWNER && *role != RoleId::MEMBER && (1..u32::MAX).contains(rank)
            }
            Self::Allow { role, rights, .. } => *role != RoleId::OWNER && !rights.is_empty(),
            Self::Limit { role, limit } => {
                let is_possible = match limit {
                    Limit::Pause(seconds) => *seconds <= Limit::MAX_PAUSE,
                    Limit::Size(_) => true,
                };
                *role != RoleId::OWNER && is_possible
            }
            Self::End(role) => !role.is_built_in(),
            Self::Except { rights, until, .. } => {
                // A voice only decides about itself, or its end would change the past.
                let is_live = Rights::LIVE.covers(*rights);
                !rights.is_empty() && (is_live || *until != Until::Voice)
            }
            Self::KeepOut { until, .. } => *until != Some(Until::Voice),
            Self::ByVote { rights, .. } => !rights.is_empty() && Rights::VOTABLE.covers(*rights),
            Self::Add(peers) => !peers.is_empty() && peers.len() < MAX_MEMBERS,
            Self::Look { name, emblem } => {
                let is_name = |name: &String| !name.trim().is_empty() && is_short(name);
                (name.is_some() || emblem.is_some())
                    && name.as_ref().is_none_or(is_name)
                    && emblem.as_ref().is_none_or(|e| e.len() <= MAX_EMOJI)
            }
            Self::Kind(_)
            | Self::Give { .. }
            | Self::Hold { .. }
            | Self::Remove(_)
            | Self::Elect { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rights_are_told_apart() {
        for (place, right) in Right::ALL.into_iter().enumerate() {
            // Their numbers are part of the protocol.
            assert_eq!(right as usize, place);
            assert_eq!(Rights::from(right).iter().collect::<Vec<_>>(), [right]);
        }
        let some = Rights::of(&[Right::Speak, Right::Write]);
        assert!(some.has(Right::Write) && !some.has(Right::Show));
        assert!(Rights::USUAL.covers(some) && !some.covers(Rights::USUAL));
        assert_eq!(some.without(Right::Write.into()), Right::Speak.into());
        assert_eq!(some.within(Rights::LIVE), Right::Speak.into());
        assert_eq!(format!("{some:?}"), "{Write, Speak}");
    }

    #[test]
    fn rights_of_newer_versions_are_kept() {
        let newer = Rights(1 << 60 | 1);
        let bytes = postcard::to_stdvec(&newer).unwrap();
        let again: Rights = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(again, newer);
        assert!(Rights::ALL.covers(newer) && !Rights::USUAL.covers(newer));
        assert_eq!(newer.iter().collect::<Vec<_>>(), [Right::Write]);
    }

    #[test]
    fn nobody_guards_their_own_right() {
        for right in Right::ALL {
            // Otherwise whoever may do something could let everybody else do it.
            assert!(!Rights::USUAL.has(right.guard()), "{right:?}");
        }
    }

    #[test]
    fn new_roles_are_not_built_in() {
        assert!(!RoleId::random().unwrap().is_built_in());
        for role in [RoleId::OWNER, RoleId::ADMIN, RoleId::MEMBER] {
            assert!(role.is_built_in());
        }
    }

    #[test]
    fn kinds_only_give_orders_that_make_sense() {
        let founder = PeerId::from_bytes([1; 32]);
        for kind in GroupKind::ALL {
            let orders = kind.orders(founder);
            assert!(orders.iter().all(Order::is_within_limits), "{kind:?}");
            assert!(!orders.iter().any(Order::needs_vote), "{kind:?}");
        }
        assert_eq!(GroupKind::Friends.orders(founder), []);
    }

    #[test]
    fn nonsense_is_refused() {
        let peer = PeerId::from_bytes([1; 32]);
        let speak = Rights::from(Right::Speak);
        let write = Rights::from(Right::Write);
        let except = |rights, until| Order::Except {
            peer,
            rights,
            is_allowed: Some(true),
            until,
        };
        for order in [
            Order::Name {
                role: RoleId(77),
                name: " ".into(),
            },
            Order::Rank {
                role: RoleId::ADMIN,
                rank: u32::MAX,
            },
            Order::Rank {
                role: RoleId::MEMBER,
                rank: 5,
            },
            Order::Allow {
                role: RoleId::OWNER,
                rights: write,
                is_allowed: false,
            },
            Order::End(RoleId::ADMIN),
            except(Rights::NONE, Until::Changed),
            except(write, Until::Voice),
            except(write.with(speak), Until::Voice),
            Order::ByVote {
                rights: write,
                is_needed: true,
            },
            Order::Add(Vec::new()),
            Order::Look {
                name: None,
                emblem: None,
            },
        ] {
            assert!(!order.is_within_limits(), "{order:?}");
        }
        assert!(except(speak, Until::Voice).is_within_limits());
        assert!(except(speak, Until::Voice).is_passing());
        assert!(!except(speak, Until::Changed).is_passing());
    }
}
