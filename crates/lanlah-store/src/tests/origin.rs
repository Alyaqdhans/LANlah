//! Where messages come from, and what holds them in their place.

use super::*;

#[test]
fn a_message_says_where_it_comes_from() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    let first = alice.write(chat, posted("the first one"));
    bob.store.insert(&first, Some(alice.id())).unwrap();
    let second = bob.write(chat, posted("the second one"));
    // Carol only knows Bob at the moment.
    carol.pull(&bob, chat);
    let third = bob.write(chat, posted("the third one"));
    carol.store.insert(&third, Some(bob.id())).unwrap();
    alice.store.insert(&second, Some(carol.id())).unwrap();

    let own = bob.store.origin(second.id()).unwrap().unwrap();
    assert_eq!((own.author, own.seq, own.arrival), (bob.id(), 1, None));
    assert_eq!(
        (own.before, own.after),
        (2, 1),
        "the group itself counts as well"
    );
    assert!(own.is_genuine);
    assert_eq!(own.signature.is_some(), own.size.is_some());
    // It is the first one by Bob, who had seen the one by Alice.
    let [tie] = &own.names[..] else {
        panic!("{:?}", own.names);
    };
    let known = tie.known.as_ref().unwrap();
    assert_eq!(tie.id, first.id());
    assert_eq!((known.author, known.seq), (alice.id(), 2));
    assert_eq!(known.text.as_deref(), Some("the first one"));

    // Alice has it from Carol, who has not written it.
    let theirs = alice.store.origin(second.id()).unwrap().unwrap();
    let arrival = theirs.arrival.unwrap();
    assert_eq!(arrival.via, carol.id());
    assert!(arrival.time >= theirs.time);
    let timeline = alice.store.timeline(chat, None, 10).unwrap();
    let entry = timeline.iter().find(|entry| entry.id == second.id());
    let entry = entry.unwrap();
    assert_eq!((entry.seq, entry.arrival), (1, Some(arrival)));

    let last = carol.store.origin(third.id()).unwrap().unwrap();
    assert_eq!((last.seq, last.after), (2, 0));
    assert_eq!(last.names[0].id, second.id());
    assert_eq!(carol.store.origin(OpId::of(b"nothing")).unwrap(), None);
}

#[test]
fn nothing_can_be_checked_that_was_deleted() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let message = alice.say(chat, "a secret");
    alice.write(chat, Body::Deleted { target: message });
    alice.say(chat, "something else");
    bob.pull(&alice, chat);
    let origin = alice.store.origin(message).unwrap().unwrap();
    assert_eq!((origin.size, origin.signature), (None, None));
    assert!(!origin.is_genuine && origin.names.is_empty());
    assert_eq!((origin.seq, origin.after), (2, 2));
    // Nobody has handed it over to Bob.
    assert_eq!(bob.store.origin(message).unwrap(), None);
}

#[test]
fn older_databases_get_what_they_lack() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("history.db");
    let identity = Identity::generate().unwrap();
    let mut store = Store::open(&file, identity.peer()).unwrap();
    let (op, _) = store
        .create_group(&identity, "Old".into(), String::new(), Vec::new())
        .unwrap();
    drop(store);
    // That is what version 0.5.0 has written.
    let db = Connection::open(&file).unwrap();
    db.execute_batch(
        "ALTER TABLE op DROP COLUMN arrived; ALTER TABLE op DROP COLUMN via;
         ALTER TABLE content DROP COLUMN picked; ALTER TABLE content DROP COLUMN picked_size;
         ALTER TABLE content DROP COLUMN is_settled;
         INSERT INTO content VALUES (zeroblob(32), 0, 5, 1, 'a', NULL, 0, 0);",
    )
    .unwrap();
    drop(db);

    let store = Store::open(&file, identity.peer()).unwrap();
    let origin = store.origin(op.id()).unwrap().unwrap();
    assert_eq!((origin.arrival, origin.is_genuine), (None, true));
    let holdings = store.all_holdings().unwrap();
    assert_eq!((holdings.len(), &holdings[0].picked), (1, &None));
    // Its number stays, so that version 0.5.0 can still open it.
    let version = "user_version";
    let version: i64 = store
        .db
        .pragma_query_value(None, version, |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);
}
