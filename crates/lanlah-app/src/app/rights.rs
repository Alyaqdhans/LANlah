//! What the user decides about the people in a group: who has which role, who may do what, and
//! who raises a hand.

use std::collections::{BTreeMap, BTreeSet};

use iced::Task;
use lanlah_engine::wire::control::Hand;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::op::Timestamp;
use lanlah_engine::wire::order::{GroupKind, Limit, Order, Right, Rights, RoleId, Until};
use lanlah_engine::{Charter, Command, Event, Matter, Moment, Refusal, SILENCE, Verdict};

use super::chat::Chat;
use super::dialog::{self, Question};
use super::{App, Message, Talk, Tone};
use crate::releases::Version;
use crate::ui::i18n::{self, Lang, Phrase};
use crate::ui::orders::{self, Teller};

/// Some rights that belong together.
pub(crate) const SECTIONS: [(Phrase, &[Right]); 5] = [
    (
        Phrase::Messages,
        &[
            Right::Write,
            Right::SendFiles,
            Right::React,
            Right::MentionAll,
            Right::Pin,
            Right::DeleteOthers,
        ],
    ),
    (
        Phrase::PageVoice,
        &[
            Right::Join,
            Right::Speak,
            Right::Hear,
            Right::Mute,
            Right::Deafen,
        ],
    ),
    (
        Phrase::SectionShows,
        &[Right::Watch, Right::Show, Right::EndShows],
    ),
    (
        Phrase::SectionPeople,
        &[Right::Add, Right::Remove, Right::Restrict],
    ),
    (
        Phrase::SectionGroup,
        &[
            Right::Look,
            Right::Roles,
            Right::Propose,
            Right::Vote,
            Right::Plugins,
        ],
    ),
];

/// How the user can bring something about in a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// They can do it themselves.
    Alone,
    /// The group has to vote on it.
    Vote,
}

/// What the page is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum About {
    Role(RoleId),
    /// A single person, no matter what their role says.
    Person(PeerId),
    /// What nobody can decide alone.
    Votes,
}

/// For how long something is going to hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Span {
    #[default]
    Good,
    Voice,
    Hour,
    Day,
    Week,
}

impl Span {
    /// When it ends, if it begins now.
    pub(crate) fn until(self, now: Timestamp) -> Until {
        const HOUR: i64 = 60 * 60 * 1000;
        let after = |hours: i64| Until::Time(now.shifted(hours * HOUR));
        match self {
            Self::Good => Until::Changed,
            Self::Voice => Until::Voice,
            Self::Hour => after(1),
            Self::Day => after(24),
            Self::Week => after(7 * 24),
        }
    }

    pub(crate) fn say(self, lang: Lang) -> String {
        const HOUR: u32 = 60 * 60;
        match self {
            Self::Good => Phrase::ForGood.get(lang).to_owned(),
            Self::Voice => Phrase::ForThisVoice.get(lang).to_owned(),
            Self::Hour => i18n::seconds(lang, HOUR),
            Self::Day => i18n::seconds(lang, 24 * HOUR),
            Self::Week => i18n::seconds(lang, 7 * 24 * HOUR),
        }
    }
}

/// The page about who may do what in a group.
#[derive(Clone, Debug)]
pub(crate) struct Page {
    pub(crate) group: ConversationId,
    pub(crate) about: About,
    /// What is going to be different: whether something is allowed, or needs a vote. Without a
    /// word, it is up to the role of that person again.
    changes: BTreeMap<Right, Option<bool>>,
    /// Seconds between two messages, and mebibytes of a file.
    pub(crate) pause: Option<u32>,
    pub(crate) size: Option<u32>,
    /// For how long an exception is going to hold.
    pub(crate) span: Span,
    /// Whether everything is shown that was ever decided.
    pub(crate) shows_decrees: bool,
}

/// Whether something is going to be different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Nothing,
    /// The user has said so.
    Decided,
    /// It is going to be up to the role again.
    Usual,
}

/// How a right stands on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Standing {
    pub(crate) is_on: bool,
    /// Whether this is only going to be like that.
    pub(crate) change: Change,
    /// Whether the user can change it.
    pub(crate) is_free: bool,
    /// Where it comes from.
    pub(crate) verdict: Option<Verdict>,
}

impl Page {
    fn new(group: ConversationId, about: About) -> Self {
        Self {
            group,
            about,
            changes: BTreeMap::new(),
            pause: None,
            size: None,
            span: Span::default(),
            shows_decrees: false,
        }
    }

    /// How many things are going to be different.
    pub(crate) fn count(&self) -> usize {
        self.changes.len() + usize::from(self.pause.is_some()) + usize::from(self.size.is_some())
    }

