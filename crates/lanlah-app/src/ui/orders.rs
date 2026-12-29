//! Puts into words who may do what in a group, and what was decided about that.

use jiff::ZonedDateTime;
use lanlah_engine::settings::Clock;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::order::{GroupKind, Limit, Order, Right, Rights, RoleId, Until};
use lanlah_engine::{Charter, Matter, Refusal};

use super::i18n::{self, Lang, Phrase};
use super::icon::Icon;
use super::icons;

/// What a right is called.
pub(crate) const fn right(right: Right) -> Phrase {
    match right {
        Right::Write => Phrase::RightWrite,
        Right::SendFiles => Phrase::RightSendFiles,
        Right::React => Phrase::RightReact,
        Right::MentionAll => Phrase::RightMentionAll,
        Right::Pin => Phrase::RightPin,
        Right::DeleteOthers => Phrase::RightDeleteOthers,
        Right::Add => Phrase::RightAdd,
        Right::Remove => Phrase::RightRemove,
        Right::Restrict => Phrase::RightRestrict,
        Right::Look => Phrase::RightLook,
        Right::Propose => Phrase::RightPropose,
        Right::Vote => Phrase::RightVote,
        Right::Join => Phrase::RightJoin,
        Right::Speak => Phrase::RightSpeak,
        Right::Hear => Phrase::RightHear,
        Right::Mute => Phrase::RightMute,
        Right::Deafen => Phrase::RightDeafen,
        Right::Watch => Phrase::RightWatch,
        Right::Show => Phrase::RightShow,
        Right::EndShows => Phrase::RightEndShows,
        Right::Plugins => Phrase::RightPlugins,
        // Those of newer versions never get here.
        _ => Phrase::RightRoles,
    }
}

/// What a kind of group is called, and what it means.
pub(crate) const fn kind(kind: GroupKind) -> (Icon, Phrase, Phrase) {
    match kind {
        GroupKind::Friends => (icons::USERS, Phrase::AsFriends, Phrase::AsFriendsHint),
        GroupKind::Equals => (icons::SCALE, Phrase::AsEquals, Phrase::AsEqualsHint),
        GroupKind::Class => (icons::GRADUATION_CAP, Phrase::AsClass, Phrase::AsClassHint),
        GroupKind::News => (icons::NEWSPAPER, Phrase::AsNews, Phrase::AsNewsHint),
    }
}

/// What a role is called that every group has, in this kind of group.
const fn built_in(kind: GroupKind, role: RoleId) -> Phrase {
    match (kind, role) {
        (GroupKind::Class, RoleId::OWNER) => Phrase::RoleTeacher,
        (GroupKind::Class, RoleId::ADMIN) => Phrase::RoleAssistant,
        (GroupKind::Class, RoleId::MEMBER) => Phrase::RoleStudent,
        (GroupKind::News, RoleId::OWNER) => Phrase::RolePublisher,
        (GroupKind::News, RoleId::ADMIN) => Phrase::RoleEditor,
        (GroupKind::News, RoleId::MEMBER) => Phrase::RoleReader,
        (_, RoleId::OWNER) => Phrase::Owner,
        (_, RoleId::ADMIN) => Phrase::RoleAdmin,
        (_, RoleId::MEMBER) => Phrase::RoleMember,
        // Somebody has removed it since.
        _ => Phrase::Role,
    }
}

/// What a role is called.
pub(crate) fn role(lang: Lang, charter: &Charter, id: RoleId) -> String {
    let own = charter.role(id).map(|role| role.name.trim());
    match own.filter(|name| !name.is_empty()) {
        Some(name) => name.to_owned(),
        None => built_in(charter.kind, id).get(lang).to_owned(),
    }
}

/// The same for the middle of a sentence. In Arabic, there are no small letters.
fn small(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(char::to_lowercase);
    first.into_iter().flatten().chain(letters).collect()
}

/// Some rights in a row.
pub(crate) fn rights(lang: Lang, rights: Rights) -> String {
    let names = rights.iter().map(|one| small(right(one).get(lang)));
    names.collect::<Vec<_>>().join(lang.pick(", ", "، "))
}

