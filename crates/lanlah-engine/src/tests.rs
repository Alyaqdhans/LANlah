//! Complete clients talking to each other over the loopback interface.

mod bridges;
mod calm;
mod catalogue;
mod clocks;
mod files;
mod keeping;
mod moving;
mod names;
mod narrow;
mod passing;
mod roles;

use std::collections::HashSet;
use std::f32::consts::TAU;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lanlah_wire::clock::Clock;
use lanlah_wire::control::{Availability, Presence};
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::{Body, Timestamp};
use lanlah_wire::order::GroupKind;
use tempfile::TempDir;
use tokio::runtime::Runtime;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;

use crate::settings::{Activation, Noise, Wire};
use crate::{Command, Content, Conversation, Engine, Entry, Event, FileDetails, Hardware, Inside};
use crate::{Kind, Label, Notice, Part, Paths, PeerPreferences, Person, Scene, Scenery, Settings};
use crate::{Shows, Size, Surroundings, Target, Viewer, Voices};

const PATIENCE: Duration = Duration::from_secs(20);

/// How long somebody waits. A slow computer gets more time for as long as anything happens, but
/// not more than five times as much.
struct Wait {
    patience: Duration,
    start: Instant,
    /// When something has happened at last.
    last: Instant,
}

impl Wait {
    fn new(patience: Duration) -> Self {
        let start = Instant::now();
        Self {
            patience,
            start,
            last: start,
        }
    }

    /// Something has happened.
    fn go_on(&mut self) {
        self.last = Instant::now();
    }

    fn is_over(&self) -> bool {
        self.last.elapsed() > self.patience || self.start.elapsed() > 5 * self.patience
    }
}

/// Hands everything on, but so much later.
pub(super) fn later<T: Send + 'static>(
    mut news: mpsc::UnboundedReceiver<T>,
    lag: Duration,
    runtime: &Runtime,
) -> mpsc::UnboundedReceiver<T> {
    if lag.is_zero() {
        return news;
    }
    // Nobody waits longer because somebody else came before them.
    let (queue, mut waiting) = mpsc::unbounded_channel();
    runtime.spawn(async move {
        while let Some(one) = news.recv().await {
            if queue.send((Instant::now() + lag, one)).is_err() {
                break;
            }
        }
    });
    let (sender, receiver) = mpsc::unbounded_channel();
    runtime.spawn(async move {
        while let Some((due, one)) = waiting.recv().await {
            tokio::time::sleep_until(due.into()).await;
            if sender.send(one).is_err() {
                break;
            }
        }
    });
    receiver
}

struct Client {
    home: TempDir,
    settings: Settings,
    engine: Option<Engine>,
    events: mpsc::UnboundedReceiver<Event>,
    me: PeerId,
    port: u16,
    /// Whom it knew when it started.
    people: Vec<Person>,
    /// What the client plays, one channel.
    ears: Arc<Mutex<Vec<f32>>>,
    /// The clock of its computer.
    clock: Clock,
    /// The folder that it looks into. Nobody hears the same twice, so whoever has not listened
    /// has to remember it.
    inside: Option<Inside>,
    /// The same for how a file gets around.
    details: Option<FileDetails>,
}

/// The tone in which somebody speaks.
fn tone(name: &str) -> f32 {
    300.0 + 150.0 * f32::from(name.as_bytes()[0] - b'A')
}

/// A microphone into which somebody hums their tone, and speakers that only
/// they hear.
fn hardware(name: &str, ears: &Arc<Mutex<Vec<f32>>>) -> Hardware {
    let tone = tone(name);
    let position = Mutex::new(0.0_f32);
    let ears = Arc::clone(ears);
    Hardware::Imagined {
        microphone: Arc::new(move |block: &mut [f32]| {
            let mut position = position.lock().unwrap();
            for sample in block {
                *position = (*position + tone / 48_000.0).fract();
                *sample = (*position * TAU).sin() * 0.2;
            }
        }),
        speakers: Arc::new(move |block: &[f32]| {
            ears.lock().unwrap().extend(block.iter().step_by(2));
        }),
    }
}

impl Client {
    fn new(name: &str) -> Self {
        Self::with(name, |_settings| {})
    }

    /// Starts a client with other settings.
    fn with(name: &str, change: impl FnOnce(&mut Settings)) -> Self {
        let mut settings = Self::settings(name);
        change(&mut settings);
        Self::open(tempfile::tempdir().unwrap(), settings)
    }

    /// Settings of a client that ignores the real networks, so that tests neither
    /// disturb each other nor anybody nearby.
    fn settings(name: &str) -> Settings {
        let mut settings = Settings::default();
        settings.profile.name = name.to_owned();
        settings.network.port = 0;
        settings.network.discovery_port = 0;
        // Nothing may change the tones.
        settings.voice.activation = Activation::Always;
        settings.voice.noise = Noise::Kept;
        settings.voice.echo = false;
        settings.voice.level = false;
        settings.network.ignored = lanlah_net::attached()
            .unwrap()
            .into_iter()
            .map(|network| network.name)
            .collect();
        settings
    }

    fn open(home: TempDir, settings: Settings) -> Self {
        Self::open_at(home, settings, Clock::default())
    }

    fn open_at(home: TempDir, settings: Settings, clock: Clock) -> Self {
        let surroundings = Surroundings {
            clock,
            ..Surroundings::default()
        };
        Self::open_in(home, settings, surroundings)
    }

    /// Starts a client that tells others it is another version.
    fn saying(name: &str, version: &'static str, change: impl FnOnce(&mut Settings)) -> Self {
        let mut settings = Self::settings(name);
        change(&mut settings);
        let surroundings = Surroundings {
            version: Some(version),
            ..Surroundings::default()
        };
        Self::open_in(tempfile::tempdir().unwrap(), settings, surroundings)
    }

