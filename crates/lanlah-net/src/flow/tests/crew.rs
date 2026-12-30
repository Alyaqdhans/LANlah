//! What becomes of a stream when those who watch hand it to each other.
//!
//! Everybody talks to everybody at the same time, and what they see counts, in the right order.

use std::time::Duration;

use super::super::sim::{Kind, Line, Load, Net, Seen, Style};
use super::SETTLE;

/// Megabits per second that a stream should have, and how many are good for everybody who watches.
const MOST: f64 = 12.5;
const GOOD: f64 = 9.0;
/// The lines up and down of a home that can send 20 Mbit/s and receive 50. It takes 16 ms from
/// one to another.
const HOME: (Line, Line) = home(20.0);

const fn home(up: f64) -> (Line, Line) {
    (Line::new(up, 200, 8000), Line::new(50.0, 100, 8000))
}

/// Several people, the first of whom shows something to all the others.
struct Party {
    net: Net,
    /// The lines up and down.
    lines: Vec<(usize, usize)>,
    voices: Vec<usize>,
}

/// How a stream went.
#[derive(Clone, Copy, Debug)]
struct Outcome {
    /// Megabits per second.
    bits: f64,
    /// The worst of everybody who watches.
    seen: Seen,
    /// Milliseconds that 99 % of all pieces of voices needed at most.
    voice: f64,
    /// Megabits per second that whoever shows it sends, and the others at most.
    own: f64,
    others: f64,
}

impl Party {
    fn new(lines: &[(Line, Line)]) -> Self {
        let mut net = Net::new();
        let lines = lines.iter().map(|(up, down)| {
            let (up, down) = (net.line(*up), net.line(*down));
            net.host(up, down, Style::Steady);
            (up, down)
        });
        let lines: Vec<_> = lines.collect();
        let ways = net.meet(lines.len());
        let voices = net.say(&ways, Load::Voice);
        net.run(Duration::from_secs(1));
        Self { net, lines, voices }
    }

    /// The first one shows something to all the others. How that goes is found out for so many
    /// seconds.
    fn show(&mut self, title: &str, kind: Kind, seconds: u64) -> Outcome {
        let viewers: Vec<_> = (1..self.lines.len()).map(|host| (host, kind)).collect();
        self.net.share(0, &viewers, MOST);
        self.watch(title, seconds)
    }

    /// Lets everything settle, and finds out how it goes for so many seconds.
    fn watch(&mut self, title: &str, seconds: u64) -> Outcome {
        self.net.run(SETTLE);
        self.look(title, seconds)
    }

    /// Finds out how it goes from now on.
    fn look(&mut self, title: &str, seconds: u64) -> Outcome {
        self.net.forget();
        self.net.run(Duration::from_secs(seconds));
        let seen = self.net.seen(0);
        let worst = |what: fn(&Seen) -> f64| seen.iter().map(what).fold(0.0, f64::max);
        let voices = self.voices.iter().map(|voice| self.net.flow(*voice));
        let voices = voices.filter(|voice| !voice.delays.is_empty());
        let sent = |lines: &(usize, usize)| self.net.carried(lines.0);
        let outcome = Outcome {
            bits: self.net.bits(0),
            seen: Seen {
                usual: worst(|seen| seen.usual),
                late: worst(|seen| seen.late),
                still: worst(|seen| seen.still),
                rate: 60.0 - worst(|seen| 60.0 - seen.rate),
            },
            voice: voices.map(super::Flow::late).fold(0.0, f64::max),
            own: sent(&self.lines[0]),
            others: self.lines[1..].iter().map(sent).fold(0.0, f64::max),
        };
        let (repaired, restarts) = self.net.trouble(0);
        println!(
            "  {title:<42} {:5.1} Mbit/s, {:4.1} pictures, late {:4.0} {:4.0}, still {:4.0}, \
             voices {:3.0} ms, sent {:4.1} and {:4.1} Mbit/s, {repaired} repaired, {restarts} fresh",
            outcome.bits,
            outcome.seen.rate,
            outcome.seen.usual,
            outcome.seen.late,
            outcome.seen.still,
            outcome.voice,
            outcome.own,
            outcome.others,
        );
        outcome
    }
}

/// How it goes when everything goes straight to everybody, and when they hand it to each other.
fn compare(title: &str, lines: &[(Line, Line)]) -> [Outcome; 2] {
    [(Kind::Old, "straight"), (Kind::Hands, "handed on")].map(|(kind, way)| {
        let title = format!("{title}, {way}");
        Party::new(lines).show(&title, kind, 6)
    })
}

