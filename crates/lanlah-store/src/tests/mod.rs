//! What has to hold no matter who talks to whom, and when.

mod cards;
mod chain;
mod copy;
mod dates;
mod files;
mod keep;
mod older;
mod origin;
mod roles;
mod votes;

use lanlah_wire::control::Piece;
use lanlah_wire::op::{Links, Message};
use lanlah_wire::order::Right;

use super::*;

/// Only the age of something counts.
const STRICT: Wishes = Wishes {
    keep: None,
    keep_last: false,
};

struct Person {
    identity: Identity,
    store: Store,
}

impl Person {
    fn new() -> Self {
        let identity = Identity::generate().unwrap();
        let mut store = Store::in_memory(identity.peer()).unwrap();
        // Nobody writes so much here that the last messages would be only a part of it.
        store.set_wishes(STRICT);
        Self { identity, store }
    }

    fn id(&self) -> PeerId {
        self.identity.peer()
    }

    fn write(&mut self, conversation: ConversationId, body: Body) -> Op {
        self.store
            .append(&self.identity, conversation, body)
            .unwrap()
            .0
    }

    /// Writes something no matter whether that is allowed.
    fn pretend(&mut self, conversation: ConversationId, body: Body) -> Op {
        let written = self.store.pretend(&self.identity, conversation, body);
        written.unwrap().0
    }

    fn say(&mut self, conversation: ConversationId, text: &str) -> OpId {
        self.write(conversation, posted(text)).id()
    }

    /// Fetches everything `other` has that this person lacks, a few at a time.
    fn pull(&mut self, other: &Self, conversation: ConversationId) {
        for _ in 0..1000 {
            let theirs = other.store.state(conversation, Access::Full).unwrap();
            let lacking = self.store.lacking(&theirs).unwrap();
            if lacking.is_empty() {
                return;
            }
            let pieces = other.store.collect(conversation, &lacking, Access::Full, 5);
            let outcomes = self.take(&pieces.unwrap());
            let is_fine = |outcome: &Inserted| matches!(outcome, Inserted::Applied(_));
            assert!(outcomes.iter().all(is_fine), "{outcomes:?}");
            assert_ne!(outcomes, []);
        }
        panic!("it never ends");
    }

    /// Takes what somebody hands over.
    fn take(&mut self, pieces: &[Piece]) -> Vec<Inserted> {
        let mut ops = Vec::new();
        let mut claim = None;
        for piece in pieces {
            match piece {
                Piece::Op(signed) => {
                    ops.push(handed(signed.clone().verify().unwrap(), claim.take()));
                }
                Piece::Gone { stretch, id, time } => {
                    claim = Some(Claim {
                        stretch: *stretch,
                        id: *id,
                        time: *time,
                    });
                }
            }
        }
        self.store.insert_all(&ops).unwrap()
    }

    /// When something was last written.
    fn chain_time(&self, conversation: ConversationId) -> Timestamp {
        let conversation = self.store.conversation(conversation).unwrap().unwrap();
        conversation.latest
    }

    fn chain(&self, conversation: ConversationId) -> Chain {
        self.store.chain(conversation).unwrap().unwrap()
    }

    fn texts(&self, conversation: ConversationId) -> Vec<String> {
        let timeline = self.store.timeline(conversation, None, 100).unwrap();
        timeline
            .into_iter()
            .filter_map(|entry| match entry.content {
                Content::Message { text, .. } => Some(text),
                Content::Deleted => Some("<deleted>".into()),
                Content::Event(_) | Content::Proposal(_) => None,
            })
            .collect()
    }
}

/// What somebody hands over, whoever it is.
fn handed(op: Op, claim: Option<Claim>) -> Handed {
    let via = None;
    Handed { op, claim, via }
}

fn posted(text: &str) -> Body {
    Body::Posted(Message {
        text: text.into(),
        ..Message::default()
    })
}

fn group(owner: &mut Person, members: &[PeerId]) -> ConversationId {
    let (op, _) = owner
        .store
        .create_group(
            &owner.identity,
            "Friends".into(),
            "🎮".into(),
            members.to_vec(),
        )
        .unwrap();
    op.header().conversation
}