    /// Starts a client on a slow computer.
    fn slow(name: &str, lag: Duration, change: impl FnOnce(&mut Settings)) -> Self {
        let mut settings = Self::settings(name);
        change(&mut settings);
        let surroundings = Surroundings {
            lag,
            ..Surroundings::default()
        };
        Self::open_in(tempfile::tempdir().unwrap(), settings, surroundings)
    }

    fn open_in(home: TempDir, settings: Settings, mut surroundings: Surroundings) -> Self {
        let paths = Paths::within(home.path());
        let ears = Arc::<Mutex<Vec<f32>>>::default();
        surroundings.hardware = hardware(&settings.profile.name, &ears);
        let clock = surroundings.clock.clone();
        let (engine, mut events) = Engine::start_in(paths, settings.clone(), surroundings).unwrap();
        let Some(Event::Ready(ready)) = events.blocking_recv() else {
            panic!("the first event has to be `Ready`");
        };
        Self {
            home,
            settings,
            engine: Some(engine),
            events,
            me: ready.me,
            port: ready.port,
            people: ready.people,
            ears,
            clock,
            inside: None,
            details: None,
        }
    }

    fn restart(mut self) -> Self {
        self.engine.take().unwrap().quit();
        // Only the clock of the computer goes on.
        self.clock.set(0, false);
        Self::open_at(self.home, self.settings, self.clock)
    }

    /// Another client of the same person, as if this one had crashed.
    fn reborn(&self) -> Self {
        let home = tempfile::tempdir().unwrap();
        let identity = |home: &TempDir| Paths::within(home.path()).identity();
        let place = identity(&home);
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        std::fs::copy(identity(&self.home), place).unwrap();
        let again = Self::open(home, self.settings.clone());
        assert_eq!(again.me, self.me);
        again
    }

    fn send(&self, command: Command) {
        self.engine.as_ref().unwrap().send(command);
    }

    fn meet(&self, other: &Self) {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, other.port));
        self.send(Command::Introduce(other.me, address));
    }

    /// The next event, if there is one already.
    fn event(&mut self) -> Result<Event, TryRecvError> {
        let event = self.events.try_recv()?;
        match &event {
            Event::Inside(inside) => self.inside = Some(Inside::clone(inside)),
            Event::Details(news) => {
                self.details = news.last().map(|(_, details)| details.clone());
            }
            _ => {}
        }
        Ok(event)
    }

    /// Waits for an event that `pick` is interested in.
    fn wait<T>(&mut self, what: &str, pick: impl FnMut(Event) -> Option<T>) -> T {
        self.wait_for(what, PATIENCE.as_secs(), pick)
    }

    /// The same for something that takes up to so many seconds, or longer as long as there are
    /// other events.
    fn wait_for<T>(
        &mut self,
        what: &str,
        seconds: u64,
        mut pick: impl FnMut(Event) -> Option<T>,
    ) -> T {
        let mut wait = Wait::new(Duration::from_secs(seconds));
        loop {
            match self.event() {
                Ok(event) => {
                    if let Some(found) = pick(event) {
                        return found;
                    }
                    wait.go_on();
                }
                Err(TryRecvError::Empty) if !wait.is_over() => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("{what} never happened: {error}"),
            }
        }
    }

    fn online(&mut self, peer: PeerId) -> Person {
        self.wait("somebody coming online", |event| match event {
            Event::Person(person) if person.id == peer && person.connection.is_some() => {
                Some(*person)
            }
            _ => None,
        })
    }

    /// Waits until this many people have come online, in any order.
    fn everybody_online(&mut self, count: usize) {
        let mut online = HashSet::new();
        self.wait("everybody coming online", |event| {
            if let Event::Person(person) = event
                && person.connection.is_some()
            {
                online.insert(person.id);
            }
            (online.len() == count).then_some(())
        });
    }

    fn opened(&mut self) -> ConversationId {
        self.wait("a conversation opening", |event| match event {
            Event::Opened(conversation) => Some(conversation),
            _ => None,
        })
    }

    fn conversation(&mut self, accept: impl Fn(&Conversation) -> bool) -> Conversation {
        self.wait("a conversation changing", |event| match event {
            Event::Conversation(conversation) if accept(&conversation) => Some(*conversation),
            _ => None,
        })
    }

    fn post(&self, conversation: ConversationId, text: &str) {
        self.send(Command::Post {
            conversation,
            text: text.to_owned(),
            reply_to: None,
            files: Vec::new(),
        });
    }

    fn hears(&mut self, expected: &str) -> Entry {
        self.wait(expected, |event| match event {
            Event::Entries { added, .. } => added
                .into_iter()
                .find(|entry| text(entry) == Some(expected)),
            _ => None,
        })
    }

    fn history(&mut self, conversation: ConversationId) -> Vec<Entry> {
        let mut all = Vec::new();
        let mut part = Part::Newest;
        loop {
            let (mut page, older, _) = self.load(conversation, part);
            if let Some(first) = page.first() {
                part = Part::Before(first.place);
            }
            page.append(&mut all);
            all = page;
            if !older {
                return all;
            }
        }
    }

    /// Loads a part of a conversation and tells whether there is more before
    /// and after it.
    fn load(&mut self, conversation: ConversationId, wanted: Part) -> (Vec<Entry>, bool, bool) {
        self.send(Command::Load(conversation, wanted));
        self.wait("history", |event| match event {
            Event::History {
                entries,
                part,
                older,
                newer,
                ..
            } if part == wanted => Some((entries, older, newer)),
            _ => None,
        })
    }
}

fn text(entry: &Entry) -> Option<&str> {
    match &entry.content {
        Content::Message { text, .. } => Some(text),
        _ => None,
    }
}

fn texts(entries: &[Entry]) -> Vec<&str> {
    entries.iter().filter_map(text).collect()
}

