//! People in different networks, and somebody who is in both of them.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};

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

    /// Waits until somebody is connected through a certain person, or through nobody.
    fn goes_through(&mut self, through: Option<PeerId>, peer: PeerId) {
        self.wait("another way", |event| match event {
            Event::Person(person) if person.id == peer => {
                (person.connection?.through == through).then_some(())
            }
            _ => None,
        });
    }

    /// Waits until this is known about ways through this computer: whether there is a question,
    /// or whether it is open. Says whether there was any question until then.
    fn bridges(&mut self, wanted: &[(Pair, bool)]) -> bool {
        let mut is_asked = false;
        self.wait("a way for others", |event| match event {
            Event::Bridges(bridges) => {
                is_asked |= bridges.iter().any(|one| one.record.is_none());
                let state = bridges
                    .iter()
                    .map(|one| (one.between, one.record.is_some()));
                (state.collect::<Vec<_>>() == wanted).then_some(())
            }
            _ => None,
        });
        is_asked
    }
}

/// A line to somebody that can be cut, while everybody else can still reach them.
struct Cable {
    /// Where the other one finds them.
    address: SocketAddr,
    is_cut: Arc<AtomicBool>,
}

impl Cable {
    fn to(client: &Client) -> Self {
        let socket = || {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let pause = Some(Duration::from_millis(50));
            socket.set_read_timeout(pause).unwrap();
            Arc::new(socket)
        };
        let (front, back) = (socket(), socket());
        let address = front.local_addr().unwrap();
        let there = SocketAddr::from((Ipv4Addr::LOCALHOST, client.port));
        // Who has called.
        let caller = Arc::new(Mutex::new(None));
        let is_cut = Arc::<AtomicBool>::default();
        let ways = [
            (Arc::clone(&front), Arc::clone(&back), Some(there)),
            (back, front, None),
        ];
        for (from, to, target) in ways {
            let (caller, is_cut) = (Arc::clone(&caller), Arc::clone(&is_cut));
            std::thread::spawn(move || {
                let mut packet = vec![0; 65_536];
                while !is_cut.load(Ordering::Relaxed) {
                    // Now and then, there is nothing for a while.
                    let Ok((size, sender)) = from.recv_from(&mut packet) else {
                        continue;
                    };
                    if target.is_some() {
                        *caller.lock().unwrap() = Some(sender);
                    }
                    if let Some(target) = target.or_else(|| *caller.lock().unwrap()) {
                        drop(to.send_to(&packet[..size], target));
                    }
                }
            });
        }
        Self { address, is_cut }
    }

    fn cut(&self) {
        self.is_cut.store(true, Ordering::Relaxed);
    }
}

impl Drop for Cable {
    fn drop(&mut self) {
        self.cut();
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
fn whoever_has_helped_does_so_again() {
    let Apart {
        mut alice,
        mut bob,
        mut carol,
        both,
        ..
    } = apart(|_, _| {});
    bob.bridges(&[(both, false)]);
    bob.send(Command::Bridge(both, true));
    alice.goes_through(Some(bob.me), carol.me);
    carol.goes_through(Some(bob.me), alice.me);

    // They find each other after all, so he does not have to do it any more.
    let cable = Cable::to(&carol);
    alice.send(Command::Introduce(carol.me, cable.address));
    alice.goes_through(None, carol.me);
    carol.goes_through(None, alice.me);
    bob.bridges(&[]);

    // That does not last. He has agreed already, so he is not asked again.
    cable.cut();
    assert!(!bob.bridges(&[(both, true)]));
    alice.goes_through(Some(bob.me), carol.me);
    carol.goes_through(Some(bob.me), alice.me);
}

#[test]
fn whoever_could_help_is_remembered() {
    let change = |settings: &mut Settings| settings.network.bridging = Bridging::Always;
    let mut bob = Client::with("Bob", change);
    let (mut alice, mut carol) = (Client::with("Alice", hidden), Client::with("Carol", hidden));
    alice.send(Command::CreateGroup {
        name: "Weekend".to_owned(),
        emblem: "🏕".to_owned(),
        members: vec![bob.me, carol.me],
        kind: GroupKind::Friends,
    });
    let group = alice.opened();
    // Both have been connected directly from the beginning.
    carol.trusts(&alice);
    let cable = Cable::to(&carol);
    alice.send(Command::Introduce(carol.me, cable.address));
    carol.conversation(|c| c.id == group);
    for client in [&mut alice, &mut carol] {
        client.meet(&bob);
        client.online(bob.me);
    }
    bob.conversation(|c| c.id == group);
    cable.cut();
    alice.goes_through(Some(bob.me), carol.me);
    carol.goes_through(Some(bob.me), alice.me);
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
fn an_answer_can_hold_for_everybody() {
    let mut apart = apart(|_, _| {});
    let (both, bob) = (apart.both, &mut apart.bob);
    bob.bridges(&[(both, false)]);
    // He does not only say yes, but also that nobody has to ask again.
    let network = &mut bob.settings.network;
    (network.bridging, network.bridging_asked) = (Bridging::Always, true);
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    bob.bridges(&[(both, true)]);
    assert_eq!(apart.alice.reaches(apart.carol.me), Some(bob.me));
    // And later, he does not want to have anything to do with that any more.
    bob.settings.network.bridging = Bridging::Never;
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
