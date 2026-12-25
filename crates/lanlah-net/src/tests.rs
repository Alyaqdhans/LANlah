//! Meshes talking to each other over the loopback interface.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use lanlah_wire::control::Control;
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::identity::Identity;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::{Config, Event, Farewell, Link, Mesh};

const PATIENCE: Duration = Duration::from_secs(15);

struct Person {
    id: PeerId,
    mesh: Mesh,
    events: mpsc::Receiver<Event>,
}

impl Person {
    fn start(identity: &Identity) -> Self {
        Self::with(identity, |_config| {})
    }

    /// Starts a mesh that ignores the real networks, so that tests neither
    /// disturb each other nor anybody nearby.
    fn with(identity: &Identity, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config {
            port: 0,
            discovery_port: 0,
            ignored_networks: crate::attached()
                .unwrap()
                .into_iter()
                .map(|network| network.name)
                .collect(),
            ..Config::default()
        };
        change(&mut config);
        let (mesh, events) = Mesh::start(identity, config).unwrap();
        Self {
            id: identity.peer(),
            mesh,
            events,
        }
    }

    fn address(&self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, self.mesh.port()).into()
    }

    fn learn(&self, other: &Self) {
        self.mesh.learn(other.id, other.address());
    }

    async fn next(&mut self) -> Event {
        loop {
            let event = timeout(PATIENCE, self.events.recv())
                .await
                .unwrap()
                .unwrap();
            if !matches!(event, Event::Networks(_)) {
                return event;
            }
        }
    }

    async fn up(&mut self) -> Link {
        loop {
            if let Event::Up(link) = self.next().await {
                return link;
            }
        }
    }

    async fn down(&mut self) -> Farewell {
        loop {
            if let Event::Down { farewell, .. } = self.next().await {
                return farewell;
            }
        }
    }

    async fn message(&mut self) -> Control {
        loop {
            if let Event::Message { message, .. } = self.next().await {
                return message;
            }
        }
    }

    /// Everything that happens until it has been quiet for a while.
    async fn settle(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(Some(event)) = timeout(Duration::from_secs(3), self.events.recv()).await {
            events.push(event);
        }
        events
    }
}

fn typing(tag: u8) -> Control {
    Control::Typing(ConversationId::from_bytes([tag; 16]))
}

/// Two identities, the one that dials first in front.
fn pair() -> (Identity, Identity) {
    let (a, b) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    if a.peer() < b.peer() { (a, b) } else { (b, a) }
}

#[tokio::test]
async fn two_people_meet_and_talk() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    a.learn(&b);
    let (to_b, to_a) = (a.up().await, b.up().await);
    assert_eq!((to_b.peer(), to_a.peer()), (b.id, a.id));
    to_b.send(&typing(1));
    to_a.send(&typing(2));
    assert_eq!(b.message().await, typing(1));
    assert_eq!(a.message().await, typing(2));
    assert!(to_b.quality().round_trip < Duration::from_millis(100));
}

#[tokio::test]
async fn two_clients_on_one_computer_use_different_ports() {
    let (first, second) = pair();
    let same = |config: &mut Config| config.port = 47_310;
    let (a, b) = (Person::with(&first, same), Person::with(&second, same));
    assert_ne!(a.mesh.port(), b.mesh.port());
}

#[tokio::test]
async fn the_higher_id_dials_when_the_lower_one_cannot() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    b.learn(&a);
    assert_eq!(a.up().await.peer(), b.id);
    assert_eq!(b.up().await.peer(), a.id);
}

#[tokio::test]
async fn simultaneous_dials_settle_on_one_connection() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    // Both sides dial several addresses that lead to the same person.
    a.learn(&b);
    b.learn(&a);
    a.mesh
        .learn(b.id, SocketAddr::from(([127, 0, 0, 2], b.mesh.port())));
    b.mesh
        .learn(a.id, SocketAddr::from(([127, 0, 0, 2], a.mesh.port())));
    let (seen_by_a, seen_by_b) = tokio::join!(a.settle(), b.settle());
    for events in [&seen_by_a, &seen_by_b] {
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Down { .. })),
            "{events:?}"
        );
    }
    let last = |events: Vec<Event>| {
        events
            .into_iter()
            .rev()
            .find_map(|event| match event {
                Event::Up(link) => Some(link),
                _ => None,
            })
            .unwrap()
    };
    last(seen_by_a).send(&typing(3));
    last(seen_by_b).send(&typing(4));
    assert_eq!(b.message().await, typing(3));
    assert_eq!(a.message().await, typing(4));
}

#[tokio::test]
async fn nobody_can_pretend_to_be_someone_else() {
    let (first, second) = pair();
    let mut a = Person::start(&first);
    let mut impostor = Person::start(&second);
    let expected = Identity::generate().unwrap().peer();
    a.mesh.learn(expected, impostor.address());
    let (seen_by_a, seen_by_impostor) = tokio::join!(a.settle(), impostor.settle());
    for events in [seen_by_a, seen_by_impostor] {
        assert!(
            !events.iter().any(|event| matches!(event, Event::Up(_))),
            "{events:?}"
        );
    }
}

#[tokio::test]
async fn blocked_people_stay_out() {
    let (first, second) = pair();
    let mut a = Person::start(&first);
    let mut b = Person::with(&second, |config| {
        config.blocked.insert(first.peer());
    });
    a.learn(&b);
    assert_eq!(a.up().await.peer(), b.id);
    assert_eq!(a.down().await, Farewell::Refused);
    assert!(
        !b.settle()
            .await
            .iter()
            .any(|event| matches!(event, Event::Up(_)))
    );
}

#[tokio::test]
async fn blocking_somebody_disconnects_them() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    a.learn(&b);
    a.up().await;
    b.up().await;
    b.mesh.configure(Config {
        blocked: [a.id].into(),
        ..Config::default()
    });
    assert_eq!(a.down().await, Farewell::Refused);
    assert_eq!(b.down().await, Farewell::Refused);
}

#[tokio::test]
async fn invisible_people_only_meet_acquaintances() {
    let (first, second) = pair();
    let stranger = Identity::generate().unwrap();
    let mut hidden = Person::with(&second, |config| {
        config.visible = false;
        config.known.insert(first.peer());
    });
    let mut friend = Person::start(&first);
    let outsider = Person::start(&stranger);
    outsider.learn(&hidden);
    friend.learn(&hidden);
    assert_eq!(friend.up().await.peer(), hidden.id);
    let met: Vec<PeerId> = hidden
        .settle()
        .await
        .into_iter()
        .filter_map(|event| match event {
            Event::Up(link) => Some(link.peer()),
            _ => None,
        })
        .collect();
    assert_eq!(met, [friend.id]);
}

#[tokio::test]
async fn people_who_come_back_are_met_again() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    a.learn(&b);
    a.up().await;
    b.up().await;
    b.mesh.quit().await;
    assert_eq!(a.down().await, Farewell::Left);

    let mut b = Person::start(&second);
    a.learn(&b);
    assert_eq!(a.up().await.peer(), b.id);
    assert_eq!(b.up().await.peer(), a.id);
}

#[tokio::test]
async fn a_crashed_client_replaces_its_old_connection() {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    a.learn(&b);
    let before = a.up().await;
    b.up().await;
    // The old connection is still open as far as `a` knows.
    let mut again = Person::start(&second);
    again.learn(&a);
    tokio::time::sleep(crate::mesh::SIMULTANEOUS).await;
    let after = a.up().await;
    assert_ne!(before.id(), after.id());
    again.up().await;
    after.send(&typing(5));
    assert_eq!(again.message().await, typing(5));
}
