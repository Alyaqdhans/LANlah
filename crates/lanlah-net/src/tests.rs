//! Meshes talking to each other over the loopback interface.

mod detour;

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use bytes::Bytes;
use lanlah_wire::control::Control;
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::identity::Identity;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

use crate::{
    Backlog, Config, Event, Farewell, Hangup, Link, Mesh, Parcel, Probe, Reply, Traffic, measure,
};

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
async fn blocking_somebody_disconnects_them_for_as_long_as_it_lasts() {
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
    // As soon as that is over, they are together again.
    b.mesh.configure(Config::default());
    assert_eq!(a.up().await.peer(), b.id);
    assert_eq!(b.up().await.peer(), a.id);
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
        to_b.send_picture(
            1,
            picture(number, size(number)),
            Instant::now().into_std(),
            number == 0,
        );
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
        to_b.send_picture(
            1,
            picture(number, 4_000_000),
            Instant::now().into_std(),
            false,
        );
    }
    // Another lane has nothing to do with that.
    to_b.send_picture(2, picture(50, 1000), Instant::now().into_std(), false);
    to_b.send_picture(1, picture(100, 1000), Instant::now().into_std(), true);
    let mut arrived = Vec::new();
    while !(arrived.contains(&50) && arrived.contains(&100)) {
        arrived.push(next_picture(&to_a).await.0);
    }
    assert!(arrived.len() < 30, "{arrived:?}");
    assert!(!arrived.contains(&39));

    // Nothing is left of a lane that was cleared.
    for number in 0..40 {
        to_b.send_picture(
            1,
            picture(number, 4_000_000),
            Instant::now().into_std(),
            false,
        );
    }
    to_b.clear_pictures(1);
    to_b.send_picture(1, picture(101, 1000), Instant::now().into_std(), false);
    while next_picture(&to_a).await.0 != 101 {}
    assert_eq!(to_b.backlog(), Backlog::default());
}

#[tokio::test]
async fn whatever_has_begun_to_leave_arrives() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    // Both belong to the same picture.
    let begin = Instant::now().into_std();
    to_b.send_picture(1, picture(1, 4_000_000), begin, true);
    to_b.send_picture(1, picture(2, 50_000), begin, false);
    for number in 3..40 {
        to_b.send_picture(
            1,
            picture(number, 1_000_000),
            Instant::now().into_std(),
            false,
        );
    }
    to_b.send_picture(2, picture(40, 1000), Instant::now().into_std(), false);
    to_b.trim_pictures(1);
    to_b.send_picture(1, picture(41, 1000), Instant::now().into_std(), false);
    let mut arrived = Vec::new();
    while arrived.len() < 4 {
        arrived.push(next_picture(&to_a).await.0);
    }
    arrived.sort_unstable();
    assert_eq!(arrived, [1, 2, 40, 41]);
    assert_eq!(to_b.backlog(), Backlog::default());
}

#[tokio::test]
async fn both_sides_write_down_what_happens() {
    let (mut a, to_b, _b, to_a) = acquaintances().await;
    for number in 0..5 {
        to_b.send_quickly(vec![1; 100].into());
        to_b.send_picture(
            1,
            picture(number, 50_000),
            Instant::now().into_std(),
            number == 0,
        );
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
        to_b.send_picture(
            1,
            picture(number, 4_000_000),
            Instant::now().into_std(),
            false,
        );
    }
    tokio::time::sleep(Duration::from_millis(30)).await;
    to_b.send(&typing(9));
    assert_eq!(b.message().await, typing(9));
    assert!(to_b.backlog().bytes > 0, "that was too easy");
}

