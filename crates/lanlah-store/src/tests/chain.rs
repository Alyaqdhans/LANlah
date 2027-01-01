//! Nobody changes the past without being noticed.

use proptest::prelude::*;

use super::*;
use crate::keep::{Limit, Old};

/// An operation that its author has signed, but that LANlah would never write.
fn odd(
    person: &Person,
    chat: ConversationId,
    seq: u64,
    time: Timestamp,
    text: &str,
    links: Links,
) -> Op {
    let header = Header {
        conversation: chat,
        author: person.id(),
        seq,
        time,
    };
    Op::sign(header, posted(text), links, &person.identity).unwrap()
}

fn doubts(person: &Person, chat: ConversationId) -> Vec<(u64, Doubt)> {
    let flaws = person.chain(chat).flaws.into_iter();
    let mut doubts: Vec<_> = flaws.map(|flaw| (flaw.seq, flaw.doubt)).collect();
    doubts.sort_by_key(|(seq, _)| *seq);
    doubts
}

#[test]
fn everything_names_what_was_there_before() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let first = alice.write(chat, posted("one"));
    let second = alice.write(chat, posted("two"));
    assert_eq!(second.links().unwrap().previous, Some(first.id()));
    assert_eq!(second.links().unwrap().seen, []);

    bob.pull(&alice, chat);
    let answer = bob.write(chat, posted("three"));
    let links = Links {
        previous: None,
        seen: vec![second.id()],
    };
    assert_eq!(answer.links(), Some(&links));
    // What has been named once does not have to be named again.
    let more = bob.write(chat, posted("four"));
    assert_eq!(more.links().unwrap().seen, []);

    alice.pull(&bob, chat);
    let last = alice.write(chat, posted("five"));
    let links = Links {
        previous: Some(second.id()),
        seen: vec![more.id()],
    };
    assert_eq!(last.links(), Some(&links));

    assert_ne!(alice.chain(chat).code, bob.chain(chat).code);
    bob.pull(&alice, chat);
    let chain = bob.chain(chat);
    assert_eq!(chain, alice.chain(chat));
    assert_eq!((chain.length, chain.kept, chain.unlinked), (6, 6, 0));
    assert_eq!((chain.expected, chain.flaws.len()), (0, 0));
    let names: Vec<_> = chain.newest.iter().map(|knot| &knot.names[..]).collect();
    let expected: [&[usize]; 6] = [&[], &[0], &[1], &[2], &[3], &[2, 4]];
    assert_eq!(names, expected);
    assert_eq!(chain.newest[3].author, bob.id());
    let audit = bob.store.audit(chat).unwrap();
    assert!(audit.is_whole());
    assert_eq!((audit.checked, audit.gone), (6, 0));
}

#[test]
fn telling_people_different_things_is_noticed() {
    let (mut alice, mut bob, mut mallory) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), mallory.id()]);
    bob.pull(&alice, chat);
    mallory.pull(&alice, chat);
    let time = Timestamp::now();
    let for_alice = odd(&mallory, chat, 1, time, "yes", Links::default());
    let for_bob = odd(&mallory, chat, 1, time, "no", Links::default());
    let applied = |outcome| matches!(outcome, Inserted::Applied(_));
    assert!(applied(alice.store.insert(&for_alice, None).unwrap()));
    assert!(applied(bob.store.insert(&for_bob, None).unwrap()));

    // As soon as the two compare what they have, both know. Neither changes their mind.
    let theirs = bob.store.state(chat, Access::Full).unwrap();
    assert_eq!(alice.store.lacking(&theirs).unwrap(), []);
    assert_eq!(doubts(&alice, chat), [(1, Doubt::Split)]);
    assert_eq!(
        bob.store.insert(&for_alice, None).unwrap(),
        Inserted::Conflict
    );
    assert_eq!(doubts(&bob, chat), [(1, Doubt::Split)]);
    assert_eq!(bob.texts(chat), ["no"]);

    // What comes next only fits one of them. The other one still gets it.
    let links = Links {
        previous: Some(for_alice.id()),
        ..Links::default()
    };
    let next = odd(&mallory, chat, 2, time.after(time), "really", links);
    assert!(applied(alice.store.insert(&next, None).unwrap()));
    assert!(applied(bob.store.insert(&next, None).unwrap()));
    assert_eq!(doubts(&alice, chat), [(1, Doubt::Split)]);
    assert_eq!(doubts(&bob, chat), [(1, Doubt::Split), (2, Doubt::Split)]);
    assert!(alice.store.audit(chat).unwrap().is_whole());
    assert_eq!(bob.store.audit(chat).unwrap().broken, 1);
}

