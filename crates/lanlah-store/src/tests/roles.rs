//! Everybody comes to the same result about who may do what, no matter what arrives first and
//! who tries to cheat.

use std::sync::Arc;

use lanlah_wire::op::{Attachment, MAX_MEMBERS, Media};
use lanlah_wire::order::{GroupKind, Limit, Order, Rights, RoleId, Until};
use lanlah_wire::{id::BlobHash, op::Rule};
use proptest::prelude::*;

use super::cards::{card, moved};
use super::chain::traces;
use super::*;

const DAY: i64 = 86_400_000;

impl Person {
    fn order(&mut self, chat: ConversationId, orders: &[Order]) -> Op {
        let orders = orders.to_vec();
        self.write(chat, Body::Ordered { orders })
    }

    fn charter(&self, chat: ConversationId) -> Arc<Charter> {
        self.store.charter(chat).unwrap().unwrap()
    }

    /// Why the user may not write something.
    fn refusal(&mut self, chat: ConversationId, body: Body) -> Option<Refusal> {
        match self.store.append(&self.identity, chat, body) {
            Ok(_) => None,
            Err(StoreError::NotAllowed(refusal)) => Some(refusal),
            Err(StoreError::NotMember) => Some(Refusal::Outside),
            Err(other) => panic!("{other}"),
        }
    }

    fn may(&self, chat: ConversationId, peer: PeerId, right: Right) -> bool {
        let now = Moment::at(Timestamp::now());
        self.charter(chat).may(peer, right, now)
    }

    fn members(&self, chat: ConversationId) -> Vec<PeerId> {
        self.store.conversation(chat).unwrap().unwrap().members
    }
}

/// A group of so many people, of whom the first one is the owner. All of them know about it.
fn people(count: usize) -> (Vec<Person>, ConversationId) {
    let mut people: Vec<Person> = (0..count).map(|_| Person::new()).collect();
    let members: Vec<PeerId> = people.iter().skip(1).map(Person::id).collect();
    let chat = group(&mut people[0], &members);
    let (owner, others) = people.split_first_mut().unwrap();
    for other in others {
        other.pull(owner, chat);
    }
    (people, chat)
}

fn trio() -> (Person, Person, Person, ConversationId) {
    let (people, chat) = people(3);
    let [a, b, c] = people.try_into().unwrap_or_else(|_| unreachable!());
    (a, b, c, chat)
}

/// Everybody tells everybody else what is new.
fn meet(people: &mut [&mut Person], chat: ConversationId) {
    for _ in 0..2 {
        for to in 0..people.len() {
            for from in 0..people.len() {
                if let Ok([to, from]) = people.get_disjoint_mut([to, from]) {
                    to.pull(from, chat);
                }
            }
        }
    }
}

const fn give(peer: PeerId, role: RoleId) -> Order {
    Order::Give { peer, role }
}

fn except(peer: PeerId, right: Right, is_allowed: Option<bool>, until: Until) -> Order {
    Order::Except {
        peer,
        rights: right.into(),
        is_allowed,
        until,
    }
}

fn allow(role: RoleId, right: Right, is_allowed: bool) -> Order {
    Order::Allow {
        role,
        rights: right.into(),
        is_allowed,
    }
}

#[test]
fn a_group_without_orders_is_as_it_always_was() {
    let (mut alice, mut bob, carol, chat) = trio();
    let charter = bob.charter(chat);
    assert!(!charter.is_special());
    assert_eq!(charter.owners(), [alice.id()]);
    assert_eq!(charter.role_of(carol.id()), RoleId::MEMBER);
    for right in Right::ALL {
        assert_eq!(bob.may(chat, bob.id(), right), Rights::USUAL.has(right));
        assert!(bob.may(chat, alice.id(), right));
        assert!(!bob.may(chat, Person::new().id(), right));
    }
    let remove = Body::MemberRemoved { peer: carol.id() };
    let refusal = bob.refusal(chat, remove.clone());
    assert_eq!(refusal, Some(Refusal::Lacks(Right::Remove)));
    assert_eq!(alice.refusal(chat, remove), None);
    assert!(!alice.charter(chat).is_special());
}

#[test]
fn admins_look_after_a_group_but_not_after_its_owner() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    let nonsense = bob.say(chat, "buy my shoes");
    alice.pull(&bob, chat);
    alice.order(chat, &[give(bob.id(), RoleId::ADMIN)]);
    bob.pull(&alice, chat);
    carol.pull(&bob, chat);
    assert!(carol.charter(chat).is_special());
    assert!(carol.charter(chat).is_above(bob.id(), carol.id()));

    let noise = carol.say(chat, "noise");
    // Without this, both would be written in the same moment, and either could come first.
    alice.pull(&carol, chat);
    let news = alice.say(chat, "important");
    bob.pull(&carol, chat);
    bob.pull(&alice, chat);
    let delete = |target| Body::Deleted { target };
    assert_eq!(bob.refusal(chat, delete(noise)), None);
    assert_eq!(bob.refusal(chat, delete(news)), Some(Refusal::TooHigh));
    let refusal = carol.refusal(chat, delete(nonsense));
    assert_eq!(refusal, Some(Refusal::Lacks(Right::DeleteOthers)));
    let remove = |peer| Body::MemberRemoved { peer };
    assert_eq!(
        bob.refusal(chat, remove(alice.id())),
        Some(Refusal::TooHigh)
    );
    assert_eq!(bob.refusal(chat, remove(carol.id())), None);
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        assert_eq!(
            person.texts(chat),
            ["buy my shoes", "<deleted>", "important"]
        );
        assert_eq!(person.members(chat).len(), 2);
    }
    assert!(!carol.charter(chat).is_member(carol.id()));
}

#[test]
fn nobody_can_give_away_more_than_they_have() {
    let (mut alice, mut bob, carol, chat) = trio();
    let helper = RoleId::random().unwrap();
    alice.order(
        chat,
        &[
            Order::Name {
                role: helper,
                name: "Helper".into(),
            },
            allow(helper, Right::Roles, true),
            give(bob.id(), helper),
        ],
    );
    bob.pull(&alice, chat);
    let mut refusal = |orders: &[Order]| {
        let orders = orders.to_vec();
        bob.refusal(chat, Body::Ordered { orders })
    };
    // The role is below the one of admins, and lacks some of their rights.
    assert_eq!(
        refusal(&[give(carol.id(), RoleId::ADMIN)]),
        Some(Refusal::TooHigh)
    );
    assert_eq!(
        refusal(&[give(carol.id(), RoleId::OWNER)]),
        Some(Refusal::TooHigh)
    );
    assert_eq!(refusal(&[give(carol.id(), helper)]), Some(Refusal::TooHigh));
    assert_eq!(
        refusal(&[allow(helper, Right::Remove, true)]),
        Some(Refusal::TooHigh)
    );
    assert_eq!(
        refusal(&[allow(RoleId::MEMBER, Right::Remove, true)]),
        Some(Refusal::Generous)
    );
    assert_eq!(
        refusal(&[Order::ByVote {
            rights: Right::Roles.into(),
            is_needed: true,
        }]),
        Some(Refusal::TooHigh)
    );
    // Either everything or nothing.
    let mute = allow(RoleId::MEMBER, Right::Pin, false);
    let both = [mute.clone(), give(carol.id(), RoleId::ADMIN)];
    assert_eq!(refusal(&both), Some(Refusal::TooHigh));
    assert!(bob.may(chat, carol.id(), Right::Pin));
    bob.order(chat, &[mute]);
    assert!(!bob.may(chat, carol.id(), Right::Pin));
    assert!(bob.may(chat, bob.id(), Right::Pin));

    // Everybody can step down, and roles can go.
    bob.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    alice.pull(&bob, chat);
    alice.order(chat, &[give(bob.id(), helper), Order::End(helper)]);
    let charter = alice.charter(chat);
    assert_eq!(charter.role_of(bob.id()), RoleId::MEMBER);
    assert_eq!((charter.role(helper), charter.roles().len()), (None, 3));
}

