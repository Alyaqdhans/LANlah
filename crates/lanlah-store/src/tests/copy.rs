//! Whoever uses two computers loses nothing, and nobody takes them for a liar.

use std::path::PathBuf;

use tempfile::TempDir;

use super::*;

/// Somebody whose database is a file.
struct Computer {
    folder: TempDir,
    person: Person,
}

fn file(folder: &TempDir) -> PathBuf {
    folder.path().join("history.db")
}

impl Computer {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let identity = Identity::generate().unwrap();
        let store = Store::open(&file(&folder), identity.peer()).unwrap();
        let person = Person { identity, store };
        Self { folder, person }
    }

    /// The same person takes everything to another computer.
    fn take_along(&mut self) -> Self {
        let folder = tempfile::tempdir().unwrap();
        self.person.store.share().unwrap();
        Store::copy(&file(&self.folder), &file(&folder)).unwrap();
        let identity = Identity::from_pkcs8(self.person.identity.as_pkcs8()).unwrap();
        let store = Store::open(&file(&folder), identity.peer()).unwrap();
        let person = Person { identity, store };
        Self { folder, person }
    }

    /// Starts LANlah again.
    fn restart(&mut self) {
        let me = self.person.id();
        self.person.store = Store::in_memory(me).unwrap();
        self.person.store = Store::open(&file(&self.folder), me).unwrap();
    }
}

/// Nobody doubts anybody, and all of them know the same.
fn agree(people: &mut [&mut Person], chat: ConversationId, texts: &[&str]) {
    for _ in 0..2 {
        for reader in 0..people.len() {
            for writer in 0..people.len() {
                if reader != writer {
                    // They cannot be borrowed at once.
                    let theirs = people[writer].store.state(chat, Access::Full).unwrap();
                    let mut lacking = people[reader].store.lacking(&theirs).unwrap();
                    lacking.extend(people[reader].store.holes(chat).unwrap());
                    let store = &people[writer].store;
                    let pieces = store.collect(chat, &lacking, Access::Full, 1000).unwrap();
                    people[reader].take(&pieces);
                }
            }
        }
    }
    let code = people[0].chain(chat).code;
    for person in people {
        let chain = person.chain(chat);
        assert_eq!(chain.flaws, []);
        assert_eq!(chain.code, code);
        let audit = person.store.audit(chat).unwrap();
        assert!(audit.is_whole(), "{audit:?}");
        assert_eq!(audit.gone, 0);
        assert_eq!(chain.length, chain.kept);
        let mut known = person.texts(chat);
        let mut expected: Vec<_> = texts.iter().map(ToString::to_string).collect();
        known.sort();
        expected.sort();
        assert_eq!(known, expected);
    }
}

#[test]
fn whoever_goes_on_somewhere_else_goes_on_behind_what_others_know() {
    let (mut old, mut bob) = (Computer::new(), Person::new());
    let chat = group(&mut old.person, &[bob.id()]);
    old.person.say(chat, "one");
    let mut new = old.take_along();
    old.person.say(chat, "two");
    bob.pull(&old.person, chat);

    // Bob knows more than the copy, and says so first.
    new.person.pull(&bob, chat);
    let op = new.person.write(chat, posted("three"));
    assert_eq!(op.header().seq, 4, "nothing is left out");
    bob.pull(&new.person, chat);
    old.person.pull(&bob, chat);
    let op = old.person.write(chat, posted("four"));
    assert_eq!(op.header().seq, 5);
    bob.pull(&old.person, chat);
    let everything = ["one", "two", "three", "four"];
    agree(
        &mut [&mut old.person, &mut new.person, &mut bob],
        chat,
        &everything,
    );
}

#[test]
fn whoever_writes_before_meeting_anybody_takes_no_number_twice() {
    let (mut old, mut bob, mut carol) = (Computer::new(), Person::new(), Person::new());
    let chat = group(&mut old.person, &[bob.id(), carol.id()]);
    old.person.say(chat, "one");
    let mut new = old.take_along();
    // Only Bob hears of these.
    old.person.say(chat, "two");
    old.person.say(chat, "three");
    bob.pull(&old.person, chat);

    let first = new.person.write(chat, posted("four"));
    let second = new.person.write(chat, posted("five"));
    assert!(first.header().seq > 1000, "{:?}", first.header());
    assert_eq!(second.header().seq, first.header().seq + 1);
    // Whatever it had written before still holds together with that.
    let links = first.links().unwrap();
    assert_eq!(links.seen.len(), 1);
    let origin = new.person.store.origin(first.id()).unwrap().unwrap();
    assert_eq!(origin.names.len(), 1);
    assert_eq!((origin.before, origin.after), (2, 1));
    // Nobody sees such a number.
    assert_eq!(origin.seq, 3);
    let timeline = new.person.store.timeline(chat, None, 10).unwrap();
    let numbers: Vec<u64> = timeline.iter().map(|entry| entry.seq).collect();
    assert_eq!(numbers, [1, 2, 3, 4]);

    carol.pull(&new.person, chat);
    bob.pull(&carol, chat);
    let everything = ["one", "two", "three", "four", "five"];
    let people = &mut [&mut new.person, &mut bob, &mut carol, &mut old.person];
    agree(people, chat, &everything);

    // The next time it is the other way round, long after that.
    old.restart();
    new.restart();
    old.person.say(chat, "six");
    new.person.say(chat, "seven");
    let everything = [&everything[..], &["six", "seven"]].concat();
    let people = &mut [&mut new.person, &mut bob, &mut carol, &mut old.person];
    agree(people, chat, &everything);
}

