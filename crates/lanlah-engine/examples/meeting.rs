//! One participant of a meeting, without a window, for measurements.
//!
//! ```text
//! cargo run -p lanlah-engine --example meeting -- \
//!     <folder> <number> <count> <who shows> <who sends> <begin> <seconds> [network]
//! ```
//!
//! Everybody is a program of its own, so each of them can be given a network that is as
//! slow as wanted. `scripts/meeting.py` does that and prints how it went, and
//! `scripts/pair.py` does the same with two real computers. The one with
//! the number 0 brings all of them together in a group. They join its voice, in which
//! everybody ticks like a clock, and watch whatever others show. Whoever sends has a large
//! file for the others, for instance `0:200` a file of 200 megabytes from the first one.
//! Some seconds of all that are measured, beginning at a certain time (in seconds since
//! 1970): how late ticks are heard, how old pictures are when they can be seen, how long it takes
//! to encode and to decode them, and how fast files arrive. With `LANLAH_ALONE`, nobody hands on what they watch. `LANLAH_HEIGHT` and
//! `LANLAH_MEGABITS` say how large pictures may be, and `LANLAH_ADDRESS` where somebody is who
//! cannot be found.
//!
//! Ticks alone are too short to be words. So nobody seems to talk, and then LANlah holds everything
//! back until a show does not stutter any more. With `LANLAH_HUM`, there is a hum below the ticks,
//! which counts as talking. With `LANLAH_CLASS`, all of them are in a class, in which only the one
//! with the number 0 may speak and show something. It says how many others get the word after a
//! while. They switch their microphone on then, and hum.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::error::Error;
use std::f64::consts::TAU;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lanlah_engine::settings::{Activation, Noise};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{GroupKind, Order, Right, Until};
use lanlah_engine::{Command, Connection, Draft, Engine, Event, FileState, Format};
use lanlah_engine::{Hardware, Kind, Label, Makings, Passing, Paths, Planes};
use lanlah_engine::{Scene, Scenery, Settings, Shows, Size, Surroundings, Target, Viewer};
use lanlah_punctual::Turn;
use tokio::sync::mpsc::UnboundedReceiver;

/// Samples per second.
const RATE: f64 = 48_000.0;
/// Seconds between two ticks of somebody, and how long one of them is.
const BEAT: f64 = 0.5;
const TICK: f64 = 0.02;
/// Samples that are looked at together to hear a tick: 5 ms.
const WINDOW: usize = 240;
/// How loud a tick is, and how loud it has to be to be heard.
const LOUD: f64 = 0.4;
const AUDIBLE: f64 = 0.15;
/// How loud and how high somebody hums. That is too far from all ticks to be one.
const HUM: f64 = 0.06;
const LOW: f64 = 180.0;
/// Milliseconds after which a picture is not old, but unreadable.
const NONSENSE: f64 = 10_000.0;
/// Labels count this many milliseconds before they begin again.
const ROUND: u32 = 1 << 24;
/// How high pictures are, and how many megabits per second they may have, if nothing else was
/// said. They are small enough for one computer to play all roles, and still fill any line.
const HEIGHT: u16 = 360;
const MEGABITS: u16 = 12;
/// Where they look for each other. Somebody may have LANlah open on the same computer or in the same
/// network, and must not meet any of them.
const DISCOVERY: u16 = 47_201;
/// How long participants stay after the measurement, so that nobody misses the end.
const GOODBYE: f64 = 2.0;
/// How long before the measurement files are sent. By then, all of them are on their way.
const EARLY: f64 = 6.0;
/// How long before it somebody in a class gets the word.
const WORD: f64 = 12.0;

/// Seconds since 1970.
fn seconds() -> f64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0.0, |time| time.as_secs_f64())
}

/// A number that was given from outside, or the usual one.
fn given(name: &str, usual: u16) -> u16 {
    let number = std::env::var(name).ok().and_then(|text| text.parse().ok());
    number.unwrap_or(usual)
}

/// How many others get the word in a class. Nothing if everybody may speak.
fn students() -> Option<usize> {
    let students = std::env::var("LANLAH_CLASS").ok()?;
    students.parse().ok()
}

