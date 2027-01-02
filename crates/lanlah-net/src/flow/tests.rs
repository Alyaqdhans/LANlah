//! What becomes of voices while other things are being sent.
//!
//! `cargo test -p lanlah-net flow -- --show-output` prints how everything went, and
//! `SEED=3` in front of it tries other random numbers. The limits hold for all of the
//! first 24; most of the time, things go a lot better.

use std::time::Duration;

use super::STEPS;
use super::sim::{Flow, Kind, Line, Load, Net, Style};

mod class;
mod crew;

/// Time for everything to settle.
const SETTLE: Duration = Duration::from_secs(3);
/// Time that is measured.
const MEASURE: Duration = Duration::from_secs(10);

impl Net {
    /// Lets everything settle, then measures.
    fn measure(&mut self, title: &str) {
        self.run(SETTLE);
        self.forget();
        self.run(MEASURE);
        self.print(title);
    }

    /// A home with 10 Mbit/s up and buffers for a quarter of a second, as is
    /// common. It takes 20 ms from one to another.
    fn home(&mut self, style: Style) -> usize {
        let up = self.line(Line::new(10.0, 250, 10_000));
        let down = self.line(Line::new(100.0, 100, 10_000));
        self.host(up, down, style)
    }

    /// Connects everybody with everybody, and returns all ways between them.
    fn meet(&mut self, count: usize) -> Vec<(usize, usize)> {
        let ways = (0..count).flat_map(|from| (0..count).map(move |to| (from, to)));
        let ways: Vec<_> = ways.filter(|(from, to)| from != to).collect();
        for (from, to) in &ways {
            if from < to {
                self.connect(*from, *to);
            }
        }
        ways
    }

    /// Some people show something to everybody else.
    fn show(&mut self, showing: &[usize], count: usize, most: f64) -> Vec<usize> {
        let mut streams = Vec::new();
        for from in showing {
            let viewers: Vec<_> = (0..count).filter(|to| to != from).collect();
            streams.extend(self.stream(*from, &viewers, most));
        }
        streams
    }

    /// Sends the same kind of thing on several ways.
    fn say(&mut self, ways: &[(usize, usize)], load: Load) -> Vec<usize> {
        let ways = ways.iter();
        ways.map(|(from, to)| self.send(*from, *to, load)).collect()
    }
}

impl Flow {
    /// Milliseconds that 99 % of everything needed at most.
    fn late(&self) -> f64 {
        self.delay(0.99).as_secs_f64() * 1000.0
    }
}

/// Two homes, one of which sends a voice, a video and a file.
fn busy_uplink(style: Style) -> (Net, [usize; 3]) {
    let mut net = Net::new();
    net.home(style);
    net.home(style);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    net.measure("only a voice");
    assert!(net.flow(voice).late() < 21.0);
    let video = net.send(0, 1, Load::Video(8.0));
    net.measure("with a video");
    let file = net.send(0, 1, Load::File);
    net.measure("with a video and a file");
    (net, [voice, video, file])
}

#[test]
fn a_voice_does_not_wait_for_a_video_and_a_file() {
    let (net, [voice, video, file]) = busy_uplink(Style::Steady);
    assert!(net.flow(voice).late() < 32.0);
    assert!(net.flow(video).late() < 65.0);
    assert!(net.flow(video).missing() < 0.02);
    assert!(net.rate(file) > 0.9);
}

/// This is what all of this is for.
#[test]
fn ordinary_congestion_control_ruins_voices() {
    let (net, [voice, video, _]) = busy_uplink(Style::Cubic);
    assert!(net.flow(voice).late() > 200.0);
    assert!(net.flow(video).late() > 200.0);
}

#[test]
fn viewers_share_an_uplink() {
    let mut net = Net::new();
    for _ in 0..4 {
        net.home(Style::Steady);
    }
    let mut voices = Vec::new();
    let mut videos = Vec::new();
    for viewer in 1..4 {
        net.connect(0, viewer);
        voices.push(net.send(0, viewer, Load::Voice));
        // Together these are almost twice as much as the uplink can carry.
        videos.push(net.send(0, viewer, Load::Video(6.0)));
    }
    net.measure("three viewers");
    for voice in voices {
        assert!(net.flow(voice).late() < 40.0);
    }
    for video in videos {
        assert!(net.rate(video) > 2.4);
    }
}

#[test]
fn a_meeting_with_streams_and_files() {
    let mut net = Net::new();
    for _ in 0..5 {
        let up = net.line(Line::new(20.0, 200, 8000));
        let down = net.line(Line::new(50.0, 100, 8000));
        net.host(up, down, Style::Steady);
    }
    let everybody: Vec<_> = (0..5)
        .flat_map(|from| (0..5).map(move |to| (from, to)))
        .filter(|(from, to)| from != to)
        .collect();
    for (from, to) in &everybody {
        if from < to {
            net.connect(*from, *to);
        }
    }
    let voices: Vec<_> = everybody
        .iter()
        .map(|(from, to)| net.send(*from, *to, Load::Voice))
        .collect();
    let videos: Vec<_> = everybody
        .iter()
        .filter(|(from, _)| *from < 2)
        .map(|(from, to)| net.send(*from, *to, Load::Video(4.0)))
        .collect();
    for from in 0..3 {
        net.send(from, 3, Load::File);
    }
    net.measure("five people, two streams and three files");
    for voice in voices {
        // The way alone takes 16 ms.
        assert!(net.flow(voice).late() < 30.0);
    }
    for video in videos {
        assert!(net.flow(video).missing() < 0.08);
        assert!(net.flow(video).late() < 120.0);
    }
}

/// Four people talk. The first one has a file for the others, who hand parts of it to each
/// other as well. Returns the voices, the shows of whoever shows something, and the files.
fn hand_around(net: &mut Net, showing: &[usize], title: &str) -> [Vec<usize>; 3] {
    let ways = net.meet(4);
    let voices = net.say(&ways, Load::Voice);
    net.run(SETTLE);
    let shows = net.show(showing, 4, 12.0);
    net.measure(&format!("before {title}"));
    let files: Vec<_> = ways.into_iter().filter(|(_, to)| *to != 0).collect();
    let files = net.say(&files, Load::File);
    net.measure(title);
    [voices, shows, files]
}

impl Net {
    /// Megabits per second of several things together.
    fn together(&self, flows: &[usize]) -> f64 {
        flows.iter().map(|flow| self.rate(*flow)).sum()
    }

    /// Megabits per second of the slowest one of several things.
    fn slowest(&self, flows: &[usize]) -> f64 {
        let rates = flows.iter().map(|flow| self.rate(*flow));
        rates.fold(f64::INFINITY, f64::min)
    }

