//! Messages that a plugin draws, and what everybody does with them.

use lanlah_wire::card::{Card, PluginId};
use lanlah_wire::order::{GroupKind, Order, RoleId};

use super::*;

pub(super) fn card(data: &str) -> Body {
    let author = PeerId::from_bytes([9; 32]);
    Body::Posted(Message {
        text: "- [ ] milk".into(),
        card: Some(Card {
            plugin: PluginId {
                author,
                name: "list".into(),
            },
            kind: "to-do".into(),
            data: data.into(),
        }),
        ..Message::default()
    })
}

pub(super) fn moved(target: OpId, data: &str) -> Body {
    let data = data.into();
    Body::Moved { target, data }
}

impl Person {
    /// What a card says, and what was done with it.
    fn dealt(&self, id: OpId) -> Option<(String, Vec<String>)> {
        let text = |data: &[u8]| String::from_utf8_lossy(data).into_owned();
        match self.store.entry(id).unwrap()?.content {
            Content::Message { card, .. } => card.map(|dealt| {
                let moves = dealt.moves.iter().map(|step| text(&step.data));
                (text(&dealt.card.data), moves.collect())
            }),
            _ => None,
        }
    }
}

#[test]
fn everybody_sees_the_same_moves_in_the_same_order() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let list = alice.write(chat, card("milk")).id();
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    // Both do something without knowing about each other, and one of them goes on after that.
    let first = bob.write(chat, moved(list, "bob ticks"));
    let second = carol.write(chat, moved(list, "carol ticks"));
    bob.pull(&carol, chat);
    let third = bob.write(chat, moved(list, "bob again"));
    let change = alice.store.insert(&third, None).unwrap();
    assert_eq!(change, Inserted::Gap);
    // Whatever arrives first, the order is the same.
    alice.pull(&carol, chat);
    alice.pull(&bob, chat);
    carol.pull(&bob, chat);
    let mut both = [(first, "bob ticks"), (second, "carol ticks")];
    both.sort_by_key(|(op, _)| (op.header().time, op.id()));
    let expected = [both[0].1, both[1].1, "bob again"].map(str::to_owned);
    for person in [&alice, &bob, &carol] {
        let dealt = person.dealt(list).unwrap();
        assert_eq!(dealt, ("milk".to_owned(), expected.to_vec()));
        assert_eq!(person.texts(chat), ["- [ ] milk"]);
    }
}

#[test]
fn a_move_can_arrive_before_its_card() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let list = alice.write(chat, card("milk"));
    bob.pull(&alice, chat);
    let step = bob.write(chat, moved(list.id(), "ticked"));
    let Inserted::Applied(change) = carol.store.insert(&step, None).unwrap() else {
        panic!("it is the first one by Bob");
    };
    // There is nothing to show yet.
    assert_eq!((change.entry, change.added), (None, false));
    assert_eq!(carol.dealt(list.id()), None);
    carol.store.insert(&list, None).unwrap();
    assert_eq!(carol.dealt(list.id()).unwrap().1, ["ticked"]);
    // From then on, every further one is news about the card.
    let another = alice.write(chat, moved(list.id(), "and again"));
    let Inserted::Applied(change) = carol.store.insert(&another, None).unwrap() else {
        panic!("everything before it is there");
    };
    assert_eq!((change.entry, change.added), (Some(list.id()), false));
    // Nothing happens to ordinary messages.
    let plain = alice.say(chat, "hello");
    let step = alice.write(chat, moved(plain, "?"));
    carol.pull(&alice, chat);
    assert_eq!(carol.dealt(plain), None);
    assert_eq!(step.body().and_then(Body::target), Some(plain));
}

