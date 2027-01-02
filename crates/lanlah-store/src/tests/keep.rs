//! Nothing stays for ever, and nothing comes back.

use lanlah_wire::op::Rule;

use super::*;
use crate::keep::{Limit, Old};

const DAY: u64 = 86_400_000;

/// Somebody whose messages can be from any day.
pub(super) struct Writer<'a> {
    person: &'a Person,
    chat: ConversationId,
    seq: u64,
    previous: Option<OpId>,
}

impl<'a> Writer<'a> {
    pub(super) const fn new(person: &'a Person, chat: ConversationId) -> Self {
        Self {
            person,
            chat,
            seq: 0,
            previous: None,
        }
    }

    pub(super) fn write(&mut self, days_ago: u64, body: Body) -> Op {
        self.seq += 1;
        let millis = Timestamp::now().as_millis() - days_ago * DAY + self.seq;
        let header = Header {
            conversation: self.chat,
            author: self.person.id(),
            seq: self.seq,
            time: Timestamp::from_millis(millis),
        };
        let links = Links {
            previous: self.previous,
            seen: Vec::new(),
        };
        let op = Op::sign(header, body, links, &self.person.identity).unwrap();
        self.previous = Some(op.id());
        op
    }
}

/// A group that was started two years ago.
pub(super) fn old_group(owner: &mut Person, members: &[PeerId]) -> ConversationId {
    let nonce = [4; 16];
    let chat = ConversationId::group(owner.id(), &nonce);
    let body = Body::GroupCreated {
        nonce,
        name: "Friends".into(),
        emblem: String::new(),
        members: members.to_vec(),
    };
    let op = Writer::new(owner, chat).write(730, body);
    let outcome = owner.store.insert(&op, None).unwrap();
    assert!(matches!(outcome, Inserted::Applied(_)));
    chat
}

/// A private conversation of two years, as Alice has it. Bob wrote everything.
fn old_times(alice: &mut Person, bob: &Person) -> (ConversationId, Vec<Op>) {
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let mut writer = Writer::new(bob, chat);
    let days = [800, 700, 600, 500, 400, 300, 200, 100, 1];
    let ops: Vec<Op> = days
        .iter()
        .map(|days| writer.write(*days, posted(&format!("{days} days ago"))))
        .collect();
    for op in &ops {
        alice.store.insert(op, None).unwrap();
    }
    (chat, ops)
}

fn prune(person: &mut Person) -> usize {
    let mut count = 0;
    loop {
        // A few at a time, like the application does.
        let pruned = person.store.prune(Timestamp::now(), 2).unwrap();
        count += pruned.count;
        if !pruned.is_unfinished {
            return count;
        }
    }
}

#[test]
fn messages_are_kept_for_a_year() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let (chat, ops) = old_times(&mut alice, &bob);
    let code = alice.chain(chat).code;
    assert_eq!(alice.texts(chat).len(), 9);
    assert_eq!(prune(&mut alice), 5);
    assert_eq!(prune(&mut alice), 0);
    let left = ["300 days ago", "200 days ago", "100 days ago", "1 days ago"];
    assert_eq!(alice.texts(chat), left);

    // The chain still proves how much there was, and it does not come back.
    let chain = alice.chain(chat);
    assert_eq!((chain.length, chain.kept, chain.code), (9, 4, code));
    let audit = alice.store.audit(chat).unwrap();
    assert!(audit.is_whole());
    assert_eq!((audit.checked, audit.gone), (4, 5));
    for op in &ops {
        assert_eq!(alice.store.insert(op, None).unwrap(), Inserted::Known);
    }
    assert_eq!(alice.texts(chat), left);
    assert_eq!(alice.store.search("700", None, 10).unwrap(), []);
}

/// Everything that can be seen of a long conversation.
fn all_texts(person: &Person, chat: ConversationId) -> Vec<String> {
    let entries = person.store.timeline(chat, None, 5000).unwrap();
    let texts = entries.into_iter().filter_map(|entry| match entry.content {
        Content::Message { text, .. } => Some(text),
        _ => None,
    });
    texts.collect()
}

/// Lets somebody hear of messages that were all written so many days ago. Each of them says which
/// one it is.
fn hear(person: &mut Person, writer: &mut Writer<'_>, days: u64, which: std::ops::Range<usize>) {
    let ops: Vec<_> = which
        .map(|number| writer.write(days, posted(&number.to_string())))
        .map(|op| handed(op, None))
        .collect();
    let outcomes = person.store.insert_all(&ops).unwrap();
    let is_new = |outcome: &Inserted| matches!(outcome, Inserted::Applied(_));
    assert!(outcomes.iter().all(is_new));
}

