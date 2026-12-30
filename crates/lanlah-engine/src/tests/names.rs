//! Names of people whom somebody only knows through others.

use super::*;

impl Client {
    /// Never connects to somebody, as if they were in another network.
    fn never_meets(&self, other: &Self) {
        let preferences = PeerPreferences {
            blocked: true,
            ..PeerPreferences::default()
        };
        self.send(Command::SetPreferences(other.me, preferences));
    }

    /// Waits until somebody is called this whom this one is not connected to.
    fn hears_of(&mut self, peer: PeerId, name: &str) {
        self.wait("a name", |event| match event {
            Event::Person(person) if person.id == peer && person.profile.name == name => {
                assert!(person.connection.is_none(), "{name} is there");
                Some(())
            }
            _ => None,
        });
    }
}

/// Alice and Carol only know each other through Bob, and are in a group with him.
fn apart(carol: Client) -> (Client, Client, Client, ConversationId) {
    let (mut alice, mut bob, mut carol) = (Client::new("Alice"), Client::new("Bob"), carol);
    alice.never_meets(&carol);
    alice.send(Command::CreateGroup {
        name: "Weekend".to_owned(),
        emblem: "🏕".to_owned(),
        members: vec![bob.me, carol.me],
        kind: GroupKind::Friends,
    });
    let group = alice.opened();
    alice.meet(&bob);
    bob.conversation(|c| c.id == group);
    bob.meet(&carol);
    carol.conversation(|c| c.id == group && c.members.len() == 3);
    (alice, bob, carol, group)
}

#[test]
fn names_reach_people_who_never_meet() {
    let (mut alice, bob, mut carol, _) = apart(Client::new("Carol"));
    carol.hears_of(alice.me, "Alice");
    alice.hears_of(carol.me, "Carol");

    // Another name gets around as well.
    alice.settings.profile.name = "Alice B".to_owned();
    alice.send(Command::Configure(Box::new(alice.settings.clone())));
    carol.hears_of(alice.me, "Alice B");

    // Whoever comes back still knows it.
    let carol = carol.restart();
    let known = carol.people.iter().find(|person| person.id == alice.me);
    assert_eq!(known.map(Person::name).as_deref(), Some("Alice B"));
    drop(bob);
}

#[test]
fn only_people_from_the_same_group_hear_a_name() {
    let (alice, mut bob, mut carol, _) = apart(Client::new("Carol"));
    carol.hears_of(alice.me, "Alice");
    let mut dave = Client::new("Dave");
    alice.never_meets(&dave);
    carol.never_meets(&dave);
    bob.meet(&dave);
    bob.online(dave.me);
    dave.online(bob.me);
    // As soon as he is in a group with somebody, he knows their name, and nobody else's.
    bob.send(Command::CreateGroup {
        name: "Two of three".to_owned(),
        emblem: "🎲".to_owned(),
        members: vec![carol.me, dave.me],
        kind: GroupKind::Friends,
    });
    dave.wait("a name", |event| match event {
        Event::Person(person) => {
            assert_ne!(person.id, alice.me);
            (person.id == carol.me && person.profile.name == "Carol").then_some(())
        }
        _ => None,
    });
}

#[test]
fn older_versions_are_left_alone() {
    let old = Client::saying("Carol", "0.9.0", |_settings| {});
    let (mut alice, _bob, mut carol, group) = apart(old);
    // Messages reach them as before.
    alice.post(group, "who brings the tent?");
    assert_eq!(carol.hears("who brings the tent?").author, alice.me);
    carol.post(group, "me");
    assert_eq!(alice.hears("me").author, carol.me);
}

#[test]
fn nobody_meets_themselves() {
    // Their own name is kept, but the next start does not take it for somebody else's.
    let mut alice = Client::new("Alice").restart();
    assert!(alice.people.is_empty(), "{:?}", alice.people);

    // They cannot write to themselves either.
    alice.send(Command::OpenDirect(alice.me));
    let bob = Client::new("Bob");
    alice.send(Command::OpenDirect(bob.me));
    let opened = alice.opened();
    assert_eq!(opened, ConversationId::direct(alice.me, bob.me));
}