#[test]
fn direct_messages_reach_the_other_side() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    alice.say(chat, "hi");
    alice.say(chat, "are you there?");
    bob.pull(&alice, chat);
    bob.say(chat, "yes");
    alice.pull(&bob, chat);

    assert_eq!(alice.texts(chat), ["hi", "are you there?", "yes"]);
    assert_eq!(alice.texts(chat), bob.texts(chat));
    assert_eq!(alice.store.conversation(chat).unwrap().unwrap().unread, 1);
    assert_eq!(bob.store.conversation(chat).unwrap().unwrap().unread, 0);
}

#[test]
fn missed_calls_are_unread_and_answered_ones_are_not() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    alice.write(chat, Body::Called { seconds: Some(90) });
    bob.pull(&alice, chat);
    assert_eq!(bob.store.conversation(chat).unwrap().unwrap().unread, 0);
    alice.write(chat, Body::Called { seconds: None });
    bob.pull(&alice, chat);
    let view = bob.store.conversation(chat).unwrap().unwrap();
    assert_eq!((view.unread, view.hidden), (1, false));
    let entries = bob.store.timeline(chat, None, 10).unwrap();
    let missed = Content::Event(Body::Called { seconds: None });
    assert_eq!(entries.last().unwrap().content, missed);

    // Groups have no calls.
    let group = group(&mut alice, &[bob.id()]);
    let before = alice.store.timeline(group, None, 10).unwrap().len();
    alice.pretend(group, Body::Called { seconds: None });
    assert_eq!(alice.store.timeline(group, None, 10).unwrap().len(), before);
}

#[test]
fn history_travels_through_any_member() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    alice.say(chat, "from alice");
    bob.pull(&alice, chat);
    bob.say(chat, "from bob");

    // Carol never talks to Alice, yet receives and verifies her messages.
    carol.pull(&bob, chat);
    assert_eq!(carol.texts(chat), ["from alice", "from bob"]);
    let view = carol.store.conversation(chat).unwrap().unwrap();
    assert_eq!(view.members.len(), 3);
    assert!(view.joined);
}

#[test]
fn views_converge_regardless_of_arrival_order() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let first = alice.say(chat, "first");
    bob.pull(&alice, chat);

    // Both sides change the same things while apart.
    alice.write(
        chat,
        Body::Edited {
            target: first,
            text: "first, edited".into(),
        },
    );
    alice.write(
        chat,
        Body::GroupChanged {
            name: Some("Alice's name".into()),
            emblem: None,
        },
    );
    let reply = alice.say(chat, "second");
    bob.write(
        chat,
        Body::Reacted {
            target: first,
            emoji: "👍".into(),
            on: true,
        },
    );
    bob.write(
        chat,
        Body::GroupChanged {
            name: Some("Bob's name".into()),
            emblem: None,
        },
    );
    bob.write(
        chat,
        Body::Pinned {
            target: first,
            on: true,
        },
    );
    alice.pull(&bob, chat);
    bob.pull(&alice, chat);
    alice.write(chat, Body::Deleted { target: reply });
    bob.pull(&alice, chat);

    assert_eq!(alice.texts(chat), ["first, edited", "<deleted>"]);
    assert_eq!(
        alice.store.timeline(chat, None, 100).unwrap(),
        bob.store.timeline(chat, None, 100).unwrap()
    );
    let kind = |person: &Person| person.store.conversation(chat).unwrap().unwrap().kind;
    assert_eq!(kind(&alice), kind(&bob));
}

#[test]
fn changes_that_overtake_their_message_are_not_lost() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    let message = alice.write(chat, posted("hello"));
    bob.pull(&alice, chat);
    let reaction = bob.write(
        chat,
        Body::Reacted {
            target: message.id(),
            emoji: "🎉".into(),
            on: true,
        },
    );

    // Carol hears about the reaction before the message.
    assert!(matches!(
        carol.store.insert(&reaction, None).unwrap(),
        Inserted::Applied(_)
    ));
    assert!(matches!(
        carol.store.insert(&message, None).unwrap(),
        Inserted::Applied(_)
    ));
    let entry = carol.store.entry(message.id()).unwrap().unwrap();
    assert_eq!(
        entry.reactions,
        [Reaction {
            emoji: "🎉".into(),
            peers: vec![bob.id()]
        }]
    );
}