/// Everything that has to be known to say what somebody has decided.
pub(crate) struct Teller<'a> {
    pub(crate) lang: Lang,
    pub(crate) clock: Clock,
    pub(crate) now: ZonedDateTime,
    pub(crate) me: PeerId,
    /// What somebody is called.
    pub(crate) name: &'a dyn Fn(PeerId) -> String,
    /// What holds in the group now, which knows the names of its roles.
    pub(crate) charter: Option<&'a Charter>,
}

impl Teller<'_> {
    fn fill(&self, phrase: Phrase, a: &str, b: &str, c: &str) -> String {
        i18n::tell(self.lang, phrase, a, b).replace("{c}", &i18n::embed(c))
    }

    fn role(&self, id: RoleId) -> String {
        match self.charter {
            Some(charter) => role(self.lang, charter, id),
            None => built_in(GroupKind::Friends, id).get(self.lang).to_owned(),
        }
    }

    /// For how long something holds, if that is not for good.
    pub(crate) fn until(&self, until: Until) -> Option<String> {
        match until {
            Until::Changed => None,
            Until::Voice => Some(small(Phrase::ForThisVoice.get(self.lang))),
            Until::Time(end) => {
                let end = i18n::moment(self.lang, self.clock, &i18n::local(end), &self.now);
                Some(Phrase::Until.get(self.lang).replace("{a}", &end))
            }
        }
    }

    /// Adds for how long something holds.
    fn timed(&self, text: String, until: Until) -> String {
        match self.until(until) {
            Some(until) => i18n::in_order(self.lang, &format!("{text} · {until}")),
            None => text,
        }
    }

    /// Something that somebody has decided, line by line.
    pub(crate) fn deeds(&self, author: PeerId, orders: &[Order]) -> Vec<(Icon, String)> {
        // Whatever belongs to a kind of group follows from that.
        if let Some(Order::Kind(kind)) = orders.first()
            && *orders == kind.orders(author)
        {
            return vec![self.deed(author, &orders[0])];
        }
        let deeds = orders.iter().map(|order| self.deed(author, order));
        deeds.collect()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per order is easiest to follow"
    )]
    fn deed(&self, author: PeerId, order: &Order) -> (Icon, String) {
        let by = (self.name)(author);
        let is_mine = author == self.me;
        // Said about the user, by the user, or about somebody else.
        let say = |phrases: (Phrase, Phrase), b: &str, c: &str| {
            let phrase = if is_mine { phrases.0 } else { phrases.1 };
            self.fill(phrase, &by, b, c)
        };
        let about = |peer: PeerId, mine: Phrase, other: Phrase, me: Phrase, c: &str| {
            let phrase = match (is_mine, peer == self.me) {
                (true, _) => mine,
                (false, true) => me,
                (false, false) => other,
            };
            self.fill(phrase, &by, &(self.name)(peer), c)
        };
        let text = match order {
            Order::Kind(kind) => {
                let name = self::kind(*kind).1.get(self.lang);
                say((Phrase::DeedKindByYou, Phrase::DeedKind), "", name)
            }
            Order::Give { peer, role } if *peer == author => {
                let role = self.role(*role);
                say((Phrase::DeedStepByYou, Phrase::DeedStep), "", &role)
            }
            Order::Give { peer, role } => about(
                *peer,
                Phrase::DeedGiveByYou,
                Phrase::DeedGive,
                Phrase::DeedGiveYou,
                &self.role(*role),
            ),
            Order::Name { name, .. } => say((Phrase::DeedRoleByYou, Phrase::DeedRole), "", name),
            Order::Rank { .. } => say((Phrase::DeedRankByYou, Phrase::DeedRank), "", ""),
            Order::Allow {
                role,
                rights,
                is_allowed,
            } => {
                let phrases = if *is_allowed {
                    (Phrase::DeedAllowRoleByYou, Phrase::DeedAllowRole)
                } else {
                    (Phrase::DeedForbidRoleByYou, Phrase::DeedForbidRole)
                };
                say(
                    phrases,
                    &self.role(*role),
                    &self::rights(self.lang, *rights),
                )
            }
            Order::Limit { role, limit } => {
                let phrases = (Phrase::DeedLimitByYou, Phrase::DeedLimit);
                say(phrases, &self.role(*role), &self.limit(*limit))
            }
            Order::End(_) => say((Phrase::DeedRoleGoneByYou, Phrase::DeedRoleGone), "", ""),
            Order::Except {
                peer,
                rights,
                is_allowed,
                until,
            } => {
                let (mine, other, me) = match is_allowed {
                    Some(true) => (
                        Phrase::DeedAllowByYou,
                        Phrase::DeedAllow,
                        Phrase::DeedAllowYou,
                    ),
                    Some(false) => (
                        Phrase::DeedForbidByYou,
                        Phrase::DeedForbid,
                        Phrase::DeedForbidYou,
                    ),
                    None => (
                        Phrase::DeedUsualByYou,
                        Phrase::DeedUsual,
                        Phrase::DeedUsualYou,
                    ),
                };
                let rights = self::rights(self.lang, *rights);
                self.timed(about(*peer, mine, other, me, &rights), *until)
            }
            Order::KeepOut {
                peer,
                until: Some(until),
            } => {
                let text = about(
                    *peer,
                    Phrase::DeedKeepOutByYou,
                    Phrase::DeedKeepOut,
                    Phrase::DeedKeepOutYou,
                    "",
                );
                self.timed(text, *until)
            }
            Order::KeepOut { peer, until: None } => {
                let peer = (self.name)(*peer);
                say((Phrase::DeedLetInByYou, Phrase::DeedLetIn), &peer, "")
            }
            Order::ByVote { rights, is_needed } => {
                let phrases = if *is_needed {
                    (Phrase::DeedVoteByYou, Phrase::DeedVote)
                } else {
                    (Phrase::DeedNoVoteByYou, Phrase::DeedNoVote)
                };
                say(phrases, "", &self::rights(self.lang, *rights))
            }
            Order::Hold { peer, .. } => {
                let peer = (self.name)(*peer);
                say((Phrase::DeedHoldByYou, Phrase::DeedHold), &peer, "")
            }
            // The rest only comes from votes, which say it themselves.
            other => self.wish(other),
        };
        (icon(order), text)
    }

    /// Something that a group could decide.
    fn wish(&self, order: &Order) -> String {
        let name = |peer: &PeerId| (self.name)(*peer);
        let say = |phrase, b: &str, c: &str| self.fill(phrase, "", b, c);
        match order {
            Order::Kind(kind) => say(Phrase::WishKind, "", self::kind(*kind).1.get(self.lang)),
            Order::Give { peer, role } => say(Phrase::WishGive, &name(peer), &self.role(*role)),
            Order::Name { name, .. } => say(Phrase::WishRole, "", name),
            Order::Rank { .. } => say(Phrase::WishRank, "", ""),
            Order::Allow {
                role,
                rights,
                is_allowed,
            } => {
                let phrase = if *is_allowed {
                    Phrase::WishAllowRole
                } else {
                    Phrase::WishForbidRole
                };
                say(phrase, &self.role(*role), &self::rights(self.lang, *rights))
            }
            Order::Limit { role, limit } => {
                say(Phrase::WishLimit, &self.role(*role), &self.limit(*limit))
            }
            Order::End(_) => say(Phrase::WishRoleGone, "", ""),
            Order::Except {
                peer,
                rights,
                is_allowed,
                until,
            } => {
                let phrase = match is_allowed {
                    Some(true) => Phrase::WishAllow,
                    Some(false) => Phrase::WishForbid,
                    None => Phrase::WishUsual,
                };
                let text = say(phrase, &name(peer), &self::rights(self.lang, *rights));
                self.timed(text, *until)
            }
            Order::KeepOut {
                peer,
                until: Some(until),
            } => self.timed(say(Phrase::WishKeepOut, &name(peer), ""), *until),
            Order::KeepOut { peer, until: None } => say(Phrase::WishLetIn, &name(peer), ""),
            Order::ByVote { rights, is_needed } => {
                let phrase = if *is_needed {
                    Phrase::WishVote
                } else {
                    Phrase::WishNoVote
                };
                say(phrase, "", &self::rights(self.lang, *rights))
            }
            Order::Add(peers) => {
                let names: Vec<String> = peers.iter().map(name).collect();
                let names = i18n::list(self.lang, &names);
                Phrase::WishAdd.get(self.lang).replace("{b}", &names)
            }
            Order::Remove(peer) => say(Phrase::WishRemove, &name(peer), ""),
            Order::Look {
                name: Some(name), ..
            } => say(Phrase::WishName, "", name),
            Order::Look { emblem, .. } => say(
                Phrase::WishEmblem,
                "",
                emblem.as_deref().unwrap_or_default(),
            ),
            Order::Elect { peer, silent_since } => {
                let since = i18n::day_within(self.lang, &i18n::local(*silent_since), &self.now);
                say(Phrase::WishElect, &name(peer), &since)
            }
            // Newer versions may know others, but they are not shown at all.
            _ => String::new(),
        }
    }

    /// What a vote is about. Without a rule for everybody, that is about people.
    pub(crate) fn matter(&self, matter: &Matter) -> String {
        match matter {
            Matter::Rule(rule) => crate::app::keeping::rule(self.lang, *rule),
            Matter::Orders(orders) => {
                let wishes = orders.iter().map(|order| self.wish(order));
                wishes.collect::<Vec<_>>().join("\n")
            }
        }
    }

    fn limit(&self, limit: Limit) -> String {
        let (phrase, about) = match limit {
            Limit::Pause(0) => (Phrase::LimitNoPause, String::new()),
            Limit::Pause(seconds) => (Phrase::LimitPause, i18n::seconds(self.lang, seconds)),
            Limit::Size(0) => (Phrase::LimitNoSize, String::new()),
            Limit::Size(mebibytes) => (Phrase::LimitSize, i18n::bytes(u64::from(mebibytes) << 20)),
        };
        phrase.get(self.lang).replace("{a}", &about)
    }
}

