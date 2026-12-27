//! A network in which time is simulated.
//!
//! Real QUIC endpoints talk to each other over lines that have a rate, a buffer
//! and a delay, and that lose packets or hold them up. Nobody waits for
//! anything, so a minute of talking is over in a moment, and it always goes the
//! same way.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use lanlah_wire::id::PeerId;
use lanlah_wire::identity::Identity;
use quinn_proto::congestion::CubicConfig;
use quinn_proto::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn_proto::{
    ClientConfig, Connection, ConnectionHandle, DatagramEvent, Dir, Endpoint, EndpointConfig,
    Event, ServerConfig, StreamEvent, StreamId, Transmit, TransportConfig,
};

use super::{
    Backlog, Cut, Director, Ear, Gauge, Hearing, LAYERS, LOOK, Meter, Place, STEPS, Urgency, View,
    conduct, need,
};
use crate::tls;

/// Time between two packets of a voice.
const VOICE: Duration = Duration::from_millis(20);
/// Size of a packet of a voice: 64 kbit/s and what is needed to place it.
const VOICE_SIZE: usize = 172;
/// Size of a packet of the sound of a stream: 128 kbit/s.
const SOUND_SIZE: usize = 332;
/// Bits per second and milliseconds of a voice that adapts to everybody who hears it, for
/// every step, and of what is heard next to a stream.
const VOICES: [(u32, u64); STEPS] = [(64_000, 20), (64_000, 20), (24_000, 40), (12_000, 60)];
const SOUNDS: [(u32, u64); STEPS] = [(128_000, 20), (48_000, 40), (48_000, 40), (24_000, 60)];
/// What is needed to place a piece of a sound.
const LABEL: usize = 12;
/// How often the director of a stream looks at everybody who watches.
const REHEARSAL: Duration = Duration::from_millis(100);
/// Time between two pictures of a video.
const PICTURE: Duration = Duration::from_micros(16_667);
/// Pictures that may wait before new ones are skipped.
const PICTURES: usize = 3;
/// What is asked for at once of a file that comes in pieces.
const PIECE: usize = 1024 * 1024;
/// How exact the timers of the computers are.
const TICK: Duration = Duration::from_millis(1);
/// What everything that is sent starts with: when and by whom.
const HEAD: usize = 16;

/// A line in one direction.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line {
    /// Megabits per second.
    pub(super) rate: f64,
    /// How long packets queue at most before the line drops new ones.
    pub(super) buffer: Duration,
    /// Time to the other end.
    pub(super) delay: Duration,
    /// Share of the packets that get lost on the way.
    pub(super) loss: f64,
    /// How often per second everything is held up, as wireless networks do.
    pub(super) pauses: f64,
    /// How long it is held up at most.
    pub(super) pause: Duration,
    /// Time between two deliveries, as mobile networks do it.
    pub(super) batch: Duration,
}

impl Line {
    /// A line that does nothing unusual.
    pub(super) const fn new(rate: f64, buffer: u64, delay: u64) -> Self {
        Self {
            rate,
            buffer: Duration::from_millis(buffer),
            delay: Duration::from_micros(delay),
            loss: 0.0,
            pauses: 0.0,
            pause: Duration::ZERO,
            batch: Duration::ZERO,
        }
    }
}

struct Wire {
    line: Line,
    /// When everything in the queue has left.
    free: Instant,
    /// When the last packet arrives.
    arrival: Instant,
    /// When things are held up next.
    pause: Instant,
    dropped: u64,
}

/// What somebody sends to somebody else.
#[derive(Clone, Copy, Debug)]
pub(super) enum Load {
    /// A voice.
    Voice,
    /// What is heard next to a stream.
    Sound,
    /// A voice that adapts to everybody who hears it.
    Talk,
    /// The same for what is heard next to a stream.
    Music,
    /// A video of this many megabits per second.
    Video(f64),
    /// The pictures of a stream that adapts to everybody who watches it.
    Stream,
    /// As much as possible.
    File,
    /// The same in pieces of a megabyte, with pauses of up to this many milliseconds.
    Pieces(u64),
}

/// How a computer shares its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Style {
    /// Like everybody else.
    Cubic,
    /// Like LANlah.
    Steady,
}

/// Something that is being sent, and how it goes.
#[derive(Debug)]
pub(super) struct Flow {
    from: usize,
    to: usize,
    load: Load,
    stream: Option<StreamId>,
    /// What is left of a piece of a file.
    left: usize,
    /// Pictures that are not sent yet, how much of them is left, and since when.
    waiting: VecDeque<(StreamId, usize, Instant)>,
    /// Pictures that were sent since the beginning.
    number: i32,
    pub(super) sent: u64,
    pub(super) skipped: u64,
    pub(super) bytes: u64,
    /// How long everything that arrived was on its way.
    pub(super) delays: Vec<Duration>,
}