/// Answers every question with as many bytes as it says, in pieces.
fn be_helpful(link: Link) {
    tokio::spawn(async move {
        while let Some(question) = link.receive_question().await {
            tokio::spawn(async move {
                let (content, mut answer) = question.read().await?;
                let size = u32::from_le_bytes(content[..4].try_into().unwrap()) as usize;
                if size < 100_000 {
                    answer = answer.ahead();
                }
                for piece in vec![content[0]; size].chunks(250_000) {
                    answer.send(Bytes::copy_from_slice(piece)).await?;
                }
                answer.finish();
                Ok::<_, Hangup>(())
            });
        }
    });
}

/// What is sent to several people leaves at one pace, and voices do not have to wait for it.
#[tokio::test]
async fn everybody_shares_a_line() {
    let (first, second) = pair();
    let third = Identity::generate().unwrap();
    let mut a = Person::start(&first);
    let mut others = [Person::start(&second), Person::start(&third)];
    let mut links = Vec::new();
    for other in &mut others {
        a.learn(other);
        links.push((a.up().await, other.up().await));
    }
    a.mesh.line().set_limit(Some(1e6));
    let start = Instant::now();
    for number in 1..=10 {
        for (link, _) in &links {
            let parcel = Parcel {
                label: Bytes::copy_from_slice(&[number]),
                content: vec![number; 50_000].into(),
            };
            link.send_picture(1, parcel, Instant::now().into_std(), false);
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut readers = JoinSet::new();
    for (_, link) in &links {
        let link = link.clone();
        readers.spawn(async move {
            for _ in 0..10 {
                timeout(PATIENCE, link.receive_parcel())
                    .await
                    .unwrap()
                    .unwrap();
            }
            start.elapsed().as_secs_f64()
        });
    }
    // A voice does not have to wait for a second.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sent = Instant::now();
    links[0].0.send_quickly(Bytes::from_static(b"a word"));
    let word = timeout(PATIENCE, links[0].1.receive_quickly()).await;
    assert_eq!(word.unwrap().unwrap(), Bytes::from_static(b"a word"));
    assert!(
        sent.elapsed() < Duration::from_millis(100),
        "{:?}",
        sent.elapsed()
    );
    let times = readers.join_all().await;
    // A million bytes, and what is written around them. A computer that does many other things
    // takes longer.
    assert!(
        times.iter().all(|time| *time > 0.85 && *time < 5.0),
        "{times:?}"
    );
    // Nobody has the line for themselves: what is older goes first.
    assert!((times[0] - times[1]).abs() < 0.3, "{times:?}");
}

/// Files to several people share it as well, and everybody has a turn.
#[tokio::test]
async fn files_share_a_line() {
    let (first, second) = pair();
    let third = Identity::generate().unwrap();
    let mut a = Person::start(&first);
    let mut others = [Person::start(&second), Person::start(&third)];
    let mut links = Vec::new();
    for other in &mut others {
        a.learn(other);
        be_helpful(a.up().await);
        links.push(other.up().await);
    }
    a.mesh.line().set_limit(Some(1e6));
    let start = Instant::now();
    let mut readers = JoinSet::new();
    for link in links {
        readers.spawn(async move {
            assert_eq!(read(ask(&link, 400_000).await).await, 400_000);
            start.elapsed().as_secs_f64()
        });
    }
    let times = readers.join_all().await;
    assert!(
        times.iter().all(|time| *time > 0.6 && *time < 2.0),
        "{times:?}"
    );
}

#[tokio::test]
async fn a_line_is_measured() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    assert!(to_b.is_near());
    let rate = timeout(PATIENCE, measure(&[to_b], Probe::default())).await;
    let rate = rate.unwrap().expect("somebody is there");
    // That is as fast as this computer, which has other things to do.
    assert!(rate > 1e6, "{rate}");
    // Nothing of that looks like a picture.
    let parcel = timeout(Duration::from_millis(100), to_a.receive_parcel());
    assert_eq!(parcel.await.ok(), None);
}

async fn ask(link: &Link, size: u32) -> Reply {
    let question = Bytes::copy_from_slice(&size.to_le_bytes());
    link.ask(question).await.unwrap()
}

async fn read(mut reply: Reply) -> usize {
    let mut size = 0;
    while let Some(piece) = timeout(PATIENCE, reply.next(64 * 1024))
        .await
        .unwrap()
        .unwrap()
    {
        size += piece.len();
    }
    size
}

#[tokio::test]
async fn questions_are_answered_completely() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    be_helpful(to_a);
    for size in [0, 1, 1200, 250_000, 3_000_001] {
        assert_eq!(read(ask(&to_b, size).await).await, size as usize);
    }
    // Many at once.
    let mut replies = Vec::new();
    for size in 0..100 {
        let (link, size) = (to_b.clone(), size * 1000);
        replies.push(tokio::spawn(async move {
            assert_eq!(read(ask(&link, size).await).await, size as usize);
        }));
    }
    for reply in replies {
        reply.await.unwrap();
    }
}

