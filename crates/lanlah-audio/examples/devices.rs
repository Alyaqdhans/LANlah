//! Lists the devices of this computer and opens the usual ones for two seconds
//! without making a sound.
//!
//!     cargo run -p lanlah-audio --example devices

use std::sync::mpsc;
use std::time::{Duration, Instant};

use lanlah_audio::{Activation, Audio, Event, Hardware, Settings};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (sender, events) = mpsc::channel();
    let settings = Settings {
        volume: 0.0,
        activation: Activation::Always,
        ..Settings::default()
    };
    let started = Instant::now();
    let audio = Audio::start(settings, Hardware::Real, move |event| {
        // Nobody listens any more after two seconds.
        drop(sender.send((started.elapsed(), event)));
    })?;
    audio.list();
    audio.talk(true);
    let (mut packets, mut bytes, mut loudest) = (0, 0, 0.0_f32);
    let mut first = None;
    while let Some(left) = Duration::from_millis(2500).checked_sub(started.elapsed()) {
        let Ok((time, event)) = events.recv_timeout(left) else {
            break;
        };
        match event {
            Event::Devices(devices) => println!("after {time:?}: {devices:#?}"),
            Event::Packet(_, packet) => {
                first.get_or_insert(time);
                packets += 1;
                bytes += packet.data.len();
            }
            Event::Levels { own, .. } => loudest = loudest.max(own.loudness),
            other => println!("after {time:?}: {other:?}"),
        }
    }
    println!(
        "first packet after {first:?}, {packets} packets, {bytes} bytes, loudness up to {loudest:.2}"
    );
    Ok(())
}