#[test]
fn nothing_can_be_slipped_into_the_past() {
    let (mut alice, mut mallory) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[mallory.id()]);
    let news = alice.write(chat, posted("we meet at eight"));
    mallory.pull(&alice, chat);
    // They have seen the message, and claim to have been faster.
    let links = Links {
        previous: None,
        seen: vec![news.id()],
    };
    let before = Timestamp::from_raw(news.header().time.as_raw() - 1000);
    let op = odd(&mallory, chat, 1, before, "I said that first", links);
    alice.store.insert(&op, None).unwrap();
    assert_eq!(doubts(&alice, chat), [(1, Doubt::Backdated)]);
    assert_eq!(alice.store.audit(chat).unwrap().broken, 1);
}

#[test]
fn it_is_known_what_has_not_arrived_yet() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let message = alice.write(chat, posted("hello"));
    bob.pull(&alice, chat);
    let answer = bob.write(chat, posted("hi"));
    carol.store.insert(&answer, None).unwrap();
    assert_eq!(carol.chain(chat).expected, 1);
    carol.store.insert(&message, None).unwrap();
    let chain = carol.chain(chat);
    assert_eq!((chain.expected, chain.flaws.len()), (0, 0));
    // Bob has named it already, so Carol only has to name Bob.
    let seen = carol.write(chat, posted("hey"));
    assert_eq!(seen.links().unwrap().seen, [answer.id()]);
}

#[test]
fn changes_to_the_database_are_found() {
    let mut alice = Person::new();
    let chat = alice.store.open_direct(Person::new().id()).unwrap();
    for number in 0..5 {
        alice.say(chat, &number.to_string());
    }
    assert!(alice.store.audit(chat).unwrap().is_whole());
    let run = |alice: &Person, sql: &str| alice.store.db.execute(sql, []).unwrap();
    run(&alice, "UPDATE op SET time = time + 1 WHERE seq = 2");
    let audit = alice.store.audit(chat).unwrap();
    assert_eq!((audit.forged, audit.missing, audit.broken), (1, 0, 0));
    run(&alice, "UPDATE op SET time = time - 1 WHERE seq = 2");
    run(&alice, "DELETE FROM op WHERE seq = 3");
    let audit = alice.store.audit(chat).unwrap();
    assert_eq!((audit.forged, audit.missing, audit.broken), (0, 1, 0));
}

#[test]
fn what_a_message_said_before_can_be_read() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let target = alice.say(chat, "at eight");
    for text in ["at nine", "at ten"] {
        let text = text.to_owned();
        alice.write(chat, Body::Edited { target, text });
    }
    bob.pull(&alice, chat);
    // Somebody else's attempt is none of its versions.
    let text = "never".to_owned();
    bob.write(chat, Body::Edited { target, text });
    let versions = bob.store.versions(target).unwrap();
    let texts: Vec<&str> = versions.iter().map(|version| &*version.text).collect();
    assert_eq!(texts, ["at eight", "at nine", "at ten"]);
    assert!(versions.is_sorted_by_key(|version| version.time));
}

#[test]
fn deleted_messages_are_really_gone() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let target = alice.say(chat, "my password is swordfish");
    let text = "it is still swordfish".to_owned();
    alice.write(chat, Body::Edited { target, text });
    bob.pull(&alice, chat);
    alice.write(chat, Body::Deleted { target });
    bob.pull(&alice, chat);
    for person in [&alice, &bob] {
        assert_eq!(person.texts(chat), ["<deleted>"]);
        assert_eq!(person.store.versions(target).unwrap(), []);
        assert_eq!(person.store.search("swordfish", None, 10).unwrap(), []);
        let sql = "SELECT COUNT(*) FROM op WHERE instr(tail, ?1) > 0";
        let db = &person.store.db;
        let count: i64 = db
            .query_row(sql, [&b"swordfish"[..]], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
        assert!(person.store.audit(chat).unwrap().is_whole());
    }
    // Whoever comes later hears that there was something, but not what.
    let mut carol = Person::new();
    let peers = vec![carol.id()];
    alice.write(chat, Body::MembersAdded { peers });
    carol.pull(&alice, chat);
    assert_eq!(carol.texts(chat), Vec::<String>::new());
    assert_eq!(carol.chain(chat).code, alice.chain(chat).code);
    assert!(carol.store.audit(chat).unwrap().is_whole());
}