const fn icon(order: &Order) -> Icon {
    match order {
        Order::Kind(kind) => self::kind(*kind).0,
        Order::Give { .. } | Order::Elect { .. } => icons::USER_COG,
        Order::Except { .. } | Order::Allow { .. } => icons::KEY_ROUND,
        Order::KeepOut { until: Some(_), .. } => icons::USER_X,
        Order::KeepOut { until: None, .. } | Order::Add(_) => icons::USER_PLUS,
        Order::Remove(_) => icons::USER_MINUS,
        Order::ByVote { .. } => icons::SCALE,
        Order::Limit { .. } => icons::TIMER,
        Order::Hold { .. } => icons::CHECK,
        _ => icons::USERS,
    }
}

/// What somebody would like to do who raises a hand.
pub(crate) const fn wish(wants: Rights) -> Phrase {
    if wants.has(Right::Speak) {
        Phrase::WantsToSpeak
    } else if wants.has(Right::Show) {
        Phrase::WantsToShow
    } else if wants.has(Right::Write) {
        Phrase::WantsToWrite
    } else {
        Phrase::WantsMore
    }
}

/// Why somebody may not do something.
pub(crate) fn refusal(lang: Lang, refusal: Refusal) -> String {
    let (phrase, about) = match refusal {
        Refusal::Outside => (Phrase::NoticeNotMember, String::new()),
        Refusal::Lacks(missing) => (Phrase::RefusedLacks, small(right(missing).get(lang))),
        Refusal::NeedsVote(missing) => (Phrase::RefusedVote, small(right(missing).get(lang))),
        Refusal::TooHigh => (Phrase::RefusedTooHigh, String::new()),
        Refusal::Generous => (Phrase::RefusedGenerous, String::new()),
        Refusal::Exiled => (Phrase::RefusedExiled, String::new()),
        Refusal::TooSoon(seconds) => (Phrase::RefusedSoon, i18n::seconds(lang, seconds)),
        Refusal::TooLarge(mebibytes) => {
            let most = i18n::bytes(u64::from(mebibytes) << 20);
            (Phrase::RefusedLarge, most)
        }
        Refusal::Overruled | Refusal::Pointless => (Phrase::RefusedPointless, String::new()),
    };
    phrase.get(lang).replace("{a}", &about)
}