#[test]
fn in_a_class_only_the_teacher_speaks() {
    let mut teacher = Person::new();
    let (mut sami, mut lina) = (Person::new(), Person::new());
    let chat = group(&mut teacher, &[sami.id(), lina.id()]);
    let orders = GroupKind::Class.orders(teacher.id());
    teacher.order(chat, &orders);
    let hello = teacher.say(chat, "Good morning!");
    sami.pull(&teacher, chat);
    lina.pull(&teacher, chat);
    assert_eq!(sami.charter(chat).kind, GroupKind::Class);
    let refusal = sami.refusal(chat, posted("may I?"));
    assert_eq!(refusal, Some(Refusal::Lacks(Right::Write)));
    for right in [Right::Speak, Right::Show, Right::Vote, Right::Add] {
        assert!(!sami.may(chat, sami.id(), right));
        assert!(sami.may(chat, teacher.id(), right));
    }
    for right in [Right::Hear, Right::Watch, Right::Join, Right::React] {
        assert!(sami.may(chat, sami.id(), right));
    }
    sami.write(
        chat,
        Body::Reacted {
            target: hello,
            emoji: "👋".into(),
            on: true,
        },
    );

    // Sami may speak until this voice is over, and Lina may write for an hour.
    let now = Timestamp::now();
    let hour = Until::Time(now.shifted(3_600_000));
    teacher.order(
        chat,
        &[except(sami.id(), Right::Speak, Some(true), Until::Voice)],
    );
    teacher.order(chat, &[except(lina.id(), Right::Write, Some(true), hour)]);
    lina.pull(&teacher, chat);
    sami.pull(&teacher, chat);
    let charter = sami.charter(chat);
    let speaks = |voice, time| charter.may(sami.id(), Right::Speak, Moment { time, voice });
    assert!(speaks(Some(now), now));
    assert!(!speaks(None, now), "nobody talks");
    let later = now.shifted(5 * 3_600_000);
    assert!(!speaks(Some(later), later), "that is another voice");
    // Only that ends with the voice. What Lina may do has nothing to do with it.
    let lent = |peer, voice| charter.lent(peer, Moment { time: now, voice });
    assert_eq!(lent(sami.id(), Some(now)), Right::Speak.into());
    assert_eq!(lent(sami.id(), None), Rights::NONE);
    assert_eq!(lent(lina.id(), Some(now)), Rights::NONE);
    lina.say(chat, "I have a question");
    assert!(!charter.may(lina.id(), Right::Write, Moment::at(later)));
    assert!(charter.may(lina.id(), Right::Write, Moment::at(now)));

    // Whoever has another LANlah can write as much as they like. Nobody sees it.
    sami.pretend(chat, posted("ha ha ha"));
    meet(&mut [&mut teacher, &mut sami, &mut lina], chat);
    for person in [&teacher, &sami, &lina] {
        assert_eq!(person.texts(chat), ["Good morning!", "I have a question"]);
    }
    // What only holds for a voice is not worth an entry.
    let entries = teacher.store.timeline(chat, None, 100).unwrap();
    let orders = |entry: &&Entry| matches!(entry.content, Content::Event(Body::Ordered { .. }));
    assert_eq!(entries.iter().filter(orders).count(), 2);
}

#[test]
fn an_assistant_can_let_somebody_speak() {
    let (mut teacher, mut sami, mut lina, chat) = trio();
    teacher.order(chat, &GroupKind::Class.orders(teacher.id()));
    teacher.order(chat, &[give(lina.id(), RoleId::ADMIN)]);
    meet(&mut [&mut teacher, &mut sami, &mut lina], chat);
    let now = Timestamp::now();
    let talking = Moment {
        time: now,
        voice: Some(now),
    };
    let speak = |peer, is_allowed| except(peer, Right::Speak, is_allowed, Until::Voice);
    for (is_allowed, lent) in [(Some(true), Right::Speak.into()), (None, Rights::NONE)] {
        lina.order(chat, &[speak(sami.id(), is_allowed)]);
        meet(&mut [&mut teacher, &mut sami, &mut lina], chat);
        for person in [&teacher, &sami, &lina] {
            assert_eq!(person.charter(chat).lent(sami.id(), talking), lent);
        }
    }
    // A student cannot do that, and an assistant has no say about the teacher.
    let refusal = |person: &mut Person, peer, is_allowed| {
        let orders = vec![speak(peer, is_allowed)];
        person.refusal(chat, Body::Ordered { orders })
    };
    let (sami_id, teacher_id) = (sami.id(), teacher.id());
    let refused = refusal(&mut sami, sami_id, Some(true));
    assert_eq!(refused, Some(Refusal::Lacks(Right::Mute)));
    let refused = refusal(&mut lina, teacher_id, Some(false));
    assert_eq!(refused, Some(Refusal::TooHigh));
}

#[test]
fn what_was_before_holds_again_afterwards() {
    let (mut alice, bob, _, chat) = trio();
    let now = Timestamp::now();
    let end = now.shifted(1000 * 60);
    let speak = |is_allowed, until| except(bob.id(), Right::Speak, is_allowed, until);
    alice.order(chat, &[speak(Some(false), Until::Changed)]);
    alice.order(chat, &[speak(Some(true), Until::Time(end))]);
    let may = |alice: &Person, moment| {
        let verdict = alice.charter(chat).verdict(bob.id(), Right::Speak, moment);
        let is_exception = matches!(verdict.reason, Reason::Exception(_));
        (verdict.is_allowed, is_exception)
    };
    let (soon, later) = (Moment::at(now), Moment::at(end.shifted(1)));
    assert_eq!(may(&alice, soon), (true, true));
    assert_eq!(may(&alice, later), (false, true));
    // Only for the voice that goes on, and then as before.
    alice.order(chat, &[speak(Some(false), Until::Voice)]);
    let talking = |moment: Moment| Moment {
        voice: Some(now),
        ..moment
    };
    assert_eq!(may(&alice, talking(soon)), (false, true));
    assert_eq!(may(&alice, soon), (true, true));
    alice.order(chat, &[speak(None, Until::Voice)]);
    assert_eq!(may(&alice, talking(soon)), (true, true));
    // Without any exception, it is up to the role again.
    alice.order(chat, &[speak(None, Until::Changed)]);
    assert_eq!(may(&alice, talking(later)), (true, false));
    assert!(!alice.charter(chat).is_special());
}