/// It has to be so many times as good, with pictures and voices that are not too late. Now and then,
/// it goes well without help, so [`GOOD`] is always enough.
fn check([straight, handed]: [Outcome; 2], times: f64, late: f64, voice: f64) {
    assert!(
        handed.bits > (times * straight.bits).min(GOOD),
        "{straight:?} {handed:?}"
    );
    assert!(
        handed.seen.usual < late && handed.voice < voice,
        "{handed:?}"
    );
    assert!(handed.seen.rate > 50.0, "{handed:?}");
}

#[test]
fn everybody_gets_more_when_they_hand_it_on() {
    println!();
    for (count, times) in [(2, 1.3), (4, 1.6), (6, 2.2), (10, 4.0)] {
        let title = format!("{count} homes with 20 Mbit/s");
        check(compare(&title, &vec![HOME; count + 1]), times, 150.0, 60.0);
    }
}

#[test]
fn it_does_not_matter_that_people_differ() {
    println!();
    let homes = |ups: &[f64]| ups.iter().map(|up| home(*up)).collect::<Vec<_>>();
    // Whoever shows it comes first.
    let some = homes(&[15.0, 30.0, 8.0, 12.0, 25.0, 6.0]);
    check(compare("5 that differ", &some), 1.8, 150.0, 60.0);
    let weak = homes(&[20.0, 20.0, 5.0, 50.0, 10.0, 2.0, 20.0]);
    check(compare("6 that differ a lot", &weak), 1.6, 150.0, 70.0);
    let strong = homes(&[10.0, 100.0, 100.0, 3.0, 3.0, 3.0, 3.0]);
    check(compare("6, two of them strong", &strong), 2.5, 150.0, 70.0);
}

#[test]
fn twenty_people_watch() {
    println!();
    let mut party = Party::new(&[HOME; 21]);
    let straight = party.show("20 homes, straight", Kind::Old, 3);
    let mut party = Party::new(&[HOME; 21]);
    let handed = party.show("20 homes, handed on", Kind::Hands, 3);
    check([straight, handed], 6.0, 250.0, 70.0);
}

#[test]
fn a_fast_local_network_does_not_need_help() {
    let line = Line::new(1000.0, 4, 100);
    let mut party = Party::new(&[(line, line); 7]);
    println!();
    let outcome = party.show("7 people with cables", Kind::Hands, 5);
    assert!(outcome.bits > 0.99 * MOST && outcome.seen.late < 6.0);
    assert!(outcome.others < 2.0, "somebody hands something on");
}

#[test]
fn homes_with_wireless_networks() {
    let line = |rate| Line {
        loss: 0.003,
        pauses: 5.0,
        pause: Duration::from_millis(15),
        ..Line::new(rate, 200, 8000)
    };
    println!();
    let lines = [(line(20.0), line(50.0)); 7];
    check(compare("6 wireless homes", &lines), 1.8, 200.0, 90.0);
}

#[test]
fn somebody_is_far_away() {
    let mut lines = [HOME; 7];
    lines[3] = (Line::new(20.0, 200, 60_000), Line::new(50.0, 100, 60_000));
    println!();
    // It takes 68 ms to get there, and pieces come from there as well.
    check(compare("one is far away", &lines), 2.0, 220.0, 130.0);
}

#[test]
fn somebody_receives_slowly() {
    let mut lines = [HOME; 7];
    lines[3].1 = Line::new(5.0, 200, 8000);
    println!();
    let [straight, handed] = compare("one receives 5 Mbit/s", &lines);
    assert!(handed.bits > straight.bits, "{straight:?} {handed:?}");
    assert!(handed.seen.usual < 200.0, "{handed:?}");
}

#[test]
fn lines_change() {
    let mut party = Party::new(&[HOME; 7]);
    println!();
    party.show("6 homes", Kind::Hands, 4);
    let mut change = |title: &str, person: usize, rate: f64| {
        let line = party.lines[person].0;
        party.net.change(line, home(rate).0);
        party.look(title, 2);
        party.watch("a little later", 5)
    };
    let outcome = change("one can only send 5 Mbit/s now", 2, 5.0);
    assert!(outcome.bits > 5.0 && outcome.seen.usual < 150.0);
    let outcome = change("whoever shows it can only send 10 now", 0, 10.0);
    assert!(outcome.bits > 2.5 && outcome.seen.usual < 150.0);
    change("and 20 again", 0, 20.0);
    let outcome = party.watch("a while later", 40);
    assert!(outcome.bits > 6.0 && outcome.seen.usual < 150.0);
}