impl Flow {
    /// How long things were on their way, except for the given share of the slowest.
    pub(super) fn delay(&self, share: f64) -> Duration {
        let mut delays = self.delays.clone();
        delays.sort_unstable();
        let place = (delays.len() as f64 * share) as usize;
        delays
            .get(place.min(delays.len().saturating_sub(1)))
            .copied()
            .unwrap_or(Duration::MAX)
    }

    /// Share of what was sent that did not arrive.
    pub(super) fn missing(&self) -> f64 {
        (1.0 - self.delays.len() as f64 / self.sent.max(1) as f64).max(0.0)
    }

    /// Drops everything that waits.
    fn drop_waiting(&mut self, connection: &mut Connection) {
        self.skipped += self.waiting.len() as u64;
        for (id, ..) in self.waiting.drain(..) {
            let mut stream = connection.send_stream(id);
            stream.reset(0_u32.into()).expect("it is open");
        }
    }
}

struct Peer {
    connection: Connection,
    /// Hands over streams unless the connection does that itself.
    meter: Option<Meter>,
    other: usize,
    alarm: Option<Instant>,
    is_connected: bool,
    incoming: BTreeMap<StreamId, BytesMut>,
}

struct Host {
    id: PeerId,
    endpoint: Endpoint,
    keys: (Arc<QuicServerConfig>, Arc<QuicClientConfig>),
    style: Style,
    up: usize,
    down: usize,
    peers: BTreeMap<ConnectionHandle, Peer>,
}

enum What {
    /// A packet reaches the line down to a computer.
    Halfway(usize, usize, BytesMut),
    /// A packet arrives.
    Packet(usize, usize, BytesMut),
    Alarm(usize, ConnectionHandle),
    Turn(usize),
    /// The next picture of a stream is due.
    Picture(usize),
    /// Somebody looks at everybody who watches a stream.
    Rehearsal(usize),
    /// Somebody looks at everybody who hears them.
    Look(usize),
}

struct Entry {
    time: Instant,
    order: u64,
    what: What,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.time, self.order).cmp(&(other.time, other.order))
    }
}