    /// The most milliseconds that 99 % of everything needed in any of several things.
    fn latest(&self, flows: &[usize]) -> f64 {
        let late = flows.iter().map(|flow| self.flow(*flow).late());
        late.fold(0.0, f64::max)
    }

    /// Four homes with 20 Mbit/s up and 50 down. Everything takes 16 ms from one to another,
    /// and is held up so many times a second for up to so many microseconds.
    fn homes(&mut self, pauses: f64, pause: u64) {
        for _ in 0..4 {
            let line = |rate| Line {
                pauses,
                pause: Duration::from_micros(pause),
                ..Line::new(rate, 200, 8000)
            };
            let (up, down) = (self.line(line(20.0)), self.line(line(50.0)));
            self.host(up, down, Style::Steady);
        }
    }
}

/// Homes in which nothing is ever held up, and such as they really are.
const HOMES: [(&str, f64, u64); 2] = [("quiet", 0.0, 0), ("restless", 100.0, 3000)];

#[test]
fn files_take_what_nobody_else_needs() {
    for ((name, pauses, pause), rate, late) in [
        (HOMES[0], 55.0, 32.0),
        (HOMES[1], 42.0, 37.0),
        (("very restless", 30.0, 10_000), 30.0, 47.0),
    ] {
        let mut net = Net::new();
        net.homes(pauses, pause);
        let title = format!("a file for everybody in {name} homes");
        let [voices, _, files] = hand_around(&mut net, &[], &title);
        // All of them together can send 80 Mbit/s.
        assert!(net.together(&files) > rate, "{title}");
        assert!(net.latest(&voices) < late, "{title}");
    }
}

#[test]
fn a_show_goes_before_files() {
    // Without files, it would have 4.9 and 4.3 Mbit/s for everybody who watches.
    for ((name, pauses, pause), show, file) in [(HOMES[0], 3.8, 28.0), (HOMES[1], 3.0, 10.0)] {
        let mut net = Net::new();
        net.homes(pauses, pause);
        let title = format!("a show and a file in {name} homes");
        let [voices, shows, files] = hand_around(&mut net, &[0], &title);
        assert!(net.slowest(&shows) > show, "{title}");
        assert!(net.together(&files) > file, "{title}");
        assert!(net.latest(&voices) < 40.0, "{title}");
    }
}

#[test]
fn a_show_begins_while_files_are_on_their_way() {
    for (name, pauses, pause) in HOMES {
        let mut net = Net::new();
        net.homes(pauses, pause);
        let ways = net.meet(4);
        let voices = net.say(&ways, Load::Voice);
        net.run(SETTLE);
        let files: Vec<_> = ways.into_iter().filter(|(_, to)| *to != 0).collect();
        net.say(&files, Load::File);
        net.run(MEASURE);
        net.forget();
        let shows = net.show(&[0], 4, 12.0);
        net.run(SETTLE);
        let title = format!("the beginning of a show next to files in {name} homes");
        net.print(&title);
        assert!(net.slowest(&shows) > 2.8, "{title}");
        assert!(net.latest(&voices) < 40.0, "{title}");
    }
}

/// Whoever gets a file from several people often waits for the next part that they have.
#[test]
fn files_with_pauses_do_not_disturb() {
    for (name, pauses, pause) in HOMES {
        let mut net = Net::new();
        net.homes(pauses, pause);
        let ways = net.meet(4);
        let voices = net.say(&ways, Load::Voice);
        net.run(SETTLE);
        let files = net.say(&ways, Load::Pieces(400));
        net.run(2 * MEASURE);
        let title = format!("pieces of files in {name} homes");
        net.measure(&title);
        assert!(net.together(&files) > 42.0, "{title}");
        assert!(net.latest(&voices) < 70.0, "{title}");
    }
}

#[test]
fn files_and_a_show_in_a_fast_network() {
    let mut net = Net::new();
    for _ in 0..4 {
        let (up, down) = (Line::new(200.0, 20, 200), Line::new(200.0, 20, 200));
        let (up, down) = (net.line(up), net.line(down));
        net.host(up, down, Style::Steady);
    }
    let title = "a show and a file in a fast network";
    let [voices, shows, files] = hand_around(&mut net, &[0], title);
    assert!(net.slowest(&shows) > 11.0);
    assert!(net.together(&files) > 300.0);
    assert!(net.latest(&voices) < 9.0);
}

#[test]
fn files_and_a_show_on_the_same_wireless_network() {
    let mut net = Net::new();
    let air = air(&mut net, 75.0, 0.003, 5.0, 10);
    for _ in 0..4 {
        net.host(air, air, Style::Steady);
    }
    let title = "a show and a file through the air";
    let [voices, shows, files] = hand_around(&mut net, &[1], title);
    assert!(net.slowest(&shows) > 7.0);
    assert!(net.together(&files) > 3.0);
    assert!(net.latest(&voices) < 20.0);
}

#[test]
fn a_file_does_not_take_a_narrow_way_down_from_a_show() {
    let mut net = Net::new();
    let up = net.line(Line::new(10.0, 200, 8000));
    let down = net.line(Line::new(12.0, 200, 8000));
    net.host(up, down, Style::Steady);
    for _ in 0..2 {
        let line = net.line(Line::new(200.0, 50, 4000));
        net.host(line, line, Style::Steady);
    }
    let ways = net.meet(3);
    let voices = net.say(&ways, Load::Voice);
    net.run(SETTLE);
    let show = net.stream(1, &[0], 9.0)[0];
    // It comes from somebody else, who knows nothing about how the show is doing.
    net.send(2, 0, Load::File);
    net.measure("a show and a file for somebody with 12 Mbit/s");
    assert!(net.rate(show) > 8.4);
    assert!(net.latest(&voices) < 28.0);
}

#[test]
fn a_single_file_uses_most_of_a_line() {
    let home = Line::new(20.0, 200, 8000);
    let restless = Line {
        pauses: 100.0,
        pause: Duration::from_millis(3),
        ..home
    };
    let mobile = Line {
        batch: Duration::from_millis(10),
        pauses: 1.0,
        pause: Duration::from_millis(40),
        ..Line::new(20.0, 500, 20_000)
    };
    for (title, line, rate, late) in [
        ("a single file at home", home, 13.0, 32.0),
        ("a single file on a restless line", restless, 9.5, 34.0),
        ("a single file on a mobile network", mobile, 4.0, 120.0),
        // It takes 120 ms to get there, and the news about it takes as long.
        (
            "a single file for somebody far away",
            Line::new(100.0, 200, 60_000),
            38.0,
            260.0,
        ),
        // A packet alone takes 6 ms.
        (
            "a single file on a slow line",
            Line::new(2.0, 300, 10_000),
            1.0,
            45.0,
        ),
    ] {
        let mut net = Net::new();
        for _ in 0..2 {
            let (up, down) = (net.line(line), net.line(line));
            net.host(up, down, Style::Steady);
        }
        net.connect(0, 1);
        let voice = net.send(0, 1, Load::Voice);
        net.run(SETTLE);
        let file = net.send(0, 1, Load::File);
        net.measure(title);
        assert!(net.rate(file) > rate, "{title}");
        assert!(net.flow(voice).late() < late, "{title}");
    }
}