#[test]
fn a_power_that_was_lost_cannot_be_used_afterwards() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    let (dana, emil) = (Person::new(), Person::new());
    alice.order(chat, &[give(bob.id(), RoleId::ADMIN)]);
    bob.pull(&alice, chat);
    let add = |person: &Person| Body::MembersAdded {
        peers: vec![person.id()],
    };
    bob.write(chat, add(&dana));
    alice.pull(&bob, chat);
    // Bob does something that Alice does not know about when she takes the role away. It could
    // be from before or not, and only Bob knows.
    bob.write(chat, add(&emil));
    bob.write(chat, Body::MemberRemoved { peer: carol.id() });
    let message = bob.say(chat, "I have tidied up");
    std::thread::sleep(Duration::from_millis(2));
    alice.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        let charter = person.charter(chat);
        assert!(charter.is_member(dana.id()), "that was known");
        assert!(charter.is_member(carol.id()));
        // Every member can add somebody, so this has nothing to do with the role.
        assert!(charter.is_member(emil.id()));
        // What he has said is as good as before.
        assert!(person.store.entry(message).unwrap().is_some());
        let overruled = person.store.decrees(chat).unwrap();
        let overruled = overruled
            .iter()
            .filter(|decree| decree.effect == Effect::Overruled);
        let bodies: Vec<_> = overruled.map(|decree| &decree.body).collect();
        assert_eq!(bodies, [&Body::MemberRemoved { peer: carol.id() }]);
    }

    // Alice says that it was fine.
    let unseen = alice.store.overruled(chat).unwrap();
    assert_eq!(unseen.len(), 1);
    assert_eq!(bob.store.overruled(chat).unwrap(), []);
    alice.order(
        chat,
        &[Order::Hold {
            peer: bob.id(),
            up_to: unseen[0].seq,
        }],
    );
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        assert!(!person.charter(chat).is_member(carol.id()));
        assert_eq!(
            person.charter(chat).role_of(bob.id()),
            RoleId::MEMBER,
            "but he is no admin any more"
        );
    }
    assert_eq!(alice.store.overruled(chat).unwrap(), []);
}

#[test]
fn whoever_has_been_an_owner_for_longer_counts() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    alice.order(chat, &[give(bob.id(), RoleId::OWNER)]);
    bob.pull(&alice, chat);
    let owners = |person: &Person| person.charter(chat).owners();
    assert_eq!(owners(&bob), [alice.id(), bob.id()]);
    let out = |peer| Body::MemberRemoved { peer };
    assert_eq!(bob.refusal(chat, out(alice.id())), Some(Refusal::TooHigh));

    // At the same moment, Alice takes it back, and Bob makes Carol an owner, too.
    bob.order(chat, &[give(carol.id(), RoleId::OWNER)]);
    alice.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        assert_eq!(owners(person), [alice.id()]);
    }

    // The group can also be handed over.
    alice.order(
        chat,
        &[
            give(carol.id(), RoleId::OWNER),
            give(alice.id(), RoleId::ADMIN),
        ],
    );
    carol.pull(&alice, chat);
    assert_eq!(owners(&carol), [carol.id()]);
    assert!(
        carol.charter(chat).is_special(),
        "older versions still think it is Alice"
    );
    assert_eq!(alice.refusal(chat, out(carol.id())), Some(Refusal::TooHigh));
}

#[test]
fn equals_decide_together() {
    let (people, _) = people(1);
    let [mut alice] = people.try_into().unwrap_or_else(|_| unreachable!());
    let (mut bob, mut carol) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    let orders = GroupKind::Equals.orders(alice.id());
    alice.order(chat, &orders);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    assert_eq!(alice.charter(chat).owners(), []);
    let out = Body::MemberRemoved { peer: carol.id() };
    let refusal = alice.refusal(chat, out);
    assert_eq!(refusal, Some(Refusal::NeedsVote(Right::Remove)));

    let suggest = |orders| Body::Suggested { orders };
    let proposal = alice.write(chat, suggest(vec![Order::Remove(carol.id())]));
    let shown = alice.store.entry(proposal.id()).unwrap().unwrap();
    assert!(matches!(shown.content, Content::Proposal(_)));
    bob.pull(&alice, chat);
    let listed = bob.store.conversation(chat).unwrap().unwrap();
    assert_eq!(listed.unread, 1);
    assert!(bob.charter(chat).is_member(carol.id()));
    let agree = Body::Voted {
        target: proposal.id(),
        agrees: true,
    };
    carol.say(chat, "I have not done anything!");
    bob.write(chat, agree);
    assert!(!bob.charter(chat).is_member(carol.id()));
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        assert!(!person.charter(chat).is_member(carol.id()));
        assert_eq!(person.texts(chat), ["I have not done anything!"]);
    }
    assert!(!carol.store.conversation(chat).unwrap().unwrap().joined);
    // Nobody can vote on what does not need a vote.
    let refusal = alice.refusal(
        chat,
        suggest(vec![Order::Look {
            name: Some("Us".into()),
            emblem: None,
        }]),
    );
    assert_eq!(refusal, Some(Refusal::Lacks(Right::Look)));
    let helper = RoleId::random().unwrap();
    let name = Order::Name {
        role: helper,
        name: "Helper".into(),
    };
    let accepted = alice.write(chat, suggest(vec![name, give(bob.id(), helper)]));
    bob.pull(&alice, chat);
    bob.write(
        chat,
        Body::Voted {
            target: accepted.id(),
            agrees: true,
        },
    );
    assert_eq!(bob.charter(chat).role_of(bob.id()), helper);
}

#[test]
fn a_group_without_an_owner_finds_a_new_one() {
    let mut alice = Person::new();
    let (mut bob, mut carol) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    alice.order(chat, &GroupKind::Class.orders(alice.id()));
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let peer = bob.id();
    let elect = |days: i64| {
        let silent_since = Timestamp::now().shifted(-days * DAY);
        let orders = vec![Order::Elect { peer, silent_since }];
        Body::Suggested { orders }
    };
    // As long as somebody looks after the class, nobody else can take it over.
    let refusal = bob.refusal(chat, elect(40));
    assert_eq!(refusal, Some(Refusal::Lacks(Right::Propose)));
    let leave = Body::MemberRemoved { peer: alice.id() };
    alice.write(chat, leave);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let proposal = bob.write(chat, elect(0));
    carol.pull(&bob, chat);
    carol.write(
        chat,
        Body::Voted {
            target: proposal.id(),
            agrees: true,
        },
    );
    bob.pull(&carol, chat);
    assert_eq!(bob.charter(chat).owners(), [bob.id()]);
    bob.say(chat, "Good morning, class");

    // Among friends, everybody can vote. An owner has to be away for a month.
    let friends = group(&mut alice, &[bob.id()]);
    bob.pull(&alice, friends);
    let refusal = bob.refusal(friends, elect(20));
    assert_eq!(refusal, Some(Refusal::NeedsVote(Right::Roles)));
    assert_eq!(bob.refusal(friends, elect(31)), None);
    assert!(matches!(
        bob.refusal(
            friends,
            Body::Ordered {
                orders: vec![give(bob.id(), RoleId::OWNER)]
            }
        ),
        Some(Refusal::Lacks(Right::Roles))
    ));
}