#[test]
fn both_computers_may_begin_the_same_conversation() {
    let (mut old, mut bob) = (Computer::new(), Person::new());
    let mut new = old.take_along();
    old.restart();
    let chat = old.person.store.open_direct(bob.id()).unwrap();
    assert_eq!(new.person.store.open_direct(bob.id()).unwrap(), chat);
    let (me, him) = (old.person.id(), bob.id());
    assert_eq!(bob.store.open_direct(me).unwrap(), chat);
    old.person.say(chat, "from here");
    let op = new.person.write(chat, posted("from there"));
    assert!(op.header().seq > 1000);
    assert_eq!(bob.store.access(chat, him).unwrap(), Access::Full);
    // Bob hears it in the other order.
    bob.pull(&new.person, chat);
    let everything = ["from here", "from there"];
    agree(
        &mut [&mut bob, &mut old.person, &mut new.person],
        chat,
        &everything,
    );
}

#[test]
fn nobody_can_push_somebody_to_the_last_number() {
    let (mut old, bob) = (Computer::new(), Person::new());
    let chat = group(&mut old.person, &[bob.id()]);
    let mut new = old.take_along();
    let mut state = new.person.store.state(chat, Access::Full).unwrap();
    state.heads[0].seq = u64::MAX;
    for _ in 0..3 {
        new.person.store.lacking(&state).unwrap();
        let op = new.person.write(chat, posted("still here"));
        assert!(op.header().seq < 100_000_000, "{}", op.header().seq);
    }
}

#[test]
fn a_copy_knows_nothing_about_the_other_computer() {
    let (mut old, bob) = (Computer::new(), Person::new());
    let chat = old.person.store.open_direct(bob.id()).unwrap();
    let file = lanlah_wire::op::Attachment {
        hash: lanlah_wire::id::BlobHash::of(b"cat"),
        name: "cat.jpg".to_owned(),
        size: 3,
        media: lanlah_wire::op::Media::File,
        is_once: false,
        film: None,
    };
    let message = Message {
        attachments: vec![file.clone()],
        ..Message::default()
    };
    let sent = old.person.write(chat, Body::Posted(message)).id();
    let holding = Holding {
        hash: file.hash,
        is_folder: false,
        size: 3,
        place: Whereabouts::Kept,
        path: "C:\\somewhere\\else\\cat.jpg".to_owned(),
        bookmark: None,
        picked: None,
        is_paused: false,
        used: Timestamp::now(),
    };
    old.person.store.hold(&holding).unwrap();
    assert!(!old.person.store.is_shared());

    let mut new = old.take_along();
    assert!(old.person.store.is_shared() && new.person.store.is_shared());
    assert_eq!(new.person.store.holding(file.hash).unwrap(), None);
    assert_eq!(old.person.store.holding(file.hash).unwrap(), Some(holding));
    // Its files are looked for once.
    assert_eq!(new.person.store.taken_over(), [sent]);
    new.restart();
    assert_eq!(new.person.store.taken_over(), []);
    assert!(new.person.store.is_shared());

    let path = self::file(&new.folder);
    let me = new.person.id();
    drop(new.person);
    assert!(
        Store::inspect(&path, bob.id()).is_ok(),
        "they know each other"
    );
    Store::inspect(&path, PeerId::from_bytes([1; 32])).unwrap_err();
    let brought = Store::inspect(&path, me).unwrap();
    assert_eq!((brought.conversations, brought.messages), (1, 1));
    let mut damaged = std::fs::read(&path).unwrap();
    damaged[4096..12_000].fill(7);
    std::fs::write(&path, damaged).unwrap();
    Store::inspect(&path, me).unwrap_err();
    Store::inspect(new.folder.path(), me).unwrap_err();
}