#[test]
fn messages_written_offline_arrive_later() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("بدر"));
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.post(chat, "are you there?");
    alice.post(chat, "أهلا");
    alice.hears("أهلا");

    alice.meet(&bob);
    assert_eq!(alice.online(bob.me).name(), "بدر");
    let seen = bob.conversation(|c| c.unread == 2);
    assert_eq!((seen.id, seen.kind), (chat, Kind::Direct(alice.me)));
    let history = bob.history(chat);
    assert_eq!(texts(&history), ["are you there?", "أهلا"]);

    bob.send(Command::MarkRead(chat, history[1].place));
    bob.conversation(|c| c.unread == 0);
    let read = alice.wait("a read receipt", |event| match event {
        Event::Seen(conversation, peer, up_to) => Some((conversation, peer, up_to)),
        _ => None,
    });
    assert_eq!(read, (chat, bob.me, history[1].place));
}

#[test]
fn nobody_hears_when_somebody_leaves_who_hides() {
    let (mut anna, bob) = (Client::new("Anna"), Client::new("Bob"));
    anna.meet(&bob);
    let (peer, met) = (bob.me, anna.online(bob.me).last_seen);
    bob.send(Command::SetPresence(Presence {
        availability: Availability::Hidden,
        note: String::new(),
    }));
    let hidden = anna.wait("somebody hiding", |event| match event {
        Event::Person(person) if person.id == peer && person.availability().is_none() => {
            Some(*person)
        }
        _ => None,
    });
    assert!(hidden.connection.is_some() && hidden.last_seen > met);
    std::thread::sleep(Duration::from_millis(20));
    drop(bob);
    let gone = anna.wait("somebody leaving", |event| match event {
        Event::Person(person) if person.id == peer && person.connection.is_none() => Some(*person),
        _ => None,
    });
    assert_eq!(gone.last_seen, hidden.last_seen);
}

#[test]
fn whoever_is_removed_from_the_list_comes_back_by_themselves() {
    let (mut anna, bob) = (Client::new("Anna"), Client::new("Bob"));
    anna.meet(&bob);
    anna.online(bob.me);
    let peer = bob.me;
    let show = |availability| {
        bob.send(Command::SetPresence(Presence {
            availability,
            note: String::new(),
        }));
    };
    let change = |client: &mut Client, accept: fn(&Person) -> bool| {
        client.wait("somebody changing", |event| match event {
            Event::Person(person) if person.id == peer && accept(&person) => Some(*person),
            _ => None,
        })
    };
    // Whoever is there cannot be removed, and somebody who only seems to be away does not find out.
    anna.send(Command::Forget(peer));
    show(Availability::Hidden);
    let hidden = change(&mut anna, |person| person.availability().is_none());
    assert!(!hidden.preferences.removed);
    anna.send(Command::Forget(peer));
    change(&mut anna, |person| person.preferences.removed);
    show(Availability::Online);
    let back = change(&mut anna, |person| person.availability().is_some());
    assert!(!back.preferences.removed);

    // Nothing is left of somebody who has never written anything.
    let again = bob.reborn();
    drop(bob);
    change(&mut anna, |person| person.connection.is_none());
    anna.send(Command::Forget(peer));
    anna.wait("somebody being forgotten", |event| match event {
        Event::Forgotten(who) if who == peer => Some(()),
        _ => None,
    });
    anna.meet(&again);
    assert_eq!(anna.online(peer).name(), "Bob");
}

#[test]
fn everybody_sees_which_colour_somebody_has_chosen() {
    let mut anna = Client::new("Anna");
    let mut bob = Client::with("Bob", |settings| settings.appearance.wire = Wire::Jade);
    let mut old = Client::saying("Old", "1.0.3", |_settings| {});
    anna.meet(&bob);
    let peer = bob.me;
    let shows = |client: &mut Client, wire: Wire| {
        client.wait("a colour", |event| match event {
            Event::Person(person) if person.id == peer && person.wire == Some(wire) => Some(()),
            _ => None,
        });
    };
    shows(&mut anna, Wire::Jade);
    bob.settings.appearance.wire = Wire::Clay;
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    shows(&mut anna, Wire::Clay);
    // It is still known when nobody is there who could say so.
    drop(bob);
    let anna = anna.restart();
    let known = anna.people.iter().find(|person| person.id == peer);
    assert_eq!(known.unwrap().wire, Some(Wire::Clay));

    // Nobody tells earlier versions about it. They would not understand that.
    anna.meet(&old);
    let friend = anna.me;
    old.online(friend);
    anna.send(Command::OpenDirect(old.me));
    std::thread::sleep(Duration::from_millis(300));
    while let Ok(event) = old.event() {
        assert!(!matches!(event, Event::Person(person) if person.wire.is_some()));
    }
}

#[test]
fn a_group_reaches_members_that_never_meet_the_author() {
    // Alice is invisible, so Bob does not introduce her to Carol.
    let mut alice = Client::with("Alice", |settings| settings.network.visible = false);
    let (mut bob, mut carol) = (Client::new("Bob"), Client::new("Carol"));
    alice.send(Command::CreateGroup {
        name: "Weekend".to_owned(),
        emblem: "🏕".to_owned(),
        members: vec![bob.me, carol.me],
        kind: GroupKind::Friends,
    });
    let group = alice.opened();
    alice.meet(&bob);
    bob.conversation(|c| c.id == group);
    bob.meet(&carol);
    let seen = carol.conversation(|c| c.id == group && c.members.len() == 3);
    assert!(matches!(seen.kind, Kind::Group { ref name, .. } if name == "Weekend"));

    alice.post(group, "who brings the tent?");
    assert_eq!(carol.hears("who brings the tent?").author, alice.me);
    carol.post(group, "me");
    assert_eq!(alice.hears("me").author, carol.me);
}