#[test]
fn somebody_disappears() {
    let mut party = Party::new(&[HOME; 7]);
    println!();
    party.show("6 homes", Kind::Hands, 4);
    party.net.switch_off(4);
    party.look("one of them is switched off", 3);
    for (place, seen) in party.net.seen(0).iter().enumerate() {
        // The others hardly notice.
        assert!(place == 3 || seen.still < 500.0, "{seen:?}");
    }
    party.net.part(0, 4);
    let outcome = party.watch("the others", 4);
    assert!(outcome.bits > 6.0 && outcome.seen.usual < 150.0);
}

#[test]
fn people_come_one_after_the_other() {
    let mut party = Party::new(&[HOME; 7]);
    party.net.share(0, &[(1, Kind::Hands)], MOST);
    println!();
    party.watch("the first one", 3);
    for host in 2..7 {
        party.net.join(0, host, Kind::Hands);
        let outcome = party.look(&format!("{host} of them"), 3);
        assert!(
            outcome.bits > 4.0 && outcome.seen.usual < 200.0,
            "{outcome:?}"
        );
        assert!(outcome.seen.rate > 40.0, "{outcome:?}");
    }
}

#[test]
fn not_everybody_helps() {
    let mut party = Party::new(&[HOME; 7]);
    let kinds = [
        Kind::Hands,
        Kind::Hands,
        Kind::Hands,
        Kind::Hands,
        Kind::Idle,
        Kind::Old,
    ];
    let viewers: Vec<_> = (1..7).zip(kinds).collect();
    party.net.share(0, &viewers, MOST);
    println!();
    let outcome = party.watch("one is old, and one does not want to", 6);
    assert!(outcome.bits > 4.0 && outcome.seen.usual < 150.0);
}

#[test]
fn not_everybody_is_connected() {
    let mut party = Party::new(&[HOME; 7]);
    println!();
    party.net.separate(2, 5);
    let outcome = party.show("two of six have no connection", Kind::Hands, 6);
    // One of them needs whole pictures.
    assert!(outcome.bits > 4.5 && outcome.seen.usual < 150.0);
    assert!(outcome.seen.rate > 50.0, "{outcome:?}");
}

#[test]
fn two_people_show_something() {
    println!();
    let outcomes = [(Kind::Old, "straight"), (Kind::Hands, "handed on")].map(|(kind, way)| {
        let mut party = Party::new(&[HOME; 7]);
        let viewers = [0, 2, 3, 4, 5, 6].map(|host| (host, kind));
        let first: Vec<_> = (1..7).map(|host| (host, kind)).collect();
        party.net.share(0, &first, MOST);
        party.net.share(1, &viewers, MOST);
        let mut outcome = party.watch(&format!("one of two shows, {way}"), 6);
        println!("  {:<42} {:5.1} Mbit/s", "the other one", party.net.bits(1));
        // Sometimes, one of them has more than the other.
        outcome.bits += party.net.bits(1);
        outcome
    });
    check(outcomes, 1.1, 200.0, 60.0);
}

#[test]
fn a_file_on_the_side() {
    let mut party = Party::new(&[HOME; 7]);
    println!();
    party.show("6 homes", Kind::Hands, 3);
    let file = party.net.send(2, 5, Load::File);
    let outcome = party.watch("one of them sends a file", 6);
    assert!(outcome.bits > 6.0 && outcome.seen.usual < 150.0 && outcome.voice < 60.0);
    // It only gets what is left, but it never stands still.
    let rate = party.net.rate(file);
    println!("  {:<42} {rate:5.1} Mbit/s", "the file");
    assert!(rate > 0.3, "{rate}");
}

/// What the first one of several people can send is known quickly, and nobody notices.
#[test]
fn a_line_is_measured() {
    println!();
    for (up, voice) in [
        (2.0, 180.0),
        (5.0, 90.0),
        (20.0, 70.0),
        (50.0, 60.0),
        (100.0, 60.0),
    ] {
        let mut lines = [HOME; 6];
        lines[0] = home(up);
        let mut party = Party::new(&lines);
        party.net.forget();
        let trial = party.net.probe(0, &[1, 2, 3, 4, 5]);
        party.net.run(Duration::from_millis(400));
        let rate = party.net.result(trial).expect("that was long enough");
        let voices = party.voices.iter().map(|voice| party.net.flow(*voice));
        let late = voices
            .map(|voice| voice.delay(1.0))
            .max()
            .unwrap_or_default();
        let late = late.as_secs_f64() * 1000.0;
        println!(
            "  {up:5.1} Mbit/s look like {rate:5.1}, and no voice is later than {late:3.0} ms"
        );
        // It is good enough to know that somebody has more than enough.
        assert!(rate > (0.7 * up).min(50.0) && rate < 1.3 * up && late < voice);
    }
}