    /// Whether everything that changes is about a voice, so that it can also end with it.
    pub(crate) fn is_live(&self) -> bool {
        let mut changed = self.changes.keys();
        !self.changes.is_empty() && changed.all(|right| Rights::LIVE.has(*right))
    }

    /// How a right stands, with what is going to change.
    pub(crate) fn standing(
        &self,
        charter: &Charter,
        right: Right,
        me: PeerId,
        moment: Moment,
    ) -> Standing {
        let needs_vote = charter.by_vote.has(Right::Roles);
        let may_arrange = |right: Right| {
            charter.may(me, right, moment)
                || needs_vote && right == Right::Roles && charter.is_member(me)
        };
        let own = charter.rights_of(me, moment).with(charter.by_vote);
        let (is_on, is_free, verdict) = match self.about {
            About::Role(role) => {
                let is_on = charter
                    .role(role)
                    .is_some_and(|role| role.rights.has(right));
                let is_above = needs_vote || charter.is_above_role(me, role);
                let is_free = role != RoleId::OWNER && may_arrange(Right::Roles) && is_above;
                // Whoever does not have it cannot hand it out.
                (
                    is_on,
                    is_free && (is_on || needs_vote || own.has(right)),
                    None,
                )
            }
            About::Person(peer) => {
                let verdict = charter.verdict(peer, right, moment);
                let is_above = charter.is_above(me, peer);
                let is_free = is_above && may_arrange(right.guard());
                let is_free = is_free && (verdict.is_allowed || own.has(right));
                let is_on = verdict.is_allowed;
                (is_on, is_free, Some(verdict))
            }
            About::Votes => {
                let is_owner = charter.role_of(me) == RoleId::OWNER && charter.is_member(me);
                let is_free = is_owner || needs_vote && charter.is_member(me);
                (charter.by_vote.has(right), is_free, None)
            }
        };
        let (is_on, change) = match self.changes.get(&right) {
            Some(Some(wanted)) => (*wanted, Change::Decided),
            Some(None) => (!is_on, Change::Usual),
            None => (is_on, Change::Nothing),
        };
        Standing {
            is_on,
            change,
            is_free,
            verdict,
        }
    }

    /// Turns something around, or leaves it as it was.
    fn toggle(&mut self, charter: &Charter, right: Right, me: PeerId, moment: Moment) {
        if self.changes.remove(&right).is_some() {
            return;
        }
        let standing = self.standing(charter, right, me, moment);
        if !standing.is_free {
            return;
        }
        let wanted = !standing.is_on;
        let change = match self.about {
            // If the role says the same, there is no need for an exception.
            About::Person(peer) => {
                let role = charter.role(charter.role_of(peer));
                let usual = role.is_some_and(|role| role.rights.has(right));
                (usual != wanted).then_some(wanted)
            }
            About::Role(_) | About::Votes => Some(wanted),
        };
        self.changes.insert(right, change);
    }

    /// Everything that has to be decided for that.
    pub(crate) fn orders(&self, now: Timestamp) -> Vec<Order> {
        let which = |wanted: Option<bool>| {
            let changed = self.changes.iter();
            let same = changed.filter(|(_, change)| **change == wanted);
            let rights: Vec<Right> = same.map(|(right, _)| *right).collect();
            Some(Rights::of(&rights)).filter(|rights| !rights.is_empty())
        };
        let mut orders = Vec::new();
        match self.about {
            About::Role(role) => {
                for is_allowed in [true, false] {
                    orders.extend(which(Some(is_allowed)).map(|rights| Order::Allow {
                        role,
                        rights,
                        is_allowed,
                    }));
                }
                let limits = [self.pause.map(Limit::Pause), self.size.map(Limit::Size)];
                let limits = limits.into_iter().flatten();
                orders.extend(limits.map(|limit| Order::Limit { role, limit }));
            }
            About::Person(peer) => {
                for is_allowed in [Some(true), Some(false), None] {
                    let until = if is_allowed.is_none() {
                        Until::Changed
                    } else {
                        self.span.until(now)
                    };
                    orders.extend(which(is_allowed).map(|rights| Order::Except {
                        peer,
                        rights,
                        is_allowed,
                        until,
                    }));
                }
            }
            About::Votes => {
                // As soon as changing rights needs a vote, nothing else can be decided alone.
                for is_needed in [false, true] {
                    orders.extend(
                        which(Some(is_needed)).map(|rights| Order::ByVote { rights, is_needed }),
                    );
                }
            }
        }
        orders
    }
}