/// Numbers that look random but are the same every time (`SplitMix64`).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    /// Between 0 and 1.
    fn share(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// What the random numbers begin with. `SEED` in the environment tries others.
fn seed() -> u64 {
    let seed = std::env::var("SEED").ok();
    seed.and_then(|seed| seed.parse().ok()).unwrap_or(7)
}

/// A stream that adapts to everybody who watches it.
struct Show {
    director: Director,
    /// The most bits per second.
    most: f64,
    from: usize,
    /// The ways to everybody who watches, and which pictures they get.
    seats: Vec<(usize, Place)>,
    /// What the layers look like.
    cuts: [Option<Cut>; LAYERS],
    /// Pictures so far.
    number: u32,
}

/// Somebody who talks to several others.
struct Talk {
    from: usize,
    listeners: Vec<Listener>,
}

/// Somebody who hears somebody else.
struct Listener {
    voice: usize,
    /// What they hear next to a stream.
    sound: Option<usize>,
    ear: Ear,
    /// When they got something else, and what.
    steps: Vec<(Instant, usize)>,
}

/// A network in which time is simulated.
pub(super) struct Net {
    start: Instant,
    pub(super) now: Instant,
    order: u64,
    agenda: BinaryHeap<Reverse<Entry>>,
    wires: Vec<Wire>,
    hosts: Vec<Host>,
    flows: Vec<Flow>,
    /// Those of which a piece was handed over completely.
    done: Vec<usize>,
    shows: Vec<Show>,
    talks: Vec<Talk>,
    random: Random,
    since: Instant,
}

impl Net {
    pub(super) fn new() -> Self {
        let start = Instant::now();
        Self {
            start,
            now: start,
            order: 0,
            agenda: BinaryHeap::new(),
            wires: Vec::new(),
            hosts: Vec::new(),
            flows: Vec::new(),
            done: Vec::new(),
            shows: Vec::new(),
            talks: Vec::new(),
            random: Random(seed()),
            since: start,
        }
    }

    /// Adds a line.
    pub(super) fn line(&mut self, line: Line) -> usize {
        self.wires.push(Wire {
            line,
            free: self.now,
            arrival: self.now,
            pause: self.now,
            dropped: 0,
        });
        self.wires.len() - 1
    }

    /// Changes a line while it is being used.
    pub(super) fn change(&mut self, wire: usize, line: Line) {
        self.wires[wire].line = line;
    }

    /// Adds a computer that sends over the first line and receives over the
    /// second one. Several computers can share lines.
    pub(super) fn host(&mut self, up: usize, down: usize, style: Style) -> usize {
        let identity = Identity::generate().expect("keys can be made");
        let keys = tls::configs(&identity).expect("the keys can be used");
        let mut server = ServerConfig::with_crypto(Arc::<QuicServerConfig>::clone(&keys.0));
        server.transport_config(Arc::new(transport(style, &Arc::default())));
        let seed = [self.hosts.len() as u8 + 1; 32];
        self.hosts.push(Host {
            id: identity.peer(),
            endpoint: Endpoint::new(
                Arc::new(EndpointConfig::default()),
                Some(Arc::new(server)),
                true,
                Some(seed),
            ),
            keys,
            style,
            up,
            down,
            peers: BTreeMap::new(),
        });
        self.hosts.len() - 1
    }

    /// How many computers there are.
    pub(super) const fn count(&self) -> usize {
        self.hosts.len()
    }

    fn address(host: usize) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::new(10, 0, 0, host as u8 + 1), 4000))
    }

    /// Connects two computers.
    pub(super) fn connect(&mut self, from: usize, to: usize) {
        let name = tls::server_name(self.hosts[to].id);
        let host = &mut self.hosts[from];
        let gauge = Arc::default();
        let mut client = ClientConfig::new(Arc::<QuicClientConfig>::clone(&host.keys.1));
        client.transport_config(Arc::new(transport(host.style, &gauge)));
        let (handle, connection) = host
            .endpoint
            .connect(self.now, client, Self::address(to), &name)
            .expect("the settings are fine");
        let meter = (host.style == Style::Steady).then(|| Meter::new(gauge, self.now));
        host.peers.insert(handle, Peer::new(connection, meter, to));
        self.drive(from, handle);
        let patience = self.now + Duration::from_secs(5);
        while self.handle(from, to).is_none() || self.handle(to, from).is_none() {
            assert!(self.now < patience, "the computers cannot connect");
            self.step();
        }
    }

    /// The connection of a computer to another one.
    fn handle(&self, from: usize, to: usize) -> Option<ConnectionHandle> {
        self.hosts[from]
            .peers
            .iter()
            .find(|(_, peer)| peer.other == to && peer.is_connected)
            .map(|(handle, _)| *handle)
    }

    /// Starts to send something.
    pub(super) fn send(&mut self, from: usize, to: usize, load: Load) -> usize {
        let flow = self.add(from, to, load);
        // Nobody starts at exactly the same time.
        let wait = VOICE.mul_f64(self.random.share());
        self.plan(self.now + wait, What::Turn(flow));
        flow
    }

    /// Somebody shows something, and everybody knows about it.
    fn begin_show(&self) {
        for peer in self.hosts.iter().flat_map(|host| host.peers.values()) {
            if let Some(meter) = &peer.meter {
                meter.gauge().set_gently(true);
            }
        }
    }

    fn add(&mut self, from: usize, to: usize, load: Load) -> usize {
        if matches!(load, Load::Video(_)) {
            self.begin_show();
        }
        self.flows.push(Flow {
            from,
            to,
            load,
            stream: None,
            left: 0,
            waiting: VecDeque::new(),
            number: 0,
            sent: 0,
            skipped: 0,
            bytes: 0,
            delays: Vec::new(),
        });
        self.flows.len() - 1
    }

    /// Starts a stream that others watch, and returns the ways to them.
    pub(super) fn stream(&mut self, from: usize, viewers: &[usize], most: f64) -> Vec<usize> {
        let show = self.shows.len();
        self.shows.push(Show {
            director: Director::default(),
            most: most * 1e6,
            from,
            seats: Vec::new(),
            cuts: [None; LAYERS],
            number: 0,
        });
        self.begin_show();
        let flows = viewers.iter().map(|to| self.watch(show, *to)).collect();
        self.plan(self.now, What::Rehearsal(show));
        // Nobody starts at exactly the same time.
        let wait = PICTURE.mul_f64(self.random.share());
        self.plan(self.now + wait, What::Picture(show));
        flows
    }

    /// Somebody begins to watch a stream. Returns the way to them.
    pub(super) fn watch(&mut self, show: usize, viewer: usize) -> usize {
        let flow = self.add(self.shows[show].from, viewer, Load::Stream);
        let place = Place::new(self.now);
        self.shows[show].seats.push((flow, place));
        self.direct(show);
        flow
    }

    /// Somebody talks to others, with a voice that adapts to every one of them. Returns the
    /// ways to them.
    pub(super) fn talk(&mut self, from: usize, to: &[usize]) -> Vec<usize> {
        let voices = to.iter().map(|to| self.send(from, *to, Load::Talk));
        let voices: Vec<_> = voices.collect();
        let listeners = voices.iter().map(|voice| Listener {
            voice: *voice,
            sound: None,
            ear: Ear::new(self.now),
            steps: vec![(self.now, 0)],
        });
        let listeners = listeners.collect();
        self.plan(self.now + LOOK, What::Look(self.talks.len()));
        self.talks.push(Talk { from, listeners });
        voices
    }

    /// What somebody shows can be heard by everybody who hears their voice. Returns the ways
    /// to them.
    pub(super) fn music(&mut self, talk: usize) -> Vec<usize> {
        let from = self.talks[talk].from;
        let voices: Vec<_> = self.talks[talk].listeners.iter().map(|l| l.voice).collect();
        let to: Vec<_> = voices.iter().map(|voice| self.flows[*voice].to).collect();
        let sounds = to.iter().map(|to| self.send(from, *to, Load::Music));
        let sounds: Vec<_> = sounds.collect();
        for (listener, sound) in self.talks[talk].listeners.iter_mut().zip(&sounds) {
            listener.sound = Some(*sound);
        }
        sounds
    }

    fn listener(&self, flow: usize) -> &Listener {
        let mut listeners = self.talks.iter().flat_map(|talk| &talk.listeners);
        let is_way = |listener: &&Listener| listener.voice == flow || listener.sound == Some(flow);
        listeners.find(is_way).expect("it adapts")
    }

    /// For how many seconds the sound that is sent on this way had every weight, and how
    /// often it changed, since everything was forgotten.
    pub(super) fn steps(&self, flow: usize) -> ([f64; STEPS], usize) {
        let steps = &self.listener(flow).steps;
        let mut times = [0.0; STEPS];
        let mut changes = 0;
        for (place, (begin, step)) in steps.iter().enumerate() {
            let end = steps.get(place + 1).map_or(self.now, |(time, _)| *time);
            times[*step] += end
                .saturating_duration_since(self.since.max(*begin))
                .as_secs_f64();
            changes += usize::from(place > 0 && *begin >= self.since);
        }
        (times, changes)
    }

    /// The layer whose pictures are sent on this way.
    pub(super) fn layer(&self, flow: usize) -> usize {
        let seats = self.shows.iter().flat_map(|show| &show.seats);
        let mut seats = seats.filter(|(other, _)| *other == flow);
        seats.next().expect("it is a stream").1.layer()
    }

    pub(super) fn flow(&self, flow: usize) -> &Flow {
        &self.flows[flow]
    }

    /// Megabits per second that arrived.
    pub(super) fn rate(&self, flow: usize) -> f64 {
        let seconds = (self.now - self.since).as_secs_f64();
        self.flows[flow].bytes as f64 * 8.0 / seconds / 1e6
    }

    /// Forgets how everything went so far.
    pub(super) fn forget(&mut self) {
        self.since = self.now;
        for flow in &mut self.flows {
            flow.sent = 0;
            flow.skipped = 0;
            flow.bytes = 0;
            flow.delays.clear();
        }
        for wire in &mut self.wires {
            wire.dropped = 0;
        }
    }

    /// Lets time pass.
    pub(super) fn run(&mut self, time: Duration) {
        let end = self.now + time;
        while self
            .agenda
            .peek()
            .is_some_and(|Reverse(entry)| entry.time <= end)
        {
            self.step();
        }
        self.now = end;
    }

    /// Prints how everything went: the ways with the same kind of thing together, each
    /// number that of the one with the most trouble.
    pub(super) fn print(&self, title: &str) {
        println!("\n{title}");
        let mut kinds: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (number, flow) in self.flows.iter().enumerate() {
            kinds
                .entry(format!("{:?}", flow.load))
                .or_default()
                .push(number);
        }
        for (kind, flows) in kinds {
            let rates = flows.iter().map(|flow| self.rate(*flow));
            let slowest = rates.clone().fold(f64::INFINITY, f64::min);
            let all: f64 = rates.sum();
            print!(
                "  {:2} {kind:<10} {slowest:6.2} Mbit/s, together {all:6.1}",
                flows.len()
            );
            let flows = flows.iter().map(|flow| &self.flows[*flow]);
            let mut flows = flows.filter(|flow| !flow.delays.is_empty()).peekable();
            if flows.peek().is_some() {
                let worst = |share| {
                    let delays = flows.clone().map(|flow| flow.delay(share));
                    delays.max().unwrap_or_default().as_secs_f64() * 1000.0
                };
                let missing = flows.clone().map(Flow::missing).fold(0.0, f64::max);
                print!(
                    ", delay {:5.1} {:5.1} {:5.1} ms, missing {:4.1} %",
                    worst(0.5),
                    worst(0.99),
                    worst(1.0),
                    missing * 100.0
                );
            }
            println!();
        }
        for (number, wire) in self.wires.iter().enumerate() {
            if wire.dropped > 0 {
                println!("  line {number} dropped {}", wire.dropped);
            }
        }
    }

    fn plan(&mut self, time: Instant, what: What) {
        self.order += 1;
        let order = self.order;
        self.agenda.push(Reverse(Entry { time, order, what }));
    }

    fn step(&mut self) {
        let Some(Reverse(entry)) = self.agenda.pop() else {
            return;
        };
        self.now = self.now.max(entry.time);
        match entry.what {
            What::Halfway(from, to, data) => {
                if let Some(time) = self.pass(self.hosts[to].down, data.len()) {
                    self.plan(time, What::Packet(from, to, data));
                }
            }
            What::Packet(from, to, data) => self.receive(from, to, data),
            What::Alarm(host, handle) => {
                let peer = self.hosts[host].peers.get_mut(&handle).expect("it exists");
                if peer.alarm != Some(entry.time) {
                    // The connection has changed its mind.
                    return;
                }
                peer.alarm = None;
                if peer
                    .connection
                    .poll_timeout()
                    .is_some_and(|time| time <= self.now)
                {
                    peer.connection.handle_timeout(self.now);
                }
                self.drive(host, handle);
            }
            What::Turn(flow) => self.turn(flow),
            What::Picture(show) => self.picture(show),
            What::Rehearsal(show) => {
                self.direct(show);
                self.plan(self.now + REHEARSAL, What::Rehearsal(show));
            }
            What::Look(talk) => {
                self.look(talk);
                self.plan(self.now + LOOK, What::Look(talk));
            }
        }
    }

    fn receive(&mut self, from: usize, to: usize, data: BytesMut) {
        let mut answer = Vec::new();
        let host = &mut self.hosts[to];
        let event =
            host.endpoint
                .handle(self.now, Self::address(from), None, None, data, &mut answer);
        match event {
            Some(DatagramEvent::NewConnection(incoming)) => {
                let gauge = Arc::default();
                let mut server =
                    ServerConfig::with_crypto(Arc::<QuicServerConfig>::clone(&host.keys.0));
                server.transport_config(Arc::new(transport(host.style, &gauge)));
                let (handle, connection) = host
                    .endpoint
                    .accept(incoming, self.now, &mut answer, Some(Arc::new(server)))
                    .expect("the computers understand each other");
                let meter = (host.style == Style::Steady).then(|| Meter::new(gauge, self.now));
                host.peers
                    .insert(handle, Peer::new(connection, meter, from));
                self.drive(to, handle);
            }
            Some(DatagramEvent::ConnectionEvent(handle, event)) => {
                if let Some(peer) = host.peers.get_mut(&handle) {
                    peer.connection.handle_event(event);
                    self.drive(to, handle);
                }
            }
            Some(DatagramEvent::Response(transmit)) => self.transmit(to, from, &transmit, &answer),
            None => {}
        }
    }

    /// Puts packets onto the lines.
    fn transmit(&mut self, from: usize, to: usize, transmit: &Transmit, data: &[u8]) {
        let data = &data[..transmit.size];
        for packet in data.chunks(transmit.segment_size.unwrap_or(transmit.size).max(1)) {
            if let Some(time) = self.pass(self.hosts[from].up, packet.len()) {
                self.plan(time, What::Halfway(from, to, BytesMut::from(packet)));
            }
        }
    }

    /// When a packet arrives at the other end of a line, if it does.
    fn pass(&mut self, wire: usize, size: usize) -> Option<Instant> {
        let time = self.now;
        let wire = &mut self.wires[wire];
        let line = wire.line;
        if line.pauses > 0.0 && time >= wire.pause {
            let gap = 2.0 * self.random.share() / line.pauses;
            wire.pause = time + Duration::from_secs_f64(gap);
            wire.free = wire.free.max(time) + line.pause.mul_f64(self.random.share());
        }
        if wire.free.saturating_duration_since(time) > line.buffer {
            wire.dropped += 1;
            return None;
        }
        // What a packet weighs on the line includes the headers of IP and UDP.
        let weight = (size + 28) as f64 * 8.0 / (line.rate * 1e6);
        wire.free = wire.free.max(time) + Duration::from_secs_f64(weight);
        if self.random.share() < line.loss {
            return None;
        }
        let mut arrival = wire.free + line.delay;
        if !line.batch.is_zero() {
            let batches = (arrival - self.start)
                .as_nanos()
                .div_ceil(line.batch.as_nanos());
            arrival = self.start + line.batch * batches as u32;
        }
        wire.arrival = wire.arrival.max(arrival);
        Some(wire.arrival)
    }

    /// Time since the network was made.
    fn stamp(&self) -> u64 {
        (self.now - self.start).as_nanos() as u64
    }

    fn head(&self, flow: usize) -> [u8; HEAD] {
        let mut head = [0; HEAD];
        head[..8].copy_from_slice(&self.stamp().to_le_bytes());
        head[8..].copy_from_slice(&(flow as u64).to_le_bytes());
        head
    }

    /// Notes that something arrived.
    fn arrived(&mut self, head: &[u8], size: usize) {
        let number = |range| u64::from_le_bytes(<[u8; 8]>::try_from(&head[range]).unwrap());
        let sent = self.start + Duration::from_nanos(number(0..8));
        let flow = &mut self.flows[number(8..16) as usize];
        flow.bytes += size as u64;
        if sent >= self.since {
            flow.delays.push(self.now - sent);
        }
    }

    /// The next packet of a voice or picture of a video is due.
    fn turn(&mut self, number: usize) {
        let head = self.head(number);
        let Flow { from, to, load, .. } = self.flows[number];
        let (step, is_doubled) = match load {
            Load::Talk | Load::Music => {
                let ear = self.listener(number).ear;
                (ear.step(), ear.is_doubled())
            }
            _ => (0, false),
        };
        let handle = self.handle(from, to).expect("they are connected");
        let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
        let flow = &mut self.flows[number];
        match load {
            Load::Voice | Load::Sound => {
                let mut data = head.to_vec();
                let is_voice = matches!(load, Load::Voice);
                data.resize(if is_voice { VOICE_SIZE } else { SOUND_SIZE }, 0);
                flow.sent += 1;
                peer.connection
                    .datagrams()
                    .send(data.into(), true)
                    .expect("voices fit into a packet");
                self.plan(self.now + VOICE, What::Turn(number));
            }
            Load::Talk | Load::Music => {
                let steps = if matches!(load, Load::Talk) {
                    VOICES
                } else {
                    SOUNDS
                };
                let (bits, milliseconds) = steps[step];
                let size = u64::from(bits) * milliseconds / 8000 * (1 + u64::from(is_doubled));
                let mut data = head.to_vec();
                data.resize(size as usize + LABEL, 0);
                flow.sent += 1;
                peer.connection
                    .datagrams()
                    .send(data.into(), true)
                    .expect("sounds fit into a packet");
                let wait = Duration::from_millis(milliseconds);
                self.plan(self.now + wait, What::Turn(number));
            }
            Load::Video(rate) => {
                flow.sent += 1;
                let stream = (flow.waiting.len() < PICTURES)
                    .then(|| peer.connection.streams().open(Dir::Uni))
                    .flatten();
                if let Some(id) = stream {
                    let size = (rate * 1e6 / 8.0 * PICTURE.as_secs_f64()) as usize;
                    let mut stream = peer.connection.send_stream(id);
                    // Older pictures go first.
                    stream
                        .set_priority(i32::MAX - flow.number)
                        .expect("it is open");
                    stream.write(&head).expect("there is space");
                    flow.number += 1;
                    flow.waiting.push_back((id, size - HEAD, self.now));
                } else {
                    flow.skipped += 1;
                }
                self.plan(self.now + PICTURE, What::Turn(number));
            }
            Load::Stream => {}
            Load::File | Load::Pieces(_) => {
                let id = peer.connection.streams().open(Dir::Uni);
                flow.stream = id;
                flow.left = match load {
                    Load::Pieces(_) => PIECE,
                    _ => usize::MAX,
                };
                let mut stream = peer
                    .connection
                    .send_stream(id.expect("few streams are open"));
                stream.set_priority(-10).expect("it is open");
                stream.write(&head).expect("there is space");
            }
        }
        self.drive(from, handle);
    }

    /// Looks at everybody who hears somebody, and decides what they get.
    fn look(&mut self, number: usize) {
        let now = self.now;
        let from = self.talks[number].from;
        let mut listeners = std::mem::take(&mut self.talks[number].listeners);
        let hearings = listeners.iter().map(|listener| {
            let handle = self.handle(from, self.flows[listener.voice].to);
            let handle = handle.expect("they are connected");
            let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
            let path = peer.connection.stats().path;
            let load = |steps: [(u32, u64); STEPS]| {
                steps.map(|(bits, length)| need(bits, Duration::from_millis(length)))
            };
            let mut needs = load(VOICES);
            if listener.sound.is_some() {
                for (need, sound) in needs.iter_mut().zip(load(SOUNDS)) {
                    *need += sound;
                }
            }
            Hearing {
                needs,
                round_trip: path.rtt,
                sent: path.sent_packets,
                lost: path.lost_packets,
                rate: peer.meter.as_ref().and_then(|m| m.gauge().limit(now)),
                is_active: true,
            }
        });
        let hearings: Vec<_> = hearings.collect();
        let ears = listeners.iter_mut().map(|listener| &mut listener.ear);
        conduct(now, &mut ears.zip(hearings).collect::<Vec<_>>());
        for listener in &mut listeners {
            let step = listener.ear.step();
            if listener.steps.last().is_some_and(|(_, last)| *last != step) {
                listener.steps.push((now, step));
            }
        }
        self.talks[number].listeners = listeners;
    }

    /// Looks at everybody who watches a stream, and decides what they get.
    fn direct(&mut self, number: usize) {
        let now = self.now;
        let from = self.shows[number].from;
        let flows: Vec<_> = self.shows[number].seats.iter().map(|seat| seat.0).collect();
        let views = flows.into_iter().map(|flow| {
            let handle = self.handle(from, self.flows[flow].to).expect("connected");
            let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
            let flow = &mut self.flows[flow];
            let meter = peer.meter.as_ref().expect("streams only know this style");
            let waiting = &flow.waiting;
            let view = View {
                rate: meter.gauge().read().average_rate(),
                backlog: Backlog {
                    bytes: waiting.iter().map(|(_, left, _)| left).sum(),
                    age: waiting
                        .front()
                        .map_or(Duration::ZERO, |first| now - first.2),
                },
            };
            if view.is_hopeless() {
                flow.drop_waiting(&mut peer.connection);
            }
            view
        });
        let views: Vec<_> = views.collect();
        let show = &mut self.shows[number];
        let places = show.seats.iter_mut().map(|(_, place)| place);
        let mut everybody: Vec<_> = places.zip(views).collect();
        let cuts = show.director.direct(now, &mut everybody, show.most);
        // A start that was asked for before may still have to be made.
        for (cut, before) in show.cuts.iter_mut().zip(cuts) {
            let is_waiting = cut.is_some_and(|cut| cut.is_start);
            *cut = before;
            if let Some(cut) = cut {
                cut.is_start |= is_waiting;
            }
        }
    }

    /// Encodes the next picture of every layer of a stream and sends it to everybody.
    fn picture(&mut self, number: usize) {
        let now = self.now;
        self.plan(now + PICTURE, What::Picture(number));
        self.shows[number].number += 1;
        // Now and then everything looks different.
        let is_new = self.shows[number].number.is_multiple_of(300);
        for layer in 0..LAYERS {
            let show = &mut self.shows[number];
            let Some(cut) = &mut show.cuts[layer] else {
                continue;
            };
            let is_start = std::mem::take(&mut cut.is_start);
            // Pictures differ in size.
            let mut size = cut.bits / 8.0 * PICTURE.as_secs_f64() * (0.5 + self.random.share());
            if is_start || is_new {
                size *= 6.0;
            }
            let from = show.from;
            let seats = show.seats.iter_mut();
            let seats = seats.filter(|(_, place)| place.layer() == layer);
            let takers: Vec<_> = seats
                .map(|(flow, place)| (*flow, place.takes(layer, is_start)))
                .collect();
            for (flow, takes) in takers {
                self.flows[flow].sent += 1;
                if takes {
                    self.deliver(from, flow, size as usize, is_start);
                }
            }
        }
    }

    /// Sends a picture of a stream to somebody.
    fn deliver(&mut self, from: usize, flow: usize, size: usize, is_start: bool) {
        let head = self.head(flow);
        let handle = self.handle(from, self.flows[flow].to).expect("connected");
        let peer = self.hosts[from].peers.get_mut(&handle).expect("it exists");
        let flow = &mut self.flows[flow];
        if is_start {
            flow.drop_waiting(&mut peer.connection);
        }
        let id = peer.connection.streams().open(Dir::Uni);
        let id = id.expect("few are open");
        let mut stream = peer.connection.send_stream(id);
        let priority = i32::MAX - flow.number;
        stream.set_priority(priority).expect("it is open");
        stream.write(&head).expect("there is space");
        flow.number += 1;
        flow.waiting
            .push_back((id, size.max(HEAD + 1) - HEAD, self.now));
        self.drive(from, handle);
    }

    /// Lets a connection do everything it wants to do now.
    fn drive(&mut self, host: usize, handle: ConnectionHandle) {
        let mut wait;
        loop {
            let mut is_busy = false;
            let Host {
                endpoint, peers, ..
            } = &mut self.hosts[host];
            let peer = peers.get_mut(&handle).expect("it exists");
            while let Some(event) = peer.connection.poll_endpoint_events() {
                if let Some(event) = endpoint.handle_event(handle, event) {
                    peer.connection.handle_event(event);
                }
                is_busy = true;
            }
            while let Some(event) = self.peer(host, handle).connection.poll() {
                self.react(host, handle, event);
                is_busy = true;
            }
            wait = self.feed(host, handle);
            for flow in std::mem::take(&mut self.done) {
                let Load::Pieces(pause) = self.flows[flow].load else {
                    continue;
                };
                let pause = Duration::from_millis(pause).mul_f64(self.random.share());
                self.plan(self.now + pause, What::Turn(flow));
            }
            let mut data = Vec::new();
            let now = self.now;
            while let Some(transmit) = self
                .peer(host, handle)
                .connection
                .poll_transmit(now, 10, &mut data)
            {
                let to = self.peer(host, handle).other;
                self.transmit(host, to, &transmit, &data);
                data.clear();
                is_busy = true;
            }
            if !is_busy {
                break;
            }
        }
        let start = self.start;
        let wait = wait.map(|wait| self.now + wait);
        let peer = self.peer(host, handle);
        let time = [wait, peer.connection.poll_timeout()];
        if let Some(time) = time.into_iter().flatten().min() {
            let ticks = (time - start).as_nanos().div_ceil(TICK.as_nanos()) as u32;
            let time = start + TICK * ticks;
            if peer.alarm != Some(time) {
                peer.alarm = Some(time);
                self.plan(time, What::Alarm(host, handle));
            }
        }
    }

    fn peer(&mut self, host: usize, handle: ConnectionHandle) -> &mut Peer {
        self.hosts[host].peers.get_mut(&handle).expect("it exists")
    }

    /// Hands pictures and files to the connection as long as it takes more, and
    /// says when to do that again.
    fn feed(&mut self, host: usize, handle: ConnectionHandle) -> Option<Duration> {
        const CHUNK: Bytes = Bytes::from_static(&[0; 65_536]);
        let peer = self.hosts[host].peers.get_mut(&handle).expect("it exists");
        let to = peer.other;
        // What fits into a packet next to the numbers of the stream.
        let packet = peer.connection.datagrams().max_size().unwrap_or(1200) - 16;
        let mut flows: Vec<_> = self
            .flows
            .iter_mut()
            .enumerate()
            .filter(|(_, flow)| flow.from == host && flow.to == to)
            .collect();
        loop {
            let picture = flows
                .iter_mut()
                .find_map(|(_, flow)| flow.waiting.front_mut());
            let (id, left, urgency) = if let Some((id, left, _)) = picture {
                (*id, left, Urgency::Urgent)
            } else {
                let mut files = flows.iter_mut().filter(|(_, flow)| flow.left > 0);
                let (_, file) = files.next()?;
                (file.stream?, &mut file.left, Urgency::Patient)
            };
            let mut size = *left;
            if let Some(meter) = &mut peer.meter {
                let packets = meter.packets(self.now, packet, urgency);
                if packets == 0 {
                    return Some(meter.wait(packet, urgency));
                }
                size = size.min(packets * packet);
            }
            size = size.min(CHUNK.len());
            let mut stream = peer.connection.send_stream(id);
            let written = match stream.write_chunks(&mut [CHUNK.slice(..size)]) {
                Ok(written) => written.bytes,
                Err(_) => return None,
            };
            if let Some(meter) = &mut peer.meter {
                meter.spend(written, urgency);
            }
            *left -= written;
            if *left == 0 {
                stream.finish().expect("it is open");
                for (number, flow) in &mut flows {
                    flow.waiting.retain(|(_, left, _)| *left > 0);
                    if flow.stream == Some(id) {
                        flow.stream = None;
                        self.done.push(*number);
                    }
                }
            }
        }
    }

    fn react(&mut self, host: usize, handle: ConnectionHandle, event: Event) {
        match event {
            Event::Connected => self.peer(host, handle).is_connected = true,
            Event::ConnectionLost { reason } => panic!("a connection was lost: {reason}"),
            Event::DatagramReceived => {
                while let Some(data) = self.peer(host, handle).connection.datagrams().recv() {
                    self.arrived(&data, data.len());
                }
            }
            Event::Stream(StreamEvent::Opened { dir: Dir::Uni }) => {
                while let Some(id) = self
                    .peer(host, handle)
                    .connection
                    .streams()
                    .accept(Dir::Uni)
                {
                    self.read(host, handle, id);
                }
            }
            Event::Stream(StreamEvent::Readable { id }) => self.read(host, handle, id),
            _ => {}
        }
    }

    fn read(&mut self, host: usize, handle: ConnectionHandle, id: StreamId) {
        let peer = self.peer(host, handle);
        let mut received = 0;
        let mut is_finished = false;
        let mut stream = peer.connection.recv_stream(id);
        let Ok(mut chunks) = stream.read(true) else {
            return;
        };
        let head = peer.incoming.entry(id).or_default();
        loop {
            match chunks.next(usize::MAX) {
                Ok(Some(chunk)) => {
                    received += chunk.bytes.len();
                    let missing = (HEAD - head.len()).min(chunk.bytes.len());
                    head.extend_from_slice(&chunk.bytes[..missing]);
                }
                Ok(None) => {
                    is_finished = true;
                    break;
                }
                Err(_) => break,
            }
        }
        let _ = chunks.finalize();
        let head = head.clone();
        if head.len() < HEAD {
            return;
        }
        if is_finished {
            self.peer(host, handle).incoming.remove(&id);
            self.arrived(&head, received);
        } else {
            let flow = u64::from_le_bytes(<[u8; 8]>::try_from(&head[8..]).unwrap());
            self.flows[flow as usize].bytes += received as u64;
        }
    }
}

impl Peer {
    fn new(connection: Connection, meter: Option<Meter>, other: usize) -> Self {
        Self {
            connection,
            meter,
            other,
            alarm: None,
            is_connected: false,
            incoming: BTreeMap::new(),
        }
    }
}

fn transport(style: Style, gauge: &Arc<Gauge>) -> TransportConfig {
    let mut transport = super::transport(gauge);
    if style == Style::Cubic {
        transport
            .ack_frequency_config(None)
            .congestion_controller_factory(Arc::new(CubicConfig::default()));
    }
    transport
}
