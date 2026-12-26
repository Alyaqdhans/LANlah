//! Meshes talking to each other over the loopback interface.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bytes::Bytes;
use lanlah_wire::control::Control;
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::identity::Identity;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::{Backlog, Config, Event, Farewell, Link, Mesh, Parcel, Traffic};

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

/// Two people who are connected.
async fn acquaintances() -> (Person, Link, Person, Link) {
    let (first, second) = pair();
    let (mut a, mut b) = (Person::start(&first), Person::start(&second));
    a.learn(&b);
    let (to_b, to_a) = (a.up().await, b.up().await);
    (a, to_b, b, to_a)
}

fn picture(number: u32, size: usize) -> Parcel {
    Parcel {
        label: Bytes::copy_from_slice(&number.to_le_bytes()),
        content: vec![number as u8; size].into(),
    }
}

async fn next_picture(link: &Link) -> (u32, usize) {
    let parcel = timeout(PATIENCE, link.receive_parcel())
        .await
        .unwrap()
        .unwrap();
    let number = u32::from_le_bytes(<[u8; 4]>::try_from(&parcel.label[..]).unwrap());
    assert!(parcel.content.iter().all(|byte| *byte == number as u8));
    (number, parcel.content.len())
}

#[tokio::test]
async fn pictures_arrive_complete_and_nothing_is_left() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    let size = |number: u32| (number as usize * 7919) % 90_000;
    for number in 0..200 {
        to_b.send_picture(1, picture(number, size(number)), number == 0);
    }
    assert!(to_b.backlog().bytes > 0);
    let mut arrived = Vec::new();
    for _ in 0..200 {
        let (number, length) = next_picture(&to_a).await;
        assert_eq!(length, size(number));
        arrived.push(number);
    }
    // Streams can overtake each other a little, but none may be far off.
    for (place, number) in arrived.iter().enumerate() {
        assert!(
            (place as i64 - i64::from(*number)).abs() < 20,
            "{arrived:?}"
        );
    }
    assert_eq!(to_b.backlog(), Backlog::default());
    assert!(to_b.rate() > 1e6, "{}", to_b.rate());
}

#[tokio::test]
async fn a_fresh_start_overtakes_what_is_outdated() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    for number in 0..40 {
        to_b.send_picture(1, picture(number, 4_000_000), false);
    }
    // Another lane has nothing to do with that.
    to_b.send_picture(2, picture(50, 1000), false);
    to_b.send_picture(1, picture(100, 1000), true);
    let mut arrived = Vec::new();
    while !(arrived.contains(&50) && arrived.contains(&100)) {
        arrived.push(next_picture(&to_a).await.0);
    }
    assert!(arrived.len() < 30, "{arrived:?}");
    assert!(!arrived.contains(&39));

    // Nothing is left of a lane that was cleared.
    for number in 0..40 {
        to_b.send_picture(1, picture(number, 4_000_000), false);
    }
    to_b.clear_pictures(1);
    to_b.send_picture(1, picture(101, 1000), false);
    while next_picture(&to_a).await.0 != 101 {}
    assert_eq!(to_b.backlog(), Backlog::default());
}

#[tokio::test]
async fn both_sides_write_down_what_happens() {
    let (mut a, to_b, _b, to_a) = acquaintances().await;
    for number in 0..5 {
        to_b.send_quickly(vec![1; 100].into());
        to_b.send_picture(1, picture(number, 50_000), number == 0);
        assert_eq!(next_picture(&to_a).await.0, number);
        assert_eq!(to_a.receive_quickly().await.unwrap().len(), 100);
    }
    to_a.send(&typing(7));
    assert_eq!(a.message().await, typing(7));
    let sum = |link: &Link| {
        let seconds = link.record().read().seconds;
        let up: Traffic = seconds.iter().map(|second| second.up).sum();
        let down: Traffic = seconds.iter().map(|second| second.down).sum();
        (up, down)
    };
    let (sent, received) = (sum(&to_b), sum(&to_a));
    assert_eq!((sent.0.sound, received.1.sound), (500, 500));
    assert_eq!(received.1.pictures, 250_000);
    // Labels are not worth counting on the other side.
    assert!((250_000..250_100).contains(&sent.0.pictures), "{sent:?}");
    assert!(sent.1.messages > 0 && received.0.messages > 0);
    let summary = to_b.record().read().summary(60);
    let now = summary.now.unwrap();
    assert!(
        now > Duration::ZERO && now < Duration::from_millis(100),
        "{now:?}"
    );
    assert!(summary.worst >= summary.best && summary.loss < 0.5);
}

#[tokio::test]
async fn messages_pass_pictures() {
    let (_a, to_b, mut b, _to_a) = acquaintances().await;
    for number in 0..60 {
        to_b.send_picture(1, picture(number, 4_000_000), false);
    }
    tokio::time::sleep(Duration::from_millis(30)).await;
    to_b.send(&typing(9));
    assert_eq!(b.message().await, typing(9));
    assert!(to_b.backlog().bytes > 0, "that was too easy");
}
