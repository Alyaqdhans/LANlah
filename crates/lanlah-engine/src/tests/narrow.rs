//! Somebody whose connection is too weak for a good voice.

use std::collections::VecDeque;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{Client, meeting_point};
use crate::{Command, Event, Serving};

/// The longest that packets wait in front of the line. Others are dropped.
const QUEUE: Duration = Duration::from_millis(400);

/// A line to somebody that only carries so much. Nothing is in the way of their answers.
struct Line {
    port: u16,
    /// Bits per second.
    rate: Arc<AtomicU32>,
    is_over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Line {
    /// A line to a port of this computer. Whoever sends something to its own port gets there.
    fn to(port: u16, rate: u32) -> Self {
        let socket = || {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            socket.set_nonblocking(true).unwrap();
            socket
        };
        let (front, back) = (socket(), socket());
        let own = front.local_addr().unwrap().port();
        let rate = Arc::new(AtomicU32::new(rate));
        let is_over = Arc::new(AtomicBool::new(false));
        let thread = {
            let (rate, is_over) = (Arc::clone(&rate), Arc::clone(&is_over));
            thread::spawn(move || carry(&front, &back, port, &rate, &is_over))
        };
        Self {
            port: own,
            rate,
            is_over,
            thread: Some(thread),
        }
    }

    fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Relaxed);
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

fn carry(front: &UdpSocket, back: &UdpSocket, port: u16, rate: &AtomicU32, is_over: &AtomicBool) {
    let there = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut here = None;
    let mut waiting: VecDeque<(Instant, Vec<u8>)> = VecDeque::new();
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
            here = Some(from);
            free = free.max(now);
            if free - now < QUEUE {
                let bits = (data.len() + 28) as f64 * 8.0;
                free += Duration::from_secs_f64(bits / f64::from(rate.load(Ordering::Relaxed)));
                waiting.push_back((free, data));
            }
        }
        while let Some((data, _)) = receive(back) {
            if let Some(here) = here {
                drop(front.send_to(&data, here));
            }
        }
        while let Some((_, data)) = waiting.pop_front_if(|(time, _)| *time <= now) {
            drop(back.send_to(&data, there));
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
    line.set_rate(60_000);
    anna.settings.voice.adapts = false;
    anna.send(Command::Configure(Box::new(anna.settings.clone())));
    anna.send(Command::Mute(true));
    anna.send(Command::Mute(false));
    thread::sleep(Duration::from_secs(4));
    while let Ok(event) = anna.events.try_recv() {
        assert!(
            !matches!(event, Event::Servings(all) if all.iter().any(|(_, one)| one.is_lighter))
        );
    }
}