#[test]
fn strangers_and_impostors_are_refused() {
    let (mut alice, mut bob, mut mallory) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let other = group(&mut mallory, &[]);
    bob.pull(&alice, chat);

    // An operation by someone who was never invited.
    let header = Header {
        conversation: chat,
        author: mallory.id(),
        seq: 1,
        time: Timestamp::now(),
    };
    let op = Op::sign(
        header,
        posted("let me in"),
        Links::default(),
        &mallory.identity,
    )
    .unwrap();
    assert_eq!(bob.store.insert(&op, None).unwrap(), Inserted::Refused);

    // A forged creation of somebody else's group.
    let forged = Body::GroupCreated {
        nonce: [0; 16],
        name: "Mine now".into(),
        emblem: String::new(),
        members: vec![],
    };
    let op = Op::sign(header, forged, Links::default(), &mallory.identity).unwrap();
    assert_eq!(alice.store.insert(&op, None).unwrap(), Inserted::Refused);

    // Changing someone else's message has no effect.
    let target = alice.say(chat, "original");
    bob.pull(&alice, chat);
    bob.write(
        chat,
        Body::Edited {
            target,
            text: "changed".into(),
        },
    );
    let refused = bob
        .store
        .append(&bob.identity, chat, Body::Deleted { target });
    assert!(matches!(
        refused,
        Err(StoreError::NotAllowed(Refusal::Lacks(Right::DeleteOthers)))
    ));
    bob.pretend(chat, Body::Deleted { target });
    alice.pull(&bob, chat);
    assert_eq!(alice.texts(chat), ["original"]);
    assert_eq!(mallory.texts(other), Vec::<String>::new());
}

#[test]
fn quotes_stay_within_their_conversation() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let private = alice.store.open_direct(bob.id()).unwrap();
    let secret = alice.say(private, "between us");
    let chat = group(&mut alice, &[bob.id()]);
    let public = alice.say(chat, "for everybody");
    let mut quoted = |target| {
        let body = Body::Posted(Message {
            text: "look".into(),
            reply_to: Some(target),
            ..Message::default()
        });
        let id = alice.write(chat, body).id();
        match alice.store.entry(id).unwrap().unwrap().content {
            Content::Message { reply, .. } => reply.unwrap().original,
            other => panic!("not a message: {other:?}"),
        }
    };
    assert_eq!(quoted(public).unwrap().text, "for everybody");
    assert_eq!(quoted(secret), None);
}

#[test]
fn removed_members_lose_their_voice() {
    let (mut alice, mut bob, mut carol) = (Person::new(), Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id(), carol.id()]);
    bob.pull(&alice, chat);
    carol.pull(&alice, chat);
    bob.say(chat, "before");
    alice.pull(&bob, chat);

    // Only the owner can remove others.
    carol.pretend(chat, Body::MemberRemoved { peer: bob.id() });
    alice.pull(&carol, chat);
    assert_eq!(
        alice
            .store
            .conversation(chat)
            .unwrap()
            .unwrap()
            .members
            .len(),
        3
    );

    alice.write(chat, Body::MemberRemoved { peer: bob.id() });
    std::thread::sleep(Duration::from_millis(2));
    bob.say(chat, "after");
    alice.pull(&bob, chat);
    assert_eq!(alice.texts(chat), ["before"]);

    bob.pull(&alice, chat);
    assert!(!bob.store.conversation(chat).unwrap().unwrap().joined);
    let refused = bob.store.append(&bob.identity, chat, posted("hello?"));
    assert!(matches!(refused, Err(StoreError::NotMember)));
}

#[test]
fn whoever_goes_keeps_their_place() {
    let mut people: Vec<Person> = (0..4).map(|_| Person::new()).collect();
    // Whoever comes at the same moment has no other order.
    people[1..3].sort_by_key(Person::id);
    let all: Vec<PeerId> = people.iter().map(Person::id).collect();
    let (alice, others) = people.split_first_mut().unwrap();
    let chat = group(alice, &[all[2], all[1]]);
    let everybody = |person: &Person| {
        let chat = person.store.conversation(chat).unwrap().unwrap();
        (chat.everybody, chat.members.len())
    };
    assert_eq!(everybody(alice), (all[..3].to_vec(), 3));
    alice.write(chat, Body::MemberRemoved { peer: all[2] });
    let peers = vec![all[3]];
    alice.write(chat, Body::MembersAdded { peers });
    assert_eq!(everybody(alice), (all.clone(), 3));
    // They come back, and stand where they have always stood. The others see the same.
    let peers = vec![all[2]];
    alice.write(chat, Body::MembersAdded { peers });
    assert_eq!(everybody(alice), (all.clone(), 4));
    for other in others {
        other.pull(alice, chat);
        assert_eq!(everybody(other), (all.clone(), 4));
    }
    let direct = alice.store.open_direct(all[1]).unwrap();
    let direct = alice.store.conversation(direct).unwrap().unwrap();
    assert!(direct.everybody.is_sorted() && direct.everybody.len() == 2);
}

