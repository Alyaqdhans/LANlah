//! People who hand a show to each other, because the line of whoever shows it is not enough.

use std::sync::Arc;
use std::time::{Duration, Instant};

use lanlah_video::Viewer;
use lanlah_wire::id::PeerId;

use super::narrow::{Line, STORM, WIDE, gives_up};
use super::{Client, PATIENCE, gather, gather_by, next_picture};
use crate::settings::{EncodedBy, Focus};
use crate::{Command, Flow, Passing, Scenery, Settings, Size};

/// Small pictures, because the computer is slow while it runs tests.
const SIZE: Size = Size::new(320, 180);

/// Nobody can send much, and everybody notices, although all of them are on the same computer.
fn weak(settings: &mut Settings) {
    settings.network.upload = 2;
    settings.show.bitrate = 1;
    settings.show.height = SIZE.height as u16;
    settings.show.rate = 20;
    settings.show.sound = false;
    // Nobody looks at all of them all the time.
    settings.show.pause_unseen = false;
}

/// Waits until a show gets around in a certain way.
fn wait(passing: &Passing, what: &str, accept: impl Fn(&Flow) -> bool) -> Flow {
    let start = Instant::now();
    loop {
        let flow = passing.read();
        if accept(&flow) {
            return flow;
        }
        assert!(start.elapsed() < PATIENCE, "{what}: {flow:#?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The longest time for which each of them sees nothing new while so much time passes.
fn breaks<const COUNT: usize>(viewers: [&Viewer; COUNT], time: Duration) -> [Duration; COUNT] {
    let start = Instant::now();
    let mut seen = [(0, start, Duration::ZERO); COUNT];
    while start.elapsed() < time {
        for (viewer, (number, since, longest)) in viewers.iter().zip(&mut seen) {
            let picture = viewer.look();
            let new = picture.and_then(|picture| Scenery::read(&picture));
            if let Some(new) = new.filter(|new| new > number) {
                *longest = since.elapsed().max(*longest);
                (*number, *since) = (new, Instant::now());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    seen.map(|(_, since, longest)| since.elapsed().max(longest))
}

/// Megabits per second that somebody hands on.
fn handed(flow: &Flow, peer: PeerId) -> f64 {
    let mut shares = flow.shares.iter();
    let share = shares.find(|share| share.peer == peer);
    share.map_or(0.0, |share| share.handed as f64 * 1e-6)
}

impl Client {
    /// Watches somebody and returns who has the pictures, and how they get here.
    fn look_at(&mut self, peer: PeerId) -> (Arc<Viewer>, Passing) {
        self.send(Command::WatchShow(peer, SIZE));
        let shows = self.shows(|shows| shows.watched.iter().any(|(who, _)| *who == peer));
        let mut watched = shows.watched.into_iter();
        let viewer = watched.find(|(who, _)| *who == peer).unwrap().1;
        let mut passing = shows.passing.into_iter();
        (viewer, passing.find(|(who, _)| *who == peer).unwrap().1)
    }
}

#[test]
fn whoever_watches_hands_it_on() {
    let mut people = [
        Client::with("Anna", weak),
        Client::with("Bob", weak),
        Client::with("Carol", weak),
        // Dan wants to keep his line for himself, and Emma has an old version.
        Client::with("Dan", |settings| {
            weak(settings);
            settings.show.hand_on = false;
        }),
        Client::saying("Emma", "0.6.0", weak),
    ];
    gather(&mut people);
    let [mut anna, mut bob, mut carol, mut dan, mut emma] = people;
    // A calm scene soon needs so little that there is hardly anything to hand on.
    anna.send(Command::StartShow(STORM));
    let shows = anna.shows(|shows| shows.makings.is_some());
    let (makings, own) = (shows.makings.unwrap(), shows.passing[0].1.clone());
    for one in [&mut bob, &mut carol, &mut dan, &mut emma] {
        let peer = anna.me;
        one.shows(|shows| shows.others.iter().any(|(who, _)| *who == peer));
    }
    let watching = [&mut bob, &mut carol, &mut dan, &mut emma].map(|one| one.look_at(anna.me));
    for (viewer, _) in &watching {
        next_picture(viewer, SIZE.height, 0);
    }

    // Bob gets pieces from Anna and from Carol, and hands his own ones on.
    let hands = |flow: &Flow, one: &Client| handed(flow, one.me) > 0.05;
    let flow = wait(&watching[0].1, "Bob helps", |flow| {
        flow.shares.len() == 3 && hands(flow, &bob)
    });
    assert!(flow.is_shared && flow.line.is_some(), "{flow:#?}");
    // After a moment, the two of them have enough for Dan. Then Anna does not have to give him
    // anything.
    let flow = wait(&watching[2].1, "Dan gets pieces", |flow| {
        let helps = |one: PeerId| one == bob.me || one == carol.me;
        flow.is_shared && flow.shares.len() == 2 && flow.shares.iter().all(|one| helps(one.peer))
    });
    assert!(!hands(&flow, &dan), "{flow:#?}");
    let flow = watching[3].1.read();
    assert!(!flow.is_shared && flow.shares.len() == 1, "{flow:#?}");
    // Emma gets everything from Anna, who does not have to send as much to the others.
    let bits = |flow: &Flow, one: &Client| {
        let mut shares = flow.shares.iter();
        let share = shares.find(|share| share.peer == one.me);
        share.map_or(0, |share| share.bits)
    };
    wait(&own, "Anna has help", |flow| {
        let has_help = hands(flow, &bob) && hands(flow, &carol) && !hands(flow, &dan);
        has_help && bits(flow, &emma) > 2 * bits(flow, &dan)
    });

    // Everybody sees it without a break, at least if the computer has enough time to make all
    // of the pictures.
    let makes_all = || makings.read().iter().all(|making| making.rate > 18.0);
    let is_quick = makes_all();
    let viewers = watching.each_ref().map(|(viewer, _)| &**viewer);
    let breaks = breaks(viewers, Duration::from_secs(3));
    let is_quick = is_quick && makes_all();
    println!("{breaks:?}, {is_quick}");
    let longest = breaks.iter().max().unwrap();
    assert!(!is_quick || *longest < Duration::from_secs(1), "{breaks:?}");
    for viewer in viewers {
        let number = next_picture(viewer, SIZE.height, 0);
        next_picture(viewer, SIZE.height, number + 30);
    }

    // Carol goes, and the rest goes on.
    carol.send(Command::LeaveShow(anna.me));
    wait(&own, "Carol is gone", |flow| {
        flow.shares.iter().all(|share| share.peer != carol.me)
    });
    let before = next_picture(&watching[0].0, SIZE.height, 0);
    next_picture(&watching[0].0, SIZE.height, before + 30);
    next_picture(&watching[2].0, SIZE.height, before + 30);

    // With a line that is enough for everybody, nobody has to help any more.
    anna.settings.network.upload = 100;
    anna.send(Command::Configure(Box::new(anna.settings.clone())));
    wait(&watching[2].1, "nobody helps", |flow| !flow.is_shared);
    let before = next_picture(&watching[0].0, SIZE.height, 0);
    next_picture(&watching[0].0, SIZE.height, before + 30);
}

#[test]
fn whoever_misses_pieces_goes_on_from_an_older_picture() {
    let change = |settings: &mut Settings| {
        weak(settings);
        // The processor always remembers some older pictures.
        settings.show.encoded_by = EncodedBy::Processor;
        settings.show.focus = Focus::Motion;
    };
    let mut people = ["Anna", "Carol", "Dan", "Bob"].map(|name| Client::with(name, change));
    // Whatever goes to Bob takes a line of its own.
    let bob = people[3].port;
    let lines = [0, 1, 2].map(|_| Line::to(bob, WIDE));
    let names = people.each_ref().map(|one| one.me);
    gather_by(&mut people, |one, other| {
        let place = names.iter().position(|name| *name == one.me).unwrap();
        (other.port == bob).then(|| lines[place].port)
    });
    let [mut anna, mut carol, mut dan, mut bob] = people;
    anna.send(Command::StartShow(STORM));
    let own = anna.shows(|shows| shows.makings.is_some());
    let (makings, given) = (own.makings.unwrap(), own.passing[0].1.clone());
    let watching = [&mut carol, &mut dan, &mut bob].map(|one| {
        one.shows(|shows| shows.others.len() == 1);
        one.look_at(anna.me)
    });
    let (viewer, passing) = &watching[2];
    next_picture(viewer, SIZE.height, 0);
    let is_shared = |flow: &Flow| flow.is_shared && flow.shares.len() >= 3;
    wait(passing, "Bob gets pieces", is_shared);

    let mut breaks = 0;
    while viewer.figures().repairs == 0 {
        breaks += 1;
        assert!(breaks < 16, "{:?}", viewer.figures());
        // They break off until nobody believes any more that something gets to him.
        Line::break_off(&lines, gives_up(&makings, &given, bob.me));
        for line in &lines {
            line.set_rate(WIDE);
        }
        let number = next_picture(viewer, SIZE.height, 0);
        next_picture(viewer, SIZE.height, number + 30);
    }
    println!("{breaks} breaks: {:?}", viewer.figures());
    // He still gets them in pieces, and the others have seen everything.
    wait(passing, "Bob gets pieces again", is_shared);
    for (viewer, _) in &watching[..2] {
        let number = next_picture(viewer, SIZE.height, 0);
        next_picture(viewer, SIZE.height, number + 30);
    }
}