/// Something that the user does about roles and rights.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    /// Shows who may do what in a group.
    Open(ConversationId, About),
    /// Shows something else on that page.
    Turn(About),
    Close,
    /// Allows something, or not.
    Toggle(Right),
    /// The same for everything in a section.
    ToggleAll(usize),
    Pause(u32),
    Size(u32),
    Span(Span),
    /// Decides all of that.
    Save,
    /// Shows everything that was ever decided, or not.
    ShowDecrees(bool),
    /// Puts a role above the next one, or below.
    Move(RoleId, bool),
    Give(ConversationId, PeerId, RoleId),
    /// Allows or forbids something at once. Without a word, it is up to the role again.
    Let(ConversationId, PeerId, Rights, Option<bool>, Span),
    /// Lets somebody come back who was kept out.
    LetIn(ConversationId, PeerId),
    /// Says that something holds after all.
    Hold(ConversationId, PeerId, u64),
    /// Would like to do something, or does not any more.
    Raise(ConversationId, Rights),
    /// Does not want to allow what somebody would like to do.
    Lower(ConversationId, PeerId),
    /// Lets the group vote on who becomes the owner, because none of them is there any more.
    Elect(ConversationId, PeerId),
    /// Lets everybody who does not look after a group wait so many seconds between two messages.
    Slow(ConversationId, u32),
}

impl App {
    /// Who may do what in a group, and the moment for questions about that.
    pub(crate) fn charter(&self, group: ConversationId) -> Option<(&Charter, Moment)> {
        let charter = self.chats.get(&group)?.info.kind.charter()?;
        let guarded = self.voice.voices.guarded.iter();
        let mut since = guarded.filter(|(place, _)| *place == group);
        let moment = Moment {
            time: self.ui.time.now(),
            voice: since.next().map(|(_, since)| *since),
        };
        Some((charter, moment))
    }

    /// Whether somebody may do something in a conversation. In private ones, everybody may do
    /// everything.
    pub(crate) fn may(&self, group: ConversationId, peer: PeerId, right: Right) -> bool {
        let charter = self.charter(group);
        charter.is_none_or(|(charter, moment)| charter.may(peer, right, moment))
    }

    /// The same for the user in the conversation that is open.
    pub(crate) fn may_here(&self, right: Right) -> bool {
        self.open.is_some_and(|open| self.may(open, self.me, right))
    }

    /// Whether the user may decide whether somebody else may do something.
    pub(crate) fn may_decide(&self, group: ConversationId, about: PeerId, right: Right) -> bool {
        self.charter(group).is_some_and(|(charter, moment)| {
            charter.is_above(self.me, about)
                && charter.may(self.me, right.guard(), moment)
                && charter.may(self.me, right, moment)
        })
    }

    /// Whether the user can write something in the conversation that is open.
    pub(crate) fn can_write(&self) -> bool {
        let is_member = self.current().is_some_and(|chat| chat.info.joined);
        is_member && self.may_here(Right::Write)
    }

    /// Whether the user can send files there.
    pub(crate) fn can_send_files(&self, group: ConversationId) -> bool {
        let rights = [Right::Write, Right::SendFiles];
        rights.iter().all(|right| self.may(group, self.me, *right))
    }

    /// How the user can use one of the rights that can need a vote. Nothing if they cannot.
    pub(crate) fn way_to(&self, group: ConversationId, right: Right) -> Option<Way> {
        let (charter, moment) = self.charter(group)?;
        if charter.may(self.me, right, moment) {
            Some(Way::Alone)
        } else {
            let may_ask = charter.may(self.me, Right::Propose, moment);
            (charter.by_vote.has(right) && may_ask).then_some(Way::Vote)
        }
    }

    /// The same for something about somebody. Alone, that only works with people below the user.
    pub(crate) fn way_with(
        &self,
        group: ConversationId,
        peer: PeerId,
        right: Right,
    ) -> Option<Way> {
        let is_above = |(charter, _): (&Charter, Moment)| charter.is_above(self.me, peer);
        let way = self.way_to(group, right)?;
        (way == Way::Vote || self.charter(group).is_some_and(is_above)).then_some(way)
    }

    /// How the user can bring these decisions about.
    pub(crate) fn way_for(&self, group: ConversationId, orders: &[Order]) -> Option<Way> {
        let (charter, moment) = self.charter(group)?;
        if charter.allows(self.me, orders, moment).is_ok() {
            return Some(Way::Alone);
        }
        let proposed = charter.may_propose(self.me, Some(orders), moment);
        proposed.is_ok().then_some(Way::Vote)
    }

