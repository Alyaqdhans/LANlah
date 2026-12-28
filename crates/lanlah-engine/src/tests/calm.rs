//! Shows that are held back, so that they are clear.

use super::*;
use crate::settings::Style;

/// Waits until something is so.
fn until(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < PATIENCE, "{what} never happens");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How long ago the picture was made that somebody sees.
fn age(viewer: &Viewer) -> Duration {
    let start = Instant::now();
    loop {
        if let Some(time) = viewer.look().and_then(|picture| Scenery::read(&picture)) {
            return Duration::from_millis(Scenery::since(time).into());
        }
        assert!(start.elapsed() < PATIENCE, "{:?}", viewer.figures());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn everybody_decides_whether_a_show_is_quick_or_clear() {
    // Nobody looks at the pictures all the time.
    let change = |settings: &mut Settings| settings.show.pause_unseen = false;
    let mut people = ["Anna", "Bob", "Carol"].map(|name| Client::with(name, change));
    gather(&mut people);
    let [mut anna, mut bob, mut carol] = people;
    let friend = anna.me;
    let prefer = |show_style| {
        let preferences = PeerPreferences {
            show_style,
            ..PeerPreferences::default()
        };
        Command::SetPreferences(friend, preferences)
    };
    carol.send(prefer(Some(Style::Clear)));
    let scene = Scene {
        seed: 0,
        label: Label::Time,
        has_storm: false,
    };
    anna.send(Command::StartShow(Target::Scenery(scene)));
    let passing = anna.shows(|shows| shows.own.is_some()).passing;
    let passing = passing[0].1.clone();
    let [quick, clear] = [&mut bob, &mut carol].map(|one| {
        one.shows(|shows| shows.others.len() == 1);
        one.watch(friend, 180)
    });
    // Carol sees the first picture at once, and all others about a second later.
    until("Carol waits", || {
        clear.figures().hold >= Duration::from_secs(1) && age(&clear) > Duration::from_millis(800)
    });
    // Everybody talks all the time, so Bob sees it at once.
    std::thread::sleep(Duration::from_secs(1));
    assert!(quick.figures().hold <= Duration::from_millis(150));
    let ages = (0..20).map(|_| {
        std::thread::sleep(Duration::from_millis(20));
        age(&quick)
    });
    assert!(ages.min().unwrap() < Duration::from_millis(500));

    // Anna knows that she has more time for Carol, and her voice waits for the pictures.
    let hold = |who: PeerId| {
        let shares = passing.read().shares.into_iter();
        let mut shares = shares.filter(|share| share.peer == who);
        shares.next().map(|share| share.hold)
    };
    until("Anna hears of it", || {
        hold(carol.me) >= Some(Duration::from_secs(1))
    });
    assert_eq!(hold(bob.me), Some(Duration::ZERO));
    carol.wait("a voice that waits", |event| match event {
        Event::Receptions(all) => all
            .iter()
            .any(|(who, one)| *who == friend && one.buffer > Duration::from_millis(500))
            .then_some(()),
        _ => None,
    });

    // Anna would like everybody to see it at once. As long as Carol wants something else, that
    // does not concern her.
    anna.settings.show.style = Style::Quick;
    anna.send(Command::Configure(Box::new(anna.settings.clone())));
    let wish = [(friend, Style::Quick)];
    carol.shows(|shows| shows.styles == wish);
    std::thread::sleep(Duration::from_millis(500));
    assert!(clear.figures().hold >= Duration::from_secs(1));
    carol.send(prefer(None));
    until("Carol sees it at once", || clear.figures().hold.is_zero());
    until("Anna hears of that as well", || {
        hold(carol.me) == Some(Duration::ZERO)
    });
}