#[test]
fn roles_can_have_limits() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    let limit = |limit| Order::Limit {
        role: RoleId::MEMBER,
        limit,
    };
    let limits = [limit(Limit::Pause(60)), limit(Limit::Size(5))];
    alice.order(chat, &limits);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let file = |mebibytes: u64| {
        let file = Attachment {
            hash: BlobHash::of(b"film"),
            name: "film.mkv".into(),
            size: mebibytes << 20,
            media: Media::File,
            is_once: false,
            film: None,
        };
        Body::Posted(Message {
            attachments: vec![file],
            ..Message::default()
        })
    };
    assert_eq!(bob.refusal(chat, file(6)), Some(Refusal::TooLarge(5)));
    assert_eq!(bob.refusal(chat, file(5)), None);
    let refusal = bob.refusal(chat, posted("and another thing"));
    assert!(
        matches!(refusal, Some(Refusal::TooSoon(55..=60))),
        "{refusal:?}"
    );
    let waits = |person: &Person| {
        person
            .store
            .conversation(chat)
            .unwrap()
            .unwrap()
            .waits_until
    };
    let wait = waits(&bob).unwrap().since(Timestamp::now()).as_secs();
    assert!((55..=60).contains(&wait), "{wait}");
    assert_eq!((waits(&alice), waits(&carol)), (None, None));
    bob.pretend(chat, file(7));
    alice.say(chat, "Owners");
    alice.say(chat, "can write");
    alice.say(chat, "as much as they like");
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        let texts = ["", "Owners", "can write", "as much as they like"];
        assert_eq!(person.texts(chat), texts);
    }
}

#[test]
fn whoever_is_kept_out_stays_out() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    bob.say(chat, "hello");
    alice.pull(&bob, chat);
    bob.say(chat, "nobody has read this yet");
    std::thread::sleep(Duration::from_millis(2));
    let peer = bob.id();
    let out = |until| Order::KeepOut { peer, until };
    alice.order(chat, &[out(Some(Until::Changed))]);
    carol.pull(&alice, chat);
    let back = || Body::MembersAdded { peers: vec![peer] };
    carol.write(chat, back());
    alice.write(chat, back());
    meet(&mut [&mut alice, &mut bob, &mut carol], chat);
    for person in [&alice, &bob, &carol] {
        assert!(!person.charter(chat).is_member(bob.id()));
        assert_eq!(person.texts(chat), ["hello"]);
    }
    // Versions before 0.8.0 only hear that he was removed. That is not said twice.
    alice.order(chat, &[out(Some(Until::Changed))]);
    let entries = |alice: &Person| alice.store.timeline(chat, None, 100).unwrap().len();
    let before = (entries(&alice), alice.store.decrees(chat).unwrap().len());
    alice.write(chat, Body::MemberRemoved { peer });
    let after = (entries(&alice), alice.store.decrees(chat).unwrap().len());
    assert_eq!(before, after);
    alice.order(chat, &[out(None)]);
    carol.pull(&alice, chat);
    carol.write(chat, back());
    assert!(carol.charter(chat).is_member(bob.id()));
    // What was said behind everybody's back stays where it is.
    assert_eq!(carol.texts(chat), ["hello"]);
}

