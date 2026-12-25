//! Complete clients talking to each other over the loopback interface.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::{Body, Timestamp};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;

use crate::Settings;
use crate::{Command, Content, Conversation, Engine, Entry, Event, Kind, Part, Paths, Person};

const PATIENCE: Duration = Duration::from_secs(20);

struct Client {
    home: TempDir,
    settings: Settings,
    engine: Option<Engine>,
    events: mpsc::UnboundedReceiver<Event>,
    me: PeerId,
    port: u16,
}

impl Client {
    fn new(name: &str) -> Self {
        Self::with(name, |_settings| {})
    }

    /// Starts a client that ignores the real networks, so that tests neither
    /// disturb each other nor anybody nearby.
    fn with(name: &str, change: impl FnOnce(&mut Settings)) -> Self {
        let mut settings = Settings::default();
        settings.profile.name = name.to_owned();
        settings.network.port = 0;
        settings.network.discovery_port = 0;
        settings.network.ignored = lanlah_net::attached()
            .unwrap()
            .into_iter()
            .map(|network| network.name)
            .collect();
        change(&mut settings);
        Self::open(tempfile::tempdir().unwrap(), settings)
    }

    fn open(home: TempDir, settings: Settings) -> Self {
        let paths = Paths::within(home.path());
        let (engine, mut events) = Engine::start(paths, settings.clone()).unwrap();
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
        }
    }

    fn restart(mut self) -> Self {
        self.engine.take().unwrap().quit();
        Self::open(self.home, self.settings)
    }

    fn send(&self, command: Command) {
        self.engine.as_ref().unwrap().send(command);
    }

    fn meet(&self, other: &Self) {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, other.port));
        self.send(Command::Introduce(other.me, address));
    }

    /// Waits for an event that `pick` is interested in.
    fn wait<T>(&mut self, what: &str, mut pick: impl FnMut(Event) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            match self.events.try_recv() {
                Ok(event) => {
                    if let Some(found) = pick(event) {
                        return found;
                    }
                }
                Err(TryRecvError::Empty) if start.elapsed() < PATIENCE => {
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
                part = Part::Before(first.time);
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

    bob.send(Command::MarkRead(chat, history[1].time));
    bob.conversation(|c| c.unread == 0);
    let read = alice.wait("a read receipt", |event| match event {
        Event::Seen(conversation, peer, up_to) => Some((conversation, peer, up_to)),
        _ => None,
    });
    assert_eq!(read, (chat, bob.me, history[1].time));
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
    let (page, older, newer) = alice.load(chat, Part::Around(all[50].time));
    assert!(older && newer);
    assert_eq!(page, all[21..81]);
    let (page, older, newer) = alice.load(chat, Part::After(all[80].time));
    assert!(older && !newer);
    assert_eq!(page, all[81..]);
    let (page, older, newer) = alice.load(chat, Part::Around(all[2].time));
    assert!(!older && newer);
    assert_eq!(texts(&page).first(), Some(&"0"));
}
