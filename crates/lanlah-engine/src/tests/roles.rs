//! A group decides who is heard and who shows something, at once and for those who are talking.

use lanlah_wire::control::Hand;
use lanlah_wire::order::{Order, Right, Rights, RoleId, Until};

use super::*;
use crate::{Interest, Refusal};

/// A class: Anna teaches Bob and Carol, and all of them are in its voice.
fn class() -> (Client, Client, Client, ConversationId) {
    let mut people = ["Anna", "Bob", "Carol"].map(Client::new);
    let group = gather_as(&mut people, GroupKind::Class, |_one, _other| None);
    let [anna, bob, carol] = people;
    (anna, bob, carol, group)
}

fn except(peer: PeerId, right: Right, is_allowed: Option<bool>, until: Until) -> Vec<Order> {
    vec![Order::Except {
        peer,
        rights: right.into(),
        is_allowed,
        until,
    }]
}

impl Client {
    fn hands(&mut self, accept: impl Fn(&[(PeerId, Hand)]) -> bool) -> Vec<(PeerId, Hand)> {
        self.wait("raised hands", |event| match event {
            Event::Hands(hands) if accept(&hands) => Some(hands),
            _ => None,
        })
    }

    /// Waits until the group lets this client do something in the voice, or not any more.
    fn rights(&mut self) -> (Rights, Rights) {
        self.wait("other rights", |event| match event {
            Event::Notice(Notice::Rights { gained, lost, .. }) => Some((gained, lost)),
            _ => None,
        })
    }
}

#[test]
fn only_those_are_heard_whom_the_teacher_lets_speak() {
    let (mut anna, mut bob, mut carol, class) = class();
    let speak = Rights::from(Right::Speak);
    let silenced = |voices: &Voices| voices.silenced.len() == 2 && voices.guarded.len() == 1;
    bob.voices(silenced);
    anna.hears_only(&[]);
    bob.hears_only(&["A"]);
    carol.hears_only(&["A"]);

    // Bob raises a hand, which everybody sees.
    bob.send(Command::RaiseHand(class, speak));
    let asks = bob.me;
    let is_up = |hands: &[(PeerId, Hand)]| {
        hands
            .iter()
            .any(|(peer, hand)| *peer == asks && hand.wants == speak)
    };
    for client in [&mut anna, &mut bob, &mut carol] {
        client.hands(is_up);
    }
    // Only the teacher can do something about it.
    carol.send(Command::LowerHand(class, asks));
    let order =
        |is_allowed| Command::Order(class, except(asks, Right::Speak, is_allowed, Until::Voice));
    carol.send(order(Some(true)));
    let refusal = Refusal::Lacks(Right::Mute);
    assert_eq!(carol.notice(), Notice::Refused(refusal));
    anna.send(order(Some(true)));
    assert_eq!(bob.rights(), (speak, Rights::NONE));
    for client in [&mut anna, &mut bob, &mut carol] {
        client.hands(<[_]>::is_empty);
    }
    // His microphone is off until he switches it on. He may have forgotten that he wanted to talk.
    let has_word = |voices: &Voices| voices.has_word && voices.is_muted;
    bob.voices(has_word);
    anna.hears_only(&[]);
    carol.hears_only(&["A"]);
    bob.send(Command::Mute(false));
    bob.voices(|voices| !voices.has_word && !voices.is_muted);
    anna.hears_only(&["B"]);
    carol.hears_only(&["A", "B"]);
    bob.hears_only(&["A"]);

    // As soon as the teacher has gone, the lesson is over, and so is that.
    anna.send(Command::LeaveVoice);
    assert_eq!(bob.rights(), (Rights::NONE, speak));
    carol.hears_only(&[]);
    std::thread::sleep(Duration::from_millis(20));
    anna.send(Command::JoinVoice(class));
    carol.hears_only(&["A"]);
    anna.hears_only(&[]);

    // This is not the time for it.
    bob.send(Command::RaiseHand(class, speak));
    anna.hands(is_up);
    anna.send(Command::LowerHand(class, asks));
    let teacher = anna.me;
    bob.hands(<[_]>::is_empty);
    assert_eq!(bob.notice(), Notice::NotNow(class, teacher));
    carol.hands(<[_]>::is_empty);
}