#[test]
fn a_message_comes_back_if_nobody_could_delete_it() {
    let (mut alice, mut bob, mut carol, chat) = trio();
    alice.order(chat, &[give(bob.id(), RoleId::ADMIN)]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let words = carol.say(chat, "something that Bob does not like");
    let edit = Body::Edited {
        target: words,
        text: "something that Bob really does not like".into(),
    };
    carol.write(chat, edit);
    carol.say(chat, "and more");
    bob.pull(&carol, chat);
    alice.pull(&carol, chat);
    bob.write(chat, Body::Deleted { target: words });
    bob.say(chat, "Order!");
    carol.pull(&bob, chat);
    let shown = ["<deleted>", "and more", "Order!"];
    assert_eq!(carol.texts(chat), shown);
    assert_eq!(bob.texts(chat), shown);

    // But Alice has already taken the role away.
    alice.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    alice.pull(&bob, chat);
    let all = [
        "something that Bob really does not like",
        "and more",
        "Order!",
    ];
    assert_eq!(alice.texts(chat), all);
    for person in [&mut bob, &mut carol] {
        person.pull(&alice, chat);
        // It is not here any more, and others have it.
        assert_eq!(person.texts(chat), ["and more", "Order!"]);
        let holes = person.store.holes(chat).unwrap();
        let pieces = alice.store.collect(chat, &holes, Access::Full, 10);
        person.take(&pieces.unwrap());
        assert_eq!(person.texts(chat), all);
        assert!(person.store.audit(chat).unwrap().is_whole());
        assert_eq!(person.store.search("really", None, 9).unwrap().len(), 1);
    }
}

/// Something that was found by chance on 30 December 2026. If somebody hears that a message was
/// deleted before they hear of the message, and it is the newest one of its author, its text was gone
/// at once. When it turned out that nobody could delete it, nobody asked for it either.
#[test]
fn the_newest_message_comes_back_as_well() {
    let (mut people, chat) = people(5);
    let [alice, bob, carol, dave, erin] = people.as_mut_slice() else {
        unreachable!()
    };
    alice.order(chat, &[give(bob.id(), RoleId::ADMIN)]);
    for person in [&mut *bob, &mut *carol, &mut *dave, &mut *erin] {
        person.pull(alice, chat);
    }
    let text = "something that Bob does not like";
    let picture = Attachment {
        hash: BlobHash::from_bytes([7; 32]),
        name: "bob asleep.png".into(),
        size: 5,
        media: Media::File,
        is_once: false,
        film: None,
    };
    let words = carol.write(
        chat,
        Body::Posted(Message {
            text: text.into(),
            attachments: vec![picture],
            ..Message::default()
        }),
    );
    bob.pull(carol, chat);
    let target = words.id();
    let deletion = bob.write(chat, Body::Deleted { target });
    let demotion = alice.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    alice.pull(carol, chat);
    alice.pull(bob, chat);
    assert_eq!(alice.texts(chat), [text]);

    let tell = |person: &mut Person, op: &Op| match person.store.insert(op, None).unwrap() {
        Inserted::Applied(change) => change,
        other => panic!("{other:?}"),
    };
    for person in [&mut *dave, &mut *erin] {
        tell(person, &deletion);
        tell(person, &words);
        assert_eq!(person.texts(chat), ["<deleted>"]);
    }
    // Its files are looked for again as well.
    assert_eq!(tell(dave, &demotion).revived, [target]);
    assert_eq!(dave.texts(chat), [text]);
    assert_eq!(dave.store.search("Bob", None, 9).unwrap().len(), 1);

    // This is what versions before 1.0.0 have made of it.
    erin.store
        .db
        .execute(
            "UPDATE op SET tail = x'', signature = x'' WHERE id = ?1",
            [target.as_bytes()],
        )
        .unwrap();
    assert_eq!(tell(erin, &demotion).revived, []);
    assert_eq!(erin.texts(chat), [""; 0]);
    let holes = erin.store.holes(chat).unwrap();
    let pieces = alice.store.collect(chat, &holes, Access::Full, 10);
    erin.take(&pieces.unwrap());
    assert_eq!(erin.texts(chat), [text]);
    assert_eq!(erin.store.holes(chat).unwrap(), []);
    assert!(erin.store.audit(chat).unwrap().is_whole());
}

/// Somebody only has another text for a message, but not the message itself. That goes as well when
/// they hear that it was deleted, so it has to come back together with the message.
#[test]
fn what_was_changed_about_a_message_comes_back_as_well() {
    let (mut people, chat) = people(4);
    let [alice, bob, carol, dave] = people.as_mut_slice() else {
        unreachable!()
    };
    alice.order(chat, &[give(bob.id(), RoleId::ADMIN)]);
    carol.pull(alice, chat);
    let target = carol.say(chat, "something that Bob does not like");
    let text = "something that Bob really does not like".to_owned();
    carol.write(
        chat,
        Body::Edited {
            target,
            text: text.clone(),
        },
    );
    alice.pull(carol, chat);
    bob.pull(carol, chat);
    bob.write(chat, Body::Deleted { target });
    // Bob has nothing left but the change, and that only because it is the newest one by Carol.
    dave.pull(bob, chat);
    carol.say(chat, "and more");
    dave.pull(carol, chat);
    assert_eq!(dave.texts(chat), ["and more"]);
    alice.order(chat, &[give(bob.id(), RoleId::MEMBER)]);
    alice.pull(bob, chat);
    alice.pull(carol, chat);
    assert_eq!(alice.texts(chat), [text.as_str(), "and more"]);

    dave.pull(alice, chat);
    let holes = dave.store.holes(chat).unwrap();
    let pieces = alice.store.collect(chat, &holes, Access::Full, 10);
    dave.take(&pieces.unwrap());
    assert_eq!(dave.texts(chat), [text.as_str(), "and more"]);
    assert_eq!(dave.store.search("really", None, 9).unwrap().len(), 1);
    assert!(dave.store.audit(chat).unwrap().is_whole());
}

/// A deletion is only about what counts. Otherwise nothing would be left to judge again when it turns
/// out that somebody was never removed, and what they have said counts after all.
#[test]
fn what_does_not_count_is_not_deleted_either() {
    for is_deleted in [false, true] {
        let (mut people, chat) = people(5);
        let [alice, bob, carol, dave, erin] = people.as_mut_slice() else {
            unreachable!()
        };
        let admins = [bob.id(), erin.id()].map(|peer| give(peer, RoleId::ADMIN));
        alice.order(chat, &admins);
        for person in [&mut *bob, &mut *carol, &mut *dave, &mut *erin] {
            person.pull(alice, chat);
        }
        // Carol does not know yet that she is not a member any more.
        let removal = erin.write(chat, Body::MemberRemoved { peer: carol.id() });
        std::thread::sleep(Duration::from_millis(2));
        let words = carol.write(chat, posted("a swordfish"));
        let target = words.id();
        bob.pull(carol, chat);
        let first = bob.write(chat, Body::Deleted { target });
        let more = carol.write(chat, posted("and more"));
        let second = bob.write(chat, Body::Deleted { target });
        // But whoever has removed her could not do that any more.
        let mut losers = vec![give(erin.id(), RoleId::MEMBER)];
        if !is_deleted {
            losers.push(give(bob.id(), RoleId::MEMBER));
        }
        let demotion = alice.order(chat, &losers);
        for op in [&words, &first, &removal, &more, &second, &demotion] {
            let outcome = dave.store.insert(op, None).unwrap();
            assert!(matches!(outcome, Inserted::Applied(_)), "{outcome:?}");
        }
        for other in [&*carol, &*bob, &*erin] {
            alice.pull(other, chat);
        }
        let texts = [["a swordfish", "and more"], ["<deleted>", "and more"]];
        for person in [&*alice, &*dave] {
            assert_eq!(person.texts(chat), texts[usize::from(is_deleted)]);
            assert_eq!(traces(person, "swordfish"), i64::from(!is_deleted));
        }
    }
}

#[test]
fn there_is_room_for_everybody_but_not_for_more() {
    let mut alice = Person::new();
    let many = |from: u8, count: u8| -> Vec<PeerId> {
        let peers = (0..count).map(|number| PeerId::from_bytes([from + number; 32]));
        peers.collect()
    };
    let chat = group(&mut alice, &many(1, 90));
    let peers = many(100, 50);
    alice.write(chat, Body::MembersAdded { peers });
    assert_eq!(alice.members(chat).len(), MAX_MEMBERS);
}

#[test]
fn what_an_older_version_could_not_read_is_read_later() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let (mut alice, mut carol) = (Person::new(), Person::new());
    let identity = Identity::generate().unwrap();
    let store = Store::open(&path, identity.peer()).unwrap();
    let mut bob = Person { identity, store };
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    let class = GroupKind::Class.orders(alice.id());
    alice.order(chat, &class);
    carol.pull(&alice, chat);
    carol.pretend(chat, posted("I can still write"));
    alice.pull(&carol, chat);
    alice.say(chat, "Not for everybody");
    bob.pull(&alice, chat);
    let texts = ["Not for everybody"];
    assert_eq!(bob.texts(chat), texts);

    // This is what version 0.7 makes of it.
    bob.store
        .db
        .execute_batch(
            "UPDATE op SET kind = -2 WHERE kind = -5; UPDATE op SET kind = 1 WHERE kind = -99;
             DROP INDEX op_governing; DROP INDEX op_unread;",
        )
        .unwrap();
    let Person { identity, store } = bob;
    drop(store);
    let store = Store::open(&path, identity.peer()).unwrap();
    let mut bob = Person { identity, store };
    assert_eq!(bob.texts(chat), texts);
    assert_eq!(bob.charter(chat), alice.charter(chat));
    let refusal = bob.refusal(chat, posted("and me?"));
    assert_eq!(refusal, Some(Refusal::Lacks(Right::Write)));
}

// --- Everything at once -------------------------------------------------------------------

/// Something that somebody does, whether or not they may.
#[derive(Debug, Clone)]
enum Deed {
    Say,
    /// A message with a card, and something that is done with one.
    Deal,
    Move(usize),
    React(usize),
    Pin(usize, bool),
    Delete(usize),
    Edit(usize),
    Add(usize),
    Remove(usize),
    Rename,
    Order(Vec<OrderPlan>),
    Suggest(Vec<OrderPlan>),
    Propose(u32),
    Vote(usize, bool),
}

/// An order about people and roles that are only known later.
#[derive(Debug, Clone)]
enum OrderPlan {
    Name(usize),
    Rank(usize, u32),
    Allow(usize, Right, bool),
    Pause(usize, u32),
    End(usize),
    Give(usize, usize),
    Except(usize, Right, Option<bool>, u8),
    KeepOut(usize, u8),
    ByVote(Right, bool),
    Hold(usize, u64),
    Kick(usize),
    Elect(usize),
}

/// How somebody writes something down.
#[derive(Debug, Clone, Copy)]
enum Manner {
    Honest,
    /// As if it had been so many milliseconds ago, and as if they had seen nothing of others.
    Backdated(u64),
    /// Like a version before 0.8.0, which does not say what was known.
    Older,
}

const PEOPLE: usize = 5;
/// How many come later, and hear of everything at once.
const NEWCOMERS: usize = 3;

fn who() -> impl Strategy<Value = usize> {
    0..PEOPLE
}

/// Those who may do more do more.
fn doer() -> impl Strategy<Value = usize> {
    prop_oneof![3 => Just(0), 4 => Just(1), 3 => Just(2), 2 => Just(3), 1 => Just(4)]
}

fn right() -> impl Strategy<Value = Right> {
    prop::sample::select(Right::ALL.to_vec())
}