#[test]
fn old_messages_never_leave_a_conversation_empty() {
    let (mut alice, bob) = (Person::new(), Person::new());
    alice.store.set_wishes(Wishes::default());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let mut writer = Writer::new(&bob, chat);
    // Nobody has written for three years.
    hear(&mut alice, &mut writer, 1100, 0..50);
    assert_eq!(prune(&mut alice), 0);
    assert_eq!(all_texts(&alice, chat).len(), 50);
    let about = |person: &Person| person.store.conversation(chat).unwrap().unwrap().forgotten;
    assert_eq!(about(&alice), None);

    // There is a lot more of this one, and still nothing new.
    hear(&mut alice, &mut writer, 1000, 50..1000);
    assert_eq!(prune(&mut alice), 1000 - LAST);
    assert_eq!(prune(&mut alice), 0);
    let left = all_texts(&alice, chat);
    assert_eq!((left.len(), &*left[0]), (LAST, "800"));
    assert_eq!(about(&alice), Some(Forgotten::Old(Keep::USUAL)));
    // An old one only goes when a new one comes.
    hear(&mut alice, &mut writer, 0, 1000..1001);
    assert_eq!(prune(&mut alice), 1);
    let left = all_texts(&alice, chat);
    assert_eq!((left.len(), &*left[0]), (LAST, "801"));
    assert!(alice.store.audit(chat).unwrap().is_whole());

    // Whoever does not want that only keeps what is new.
    alice.store.set_wishes(STRICT);
    assert_eq!(prune(&mut alice), LAST - 1);
    assert_eq!(all_texts(&alice, chat), ["1000"]);
    // It does not come back when they want it again.
    alice.store.set_wishes(Wishes::default());
    assert_eq!(alice.store.holes(chat).unwrap(), []);
}

#[test]
fn what_was_done_with_the_last_messages_stays() {
    let (mut alice, bob) = (Person::new(), Person::new());
    alice.store.set_wishes(Wishes::default());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let mut writer = Writer::new(&bob, chat);
    let mut write = |body| {
        let op = writer.write(900, body);
        let outcome = alice.store.insert(&op, None).unwrap();
        assert!(matches!(outcome, Inserted::Applied(_)));
        op.id()
    };
    let ids: Vec<_> = (0..LAST + 2)
        .map(|number| write(posted(&number.to_string())))
        .collect();
    write(Body::Edited {
        target: ids[1],
        text: "better".into(),
    });
    write(Body::Reacted {
        target: ids[1],
        emoji: "👍".into(),
        on: true,
    });
    // Whatever nobody can see any more does not count.
    write(Body::Deleted { target: ids[9] });
    // So the first one goes, and with the second one the last messages begin.
    assert_eq!(prune(&mut alice), 1);
    let entries = alice.store.timeline(chat, None, 5000).unwrap();
    let first = &entries[0];
    let Content::Message { text, .. } = &first.content else {
        panic!("{first:?}");
    };
    assert_eq!((first.id, &**text), (ids[1], "better"));
    assert_eq!(first.reactions.len(), 1);
    assert!(alice.store.audit(chat).unwrap().is_whole());
}

#[test]
fn a_group_can_let_go_of_its_last_messages() {
    let (mut alice, bob) = (Person::new(), Person::new());
    alice.store.set_wishes(Wishes::default());
    let chat = old_group(&mut alice, &[bob.id()]);
    let mut writer = Writer::new(&bob, chat);
    hear(&mut alice, &mut writer, 600, 0..20);
    assert_eq!(prune(&mut alice), 0);
    let target = alice
        .write(
            chat,
            Body::Proposed {
                rule: Rule::Last(false),
            },
        )
        .id();
    let yes = writer.write(
        0,
        Body::Voted {
            target,
            agrees: true,
        },
    );
    alice.store.insert(&yes, None).unwrap();
    assert_eq!(alice.store.rules(chat).unwrap().last, Some(false));
    assert_eq!(prune(&mut alice), 20);
    assert_eq!(all_texts(&alice, chat), [""; 0]);
}

