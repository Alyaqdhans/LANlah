//! Files belong to messages, and what is here of them to this computer.

use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::BlobHash;
use lanlah_wire::op::{Attachment, Media, Playbill, Rule};

use super::*;

fn file(name: &str) -> Attachment {
    Attachment {
        hash: BlobHash::of(name.as_bytes()),
        name: name.to_owned(),
        size: 1000,
        media: Media::File,
        is_once: false,
        film: None,
    }
}

fn with_files(text: &str, attachments: Vec<Attachment>) -> Body {
    Body::Posted(Message {
        text: text.to_owned(),
        attachments,
        ..Message::default()
    })
}

fn kept(hash: BlobHash, used: u64) -> Holding {
    Holding {
        hash,
        is_folder: false,
        size: 1000,
        place: Whereabouts::Kept,
        path: "files/a".to_owned(),
        bookmark: None,
        picked: None,
        is_paused: false,
        used: Timestamp::from_millis(used),
    }
}

impl Person {
    /// What has to go if there is only room for so many bytes. Groups have enough of it unless
    /// they have agreed on something else.
    fn excess(&self, most: u64) -> Vec<BlobHash> {
        let excess = self.store.excess(most, u64::MAX).unwrap().into_iter();
        excess.map(|holding| holding.hash).collect()
    }
}

#[test]
fn a_file_stays_as_long_as_a_message_needs_it() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let (map, rules) = (file("map.png"), file("rules.txt"));
    let first = alice.write(chat, with_files("here", vec![map.clone(), rules.clone()]));
    let again = alice.write(chat, with_files("", vec![rules.clone()]));
    bob.pull(&alice, chat);

    let of = |op: &Op, position| AttachmentId {
        message: op.id(),
        position,
    };
    let found = bob.store.attached(of(&first, 1)).unwrap().unwrap();
    assert_eq!((found.author, found.conversation), (alice.id(), chat));
    assert_eq!(found.file, rules);
    assert_eq!(bob.store.attached(of(&first, 2)).unwrap(), None);
    // It was sent twice, but it is there once.
    let both = [of(&again, 0), of(&first, 1)];
    assert_eq!(bob.store.attachments_of(rules.hash).unwrap(), both);

    for (hash, used) in [(rules.hash, 20), (map.hash, 10)] {
        bob.store.hold(&kept(hash, used)).unwrap();
    }
    // There is only room for one of them, or not even for that.
    assert_eq!(bob.excess(2000), []);
    assert_eq!(bob.excess(1000), [map.hash]);
    bob.store
        .mark_used(map.hash, Timestamp::from_millis(30))
        .unwrap();
    assert_eq!(bob.excess(1999), [rules.hash]);
    assert_eq!(bob.excess(0), [rules.hash, map.hash]);

    // Whatever has made room is remembered until it is here again.
    bob.store.release(map.hash).unwrap();
    bob.store.note_dropped(map.hash).unwrap();
    bob.store.forget_dropped().unwrap();
    assert!(bob.store.was_dropped(map.hash).unwrap());
    assert!(!bob.store.was_dropped(rules.hash).unwrap());
    bob.store.hold(&kept(map.hash, 30)).unwrap();
    assert!(!bob.store.was_dropped(map.hash).unwrap());

    // Both messages say what came with them.
    let preview = bob.store.conversation(chat).unwrap().unwrap().preview;
    assert_eq!(preview.unwrap().files, ["rules.txt"]);
    let answer = Message {
        text: "thanks".to_owned(),
        reply_to: Some(first.id()),
        ..Message::default()
    };
    let answer = bob.write(chat, Body::Posted(answer));
    let entry = bob.store.entry(answer.id()).unwrap().unwrap();
    let Content::Message { reply, .. } = entry.content else {
        panic!("it is a message");
    };
    let original = reply.unwrap().original.unwrap();
    assert_eq!(original.files, ["map.png", "rules.txt"]);
    assert_eq!(bob.store.usage_of(chat).unwrap().unwrap().files, 2000);
    alice.pull(&bob, chat);

    let delete = |target| Body::Deleted { target };
    alice.write(chat, delete(first.id()));
    bob.pull(&alice, chat);
    let orphans = bob.store.orphans().unwrap();
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].hash, map.hash);
    assert_eq!(bob.store.attached(of(&first, 0)).unwrap(), None);
    // Without a message, nobody asks about it.
    bob.store.note_dropped(map.hash).unwrap();
    bob.store.forget_dropped().unwrap();
    assert!(!bob.store.was_dropped(map.hash).unwrap());
    alice.write(chat, delete(again.id()));
    bob.pull(&alice, chat);
    assert_eq!(bob.store.orphans().unwrap().len(), 2);
    bob.store.release(rules.hash).unwrap();
    assert_eq!(bob.store.holding(rules.hash).unwrap(), None);
    // A file can be found by its name, but not after that.
    assert_eq!(bob.store.search("rules", None, 10).unwrap(), []);
}