/// Whether somebody speaks while everything is measured.
fn speaks(number: usize) -> bool {
    students().is_none_or(|students| number <= students)
}

/// The sound of somebody's ticks.
const fn pitch(number: usize) -> f64 {
    1100.0 + 400.0 * number as f64
}

/// What others hear of somebody.
struct Clockwork {
    number: usize,
    count: usize,
    hums: bool,
}

impl Clockwork {
    /// Seconds since the last tick at a certain time.
    fn since(&self, time: f64) -> f64 {
        // Nobody ticks at the same time as somebody else.
        (time - BEAT * self.number as f64 / self.count as f64).rem_euclid(BEAT)
    }

    fn sound(&self, time: f64) -> f64 {
        let since = self.since(time);
        let hum = if self.hums {
            (time * LOW * TAU).sin() * HUM
        } else {
            0.0
        };
        if since < TICK {
            hum + (since * pitch(self.number) * TAU).sin() * LOUD
        } else {
            hum
        }
    }
}

/// How loud a pitch is in a few samples.
fn loudness(samples: &[f32], pitch: f64) -> f64 {
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (place, sample) in samples.iter().enumerate() {
        let (s, c) = (place as f64 / RATE * pitch * TAU).sin_cos();
        sine += f64::from(*sample) * s;
        cosine += f64::from(*sample) * c;
    }
    2.0 * f64::hypot(sine, cosine) / samples.len() as f64
}

/// Listens for the ticks of everybody else.
struct Listener {
    /// Whom to listen for, and when they were heard last.
    others: Vec<(Clockwork, f64)>,
    /// How late every tick was, in milliseconds, by who it was.
    late: BTreeMap<usize, Vec<f64>>,
    samples: Vec<f32>,
    /// When it is measured.
    from: f64,
    until: f64,
}

impl Listener {
    fn new(meeting: &Meeting) -> Self {
        let others = (0..meeting.count).filter(|number| *number != meeting.number);
        // In a class, nobody else can be heard.
        let others = others.filter(|number| speaks(*number));
        let count = meeting.count;
        let clockwork = |number| Clockwork {
            number,
            count,
            hums: false,
        };
        Self {
            others: others.map(|number| (clockwork(number), 0.0)).collect(),
            late: BTreeMap::new(),
            samples: Vec::new(),
            from: meeting.from,
            until: meeting.until,
        }
    }

    fn hear(&mut self, block: &[f32]) {
        // The time at which the first of the samples is played that were left over.
        let start = seconds() - self.samples.len() as f64 / RATE;
        self.samples.extend(block.iter().step_by(2));
        let windows = self.samples.len() / WINDOW;
        let (all, _) = self.samples.as_chunks::<WINDOW>();
        for (number, window) in all.iter().enumerate() {
            let time = start + (number * WINDOW) as f64 / RATE;
            for (clockwork, heard) in &mut self.others {
                // The same tick is not heard twice.
                let is_new = time - *heard > BEAT / 2.0;
                if is_new && loudness(window, pitch(clockwork.number)) > AUDIBLE {
                    *heard = time;
                    let late = clockwork.since(time);
                    if (self.from..self.until).contains(&(time - late)) {
                        let all = self.late.entry(clockwork.number).or_default();
                        all.push(late * 1000.0);
                    }
                }
            }
        }
        self.samples.drain(..windows * WINDOW);
    }
}

/// Watches what somebody shows.
struct Spectator {
    viewer: Arc<Viewer>,
    passing: Passing,
    seen: Option<Arc<Planes>>,
    /// How old every picture was in milliseconds, and when it could be seen.
    pictures: Vec<(f64, f64)>,
    /// How much of it arrived in every second, and how much was handed on.
    megabits: Vec<f64>,
    handed: Vec<f64>,
    /// How many milliseconds it took to decode pictures.
    decoding: Vec<f64>,
}