fn plan() -> impl Strategy<Value = OrderPlan> {
    let role = || 0..5_usize;
    prop_oneof![
        2 => role().prop_map(OrderPlan::Name),
        1 => (role(), 1..2_000_000_000_u32).prop_map(|(role, rank)| OrderPlan::Rank(role, rank)),
        4 => (role(), right(), any::<bool>()).prop_map(|(a, b, on)| OrderPlan::Allow(a, b, on)),
        1 => (role(), 0..3_u32).prop_map(|(role, pause)| OrderPlan::Pause(role, pause)),
        1 => role().prop_map(OrderPlan::End),
        6 => (who(), role()).prop_map(|(who, role)| OrderPlan::Give(who, role)),
        3 => (who(), right(), any::<Option<bool>>(), 0..3_u8)
            .prop_map(|(who, right, on, until)| OrderPlan::Except(who, right, on, until)),
        1 => (who(), 0..3_u8).prop_map(|(who, until)| OrderPlan::KeepOut(who, until)),
        1 => (right(), any::<bool>()).prop_map(|(right, on)| OrderPlan::ByVote(right, on)),
        1 => (who(), 0..20_u64).prop_map(|(who, up_to)| OrderPlan::Hold(who, up_to)),
        1 => who().prop_map(OrderPlan::Kick),
        1 => who().prop_map(OrderPlan::Elect),
    ]
}

fn deed() -> impl Strategy<Value = Deed> {
    let what = || 0..12_usize;
    // Together, most of them are not allowed.
    let plans = || prop_oneof![5 => vec_of(plan(), 1), 1 => vec_of(plan(), 2)];
    prop_oneof![
        5 => Just(Deed::Say),
        1 => Just(Deed::Deal),
        1 => what().prop_map(Deed::Move),
        1 => what().prop_map(Deed::React),
        1 => (what(), any::<bool>()).prop_map(|(what, on)| Deed::Pin(what, on)),
        2 => what().prop_map(Deed::Delete),
        1 => what().prop_map(Deed::Edit),
        2 => who().prop_map(Deed::Add),
        2 => who().prop_map(Deed::Remove),
        1 => Just(Deed::Rename),
        9 => plans().prop_map(Deed::Order),
        2 => plans().prop_map(Deed::Suggest),
        1 => (1..99_u32).prop_map(Deed::Propose),
        2 => (what(), any::<bool>()).prop_map(|(what, on)| Deed::Vote(what, on)),
    ]
}

/// Something that takes a power.
fn powerful() -> impl Strategy<Value = Deed> {
    let one = |plan| Deed::Order(vec![plan]);
    prop_oneof![
        2 => (0..12_usize).prop_map(Deed::Delete),
        1 => who().prop_map(Deed::Add),
        3 => who().prop_map(Deed::Remove),
        3 => (who(), 1..4_usize).prop_map(move |(who, at)| one(OrderPlan::Give(who, at))),
        1 => (1..4_usize, right(), any::<bool>())
            .prop_map(move |(at, right, on)| one(OrderPlan::Allow(at, right, on))),
        1 => (who(), 0..3_u8).prop_map(move |(who, to)| one(OrderPlan::KeepOut(who, to))),
    ]
}

/// Somebody uses a power, and somebody else takes it away at the same moment. Afterwards, some of
/// them meet, and it can be given back.
fn struggle() -> impl Strategy<Value = Vec<Step>> {
    let one = |plan| Deed::Order(vec![plan]);
    let taken = prop_oneof![
        4 => Just(None),
        1 => prop::sample::select(vec![Right::Remove, Right::Roles, Right::DeleteOthers])
            .prop_map(Some),
    ];
    let meeting = prop_oneof![
        2 => who().prop_map(Step::Gather),
        1 => (who(), who()).prop_map(|(to, from)| Step::Meet(to, from)),
    ];
    let deeds = prop::collection::vec((powerful(), manner()), 1..3);
    let said = prop_oneof![
        3 => Just(Deed::Say),
        1 => Just(Deed::Deal),
        1 => (0..3_usize).prop_map(Deed::Move),
    ];
    let parts = (
        1..3_usize,
        0..2_usize,
        deeds,
        taken,
        2..4_usize,
        said,
        meeting,
        0..20_u64,
    );
    parts.prop_map(
        move |(loser, above, deeds, taken, to, said, meeting, number)| {
            let above = above.min(loser - 1);
            let mut steps: Vec<Step> = deeds
                .into_iter()
                .map(|(deed, manner)| Step::Do(loser, deed, manner))
                .collect();
            let take = match taken {
                Some(right) => OrderPlan::Allow(4 - loser.min(3), right, false),
                None => OrderPlan::Give(loser, to),
            };
            steps.push(Step::Do(above, one(take), Manner::Honest));
            steps.push(Step::Do(3, said, Manner::Honest));
            steps.push(meeting);
            if number % 4 == 0 {
                steps.push(Step::Do(
                    above,
                    one(OrderPlan::Hold(loser, number)),
                    Manner::Honest,
                ));
            }
            // An admin, or the other role that has some powers.
            let back = one(OrderPlan::Give(loser, if loser == 1 { 1 } else { 3 }));
            steps.push(Step::Do(0, back, Manner::Honest));
            steps.push(Step::Gather(PEOPLE - 1));
            steps
        },
    )
}

/// Nobody can decide much alone.
fn council() -> impl Strategy<Value = Deed> {
    let motion = prop_oneof![
        3 => who().prop_map(OrderPlan::Kick),
        3 => (who(), 1..4_usize).prop_map(|(who, role)| OrderPlan::Give(who, role)),
        1 => (1..4_usize, right(), any::<bool>())
            .prop_map(|(role, right, on)| OrderPlan::Allow(role, right, on)),
        1 => (who(), 0..3_u8).prop_map(|(who, until)| OrderPlan::KeepOut(who, until)),
        1 => (right(), any::<bool>()).prop_map(|(right, on)| OrderPlan::ByVote(right, on)),
    ];
    prop_oneof![
        2 => Just(Deed::Say),
        1 => (0..12_usize).prop_map(Deed::Delete),
        1 => who().prop_map(Deed::Add),
        5 => vec_of(motion, 1).prop_map(Deed::Suggest),
        // Usually, everybody votes on what is new.
        12 => (0..3_usize, prop::bool::weighted(0.9)).prop_map(|(what, on)| Deed::Vote(what, on)),
    ]
}

fn vec_of<T: std::fmt::Debug>(
    one: impl Strategy<Value = T>,
    count: usize,
) -> impl Strategy<Value = Vec<T>> {
    prop::collection::vec(one, count)
}

fn manner() -> impl Strategy<Value = Manner> {
    prop_oneof![
        6 => Just(Manner::Honest),
        1 => (0..40_u64).prop_map(Manner::Backdated),
        1 => Just(Manner::Older),
    ]
}

/// What happens next: somebody does something, or two of them compare what they have.
#[derive(Debug, Clone)]
enum Step {
    Do(usize, Deed, Manner),
    Meet(usize, usize),
    Gather(usize),
}

fn steps(deed: impl Strategy<Value = Deed>) -> impl Strategy<Value = Vec<Step>> {
    let step = prop_oneof![
        5 => (doer(), deed, manner()).prop_map(|(who, deed, how)| Step::Do(who, deed, how)),
        1 => (who(), who()).prop_map(|(to, from)| Step::Meet(to, from)),
        // Now and then, everybody is there but one.
        1 => who().prop_map(Step::Gather),
    ];
    prop::collection::vec(step, 0..50)
}

/// Some may do more than others.
fn ranks() -> Vec<OrderPlan> {
    vec![
        OrderPlan::Give(1, 1),
        OrderPlan::Name(3),
        OrderPlan::Allow(3, Right::Roles, true),
        OrderPlan::Allow(3, Right::Remove, true),
        OrderPlan::Allow(3, Right::DeleteOthers, true),
        OrderPlan::Give(2, 3),
    ]
}