#[test]
fn whoever_may_not_hear_gets_nothing() {
    let (mut anna, mut bob, carol, group) = meeting();
    anna.hears_only(&["B", "C"]);
    let soon = Until::Time(Timestamp::now().shifted(2500));
    let orders = except(bob.me, Right::Hear, Some(false), soon);
    anna.send(Command::Order(group, orders));
    let deaf = [bob.me];
    bob.voices(|voices| voices.deafened == deaf);
    bob.hears_only(&[]);
    // He is still heard, and nobody else has to do without anything.
    carol.hears_only(&["A", "B"]);
    // After that time, everything is as before, without anybody doing anything.
    bob.voices(|voices| voices.deafened.is_empty());
    bob.hears_only(&["A", "C"]);
    assert_eq!(anna.rights_seen(), 0);
}

impl Client {
    /// How often this client was told until now that it may do something else.
    fn rights_seen(&mut self) -> usize {
        let mut count = 0;
        while let Ok(event) = self.event() {
            count += usize::from(matches!(event, Event::Notice(Notice::Rights { .. })));
        }
        count
    }
}

#[test]
fn only_those_show_something_who_may() {
    let (mut anna, mut bob, mut carol, class) = class();
    bob.send(Command::StartShow(DUNES));
    let refusal = Refusal::Lacks(Right::Show);
    assert_eq!(bob.notice(), Notice::Refused(refusal));

    anna.send(Command::StartShow(DUNES));
    let teacher = anna.me;
    for client in [&mut bob, &mut carol] {
        client.shows(|shows| shows.others.len() == 1);
        let screen = client.watch(teacher, 180);
        next_picture(&screen, 180, 0);
    }
    anna.shows(|shows| shows.audience.len() == 2);
    // Bob has to look away for a while.
    let watch = |is_allowed| {
        Command::Order(
            class,
            except(bob.me, Right::Watch, is_allowed, Until::Changed),
        )
    };
    let (stop, go_on) = (watch(Some(false)), watch(None));
    let remaining = [carol.me];
    anna.send(stop);
    anna.shows(|shows| shows.audience == remaining);
    bob.shows(|shows| shows.others.is_empty() && shows.watched.is_empty());
    anna.send(go_on);
    bob.shows(|shows| shows.others.len() == 1);
    let screen = bob.watch(teacher, 180);
    next_picture(&screen, 180, 0);

    // The teacher lets Bob show something as well, and ends it again.
    let student = bob.me;
    let show = |is_allowed| {
        Command::Order(
            class,
            except(student, Right::Show, is_allowed, Until::Voice),
        )
    };
    anna.send(show(Some(true)));
    assert_eq!(bob.rights().0, Rights::from(Right::Show));
    bob.send(Command::StartShow(DUNES));
    carol.shows(|shows| shows.others.len() == 2);
    let screen = carol.watch(student, 180);
    next_picture(&screen, 180, 0);
    anna.send(show(None));
    bob.shows(|shows| shows.own.is_none() && shows.others.len() == 1);
    carol.shows(|shows| shows.others.len() == 1 && shows.watched.len() == 1);
}

#[test]
fn whoever_is_kept_out_stays_out() {
    let (mut anna, mut bob, mut carol, group) = meeting();
    let gone = bob.me;
    anna.send(Command::KeepOut {
        conversation: group,
        peer: gone,
        until: Some(Until::Changed),
    });
    bob.voices(|voices| voices.own.is_none());
    let is_out = |conversation: &Conversation| conversation.members.len() == 2;
    carol.conversation(is_out);
    carol.send(Command::AddMembers(group, vec![gone]));
    carol.post(group, "he cannot come back");
    anna.hears("he cannot come back");
    // Whatever comes after this is about the group as it is now.
    anna.send(Command::SetInterest(group, Interest::Personal));
    let known = anna.conversation(|conversation| conversation.interest == Interest::Personal);
    assert!(is_out(&known), "{:?}", known.members);
    let charter = known.kind.charter().unwrap();
    assert!(charter.office(gone).unwrap().exile.is_some());
    anna.send(Command::KeepOut {
        conversation: group,
        peer: gone,
        until: None,
    });
    anna.send(Command::AddMembers(group, vec![gone]));
    carol.conversation(|conversation| conversation.members.len() == 3);
    bob.conversation(|conversation| conversation.joined);
}