#[test]
fn access_ends_with_membership() {
    let (mut alice, bob, carol) = (Person::new(), Person::new(), Person::new());
    let direct = alice.store.open_direct(bob.id()).unwrap();
    let access = |alice: &Person, chat, who: &Person| alice.store.access(chat, who.id()).unwrap();
    assert_eq!(access(&alice, direct, &bob), Access::Full);
    assert_eq!(access(&alice, direct, &alice), Access::Full);
    assert_eq!(access(&alice, direct, &carol), Access::Nothing);

    let chat = group(&mut alice, &[bob.id()]);
    assert_eq!(access(&alice, chat, &bob), Access::Full);
    assert_eq!(access(&alice, chat, &carol), Access::Nothing);
    let removal = alice.write(chat, Body::MemberRemoved { peer: bob.id() });
    let left = removal.header().time;
    assert_eq!(access(&alice, chat, &bob), Access::Until(left));
    assert!(access(&alice, chat, &bob).covers(left));
    assert!(!access(&alice, chat, &bob).covers(left.after(left)));
    assert_eq!(alice.store.shared_with(bob.id()).unwrap(), [direct, chat]);
}

#[test]
fn gaps_are_reported_instead_of_stored() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    let first = alice.write(chat, posted("one"));
    let second = alice.write(chat, posted("two"));
    assert_eq!(bob.store.insert(&second, None).unwrap(), Inserted::Gap);
    assert!(matches!(
        bob.store.insert(&first, None).unwrap(),
        Inserted::Applied(_)
    ));
    assert!(matches!(
        bob.store.insert(&second, None).unwrap(),
        Inserted::Applied(_)
    ));
    assert_eq!(bob.store.insert(&second, None).unwrap(), Inserted::Known);
}

#[test]
fn search_finds_arabic_and_english() {
    let mut alice = Person::new();
    let chat = alice
        .store
        .open_direct(PeerId::from_bytes([1; 32]))
        .unwrap();
    alice.say(chat, "السلام عليكم يا أَحْمَد");
    alice.say(chat, "Dinner at Eight?");
    let edited = alice.say(chat, "obsolete wording");
    alice.write(
        chat,
        Body::Edited {
            target: edited,
            text: "current wording".into(),
        },
    );
    let hits = |query: &str| alice.store.search(query, Some(chat), 10).unwrap().len();

    assert_eq!(hits("احمد"), 1);
    assert_eq!(hits("سلام"), 1);
    assert_eq!(hits("dinner eight"), 1);
    assert_eq!(hits("at"), 1);
    assert_eq!(hits("obsolete"), 0);
    assert_eq!(hits("wording"), 1);
    assert_eq!(hits("\" OR 1"), 0);
    assert_eq!(hits(""), 0);
}

#[test]
fn strangers_can_be_forgotten_and_friends_keep_their_names() {
    let (mut me, mut friend) = (Person::new(), Person::new());
    let (stranger, member) = (PeerId::from_bytes([1; 32]), PeerId::from_bytes([2; 32]));
    let seen = Timestamp::from_raw(1 << 40);
    for peer in [stranger, member, friend.id()] {
        let profile = Profile {
            name: "Somebody".to_owned(),
            ..Profile::default()
        };
        let address = "10.0.0.7:47110".parse().ok();
        me.store.save_peer(peer, &profile, address, seen).unwrap();
    }
    let known = |me: &Person| -> Vec<PeerId> {
        let peers = me.store.peers().unwrap().into_iter();
        peers.map(|peer| peer.id).collect()
    };
    // There is a place for messages of a stranger, but nobody has ever written any.
    let empty = me.store.open_direct(stranger).unwrap();
    let chat = me.store.open_direct(friend.id()).unwrap();
    friend.store.open_direct(me.id()).unwrap();
    friend.say(chat, "hello");
    me.pull(&friend, chat);
    let band = group(&mut me, &[member]);

    assert!(me.store.forget_peer(stranger).unwrap());
    assert!(!known(&me).contains(&stranger));
    assert!(me.store.conversation(empty).unwrap().is_none());
    // That works as often as one likes, and with somebody nobody has ever heard of.
    assert!(me.store.forget_peer(stranger).unwrap());

    // What they have written is still here, and so is the group.
    for needed in [friend.id(), member] {
        assert!(!me.store.forget_peer(needed).unwrap());
        assert!(known(&me).contains(&needed));
    }
    assert!(me.store.conversation(chat).unwrap().is_some());
    let members = me.store.conversation(band).unwrap().unwrap().members;
    assert!(members.contains(&member));
}