#[test]
fn whoever_listens_can_answer_but_not_deal() {
    let (mut teacher, mut student) = (Person::new(), Person::new());
    let chat = group(&mut teacher, &[student.id()]);
    let orders = GroupKind::Class.orders(teacher.id());
    teacher.write(chat, Body::Ordered { orders });
    student.pull(&teacher, chat);
    let question = teacher.write(chat, card("7 x 8?")).id();
    student.pull(&teacher, chat);
    let refused = student.store.append(&student.identity, chat, card("mine"));
    assert!(matches!(
        refused,
        Err(StoreError::NotAllowed(Refusal::Lacks(Right::Write)))
    ));
    student.write(chat, moved(question, "56"));
    teacher.pull(&student, chat);
    assert_eq!(teacher.dealt(question).unwrap().1, ["56"]);

    // Somebody may write, but not with plugins.
    let allow = Order::Allow {
        role: RoleId::MEMBER,
        rights: Right::Write.into(),
        is_allowed: true,
    };
    let orders = vec![allow];
    teacher.write(chat, Body::Ordered { orders });
    student.pull(&teacher, chat);
    student.say(chat, "thank you");
    let refused = student.store.append(&student.identity, chat, card("mine"));
    assert!(matches!(
        refused,
        Err(StoreError::NotAllowed(Refusal::Lacks(Right::Plugins)))
    ));
}

#[test]
fn a_deleted_card_takes_its_moves_along() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let list = alice.write(chat, card("secret")).id();
    bob.pull(&alice, chat);
    let step = bob.write(chat, moved(list, "also secret")).id();
    alice.pull(&bob, chat);
    alice.write(chat, Body::Deleted { target: list });
    alice.say(chat, "never mind");
    bob.pull(&alice, chat);
    let content = |person: &Person, id: OpId| -> i64 {
        let sql = "SELECT length(tail) FROM op WHERE id = ?1";
        let length = person
            .store
            .db
            .query_row(sql, [id.as_bytes()], |row| row.get(0));
        length.unwrap()
    };
    // What Bob did is the newest one by him, so it still has to prove that it exists.
    for person in [&alice, &bob] {
        assert_eq!(person.dealt(list), None);
        assert!(content(person, list) == 0 && content(person, step) > 0);
    }
    bob.say(chat, "ok");
    alice.pull(&bob, chat);
    for person in [&alice, &bob] {
        assert_eq!((content(person, list), content(person, step)), (0, 0));
    }
}

/// Whoever has heard of the deletion has nothing left of the moves, although the card itself is still
/// there, because it is the newest message of its author.
#[test]
fn moves_come_back_if_nobody_could_delete_their_card() {
    let mut people: Vec<Person> = (0..4).map(|_| Person::new()).collect();
    let [alice, bob, carol, dave] = people.as_mut_slice() else {
        unreachable!()
    };
    let chat = group(alice, &[bob.id(), carol.id(), dave.id()]);
    let promote = |peer, role| {
        let orders = vec![Order::Give { peer, role }];
        Body::Ordered { orders }
    };
    alice.write(chat, promote(bob.id(), RoleId::ADMIN));
    carol.pull(alice, chat);
    let list = carol.write(chat, card("milk")).id();
    alice.pull(carol, chat);
    alice.write(chat, moved(list, "alice ticks"));
    alice.say(chat, "done");
    bob.pull(alice, chat);
    dave.pull(alice, chat);
    bob.write(chat, Body::Deleted { target: list });
    dave.pull(bob, chat);
    assert_eq!(dave.dealt(list), None);
    // Alice does not know about that yet.
    alice.write(chat, promote(bob.id(), RoleId::MEMBER));
    alice.pull(bob, chat);
    let dealt = Some(("milk".to_owned(), vec!["alice ticks".to_owned()]));
    assert_eq!(alice.dealt(list), dealt);
    dave.pull(alice, chat);
    let holes = dave.store.holes(chat).unwrap();
    let pieces = alice.store.collect(chat, &holes, Access::Full, 10);
    dave.take(&pieces.unwrap());
    assert_eq!(dave.dealt(list), dealt);
    assert!(dave.store.audit(chat).unwrap().is_whole());
}