    /// What turns something around that somebody may do in a voice, for as long as that goes on,
    /// and whether they may do it now. Nothing if that is not up to the user.
    pub(crate) fn turned(
        &self,
        group: ConversationId,
        peer: PeerId,
        right: Right,
    ) -> Option<(bool, Message)> {
        if !self.may_decide(group, peer, right) {
            return None;
        }
        let (charter, moment) = self.charter(group)?;
        let is_allowed = charter.may(peer, right, moment);
        let quiet = Moment {
            voice: None,
            ..moment
        };
        // If only the voice makes the difference, that is taken back. Otherwise it makes one.
        let was_turned = charter.may(peer, right, quiet) != is_allowed;
        let wanted = (!was_turned).then_some(!is_allowed);
        let action = Action::Let(group, peer, right.into(), wanted, Span::Voice);
        Some((is_allowed, Message::Rights(action)))
    }

    /// Since when nobody has heard of an owner, if somebody else can become one because of that.
    /// Among equals, there is none anyway.
    pub(crate) fn orphaned_since(&self, chat: &Chat) -> Option<Timestamp> {
        let charter = chat.info.kind.charter()?;
        if charter.kind == GroupKind::Equals || !chat.info.joined {
            return None;
        }
        let owners = charter.owners();
        if owners.contains(&self.me) {
            return None;
        }
        // Until everything is known about the group, nobody takes it over.
        let insight = chat.insight.as_ref()?;
        let seen = owners.iter().map(|owner| {
            let person = self.people.get(owner);
            let is_here = person.is_some_and(|person| person.connection.is_some());
            let seen = person.map_or_else(Timestamp::default, |person| person.last_seen);
            if is_here { self.ui.time.now() } else { seen }
        });
        let latest = seen.max().into_iter().chain(insight.owners_heard).max();
        let is_over = latest.is_none_or(|latest| self.ui.time.now().since(latest) >= SILENCE);
        (owners.is_empty() || is_over).then(|| latest.unwrap_or_default())
    }

    /// The largest file that the user can send in a group, in mebibytes, if there is a limit.
    pub(super) fn largest(&self, group: ConversationId) -> Option<u32> {
        let (charter, _) = self.charter(group)?;
        let role = charter.role(charter.role_of(self.me))?;
        Some(role.size).filter(|size| *size > 0)
    }

    /// How many seconds the user has to wait between two messages in a group.
    pub(crate) fn own_pause(&self, group: ConversationId) -> Option<u32> {
        let (charter, _) = self.charter(group)?;
        let role = charter.role(charter.role_of(self.me))?;
        Some(role.pause).filter(|pause| *pause > 0)
    }

    /// The same for everybody who does not look after a group, or 0. Nothing if they cannot write
    /// there anyway.
    pub(crate) fn slowness(&self, group: ConversationId) -> Option<u32> {
        let (charter, _) = self.charter(group)?;
        let role = charter.role(RoleId::MEMBER)?;
        (role.rights.has(Right::Write) || role.pause > 0).then_some(role.pause)
    }

    /// What has to be decided so that all of them wait that long.
    fn slowing(&self, group: ConversationId, seconds: u32) -> Vec<Order> {
        let Some((charter, _)) = self.charter(group) else {
            return Vec::new();
        };
        let admins = charter
            .role(RoleId::ADMIN)
            .map_or(u32::MAX, |role| role.rank);
        let roles = charter.roles().into_iter();
        let slower = roles.filter(|role| role.rank < admins && role.pause != seconds);
        let limit = Limit::Pause(seconds);
        let orders = slower.map(|role| Order::Limit {
            role: role.id,
            limit,
        });
        orders.collect()
    }

    /// How the user can bring that about, if anything has to change for it.
    pub(crate) fn way_to_slow(&self, group: ConversationId, seconds: u32) -> Option<Way> {
        let orders = self.slowing(group, seconds);
        let way = (!orders.is_empty()).then(|| self.way_for(group, &orders));
        way.flatten()
    }

    /// What somebody is in a group, unless they are a member like all others.
    pub(crate) fn special_role(&self, chat: &Chat, peer: PeerId) -> Option<String> {
        let charter = chat.info.kind.charter()?;
        let role = charter.role_of(peer);
        let is_special = role != RoleId::MEMBER && charter.is_member(peer);
        is_special.then(|| orders::role(self.ui.lang, charter, role))
    }

    /// Members who use a version that knows nothing about rights. Until they are here once,
    /// nobody knows.
    pub(crate) fn outdated(&self, chat: &Chat) -> Vec<PeerId> {
        let first = Version::parse("0.8.0");
        let is_outdated = |peer: &&PeerId| {
            let version = self.people.get(peer).and_then(|p| p.version.as_deref());
            let version = version.and_then(Version::parse);
            version.is_some() && version < first
        };
        let members = chat.info.members.iter();
        members.filter(is_outdated).copied().collect()
    }