#[test]
fn clearing_hides_history_until_something_new_arrives() {
    let (mut alice, mut bob) = (Person::new(), Person::new());
    let chat = alice.store.open_direct(bob.id()).unwrap();
    alice.say(chat, "old");
    bob.pull(&alice, chat);
    alice.store.clear(chat).unwrap();
    assert!(alice.store.conversation(chat).unwrap().unwrap().hidden);
    assert_eq!(alice.texts(chat), [""; 0]);

    bob.say(chat, "new");
    alice.pull(&bob, chat);
    assert!(!alice.store.conversation(chat).unwrap().unwrap().hidden);
    assert_eq!(alice.texts(chat), ["new"]);

    // A group stays in the list, or its members could not write there first. Unless they are
    // not members any more.
    let friends = group(&mut alice, &[bob.id()]);
    alice.say(friends, "old");
    let mut clears = |chat| {
        alice.store.clear(chat).unwrap();
        let cleared = alice.store.conversation(chat).unwrap().unwrap();
        assert_eq!(alice.texts(chat), [""; 0]);
        (cleared.hidden, cleared.forgotten)
    };
    assert_eq!(clears(friends), (false, Some(Forgotten::Cleared)));
    let peer = alice.id();
    alice.write(friends, Body::MemberRemoved { peer });
    alice.store.clear(friends).unwrap();
    assert!(alice.store.conversation(friends).unwrap().unwrap().hidden);
}

#[test]
fn data_survives_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.db");
    let identity = Identity::generate().unwrap();
    let peer = PeerId::from_bytes([5; 32]);
    let chat = {
        let mut store = Store::open(&path, identity.peer()).unwrap();
        let profile = Profile {
            name: "سالم".into(),
            ..Profile::default()
        };
        store
            .save_peer(
                peer,
                &profile,
                "26.1.2.3:47100".parse().ok(),
                Timestamp::from_raw(5),
            )
            .unwrap();
        store
            .save_preferences(
                peer,
                &PeerPreferences {
                    volume: 1.5,
                    ..PeerPreferences::default()
                },
            )
            .unwrap();
        let chat = store.open_direct(peer).unwrap();
        store.append(&identity, chat, posted("kept")).unwrap();
        chat
    };
    let store = Store::open(&path, identity.peer()).unwrap();
    assert_eq!(store.timeline(chat, None, 10).unwrap().len(), 1);
    let known = store.peers().unwrap();
    assert_eq!(known[0].profile.name, "سالم");
    assert!((known[0].preferences.volume - 1.5).abs() < f32::EPSILON);
    assert_eq!(known[0].address, "26.1.2.3:47100".parse().ok());
}

#[test]
fn history_can_be_read_in_both_directions() {
    let mut alice = Person::new();
    let chat = alice.store.open_direct(Person::new().id()).unwrap();
    for number in 0..10 {
        alice.say(chat, &number.to_string());
    }
    let all = alice.store.timeline(chat, None, 100).unwrap();
    let older = alice.store.timeline(chat, Some(all[5].place), 3).unwrap();
    assert_eq!(older, all[2..5]);
    let newer = alice.store.newer(chat, all[5].place, 3).unwrap();
    assert_eq!(newer, all[6..9]);
    assert_eq!(alice.store.newer(chat, all[9].place, 3).unwrap(), []);
    let goes_on = |first: usize, last: usize| {
        let (first, last) = (all[first].place, all[last].place);
        alice.store.goes_on(chat, first, last).unwrap()
    };
    assert_eq!(goes_on(0, 9), (false, false));
    assert_eq!(goes_on(1, 8), (true, true));
}