#[cfg(test)]
mod tests {
    use lanlah_engine::wire::op::Timestamp;

    use super::*;

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    fn tell<T>(lang: Lang, say: impl FnOnce(&Teller<'_>) -> T) -> T {
        let names = ["Anna", "Bob", "Sami"];
        let name = |peer: PeerId| names[usize::from(peer.as_bytes()[0]) - 1].to_owned();
        let teller = Teller {
            lang,
            clock: Clock::TwentyFourHours,
            now: i18n::local(Timestamp::now()),
            me: peer(1),
            name: &name,
            charter: None,
        };
        say(&teller)
    }

    fn plain(text: &str) -> String {
        text.replace(|c| ('\u{200e}'..='\u{2069}').contains(&c) && c != '·', "")
    }

    #[test]
    fn everything_that_can_be_decided_has_words() {
        let (rights, role) = (Rights::from(Right::Write), RoleId::MEMBER);
        let except = |is_allowed, until| Order::Except {
            peer: peer(2),
            rights,
            is_allowed,
            until,
        };
        let allow = |is_allowed| Order::Allow {
            role,
            rights,
            is_allowed,
        };
        let by_vote = |is_needed| Order::ByVote { rights, is_needed };
        let limit = |limit| Order::Limit { role, limit };
        let look = |name: Option<&str>, emblem: Option<&str>| Order::Look {
            name: name.map(str::to_owned),
            emblem: emblem.map(str::to_owned),
        };
        let orders = [
            Order::Kind(GroupKind::Class),
            Order::Name {
                role,
                name: "Helper".into(),
            },
            Order::Rank { role, rank: 5 },
            allow(true),
            allow(false),
            limit(Limit::Pause(0)),
            limit(Limit::Pause(90)),
            limit(Limit::Size(0)),
            limit(Limit::Size(10)),
            Order::End(role),
            Order::Give {
                peer: peer(2),
                role,
            },
            Order::Give {
                peer: peer(3),
                role,
            },
            except(Some(true), Until::Changed),
            except(Some(false), Until::Voice),
            except(None, Until::Time(Timestamp::now())),
            Order::KeepOut {
                peer: peer(2),
                until: Some(Until::Changed),
            },
            Order::KeepOut {
                peer: peer(2),
                until: None,
            },
            by_vote(true),
            by_vote(false),
            Order::Hold {
                peer: peer(2),
                up_to: 1,
            },
            Order::Add(vec![peer(2), peer(3)]),
            Order::Remove(peer(2)),
            look(Some("Us"), None),
            look(None, Some("🎈")),
            Order::Elect {
                peer: peer(2),
                silent_since: Timestamp::default(),
            },
        ];
        for lang in [Lang::En, Lang::Ar] {
            for order in &orders {
                for author in [peer(1), peer(3)] {
                    let (_, text) = tell(lang, |teller| teller.deed(author, order));
                    assert!(!text.is_empty() && !text.contains('{'), "{order:?}: {text}");
                }
                let wish = tell(lang, |teller| teller.wish(order));
                // Nobody votes on what they did not know.
                let is_hold = matches!(order, Order::Hold { .. });
                assert_eq!(wish.is_empty(), is_hold, "{order:?}");
                assert!(!wish.contains('{'), "{order:?}: {wish}");
            }
        }
    }

    #[test]
    fn decisions_read_like_sentences() {
        let deeds = |lang, author, orders: &[Order]| {
            let deeds = tell(lang, |teller| teller.deeds(peer(author), orders));
            let texts = deeds.into_iter().map(|(_, text)| plain(&text));
            texts.collect::<Vec<_>>()
        };
        let give = Order::Give {
            peer: peer(1),
            role: RoleId::ADMIN,
        };
        assert_eq!(
            deeds(Lang::En, 2, std::slice::from_ref(&give)),
            ["Bob gave you the role: Admin"]
        );
        assert_eq!(deeds(Lang::En, 1, &[give]), ["You took the role: Admin"]);
        let rights = Rights::of(&[Right::Write, Right::SendFiles]);
        let except = Order::Except {
            peer: peer(3),
            rights,
            is_allowed: Some(true),
            until: Until::Voice,
        };
        assert_eq!(
            deeds(Lang::En, 1, std::slice::from_ref(&except)),
            ["You allow Sami: write messages, send files · for this voice"]
        );
        assert_eq!(
            deeds(Lang::Ar, 2, &[except]),
            ["سمح Bob لـ Sami: كتابة الرسائل، إرسال الملفات · لهذه المحادثة الصوتية"]
        );
        // A class is a class. Everybody knows what that means.
        let class = GroupKind::Class.orders(peer(2));
        assert_eq!(
            deeds(Lang::En, 2, &class),
            ["Bob has set up the group as: Class"]
        );
    }
}