#[test]
fn the_newest_message_goes_as_soon_as_another_one_proves_it() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    bob.pull(&alice, chat);
    let target = bob.say(chat, "swordfish");
    alice.pull(&bob, chat);
    alice.write(chat, Body::Deleted { target });
    assert_eq!(alice.texts(chat), ["<deleted>"]);
    let content = |person: &Person| -> i64 {
        let sql = "SELECT LENGTH(tail) FROM op WHERE id = ?1";
        let db = &person.store.db;
        db.query_row(sql, [target.as_bytes()], |row| row.get(0))
            .unwrap()
    };
    // Nothing else says yet how much Bob has written.
    assert!(content(&alice) > 0);
    bob.pull(&alice, chat);
    bob.say(chat, "fine");
    alice.pull(&bob, chat);
    assert_eq!((content(&alice), content(&bob)), (0, 0));
}

/// How many operations on the disk of somebody still have that word in them.
pub(super) fn traces(person: &Person, word: &str) -> i64 {
    let sql = "SELECT COUNT(*) FROM op WHERE instr(tail, ?1) > 0";
    let db = &person.store.db;
    db.query_row(sql, [word.as_bytes()], |row| row.get(0))
        .unwrap()
}

/// A group in which Bob has written something, and Alice has deleted it while he was still
/// changing it. Carol has not heard of any of that.
pub(super) fn deleted_too_early() -> ([Person; 3], ConversationId) {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let target = bob.say(chat, "my password is swordfish");
    alice.pull(&bob, chat);
    alice.write(chat, Body::Deleted { target });
    let text = "forget what I said about swordfish".to_owned();
    bob.write(chat, Body::Edited { target, text });
    alice.pull(&bob, chat);
    ([alice, bob, carol], chat)
}

#[test]
fn nothing_is_left_of_a_deleted_message_that_never_arrived() {
    let ([mut alice, mut bob, mut carol], chat) = deleted_too_early();
    // Nothing else proves yet how much Bob has written.
    carol.pull(&alice, chat);
    assert_eq!(
        (traces(&alice, "swordfish"), traces(&carol, "swordfish")),
        (1, 1)
    );
    bob.pull(&alice, chat);
    bob.say(chat, "fine");
    alice.pull(&bob, chat);
    carol.pull(&alice, chat);
    for person in [&alice, &bob, &carol] {
        assert_eq!(traces(person, "swordfish"), 0);
        assert_eq!(person.chain(chat).kept, 3);
        assert!(person.store.audit(chat).unwrap().is_whole());
    }
}

#[test]
fn it_does_not_matter_when_somebody_hears_of_the_deletion() {
    let ([alice, mut bob, mut carol], chat) = deleted_too_early();
    let theirs = alice.store.state(chat, Access::Full).unwrap();
    let mut lacking = carol.store.lacking(&theirs).unwrap();
    lacking.retain(|stretch| stretch.author == bob.id());
    let pieces = alice.store.collect(chat, &lacking, Access::Full, 100);
    carol.take(&pieces.unwrap());
    // Bob does not know it yet either.
    bob.say(chat, "is anybody there?");
    carol.pull(&bob, chat);
    assert_eq!(traces(&carol, "swordfish"), 1);
    carol.pull(&alice, chat);
    assert_eq!(traces(&carol, "swordfish"), 0);
    // The message itself may still come from somebody who has not heard of it.
    let holes = carol.store.holes(chat).unwrap();
    let pieces = bob.store.collect(chat, &holes, Access::Full, 100);
    assert_eq!(carol.take(&pieces.unwrap()).len(), 1);
    assert_eq!(traces(&carol, "swordfish"), 0);
    assert_eq!(carol.texts(chat), ["<deleted>", "is anybody there?"]);
    assert_eq!(carol.chain(chat).kept, 3);
}