#[test]
fn nothing_written_at_the_same_moment_is_left_out() {
    let (mut alice, bob) = (Person::new(), Person::new());
    let chat = group(&mut alice, &[bob.id()]);
    let time = Timestamp::now().after(alice.chain_time(chat));
    let header = |person: &Person, seq, time| Header {
        conversation: chat,
        author: person.id(),
        seq,
        time,
    };
    for (seq, person) in [(2, &alice), (1, &bob)] {
        for number in 0..3 {
            let time = Timestamp::from_raw(time.as_raw() + number);
            let header = header(person, seq + number, time);
            let body = posted(&number.to_string());
            let op = Op::sign(header, body, Links::default(), &person.identity).unwrap();
            let store = &alice.store.db;
            assert!(matches!(
                insert(store, &alice.store.scope(), &op, None).unwrap(),
                Inserted::Applied(_)
            ));
        }
    }
    let mut seen = Vec::new();
    let mut before = None;
    loop {
        let page = alice.store.timeline(chat, before, 1).unwrap();
        let Some(first) = page.first() else {
            break;
        };
        before = Some(first.place);
        seen.push(page.len());
    }
    assert_eq!(seen, [2, 2, 2, 1]);
    assert_eq!(alice.store.newer(chat, time, 1).unwrap().len(), 2);
}

/// Everybody numbers the others in the order in which they get to know them. Nothing that can be
/// seen may depend on that.
#[test]
fn what_happens_at_the_same_moment_has_the_same_order_for_everybody() {
    let mut people = [Person::new(), Person::new(), Person::new()];
    let everybody = people.each_ref().map(Person::id);
    let chat = group(&mut people[0], &everybody[1..]);
    let first = people[0].say(chat, "first");
    let second = people[0].say(chat, "second");
    let start = people[0].chain_time(chat);
    let react = |target| Body::Reacted {
        target,
        emoji: "👍".into(),
        on: true,
    };
    let pin = |target| Body::Pinned { target, on: true };
    let told = |person: &Person, seq, body| {
        let header = Header {
            conversation: chat,
            author: person.id(),
            seq,
            time: Timestamp::from_raw(start.as_raw() + seq),
        };
        Op::sign(header, body, Links::default(), &person.identity).unwrap()
    };
    let [_, bob, carol] = &people;
    let by_bob = [react(first), pin(first), posted("hello")];
    let by_carol = [react(first), pin(second), posted("hello")];
    let write = |person, bodies: [Body; 3]| {
        let bodies = (1..).zip(bodies);
        let ops = bodies.map(|(seq, body)| handed(told(person, seq, body), None));
        ops.collect::<Vec<_>>()
    };
    let (by_bob, by_carol) = (write(bob, by_bob), write(carol, by_carol));

    // One gets to know bob first, and the other one carol.
    let views = [[&by_bob, &by_carol], [&by_carol, &by_bob]].map(|order| {
        let mut reader = Person::new();
        reader.pull(&people[0], chat);
        for ops in order {
            reader.store.insert_all(ops).unwrap();
        }
        let store = &reader.store;
        (
            store.timeline(chat, None, 100).unwrap(),
            store.pinned(chat).unwrap(),
            store.search("hello", None, 10).unwrap(),
            store.conversation(chat).unwrap().unwrap().preview,
        )
    });
    assert_eq!(views[0].0.len(), 5);
    assert_eq!(views[0].0[1].reactions[0].peers.len(), 2);
    assert_eq!(views[0].1.len(), 2);
    assert_eq!(views[0], views[1]);
}

#[test]
fn an_excerpt_shows_that_there_was_more() {
    use crate::view::excerpt;

    assert_eq!(excerpt("two\nlines"), "two lines");
    let exactly = "ق".repeat(120);
    assert_eq!(excerpt(&exactly), exactly);
    assert_eq!(excerpt(&format!("{exactly}!")), format!("{exactly}…"));
    let spaces = format!("{} {}", "a".repeat(119), "b".repeat(9));
    assert_eq!(excerpt(&spaces), format!("{}…", "a".repeat(119)));
}
