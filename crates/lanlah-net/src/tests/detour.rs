//! People who only reach each other through somebody who is connected to both.

use super::*;
use crate::NetworkKind;

/// Hands on what arrives on a connection, as the engine does while it listens to voices.
fn listen(link: &Link) {
    let link = link.clone();
    tokio::spawn(async move { while link.receive_quickly().await.is_some() {} });
}

/// Two people who are connected to the same third one, but not to each other.
async fn apart() -> (Person, Person, Person) {
    let (first, last) = pair();
    let middle = Identity::generate().unwrap();
    let (mut a, mut b, mut c) = (
        Person::start(&first),
        Person::start(&middle),
        Person::start(&last),
    );
    for other in [&mut a, &mut c] {
        other.learn(&b);
        listen(&other.up().await);
        listen(&b.up().await);
    }
    (a, b, c)
}

/// Lets them reach each other.
async fn join(a: &mut Person, b: &Person, c: &mut Person) -> (Link, Link) {
    drop(b.mesh.bridge(a.id, c.id));
    a.mesh.detour(c.id, b.id, true);
    c.mesh.detour(a.id, b.id, true);
    let (to_c, to_a) = (a.up().await, c.up().await);
    assert_eq!((to_c.peer(), to_a.peer()), (c.id, a.id));
    for link in [&to_c, &to_a] {
        assert_eq!(link.through(), Some(b.id));
        assert_eq!(link.kind(), NetworkKind::Detour);
    }
    (to_c, to_a)
}

#[tokio::test]
async fn somebody_in_the_middle_connects_two_people() {
    let (mut a, b, mut c) = apart().await;
    let (to_c, to_a) = join(&mut a, &b, &mut c).await;
    to_c.send(&typing(1));
    to_a.send(&typing(2));
    assert_eq!(c.message().await, typing(1));
    assert_eq!(a.message().await, typing(2));
    // A voice, and something that is larger than any packet.
    to_c.send_quickly(Bytes::from_static(b"\x01a word"));
    let word = timeout(PATIENCE, to_a.receive_quickly()).await.unwrap();
    assert_eq!(word.as_deref(), Some(&b"\x01a word"[..]));
    let size = 3_000_000;
    to_c.send_picture(1, picture(7, size), Instant::now().into_std(), true);
    listen(&to_c);
    listen(&to_a);
    assert_eq!(next_picture(&to_a).await, (7, size));
    // Whoever is in the middle sees how much it was, and nothing else.
    let passed = b.mesh.bridge(a.id, c.id).read();
    let passed: u64 = passed.seconds.iter().map(|one| one.up.passed).sum();
    assert!(passed > size as u64, "{passed}");
}

#[tokio::test]
async fn nobody_hands_anything_on_without_agreeing() {
    let (mut a, b, mut c) = apart().await;
    a.mesh.detour(c.id, b.id, true);
    c.mesh.detour(a.id, b.id, true);
    assert!(a.settle().await.is_empty());
    // As soon as they agree, it works, and it ends when they do not agree any more.
    drop(b.mesh.bridge(a.id, c.id));
    a.mesh.detour(c.id, b.id, false);
    let (to_c, _to_a) = join(&mut a, &b, &mut c).await;
    b.mesh.unbridge(a.id, c.id);
    a.mesh.detour(c.id, b.id, false);
    assert_eq!(a.down().await, Farewell::Broken);
    assert!(matches!(to_c.quality().sent, 1..));
}

#[tokio::test]
async fn whoever_is_behind_somebody_goes_with_them() {
    let (mut a, b, mut c) = apart().await;
    join(&mut a, &b, &mut c).await;
    b.mesh.quit().await;
    // The one in the middle, and the one behind them.
    let mut gone = Vec::new();
    while gone.len() < 2 {
        if let Event::Down { peer, .. } = a.next().await {
            gone.push(peer);
        }
    }
    assert!(gone.contains(&c.id));
}

#[tokio::test]
async fn a_direct_way_is_better() {
    let (mut a, b, mut c) = apart().await;
    let (to_c, to_a) = join(&mut a, &b, &mut c).await;
    assert!(to_c.through().is_some() && to_a.through().is_some());
    a.learn(&c);
    let (direct, back) = (a.up().await, c.up().await);
    assert_eq!((direct.peer(), direct.through()), (c.id, None));
    assert_eq!((back.peer(), back.through()), (a.id, None));
    direct.send(&typing(3));
    assert_eq!(c.message().await, typing(3));
    // Nobody hears of an end in between.
    let is_down = |event: &Event| matches!(event, Event::Down { .. });
    assert!(!a.settle().await.iter().any(is_down));
}

#[tokio::test]
async fn a_limit_holds_for_what_is_handed_on() {
    let (mut a, b, mut c) = apart().await;
    b.mesh.set_bridge_limit(Some(500_000.0));
    let (to_c, to_a) = join(&mut a, &b, &mut c).await;
    listen(&to_c);
    listen(&to_a);
    let begun = Instant::now();
    to_c.send_picture(1, picture(1, 1_000_000), begun.into_std(), true);
    assert_eq!(next_picture(&to_a).await, (1, 1_000_000));
    // A busy computer takes longer, but nothing makes it faster.
    let took = begun.elapsed().as_secs_f64();
    assert!(took > 1.7, "{took:.2} s");
}