#[test]
fn newcomers_get_the_whole_history_and_leavers_learn_about_it() {
    let (mut owner, mut member) = (Client::new("Owner"), Client::new("Member"));
    owner.meet(&member);
    owner.online(member.me);
    member.online(owner.me);
    owner.send(Command::CreateGroup {
        name: "Club".to_owned(),
        emblem: String::new(),
        members: vec![],
        kind: GroupKind::Friends,
    });
    let group = owner.opened();
    owner.post(group, "nobody else is here yet");
    owner.send(Command::AddMembers(group, vec![member.me]));
    member.conversation(|c| c.id == group && c.joined);
    assert_eq!(texts(&member.history(group)), ["nobody else is here yet"]);

    owner.send(Command::RemoveMember(group, member.me));
    member.conversation(|c| c.id == group && !c.joined);
    owner.post(group, "just us again");
    owner.hears("just us again");
    let history = member.history(group);
    assert_eq!(texts(&history), ["nobody else is here yet"]);
    assert!(matches!(
        history.last().unwrap().content,
        Content::Event(Body::MemberRemoved { .. })
    ));
}

#[test]
fn long_histories_arrive_completely_and_in_order() {
    const COUNT: usize = 2500;
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    for n in 0..COUNT {
        alice.post(chat, &format!("message {n}"));
    }
    alice.hears(&format!("message {}", COUNT - 1));
    bob.meet(&alice);
    bob.conversation(|c| c.unread as usize == COUNT);
    let history = bob.history(chat);
    let expected: Vec<String> = (0..COUNT).map(|n| format!("message {n}")).collect();
    assert_eq!(texts(&history), expected);
}

