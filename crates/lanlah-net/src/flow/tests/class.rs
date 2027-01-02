//! A whole class that watches what its teacher shows, all of them on the same wireless network.

use std::time::Duration;

use super::super::sim::{Kind, Line, Net, Style};

/// How many students there are.
const STUDENTS: usize = 39;

/// Milliseconds that this share of everything needed at most, for the one who waits the longest.
fn late(net: &Net, flows: &[usize], share: f64) -> f64 {
    let all = flows.iter().map(|flow| net.flow(*flow).delay(share));
    all.max().unwrap_or_default().as_secs_f64() * 1000.0
}

#[test]
fn a_class_on_the_same_wireless_network() {
    let mut net = Net::new();
    // A good one, but small packets need their turn as well. Everything goes there and back.
    let air = net.line(Line {
        loss: 0.003,
        pauses: 5.0,
        pause: Duration::from_millis(10),
        turn: 1200,
        ..Line::new(400.0, 100, 500)
    });
    for _ in 0..=STUDENTS {
        net.host(air, air, Style::Steady);
    }
    let students: Vec<_> = (1..=STUDENTS).collect();
    for student in &students {
        net.connect(0, *student);
    }
    let voices = net.talk(0, &students);
    net.run(Duration::from_secs(1));
    let viewers: Vec<_> = students.iter().map(|one| (*one, Kind::Near)).collect();
    let streams = net.share(0, &viewers, 8.0);
    // Everybody begins to watch at the same moment, which is the hardest one.
    for (title, seconds, [heard, seen], missing) in [
        ("the first second", 1, [110.0, 650.0], 0.5),
        ("after that", 4, [45.0, 450.0], 0.25),
    ] {
        net.forget();
        net.run(Duration::from_secs(seconds));
        let (voice, picture) = (late(&net, &voices, 0.95), late(&net, &streams, 0.95));
        let rates = streams.iter().map(|stream| net.rate(*stream));
        let rate = rates.fold(f64::INFINITY, f64::min);
        let skipped: f64 = streams
            .iter()
            .map(|stream| net.flow(*stream).missing())
            .sum();
        let skipped = skipped / STUDENTS as f64;
        println!(
            "{title}: voices up to {voice:.0} ms late, pictures {picture:.0} ms, {rate:.2} Mbit/s, \
             {:.0} % missing",
            100.0 * skipped
        );
        assert!(voice < heard && picture < seen, "{title}");
        assert!(rate > 0.6 && skipped < missing, "{title}");
    }
}