#[test]
fn what_fills_a_hole_may_have_been_deleted() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let mut dana = Person::new();
    let chat = group(&mut alice, &[bob.id(), carol.id(), dana.id()]);
    bob.pull(&alice, chat);
    let target = bob.say(chat, "my password is swordfish");
    let text = "forget what I said about swordfish".to_owned();
    bob.write(chat, Body::Edited { target, text });
    bob.say(chat, "fine");
    for person in [&mut alice, &mut carol] {
        person.pull(&bob, chat);
    }
    alice.write(chat, Body::Deleted { target });
    dana.pull(&alice, chat);
    let holes = dana.store.holes(chat).unwrap();
    // Carol was away and still has everything.
    let pieces = carol.store.collect(chat, &holes, Access::Full, 100);
    assert_eq!(dana.take(&pieces.unwrap()).len(), 2);
    assert_eq!(dana.texts(chat), ["<deleted>", "fine"]);
    assert_eq!(traces(&dana, "swordfish"), 0);
    assert_eq!(dana.chain(chat).kept, alice.chain(chat).kept);
}

#[test]
fn whoever_was_removed_is_not_heard_no_matter_what_arrives_first() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let removal = alice.write(chat, Body::MemberRemoved { peer: bob.id() });
    std::thread::sleep(Duration::from_millis(2));
    let late = bob.write(chat, posted("I am still here"));
    carol.store.insert(&late, None).unwrap();
    assert_eq!(carol.texts(chat), ["I am still here"]);
    carol.store.insert(&removal, None).unwrap();
    alice.store.insert(&late, None).unwrap();
    assert_eq!(carol.texts(chat), [""; 0]);
    assert_eq!(alice.texts(chat), [""; 0]);
    // Back again, and so is what they said.
    let peers = vec![bob.id()];
    alice.write(chat, Body::MembersAdded { peers });
    carol.pull(&alice, chat);
    assert_eq!(carol.texts(chat), ["I am still here"]);
    assert_eq!(alice.texts(chat), carol.texts(chat));
}

/// Something that somebody does.
#[derive(Debug, Clone)]
enum Deed {
    Say(usize),
    /// Changes one of their own messages.
    Edit(usize, usize),
    /// Changes any message, which only its author may do. LANlah would never write that.
    Meddle(usize, usize),
    Delete(usize, usize),
    React(usize, usize, bool),
    Pin(usize, usize, bool),
    Rename(usize),
    Propose(usize, u32),
    Vote(usize, usize, bool),
    /// Fetches from somebody else.
    Pull(usize, usize),
    /// The same for what a third person did not have any more.
    Fill(usize, usize),
    /// Forgets everything that is older than the last few messages.
    Forget(usize, usize),
}

fn deeds(has_meddlers: bool) -> impl Strategy<Value = Vec<Deed>> {
    let who = || 0..4_usize;
    let what = || 0..12_usize;
    let deed = prop_oneof![
        5 => who().prop_map(Deed::Say),
        1 => (who(), what()).prop_map(|(a, b)| Deed::Edit(a, b)),
        1 => (who(), what()).prop_map(move |(a, b)| {
            if has_meddlers { Deed::Meddle(a, b) } else { Deed::Edit(a, b) }
        }),
        1 => (who(), what()).prop_map(|(a, b)| Deed::Delete(a, b)),
        1 => (who(), what(), any::<bool>()).prop_map(|(a, b, on)| Deed::React(a, b, on)),
        1 => (who(), what(), any::<bool>()).prop_map(|(a, b, on)| Deed::Pin(a, b, on)),
        1 => who().prop_map(Deed::Rename),
        1 => (who(), 1..99_u32).prop_map(|(a, days)| Deed::Propose(a, days)),
        2 => (who(), what(), any::<bool>()).prop_map(|(a, b, on)| Deed::Vote(a, b, on)),
        6 => (who(), who()).prop_map(|(a, b)| Deed::Pull(a, b)),
        1 => (who(), who()).prop_map(|(a, b)| Deed::Fill(a, b)),
        1 => (who(), what()).prop_map(|(a, b)| Deed::Forget(a, b)),
    ];
    prop::collection::vec(deed, 0..60)
}