#[tokio::test]
async fn pictures_and_short_answers_pass_long_ones() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    be_helpful(to_a.clone());
    let mut long = ask(&to_b, 400_000_000).await;
    assert!(long.next(1).await.unwrap().is_some());
    // Something is always on its way, so there is no pause to use.
    let long = tokio::spawn(read(long));
    let began = std::time::Instant::now();
    assert_eq!(read(ask(&to_b, 50_000).await).await, 50_000);
    to_a.send_picture(1, picture(1, 100_000), Instant::now().into_std(), true);
    assert_eq!(next_picture(&to_b).await, (1, 100_000));
    assert!(!long.is_finished(), "that was too easy");
    let passed = began.elapsed();
    assert!(passed < Duration::from_secs(1), "{passed:?}");
}

/// Reads until nothing comes any more.
async fn end(mut reply: Reply) -> Result<Option<Bytes>, Hangup> {
    loop {
        match reply.next(1024).await {
            Ok(Some(_)) => {}
            end => return end,
        }
    }
}

#[tokio::test]
async fn whoever_asks_notices_when_the_answer_is_incomplete() {
    let (mut a, to_b, _b, to_a) = acquaintances().await;
    tokio::spawn(async move {
        // Too long, given up at once, given up in the middle.
        assert_eq!(
            to_a.receive_question().await.unwrap().read().await.err(),
            Some(Hangup)
        );
        let question = to_a.receive_question().await.unwrap();
        drop(question.read().await.unwrap());
        let question = to_a.receive_question().await.unwrap();
        let (_, mut answer) = question.read().await.unwrap();
        answer.send(vec![7; 5000].into()).await.unwrap();
        drop(answer);
        // Nobody waits for this one any more.
        let question = to_a.receive_question().await.unwrap();
        let (_, mut answer) = question.read().await.unwrap();
        while answer.send(vec![7; 5000].into()).await.is_ok() {}
        to_a.send(&typing(6));
    });
    let long = to_b.ask(vec![1; 5000].into()).await.unwrap();
    assert_eq!(end(long).await, Err(Hangup));
    for _ in 0..2 {
        assert_eq!(end(ask(&to_b, 1).await).await, Err(Hangup));
    }
    let mut unwanted = ask(&to_b, 1).await;
    assert!(unwanted.next(10).await.unwrap().is_some());
    drop(unwanted);
    assert_eq!(a.message().await, typing(6));
}

/// `cargo test --profile fast -p lanlah-net speed -- --ignored --show-output`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "says how fast this computer is"]
async fn speed_of_a_long_answer() {
    let (_a, to_b, _b, to_a) = acquaintances().await;
    be_helpful(to_a.clone());
    for size in [100_000_000, 2_000_000_000] {
        let began = std::time::Instant::now();
        assert_eq!(read(ask(&to_b, size).await).await, size as usize);
        let seconds = began.elapsed().as_secs_f64();
        println!(
            "{:.0} MB/s, {:?}, limit {:.0} MB/s",
            f64::from(size) / seconds / 1e6,
            to_a.quality(),
            to_a.rate() / 1e6
        );
    }
}