#[test]
fn receiving_goes_on_where_it_stopped() {
    let mut alice = Person::new();
    let hash = BlobHash::of(b"game");
    let mut holding = Holding {
        bookmark: Some(vec![1, 2, 3]),
        place: Whereabouts::Saved,
        size: 45 << 30,
        ..kept(hash, 5)
    };
    alice.store.hold(&holding).unwrap();
    assert_eq!(alice.store.unfinished().unwrap(), [holding.clone()]);
    let saved = |alice: &Person| alice.store.size_of(Whereabouts::Saved).unwrap();
    assert_eq!(saved(&alice), 45 << 30);
    // It is only looked for where somebody has sent it, and as long as the user wants that.
    let bob = Person::new();
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let sought = |alice: &Person| alice.store.sought(None, 9).unwrap();
    assert_eq!(sought(&alice), []);
    let game = Attachment {
        hash,
        ..file("game")
    };
    let first = alice.write(chat, with_files("", vec![file("a"), game.clone()]));
    let second = alice.write(chat, with_files("", vec![game]));
    let found: Vec<_> = sought(&alice).iter().map(|found| found.of).collect();
    let of = |op: &Op, position| AttachmentId {
        message: op.id(),
        position,
    };
    assert_eq!(found, [of(&second, 0), of(&first, 1)]);
    assert_eq!(alice.store.sought(Some(hash), 1).unwrap().len(), 1);
    assert_eq!(alice.store.sought(Some(BlobHash::of(b"a")), 1).unwrap(), []);
    holding.is_paused = true;
    alice.store.hold(&holding).unwrap();
    assert_eq!(sought(&alice), []);
    holding.is_paused = false;
    holding.bookmark = None;
    alice.store.hold(&holding).unwrap();
    assert_eq!(alice.store.unfinished().unwrap(), []);
    assert_eq!(alice.store.holding(hash).unwrap(), Some(holding));
    // What the user wanted to have does not go away by itself.
    assert_eq!(alice.excess(0), []);
}

#[test]
fn a_part_of_a_folder_can_be_enough() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let game = file("game");
    alice.write(chat, with_files("", vec![game.clone()]));
    let mut holding = Holding {
        is_folder: true,
        size: 3 << 30,
        bookmark: Some(vec![1]),
        picked: Some(Picked {
            files: vec![7, 8],
            size: 5000,
            is_here: false,
        }),
        ..kept(game.hash, 5)
    };
    alice.store.hold(&holding).unwrap();
    assert_eq!(
        alice.store.holding(game.hash).unwrap().as_ref(),
        Some(&holding)
    );
    assert!(!holding.is_settled());
    assert_eq!(alice.store.sought(None, 9).unwrap().len(), 1);
    let files = |alice: &Person| alice.store.usage_of(chat).unwrap().unwrap().files;
    assert_eq!(files(&alice), 0);

    // Once that is here, nobody looks for the rest, and only that takes room.
    holding.picked.as_mut().unwrap().is_here = true;
    alice.store.hold(&holding).unwrap();
    let found = alice.store.holding(game.hash).unwrap().unwrap();
    assert!(found.is_settled() && !found.is_complete());
    assert_eq!(alice.store.sought(None, 9).unwrap(), []);
    assert_eq!(alice.store.unfinished().unwrap(), []);
    assert_eq!(alice.store.size_of(Whereabouts::Kept).unwrap(), 5000);
    assert_eq!(files(&alice), 5000);
    assert_eq!(alice.excess(5000), []);
    assert_eq!(alice.excess(4999), [game.hash]);
}