#[test]
fn newcomers_ask_for_the_last_messages() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = old_group(&mut alice, &[bob.id()]);
    bob.pull(&alice, chat);
    let mut writer = Writer::new(&bob, chat);
    hear(&mut alice, &mut writer, 500, 0..4);
    // Alice only goes by the age, and what is left of it is the end of a chain.
    prune(&mut alice);
    let peers = vec![carol.id()];
    alice.write(chat, Body::MembersAdded { peers });
    carol.pull(&alice, chat);
    assert_eq!(carol.store.holes(chat).unwrap(), []);
    // Carol would like to have what others may still have.
    carol.store.set_wishes(Wishes::default());
    let about = |person: &Person| person.store.conversation(chat).unwrap().unwrap().forgotten;
    assert_eq!(about(&carol), Some(Forgotten::Before));
    let holes = carol.store.holes(chat).unwrap();
    assert_eq!(
        holes.iter().map(|hole| hole.author).collect::<Vec<_>>(),
        [bob.id()]
    );
}

#[test]
fn pinned_messages_stay_with_everything_about_them() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let (chat, ops) = old_times(&mut alice, &bob);
    let target = ops[1].id();
    alice.write(chat, Body::Pinned { target, on: true });
    prune(&mut alice);
    assert_eq!(alice.texts(chat).len(), 5);
    assert_eq!(alice.store.pinned(chat).unwrap().len(), 1);
    assert!(alice.store.audit(chat).unwrap().is_whole());
    alice.write(chat, Body::Pinned { target, on: false });
    prune(&mut alice);
    assert_eq!(alice.texts(chat).len(), 4);
    assert!(alice.store.audit(chat).unwrap().is_whole());
}

pub(super) fn in_days(days: u64) -> Timestamp {
    Timestamp::from_millis(Timestamp::now().as_millis() + days * DAY)
}

pub(super) fn everything() -> Old {
    Old {
        limit: Limit::by_age(in_days(1)),
        up_to: Timestamp::default(),
    }
}

#[test]
fn a_clock_that_leaps_ahead_costs_nothing() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let (chat, _) = old_times(&mut alice, &bob);
    prune(&mut alice);
    assert_eq!(alice.texts(chat).len(), 4);
    let mut forgets = |days| {
        let pruned = alice.store.prune(in_days(days), 100).unwrap();
        pruned.count > 0
    };
    // Somebody sets it a year ahead, for a game. Later, they set it right again.
    assert!(!forgets(365));
    assert!(!forgets(366));
    assert!(!forgets(0));
    assert!(!forgets(500), "it has not been doubted for long");
    assert!(!forgets(1));
    // The computer was off for a year.
    assert!(!forgets(370));
    assert!(!forgets(371));
    assert!(forgets(372));
    assert!(!forgets(373), "nothing is left to forget");
}

#[test]
fn the_last_message_only_hides() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let (chat, ops) = old_times(&mut alice, &bob);
    alice.store.set_own_keep(chat, Some(Keep::Days(1))).unwrap();
    let pruned = alice.store.prune(in_days(3), 100).unwrap();
    assert_eq!(pruned.conversations, [chat]);
    assert_eq!(alice.texts(chat), [""; 0]);
    assert_eq!(
        alice.store.conversation(chat).unwrap().unwrap().preview,
        None
    );
    let chain = alice.chain(chat);
    assert_eq!((chain.length, chain.kept), (9, 1));
    // As soon as something follows, it is gone as well.
    bob.store.open_direct(alice.id()).unwrap();
    for op in &ops {
        bob.store.insert(op, None).unwrap();
    }
    alice.store.set_own_keep(chat, None).unwrap();
    bob.say(chat, "still there?");
    alice.pull(&bob, chat);
    assert_eq!(alice.texts(chat), ["still there?"]);
    assert_eq!(alice.chain(chat).kept, 1);
    assert!(alice.store.audit(chat).unwrap().is_whole());
}

#[test]
fn newcomers_learn_that_there_was_more() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = old_group(&mut alice, &[bob.id()]);
    bob.pull(&alice, chat);
    let mut writer = Writer::new(&bob, chat);
    for days in [500, 400, 300, 3] {
        let op = writer.write(days, posted(&format!("{days} days ago")));
        alice.store.insert(&op, None).unwrap();
    }
    prune(&mut alice);
    let peers = vec![carol.id()];
    alice.write(chat, Body::MembersAdded { peers });
    carol.pull(&alice, chat);
    assert_eq!(carol.texts(chat), ["300 days ago", "3 days ago"]);
    assert_eq!(carol.chain(chat).code, alice.chain(chat).code);
    assert!(carol.store.audit(chat).unwrap().is_whole());
    // Too old to ask anybody else for it.
    let hole = Stretch {
        author: bob.id(),
        first: 1,
        last: 2,
    };
    assert_eq!(carol.store.holes(chat).unwrap(), [hole]);
}