    /// Hands that are raised in a conversation and that the user can do something about.
    pub(crate) fn hands(&self, group: ConversationId) -> Vec<(PeerId, Hand)> {
        let raised = self.voice.hands.iter();
        let raised = raised.filter(|(_, hand)| hand.conversation == group);
        let concerned = raised.map(|(peer, hand)| {
            let wants = hand.wants.iter();
            let wants = wants.filter(|right| self.may_decide(group, *peer, *right));
            let wants: Vec<Right> = wants.collect();
            let wants = Rights::of(&wants);
            (*peer, Hand { wants, ..*hand })
        });
        concerned
            .filter(|(_, hand)| !hand.wants.is_empty())
            .collect()
    }

    /// Whether somebody raises a hand in a conversation, no matter who can do something about it.
    pub(crate) fn has_raised(&self, group: ConversationId, peer: PeerId) -> bool {
        let mut hands = self.voice.hands.iter();
        hands.any(|(who, hand)| *who == peer && hand.conversation == group)
    }

    /// What the user would like to do in a conversation, and has raised a hand for.
    pub(crate) fn own_wish(&self, group: ConversationId) -> Rights {
        let mut hands = self.voice.hands.iter();
        let own = hands.find(|(peer, hand)| *peer == self.me && hand.conversation == group);
        own.map_or(Rights::NONE, |(_, hand)| hand.wants)
    }

    /// Lets `use_it` put into words what was decided in a group.
    pub(crate) fn tell_orders<T>(
        &self,
        group: ConversationId,
        use_it: impl FnOnce(&Teller<'_>) -> T,
    ) -> T {
        let teller = Teller {
            lang: self.ui.lang,
            clock: self.ui.clock,
            now: self.ui.now(),
            me: self.me,
            name: &|peer| self.name_in(group, peer),
            charter: self.charter(group).map(|(charter, _)| charter),
        };
        use_it(&teller)
    }

    /// What a vote is about, in a few words.
    pub(crate) fn matter(&self, group: ConversationId, matter: &Matter) -> String {
        self.tell_orders(group, |teller| teller.matter(matter))
    }

    pub(super) fn handle_rights(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Open(group, about) => {
                self.menu = None;
                self.rights = Some(Page::new(group, about));
                self.inspect();
            }
            Action::Turn(about) => {
                if let Some(page) = &mut self.rights {
                    let shows_decrees = page.shows_decrees;
                    *page = Page::new(page.group, about);
                    page.shows_decrees = shows_decrees;
                }
            }
            Action::Close => {
                self.rights = None;
                return self.refocus();
            }
            Action::Toggle(right) => self.toggle_rights(&[right]),
            Action::ToggleAll(section) => self.toggle_rights(SECTIONS[section].1),
            Action::Pause(seconds) => {
                self.limit(|page| &mut page.pause, |role| role.pause, seconds);
            }
            Action::Size(mebibytes) => {
                self.limit(|page| &mut page.size, |role| role.size, mebibytes);
            }
            Action::Span(span) => {
                if let Some(page) = &mut self.rights {
                    page.span = span;
                }
            }
            Action::Save => return self.save_rights(),
            Action::ShowDecrees(is_shown) => {
                if let Some(page) = &mut self.rights {
                    page.shows_decrees = is_shown;
                }
            }
            Action::Move(role, is_up) => return self.move_role(role, is_up),
            Action::Give(group, peer, role) => {
                self.menu = None;
                return self.decide(group, vec![Order::Give { peer, role }]);
            }
            Action::Let(group, peer, rights, is_allowed, span) => {
                self.menu = None;
                let until = span.until(self.ui.time.now());
                let order = Order::Except {
                    peer,
                    rights,
                    is_allowed,
                    until,
                };
                self.send(Command::Order(group, vec![order]));
            }
            Action::LetIn(group, peer) => return self.keep_out(group, peer, None),
            Action::Hold(group, peer, up_to) => {
                self.send(Command::Order(group, vec![Order::Hold { peer, up_to }]));
            }
            Action::Raise(group, wants) => {
                self.menu = None;
                self.send(Command::RaiseHand(group, wants));
                return self.refocus();
            }
            Action::Lower(group, peer) => self.send(Command::LowerHand(group, peer)),
            Action::Slow(group, seconds) => {
                self.menu = None;
                let orders = self.slowing(group, seconds);
                let decided = self.decide(group, orders);
                return Task::batch([decided, self.refocus()]);
            }
            Action::Elect(group, peer) => {
                self.menu = None;
                let chat = self.chats.get(&group);
                if let Some(silent_since) = chat.and_then(|chat| self.orphaned_since(chat)) {
                    return self.suggest(group, vec![Order::Elect { peer, silent_since }]);
                }
            }
        }
        Task::none()
    }