#[test]
fn every_group_has_as_much_room_as_it_has_agreed_on() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let mut count = 0;
    let mut send = |person: &mut Person, chat| {
        count += 1;
        let file = file(&count.to_string());
        let hash = file.hash;
        let size = 1 << 20;
        let holding = Holding {
            size,
            ..kept(hash, count)
        };
        person.store.hold(&holding).unwrap();
        let op = person.write(chat, with_files("", vec![file]));
        (op.id(), hash)
    };
    // Whoever is alone decides alone.
    let small = group(&mut alice, &[]);
    alice.write(
        small,
        Body::Proposed {
            rule: Rule::Room(2),
        },
    );
    let large = group(&mut alice, &[bob.id()]);
    let direct = alice.store.open_direct(bob.id()).unwrap();
    let mut fill = |chat| [(); 3].map(|()| send(&mut alice, chat));
    let (first, second) = (fill(small), fill(large));
    fill(direct);
    let mib = |count: u64| count << 20;
    assert_eq!(alice.excess(mib(9)), [first[0].1]);
    // The usual limit of groups does not count for private conversations.
    let over = alice.store.excess(mib(9), mib(1)).unwrap();
    let over: Vec<_> = over.iter().map(|holding| holding.hash).collect();
    assert_eq!(over, [first[0].1, second[0].1, second[1].1]);
    // The own limit counts for everything.
    let oldest = [first, second].concat().into_iter().take(5);
    let oldest: Vec<_> = oldest.map(|(_, hash)| hash).collect();
    assert_eq!(alice.excess(mib(4)), oldest);

    // What is pinned stays.
    let target = first[0].0;
    alice.write(small, Body::Pinned { target, on: true });
    assert_eq!(alice.excess(mib(9)), [first[1].1]);
    // One group with room for it is enough.
    let again = Attachment {
        hash: first[1].1,
        ..file("again")
    };
    alice.write(large, with_files("", vec![again]));
    assert_eq!(alice.excess(mib(9)), []);
    assert_eq!(alice.excess(mib(3)).len(), 6);
    let over = alice.excess(mib(1));
    assert_eq!((over.len(), over.contains(&first[0].1)), (8, false));
}