#[test]
fn a_vote_brings_somebody_in_who_learns_everything() {
    let (mut anna, mut bob) = (Client::new("Anna"), Client::new("Bob"));
    let mut carol = Client::new("Carol");
    anna.meet(&bob);
    anna.meet(&carol);
    // Either of them can be the first one.
    let mut there = HashSet::new();
    anna.wait("both coming online", |event| match event {
        Event::Person(person) if person.connection.is_some() => {
            there.insert(person.id);
            (there.len() == 2).then_some(())
        }
        _ => None,
    });
    anna.send(Command::CreateGroup {
        name: "Chess".into(),
        emblem: String::new(),
        members: vec![bob.me],
        kind: GroupKind::Friends,
    });
    let group = anna.opened();
    anna.post(group, "who plays?");
    anna.send(Command::Order(
        group,
        vec![Order::ByVote {
            rights: Right::Add.into(),
            is_needed: true,
        }],
    ));
    bob.conversation(|conversation| {
        let charter = conversation.kind.charter();
        charter.is_some_and(|charter| charter.by_vote.has(Right::Add))
    });
    bob.send(Command::Suggest(group, vec![Order::Add(vec![carol.me])]));
    let proposal = anna.wait("a proposal", |event| match event {
        Event::Entries { added, .. } => {
            let mut added = added.into_iter();
            added.find(|entry| matches!(entry.content, Content::Proposal(_)))
        }
        _ => None,
    });
    // Bob does not know Carol, so nobody but Anna can tell her anything.
    anna.send(Command::Vote {
        conversation: group,
        proposal: proposal.id,
        agrees: true,
    });
    carol.hears("who plays?");
    bob.conversation(|conversation| conversation.members.len() == 3);
}

#[test]
fn what_nobody_could_delete_comes_back() {
    let (mut anna, mut bob, mut carol, group) = meeting();
    let peer = bob.me;
    let give = |role| Command::Order(group, vec![Order::Give { peer, role }]);
    anna.send(give(RoleId::ADMIN));
    let is_admin = |conversation: &Conversation| {
        let charter = conversation.kind.charter().unwrap();
        charter.role_of(peer) == RoleId::ADMIN
    };
    bob.conversation(is_admin);
    carol.post(group, "please keep this");
    let words = bob.hears("please keep this").id;
    // Somebody has to have said something after it, or it would only be hidden.
    carol.post(group, "and this");
    bob.hears("and this");
    anna.hears("and this");

    // Anna is away when Bob deletes something, and takes the role away before she hears of it.
    let block = |blocked| PeerPreferences {
        blocked,
        ..PeerPreferences::default()
    };
    for other in [bob.me, carol.me] {
        anna.send(Command::SetPreferences(other, block(true)));
    }
    for client in [&mut bob, &mut carol] {
        let friend = anna.me;
        client.wait("somebody going offline", |event| match event {
            Event::Person(person) => {
                (person.id == friend && person.connection.is_none()).then_some(())
            }
            _ => None,
        });
    }
    bob.send(Command::Delete(group, words));
    carol.wait("a message being deleted", |event| match event {
        Event::Entries { changed, .. } => {
            let mut deleted = changed.iter().filter(|e| e.content == Content::Deleted);
            deleted.any(|entry| entry.id == words).then_some(())
        }
        _ => None,
    });
    anna.send(give(RoleId::MEMBER));
    anna.conversation(|conversation| !is_admin(conversation));
    for other in [bob.me, carol.me] {
        anna.send(Command::SetPreferences(other, block(false)));
    }
    for client in [&mut anna, &mut bob, &mut carol] {
        let start = Instant::now();
        loop {
            let history = client.history(group);
            if texts(&history).contains(&"please keep this") {
                break;
            }
            assert!(start.elapsed() < PATIENCE, "{:?}", texts(&history));
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