#[test]
fn a_fast_network_is_used() {
    let mut net = Net::new();
    for _ in 0..3 {
        let up = net.line(Line::new(1000.0, 4, 50));
        let down = net.line(Line::new(1000.0, 4, 50));
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    net.connect(0, 2);
    let voice = net.send(0, 1, Load::Voice);
    let video = net.send(0, 1, Load::Video(40.0));
    let file = net.send(0, 2, Load::File);
    net.run(Duration::from_secs(1));
    net.forget();
    net.run(Duration::from_secs(1));
    net.print("a gigabit network");
    assert!(net.flow(voice).late() < 8.0);
    assert!(net.flow(video).late() < 17.0);
    assert!(net.flow(video).missing() < 0.02);
    assert!(net.rate(file) > 600.0);
}

#[test]
fn a_wireless_network_is_forgiven() {
    let mut net = Net::new();
    for _ in 0..2 {
        let line = Line {
            loss: 0.005,
            pauses: 5.0,
            pause: Duration::from_millis(15),
            ..Line::new(100.0, 100, 1000)
        };
        let up = net.line(line);
        let down = net.line(line);
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let video = net.send(0, 1, Load::Video(20.0));
    let file = net.send(0, 1, Load::File);
    net.measure("a wireless network");
    assert!(net.flow(voice).late() < 30.0);
    assert!(net.flow(video).missing() < 0.05);
    assert!(net.rate(file) > 20.0);
}

/// Two homes that are connected over the internet, one of them with a restless wireless network.
/// Every packet has to pass that, whichever way it goes.
fn far_apart(pauses: f64, pause: u64) -> Net {
    let mut net = Net::new();
    let restless = |rate| Line {
        pauses,
        pause: Duration::from_millis(pause),
        ..Line::new(rate, 250, 8000)
    };
    let (up, down) = (net.line(restless(30.0)), net.line(restless(60.0)));
    net.host(up, down, Style::Steady);
    let quiet = |rate| Line::new(rate, 250, 9000);
    let (up, down) = (net.line(quiet(30.0)), net.line(quiet(100.0)));
    net.host(up, down, Style::Steady);
    net.connect(0, 1);
    net
}

/// Two homes. All packets of the first one take up to so many milliseconds longer, and all those
/// that leave within so many milliseconds take equally long.
fn uneven(jitter: u64, mood: u64, rate: f64) -> (Net, usize) {
    let mut net = Net::new();
    let restless = |rate| Line {
        jitter: Duration::from_millis(jitter),
        mood: Duration::from_millis(mood),
        ..Line::new(rate, 250, 8000)
    };
    let (up, down) = (net.line(restless(rate)), net.line(restless(60.0)));
    net.host(up, down, Style::Steady);
    let quiet = |rate| Line::new(rate, 250, 9000);
    let (up, down) = (net.line(quiet(30.0)), net.line(quiet(100.0)));
    net.host(up, down, Style::Steady);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    (net, voice)
}

/// How much longer packets take there at most, and for how long all of them do.
const RESTLESS: [(u64, u64); 4] = [(10, 8), (20, 8), (10, 25), (20, 25)];

/// Found between two real computers: every packet took another time, which was taken for a queue,
/// so next to nothing was sent.
#[test]
fn a_restless_line_is_used() {
    // A show gets 11 Mbit/s of 12 on average, and a file gets 12 of 30. It was 3.7 and 2.9 while
    // everything was taken for a queue.
    for (load, least, later) in [(None, 6.0, 14.0), (Some(Load::File), 6.0, 28.0)] {
        let mut together = 0.0;
        for (jitter, mood) in RESTLESS {
            let title = format!("{jitter} ms more, for {mood} ms at a time, and {load:?}");
            let (mut net, voice) = uneven(jitter, mood, 30.0);
            net.measure("alone");
            let alone = net.flow(voice).late();
            let flow = match load {
                Some(load) => net.send(0, 1, load),
                None => net.stream(0, &[1], 12.0)[0],
            };
            net.measure(&title);
            together += net.rate(flow);
            assert!(net.flow(voice).late() < alone + later, "{title}");
        }
        let average = together / RESTLESS.len() as f64;
        assert!(average > least, "{average} Mbit/s for {load:?}");
    }
}

/// Found between two real computers: next to a show that took 1 of at least 10 Mbit/s, a file
/// got 0.2, because the packets of their virtual network never take equally long.
#[test]
fn a_file_gets_what_a_show_leaves_on_a_restless_line() {
    // Files got 1.0, 1.1 and 2.9 Mbit/s before, and they get 3.7, 12.5 and 10.2 now.
    for (rate, most, least) in [(10.0, 1.5, 1.8), (30.0, 1.5, 7.0), (30.0, 6.0, 5.0)] {
        let mut together = 0.0;
        for (jitter, mood) in RESTLESS {
            let title = format!("{rate} Mbit/s, {jitter} ms for {mood} ms, a show with {most}");
            let (mut net, voice) = uneven(jitter, mood, rate);
            // They have talked for a while already.
            net.run(MEASURE);
            let show = net.stream(0, &[1], most)[0];
            net.measure("a show alone");
            let (alone, late) = (net.rate(show), net.flow(voice).late());
            let file = net.send(0, 1, Load::File);
            net.run(SETTLE);
            net.measure(&title);
            together += net.rate(file);
            assert!(net.rate(show) > 0.8 * alone, "{title}");
            assert!(net.flow(voice).late() < late + 40.0, "{title}");
        }
        let average = together / RESTLESS.len() as f64;
        assert!(average > least, "{average} Mbit/s of {rate} next to {most}");
    }
}

/// A line can be restless and full at the same time.
#[test]
fn a_queue_is_noticed_on_a_restless_line() {
    for (jitter, mood) in RESTLESS {
        let title = format!("a file through 6 Mbit/s, {jitter} ms more for {mood} ms at a time");
        let (mut net, voice) = uneven(jitter, mood, 6.0);
        net.measure("alone");
        let alone = net.flow(voice).late();
        let file = net.send(0, 1, Load::File);
        net.measure(&title);
        // Otherwise, it would fill the buffers, and voices would be 250 ms later.
        assert!(net.flow(voice).late() < alone + 32.0, "{title}");
        assert!(net.rate(file) > 1.5, "{title}");
    }
}

/// Found between two real computers: a pause was taken for a queue, so next to nothing was sent.
#[test]
fn pauses_are_not_taken_for_a_queue() {
    // How often per second and how long at most, and megabits per second for a file and a show.
    for (pauses, pause, file, show) in [
        (2.0, 60, 14.0, 13.0),
        (4.0, 60, 9.0, 9.0),
        (2.0, 150, 6.5, 7.0),
        (0.5, 400, 9.0, 6.0),
    ] {
        let title = format!("a file and {pauses} pauses of {pause} ms per second");
        let mut net = far_apart(pauses, pause);
        let voice = net.send(0, 1, Load::Voice);
        net.measure("alone");
        let alone = net.flow(voice).late();
        let flow = net.send(0, 1, Load::File);
        net.measure(&title);
        assert!(net.rate(flow) > file, "{title}");
        assert!(net.flow(voice).late() < alone + 120.0, "{title}");

        let title = format!("a show and {pauses} pauses of {pause} ms per second");
        let mut net = far_apart(pauses, pause);
        let voice = net.send(0, 1, Load::Voice);
        net.run(SETTLE);
        let flow = net.stream(0, &[1], 20.0)[0];
        net.measure(&title);
        assert!(net.rate(flow) > show, "{title}");
        assert!(net.flow(voice).late() < alone + 120.0, "{title}");
    }
}

#[test]
fn a_mobile_network_delivers_in_batches() {
    let mut net = Net::new();
    for _ in 0..2 {
        let line = |rate| Line {
            batch: Duration::from_millis(10),
            pauses: 1.0,
            pause: Duration::from_millis(40),
            ..Line::new(rate, 500, 20_000)
        };
        let up = net.line(line(20.0));
        let down = net.line(line(60.0));
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    net.measure("a mobile network");
    let alone = net.flow(voice).late();
    let video = net.send(0, 1, Load::Video(8.0));
    net.measure("a mobile network with a video");
    assert!(net.flow(voice).late() < alone + 30.0);
    assert!(net.rate(video) > 4.0);
}

#[test]
fn a_slow_uplink_is_enough_for_a_voice() {
    let mut net = Net::new();
    for _ in 0..2 {
        let up = net.line(Line::new(3.0, 400, 15_000));
        let down = net.line(Line::new(30.0, 100, 15_000));
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let video = net.send(0, 1, Load::Video(2.0));
    net.send(0, 1, Load::File);
    net.measure("a slow uplink");
    // The way alone takes 30 ms, and a single packet of the video another 4.
    assert!(net.flow(voice).late() < 48.0);
    assert!(net.flow(video).missing() < 0.02);
}

#[test]
fn a_stream_starts_without_a_bump() {
    let mut net = Net::new();
    net.home(Style::Steady);
    net.home(Style::Steady);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    net.run(MEASURE);
    for load in [Load::Video(8.0), Load::File] {
        net.forget();
        net.send(0, 1, load);
        net.run(SETTLE);
        net.print("the start of something");
        let longest = net.flow(voice).delay(1.0);
        assert!(longest < Duration::from_millis(45), "{longest:?}");
    }
}

#[test]
fn changes_are_noticed() {
    let mut net = Net::new();
    let line = Line::new(50.0, 200, 5000);
    let up = net.line(line);
    let down = net.line(Line::new(100.0, 100, 5000));
    net.host(up, down, Style::Steady);
    net.home(Style::Steady);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let video = net.send(0, 1, Load::Video(20.0));
    net.measure("a good line");

    // Sending less would not make this any shorter.
    let detour = Duration::from_millis(45);
    net.change(
        up,
        Line {
            delay: detour,
            ..line
        },
    );
    net.forget();
    net.run(MEASURE);
    net.print("a detour of 40 ms");
    assert!(net.flow(video).missing() < 0.06);

    let slow = Line {
        delay: detour,
        ..Line::new(8.0, 200, 0)
    };
    net.change(up, slow);
    net.run(Duration::from_secs(2));
    net.forget();
    net.run(MEASURE);
    net.print("two seconds after a sudden drop");
    assert!(net.flow(voice).late() < 95.0);
    assert!(net.rate(video) > 6.5);

    net.change(up, line);
    net.run(SETTLE);
    net.forget();
    net.run(MEASURE);
    net.print("good again");
    assert!(net.flow(voice).late() < 25.0);
    assert!(net.flow(video).missing() < 0.01);
}

#[test]
fn somebody_else_does_not_take_everything() {
    let mut net = Net::new();
    let up = net.line(Line::new(10.0, 200, 10_000));
    let far = net.line(Line::new(1000.0, 100, 10_000));
    // Two computers in one home, one of which does not run LANlah.
    net.host(up, far, Style::Steady);
    net.host(up, far, Style::Cubic);
    net.host(far, far, Style::Steady);
    net.host(far, far, Style::Cubic);
    net.connect(0, 2);
    net.connect(1, 3);
    net.send(0, 2, Load::Voice);
    let video = net.send(0, 2, Load::Video(4.0));
    net.measure("alone");
    assert!(net.flow(video).missing() < 0.01);
    net.send(1, 3, Load::File);
    net.run(Duration::from_secs(5));
    net.measure("next to an upload");
    assert!(net.rate(video) > 0.7);
}

#[test]
fn a_stream_adapts_to_the_uplink() {
    let mut net = Net::new();
    net.home(Style::Steady);
    net.home(Style::Steady);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let stream = net.stream(0, &[1], 30.0)[0];
    net.measure("a stream over 10 Mbit/s");
    assert!(net.flow(voice).late() < 36.0);
    assert!(net.flow(stream).late() < 240.0);
    assert!(net.flow(stream).missing() < 0.02);
    assert!(net.rate(stream) > 7.0);
}

#[test]
fn one_stream_for_several_viewers() {
    let mut net = Net::new();
    for _ in 0..4 {
        net.home(Style::Steady);
    }
    for viewer in 1..4 {
        net.connect(0, viewer);
    }
    let voices: Vec<_> = (1..4).map(|to| net.send(0, to, Load::Voice)).collect();
    let streams = net.stream(0, &[1, 2, 3], 30.0);
    net.measure("a stream for three viewers over 10 Mbit/s");
    for voice in voices {
        assert!(net.flow(voice).late() < 60.0);
    }
    for stream in streams {
        assert!(net.flow(stream).late() < 350.0);
        assert!(net.rate(stream) > 2.2);
    }
}

#[test]
fn a_stream_is_good_at_once_on_a_local_network() {
    let mut net = Net::new();
    for _ in 0..3 {
        let up = net.line(Line::new(1000.0, 4, 100));
        let down = net.line(Line::new(1000.0, 4, 100));
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    net.connect(0, 2);
    // People are connected before they watch anything.
    net.send(0, 1, Load::Voice);
    net.send(0, 2, Load::Voice);
    net.run(SETTLE);
    net.forget();
    let streams = net.share(0, &[(1, Kind::Near), (2, Kind::Near)], 20.0);
    net.run(Duration::from_secs(1));
    net.print("the first second of a stream on a local network");
    for stream in streams {
        assert!(net.rate(stream) > 18.0);
        // The first picture is a large one.
        assert!(net.flow(stream).late() < 40.0);
    }
}

#[test]
fn a_page_of_text_gets_through_a_slow_line() {
    // No encoder makes a page of text much smaller than this, no matter how few bits there are.
    const PAGE: usize = 60_000;
    for (megabits, first, usual) in [
        (0.5, 1500.0, 600.0),
        (1.0, 800.0, 250.0),
        (3.0, 400.0, 120.0),
    ] {
        let mut net = Net::new();
        for _ in 0..2 {
            let up = net.line(Line::new(megabits, 400, 15_000));
            let down = net.line(Line::new(50.0, 100, 15_000));
            net.host(up, down, Style::Steady);
        }
        net.connect(0, 1);
        net.run(SETTLE);
        net.forget();
        net.stream(0, &[1], 8.0);
        net.set_least(0, PAGE, 200);
        let mut time = Duration::ZERO;
        loop {
            time += Duration::from_millis(20);
            net.run(Duration::from_millis(20));
            if net.seen(0)[0].rate > 0.0 {
                break;
            }
            assert!(time < Duration::from_secs(20), "nothing ever arrives");
        }
        println!("{megabits} Mbit/s: the first picture is there after {time:?}");
        net.measure("a page of text on a slow line");
        let seen = &net.seen(0)[0];
        println!(
            "  usually {:.0} ms late, sometimes {:.0} ms, {:.0} pictures per second, never still for more than {:.0} ms",
            seen.usual, seen.late, seen.rate, seen.still
        );
        assert!(time.as_secs_f64() * 1000.0 < first, "{time:?}");
        assert!(seen.usual < usual, "{seen:?}");
        // Nothing is ever made for nothing.
        assert!(seen.rate > 57.0, "{seen:?}");
    }
}

#[test]
fn a_stream_survives_a_sudden_drop() {
    let mut net = Net::new();
    let line = Line::new(50.0, 200, 5000);
    let up = net.line(line);
    let down = net.line(Line::new(100.0, 100, 5000));
    net.host(up, down, Style::Steady);
    net.home(Style::Steady);
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let stream = net.stream(0, &[1], 20.0)[0];
    net.measure("a stream over 50 Mbit/s");
    assert!(net.rate(stream) > 17.0);
    net.change(up, Line::new(5.0, 200, 5000));
    net.forget();
    net.run(Duration::from_secs(2));
    net.print("the first two seconds with 5 Mbit/s");
    net.measure("later");
    assert!(net.flow(voice).late() < 75.0);
    assert!(net.flow(stream).late() < 210.0);
    assert!(net.rate(stream) > 2.5);
    net.change(up, line);
    net.run(Duration::from_secs(5));
    net.measure("good again");
    assert!(net.rate(stream) > 17.0);
}

#[test]
fn a_stream_over_a_wireless_network() {
    let mut net = Net::new();
    for _ in 0..2 {
        let line = Line {
            loss: 0.005,
            pauses: 5.0,
            pause: Duration::from_millis(15),
            ..Line::new(60.0, 100, 1000)
        };
        let up = net.line(line);
        let down = net.line(line);
        net.host(up, down, Style::Steady);
    }
    net.connect(0, 1);
    let voice = net.send(0, 1, Load::Voice);
    let stream = net.stream(0, &[1], 15.0)[0];
    net.measure("a stream over a wireless network");
    assert!(net.flow(voice).late() < 30.0);
    assert!(net.rate(stream) > 13.0);
    assert!(net.flow(stream).late() < 300.0);
}

#[test]
fn everybody_streams() {
    let mut net = Net::new();
    for _ in 0..5 {
        let up = net.line(Line::new(20.0, 200, 8000));
        let down = net.line(Line::new(50.0, 100, 8000));
        net.host(up, down, Style::Steady);
    }
    for (from, to) in (0..5).flat_map(|from| (from + 1..5).map(move |to| (from, to))) {
        net.connect(from, to);
    }
    let everybody = (0..5).flat_map(|from| (0..5).map(move |to| (from, to)));
    let voices: Vec<_> = everybody
        .filter(|(from, to)| from != to)
        .map(|(from, to)| net.send(from, to, Load::Voice))
        .collect();
    let streams: Vec<_> = (0..3)
        .flat_map(|from| {
            let viewers: Vec<_> = (0..5).filter(|to| *to != from).collect();
            net.stream(from, &viewers, 12.0)
        })
        .collect();
    net.measure("five people and three streams that everybody watches");
    for voice in voices {
        // The way alone takes 16 ms.
        assert!(net.flow(voice).late() < 38.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 2.4);
        assert!(net.flow(stream).late() < 400.0);
    }
}

#[test]
fn everybody_shows_something_with_sound() {
    let mut net = Net::new();
    for _ in 0..5 {
        let up = net.line(Line::new(20.0, 200, 8000));
        let down = net.line(Line::new(50.0, 100, 8000));
        net.host(up, down, Style::Steady);
    }
    let ways = net.meet(5);
    let mut heard = net.say(&ways, Load::Voice);
    heard.extend(net.say(&ways, Load::Sound));
    let streams = net.show(&[0, 1, 2, 3, 4], 5, 12.0);
    net.measure("five people, all of whom show something with sound");
    for sound in heard {
        // The way alone takes 16 ms.
        assert!(net.flow(sound).late() < 35.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 2.8);
        assert!(net.flow(stream).late() < 330.0);
    }
}

#[test]
fn several_streams_share_a_narrow_way_down() {
    let mut net = Net::new();
    let up = net.line(Line::new(10.0, 200, 8000));
    let down = net.line(Line::new(12.0, 200, 8000));
    net.host(up, down, Style::Steady);
    for _ in 0..3 {
        let line = net.line(Line::new(200.0, 50, 4000));
        net.host(line, line, Style::Steady);
    }
    let ways = net.meet(4);
    let voices = net.say(&ways, Load::Voice);
    // They do not know about each other.
    let streams: Vec<_> = (1..4).map(|from| net.stream(from, &[0], 20.0)[0]).collect();
    net.measure("three streams for somebody with 12 Mbit/s");
    for voice in voices {
        assert!(net.flow(voice).late() < 55.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 2.6);
        assert!(net.flow(stream).late() < 250.0);
    }
}

#[test]
fn a_slow_viewer_does_not_spoil_it_for_others() {
    let mut net = Net::new();
    for rate in [100.0, 100.0, 100.0, 4.0] {
        let up = net.line(Line::new(200.0, 50, 4000));
        let down = net.line(Line::new(rate, 200, 8000));
        net.host(up, down, Style::Steady);
    }
    let ways = net.meet(4);
    let voices = net.say(&ways, Load::Voice);
    let streams = net.stream(0, &[1, 2, 3], 20.0);
    net.run(SETTLE);
    net.measure("one of three viewers has 4 Mbit/s");
    for voice in voices {
        assert!(net.flow(voice).late() < 30.0);
    }
    let layers: Vec<_> = streams.iter().map(|stream| net.layer(*stream)).collect();
    assert_eq!(layers, [0, 0, 1]);
    assert!(net.rate(streams[0]) > 18.0);
    assert!(net.rate(streams[1]) > 18.0);
    assert!(net.rate(streams[2]) > 2.5);
}

/// Two people watch, one of whom has a slow way down. Returns how it goes for both, and the
/// megabits per second that they get.
fn one_is_slow(kind: Kind, slow: f64) -> [(super::sim::Seen, f64); 2] {
    let mut net = Net::new();
    let line = Line::new(100.0, 100, 8000);
    for down in [line, line, Line::new(slow, 100, 8000)] {
        let (up, down) = (net.line(line), net.line(down));
        net.host(up, down, Style::Steady);
    }
    let ways = net.meet(3);
    net.say(&ways, Load::Voice);
    net.run(SETTLE);
    let streams = net.share(0, &[(1, kind), (2, kind)], 14.0);
    net.run(SETTLE);
    net.measure("one of two has a slow way down");
    let mut seen = net.seen(0).into_iter();
    let seen = streams
        .iter()
        .map(|stream| (seen.next().unwrap(), net.rate(*stream)));
    let seen: Vec<_> = seen.collect();
    seen.try_into().expect("there are two")
}

#[test]
fn whoever_has_less_room_does_without_some_pictures() {
    for slow in [6.0, 8.0, 10.0, 13.0] {
        let [(_, before), (all, slowly)] = one_is_slow(Kind::Old, slow);
        let [(best, good), (some, enough)] = one_is_slow(Kind::Near, slow);
        println!("{slow} Mbit/s for the second of them");
        println!(
            "  everybody the same: {before:.1} and {slowly:.1} Mbit/s, {:.0} per second",
            all.rate
        );
        println!(
            "  one does without some: {good:.1} and {enough:.1} Mbit/s, {:.0} per second",
            some.rate
        );
        assert!(good > 1.1 * before, "{good} after {before}");
        assert!(enough > 0.85 * slowly, "{enough} after {slowly}");
        assert!(best.rate > 57.0 && some.rate > 28.0, "{best:?} {some:?}");
        // Nobody waits for much longer than before.
        assert!(some.usual < all.usual + 40.0, "{some:?} {all:?}");
    }
}

#[test]
fn good_pictures_come_back() {
    let mut net = Net::new();
    let line = Line::new(100.0, 100, 4000);
    let downs: Vec<_> = (0..3)
        .map(|_| {
            let (up, down) = (net.line(line), net.line(line));
            net.host(up, down, Style::Steady);
            down
        })
        .collect();
    let ways = net.meet(3);
    let voices = net.say(&ways, Load::Voice);
    let streams = net.stream(0, &[1, 2], 20.0);
    net.measure("everything is fine");
    net.change(downs[2], Line::new(3.0, 100, 4000));
    net.run(SETTLE);
    net.measure("one of them has trouble");
    assert_eq!(net.layer(streams[0]), 0);
    assert_eq!(net.layer(streams[1]), 1);
    assert!(net.rate(streams[0]) > 17.0);
    assert!(net.rate(streams[1]) > 1.8);
    for voice in &voices {
        assert!(net.flow(*voice).late() < 90.0);
    }
    net.change(downs[2], line);
    net.run(Duration::from_secs(5));
    assert_eq!(net.layer(streams[1]), 0);
    net.measure("and it is over");
    assert!(net.rate(streams[1]) > 17.0);
}

/// A wireless network: everything goes through the same air, there and back.
fn air(net: &mut Net, rate: f64, loss: f64, pauses: f64, pause: u64) -> usize {
    net.line(Line {
        loss,
        pauses,
        pause: Duration::from_millis(pause),
        ..Line::new(rate, 100, 500)
    })
}

#[test]
fn everybody_is_on_the_same_wireless_network() {
    let mut net = Net::new();
    let air = air(&mut net, 150.0, 0.003, 5.0, 10);
    for _ in 0..5 {
        net.host(air, air, Style::Steady);
    }
    let ways = net.meet(5);
    let voices = net.say(&ways, Load::Voice);
    let streams = net.show(&[0, 1, 2], 5, 20.0);
    net.measure("five people on one wireless network, three of whom show something");
    for voice in voices {
        assert!(net.flow(voice).late() < 20.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 4.5);
        assert!(net.flow(stream).late() < 250.0);
        assert!(net.flow(stream).missing() < 0.03);
    }
}

#[test]
fn a_weak_wireless_network_is_shared() {
    let mut net = Net::new();
    let air = air(&mut net, 40.0, 0.01, 8.0, 25);
    for _ in 0..3 {
        net.host(air, air, Style::Steady);
    }
    let ways = net.meet(3);
    let voices = net.say(&ways, Load::Voice);
    let streams = net.stream(0, &[1, 2], 20.0);
    net.measure("three people on a weak wireless network");
    for voice in voices {
        assert!(net.flow(voice).late() < 50.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 4.5);
        assert!(net.flow(stream).missing() < 0.04);
    }
}

#[test]
fn some_have_a_cable_and_some_a_restless_wireless_network() {
    let mut net = Net::new();
    for _ in 0..2 {
        let line = net.line(Line::new(1000.0, 10, 100));
        net.host(line, line, Style::Steady);
    }
    let air = air(&mut net, 400.0, 0.002, 20.0, 12);
    for _ in 0..3 {
        net.host(air, air, Style::Steady);
    }
    let ways = net.meet(5);
    let mut heard = net.say(&ways, Load::Voice);
    heard.extend(net.say(&ways, Load::Sound));
    let streams = net.show(&[0, 1, 2, 3, 4], 5, 20.0);
    net.measure("five people, three of them on a restless wireless network");
    for sound in heard {
        assert!(net.flow(sound).late() < 30.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 7.0);
        assert!(net.flow(stream).missing() < 0.04);
    }
}

#[test]
fn somebody_joins_late() {
    let mut net = Net::new();
    for _ in 0..4 {
        net.home(Style::Steady);
    }
    let ways = net.meet(4);
    let voices = net.say(&ways, Load::Voice);
    let streams = net.stream(0, &[1, 2], 20.0);
    net.measure("two viewers");
    net.forget();
    let late = net.watch(0, 3);
    net.run(Duration::from_millis(600));
    assert!(!net.flow(late).delays.is_empty(), "nothing to see yet");
    net.run(MEASURE);
    net.print("and a third one who came later");
    for voice in voices {
        assert!(net.flow(voice).late() < 75.0);
    }
    for stream in [streams[0], streams[1], late] {
        assert!(net.rate(stream) > 2.2);
    }
}

/// How it went for somebody who hears a voice that adapts to them.
struct Heard {
    /// For which share of the time they got the best sounds, and for which one the lightest.
    best: f64,
    least: f64,
    /// How often they got something else.
    changes: usize,
    /// Milliseconds that half of the pieces needed at most, and 99 % of them.
    usual: f64,
    late: f64,
    missing: f64,
}

impl Net {
    /// Adds somebody with these ways up and down.
    fn person(&mut self, up: Line, down: Line) -> usize {
        let (up, down) = (self.line(up), self.line(down));
        self.host(up, down, Style::Steady)
    }

    /// Connects somebody with everybody else.
    fn gather(&mut self) {
        for other in 1..self.count() {
            self.connect(0, other);
        }
    }

    /// Somebody talks to everybody else for so many seconds.
    fn listen(&mut self, title: &str, seconds: u64) -> Vec<Heard> {
        let others: Vec<_> = (1..self.count()).collect();
        let voices = self.talk(0, &others);
        self.run(SETTLE);
        self.hear(&voices, title, seconds)
    }

    /// Finds out how it goes for everybody who hears something.
    fn hear(&mut self, voices: &[usize], title: &str, seconds: u64) -> Vec<Heard> {
        self.forget();
        self.run(Duration::from_secs(seconds));
        println!("\n{title}");
        let heard = voices.iter().map(|voice| {
            let (times, changes) = self.steps(*voice);
            let all: f64 = times.iter().sum();
            let flow = self.flow(*voice);
            let heard = Heard {
                // The first two steps only differ in the sound of a show.
                best: (times[0] + times[1]) / all,
                least: times[STEPS - 1] / all,
                changes,
                usual: flow.delay(0.5).as_secs_f64() * 1000.0,
                late: flow.late(),
                missing: flow.missing(),
            };
            println!(
                "  best {:3.0} %, lightest {:3.0} %, {:2} changes, delay {:5.1} {:5.1} ms, missing {:4.1} %",
                100.0 * heard.best,
                100.0 * heard.least,
                heard.changes,
                heard.usual,
                heard.late,
                100.0 * heard.missing
            );
            heard
        });
        heard.collect()
    }
}

/// A line that anybody may have today.
const GOOD: Line = Line::new(50.0, 100, 10_000);

#[test]
fn only_a_weak_way_gets_a_lighter_voice() {
    for (rate, buffer, least, late) in [
        (0.07, 300, 0.0, 300.0),
        (0.07, 1500, 0.0, 300.0),
        (0.05, 50, 0.0, 130.0),
        (0.03, 600, 0.8, 800.0),
    ] {
        let mut net = Net::new();
        net.person(GOOD, GOOD);
        net.person(GOOD, GOOD);
        net.person(GOOD, Line::new(rate, buffer, 10_000));
        net.person(GOOD, GOOD);
        net.gather();
        let title = format!("one of three has {rate} Mbit/s and a queue of {buffer} ms");
        let heard = net.listen(&title, 60);
        for place in [0, 2] {
            assert_eq!(heard[place].changes, 0);
            assert!(heard[place].best > 0.99 && heard[place].late < 25.0);
        }
        let weak = &heard[1];
        assert!(weak.best < 0.1 && weak.least >= least, "{title}");
        assert!(weak.usual < 80.0 && weak.late < late, "{title}");
        assert!(weak.missing < 0.03, "{title}");
    }
}

#[test]
fn a_weak_way_up_is_used_well() {
    // How many of six listeners get the best voice, which needs 0.09 Mbit/s.
    for (rate, least, most) in [(0.3, 0, 2), (0.45, 1, 4), (1.0, 6, 6)] {
        let mut net = Net::new();
        net.person(Line::new(rate, 400, 10_000), GOOD);
        for _ in 0..6 {
            net.person(GOOD, GOOD);
        }
        net.gather();
        let title = format!("six people hear somebody with {rate} Mbit/s up");
        let heard = net.listen(&title, 180);
        let best = heard.iter().filter(|heard| heard.best > 0.5).count();
        assert!((least..=most).contains(&best), "{title}: {best}");
        for heard in heard {
            assert!(heard.usual < 60.0 && heard.late < 260.0, "{title}");
            assert!(heard.missing < 0.01 && heard.changes < 9, "{title}");
        }
    }
}

#[test]
fn nobody_gets_a_lighter_voice_without_a_reason() {
    let line = |loss, pauses, pause, delay| Line {
        loss,
        pauses,
        pause: Duration::from_millis(pause),
        ..Line::new(20.0, 200, delay)
    };
    let mobile = |batch, pause, delay| Line {
        batch: Duration::from_millis(batch),
        ..line(0.005, 1.5, pause, delay)
    };
    for (name, line) in [
        ("a wireless network", line(0.003, 5.0, 10, 500)),
        ("a weak wireless network", line(0.02, 8.0, 25, 2000)),
        ("somebody who naps", line(0.0, 0.2, 400, 2000)),
        ("a mobile network", mobile(10, 40, 20_000)),
        ("a bad mobile network", mobile(20, 120, 50_000)),
        ("a satellite", line(0.005, 0.5, 60, 300_000)),
    ] {
        let mut net = Net::new();
        // A connection that cannot be made at once is tried again later, but not here.
        let calm = Line {
            loss: 0.0,
            pauses: 0.0,
            ..line
        };
        let lines: Vec<_> = (0..6).map(|_| net.line(calm)).collect();
        for pair in lines.chunks(2) {
            net.host(pair[0], pair[1], Style::Steady);
        }
        net.gather();
        for calm in lines {
            net.change(calm, line);
        }
        for heard in net.listen(name, 60) {
            assert!(heard.best > 0.7, "{name}: {}", heard.best);
        }
    }
}

#[test]
fn a_better_connection_is_noticed() {
    let mut net = Net::new();
    net.person(GOOD, GOOD);
    let up = net.line(GOOD);
    let down = net.line(Line::new(0.06, 300, 10_000));
    net.host(up, down, Style::Steady);
    net.connect(0, 1);
    let voices = net.talk(0, &[1]);
    net.run(SETTLE);
    let weak = net.hear(&voices, "a weak connection", 20);
    assert!(weak[0].best < 0.2);
    net.change(down, GOOD);
    // By now, somebody may have to wait for half a minute.
    net.run(Duration::from_secs(45));
    let good = net.hear(&voices, "that has become a good one", 20);
    assert!(good[0].best > 0.99);
    assert_eq!(good[0].changes, 0);
    net.change(down, Line::new(0.06, 300, 10_000));
    net.run(SETTLE);
    let weak = net.hear(&voices, "and a weak one again", 20);
    assert!(weak[0].best < 0.2 && weak[0].usual < 60.0);
}

/// Somebody else in the same home fills the queue with a download, no matter how little is
/// sent next to it.
#[test]
fn a_lighter_voice_is_no_help_against_a_rival() {
    let mut net = Net::new();
    net.person(GOOD, GOOD);
    let (up, down) = (net.line(GOOD), net.line(Line::new(5.0, 250, 10_000)));
    net.host(up, down, Style::Steady);
    net.host(up, down, Style::Cubic);
    let far = net.line(GOOD);
    net.host(far, far, Style::Cubic);
    net.connect(0, 1);
    net.connect(3, 2);
    let voices = net.talk(0, &[1]);
    net.run(SETTLE);
    net.send(3, 2, Load::File);
    net.hear(&voices, "somebody else begins a download", 60);
    let heard = net.hear(&voices, "and goes on", 60);
    assert!(heard[0].best > 0.7, "{}", heard[0].best);
}

/// The narrower the way, the lighter the sounds next to a show, so that there is something
/// left for the pictures.
#[test]
fn a_show_and_its_sound_share_a_narrow_way() {
    for (rate, pictures, late) in [(0.45, 0.2, 150.0), (0.6, 0.27, 160.0), (2.0, 1.2, 60.0)] {
        let mut net = Net::new();
        net.person(GOOD, GOOD);
        net.person(GOOD, Line::new(rate, 300, 10_000));
        net.connect(0, 1);
        let voices = net.talk(0, &[1]);
        let sounds = net.music(0);
        let show = net.stream(0, &[1], 6.0)[0];
        net.run(Duration::from_secs(5));
        let title = format!("a show with sound over {rate} Mbit/s");
        let heard = net.hear(&voices, &title, 40);
        println!("  pictures {:.2} Mbit/s", net.rate(show));
        assert!(net.rate(show) > pictures, "{title}");
        assert!(heard[0].late < late && heard[0].missing < 0.02, "{title}");
        assert!(net.flow(sounds[0]).missing() < 0.02, "{title}");
    }
}

/// Whoever holds a stream back sees it without a break on lines on which it would stand still
/// again and again, and there are more bits for it.
#[test]
fn nothing_stands_still_if_it_may_come_later() {
    println!();
    for (loss, pauses, title) in [
        (0.02, 0.0, "2 % get lost"),
        (0.005, 0.3, "a restless wireless network"),
    ] {
        let [quick, clear] = [0, 1000].map(|wait| {
            let mut net = Net::new();
            let up = net.line(Line {
                loss,
                pauses,
                pause: Duration::from_millis(400),
                ..Line::new(3.0, 300, 15_000)
            });
            let down = net.line(Line::new(100.0, 100, 15_000));
            net.host(up, down, Style::Steady);
            net.host(down, down, Style::Steady);
            net.connect(0, 1);
            net.send(0, 1, Load::Voice);
            net.run(SETTLE);
            let stream = net.stream(0, &[1], 12.0)[0];
            net.hold(0, Duration::from_millis(wait));
            net.run(SETTLE);
            net.forget();
            net.run(Duration::from_secs(25));
            let (still, count) = net.stalls(0);
            let rate = net.rate(stream);
            println!(
                "  {title}, held back for {wait:4} ms: {rate:.2} Mbit/s, it stands still \
                 {count:3} times for {still:4.1} s"
            );
            (still, rate)
        });
        assert!(quick.0 > 1.0, "{title}: {quick:?}");
        assert!(clear.0 < quick.0 / 2.5, "{title}: {quick:?}, {clear:?}");
        assert!(clear.1 > 0.9 * quick.1, "{title}: {quick:?}, {clear:?}");
    }
}

/// On a line that carries less than any stream needs, there is a picture now and then. Nothing
/// that somebody needs is given up for something else that would be late as well.
#[test]
fn something_arrives_on_every_line() {
    println!();
    for (megabits, longest) in [(0.15, 6.0), (0.25, 3.0), (0.4, 2.0)] {
        let mut net = Net::new();
        let up = net.line(Line::new(megabits, 400, 15_000));
        let down = net.line(Line::new(50.0, 100, 15_000));
        net.host(up, down, Style::Steady);
        net.host(down, down, Style::Steady);
        net.connect(0, 1);
        net.send(0, 1, Load::Voice);
        net.stream(0, &[1], 8.0);
        // No encoder makes them smaller than this.
        net.set_least(0, 20_000, 700);
        net.run(3 * SETTLE);
        net.forget();
        net.run(Duration::from_secs(20));
        let seen = &net.seen(0)[0];
        let still = seen.still / 1000.0;
        println!(
            "  {megabits} Mbit/s: {:.1} pictures per second, never without one for more than {still:.1} s",
            seen.rate
        );
        assert!(still < longest, "{megabits} Mbit/s: {seen:?}");
    }
}

/// Something large uses most of a slow line, even if nothing else wakes the timers up.
#[test]
fn a_file_uses_a_slow_line() {
    println!();
    for (megabits, share) in [(0.3, 0.45), (0.5, 0.6), (1.0, 0.65), (2.0, 0.65)] {
        let mut net = Net::new();
        let up = net.line(Line::new(megabits, 300, 15_000));
        let down = net.line(Line::new(50.0, 100, 15_000));
        net.host(up, down, Style::Steady);
        net.host(down, down, Style::Steady);
        net.connect(0, 1);
        net.run(SETTLE);
        let file = net.send(0, 1, Load::File);
        net.run(3 * SETTLE);
        net.forget();
        net.run(Duration::from_secs(10));
        let rate = net.rate(file);
        println!("  {megabits} Mbit/s: a file gets {rate:.2}");
        assert!(rate > share * megabits, "{megabits} Mbit/s: {rate}");
    }
}