#[test]
fn whoever_still_has_it_fills_the_hole() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    for text in ["one", "two", "three", "four"] {
        alice.say(chat, text);
    }
    bob.pull(&alice, chat);
    let peers = vec![carol.id()];
    alice.write(chat, Body::MembersAdded { peers });
    alice.say(chat, "welcome");
    // Alice does not keep anything for long.
    let row = log::conversation_row(&alice.store.db, chat)
        .unwrap()
        .unwrap();
    // Several messages in the same millisecond reach a little into the next one.
    crate::keep::forget(&alice.store.db, row, everything(), 100).unwrap();
    assert_eq!(alice.texts(chat), [""; 0]);
    carol.pull(&alice, chat);
    let holes = carol.store.holes(chat).unwrap();
    assert_eq!(holes.len(), 1);
    assert_eq!((holes[0].first, holes[0].last), (2, 5));

    let pieces = bob.store.collect(chat, &holes, Access::Full, 100).unwrap();
    // In any order.
    let mut pieces: Vec<Piece> = pieces;
    pieces.swap(0, 2);
    let outcomes = carol.take(&pieces);
    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, Inserted::Applied(_)))
    );
    assert_eq!(carol.store.holes(chat).unwrap(), []);
    assert_eq!(
        carol.texts(chat),
        ["one", "two", "three", "four", "welcome"]
    );
    assert!(carol.store.audit(chat).unwrap().is_whole());
}

#[test]
fn nobody_can_claim_that_something_is_gone() {
    let (mut alice, mut bob, mallory) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), mallory.id()]);
    let hidden = alice.write(chat, posted("Mallory took the coffee"));
    let next = alice.write(chat, posted("Who took it?"));
    let hole = |last, id| Claim {
        stretch: Stretch {
            author: alice.id(),
            first: 1,
            last,
        },
        id,
        time: Timestamp::default(),
    };
    let first = alice.store.collect(
        chat,
        &[Stretch {
            author: alice.id(),
            first: 1,
            last: 1,
        }],
        Access::Full,
        9,
    );
    bob.take(&first.unwrap());
    // What follows names the one before, so the lie has to be about the right one.
    let odd = [handed(
        next.clone(),
        Some(hole(2, OpId::from_bytes([7; 16]))),
    )];
    assert_eq!(bob.store.insert_all(&odd).unwrap(), [Inserted::Gap]);
    let short = [handed(next.clone(), Some(hole(1, hidden.id())))];
    assert_eq!(bob.store.insert_all(&short).unwrap(), [Inserted::Gap]);
    let lie = [handed(next, Some(hole(2, hidden.id())))];
    assert!(matches!(
        bob.store.insert_all(&lie).unwrap()[..],
        [Inserted::Applied(_)]
    ));
    // Bob knows that something is missing, asks others, and believes the author.
    assert_eq!(bob.store.holes(chat).unwrap().len(), 1);
    assert!(matches!(
        bob.store.insert(&hidden, None).unwrap(),
        Inserted::Applied(_)
    ));
    assert_eq!(bob.texts(chat), alice.texts(chat));
    assert!(bob.store.audit(chat).unwrap().is_whole());
}

#[test]
fn clearing_takes_everything_off_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let identity = Identity::generate().unwrap();
    let mut store = Store::open(&path, identity.peer()).unwrap();
    let chat = store.open_direct(PeerId::from_bytes([5; 32])).unwrap();
    let words = "a long story about a cat that did not want to come home ".repeat(20);
    for number in 0..400 {
        let text = format!("{number} {words}");
        store.append(&identity, chat, posted(&text)).unwrap();
    }
    let usage = store.usage().unwrap();
    assert_eq!((usage[0].conversation, usage[0].messages), (chat, 400));
    assert!(usage[0].bytes > 400 * 1000);
    let before = store.size().unwrap();
    store.clear(chat).unwrap();
    let mut steps = 0;
    while store.shrink().unwrap() {
        steps += 1;
    }
    assert!(steps > 2, "{steps}");
    assert!(!store.shrink().unwrap(), "nothing is left to do");
    let after = store.size().unwrap();
    assert!(after * 4 < before, "{before} became {after}");
    drop(store);
    let file = std::fs::metadata(&path).unwrap().len();
    assert!(file * 4 < before, "the file has {file} bytes");
    // Not even remains of it can be found.
    let content = std::fs::read(&path).unwrap();
    let remains = b"200 a long story";
    assert!(!content.windows(remains.len()).any(|part| part == remains));
}
