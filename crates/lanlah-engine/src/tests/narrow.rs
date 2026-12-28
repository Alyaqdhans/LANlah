//! Somebody whose connection is too weak, or breaks off for a moment.

use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lanlah_wire::id::PeerId;

use super::{Client, PATIENCE, gather_by, meeting_point};
use crate::settings::{EncodedBy, Focus};
use crate::{
    Command, Event, Label, Makings, Passing, Scene, Scenery, Serving, Settings, Target, Viewer,
};

/// The longest that packets wait in front of the line. Others are dropped.
const QUEUE: Duration = Duration::from_millis(400);

/// A line to somebody that only carries so much. Nothing is in the way of their answers.
pub(super) struct Line {
    pub(super) port: u16,
    /// Bits per second. Without any, everything gets lost.
    rate: Arc<AtomicU32>,
    /// Packets that got lost because of that.
    lost: Arc<AtomicU32>,
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Line {
    /// A line to a port of this computer. Whoever sends something to its own port gets there.
    pub(super) fn to(port: u16, rate: u32) -> Self {
        let front = socket();
        let own = front.local_addr().unwrap().port();
        let rate = Arc::new(AtomicU32::new(rate));
        let lost = Arc::new(AtomicU32::new(0));
        let is_over = Arc::new(AtomicBool::new(false));
        let thread = {
            let (rate, lost) = (Arc::clone(&rate), Arc::clone(&lost));
            let is_over = Arc::clone(&is_over);
            thread::spawn(move || carry(&front, port, &rate, &lost, &is_over))
        };
        Self {
            port: own,
            rate,
            lost,
            is_over,
            thread: Some(thread),
        }
    }

    pub(super) fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Relaxed);
    }

    /// Lets the line break off until somebody has noticed that.
    pub(super) fn break_off(lines: &[Self], has_noticed: impl Fn() -> bool) {
        let start = Instant::now();
        for line in lines {
            line.set_rate(0);
            line.lost.store(0, Ordering::Relaxed);
        }
        while !has_noticed() {
            let lost = lines.iter().map(|line| line.lost.load(Ordering::Relaxed));
            let lost: Vec<_> = lost.collect();
            assert!(start.elapsed() < PATIENCE, "nobody notices: {lost:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

fn socket() -> UdpSocket {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

fn carry(front: &UdpSocket, port: u16, rate: &AtomicU32, lost: &AtomicU32, is_over: &AtomicBool) {
    let there = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    // Everybody who uses the line has a socket behind it, so that answers find their way.
    let mut backs: Vec<(SocketAddr, UdpSocket)> = Vec::new();
    let mut waiting: VecDeque<(Instant, usize, Vec<u8>)> = VecDeque::new();
    let mut free = Instant::now();
    let mut buffer = [0; 2048];
    // Nobody may be there at the moment, which some systems report here.
    let mut receive = |socket: &UdpSocket| loop {
        match socket.recv_from(&mut buffer) {
            Ok((size, from)) => return Some((buffer[..size].to_vec(), from)),
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            Err(_) => return None,
        }
    };
    while !is_over.load(Ordering::Relaxed) {
        let now = Instant::now();
        while let Some((data, from)) = receive(front) {
            let known = backs.iter().position(|(here, _)| *here == from);
            let place = known.unwrap_or_else(|| {
                backs.push((from, socket()));
                backs.len() - 1
            });
            free = free.max(now);
            let rate = rate.load(Ordering::Relaxed);
            if rate == 0 {
                lost.fetch_add(1, Ordering::Relaxed);
            } else if free - now < QUEUE {
                let bits = (data.len() + 28) as f64 * 8.0;
                free += Duration::from_secs_f64(bits / f64::from(rate));
                waiting.push_back((free, place, data));
            }
        }
        for (here, back) in &backs {
            while let Some((data, _)) = receive(back) {
                drop(front.send_to(&data, *here));
            }
        }
        while let Some((_, place, data)) = waiting.pop_front_if(|(time, ..)| *time <= now) {
            drop(backs[place].1.send_to(&data, there));
        }
        thread::sleep(Duration::from_millis(1));
    }
}

impl Client {
    /// Waits until somebody gets something from this client that `accept` is waiting for.
    fn serves(&mut self, other: &Self, seconds: u64, accept: impl Fn(&Serving) -> bool) -> Serving {
        let peer = other.me;
        self.wait_for(
            "somebody getting something else",
            seconds,
            |event| match event {
                Event::Servings(servings) => {
                    let mut servings = servings.into_iter();
                    let serving = servings.find(|(other, _)| *other == peer)?.1;
                    accept(&serving).then_some(serving)
                }
                _ => None,
            },
        )
    }
}

#[test]
fn a_weak_connection_gets_a_lighter_voice() {
    let (mut anna, mut bob) = (Client::new("Anna"), Client::new("Bob"));
    let line = Line::to(bob.port, 1_000_000);
    let chat = meeting_point(&mut anna, &mut bob, line.port);
    anna.send(Command::JoinVoice(chat));
    bob.voices(|voices| !voices.calls.is_empty());
    bob.send(Command::JoinVoice(chat));
    let serving = anna.serves(&bob, 20, |_| true);
    assert_eq!((serving.voice.bitrate, serving.is_lighter), (64_000, false));
    bob.hears_only(&["A"]);
    anna.hears_only(&["B"]);

    // Now there is no room for the good voice any more, but Bob goes on hearing it.
    line.set_rate(60_000);
    let serving = anna.serves(&bob, 20, |serving| serving.is_lighter);
    assert_eq!(serving.voice.bitrate, 24_000);
    assert_eq!(serving.voice.packet, Duration::from_millis(40));
    thread::sleep(Duration::from_secs(3));
    let heard = (0..15).filter(|_| {
        thread::sleep(Duration::from_millis(200));
        bob.hears_tone(super::tone("Anna")) > 0.6
    });
    // A computer that does many other things at once misses something now and then.
    let heard = heard.count();
    assert!(heard > 10, "{heard} of 15");

    // The good one comes back once there is room.
    line.set_rate(1_000_000);
    anna.serves(&bob, 40, |serving| !serving.is_lighter);
    bob.hears_only(&["A"]);

    // Whoever does not want that gets the same voice, no matter what.
    anna.settings.voice.adapts = false;
    anna.send(Command::Configure(Box::new(anna.settings.clone())));
    // One thing happens after the other.
    anna.post(chat, "from now on");
    anna.hears("from now on");
    line.set_rate(60_000);
    anna.send(Command::Mute(true));
    anna.send(Command::Mute(false));
    thread::sleep(Duration::from_secs(4));
    while let Ok(event) = anna.events.try_recv() {
        assert!(
            !matches!(event, Event::Servings(all) if all.iter().any(|(_, one)| one.is_lighter))
        );
    }
}

/// Bits per second that are enough for a show. If there were a lot more, so much would be on its
/// way at a time that nobody would notice for a while when the line breaks off.
pub(super) const WIDE: u32 = 5_000_000;
/// Something that needs so many bits that they pile up as soon as the line breaks off.
pub(super) const STORM: Target = Target::Scenery(Scene {
    seed: 0,
    label: Label::Number,
    has_storm: true,
});

/// Looks until there is a picture that is so many newer than the one that is there now. Returns
/// how many there were to see until then.
fn see(viewer: &Viewer, count: u32) -> u32 {
    let start = Instant::now();
    let number = || viewer.look().and_then(|picture| Scenery::read(&picture));
    let (mut first, mut last, mut seen) = (None, None, 0);
    loop {
        let now = number();
        if now > last {
            (last, seen) = (now, seen + 1);
        }
        first = first.or(now);
        if first
            .zip(now)
            .is_some_and(|(first, now)| now >= first + count)
        {
            return seen;
        }
        assert!(start.elapsed() < PATIENCE, "{:?}", viewer.figures());
        thread::sleep(Duration::from_millis(5));
    }
}

/// How often a show has begun anew or gone on from an older picture.
fn gaps(viewer: &Viewer) -> u32 {
    let figures = viewer.figures();
    figures.starts + figures.repairs
}

/// Anna shows something to Bob, who has this version and is reached over a line, and to Carol.
struct Party {
    line: Line,
    /// How Anna makes the pictures, and who gets them.
    makings: Makings,
    passing: Passing,
    bobs: Arc<Viewer>,
    carols: Arc<Viewer>,
    /// Everybody has to stay.
    people: [Client; 3],
}

impl Party {
    /// Lets the line to Bob break off until nobody believes any more that what was sent to him
    /// arrives.
    fn break_off(&self) {
        let has_noticed = gives_up(&self.makings, &self.passing, self.people[1].me);
        Line::break_off(std::slice::from_ref(&self.line), has_noticed);
    }

    /// The same, and then it works again.
    fn stumble(&self) {
        self.break_off();
        self.line.set_rate(WIDE);
        see(&self.bobs, 10);
    }
}

/// How often everybody has begun anew or gone on from an older picture, in all layers.
fn anew(makings: &Makings) -> Vec<(usize, u32, u32)> {
    let makings = makings.read().into_iter();
    makings
        .map(|making| (making.layer, making.starts, making.repairs))
        .collect()
}

/// Says whether nobody believes any more that somebody can be reached: from now on, something new
/// was made, or they get nothing else until that has left.
pub(super) fn gives_up(
    makings: &Makings,
    passing: &Passing,
    who: PeerId,
) -> impl Fn() -> bool + use<> {
    let before = anew(makings);
    let (makings, passing) = (makings.clone(), passing.clone());
    move || {
        let shares = passing.read().shares;
        let gets_something = shares.iter().any(|to| to.peer == who && to.bits > 0);
        anew(&makings) != before || !gets_something
    }
}

fn show(version: Option<&'static str>) -> Party {
    let change = |settings: &mut Settings| {
        // The processor always remembers some older pictures. These are small, because it is
        // slow while it runs tests.
        settings.show.encoded_by = EncodedBy::Processor;
        settings.show.focus = Focus::Motion;
        settings.show.height = 180;
        settings.show.rate = 20;
        settings.show.bitrate = 2;
        settings.show.sound = false;
        // Nobody looks at both all the time.
        settings.show.pause_unseen = false;
    };
    let bob = match version {
        Some(version) => Client::saying("Bob", version, change),
        None => Client::with("Bob", change),
    };
    let mut people = [
        Client::with("Anna", change),
        bob,
        Client::with("Carol", change),
    ];
    let line = Line::to(people[1].port, WIDE);
    let (anna, bob) = (people[0].me, people[1].me);
    gather_by(&mut people, |one, other| {
        ((one.me, other.me) == (anna, bob)).then_some(line.port)
    });
    people[0].send(Command::StartShow(STORM));
    let own = people[0].shows(|shows| shows.makings.is_some());
    let passing = own.passing[0].1.clone();
    let [bobs, carols] = [1, 2].map(|place| {
        people[place].shows(|shows| shows.others.len() == 1);
        people[place].watch(anna, 180)
    });
    see(&bobs, 30);
    see(&carols, 1);
    Party {
        line,
        makings: own.makings.unwrap(),
        passing,
        bobs,
        carols,
        people,
    }
}

#[test]
fn whoever_misses_something_goes_on_from_an_older_picture() {
    let party = show(None);
    let mut breaks = 0;
    while party.bobs.figures().repairs < 2 {
        breaks += 1;
        assert!(breaks < 12, "{:?}", party.bobs.figures());
        party.stumble();
    }
    println!("{breaks} breaks: {:?}", party.bobs.figures());

    // While nothing gets to Bob, Carol gets nothing that only he needs, apart from the first
    // time. Otherwise, there would be something twice a second.
    let before = gaps(&party.carols);
    party.break_off();
    thread::sleep(Duration::from_secs(3));
    let after = gaps(&party.carols);
    assert!(after <= before + 2, "{before}, then {after}");
    party.line.set_rate(WIDE);
    see(&party.bobs, 10);
}

#[test]
fn an_older_version_gets_new_starts() {
    let party = show(Some("0.6.0"));
    while party.bobs.figures().starts < 2 {
        party.stumble();
        let figures = party.bobs.figures();
        assert_eq!(figures.repairs, 0, "{figures:?}");
    }
}

#[test]
fn whoever_has_less_room_does_without_some_pictures() {
    let party = show(None);
    let [_, bob, carol] = party.people.each_ref().map(|one| one.me);
    let left_out = |peer| {
        let shares = party.passing.read().shares;
        let share = shares.into_iter().find(|share| share.peer == peer);
        share.map_or(0.0, |share| share.left_out)
    };
    let until = |is_so: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < PATIENCE, "{:?}", party.passing.read());
            thread::sleep(Duration::from_millis(50));
        }
    };
    // As soon as the line is known, there is room for nearly everything.
    until(&|| left_out(bob) < 0.12);
    // Then there is about half of what the show needs. A slow computer makes fewer pictures, and
    // then it is only too little at times.
    party.line.set_rate(1_000_000);
    until(&|| left_out(bob) > 0.15);
    println!("{:?} {:?}", party.passing.read(), party.makings.read());
    until(&|| left_out(carol) < 0.08);
    // He does not miss them, and gets everything else.
    see(&party.bobs, 20);
    let before = gaps(&party.bobs);
    let seen = see(&party.bobs, 60);
    let figures = party.bobs.figures();
    println!("{seen} of 60: {figures:?}, {before} gaps before");
    assert!(seen > 10, "{seen} of 60: {figures:?}");
    // Something may have got stuck on the smaller line.
    assert!(gaps(&party.bobs) <= before + 2, "{figures:?}");
}