/// Fetches what `to` lacks from somebody else.
fn sync(people: &mut [Person], chat: ConversationId, to: usize, from: usize) {
    // Nobody has to fetch anything from themselves.
    if let Ok([to, from]) = people.get_disjoint_mut([to, from]) {
        to.pull(from, chat);
    }
}

/// Fetches what a third person did not have any more.
fn fill(people: &mut [Person], chat: ConversationId, to: usize, from: usize) {
    let holes = people[to].store.holes(chat).unwrap();
    let pieces = people[from].store.collect(chat, &holes, Access::Full, 100);
    people[to].take(&pieces.unwrap());
}

/// Lets somebody forget everything but the last few entries.
fn forget(person: &Person, chat: ConversationId, count: usize) {
    let store = &person.store;
    let entries = store.timeline(chat, None, count + 1).unwrap();
    let row = log::conversation_row(&store.db, chat).unwrap().unwrap();
    let time = entries
        .first()
        .map_or(Timestamp::default(), |entry| entry.place);
    let old = Old {
        limit: Limit::by_age(time),
        up_to: Timestamp::default(),
    };
    crate::keep::forget(&store.db, row, old, 1000).unwrap();
}

/// What somebody writes for a deed, if there is anything to do it with. `number` makes it
/// different from all others.
fn body(person: &Person, chat: ConversationId, deed: &Deed, number: usize) -> Option<Body> {
    let entries = || person.store.timeline(chat, None, 12).unwrap().into_iter();
    let messages = || {
        entries()
            .filter(|entry| matches!(entry.content, Content::Message { .. } | Content::Deleted))
    };
    let message = |which: usize| messages().map(|entry| entry.id).nth(which);
    let own = |which: usize| {
        let mut own = messages().filter(|entry| entry.author == person.id());
        own.nth(which % 3).map(|entry| entry.id)
    };
    let text = format!("changed {number}");
    Some(match deed {
        Deed::Say(_) => posted(&format!("number {number}")),
        Deed::Edit(_, which) => {
            let target = own(*which)?;
            Body::Edited { target, text }
        }
        Deed::Meddle(_, which) => {
            let target = message(*which)?;
            Body::Edited { target, text }
        }
        Deed::Delete(_, which) => {
            let target = message(*which)?;
            Body::Deleted { target }
        }
        Deed::React(_, which, on) => Body::Reacted {
            target: message(*which)?,
            emoji: "👍".to_owned(),
            on: *on,
        },
        Deed::Pin(_, which, on) => {
            let target = message(*which)?;
            Body::Pinned { target, on: *on }
        }
        Deed::Rename(_) => Body::GroupChanged {
            name: Some(format!("name {number}")),
            emblem: None,
        },
        Deed::Propose(_, days) => {
            let rule = lanlah_wire::op::Rule::Keep(Some(*days));
            Body::Proposed { rule }
        }
        Deed::Vote(_, which, agrees) => {
            let all = person.store.proposals(chat).unwrap();
            let target = all.get(*which % all.len().max(1))?.id;
            let agrees = *agrees;
            Body::Voted { target, agrees }
        }
        Deed::Pull(..) | Deed::Fill(..) | Deed::Forget(..) => return None,
    })
}