/// Whatever is about people needs a vote.
fn ballots() -> Vec<OrderPlan> {
    let rights = [Right::Remove, Right::Restrict, Right::Roles];
    rights.map(|right| OrderPlan::ByVote(right, true)).into()
}

/// The roles that there can be.
fn role(number: usize) -> RoleId {
    let own = |number: u32| -> RoleId {
        // There is no other way to a certain number than the one over the network.
        postcard::from_bytes(&postcard::to_stdvec(&(number + 100)).unwrap()).unwrap()
    };
    match number {
        0 => RoleId::OWNER,
        1 => RoleId::ADMIN,
        2 => RoleId::MEMBER,
        other => own(other as u32),
    }
}

fn orders(plans: &[OrderPlan], people: &[PeerId]) -> Vec<Order> {
    let until = |number: u8| match number {
        0 => Until::Changed,
        1 => Until::Voice,
        _ => Until::Time(Timestamp::now()),
    };
    let orders = plans.iter().map(|plan| match *plan {
        OrderPlan::Name(at) => Order::Name {
            role: role(at),
            name: format!("role {at}"),
        },
        OrderPlan::Rank(at, rank) => Order::Rank {
            role: role(at),
            rank,
        },
        OrderPlan::Allow(at, right, on) => allow(role(at), right, on),
        OrderPlan::Pause(at, seconds) => Order::Limit {
            role: role(at),
            limit: Limit::Pause(seconds),
        },
        OrderPlan::End(at) => Order::End(role(at)),
        OrderPlan::Give(who, at) => give(people[who], role(at)),
        OrderPlan::Except(who, right, on, how) => except(people[who], right, on, until(how)),
        OrderPlan::KeepOut(who, how) => Order::KeepOut {
            peer: people[who],
            until: (how > 0).then(|| until(2 * (how - 1))),
        },
        OrderPlan::ByVote(right, is_needed) => Order::ByVote {
            rights: right.into(),
            is_needed,
        },
        OrderPlan::Hold(who, up_to) => Order::Hold {
            peer: people[who],
            up_to,
        },
        OrderPlan::Kick(who) => Order::Remove(people[who]),
        OrderPlan::Elect(who) => Order::Elect {
            peer: people[who],
            silent_since: Timestamp::default(),
        },
    });
    orders.collect()
}

/// What somebody writes for that, if there is anything to do it with.
fn body(
    person: &Person,
    people: &[PeerId],
    chat: ConversationId,
    deed: &Deed,
    number: usize,
) -> Option<Body> {
    let find = |which: usize, is_one: fn(&Content) -> bool| {
        let entries = person.store.timeline(chat, None, 20).unwrap().into_iter();
        let found: Vec<Entry> = entries.filter(|entry| is_one(&entry.content)).collect();
        Some(found.get(which % found.len().max(1))?.id)
    };
    let message = |which| find(which, |content| matches!(content, Content::Message { .. }));
    let has_card = |content: &Content| matches!(content, Content::Message { card: Some(_), .. });
    Some(match deed {
        Deed::Say => posted(&format!("number {number}")),
        Deed::Deal => card(&format!("card {number}")),
        Deed::Move(which) => moved(find(*which, has_card)?, &format!("move {number}")),
        Deed::React(which) => Body::Reacted {
            target: message(*which)?,
            emoji: "👍".into(),
            on: true,
        },
        Deed::Pin(which, on) => Body::Pinned {
            target: message(*which)?,
            on: *on,
        },
        Deed::Delete(which) => Body::Deleted {
            target: message(*which)?,
        },
        Deed::Edit(which) => Body::Edited {
            target: message(*which)?,
            text: format!("changed {number}"),
        },
        Deed::Add(who) => Body::MembersAdded {
            peers: vec![people[*who]],
        },
        Deed::Remove(who) => Body::MemberRemoved { peer: people[*who] },
        Deed::Rename => Body::GroupChanged {
            name: Some(format!("name {number}")),
            emblem: None,
        },
        Deed::Order(plans) => Body::Ordered {
            orders: orders(plans, people),
        },
        Deed::Suggest(plans) => Body::Suggested {
            orders: orders(plans, people),
        },
        Deed::Propose(days) => Body::Proposed {
            rule: Rule::Keep(Some(*days)),
        },
        Deed::Vote(which, agrees) => {
            let all = person.store.proposals(chat).unwrap();
            Body::Voted {
                target: all.iter().rev().nth(*which % all.len().max(1))?.id,
                agrees: *agrees,
            }
        }
    })
}

/// Writes something in a manner that no LANlah of this version would.
fn cheat(person: &mut Person, chat: ConversationId, body: Body, manner: Manner) -> Option<Op> {
    let tip = {
        let db = &person.store.db;
        let conversation = log::conversation_row(db, chat).unwrap()?;
        let author = log::known_peer(db, person.id()).unwrap()?;
        log::tip(
            db,
            Place {
                conversation,
                author,
            },
        )
        .unwrap()
    };
    let latest = person.chain_time(chat);
    let time = match manner {
        Manner::Backdated(back) => latest.shifted(-(back as i64)),
        _ => Timestamp::now().after(latest),
    };
    let header = Header {
        conversation: chat,
        author: person.id(),
        seq: tip.map_or(0, |tip| tip.seq as u64) + 1,
        time,
    };
    let links = Links {
        previous: tip.map(|tip| tip.id),
        seen: Vec::new(),
    };
    let op = Op::sign(header, body, links, &person.identity).ok()?;
    let outcome = person.store.insert(&op, None).unwrap();
    matches!(outcome, Inserted::Applied(_)).then_some(op)
}

/// Lets somebody have everything that somebody else has, in some order, until nothing else fits.
/// The order depends on `seed`.
fn tell(to: &mut Person, from: &Person, chat: ConversationId, seed: u64) {
    let theirs = from.store.state(chat, Access::Full).unwrap();
    for round in 0..50 {
        let mut lacking = to.store.lacking(&theirs).unwrap();
        lacking.extend(to.store.holes(chat).unwrap());
        let pieces = from.store.collect(chat, &lacking, Access::Full, 1000);
        let mut ops = Vec::new();
        let mut claim = None;
        for piece in pieces.unwrap() {
            match piece {
                Piece::Op(signed) => ops.push(handed(signed.verify().unwrap(), claim.take())),
                Piece::Gone { stretch, id, time } => claim = Some(Claim { stretch, id, time }),
            }
        }
        ops.sort_by_key(|handed| {
            let mut hasher = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(handed.op.id(), seed, round), &mut hasher);
            std::hash::Hasher::finish(&hasher)
        });
        let outcomes = to.store.insert_all(&ops).unwrap();
        let is_new = |outcome: &Inserted| matches!(outcome, Inserted::Applied(_));
        if !outcomes.iter().any(is_new) {
            return;
        }
    }
    panic!("it never ends");
}

/// Everything that has to be the same for everybody.
#[derive(Debug, PartialEq)]
struct View {
    charter: Arc<Charter>,
    decrees: Vec<Decree>,
    proposals: Vec<Proposal>,
    members: Vec<PeerId>,
    timeline: Vec<Entry>,
    pinned: Vec<OpId>,
    rules: Rules,
    name: String,
}