    /// Decides something, or lets the group vote on it if nobody can decide it alone.
    fn decide(&mut self, group: ConversationId, orders: Vec<Order>) -> Task<Message> {
        if self.way_for(group, &orders) == Some(Way::Vote) {
            return self.suggest(group, orders);
        }
        // If something is in the way of it, the engine says so.
        self.send(Command::Order(group, orders));
        Task::none()
    }

    /// Lets a group vote on something.
    fn suggest(&mut self, group: ConversationId, orders: Vec<Order>) -> Task<Message> {
        self.rights = None;
        self.send(Command::Suggest(group, orders));
        if self.open == Some(group) {
            // The vote begins at the end.
            return self.talk(Talk::GoToNewest);
        }
        Task::none()
    }

    /// Gives a group another name or another picture.
    pub(super) fn change_look(
        &mut self,
        conversation: ConversationId,
        name: Option<String>,
        emblem: Option<String>,
    ) -> Task<Message> {
        if self.way_to(conversation, Right::Look) == Some(Way::Vote) {
            return self.suggest(conversation, vec![Order::Look { name, emblem }]);
        }
        self.send(Command::ChangeGroup {
            conversation,
            name,
            emblem,
        });
        Task::none()
    }

    /// Brings people into a group.
    pub(super) fn add_people(
        &mut self,
        group: ConversationId,
        peers: Vec<PeerId>,
    ) -> Task<Message> {
        if self.way_to(group, Right::Add) == Some(Way::Vote) {
            return self.suggest(group, vec![Order::Add(peers)]);
        }
        self.send(Command::AddMembers(group, peers));
        Task::none()
    }

    /// Removes somebody from a group, and keeps them out for that long if that is wanted.
    pub(super) fn remove_somebody(
        &mut self,
        group: ConversationId,
        peer: PeerId,
        span: Option<Span>,
    ) -> Task<Message> {
        if span.is_some() {
            return self.keep_out(group, peer, span);
        }
        if self.way_to(group, Right::Remove) == Some(Way::Vote) {
            return self.suggest(group, vec![Order::Remove(peer)]);
        }
        self.send(Command::RemoveMember(group, peer));
        Task::none()
    }

    /// Keeps somebody out of a group, or lets them come back.
    fn keep_out(
        &mut self,
        conversation: ConversationId,
        peer: PeerId,
        span: Option<Span>,
    ) -> Task<Message> {
        self.menu = None;
        let until = span.map(|span| span.until(self.ui.time.now()));
        if self.way_to(conversation, Right::Restrict) == Some(Way::Vote) {
            return self.suggest(conversation, vec![Order::KeepOut { peer, until }]);
        }
        self.send(Command::KeepOut {
            conversation,
            peer,
            until,
        });
        Task::none()
    }

    /// Gives a role a name, or makes a new one.
    pub(super) fn name_role(
        &mut self,
        group: ConversationId,
        role: Option<RoleId>,
        name: String,
    ) -> Task<Message> {
        let id = match role.map_or_else(RoleId::random, Ok) {
            Ok(id) => id,
            Err(error) => {
                tracing::error!(%error, "there is no new role");
                return Task::none();
            }
        };
        let task = self.decide(group, vec![Order::Name { role: id, name }]);
        if let Some(page) = &mut self.rights {
            // Whoever makes a role wants to say next what it may do.
            *page = Page::new(group, About::Role(id));
        }
        task
    }

    /// Removes a role. Whoever has it is a member like all others then.
    pub(super) fn end_role(&mut self, group: ConversationId, role: RoleId) -> Task<Message> {
        let task = self.decide(group, vec![Order::End(role)]);
        if let Some(page) = &mut self.rights {
            *page = Page::new(group, About::Role(RoleId::MEMBER));
        }
        task
    }

    /// Lets somebody else own a group.
    pub(super) fn hand_over(&mut self, group: ConversationId, peer: PeerId) -> Task<Message> {
        let give = |peer, role| Order::Give { peer, role };
        let me = self.me;
        let orders = vec![give(peer, RoleId::OWNER), give(me, RoleId::ADMIN)];
        self.decide(group, orders)
    }

    /// Turns some rights around. If some of them are on and others are not, all are on then.
    fn toggle_rights(&mut self, rights: &[Right]) {
        let Some(mut page) = self.rights.take() else {
            return;
        };
        if let Some((charter, moment)) = self.charter(page.group) {
            let standing = |page: &Page, right| page.standing(charter, right, self.me, moment);
            let free: Vec<Right> = rights
                .iter()
                .copied()
                .filter(|right| standing(&page, *right).is_free)
                .collect();
            let is_any_off = free.iter().any(|right| !standing(&page, *right).is_on);
            for right in free {
                if rights.len() == 1 || standing(&page, right).is_on != is_any_off {
                    page.toggle(charter, right, self.me, moment);
                }
            }
        }
        if !page.is_live() && page.span == Span::Voice {
            page.span = Span::Good;
        }
        self.rights = Some(page);
    }