#[test]
fn everything_is_still_there_after_a_restart() {
    let (mut alice, bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.meet(&bob);
    alice.online(bob.me);
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.post(chat, "remember this");
    alice.hears("remember this");
    alice.settings.profile.about = "changed".to_owned();
    alice.send(Command::Configure(Box::new(alice.settings.clone())));

    let me = alice.me;
    let mut alice = alice.restart();
    assert_eq!(alice.me, me);
    assert_eq!(texts(&alice.history(chat)), ["remember this"]);
    let stored = crate::load_settings(&Paths::within(alice.home.path()));
    assert_eq!(stored.profile.about, "changed");
    // Bob is found again without any help.
    assert_eq!(alice.online(bob.me).name(), "Bob");
}

#[test]
fn edits_reactions_and_typing_travel() {
    let (mut alice, mut bob) = (Client::new("Alice"), Client::new("Bob"));
    alice.meet(&bob);
    alice.online(bob.me);
    bob.online(alice.me);
    alice.send(Command::OpenDirect(bob.me));
    let chat = alice.opened();
    alice.send(Command::Typing(chat));
    let typing = bob.wait("typing", |event| match event {
        Event::Typing(conversation, peer) => Some((conversation, peer)),
        _ => None,
    });
    assert_eq!(typing, (chat, alice.me));

    alice.post(chat, "tpyo");
    let message = bob.hears("tpyo").id;
    alice.send(Command::Edit(chat, message, "typo".to_owned()));
    let changed = |event| match event {
        Event::Entries { mut changed, .. } => changed.pop(),
        _ => None,
    };
    assert_eq!(text(&bob.wait("an edit", changed)), Some("typo"));
    bob.send(Command::React {
        conversation: chat,
        message,
        emoji: "👍".to_owned(),
        on: true,
    });
    let reactions = alice.wait("a reaction", |event| {
        changed(event)
            .map(|entry| entry.reactions)
            .filter(|reactions| !reactions.is_empty())
    });
    assert_eq!(reactions[0].peers, [bob.me]);
    assert!(alice.history(chat)[0].time > Timestamp::default());
}

#[test]
fn history_opens_around_a_message() {
    let mut alice = Client::new("Alice");
    alice.send(Command::OpenDirect(PeerId::from_bytes([9; 32])));
    let chat = alice.opened();
    for number in 0..100 {
        alice.post(chat, &number.to_string());
    }
    alice.hears("99");

    let all = alice.history(chat);
    let (page, older, newer) = alice.load(chat, Part::Around(all[50].place));
    assert!(older && newer);
    assert_eq!(page, all[21..81]);
    let (page, older, newer) = alice.load(chat, Part::After(all[80].place));
    assert!(older && !newer);
    assert_eq!(page, all[81..]);
    let (page, older, newer) = alice.load(chat, Part::Around(all[2].place));
    assert!(!older && newer);
    assert_eq!(texts(&page).first(), Some(&"0"));
}

impl Client {
    fn voices(&mut self, accept: impl Fn(&Voices) -> bool) -> Voices {
        self.wait("a voice changing", |event| match event {
            Event::Voices(voices) if accept(&voices) => Some(*voices),
            _ => None,
        })
    }

    fn notice(&mut self) -> Notice {
        self.wait("a notice", |event| match event {
            Event::Notice(notice) => Some(notice),
            _ => None,
        })
    }

    /// How loud a tone was in the last half second, compared to how loud people
    /// hum.
    fn hears_tone(&self, tone: f32) -> f32 {
        let ears = self.ears.lock().unwrap();
        let recent = &ears[ears.len().saturating_sub(24_000)..];
        let mut loudness = 0.0;
        // Short pieces, because the voice may speed up or slow down.
        let pieces = recent.as_chunks::<2400>().0;
        let count = pieces.len().max(1);
        for piece in pieces {
            let (mut sine, mut cosine) = (0.0, 0.0);
            for (position, sample) in piece.iter().enumerate() {
                let angle = position as f32 * tone * TAU / 48_000.0;
                // Fades in and out, so that other tones do not count.
                let sample = sample * (1.0 - (position as f32 / 2400.0 * TAU).cos());
                sine += sample * angle.sin();
                cosine += sample * angle.cos();
            }
            loudness += sine.hypot(cosine) * 2.0 / 2400.0 / 0.2;
        }
        loudness / count as f32
    }

    /// Waits until exactly these people are heard.
    fn hears_only(&self, names: &[&str]) {
        let start = Instant::now();
        loop {
            let heard: Vec<(&str, f32)> = ["A", "B", "C"]
                .into_iter()
                .map(|name| (name, self.hears_tone(tone(name))))
                .collect();
            let is_right = heard
                .iter()
                .all(|(name, loudness)| (*loudness > 0.6) == names.contains(name));
            if is_right {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "expected {names:?}: {heard:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Client {
    /// Waits until the sound of [`DUNES`] is heard about this loud.
    fn hears_dunes(&self, loudness: f32) {
        let start = Instant::now();
        loop {
            // The left one of two tones, and the right one, which must not be there.
            let [left, right] = [525.0, 825.0].map(|tone| self.hears_tone(tone) * 0.2 / 0.05);
            if (left - loudness).abs() < 0.15 && right < 0.15 {
                return;
            }
            let time = start.elapsed();
            assert!(time < PATIENCE, "{loudness} is {left}, right {right}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Two people who know each other and have a direct conversation.
fn acquaintances() -> (Client, Client, ConversationId) {
    let (mut anna, mut bob) = (Client::new("Anna"), Client::new("Bob"));
    let port = bob.port;
    let chat = meeting_point(&mut anna, &mut bob, port);
    (anna, bob, chat)
}

/// Two people get to know each other through a port where the second one can be reached, and
/// open a direct conversation.
fn meeting_point(anna: &mut Client, bob: &mut Client, port: u16) -> ConversationId {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    anna.send(Command::Introduce(bob.me, address));
    anna.online(bob.me);
    bob.online(anna.me);
    anna.send(Command::OpenDirect(bob.me));
    let chat = anna.opened();
    bob.send(Command::OpenDirect(anna.me));
    assert_eq!(bob.opened(), chat);
    chat
}

#[test]
fn a_call_is_answered_and_ends_for_both() {
    let (mut anna, mut bob, chat) = acquaintances();
    anna.send(Command::JoinVoice(chat));
    let caller = anna.me;
    bob.voices(|voices| voices.calls == [caller]);
    anna.voices(|voices| voices.own.is_some_and(|own| own.conversation == chat));

    bob.send(Command::JoinVoice(chat));
    bob.voices(|voices| voices.calls.is_empty() && voices.own.is_some());
    anna.hears_only(&["B"]);
    bob.hears_only(&["A"]);

    // Muting is heard, and everybody sees it.
    bob.send(Command::Mute(true));
    anna.voices(|voices| voices.others.iter().any(|(_, other, _)| other.is_muted));
    anna.hears_only(&[]);
    bob.send(Command::Mute(false));
    anna.hears_only(&["B"]);

    // Turning somebody down affects nobody else.
    let preferences = PeerPreferences {
        muted: true,
        ..PeerPreferences::default()
    };
    bob.send(Command::SetPreferences(anna.me, preferences));
    bob.hears_only(&[]);
    anna.hears_only(&["B"]);

    // Bob hangs up, which ends the call for Anna as well.
    bob.send(Command::LeaveVoice);
    anna.voices(|voices| voices.own.is_none() && voices.others.is_empty());
    let entry = bob.wait("the call in the history", |event| match event {
        Event::Entries { added, .. } => added.into_iter().next(),
        _ => None,
    });
    assert_eq!(entry.author, anna.me);
    assert!(matches!(
        entry.content,
        Content::Event(Body::Called { seconds: Some(_) })
    ));
}

#[test]
fn whoever_crashes_in_a_call_can_come_back() {
    let (mut anna, mut bob, chat) = acquaintances();
    anna.send(Command::JoinVoice(chat));
    bob.voices(|voices| !voices.calls.is_empty());
    bob.send(Command::JoinVoice(chat));
    anna.hears_only(&["B"]);

    // For Anna, the old connection is still fine when the new client appears.
    std::thread::sleep(Duration::from_secs(5));
    let mut again = bob.reborn();
    again.send(Command::OpenDirect(anna.me));
    again.meet(&anna);
    again.online(anna.me);
    drop(bob);
    let is_lost = |voices: &Voices| voices.others.iter().any(|(_, _, is_lost)| *is_lost);
    anna.voices(is_lost);
    let friend = anna.me;
    again.voices(|voices| voices.calls == [friend]);
    again.send(Command::JoinVoice(chat));
    anna.voices(|voices| voices.others.len() == 1 && !is_lost(voices));
    anna.hears_only(&["B"]);
    again.hears_only(&["A"]);
}

#[test]
fn a_call_can_be_declined() {
    let (mut anna, mut bob, chat) = acquaintances();
    anna.send(Command::JoinVoice(chat));
    let caller = anna.me;
    bob.voices(|voices| voices.calls == [caller]);
    bob.send(Command::Decline(caller));
    anna.voices(|voices| voices.own.is_none());
    assert_eq!(anna.notice(), Notice::Declined(bob.me));
    bob.voices(|voices| voices.calls.is_empty() && voices.others.is_empty());
    let missed = bob.conversation(|conversation| conversation.unread > 0);
    assert_eq!(missed.id, chat);
}

#[test]
fn a_group_has_a_voice_to_join_and_leave() {
    let (mut anna, mut bob, mut carol) = (
        Client::new("Anna"),
        Client::new("Bob"),
        Client::new("Carol"),
    );
    anna.meet(&bob);
    anna.meet(&carol);
    bob.meet(&carol);
    for client in [&mut anna, &mut bob, &mut carol] {
        client.everybody_online(2);
    }
    anna.send(Command::CreateGroup {
        name: "Band".to_owned(),
        emblem: String::new(),
        members: vec![bob.me],
        kind: GroupKind::Friends,
    });
    let group = anna.opened();
    bob.conversation(|conversation| conversation.id == group);

    anna.send(Command::JoinVoice(group));
    bob.voices(|voices| voices.others.len() == 1 && voices.calls.is_empty());
    let began = Instant::now();
    bob.send(Command::JoinVoice(group));
    anna.voices(|voices| voices.others.len() == 1);
    // Whoever is new in the group learns who is already talking.
    anna.send(Command::AddMembers(group, vec![carol.me]));
    carol.voices(|voices| voices.others.len() == 2 && voices.calls.is_empty());
    carol.send(Command::JoinVoice(group));
    anna.hears_only(&["B", "C"]);
    bob.hears_only(&["A", "C"]);
    carol.hears_only(&["A", "B"]);

    // Who hears nobody is not heard either.
    carol.send(Command::Deafen(true));
    carol.hears_only(&[]);
    anna.hears_only(&["B"]);
    carol.send(Command::Deafen(false));
    anna.hears_only(&["B", "C"]);

    // Whoever is removed from the group leaves its voice as well.
    let gone = bob.me;
    anna.send(Command::RemoveMember(group, gone));
    bob.voices(|voices| voices.own.is_none() && voices.others.is_empty());
    anna.voices(|voices| voices.others.iter().all(|(peer, ..)| *peer != gone));
    anna.hears_only(&["C"]);
    anna.send(Command::LeaveVoice);
    carol.voices(|voices| voices.own.is_some() && voices.others.is_empty());

    // The last one says how long it was, without the time that they were alone.
    std::thread::sleep(Duration::from_secs(3));
    carol.send(Command::LeaveVoice);
    let (author, seconds) = anna.wait("the call in the history", |event| match event {
        Event::Entries { added, .. } => added.into_iter().find_map(|entry| match entry.content {
            Content::Event(Body::Called { seconds }) => Some((entry.author, seconds)),
            _ => None,
        }),
        _ => None,
    });
    assert_eq!(author, carol.me);
    let whole = began.elapsed().as_secs() as u32;
    assert!(
        seconds.is_some_and(|seconds| seconds + 3 <= whole),
        "{seconds:?} of {whole}"
    );
}

#[test]
fn strangers_cannot_join_and_nobody_hears_of_other_conversations() {
    let (mut anna, mut bob, chat) = acquaintances();
    let mut carol = Client::new("Carol");
    carol.meet(&anna);
    carol.online(anna.me);
    carol.send(Command::JoinVoice(chat));
    assert_eq!(carol.notice(), Notice::NotMember);

    anna.send(Command::JoinVoice(chat));
    bob.voices(|voices| !voices.calls.is_empty());
    // A message that arrives later proves that nothing was said before it.
    carol.send(Command::OpenDirect(anna.me));
    let other = carol.opened();
    anna.send(Command::OpenDirect(carol.me));
    anna.opened();
    anna.post(other, "hello");
    carol.wait("a greeting without any voice", |event| match event {
        Event::Voices(voices) => panic!("Carol learned about {voices:?}"),
        Event::Entries { added, .. } => {
            added.iter().any(|e| text(e) == Some("hello")).then_some(())
        }
        _ => None,
    });
}

/// Something to show whose pictures can be told apart.
const DUNES: Target = Target::Scenery(Scene {
    seed: 0,
    label: Label::Number,
    has_storm: false,
});

impl Client {
    fn shows(&mut self, accept: impl Fn(&Shows) -> bool) -> Shows {
        self.wait("a show changing", |event| match event {
            Event::Shows(shows) if accept(&shows) => Some(*shows),
            _ => None,
        })
    }

    /// Starts to watch somebody and returns who has the pictures.
    fn watch(&mut self, peer: PeerId, height: u32) -> Arc<Viewer> {
        self.send(Command::WatchShow(peer, Size::new(height * 16 / 9, height)));
        let shows = self.shows(|shows| shows.watched.iter().any(|(who, _)| *who == peer));
        let mut watched = shows.watched.into_iter();
        watched.find(|(who, _)| *who == peer).unwrap().1
    }
}

/// Looks until there is a picture of this height that is newer than another one, and
/// returns its number.
fn next_picture(viewer: &Viewer, height: u32, after: u32) -> u32 {
    let start = Instant::now();
    loop {
        let picture = viewer
            .look()
            .filter(|picture| picture.size().height == height);
        let number = picture.and_then(|picture| Scenery::read(&picture));
        if let Some(number) = number.filter(|number| *number > after) {
            return number;
        }
        assert!(start.elapsed() < PATIENCE, "{:?}", viewer.figures());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Three people who take part in the voice of a group.
fn meeting() -> (Client, Client, Client, ConversationId) {
    let mut people = ["Anna", "Bob", "Carol"].map(Client::new);
    let group = gather(&mut people);
    let [anna, bob, carol] = people;
    (anna, bob, carol, group)
}

/// Lets everybody take part in the voice of a new group.
fn gather(people: &mut [Client]) -> ConversationId {
    gather_by(people, |_one, _other| None)
}

/// The same, where the first of two may reach the other one at another port.
fn gather_by(
    people: &mut [Client],
    port: impl Fn(&Client, &Client) -> Option<u16>,
) -> ConversationId {
    gather_as(people, GroupKind::Friends, port)
}

/// The same for any kind of group.
fn gather_as(
    people: &mut [Client],
    kind: GroupKind,
    port: impl Fn(&Client, &Client) -> Option<u16>,
) -> ConversationId {
    let others = people.len() - 1;
    let pairs = (0..=others).flat_map(|one| (one + 1..=others).map(move |other| (one, other)));
    let (special, usual): (Vec<_>, Vec<_>) =
        pairs.partition(|(one, other)| port(&people[*one], &people[*other]).is_some());
    // Everybody tells everybody else where people are. Whoever hears of the usual way before
    // they are connected takes that one.
    let mut known = vec![0; people.len()];
    for (one, other) in special {
        let port = port(&people[one], &people[other]).unwrap();
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let peer = people[other].me;
        people[one].send(Command::Introduce(peer, address));
        people[one].online(peer);
        known[one] += 1;
    }
    for (one, other) in usual {
        people[one].meet(&people[other]);
    }
    let waiting = people.iter_mut().zip(known);
    for (one, known) in waiting.filter(|(_, known)| *known < others) {
        one.everybody_online(others - known);
    }
    people[0].send(Command::CreateGroup {
        name: "Band".to_owned(),
        emblem: String::new(),
        members: people[1..].iter().map(|one| one.me).collect(),
        kind,
    });
    let group = people[0].opened();
    for one in &mut people[1..] {
        one.conversation(|conversation| conversation.id == group);
    }
    for one in &*people {
        one.send(Command::JoinVoice(group));
    }
    for one in people {
        one.voices(|voices| voices.own.is_some() && voices.others.len() == others);
    }
    group
}

#[test]
fn everybody_in_a_voice_can_watch_a_show() {
    let (mut anna, mut bob, mut carol, group) = meeting();
    for client in [&mut anna, &mut bob] {
        client.settings.show.height = 720;
        client.settings.show.rate = 30;
        client.send(Command::Configure(Box::new(client.settings.clone())));
    }
    anna.send(Command::StartShow(DUNES));
    let own = anna.shows(|shows| shows.own.is_some()).own.unwrap();
    assert_eq!(own.conversation, group);
    let shown = [(anna.me, own)];
    bob.shows(|shows| shows.others == shown);
    carol.shows(|shows| shows.others == shown);

    // Whoever has a small picture of it gets one that is not larger than that.
    let on_bobs_screen = bob.watch(anna.me, 180);
    let watching = [bob.me];
    anna.shows(|shows| shows.audience == watching);
    let first = next_picture(&on_bobs_screen, 180, 0);
    next_picture(&on_bobs_screen, 180, first + 10);
    // Whoever looks at it closely gets all of it, also in a small window.
    let on_carols_screen = carol.watch(anna.me, 300);
    let mut last = next_picture(&on_carols_screen, 720, first + 10);
    let makings = anna.shows(|shows| shows.audience.len() == 2).makings;
    // What she does with that window is nothing that anybody else can see.
    for height in [500, 620, 1400, 290] {
        carol.send(Command::WatchShow(
            anna.me,
            Size::new(height * 16 / 9, height),
        ));
        last = next_picture(&on_carols_screen, 720, last + 5);
        assert_eq!(on_carols_screen.figures().size.height, 720);
    }
    // Whoever did not ask is not disturbed by that for long.
    next_picture(&on_bobs_screen, 720, first);
    // Both sides know how it is going.
    let made = makings.unwrap().read();
    let figures = on_carols_screen.figures();
    assert_eq!((made[0].layer, made[0].size), (0, figures.size));
    assert_eq!(Some(made[0].format), figures.format);
    assert!(made[0].bits > 0 && made[0].rate > 0.0, "{made:?}");
    assert!(figures.maker.is_some(), "{figures:?}");

    // Looking away and leaving both end it.
    bob.send(Command::LeaveShow(anna.me));
    bob.shows(|shows| shows.watched.is_empty() && shows.others.len() == 1);
    let watching = [carol.me];
    anna.shows(|shows| shows.audience == watching);
    carol.send(Command::LeaveVoice);
    carol.shows(|shows| shows.watched.is_empty());
    anna.shows(|shows| shows.audience.is_empty());

    // Two people can show something at the same time.
    bob.send(Command::StartShow(DUNES));
    anna.shows(|shows| shows.others.len() == 1);
    let on_annas_screen = anna.watch(bob.me, 180);
    let on_bobs_screen = bob.watch(anna.me, 180);
    next_picture(&on_annas_screen, 180, 0);
    next_picture(&on_bobs_screen, 180, 0);

    // A show ends with the voice of whoever shows it.
    anna.send(Command::LeaveVoice);
    anna.shows(|shows| shows.own.is_none() && shows.watched.is_empty());
    bob.shows(|shows| shows.watched.is_empty() && shows.others.is_empty());
}

#[test]
fn everybody_hears_who_watches() {
    let (anna, mut bob, mut carol, _) = meeting();
    let host = anna.me;
    let by = |mut peers: Vec<PeerId>| {
        peers.sort_unstable();
        move |shows: &Shows| shows.watchers == [(host, peers.clone())]
    };
    anna.send(Command::StartShow(DUNES));
    // Nobody is something that one can know as well.
    bob.shows(by(vec![]));
    carol.shows(by(vec![]));
    bob.watch(host, 180);
    carol.shows(by(vec![bob.me]));
    carol.watch(host, 180);
    bob.shows(by(vec![bob.me, carol.me]));
    carol.shows(by(vec![bob.me, carol.me]));
    bob.send(Command::LeaveShow(host));
    carol.shows(by(vec![carol.me]));
    // Also when nobody is left.
    carol.send(Command::LeaveShow(host));
    bob.shows(by(vec![]));

    // Whoever watches does not belong to the next show, and nothing stays of one that is over.
    bob.watch(host, 180);
    carol.shows(by(vec![bob.me]));
    anna.send(Command::EndShow);
    carol.shows(|shows| shows.others.is_empty() && shows.watchers.is_empty());
    anna.send(Command::StartShow(DUNES));
    carol.shows(by(vec![]));
}

#[test]
fn what_nobody_can_see_is_only_heard() {
    let (mut anna, mut bob, mut carol, _) = meeting();
    anna.send(Command::StartShow(DUNES));
    for client in [&mut bob, &mut carol] {
        client.shows(|shows| shows.others.len() == 1);
    }
    let on_bobs_screen = bob.watch(anna.me, 180);
    let watching = [bob.me];
    let makings = anna.shows(|shows| shows.audience == watching).makings;
    let makings = makings.unwrap();
    next_picture(&on_bobs_screen, 180, 0);
    assert_eq!(makings.read().len(), 1);

    // Bob does something else, so nothing is made any more. He still hears it.
    let start = Instant::now();
    while !makings.read().is_empty() {
        assert!(start.elapsed() < PATIENCE, "{:?}", makings.read());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(start.elapsed() > Duration::from_secs(2), "that was hasty");
    bob.hears_dunes(1.0);
    let number = |viewer: &Viewer| Scenery::read(&viewer.picture().unwrap()).unwrap();
    // On a slow computer, the last ones may still be on their way.
    let mut last = number(&on_bobs_screen);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        match number(&on_bobs_screen) {
            now if now == last => break,
            now => last = now,
        }
        assert!(start.elapsed() < 2 * PATIENCE, "pictures come all the time");
    }

    // Somebody else who looks gets pictures, but he does not.
    let on_carols_screen = carol.watch(anna.me, 180);
    let first = next_picture(&on_carols_screen, 180, last);
    next_picture(&on_carols_screen, 180, first + 20);
    assert_eq!(number(&on_bobs_screen), last);
    assert!(on_bobs_screen.figures().rate < 0.1);

    // As soon as he looks again, they come. Everybody has always known that he watches.
    let now = next_picture(&on_carols_screen, 180, first);
    next_picture(&on_bobs_screen, 180, now);
    while let Ok(event) = anna.events.try_recv() {
        if let Event::Shows(shows) = event {
            assert!(shows.audience.contains(&bob.me), "{shows:?}");
        }
    }

    // Whoever wants them in any case gets them in any case.
    bob.settings.show.pause_unseen = false;
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    let now = next_picture(&on_bobs_screen, 180, now);
    std::thread::sleep(Duration::from_secs(4));
    assert!(on_bobs_screen.is_unseen());
    assert!(number(&on_bobs_screen) > now + 40);
    bob.settings.show.pause_unseen = true;
    bob.send(Command::Configure(Box::new(bob.settings.clone())));
    let start = Instant::now();
    while on_bobs_screen.figures().rate > 0.0 {
        assert!(start.elapsed() < PATIENCE, "{:?}", on_bobs_screen.figures());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_show_is_heard_by_whoever_wants_to() {
    let (mut anna, mut bob, mut carol, _) = meeting();
    anna.send(Command::StartShow(DUNES));
    let has_sound = |has_sound| {
        move |shows: &Shows| {
            let mut others = shows.others.iter();
            others.any(|(_, show)| show.has_sound == has_sound)
        }
    };
    bob.shows(has_sound(true));
    carol.shows(has_sound(true));
    // Only whoever watches hears it as well, together with everybody who talks.
    bob.watch(anna.me, 180);
    bob.hears_dunes(1.0);
    bob.hears_only(&["A", "C"]);
    carol.hears_dunes(0.0);
    anna.hears_dunes(0.0);

    // Everybody chooses how loud it is. That does not change any voice.
    let prefer = |show_volume, show_muted| PeerPreferences {
        show_volume,
        show_muted,
        ..PeerPreferences::default()
    };
    bob.send(Command::SetPreferences(anna.me, prefer(0.5, false)));
    bob.hears_dunes(0.5);
    bob.send(Command::SetPreferences(anna.me, prefer(0.5, true)));
    bob.hears_dunes(0.0);
    carol.watch(anna.me, 180);
    carol.hears_dunes(1.0);
    bob.send(Command::SetPreferences(anna.me, prefer(1.5, false)));
    bob.hears_dunes(1.5);
    bob.hears_only(&["A", "C"]);
    bob.send(Command::Deafen(true));
    bob.hears_dunes(0.0);
    bob.send(Command::Deafen(false));
    bob.hears_dunes(1.5);

    // It can be switched off and on again while everybody watches.
    for sound in [false, true] {
        anna.settings.show.sound = sound;
        anna.send(Command::Configure(Box::new(anna.settings.clone())));
        bob.shows(has_sound(sound));
        let loudness = f32::from(u8::from(sound));
        carol.hears_dunes(loudness);
        bob.hears_dunes(loudness * 1.5);
    }
    carol.send(Command::LeaveShow(anna.me));
    carol.hears_dunes(0.0);
    anna.send(Command::EndShow);
    bob.hears_dunes(0.0);
    bob.hears_only(&["A", "C"]);
    anna.shows(|shows| shows.own.is_none());
}

#[test]
fn a_show_survives_a_new_connection() {
    let (anna, mut bob, chat) = acquaintances();
    anna.send(Command::JoinVoice(chat));
    bob.voices(|voices| !voices.calls.is_empty());
    bob.send(Command::JoinVoice(chat));
    bob.voices(|voices| voices.own.is_some());
    anna.send(Command::StartShow(DUNES));
    bob.shows(|shows| shows.others.len() == 1);
    let viewer = bob.watch(anna.me, 180);
    next_picture(&viewer, 180, 0);

    // Whoever crashes finds the show again.
    std::thread::sleep(Duration::from_secs(5));
    let mut again = bob.reborn();
    again.send(Command::OpenDirect(anna.me));
    again.meet(&anna);
    again.online(anna.me);
    drop(bob);
    // They also hear who watches.
    again.shows(|shows| shows.others.len() == 1 && shows.watchers.len() == 1);
    // Nobody can watch from outside.
    again.send(Command::WatchShow(anna.me, Size::new(320, 180)));
    again.send(Command::JoinVoice(chat));
    again.voices(|voices| voices.own.is_some());
    let viewer = again.watch(anna.me, 180);
    next_picture(&viewer, 180, 0);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn packets_go_before_other_programs() {
    use lanlah_punctual::{Rush, Turn};

    let runtime = crate::runtime().unwrap();
    let _rush = Rush::begin();
    // Both threads hear of it when they wake up, and all of these need both of them.
    let look = || async {
        tokio::time::sleep(Duration::from_millis(5)).await;
        std::thread::sleep(Duration::from_millis(20));
        Turn::current()
    };
    let couriers: Vec<_> = (0..20).map(|_| runtime.spawn(look())).collect();
    let others: Vec<_> = (0..20)
        .map(|_| runtime.spawn_blocking(Turn::current))
        .collect();
    runtime.block_on(async {
        for courier in couriers {
            assert_eq!(courier.await.unwrap(), Some(Turn::Early));
        }
        for other in others {
            assert_eq!(other.await.unwrap(), Some(Turn::Usual));
        }
    });
}