/// Lets four people do things. Returns them, and the group.
fn live(deeds: &[Deed], may_forget: bool) -> (Vec<Person>, ConversationId) {
    let mut people: Vec<Person> = (0..4).map(|_| Person::new()).collect();
    let members: Vec<PeerId> = people.iter().map(Person::id).collect();
    let chat = group(&mut people[0], &members[1..]);
    for person in 1..4 {
        sync(&mut people, chat, person, 0);
    }
    for (number, deed) in deeds.iter().enumerate() {
        match deed {
            Deed::Pull(to, from) => sync(&mut people, chat, *to, *from),
            Deed::Fill(to, from) => fill(&mut people, chat, *to, *from),
            Deed::Forget(who, count) if may_forget => forget(&people[*who], chat, *count),
            Deed::Forget(..) => {}
            Deed::Say(who)
            | Deed::Edit(who, _)
            | Deed::Meddle(who, _)
            | Deed::Delete(who, _)
            | Deed::React(who, ..)
            | Deed::Pin(who, ..)
            | Deed::Rename(who)
            | Deed::Propose(who, _)
            | Deed::Vote(who, ..) => {
                if let Some(body) = body(&people[*who], chat, deed, number) {
                    people[*who].pretend(chat, body);
                }
            }
        }
    }
    // In the end, everybody meets everybody, and has something to say about it.
    for is_over in [false, true] {
        for to in 0..4 {
            for from in 0..4 {
                sync(&mut people, chat, to, from);
                fill(&mut people, chat, to, from);
            }
        }
        for person in people.iter_mut().filter(|_| !is_over) {
            person.say(chat, "goodbye");
        }
    }
    (people, chat)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    #[test]
    fn everybody_ends_up_with_the_same(deeds in deeds(false)) {
        let (people, chat) = live(&deeds, false);
        let [first, others @ ..] = people.as_slice() else { unreachable!() };
        // Whoever was not there does not have to know that something was deleted.
        let timeline = |person: &Person| -> Vec<Entry> {
            let all = person.store.timeline(chat, None, 1000).unwrap().into_iter();
            all.filter(|entry| entry.content != Content::Deleted).collect()
        };
        let conversation = |person: &Person| person.store.conversation(chat).unwrap().unwrap();
        let chain = |person: &Person| Chain { newest: Vec::new(), ..person.chain(chat) };
        for other in others {
            prop_assert_eq!(timeline(other), timeline(first));
            prop_assert_eq!(other.store.pinned(chat).unwrap(), first.store.pinned(chat).unwrap());
            prop_assert_eq!(chain(other), chain(first));
            prop_assert_eq!(other.store.rules(chat).unwrap(), first.store.rules(chat).unwrap());
            prop_assert_eq!(conversation(other).kind, conversation(first).kind);
        }
        let chain = chain(first);
        prop_assert_eq!((chain.expected, chain.flaws.len(), chain.unlinked), (0, 0, 0));
        prop_assert!(first.store.audit(chat).unwrap().is_whole());
    }

    #[test]
    fn nothing_is_left_of_what_was_deleted(deeds in deeds(true)) {
        let (people, chat) = live(&deeds, false);
        let mut deleted: Vec<([u8; 16], [u8; 32])> = Vec::new();
        for person in &people {
            let sql = "SELECT op.id, peer.id FROM op JOIN state ON message = op.n
                JOIN peer ON peer.n = author WHERE deleted = 1 AND kind = 1";
            let mut found = person.store.db.prepare(sql).unwrap();
            let found = found.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
            deleted.extend(found.unwrap().map(Result::unwrap));
        }
        for person in &people {
            let count = |sql: &str, params: &[&[u8]]| -> i64 {
                let params = rusqlite::params_from_iter(params);
                person.store.db.query_row(sql, params, |row| row.get(0)).unwrap()
            };
            for (id, author) in &deleted {
                let sql = "SELECT COUNT(*) FROM op JOIN peer ON peer.n = author
                    WHERE (op.id = ?1 OR target = ?1 AND kind = -4) AND peer.id = ?2
                        AND tail <> x''";
                prop_assert_eq!(count(sql, &[&id[..], &author[..]]), 0);
            }
            // They are not only gone, but it is known how many are.
            let kept = count("SELECT COUNT(*) FROM op WHERE signature <> x''", &[]);
            prop_assert_eq!(person.chain(chat).kept as i64, kept);
        }
    }

    #[test]
    fn forgetting_breaks_nothing(deeds in deeds(true)) {
        let (people, chat) = live(&deeds, true);
        let code = people[0].chain(chat).code;
        for person in &people {
            let chain = person.chain(chat);
            prop_assert_eq!(chain.code, code);
            prop_assert_eq!(chain.flaws, []);
            let audit = person.store.audit(chat).unwrap();
            prop_assert!(audit.is_whole(), "{:?}", audit);
            prop_assert_eq!(audit.checked + audit.gone, chain.length);
        }
    }
}