    /// Chooses a limit for the role that the page is about.
    fn limit(
        &mut self,
        place: impl FnOnce(&mut Page) -> &mut Option<u32>,
        now: impl FnOnce(&lanlah_engine::Role) -> u32,
        wanted: u32,
    ) {
        let Some(mut page) = self.rights.take() else {
            return;
        };
        if let About::Role(role) = page.about {
            let charter = self.charter(page.group);
            let current = charter.and_then(|(charter, _)| charter.role(role).map(now));
            *place(&mut page) = Some(wanted).filter(|wanted| Some(*wanted) != current);
        }
        self.rights = Some(page);
    }

    fn save_rights(&mut self) -> Task<Message> {
        let Some(page) = &self.rights else {
            return Task::none();
        };
        let (group, about) = (page.group, page.about);
        let orders = page.orders(self.ui.time.now());
        if orders.is_empty() {
            return Task::none();
        }
        let refusal = self.charter(group).and_then(|(charter, moment)| {
            let refusal = charter.allows(self.me, &orders, moment).err();
            refusal.filter(|refusal| !matches!(refusal, Refusal::NeedsVote(_)))
        });
        if let Some(refusal) = refusal {
            // Somebody else may have changed something in the meantime.
            return self.toast(Tone::Bad, orders::refusal(self.ui.lang, refusal));
        }
        let task = self.decide(group, orders);
        let Some(page) = &mut self.rights else {
            // The group votes on it.
            return task;
        };
        let shows_decrees = page.shows_decrees;
        *page = Page::new(group, about);
        page.shows_decrees = shows_decrees;
        let saved = self.toast(Tone::Good, self.ui.say(Phrase::Saved));
        Task::batch([task, saved])
    }

    /// Puts a role between the next two above or below it.
    fn move_role(&mut self, role: RoleId, is_up: bool) -> Task<Message> {
        let group = self.rights.as_ref().map(|page| page.group);
        let charter = group.and_then(|group| Some((group, self.charter(group)?.0)));
        let rank = charter.and_then(|(group, charter)| {
            let rank = new_rank(charter, role, is_up)?;
            Some((group, rank))
        });
        rank.map_or_else(Task::none, |(group, rank)| {
            self.decide(group, vec![Order::Rank { role, rank }])
        })
    }

    /// News about raised hands. Returns everything else.
    pub(super) fn hear_hands(&mut self, event: Event) -> Result<Task<Message>, Event> {
        let Event::Hands(hands) = event else {
            return Err(event);
        };
        let before = std::mem::replace(&mut self.voice.hands, hands);
        let groups: BTreeSet<ConversationId> = self
            .voice
            .hands
            .iter()
            .map(|(_, hand)| hand.conversation)
            .collect();
        let new: Vec<(PeerId, Hand)> = groups
            .into_iter()
            .flat_map(|group| self.hands(group))
            .filter(|(peer, hand)| {
                let mut before = before.iter();
                !before.any(|(who, known)| who == peer && known.since == hand.since)
            })
            .collect();
        let mut tasks = Vec::new();
        for (peer, hand) in new {
            let group = hand.conversation;
            // Whoever looks at the conversation sees the hand.
            if self.is_focused && self.open == Some(group) && self.form.is_none() {
                continue;
            }
            let wish = self.ui.say(orders::wish(hand.wants));
            let text = format!("{} {wish}", i18n::embed(&self.name_in(group, peer)));
            let text = i18n::in_order(self.ui.lang, &text);
            tasks.push(self.toast_about(Tone::Good, text, Some(Message::Open(group))));
        }
        Ok(Task::batch(tasks))
    }

