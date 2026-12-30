//! Versions before 0.4.0, and what they have left behind.

use super::chain::{deleted_too_early, traces};
use super::keep::everything;
use super::*;

/// What versions before 0.4.0 have written.
fn sign_like_before(person: &Person, chat: ConversationId, seq: u64, time: u64, body: &Body) -> Op {
    let header = Header {
        conversation: chat,
        author: person.id(),
        seq,
        time: Timestamp::from_millis(time),
    };
    let encoded = postcard::to_stdvec(&(header, body)).unwrap();
    let signature = person.identity.sign(&encoded);
    let signed = postcard::to_stdvec(&(encoded, signature)).unwrap();
    let signed: SignedOp = postcard::from_bytes(&signed).unwrap();
    signed.verify().unwrap()
}

#[test]
fn older_versions_take_part() {
    let (mut alice, mut bob, carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    let now = Timestamp::now().as_millis();
    let first = sign_like_before(&carol, chat, 1, now + 1, &posted("I never update"));
    let second = sign_like_before(&carol, chat, 2, now + 2, &posted("Never!"));
    alice.store.insert(&first, None).unwrap();
    alice.store.insert(&second, None).unwrap();
    let answer = alice.write(chat, posted("We know"));
    assert_eq!(answer.links().unwrap().seen, [second.id()]);

    // They compare numbers and get what they lack.
    let theirs = bob.store.holdings(chat).unwrap();
    let missing = alice.store.missing(&theirs, 100).unwrap();
    assert_eq!(missing.len(), 4);
    for (_, signed) in missing {
        let op = signed.verify().unwrap();
        assert!(matches!(
            bob.store.insert(&op, None).unwrap(),
            Inserted::Applied(_)
        ));
    }
    assert_eq!(bob.texts(chat), ["I never update", "Never!", "We know"]);
    let chain = bob.chain(chat);
    assert_eq!((chain.length, chain.unlinked, chain.flaws.len()), (4, 2, 0));
    assert!(bob.store.audit(chat).unwrap().is_whole());

    // Whatever comes after something that is gone would not help them.
    let row = log::conversation_row(&alice.store.db, chat)
        .unwrap()
        .unwrap();
    alice.say(chat, "one more");
    crate::keep::forget(&alice.store.db, row, everything(), 100).unwrap();
    let nothing = Holdings {
        conversation: chat,
        heads: Vec::new(),
    };
    let missing = alice.store.missing(&nothing, 100).unwrap();
    let authors: Vec<_> = missing
        .iter()
        .map(|(header, _)| (header.author, header.seq))
        .collect();
    assert_eq!(authors, [(alice.id(), 1)]);
}

#[test]
fn what_older_versions_have_left_of_a_deleted_message_goes() {
    let ([mut alice, mut bob, mut carol], chat) = deleted_too_early();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("history.db");
    carol.store = Store::open(&file, carol.id()).unwrap();
    carol.pull(&alice, chat);
    let sql = "SELECT n, tail, signature FROM op WHERE instr(tail, 'swordfish') > 0";
    let (row, tail, signature): (i64, Vec<u8>, Vec<u8>) = carol
        .store
        .db
        .query_row(sql, [], |row| row.try_into())
        .unwrap();
    bob.say(chat, "fine");
    alice.pull(&bob, chat);
    carol.pull(&alice, chat);
    assert_eq!(traces(&carol, "swordfish"), 0);

    // Before version 0.7.0, it would still be there.
    let db = &carol.store.db;
    let sql = "UPDATE op SET tail = ?2, signature = ?3 WHERE n = ?1";
    db.execute(sql, params![row, tail, signature]).unwrap();
    db.execute_batch(
        "DELETE FROM state; ALTER TABLE content DROP COLUMN picked;
         ALTER TABLE content DROP COLUMN picked_size; ALTER TABLE content DROP COLUMN is_settled;",
    )
    .unwrap();
    assert_eq!(traces(&carol, "swordfish"), 1);
    carol.store = Store::in_memory(carol.id()).unwrap();
    carol.store = Store::open(&file, carol.id()).unwrap();
    assert_eq!(traces(&carol, "swordfish"), 0);
    assert_eq!(carol.texts(chat), ["fine"]);
    assert_eq!(carol.chain(chat).kept, alice.chain(chat).kept);
    assert!(carol.store.audit(chat).unwrap().is_whole());
}

#[test]
fn the_history_of_older_versions_is_taken_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let (alice, bob) = (Person::new(), Person::new());
    let direct = ConversationId::direct(alice.id(), bob.id());
    let nonce = [9; 16];
    let chat = ConversationId::group(bob.id(), &nonce);
    let quiet = ConversationId::direct(alice.id(), PeerId::from_bytes([8; 32]));
    let created = Body::GroupCreated {
        nonce,
        name: "Friends".into(),
        emblem: "🎮".into(),
        members: vec![alice.id()],
    };
    let first = sign_like_before(&bob, chat, 2, 20, &posted("السلام عليكم"));
    let ops = [
        sign_like_before(&bob, chat, 1, 10, &created),
        first.clone(),
        sign_like_before(
            &alice,
            chat,
            1,
            30,
            &Body::Reacted {
                target: first.id(),
                emoji: "👋".into(),
                on: true,
            },
        ),
        sign_like_before(&bob, direct, 1, 40, &posted("just us")),
        sign_like_before(&bob, direct, 2, 50, &posted("two")),
    ];
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("schema1.sql")).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        for op in &ops {
            let header = op.header();
            db.execute(
                "INSERT INTO op (id, conversation, author, seq, time, target, signed)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
                params![
                    op.id().as_bytes(),
                    header.conversation.as_bytes(),
                    header.author.as_bytes(),
                    header.seq as i64,
                    header.time.as_raw() as i64,
                    postcard::to_stdvec(op.signed()).unwrap()
                ],
            )
            .unwrap();
        }
        let read = Timestamp::from_millis(40).as_raw() as i64;
        for (id, peer, read_up_to, muted) in [
            (chat, None, 0, true),
            (direct, Some(bob.id()), read, false),
            (quiet, Some(PeerId::from_bytes([8; 32])), 0, false),
        ] {
            db.execute(
                "INSERT INTO conversation (id, peer, read_up_to, muted) VALUES (?1, ?2, ?3, ?4)",
                params![
                    id.as_bytes(),
                    peer.map(|peer| *peer.as_bytes()),
                    read_up_to,
                    muted
                ],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO peer (id, profile, last_seen) VALUES (?1, ?2, 5)",
            params![
                bob.id().as_bytes(),
                r#"{"name":"Bob","about":"","avatar":null}"#
            ],
        )
        .unwrap();
    }

    let mut alice = Person {
        store: Store::open(&path, alice.id()).unwrap(),
        identity: alice.identity,
    };
    assert_eq!(alice.texts(chat), ["السلام عليكم"]);
    assert_eq!(alice.texts(direct), ["just us", "two"]);
    let entry = alice.store.entry(first.id()).unwrap().unwrap();
    assert_eq!(entry.reactions[0].peers, [alice.id()]);
    assert_eq!(alice.store.search("سلام", None, 5).unwrap().len(), 1);
    let view = |id| alice.store.conversation(id).unwrap().unwrap();
    assert_eq!(view(chat).interest, Interest::Nothing);
    assert!(view(chat).joined);
    assert_eq!((view(direct).unread, view(chat).unread), (1, 1));
    assert_eq!(alice.store.conversations().unwrap().len(), 3);
    let known = alice.store.peers().unwrap();
    assert_eq!((known.len(), &*known[0].profile.name), (1, "Bob"));
    assert_eq!(alice.chain(chat).unlinked, 3);
    // The first new message ties itself to what was there before.
    let next = alice.write(direct, posted("new"));
    assert_eq!(next.links().unwrap().seen, [ops[4].id()]);
    assert!(alice.store.audit(direct).unwrap().is_whole());

    drop(alice);
    let again = Store::open(&path, bob.id()).unwrap();
    assert_eq!(again.timeline(direct, None, 9).unwrap().len(), 3);
}

#[test]
fn a_conversation_with_oneself_goes_away_unless_something_is_written_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("history.db");
    let me = Identity::generate().unwrap();
    let (own, friend) = (me.peer(), Identity::generate().unwrap().peer());
    let count = |store: &Store| store.conversations().unwrap().len();

    let mut store = Store::open(&path, own).unwrap();
    let monologue = store.open_direct(own).unwrap();
    let chat = store.open_direct(friend).unwrap();
    for (chat, seconds) in [(monologue, None), (monologue, Some(41)), (chat, None)] {
        store.append(&me, chat, Body::Called { seconds }).unwrap();
    }
    assert_eq!(count(&store), 2);
    drop(store);
    let mut store = Store::open(&path, own).unwrap();
    let left = store.conversations().unwrap();
    assert_eq!(left.iter().map(|one| one.id).collect::<Vec<_>>(), [chat]);

    // Nobody loses a note.
    store.open_direct(own).unwrap();
    store.append(&me, monologue, posted("buy milk")).unwrap();
    drop(store);
    assert_eq!(count(&Store::open(&path, own).unwrap()), 2);
}