fn view(person: &Person, chat: ConversationId) -> View {
    let store = &person.store;
    let Kind::Group { name, .. } = store.conversation(chat).unwrap().unwrap().kind else {
        unreachable!()
    };
    let mut proposals = store.proposals(chat).unwrap();
    for proposal in &mut proposals {
        proposal.votes.sort_by_key(|vote| (vote.time, vote.peer));
    }
    // Whoever was not there does not have to know that something was deleted.
    let mut timeline = store.timeline(chat, None, 1000).unwrap();
    timeline.retain(|entry| entry.content != Content::Deleted);
    let mut pinned: Vec<OpId> = store.pinned(chat).unwrap().iter().map(|e| e.id).collect();
    pinned.sort_unstable();
    View {
        charter: person.charter(chat),
        decrees: store.decrees(chat).unwrap(),
        proposals,
        members: person.members(chat),
        timeline,
        pinned,
        rules: store.rules(chat).unwrap(),
        name,
    }
}

/// A few cases every time, and as many as somebody has the patience for with `PROPTEST_CASES`.
fn cases() -> ProptestConfig {
    let wanted = std::env::var("PROPTEST_CASES").ok();
    ProptestConfig::with_cases(wanted.and_then(|cases| cases.parse().ok()).unwrap_or(40))
}

/// Lets five people do all of that, and makes sure that they agree about it in the end.
fn agree(beginning: &[OrderPlan], steps: &[Step], seeds: [u64; 3]) -> Result<View, TestCaseError> {
    let mut people: Vec<Person> = (0..PEOPLE).map(|_| Person::new()).collect();
    let ids: Vec<PeerId> = people.iter().map(Person::id).collect();
    // The last one is not there from the beginning.
    let chat = group(&mut people[0], &ids[1..PEOPLE - 1]);
    if !beginning.is_empty() {
        people[0].order(chat, &orders(beginning, &ids));
    }
    let (first, others) = people.split_first_mut().unwrap();
    for other in others {
        tell(other, first, chat, 0);
    }
    for (number, step) in steps.iter().enumerate() {
        match step {
            Step::Meet(to, from) => {
                if let Ok([to, from]) = people.get_disjoint_mut([*to, *from]) {
                    tell(to, from, chat, seeds[0]);
                }
            }
            Step::Gather(but) => {
                let first = (but + 1) % PEOPLE;
                // Somebody hears everything, and then everybody hears it from them.
                for is_back in [false, true] {
                    for other in (0..PEOPLE).filter(|other| other != but) {
                        let (to, from) = if is_back {
                            (other, first)
                        } else {
                            (first, other)
                        };
                        if let Ok([to, from]) = people.get_disjoint_mut([to, from]) {
                            tell(to, from, chat, seeds[1]);
                        }
                    }
                }
            }
            Step::Do(who, deed, manner) => {
                let person = &mut people[*who];
                // Nobody takes anything from strangers.
                let id = person.id();
                if person.store.access(chat, id).unwrap() == Access::Nothing {
                    continue;
                }
                let Some(body) = body(person, &ids, chat, deed, number) else {
                    continue;
                };
                match manner {
                    // Some of it makes no sense at all, and cannot even be written down.
                    Manner::Honest => drop(person.store.pretend(&person.identity, chat, body)),
                    _ => drop(cheat(person, chat, body, *manner)),
                }
                // What was worked out bit by bit is the same as if it is done at once.
                let known = person.charter(chat);
                person.store.groups.forget();
                prop_assert_eq!(person.charter(chat), known);
            }
        }
    }
    // Everybody hears everything, and so do some who have never heard of the group before. Each of
    // them hears it in another order.
    people.extend((0..NEWCOMERS).map(|_| Person::new()));
    for (round, seed) in seeds.iter().enumerate() {
        for to in 0..people.len() {
            for from in 0..people.len() {
                if let Ok([to, from]) = people.get_disjoint_mut([to, from])
                    && (round > 0 || from.store.conversation(chat).unwrap().is_some())
                {
                    let [a, b, ..] = *from.id().as_bytes();
                    let [c, d, ..] = *to.id().as_bytes();
                    let seed = seed.wrapping_add(u32::from_le_bytes([a, b, c, d]).into());
                    tell(to, from, chat, seed);
                }
            }
        }
    }
    let first = view(&people[0], chat);
    for person in &people[1..] {
        prop_assert_eq!(&view(person, chat), &first);
    }
    Ok(first)
}

proptest! {
    #![proptest_config(cases())]

    #[test]
    fn everybody_agrees_whatever_happens(steps in steps(deed()), seeds in any::<[u64; 3]>()) {
        agree(&ranks(), &steps, seeds)?;
    }

    #[test]
    fn everybody_agrees_who_has_lost_a_power(
        struggles in prop::collection::vec(struggle(), 0..6),
        seeds in any::<[u64; 3]>(),
    ) {
        agree(&ranks(), &struggles.concat(), seeds)?;
    }

    #[test]
    fn everybody_agrees_on_what_was_voted(
        steps in steps(council()),
        seeds in any::<[u64; 3]>(),
    ) {
        agree(&ballots(), &steps, seeds)?;
    }
}

#[test]
fn a_long_history_is_read_quickly() {
    // Somebody who changes roles all the time, and a class that never stops talking.
    let (mut people, chat) = people(3);
    let bob = people[1].id();
    let owner = &mut people[0];
    let began = std::time::Instant::now();
    for number in 0..300 {
        let is_allowed = number % 2 == 0;
        owner.order(chat, &[allow(RoleId::MEMBER, Right::Write, is_allowed)]);
        owner.order(
            chat,
            &[except(bob, Right::Show, Some(is_allowed), Until::Changed)],
        );
        owner.say(chat, "words");
    }
    let written = began.elapsed();
    owner.store.groups.forget();
    let began = std::time::Instant::now();
    owner.charter(chat);
    let read = began.elapsed();
    println!("written in {written:?}, read in {read:?}");
    assert!(read < Duration::from_secs(2), "{read:?}");
}

/// Something that was found by chance on 30 December 2026. An admin loses their power several times
/// while they still use it. Whoever had heard of it bit by bit came to another result than those
/// who heard everything at once.
#[test]
fn what_was_in_doubt_once_is_not_forgotten() {
    use Deed::{Remove, Say};
    use OrderPlan::{Allow, Give, Hold};
    use Step::{Gather, Meet};

    let one = |who, plan| Step::Do(who, Deed::Order(vec![plan]), Manner::Honest);
    let honest = |who, deed| Step::Do(who, deed, Manner::Honest);
    let steps = [
        one(1, Give(3, 3)),
        one(0, Give(1, 2)),
        honest(3, Say),
        Gather(4),
        one(0, Hold(1, 0)),
        one(0, Give(1, 1)),
        Gather(4),
        honest(1, Remove(3)),
        one(1, Allow(2, Right::DeleteOthers, false)),
        one(0, Give(1, 3)),
        honest(3, Say),
        Gather(2),
        one(0, Give(1, 1)),
        Gather(4),
        one(1, Give(4, 3)),
        one(1, Give(0, 3)),
        one(0, Give(1, 2)),
        honest(3, Say),
        one(0, Give(1, 1)),
        Gather(4),
        one(1, Allow(2, Right::Write, false)),
        honest(1, Deed::Delete(8)),
        one(0, Give(1, 3)),
        honest(3, Say),
        Meet(0, 4),
        one(0, Give(1, 1)),
        Gather(4),
    ];
    // Whether it went wrong depended on who has which identity.
    for seed in 0..12 {
        agree(&ranks(), &steps, [seed, seed + 100, seed + 200]).unwrap();
    }
}