    /// The group lets the user do something, or does not any more.
    pub(super) fn hear_rights(&mut self, gained: Rights, lost: Rights) -> Task<Message> {
        let lang = self.ui.lang;
        let mut said = Vec::new();
        // A block on the line says so, as long as somebody can see it there.
        let has_word = self.voice.voices.has_word && gained.has(Right::Speak);
        let is_seen = self.open == self.voice.place() && self.form.is_none();
        let gained = if has_word && is_seen {
            gained.without(Right::Speak.into())
        } else {
            gained
        };
        for (rights, tone) in [(gained, Tone::Good), (lost, Tone::Bad)] {
            // The most important thing is said by itself.
            let (known, others) = if tone == Tone::Good {
                let known = [
                    (Right::Speak, Phrase::MaySpeakNow),
                    (Right::Show, Phrase::MayShowNow),
                ];
                (known, Phrase::MayDoNow)
            } else {
                let known = [
                    (Right::Speak, Phrase::NoLongerSpeak),
                    (Right::Hear, Phrase::NoLongerHear),
                ];
                (known, Phrase::NoLonger)
            };
            let mut rest = rights;
            for (right, phrase) in known {
                if rights.has(right) {
                    rest = rest.without(right.into());
                    said.push((tone, phrase.get(lang).to_owned()));
                }
            }
            if !rest.is_empty() {
                let text = others.get(lang).replace("{a}", &orders::rights(lang, rest));
                said.push((tone, text));
            }
        }
        let talk = Message::Voice(super::voice::Action::Mute);
        let toasts = said.into_iter().map(|(tone, text)| {
            // From anywhere else, a press on the note does the same as the block.
            let is_word = has_word && text == Phrase::MaySpeakNow.get(lang);
            if is_word {
                let text = Phrase::SpeakNow.get(lang);
                return self.toast_about(tone, text, Some(talk.clone()));
            }
            self.toast(tone, text)
        });
        Task::batch(toasts.collect::<Vec<_>>())
    }

    /// Whether somebody who leaves would leave the others without anybody who looks after them.
    pub(crate) fn is_last_owner(&self, group: ConversationId) -> bool {
        self.charter(group).is_some_and(|(charter, _)| {
            charter.owners() == [self.me] && self.chats[&group].info.members.len() > 1
        })
    }

    /// Asks before somebody has to leave. Whoever can only keep people out says for how long.
    pub(crate) fn ask_to_remove(&self, group: ConversationId, peer: PeerId) -> Option<Message> {
        let can_remove = self.way_with(group, peer, Right::Remove).is_some();
        let can_restrict = self.way_with(group, peer, Right::Restrict).is_some();
        let span = (!can_remove).then_some(Span::Day);
        let question = Question::RemoveMember(group, peer, span);
        let ask = Message::Dialog(dialog::Action::Ask(question));
        (can_remove || can_restrict).then_some(ask)
    }
}

/// The number that puts a role above the next one, or below, as far as there is room.
pub(crate) fn new_rank(charter: &Charter, role: RoleId, is_up: bool) -> Option<u32> {
    if role == RoleId::OWNER || role == RoleId::MEMBER {
        // They are always the first and the last one.
        return None;
    }
    let roles = charter.roles();
    let at = roles.iter().position(|known| known.id == role)?;
    let rank = |at: usize| roles.get(at).map(|role| role.rank);
    // Between the one that is passed and the one behind it.
    let (above, below) = if is_up {
        (rank(at.checked_sub(2)?)?, rank(at - 1)?)
    } else {
        (rank(at + 1)?, rank(at + 2)?)
    };
    let middle = below + (above - below) / 2;
    (above > middle && middle > below).then_some(middle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_right_has_its_place() {
        let listed: Vec<Right> = SECTIONS
            .iter()
            .flat_map(|(_, rights)| *rights)
            .copied()
            .collect();
        assert_eq!(listed.len(), Right::ALL.len());
        assert_eq!(Rights::of(&listed), Rights::KNOWN);
    }

    #[test]
    fn what_changes_becomes_as_few_orders_as_possible() {
        let group = ConversationId::from_bytes([1; 16]);
        let peer = PeerId::from_bytes([2; 32]);
        let now = Timestamp::from_millis(1_000);
        let mut page = Page::new(group, About::Role(RoleId::MEMBER));
        page.changes.insert(Right::Write, Some(false));
        page.changes.insert(Right::Pin, Some(false));
        page.changes.insert(Right::Remove, Some(true));
        page.pause = Some(30);
        assert_eq!(page.count(), 4);
        let allow = |rights, is_allowed| Order::Allow {
            role: RoleId::MEMBER,
            rights,
            is_allowed,
        };
        assert_eq!(
            page.orders(now),
            [
                allow(Right::Remove.into(), true),
                allow(Rights::of(&[Right::Write, Right::Pin]), false),
                Order::Limit {
                    role: RoleId::MEMBER,
                    limit: Limit::Pause(30)
                }
            ]
        );

        let mut page = Page::new(group, About::Person(peer));
        page.span = Span::Hour;
        page.changes.insert(Right::Speak, Some(true));
        page.changes.insert(Right::Show, None);
        assert!(page.is_live());
        let except = |right: Right, is_allowed, until| Order::Except {
            peer,
            rights: right.into(),
            is_allowed,
            until,
        };
        let end = Until::Time(now.shifted(3_600_000));
        // Going back to what the role says does not end by itself.
        assert_eq!(
            page.orders(now),
            [
                except(Right::Speak, Some(true), end),
                except(Right::Show, None, Until::Changed)
            ]
        );
        page.changes.insert(Right::Write, Some(true));
        assert!(!page.is_live());
    }
}
