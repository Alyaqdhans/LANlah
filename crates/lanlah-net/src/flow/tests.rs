//! What becomes of voices while other things are being sent.
//!
//! `cargo test -p lanlah-net flow -- --show-output` prints how everything went.

use std::time::Duration;

use super::sim::{Flow, Line, Load, Net, Style};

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
    assert!(net.flow(voice).late() < 30.0);
    assert!(net.flow(video).late() < 60.0);
    assert!(net.flow(video).missing() < 0.02);
    assert!(net.rate(file) > 0.4);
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
        assert!(net.flow(video).missing() < 0.05);
        assert!(net.flow(video).late() < 100.0);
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
    assert!(net.flow(video).late() < 10.0);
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
    assert!(net.flow(voice).late() < 80.0);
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
    assert!(net.rate(video) > 1.5);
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
    assert!(net.flow(voice).late() < 30.0);
    assert!(net.flow(stream).late() < 120.0);
    assert!(net.flow(stream).missing() < 0.02);
    assert!(net.rate(stream) > 5.0);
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
        assert!(net.flow(voice).late() < 40.0);
    }
    for stream in streams {
        assert!(net.flow(stream).late() < 150.0);
        assert!(net.rate(stream) > 2.3);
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
    let streams = net.stream(0, &[1, 2], 20.0);
    net.run(Duration::from_secs(1));
    net.print("the first second of a stream on a local network");
    for stream in streams {
        assert!(net.rate(stream) > 18.0);
        // The first picture is a large one.
        assert!(net.flow(stream).late() < 40.0);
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
    assert!(net.flow(voice).late() < 40.0);
    assert!(net.flow(stream).late() < 200.0);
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
    assert!(net.rate(stream) > 11.0);
    assert!(net.flow(stream).late() < 80.0);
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
        assert!(net.flow(voice).late() < 32.0);
    }
    for stream in streams {
        assert!(net.rate(stream) > 2.8);
        assert!(net.flow(stream).late() < 220.0);
    }
}