#[test]
fn a_large_file_is_only_for_those_who_were_there() {
    let (mut alice, bob, carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    let file = Attachment {
        is_once: true,
        ..file("game.zip")
    };
    let game = alice.write(chat, with_files("", vec![file.clone()]));
    let of = AttachmentId {
        message: game.id(),
        position: 0,
    };
    assert_eq!(alice.store.attached(of).unwrap().unwrap().file, file);
    let mut note = |peer, standing| {
        alice.store.set_standing(of, peer, Some(standing)).unwrap();
        let mut standings = alice.store.standings(of).unwrap();
        standings.sort_by_key(|(peer, _)| *peer != bob.id());
        standings
            .into_iter()
            .map(|(_, standing)| standing)
            .collect::<Vec<_>>()
    };
    assert_eq!(note(bob.id(), Standing::Allowed), [Standing::Allowed]);
    // Carol missed it and asks for it.
    let both = note(carol.id(), Standing::Asks);
    assert_eq!(both, [Standing::Allowed, Standing::Asks]);
    let both = note(bob.id(), Standing::Served);
    assert_eq!(both, [Standing::Served, Standing::Asks]);
    let between = |author: &Person, peer: &Person| {
        let store = &alice.store;
        store.standings_between(author.id(), peer.id(), 9).unwrap()
    };
    assert_eq!(between(&alice, &carol), [(of, Standing::Asks)]);
    assert_eq!(between(&alice, &bob), [(of, Standing::Served)]);
    assert_eq!(between(&bob, &carol), []);
    alice.store.set_standing(of, carol.id(), None).unwrap();
    assert_eq!(alice.store.standings(of).unwrap().len(), 1);
    alice.write(chat, Body::Deleted { target: game.id() });
    assert_eq!(alice.store.standings(of).unwrap(), []);
    // There is nothing left to have an opinion about.
    let allowed = Some(Standing::Allowed);
    alice.store.set_standing(of, bob.id(), allowed).unwrap();
    assert_eq!(alice.store.standings(of).unwrap(), []);
}

#[test]
fn what_an_older_version_could_not_read_appears_after_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let (alice, bob) = (Person::new(), Person::new());
    let mut store = Store::open(&path, alice.id()).unwrap();
    let chat = store.open_direct(bob.id()).unwrap();
    let mut write = |body| store.append(&alice.identity, chat, body).unwrap().0;
    let known = write(with_files("one file", vec![file("a.txt")]));
    let media = Media::Folder { files: 3 };
    let folder = Attachment {
        media,
        ..file("photos")
    };
    let unknown = write(with_files("a whole folder", vec![folder.clone()]));
    let emoji = "👍".to_owned();
    let target = unknown.id();
    let on = true;
    write(Body::Reacted { target, emoji, on });
    // That is what version 0.4 would have written.
    store
        .db
        .execute_batch(
            "DROP TABLE attachment; DROP TABLE content; DROP TABLE standing; DROP TABLE clock;
             DROP INDEX op_by_date; DROP INDEX op_guessed;
             ALTER TABLE op DROP COLUMN date; ALTER TABLE op DROP COLUMN is_guess;
             ALTER TABLE conversation DROP COLUMN active;
             UPDATE op SET kind = -2 WHERE n = 2; DELETE FROM message_text WHERE rowid = 2;
             DELETE FROM reaction; PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(store);

    let mut store = Store::open(&path, alice.id()).unwrap();
    assert_eq!(store.taken_over(), [known.id(), unknown.id()]);
    assert_eq!(store.taken_over(), []);
    let of = |op: &Op| AttachmentId {
        message: op.id(),
        position: 0,
    };
    assert_eq!(
        store.attached(of(&known)).unwrap().unwrap().file.name,
        "a.txt"
    );
    assert_eq!(store.attached(of(&unknown)).unwrap().unwrap().file, folder);
    let entry = store.entry(unknown.id()).unwrap().unwrap();
    assert_eq!(entry.reactions.len(), 1);
    assert_eq!(store.search("photos", None, 10).unwrap().len(), 1);
    assert_eq!(store.timeline(chat, None, 10).unwrap().len(), 2);
    assert!(store.audit(chat).unwrap().is_whole());
}

#[test]
fn the_trailer_of_a_film_belongs_to_the_message_as_well() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("history.db");
    bob.store = Store::open(&path, bob.id()).unwrap();
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let trailer = BlobHash::of(b"trailer");
    let film = Attachment {
        film: Some(Playbill {
            length: 60_000,
            width: 1920,
            height: 1080,
            trailer: Some((trailer, 70_000)),
            ..Playbill::default()
        }),
        ..file("holiday.mp4")
    };
    let sent = alice.write(chat, with_files("", vec![file("map.png"), film.clone()]));
    bob.pull(&alice, chat);
    let of = AttachmentId {
        message: sent.id(),
        position: 1,
    };
    let look = |bob: &Person| {
        let found = bob.store.attached(of).unwrap().unwrap();
        assert_eq!(found.file, film);
        let found = bob.store.attached(of.trailer()).unwrap();
        found.map(|found| (found.file.hash, found.file.size))
    };
    assert_eq!(look(&bob), Some((trailer, 70_000)));
    assert_eq!(bob.store.attachments_of(trailer).unwrap(), [of.trailer()]);
    // Nobody is told that there are three files.
    let preview = bob.store.conversation(chat).unwrap().unwrap().preview;
    assert_eq!(preview.unwrap().files, ["map.png", "holiday.mp4"]);

    // An older version did not know that there is one.
    let older = "DELETE FROM attachment WHERE position > 127;
         ALTER TABLE upkeep DROP COLUMN has_trailers;";
    bob.store.db.execute_batch(older).unwrap();
    assert_eq!(bob.store.attached(of.trailer()).unwrap(), None);
    bob.store = Store::in_memory(bob.id()).unwrap();
    bob.store = Store::open(&path, bob.id()).unwrap();
    assert_eq!(look(&bob), Some((trailer, 70_000)));

    // What was only watched is neither kept nor saved.
    let watched = Holding {
        place: Whereabouts::Watched,
        bookmark: Some(vec![1]),
        is_paused: true,
        ..kept(film.hash, 7)
    };
    bob.store.hold(&watched).unwrap();
    bob.store.hold(&kept(trailer, 8)).unwrap();
    assert_eq!(bob.store.watched().unwrap(), [watched]);
    assert_eq!(bob.excess(0), [trailer]);
    assert_eq!(bob.store.sought(None, 9).unwrap(), []);
    alice.write(chat, Body::Deleted { target: sent.id() });
    bob.pull(&alice, chat);
    assert_eq!(bob.store.orphans().unwrap().len(), 2);
}
