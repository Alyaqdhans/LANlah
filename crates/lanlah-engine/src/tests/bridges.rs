//! People in different networks, and somebody who is in both of them.

use super::*;
use crate::settings::Bridging;

type Pair = (PeerId, PeerId);

/// Nobody tells others where to find them, as if they were in a network of their own.
fn hidden(settings: &mut Settings) {
    settings.network.visible = false;
}

impl Client {
    /// Trusts somebody, so that they can connect although this one is hidden.
    fn trusts(&self, other: &Self) {
        let preferences = PeerPreferences {
            favorite: true,
            ..PeerPreferences::default()
        };
        self.send(Command::SetPreferences(other.me, preferences));
    }

    /// Waits until somebody is connected, and says through whom.
    fn reaches(&mut self, peer: PeerId) -> Option<PeerId> {
        self.online(peer).connection.unwrap().through
    }

    /// Waits until this is known about ways through this computer: whether there is a question,
    /// or whether it is open.
    fn bridges(&mut self, wanted: &[(Pair, bool)]) {
        self.wait("a way for others", |event| match event {
            Event::Bridges(bridges) => {
                let state = bridges
                    .iter()
                    .map(|one| (one.between, one.record.is_some()));
                (state.collect::<Vec<_>>() == wanted).then_some(())
            }
            _ => None,
        });
    }
}

/// Alice and Carol are in a group with Bob, and only he is connected to both.
struct Apart {
    alice: Client,
    bob: Client,
    carol: Client,
    /// Alice and Carol.
    both: Pair,
    group: ConversationId,
}

fn apart(change: impl FnOnce(&mut Settings, Pair)) -> Apart {
    let (mut alice, mut carol) = (Client::with("Alice", hidden), Client::with("Carol", hidden));
    let both = (alice.me.min(carol.me), alice.me.max(carol.me));
    let mut bob = Client::with("Bob", |settings| change(settings, both));
    alice.send(Command::CreateGroup {
        name: "Weekend".to_owned(),
        emblem: "🏕".to_owned(),
        members: vec![bob.me, carol.me],
        kind: GroupKind::Friends,
    });
    let group = alice.opened();
    carol.trusts(&bob);
    alice.meet(&bob);
    bob.conversation(|c| c.id == group);
    carol.meet(&bob);
    carol.conversation(|c| c.id == group);
    Apart {
        alice,
        bob,
        carol,
        both,
        group,
    }
}

#[test]
fn whoever_is_in_the_middle_is_asked_first() {
    let Apart {
        mut alice,
        mut bob,
        mut carol,
        both,
        group,
    } = apart(|_, _| {});
    bob.bridges(&[(both, false)]);
    bob.send(Command::Bridge(both, true));
    bob.bridges(&[(both, true)]);
    assert_eq!(alice.reaches(carol.me), Some(bob.me));
    assert_eq!(carol.reaches(alice.me), Some(bob.me));

    // They hear each other, although he is not even in the call.
    for client in [&alice, &carol] {
        client.send(Command::JoinVoice(group));
    }
    for client in [&mut alice, &mut carol] {
        client.voices(|voices| voices.others.len() == 1);
    }
    alice.hears_only(&["Carol"]);
    carol.hears_only(&["Alice"]);

    // He can end it at any time.
    bob.send(Command::Bridge(both, false));
    bob.bridges(&[]);
    let is_gone = |event| match event {
        Event::Person(person) if person.id == carol.me && person.connection.is_none() => Some(()),
        _ => None,
    };
    alice.wait("somebody going", is_gone);
}

#[test]
fn nobody_is_asked_twice() {
    let mut apart = apart(|settings, (a, b)| {
        settings.network.set_bridge(a, b, Some(true));
    });
    let (both, bob) = (apart.both, &mut apart.bob);
    assert_eq!(apart.alice.reaches(apart.carol.me), Some(bob.me));
    bob.bridges(&[(both, true)]);
    // Taking it back ends it as well.
    bob.settings.network.set_bridge(both.0, both.1, Some(false));
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    bob.bridges(&[]);
}

#[test]
fn it_can_be_allowed_for_everybody_or_for_nobody() {
    let mut open = apart(|settings, _| settings.network.bridging = Bridging::Always);
    assert_eq!(open.alice.reaches(open.carol.me), Some(open.bob.me));

    let Apart {
        mut alice,
        bob: _bob,
        mut carol,
        group,
        ..
    } = apart(|settings, _| settings.network.bridging = Bridging::Never);
    // They still get what the other one writes.
    alice.post(group, "who brings the tent?");
    carol.hears("who brings the tent?");
    std::thread::sleep(Duration::from_secs(4));
    while let Ok(event) = alice.event() {
        let is_there = matches!(event, Event::Person(ref person)
            if person.id == carol.me && person.connection.is_some());
        assert!(!is_there);
    }
}