impl Spectator {
    fn look(&mut self) {
        let Some(picture) = self.viewer.look() else {
            return;
        };
        let is_seen = |seen: &Arc<Planes>| Arc::ptr_eq(seen, &picture);
        if self.seen.as_ref().is_some_and(is_seen) {
            return;
        }
        // With few bits, a storm makes labels unreadable now and then.
        let age = Scenery::read(&picture).map(Scenery::since);
        // A picture can come from the future, if the clock of another computer is ahead.
        let age = age.map(|age| {
            let future = if age > ROUND / 2 { ROUND } else { 0 };
            f64::from(age) - f64::from(future)
        });
        if let Some(age) = age.filter(|age| age.abs() < NONSENSE) {
            self.pictures.push((age, seconds()));
        }
        self.seen = Some(picture);
    }
}

/// The value below which a share of all values is.
fn share(values: &[f64], share: f64) -> f64 {
    let mut values = values.to_vec();
    values.sort_by(f64::total_cmp);
    let place = (values.len() as f64 * share) as usize;
    let last = values.len().saturating_sub(1);
    values.get(place.min(last)).copied().unwrap_or(f64::NAN)
}

fn average(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

struct Meeting {
    number: usize,
    count: usize,
    shows: BTreeSet<usize>,
    /// How many megabytes this one sends.
    sends: Option<usize>,
    from: f64,
    until: f64,
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [
        folder,
        number,
        count,
        shows,
        files,
        begin,
        length,
        rest @ ..,
    ] = arguments.as_slice()
    else {
        return Err("see the beginning of `meeting.rs` for how to use this".into());
    };
    let from: f64 = begin.parse()?;
    let files = files.split(',').filter_map(|file| file.split_once(':'));
    let own = files.rev().find(|(sender, _)| sender == number);
    let meeting = Meeting {
        number: number.parse()?,
        count: count.parse()?,
        shows: shows.split(',').filter_map(|n| n.parse().ok()).collect(),
        sends: own.map(|(_, size)| size.parse()).transpose()?,
        from,
        until: from + length.parse::<f64>()?,
    };
    let listener = Arc::new(Mutex::new(Listener::new(&meeting)));
    let settings = meeting.settings(rest.first())?;
    let surroundings = meeting.surroundings(&listener);
    let paths = Paths::within(Path::new(folder));
    paths.create()?;
    let file = meeting.sends;
    let file = file.map(|size| something(Path::new(folder), size, meeting.number));
    let (engine, events) = Engine::start_in(paths, settings, surroundings)?;
    // This thread should not measure how long it has to wait itself.
    Turn::Early.take();
    let mut participant = Participant {
        meeting,
        engine,
        events,
        people: HashMap::new(),
        links: BTreeMap::new(),
        began: Instant::now(),
        complete: None,
        has_invited: false,
        has_allowed: false,
        place: None,
        file: file.transpose()?,
        arrivals: HashMap::new(),
        voices: 0,
        spectators: HashMap::new(),
        makings: None,
        encoding: Vec::new(),
        asked: BTreeSet::new(),
        receptions: BTreeMap::new(),
    };
    participant.attend();
    participant.report(&listener.lock().unwrap_or_else(PoisonError::into_inner))?;
    participant.engine.quit();
    Ok(())
}

/// A file with so many megabytes, no two of which are the same, and not those of anybody else
/// either.
fn something(folder: &Path, megabytes: usize, who: usize) -> Result<PathBuf, Box<dyn Error>> {
    let path = folder.join("something.bin");
    let mut file = std::fs::File::create(&path)?;
    let mut block: Vec<u8> = (0..1_000_000_u32)
        .map(|place| (place.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    block[..8].copy_from_slice(&who.to_le_bytes());
    for number in 0..megabytes {
        block[8..16].copy_from_slice(&number.to_le_bytes());
        file.write_all(&block)?;
    }
    Ok(path)
}

impl Meeting {
    /// Whether it is being measured at the moment.
    fn is_measured(&self) -> bool {
        (self.from..self.until).contains(&seconds())
    }

    fn settings(&self, network: Option<&String>) -> Result<Settings, Box<dyn Error>> {
        let mut settings = Settings::default();
        settings.profile.name = self.number.to_string();
        settings.network.discovery_port = DISCOVERY;
        settings.network.ignored = lanlah_net::attached()?
            .into_iter()
            .map(|attached| attached.name)
            .filter(|name| network.is_some_and(|network| network != name))
            .collect();
        settings
            .network
            .manual
            .extend(std::env::var("LANLAH_ADDRESS"));
        // Nothing may change the ticks.
        settings.voice.activation = Activation::Always;
        settings.voice.noise = Noise::Kept;
        settings.voice.echo = false;
        settings.voice.level = false;
        settings.show.height = given("LANLAH_HEIGHT", HEIGHT);
        settings.show.bitrate = given("LANLAH_MEGABITS", MEGABITS);
        settings.show.hand_on = std::env::var_os("LANLAH_ALONE").is_none();
        // Everybody wants everything.
        settings.files.fetch_large = true;
        Ok(settings)
    }

    /// A microphone that ticks, and speakers that somebody listens to.
    fn surroundings(&self, listener: &Arc<Mutex<Listener>>) -> Surroundings {
        let own = Clockwork {
            number: self.number,
            count: self.count,
            hums: std::env::var_os("LANLAH_HUM").is_some()
                || students().is_some() && self.number > 0 && speaks(self.number),
        };
        let ears = Arc::clone(listener);
        Surroundings {
            hardware: Hardware::Imagined {
                microphone: Arc::new(move |block: &mut [f32]| {
                    let start = seconds();
                    for (place, sample) in block.iter_mut().enumerate() {
                        *sample = own.sound(start + place as f64 / RATE) as f32;
                    }
                }),
                speakers: Arc::new(move |block: &[f32]| {
                    let mut listener = ears.lock().unwrap_or_else(PoisonError::into_inner);
                    listener.hear(block);
                }),
            },
            ..Surroundings::default()
        }
    }
}

/// Everything somebody experiences in a meeting.
struct Participant {
    meeting: Meeting,
    engine: Engine,
    events: UnboundedReceiver<Event>,
    /// The numbers of the others, and how each of them is connected.
    people: HashMap<PeerId, usize>,
    links: BTreeMap<usize, Connection>,
    /// When this one has come, and how many seconds it took to find everybody.
    began: Instant,
    complete: Option<f64>,
    has_invited: bool,
    /// Whether the teacher has let somebody speak.
    has_allowed: bool,
    /// The group.
    place: Option<ConversationId>,
    /// What this one is about to send.
    file: Option<PathBuf>,
    /// How many bytes of every file had arrived at which time.
    arrivals: HashMap<AttachmentId, Vec<(f64, u64)>>,
    /// How many took part in the voice at the same time.
    voices: usize,
    spectators: HashMap<PeerId, Spectator>,
    /// How what this one shows is made, and how many milliseconds it took to encode pictures.
    makings: Option<Makings>,
    encoding: Vec<f64>,
    asked: BTreeSet<(PeerId, u32)>,
    /// How well the voices of others arrived in every second: how many milliseconds
    /// were held back, and how many percent were made up.
    receptions: BTreeMap<usize, Vec<(f64, f64)>>,
}

impl Participant {
    fn attend(&mut self) {
        let mut noted = seconds();
        while seconds() < self.meeting.until + GOODBYE {
            while let Ok(event) = self.events.try_recv() {
                self.handle(event);
            }
            for spectator in self.spectators.values_mut() {
                spectator.look();
            }
            if self.meeting.number == 0 && seconds() > self.meeting.from - WORD {
                self.let_speak();
            }
            if seconds() > self.meeting.from - EARLY
                && let Some(conversation) = self.place
                && let Some(path) = self.file.take()
            {
                self.engine.send(Command::Attach {
                    draft: 1,
                    conversation,
                    path,
                });
            }
            if self.meeting.is_measured() && seconds() - noted > 1.0 {
                noted = seconds();
                let makings = self.makings.as_ref().map(Makings::read);
                let first = makings.iter().flatten().next();
                let first = first.map(|made| made.encoding.as_secs_f64() * 1000.0);
                self.encoding.extend(first);
                for spectator in self.spectators.values_mut() {
                    let figures = spectator.viewer.figures();
                    spectator.megabits.push(f64::from(figures.bits) / 1e6);
                    let decoding = figures.decoding.as_secs_f64() * 1000.0;
                    spectator.decoding.push(decoding);
                    let flow = spectator.passing.read();
                    let handed: u64 = flow.shares.iter().map(|share| share.handed).sum();
                    spectator.handed.push(handed as f64 / 1e6);
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Person(person) if person.connection.is_some() => {
                if let Ok(number) = person.profile.name.parse() {
                    self.people.insert(person.id, number);
                    self.links
                        .extend(person.connection.map(|link| (number, link)));
                }
                let is_complete = self.people.len() == self.meeting.count - 1;
                if is_complete && self.complete.is_none() {
                    self.complete = Some(self.began.elapsed().as_secs_f64());
                }
                if self.meeting.number == 0 && is_complete && !self.has_invited {
                    self.has_invited = true;
                    self.engine.send(Command::CreateGroup {
                        name: "Meeting".to_owned(),
                        emblem: String::new(),
                        members: self.people.keys().copied().collect(),
                        kind: if students().is_some() {
                            GroupKind::Class
                        } else {
                            GroupKind::Friends
                        },
                    });
                }
            }
            Event::Conversation(conversation) => {
                let is_group = matches!(conversation.kind, Kind::Group { .. });
                // The others may be there already, and their voices heard of before the group.
                if is_group && conversation.joined && self.place.is_none() {
                    self.join(conversation.id);
                }
            }
            Event::Voices(voices) => {
                self.voices = self.voices.max(1 + voices.others.len());
                if voices.has_word {
                    self.engine.send(Command::Mute(false));
                }
            }
            Event::Shows(shows) => self.watch(*shows),
            Event::Draft(draft, Draft::Ready(..)) => {
                if let Some(conversation) = self.place {
                    self.engine.send(Command::Post {
                        conversation,
                        text: "for all of you".to_owned(),
                        reply_to: None,
                        files: vec![draft],
                    });
                }
            }
            Event::Files(files) => {
                for (of, info) in files {
                    if let FileState::Arriving(way) = info.state {
                        let arrivals = self.arrivals.entry(of).or_default();
                        arrivals.push((seconds(), way.done));
                    }
                }
            }
            Event::Receptions(receptions) if self.meeting.is_measured() => {
                for (peer, reception) in receptions {
                    if let Some(number) = self.people.get(&peer) {
                        let buffer = reception.buffer.as_secs_f64() * 1000.0;
                        let invented = f64::from(reception.invented) * 100.0;
                        let all = self.receptions.entry(*number).or_default();
                        all.push((buffer, invented));
                    }
                }
            }
            Event::Notice(notice) => eprintln!("{notice:?}"),
            _ => {}
        }
    }

    /// The teacher lets some of them speak until the voice is over.
    fn let_speak(&mut self) {
        let (Some(place), Some(students @ 1..)) = (self.place, students()) else {
            return;
        };
        if std::mem::replace(&mut self.has_allowed, true) {
            return;
        }
        let chosen = self
            .people
            .iter()
            .filter(|(_, number)| **number <= students);
        let orders = chosen.map(|(peer, _)| Order::Except {
            peer: *peer,
            rights: Right::Speak.into(),
            is_allowed: Some(true),
            until: Until::Voice,
        });
        self.engine.send(Command::Order(place, orders.collect()));
    }

    fn join(&mut self, conversation: ConversationId) {
        self.place = Some(conversation);
        self.engine.send(Command::JoinVoice(conversation));
        if self.meeting.shows.contains(&self.meeting.number) {
            let scene = Scene {
                seed: self.meeting.number as u32,
                label: Label::Time,
                has_storm: true,
            };
            let show = Command::StartShow(Target::Scenery(scene));
            self.engine.send(show);
        }
    }

    fn watch(&mut self, shows: Shows) {
        for (peer, show) in &shows.others {
            if self.asked.insert((*peer, show.id)) {
                let height = u32::from(given("LANLAH_HEIGHT", HEIGHT));
                let room = Size::new(height * 16 / 9, height);
                self.engine.send(Command::WatchShow(*peer, room));
            }
        }
        self.makings = shows.makings;
        let passing: HashMap<_, _> = shows.passing.into_iter().collect();
        for (peer, viewer) in shows.watched {
            let passing = passing.get(&peer).cloned().unwrap_or_default();
            self.spectators.entry(peer).or_insert_with(|| Spectator {
                viewer,
                passing,
                seen: None,
                pictures: Vec::new(),
                megabits: Vec::new(),
                handed: Vec::new(),
                decoding: Vec::new(),
            });
        }
    }

    /// Writes down how it went.
    fn report(&self, listener: &Listener) -> Result<(), Box<dyn Error>> {
        let Meeting {
            count, from, until, ..
        } = self.meeting;
        if let Some(complete) = self.complete {
            println!("everybody after {complete:.2}");
        }
        if self.voices < count {
            let found = self.people.len();
            let who = if self.complete.is_some() {
                "all others".to_owned()
            } else {
                format!("{found} others")
            };
            let took_part = self.voices;
            let message = format!("found {who}, and only {took_part} of {count} took part");
            return Err(message.into());
        }
        for (number, link) in &self.links {
            let past = link.record.read().summary((until - from) as usize);
            println!(
                "link {number} over {:?} trip {:.2} worst {:.2} lost {:.2}",
                link.kind,
                past.average.as_secs_f64() * 1000.0,
                past.worst.as_secs_f64() * 1000.0,
                past.loss * 100.0,
            );
        }
        let expected = (until - from) / BEAT;
        for (other, _) in &listener.others {
            let late = listener.late.get(&other.number);
            let late = late.map_or(&[][..], Vec::as_slice);
            let receptions = self.receptions.get(&other.number);
            let (buffers, invented): (Vec<_>, Vec<_>) =
                receptions.into_iter().flatten().copied().unzip();
            println!(
                "voice {} heard {} of {expected} ms {:.0} {:.0} {:.0} buffer {:.0} invented {:.2}",
                other.number,
                late.len(),
                share(late, 0.5),
                share(late, 0.95),
                share(late, 0.99),
                average(&buffers),
                average(&invented),
            );
        }
        if let Some(made) = self.makings.iter().flat_map(Makings::read).next() {
            let encoding = average(&self.encoding);
            println!("made by {:?} encoding {encoding:.1}", made.maker);
        }
        for (peer, spectator) in &self.spectators {
            let is_measured = |(_, time): &&(f64, f64)| (from..until).contains(time);
            let pictures = spectator.pictures.iter().filter(is_measured);
            let (ages, times): (Vec<_>, Vec<_>) = pictures.copied().unzip();
            let gaps = times.windows(2).map(|pair| (pair[1] - pair[0]) * 1000.0);
            let figures = spectator.viewer.figures();
            println!(
                "show {} rate {:.1} ms {:.0} {:.0} {:.0} gap {:.0} megabits {:.2} \
                 handed {:.2} size {} {} format {} decoding {:.1}",
                self.people.get(peer).ok_or("a stranger shows something")?,
                ages.len() as f64 / (until - from),
                share(&ages, 0.5),
                share(&ages, 0.95),
                share(&ages, 0.99),
                gaps.fold(0.0, f64::max),
                average(&spectator.megabits),
                average(&spectator.handed),
                figures.size.width,
                figures.size.height,
                figures.format.map_or("none", Format::name),
                average(&spectator.decoding),
            );
        }
        for arrivals in self.arrivals.values() {
            let measured = arrivals.iter();
            let mut measured = measured.filter(|(time, _)| (from..until).contains(time));
            if let (Some(first), Some(last)) = (measured.next(), measured.next_back()) {
                let megabits = (last.1 - first.1) as f64 * 8e-6;
                println!("file megabits {:.2}", megabits / (last.0 - first.0));
            } else {
                println!("file over");
            }
            // A fast network may be done with it before anything is measured.
            let grows = arrivals.windows(2).filter(|pair| pair[1].1 > pair[0].1);
            let times: Vec<_> = grows.map(|pair| (pair[0], pair[1])).collect();
            if let (Some((first, _)), Some((_, last))) = (times.first(), times.last()) {
                let megabytes = (last.1 - first.1) as f64 * 1e-6;
                println!("whole {megabytes:.0} megabytes in {:.2}", last.0 - first.0);
            }
        }
        let others = |number: &&usize| **number != self.meeting.number;
        if self.spectators.len() < self.meeting.shows.iter().filter(others).count() {
            return Err("not every show could be watched".into());
        }
        Ok(())
    }
}
