//! Lets a plugin do everything that it can do, and everything that it should not do.
//!
//! The plugin is `plugins/tester`, compiled and kept next to this file. With `LANLAH_TESTER`,
//! another one is taken, for instance one that was compiled just now.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use lanlah_engine::settings::{Made, Noise};
use lanlah_engine::wire::card::{Card, PluginId};
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::wire::control::{Availability, Presence, Profile};
use lanlah_engine::wire::id::{BlobHash, ConversationId, OpId, PeerId};
use lanlah_engine::wire::identity::Identity;
use lanlah_engine::wire::op::{Attachment, Body, Media, Message, Op, Timestamp};
use lanlah_engine::wire::order::GroupKind;
use lanlah_engine::{
    BLOCK, Command, Commander, Content, Dealt, Draft, Event, Interest, Machines, Paths,
    PeerPreferences, Person, Settings,
};
use lanlah_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::timeout;

use crate::house::{Checked, House, Mood, News, Player, Resident, Source, Surroundings};
use crate::mirror::Mirror;
use crate::needs::{Extent, Grants, Need};
use crate::package::Package;
use crate::programs::Request;
use crate::trial;
use crate::types::{Deed, NoteTone, Part, Spot, View};
use crate::visitor::Who;

/// Nothing in here takes longer, not even on a computer that is busy with something else.
const PATIENCE: Duration = Duration::from_secs(60);

fn code() -> &'static [u8] {
    static CODE: OnceLock<Vec<u8>> = OnceLock::new();
    CODE.get_or_init(|| match std::env::var_os("LANLAH_TESTER") {
        Some(path) => fs::read(path).unwrap(),
        None => include_bytes!("tests/tester.wasm").to_vec(),
    })
}

/// What it says about itself, but for how it is built.
static TOML: LazyLock<String> = LazyLock::new(|| {
    let whole = include_str!("../../../plugins/tester/plugin.toml");
    let (before, behind) = whole.split_once("[build]").unwrap();
    let (_build, behind) = behind.split_once("[needs]").unwrap();
    format!("{before}[needs]{behind}")
});

/// A house, and everything around it.
struct Rig {
    folder: TempDir,
    paths: Paths,
    runtime: Runtime,
    /// Signs plugins.
    author: Identity,
    me: Identity,
    friend: Identity,
    clock: Clock,
    store: Store,
    /// What their friend has, who also writes something from time to time.
    theirs: Store,
    ops: Vec<Op>,
    /// A group with somebody else.
    group: ConversationId,
    house: Option<House>,
    news: UnboundedReceiver<News>,
    commands: UnboundedReceiver<Command>,
    /// The latest that is known.
    residents: Vec<Resident>,
    /// Everything else that was said.
    said: Vec<News>,
    /// Whether it has asked for what holds.
    is_awake: bool,
}

fn wording() -> crate::visitor::Wording {
    Arc::new(|matter, _, _, language| format!("{language}: {matter:?}"))
}

impl Rig {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let paths = Paths::within(folder.path());
        let (me, friend) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let mut store = Store::open(&paths.history(), me.peer()).unwrap();
        let (name, emblem) = ("Friends".to_owned(), "🎲".to_owned());
        let created = store.create_group(&me, name, emblem, vec![friend.peer()]);
        let created = created.unwrap().0;
        let group = created.header().conversation;
        let theirs = folder.path().join("theirs.db");
        let theirs = Store::open(&theirs, friend.peer()).unwrap();
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let clock = Clock::default();
        let (house, news, commands) = open(&paths, me.peer(), &clock);
        Self {
            folder,
            paths,
            runtime,
            author: Identity::generate().unwrap(),
            me,
            friend,
            clock,
            store,
            theirs,
            ops: vec![created],
            group,
            house: Some(house),
            news,
            commands,
            residents: Vec::new(),
            said: Vec::new(),
            is_awake: false,
        }
    }

    /// Closes the house and opens it once more, as if LANlah was started again.
    fn restart(&mut self) {
        self.house.take().unwrap().close();
        self.residents.clear();
        self.said.clear();
        self.is_awake = false;
        let (house, news, commands) = open(&self.paths, self.me.peer(), &self.clock);
        (self.house, self.news, self.commands) = (Some(house), news, commands);
    }

    fn house(&self) -> &House {
        self.house.as_ref().unwrap()
    }

    fn mirror(&self) -> Mirror {
        let mut mirror = Mirror::new(self.me.peer(), settings());
        let friend = person(self.friend.peer(), "Salem");
        mirror.people.insert(friend.id, friend);
        for chat in self.store.conversations().unwrap() {
            mirror.chats.insert(chat.id, chat);
        }
        mirror.current = Some(self.group);
        mirror
    }

    /// Takes in what the house says, until something is so.
    fn until<T>(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> Option<T>) -> T {
        let begin = Instant::now();
        loop {
            while let Ok(news) = self.news.try_recv() {
                match news {
                    News::Wanted => {
                        self.house().wake(self.mirror());
                        self.is_awake = true;
                    }
                    News::Residents(all) => self.residents = all,
                    other => self.said.push(other),
                }
            }
            if let Some(result) = is_so(self) {
                return result;
            }
            assert!(
                begin.elapsed() < PATIENCE,
                "waiting for {what}: {:?} {:?} {:?}",
                self.residents.iter().map(|r| &r.mood).collect::<Vec<_>>(),
                self.residents
                    .iter()
                    .map(|r| r.status.lines())
                    .collect::<Vec<_>>(),
                self.said,
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Writes a plugin into a folder and packs it.
    fn pack(&self, toml: &str, code: Option<&[u8]>, author: &Identity) -> PathBuf {
        let folder = tempfile::tempdir_in(self.folder.path()).unwrap();
        fs::write(folder.path().join("plugin.toml"), toml).unwrap();
        if let Some(code) = code {
            fs::write(folder.path().join("plugin.wasm"), code).unwrap();
        }
        let bytes = Package::pack(folder.path(), author).unwrap();
        let path = self.folder.path().join("some.lanlah");
        fs::write(&path, bytes).unwrap();
        path
    }

    /// Adds a plugin, as the user does it.
    fn add(&mut self, toml: &str, code: Option<&[u8]>, grants: Grants) -> PluginId {
        let path = self.pack(toml, code, &self.author);
        self.open(path, grants)
    }

    /// The same for a file.
    fn open(&mut self, path: PathBuf, grants: Grants) -> PluginId {
        self.house().look_at(path, Source::File);
        let candidate = self.until("a candidate", |rig| {
            let is_candidate =
                |news: &News| matches!(news, News::Candidate(_) | News::NoCandidate(..));
            let place = rig.said.iter().position(is_candidate)?;
            Some(rig.said.remove(place))
        });
        let News::Candidate(candidate) = candidate else {
            panic!("{candidate:?}");
        };
        let id = candidate.id.clone();
        self.house().add(candidate, grants);
        id
    }

    fn resident(&self, id: &PluginId) -> Option<&Resident> {
        self.residents.iter().find(|resident| resident.id == *id)
    }

    fn mood(&self, id: &PluginId) -> Option<Mood> {
        self.resident(id).map(|resident| resident.mood.clone())
    }

    /// Adds the tester with these grants, and waits until it is there.
    fn tester(&mut self, grants: Grants) -> PluginId {
        let id = self.add(&TOML, Some(code()), grants);
        self.until("the tester", |rig| {
            matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
        });
        id
    }

    fn lines(&self, id: &PluginId) -> Vec<String> {
        let resident = self.resident(id);
        let lines = resident.map_or_else(Vec::new, |resident| resident.status.lines());
        lines.into_iter().map(|line| line.text).collect()
    }

    /// Lets the tester do something in the group, and returns what it writes down. It can hear
    /// of something else in the meantime, which does not count. `count` has to be all that it
    /// writes, or else the rest turns up in what it does next.
    fn act(&mut self, id: &PluginId, name: &str, value: &str, count: usize) -> Vec<String> {
        let written = |rig: &Self| {
            let mut lines = rig.lines(id);
            lines.retain(|line| !line.starts_with("heard "));
            lines
        };
        let before = written(self).len();
        self.house().act(
            id.clone(),
            Deed {
                name: name.to_owned(),
                spot: Spot::Chat(self.group.to_string()),
                value: (!value.is_empty()).then(|| value.to_owned()),
            },
        );
        self.until(name, |rig| {
            let lines = written(rig);
            (lines.len() >= before + count).then(|| lines[before..].to_vec())
        })
    }

    fn commands(&mut self) -> Vec<Command> {
        std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
    }

    /// Writes something into the group, by the user or by their friend.
    fn write(&mut self, by_me: bool, message: Message) -> Op {
        let body = Body::Posted(message);
        let op = if by_me {
            self.store.append(&self.me, self.group, body).unwrap().0
        } else {
            for op in &self.ops {
                self.theirs.insert(op, None).unwrap();
            }
            let op = self
                .theirs
                .append(&self.friend, self.group, body)
                .unwrap()
                .0;
            self.store.insert(&op, None).unwrap();
            op
        };
        self.ops.push(op.clone());
        op
    }

    /// Tells the house that something was written.
    fn announce(&self, id: OpId) {
        let entry = self.store.entry(id).unwrap().unwrap();
        self.house().hear(&Event::Entries {
            conversation: self.group,
            added: vec![entry],
            changed: Vec::new(),
        });
    }
}

fn settings() -> Settings {
    let mut settings = Settings::default();
    settings.profile.name = "Rayan".to_owned();
    settings
}

fn person(id: PeerId, name: &str) -> Person {
    Person {
        id,
        profile: Profile {
            name: name.to_owned(),
            ..Profile::default()
        },
        presence: Presence::default(),
        preferences: PeerPreferences::default(),
        wire: None,
        connection: None,
        version: None,
        ahead: None,
        last_seen: Timestamp::default(),
    }
}

fn attachment() -> Attachment {
    Attachment {
        hash: BlobHash::from_bytes([5; 32]),
        name: "a.txt".to_owned(),
        size: 5,
        media: Media::File,
        is_once: false,
        film: None,
    }
}

fn open(
    paths: &Paths,
    me: PeerId,
    clock: &Clock,
) -> (House, UnboundedReceiver<News>, UnboundedReceiver<Command>) {
    let (engine, commands) = Commander::detached();
    let (house, news) = House::open(Surroundings {
        me,
        engine,
        paths: paths.clone(),
        clock: clock.clone(),
        settings: settings(),
        wording: wording(),
        is_trial: false,
    })
    .unwrap();
    (house, news, commands)
}

fn text(text: &str) -> Message {
    Message {
        text: text.to_owned(),
        ..Message::default()
    }
}

#[test]
fn a_plugin_does_what_it_may_do() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let friend = rig.friend.peer().to_string();
    let first = rig.write(true, text("one")).id();
    let second = rig.write(true, text("two")).id();

    let lines = rig.act(&id, "people", "", 1);
    assert!(
        lines[0].contains("Rayan") && lines[0].contains("Salem"),
        "{lines:?}"
    );
    let lines = rig.act(&id, "person", "nobody", 1);
    assert_eq!(lines, ["Err(Fault::Unknown)"]);
    let lines = rig.act(&id, "chats", "", 1);
    assert!(
        lines[0].contains("Friends") && lines[0].contains("send-files"),
        "{lines:?}"
    );
    let lines = rig.act(&id, "with", &friend, 1);
    let direct = ConversationId::direct(rig.me.peer(), rig.friend.peer());
    assert_eq!(lines, [format!("Ok({:?})", direct.to_string())]);

    let lines = rig.act(&id, "read", "", 2);
    assert!(
        lines[0].contains("\"one\"") && lines[0].contains("\"two\""),
        "{lines:?}"
    );
    assert!(
        lines[1].contains("\"one\"") && !lines[1].contains("\"two\""),
        "{lines:?}"
    );
    let lines = rig.act(&id, "after", "", 2);
    assert_eq!(lines[0], "Ok(1)");
    assert!(lines[1].contains(&second.to_string()), "{lines:?}");

    rig.act(&id, "create", &format!("Class|{friend}"), 1);
    rig.act(&id, "change", &format!("Others|{friend}"), 5);
    rig.act(&id, "send", "hello", 1);
    rig.act(&id, "deal", "", 1);
    let lines = rig.act(&id, "touch", &first.to_string(), 5);
    assert_eq!(lines, ["Ok(())"; 5]);
    let commands = rig.commands();
    let (peer, chat) = (rig.friend.peer(), rig.group);
    assert!(
        matches!(&commands[..], [
        Command::CreateGroup { name, kind: GroupKind::Class, members, .. },
        Command::ChangeGroup { name: Some(other), .. },
        Command::AddMembers(..),
        Command::RemoveMember(_, removed),
        Command::SetInterest(_, Interest::Nothing),
        Command::RemoveMember(..),
        Command::Post { text, .. },
        Command::Deal { card, .. },
        Command::Edit(_, edited, new),
        Command::React { on: true, .. },
        Command::Pin(_, _, true),
        Command::Move { data, .. },
        Command::Delete(..),
    ] if name == "Class" && members[..] == [peer] && other == "Others" && *removed == peer
        && text == "hello" && card.plugin == id && card.data == [7] && *edited == first
        && new == "changed" && data[..] == [1]),
        "{commands:?}"
    );
    assert!(commands.iter().all(|command| match command {
        Command::Post { conversation, .. } | Command::Deal { conversation, .. } => {
            *conversation == chat
        }
        _ => true,
    }));
}

#[test]
fn a_plugin_takes_part_in_voices_and_votes() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let friend = rig.friend.peer().to_string();
    let first = rig.write(true, text("one")).id();
    let lines = rig.act(&id, "votes", &first.to_string(), 1);
    assert_eq!(lines, ["(Ok([]), Ok(()))"]);
    let lines = rig.act(&id, "voice", &friend, 4);
    assert!(lines[0].contains("is-muted: false"), "{lines:?}");
    assert_eq!(lines[1..], ["Ok(())", "Ok(())", "(Ok(()), Ok(()), Ok(()))"]);
    let lines = rig.act(&id, "shows", &friend, 2);
    assert!(lines[0].contains("does not talk to anybody"), "{lines:?}");
    let commands = rig.commands();
    assert!(
        matches!(
            commands[..],
            [
                Command::Vote { agrees: true, .. },
                Command::JoinVoice(_),
                Command::SetPreferences(..),
                Command::Mute(true),
                Command::Deafen(true),
                Command::LeaveVoice,
                Command::EndShow,
                Command::LeaveShow(_),
            ]
        ),
        "{commands:?}"
    );
}

#[test]
fn a_plugin_has_what_every_program_needs() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let lines = rig.act(&id, "keep", "score|12", 2);
    assert_eq!(lines, ["Ok(())", "(Ok(Some([49, 50])), Ok([\"score\"]))"]);
    let lines = rig.act(&id, "settings", "", 5);
    assert_eq!(lines[..3], ["Ok(true)", "Ok(\"100\")", "Ok(())"]);
    assert!(
        lines[3].contains("Wrong") && lines[4].contains("Unknown"),
        "{lines:?}"
    );
    rig.until("new settings", |rig| {
        rig.said.iter().find_map(|news| match news {
            News::Configure(settings) => Some(settings.appearance.scale),
            _ => None,
        })
    });
    let lines = rig.act(&id, "time", "", 1);
    assert_eq!(lines, ["(true, 0)"]);
    let lines = rig.act(&id, "timer", "later", 1);
    assert_eq!(lines, ["Ok(())"]);
    rig.until("the timer", |rig| {
        let heard = "heard Event::Timer(\"later\")".to_owned();
        rig.lines(&id).contains(&heard).then_some(())
    });
    let lines = rig.act(&id, "system", "", 5);
    assert_eq!(lines[0], "printed true");
    assert_eq!(lines[1..], ["0", "true", "true", "without an end"]);
}

#[test]
fn a_plugin_cannot_do_what_nobody_has_allowed() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::default());
    let peer = rig.friend.peer().to_string();
    let one = rig.write(true, text("one")).id().to_string();
    for (name, value, count) in [
        ("people", "", 3),
        ("chats", "", 3),
        ("busy", "", 2),
        ("show", "", 2),
        ("create", "Class|", 2),
        ("change", "Others|", 10),
        ("read", "", 4),
        ("send", "hello", 2),
        ("deal", "", 2),
        ("touch", &one, 10),
        ("votes", &one, 3),
        ("voice", &peer, 11),
        ("shows", &peer, 7),
        ("files", &one, 7),
        ("fetch", "https://example.org/", 2),
        ("renew", "", 2),
    ] {
        // Every single call leaves a note of its own next to the answer.
        let lines = rig.act(&id, name, value, count);
        for line in &lines {
            let is_refused = line.contains("NotAllowed") || line.contains("is not allowed");
            assert!(is_refused && !line.contains("Ok("), "{name}: {lines:?}");
        }
    }
    let commands = rig.commands();
    assert!(commands.is_empty(), "{commands:?}");
    // It hears nothing either.
    let said = rig.write(false, text("roll please")).id();
    rig.announce(said);
    rig.act(&id, "keep", "a|b", 2);
    let lines = rig.lines(&id);
    assert!(
        !lines.iter().any(|line| line.contains("heard")),
        "{lines:?}"
    );
    // The user can change their mind at any time.
    rig.house()
        .allow(id.clone(), Need::People, Extent::Everywhere(true));
    let is_allowed = |rig: &mut Rig| rig.resident(&id)?.grants.has(Need::People).then_some(());
    rig.until("a grant", is_allowed);
    let lines = rig.act(&id, "people", "", 1);
    assert!(lines[0].contains("Salem"), "{lines:?}");
    // Nobody can allow what stands nowhere.
    let resident = rig.resident(&id).unwrap();
    assert_eq!(resident.status.calls()["people"], 5);
}

#[test]
fn some_things_are_allowed_in_some_conversations_only() {
    let mut rig = Rig::new();
    let (name, emblem) = ("Family".to_owned(), String::new());
    let created = rig.store.create_group(&rig.me, name, emblem, Vec::new());
    let family = created.unwrap().0.header().conversation;
    let mut grants = Grants::default();
    let some = Extent::Some(BTreeSet::from([family.to_string()]));
    for need in [Need::Read, Need::Write] {
        grants.set(need, some.clone());
    }
    let id = rig.tester(grants);
    let said = rig.write(true, text("one")).id();
    // The deeds happen in the other group. A refusal is one line more.
    for (name, count) in [("read", 3), ("send", 2)] {
        let lines = rig.act(&id, name, "hello", count);
        assert!(
            lines.iter().any(|line| line.contains("NotAllowed")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains("\"one\"")),
            "{lines:?}"
        );
    }
    rig.announce(said);
    rig.group = family;
    let secret = rig.write(true, text("one here")).id();
    let lines = rig.act(&id, "read", "", 2);
    assert!(
        lines.iter().all(|line| line.contains("one here")),
        "{lines:?}"
    );
    rig.announce(secret);
    rig.until("the message", |rig| {
        let lines = rig.lines(&id);
        let is_it = |line: &String| line.starts_with("heard") && line.contains("one here");
        lines.iter().any(is_it).then_some(())
    });
    assert_eq!(rig.act(&id, "send", "hello", 1), ["Ok(())"]);
    assert_eq!(rig.commands().len(), 1);
}

#[test]
fn whoever_hangs_or_crashes_is_ended() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::default());
    let spot = || Deed {
        name: String::new(),
        spot: Spot::Key(None),
        value: None,
    };
    for (name, reason, note) in [
        ("hang", "took too long", ""),
        ("crash", "unreachable", "on purpose"),
        ("hoard", "more memory", ""),
    ] {
        rig.house().act(
            id.clone(),
            Deed {
                name: name.into(),
                ..spot()
            },
        );
        rig.until(name, |rig| match rig.mood(&id)? {
            Mood::Broken(why) => {
                assert!(why.contains(reason), "{name}: {why}");
                Some(())
            }
            _ => None,
        });
        let lines = rig.lines(&id).join("\n");
        assert!(lines.contains(note), "{name}: {lines}");
        // Whatever is asked of it now is lost, and it can start again.
        rig.house().draw(id.clone(), "panel".to_owned());
        rig.house().start_again(id.clone());
        rig.until("another start", |rig| {
            matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
        });
    }
    let status = Arc::clone(&rig.resident(&id).unwrap().status);
    assert!(status.worked() > Duration::from_secs(2));
    assert!(
        (1 << 20..32 << 20).contains(&status.memory()),
        "{}",
        status.memory()
    );
    // A plugin that cannot even start says why.
    for (value, reason) in [
        ("fail", "it does not want to"),
        ("crash", "unreachable"),
        ("hang", "took too long"),
    ] {
        rig.act(&id, "keep", &format!("start|{value}"), 2);
        rig.house().start_again(id.clone());
        rig.until(value, |rig| match rig.mood(&id)? {
            Mood::Broken(why) => {
                assert!(why.contains(reason), "{value}: {why}");
                Some(())
            }
            _ => None,
        });
        // It goes on where it was, so its room has to be changed from outside.
        let folder = rig.resident(&id).unwrap().folder.clone();
        crate::keep::Keep::open(&folder.join("keep.db"))
            .unwrap()
            .remove("start")
            .unwrap();
        rig.house().start_again(id.clone());
        rig.until("another start", |rig| {
            matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
        });
    }
}

#[test]
fn a_plugin_is_still_there_the_next_time() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of([Need::People]));
    rig.act(&id, "keep", "score|12", 2);
    let folder = rig.resident(&id).unwrap().folder.clone();
    let made = |folder: &PathBuf| {
        let all = fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.path());
        all.filter(|path| path.extension().is_some_and(|ending| ending == "ready"))
            .count()
    };
    assert_eq!(made(&folder), 1);
    rig.restart();
    rig.until("the tester", |rig| {
        matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
    });
    let lines = rig.act(&id, "keep", "other|1", 2);
    assert!(
        lines[1].contains("[49, 50]") || lines[1].contains("\"score\""),
        "{lines:?}"
    );
    let grants = rig.resident(&id).unwrap().grants.clone();
    assert!(grants.has(Need::People) && !grants.has(Need::Read));

    // Whoever is switched off stays off.
    rig.house().switch(id.clone(), false);
    rig.until("nobody", |rig| (rig.mood(&id)? == Mood::Off).then_some(()));
    rig.restart();
    rig.until("nobody", |rig| (rig.mood(&id)? == Mood::Off).then_some(()));
    rig.house().switch(id.clone(), true);
    rig.until("the tester", |rig| {
        matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
    });

    // What was compiled before is not used if it is damaged.
    rig.house().switch(id.clone(), false);
    rig.until("nobody", |rig| (rig.mood(&id)? == Mood::Off).then_some(()));
    let ready = fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path());
    let ready = ready.filter(|path| path.extension().is_some_and(|ending| ending == "ready"));
    let ready = ready.last().unwrap();
    let mut bytes = fs::read(&ready).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    rig.restart();
    fs::write(&ready, bytes).unwrap();
    rig.until("the list", |rig| rig.mood(&id));
    rig.house().switch(id.clone(), true);
    rig.until("the tester", |rig| {
        matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
    });

    rig.house().remove(id.clone());
    rig.until("nothing", |rig| rig.mood(&id).is_none().then_some(()));
    rig.restart();
    assert!(!folder.exists());
}

#[test]
fn another_version_takes_over() {
    let mut rig = Rig::new();
    let toml = TOML.replace("[[noise]]\nname = \"half\"", "[[noise]]\nname = \"other\"");
    let id = rig.tester(Grants::of([Need::Read]));
    rig.act(&id, "keep", "score|12", 2);
    let newer = toml
        .replace("0.8.0", "0.9.0")
        .replace("read = \"To test it\"\n", "");
    let newer = newer.replace("\"messages\", ", "");
    let path = rig.pack(&newer, Some(code()), &rig.author);
    rig.house().look_at(path, Source::List);
    let candidate = rig.until("a candidate", |rig| match rig.said.pop()? {
        News::Candidate(candidate) => Some(candidate),
        _ => None,
    });
    let (version, grants) = candidate.before.clone().unwrap();
    assert_eq!((version.as_str(), grants.has(Need::Read)), ("0.8.0", true));
    rig.house().add(candidate, grants);
    rig.until("the new version", |rig| {
        let resident = rig.resident(&id)?;
        let is_new = resident.manifest.version == "0.9.0" && resident.source == Source::List;
        (is_new && matches!(resident.mood, Mood::Here(_))).then_some(())
    });
    assert_eq!(rig.residents.len(), 1);
    // It has what the old one has kept, but nothing that it does not ask for any more.
    let lines = rig.act(&id, "keep", "score|12", 2);
    assert!(lines[1].contains("score"), "{lines:?}");
    assert!(!rig.resident(&id).unwrap().grants.has(Need::Read));

    // The same name by somebody else is another plugin.
    let other = Identity::generate().unwrap();
    let mine = std::mem::replace(&mut rig.author, other);
    let theirs = rig.tester(Grants::default());
    assert!(theirs != id && rig.residents.len() == 2);
    rig.author = mine;
}

#[test]
fn plugins_draw_and_people_press() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::default());
    let drawn = |rig: &mut Rig| -> Option<Arc<View>> {
        let place = rig
            .said
            .iter()
            .position(|news| matches!(news, News::Drawn(..)))?;
        match rig.said.remove(place) {
            News::Drawn(_, name, view) if name == "panel" => Some(view),
            _ => None,
        }
    };
    rig.house().draw(id.clone(), "panel".to_owned());
    let view = rig.until("a panel", drawn);
    assert!(matches!(&view.parts[1], Part::Text(text) if text.text == "pressed 0 times"));
    rig.house().act(
        id.clone(),
        Deed {
            name: "press".into(),
            spot: Spot::Panel(("panel".into(), None)),
            value: None,
        },
    );
    rig.until("a wish", |rig| {
        rig.said
            .iter()
            .any(|news| matches!(news, News::Redraw(_)))
            .then_some(())
    });
    rig.house().draw(id.clone(), "panel".to_owned());
    let view = rig.until("a panel", drawn);
    assert!(matches!(&view.parts[1], Part::Text(text) if text.text == "pressed 1 times"));

    // A card, and what somebody has done with it.
    let card = Card {
        plugin: id.clone(),
        kind: "counter".into(),
        data: vec![7],
    };
    let message = Message {
        card: Some(card),
        ..text("A counter")
    };
    let op = rig.write(true, message).id();
    let step = Body::Moved {
        target: op,
        data: vec![2],
    };
    rig.store.append(&rig.me, rig.group, step).unwrap();
    let entry = rig.store.entry(op).unwrap().unwrap();
    let Content::Message {
        card: Some(dealt), ..
    } = entry.content
    else {
        panic!("{entry:?}");
    };
    let dealt: Dealt = dealt;
    let me = Player {
        me: rig.me.peer(),
        is_open: true,
    };
    rig.house().draw_card(op, &dealt, rig.me.peer(), me);
    let view = rig.until("a card", |rig| {
        rig.said.iter().find_map(|news| match news {
            News::CardDrawn(_, message, view) if *message == op => Some(Arc::clone(view)),
            _ => None,
        })
    });
    assert!(matches!(&view.parts[0], Part::Text(text) if text.text == "7 and 2"));
    assert_eq!(view.top.len(), 2);
    let (chat, by) = (rig.group, rig.me.peer());
    for name in ["nothing", "more"] {
        rig.house()
            .press(chat, op, &dealt, by, me, (name.into(), None));
    }
    let moved = rig.until("a step", |rig| rig.commands.try_recv().ok());
    let Command::Move { message, data, .. } = moved else {
        panic!("{moved:?}");
    };
    assert_eq!((message, data), (op, vec![1]));
    assert!(rig.commands().is_empty());
}

#[test]
fn messages_pass_through_plugins() {
    let mut rig = Rig::new();
    let mut grants = Grants::default();
    let some = Extent::Some(BTreeSet::from([rig.group.to_string()]));
    grants.set(Need::ChangeSent, some);
    let id = rig.tester(grants);
    let elsewhere = ConversationId::from_bytes([1; 16]);
    assert!(rig.house().filters(rig.group, Need::ChangeSent));
    assert!(!rig.house().filters(elsewhere, Need::ChangeSent));
    let check = |rig: &Rig, chat, text: &str| {
        let checked = rig.house().check(chat, text.to_owned());
        rig.runtime.block_on(checked)
    };
    let fine = |text: &str| Checked::Fine(text.to_owned());
    assert_eq!(check(&rig, rig.group, "teh cat"), fine("the cat"));
    assert_eq!(check(&rig, elsewhere, "teh cat"), fine("teh cat"));
    let stopped = Checked::Stopped("this is a secret".to_owned());
    assert_eq!(check(&rig, rig.group, "a secret"), stopped);

    let read = |rig: &Rig| {
        let by = rig.friend.peer();
        let messages =
            ["shout this", "say this"].map(|text| (OpId::from_bytes([3; 16]), by, text.to_owned()));
        rig.runtime
            .block_on(rig.house().read(rig.group, messages.to_vec()))
    };
    assert_eq!(read(&rig), [None, None]);
    rig.house()
        .allow(id.clone(), Need::ChangeShown, Extent::Everywhere(true));
    rig.until("a grant", |rig| {
        rig.resident(&id)?
            .grants
            .has(Need::ChangeShown)
            .then_some(())
    });
    assert_eq!(read(&rig), [Some("SHOUT THIS".to_owned()), None]);

    // Nobody waits for whoever does not answer.
    let begin = Instant::now();
    assert_eq!(check(&rig, rig.group, "wait"), fine("wait"));
    assert!(begin.elapsed() < Duration::from_secs(1));
    rig.until("the end", |rig| {
        matches!(rig.mood(&id)?, Mood::Broken(_)).then_some(())
    });
    assert_eq!(check(&rig, rig.group, "teh cat"), fine("teh cat"));
}

#[test]
fn models_work_on_the_voice() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of([Need::OwnVoice]));
    let made = |name: &str| Made {
        plugin: id.clone(),
        name: name.to_owned(),
    };
    let wear = |rig: &mut Rig, noise: Option<&str>, effect: Option<&str>| {
        let mut settings = settings();
        settings.voice.noise = noise.map_or(Noise::Everything, |_| Noise::Added);
        settings.voice.model = noise.map(made);
        settings.voice.effect = effect.map(made);
        rig.house().configure(&settings);
        rig.until("machines", |rig| match rig.commands.try_recv().ok()? {
            Command::Fit(machines) => machines.open(),
            _ => None,
        })
    };
    let hear = |machines: &mut Machines, is_noise: bool| {
        let mut block = [0.5; BLOCK];
        let machine = if is_noise {
            &mut machines.noise
        } else {
            &mut machines.effect
        };
        machine
            .as_mut()
            .unwrap()
            .run(&mut block)
            .then_some(block[479])
    };
    let mut machines = wear(&mut rig, Some("half"), Some("upside-down"));
    assert_eq!(hear(&mut machines, true), Some(0.25));
    assert_eq!(hear(&mut machines, false), Some(-0.5));
    let begin = Instant::now();
    for _ in 0..1000 {
        hear(&mut machines, true);
    }
    // 10 s of a voice.
    assert!(
        begin.elapsed() < Duration::from_secs(3),
        "{:?}",
        begin.elapsed()
    );

    // It can read what the plugin keeps, once it is made again.
    rig.act(&id, "keep", "gain|0.25", 2);
    assert_eq!(hear(&mut machines, true), Some(0.25));
    let lines = rig.act(&id, "renew", "", 1);
    assert_eq!(lines, ["Ok(())"]);
    let mut renewed = rig.until("machines", |rig| match rig.commands.try_recv().ok()? {
        Command::Fit(machines) => machines.open(),
        _ => None,
    });
    assert_eq!(hear(&mut renewed, true), Some(0.125));

    // Whoever hangs or crashes says so, and leaves the voice as it was.
    for name in ["late", "bad"] {
        let mut machines = wear(&mut rig, Some(name), None);
        assert!(machines.effect.is_none());
        let blocks: Vec<_> = (0..3).map(|_| hear(&mut machines, true)).collect();
        assert_eq!(blocks, [Some(0.5), Some(0.5), None], "{name}");
        let lines = rig.lines(&id);
        assert!(lines.iter().any(|line| line.starts_with(name)), "{lines:?}");
    }
    // One that does not exist is not there, and the window hears why.
    let machines = wear(&mut rig, Some("missing"), None);
    assert!(machines.noise.is_none());
    rig.until("a reason", |rig| {
        rig.said.iter().find_map(|news| match news {
            News::Fitted(made, Err(why)) => {
                assert_eq!((made.name.as_str(), why.is_empty()), ("missing", false));
                Some(())
            }
            _ => None,
        })
    });
    // Without permission, nothing gets near the voice.
    wear(&mut rig, Some("half"), None);
    rig.house()
        .allow(id.clone(), Need::OwnVoice, Extent::Everywhere(false));
    let machines = rig.until("machines", |rig| match rig.commands.try_recv().ok()? {
        Command::Fit(machines) => machines.open(),
        _ => None,
    });
    assert!(machines.noise.is_none());
}

#[test]
fn whatever_happens_reaches_those_who_want_to_know() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let said = rig.write(false, text("roll please")).id();
    rig.announce(said);
    rig.until("an answer", |rig| {
        rig.lines(&id).contains(&"Ok(())".to_owned()).then_some(())
    });
    let commands = rig.commands();
    assert!(
        matches!(&commands[..], [Command::Post { text, reply_to: Some(to), .. }]
        if text == "4" && *to == said),
        "{commands:?}"
    );
    let (peer, chat) = (rig.friend.peer(), rig.group);
    let mut friend = person(peer, "Salem the second");
    friend.preferences.blocked = true;
    rig.house().hear(&Event::Typing(chat, peer));
    rig.house().hear(&Event::Person(Box::new(friend)));
    rig.house().hear(&Event::Voices(Box::default()));
    rig.house().turn(None);
    rig.house().configure(&settings());
    // Nothing by somebody who is blocked, and nothing that is old.
    let blocked = rig.write(false, text("ignore me")).id();
    rig.announce(blocked);
    let old = rig.write(true, text("old")).id();
    let mut entry = rig.store.entry(old).unwrap().unwrap();
    entry.time = Timestamp::from_millis(entry.time.as_millis() - 10 * 60 * 1000);
    rig.house().hear(&Event::Entries {
        conversation: chat,
        added: vec![entry],
        changed: Vec::new(),
    });
    rig.act(&id, "people", "", 1);
    let all = rig.until("the last of it", |rig| {
        let all = rig.lines(&id).join("\n");
        all.contains("Ok([Someone").then_some(all)
    });
    for expected in [
        "Event::Writing",
        "Salem the second",
        "Event::Voice",
        "Event::Turned(None)",
        "Event::Settings",
    ] {
        assert!(all.contains(expected), "{expected}: {all}");
    }
    assert!(
        !all.contains("ignore me") && !all.contains("\"old\""),
        "{all}"
    );
}

#[test]
fn the_window_does_what_a_plugin_wants() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let lines = rig.act(&id, "window", "", 6);
    assert_eq!(lines[..4], ["Ok(())"; 4]);
    assert!(
        lines[4].contains("Wrong") && lines[5] == "(\"en\", true)",
        "{lines:?}"
    );
    let who = Who::Plugin(id.clone());
    rig.until("everything", |rig| {
        rig.said.retain(|news| !matches!(news, News::Added(_)));
        (rig.said.len() >= 8).then_some(())
    });
    let said = std::mem::take(&mut rig.said);
    assert!(
        matches!(&said[..], [
        News::Say(from, text, NoteTone::Good),
        News::Notify(..),
        News::Open(_, panel),
        News::Copy(copied),
        News::Visit(address),
        News::Insert(inserted),
        News::Redraw(_),
        News::Close(_),
    ] if *from == who && text == "well done" && panel == "panel" && copied == "copied"
        && address == "https://example.org/" && inserted == "inserted"),
        "{said:?}"
    );
    // An address could carry something out, so a page is like any other server.
    rig.house()
        .allow(id.clone(), Need::Web, Extent::Everywhere(false));
    let lines = rig.act(&id, "window", "", 8);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("NotAllowed(\"web\")")),
        "{lines:?}"
    );
    // Nobody is flooded.
    let lines = rig.act(&id, "flood", "", 1);
    assert_eq!(lines, ["20"]);
    let lines = rig.act(&id, "busy", "", 1);
    assert_eq!(lines, ["Ok(())"]);
    rig.until("a change", |rig| {
        let is_busy = |news: &News| matches!(news, News::Availability(Availability::Busy));
        rig.said.iter().any(is_busy).then_some(())
    });
}

#[test]
fn a_folder_is_followed_while_somebody_works_in_it() {
    let mut rig = Rig::new();
    let folder = rig.folder.path().join("work");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("plugin.toml"), TOML.as_str()).unwrap();
    fs::write(folder.join("plugin.wasm"), code()).unwrap();
    rig.house()
        .look_at(folder.clone(), Source::Folder(folder.clone()));
    let candidate = rig.until("a candidate", |rig| match rig.said.pop()? {
        News::Candidate(candidate) => Some(candidate),
        News::NoCandidate(_, why) => panic!("{why}"),
        _ => None,
    });
    let id = candidate.id.clone();
    rig.house().add(candidate, Grants::of([Need::People]));
    rig.until("the tester", |rig| {
        matches!(rig.mood(&id)?, Mood::Here(_)).then_some(())
    });
    fs::write(folder.join("plugin.toml"), TOML.replace("0.8.0", "0.8.1")).unwrap();
    rig.until("the change", |rig| {
        let resident = rig.resident(&id)?;
        let is_new = resident.manifest.version == "0.8.1" && resident.grants.has(Need::People);
        (is_new && matches!(resident.mood, Mood::Here(_))).then_some(())
    });
    // A mistake does not end what runs.
    fs::write(folder.join("plugin.toml"), "id = 5").unwrap();
    rig.until("a mistake", |rig| {
        let lines = rig.lines(&id);
        lines
            .iter()
            .any(|line| line.contains("cannot be used"))
            .then_some(())
    });
    assert!(matches!(rig.mood(&id), Some(Mood::Here(_))));
}

/// Another program, which speaks JSON.
struct Caller {
    lines: tokio::io::Lines<BufReader<ReadHalf<DuplexStream>>>,
    write: WriteHalf<DuplexStream>,
}

impl Caller {
    fn new(rig: &Rig) -> Self {
        let (here, there) = tokio::io::duplex(1 << 20);
        let path = Some(PathBuf::from("/usr/bin/deck"));
        rig.runtime.spawn(rig.house().serve(there, path));
        let (read, write) = tokio::io::split(here);
        Self {
            lines: BufReader::new(read).lines(),
            write,
        }
    }

    fn say(&mut self, rig: &Rig, line: &str) {
        let line = format!("{line}\n");
        rig.runtime
            .block_on(self.write.write_all(line.as_bytes()))
            .unwrap();
    }

    fn hear(&mut self, rig: &Rig) -> Value {
        let line = async { timeout(PATIENCE, self.lines.next_line()).await };
        let line = rig.runtime.block_on(line);
        serde_json::from_str(&line.unwrap().unwrap().unwrap()).unwrap()
    }

    fn ask(&mut self, rig: &Rig, method: &str, params: Value) -> Value {
        let mut line = json!({ "jsonrpc": "2.0", "id": 7, "method": method });
        line["params"] = params;
        self.say(rig, &line.to_string());
        let answer = self.hear(rig);
        assert_eq!(
            (&answer["id"], &answer["jsonrpc"]),
            (&json!(7), &json!("2.0"))
        );
        answer
    }

    /// Asks for something that has to work.
    fn get(&mut self, rig: &Rig, method: &str, params: Value) -> Value {
        let mut answer = self.ask(rig, method, params);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer["result"].take()
    }

    /// Asks for something that must not work.
    fn fail(&mut self, rig: &Rig, method: &str, params: Value) -> i64 {
        let answer = self.ask(rig, method, params);
        answer["error"]["code"]
            .as_i64()
            .unwrap_or_else(|| panic!("{method}: {answer}"))
    }
}

fn asks(rig: &mut Rig) -> Request {
    rig.until("a question", |rig| {
        let place = rig
            .said
            .iter()
            .position(|news| matches!(news, News::Asks(_)))?;
        match rig.said.remove(place) {
            News::Asks(request) => Some(request),
            _ => None,
        }
    })
}

#[test]
fn another_program_has_to_ask_once() {
    let mut rig = Rig::new();
    let mut deck = Caller::new(&rig);
    // Nobody hears anything before that.
    assert_eq!(deck.fail(&rig, "people.me", json!({})), -32003);
    deck.say(&rig, "nonsense");
    assert_eq!(deck.hear(&rig)["error"]["code"], -32700);
    assert_eq!(deck.fail(&rig, "hello", json!({ "name": "" })), -32602);
    let forbidden = json!({ "name": "Deck", "needs": { "own-voice": "To sing" } });
    assert_eq!(deck.fail(&rig, "hello", forbidden), -32602);

    let needs = json!({ "people": "To see who is there", "voice": "To mute you" });
    let hello = json!({
        "jsonrpc": "2.0", "id": 1, "method": "hello",
        "params": { "name": "Deck", "needs": needs },
    });
    deck.say(&rig, &hello.to_string());
    let request = asks(&mut rig);
    assert_eq!(request.path, Some(PathBuf::from("/usr/bin/deck")));
    assert_eq!((request.name.as_str(), request.needs.len()), ("Deck", 2));
    // Two at once would only confuse somebody.
    let mut other = Caller::new(&rig);
    assert_eq!(
        other.fail(&rig, "hello", json!({ "name": "Other" })),
        -32000
    );
    rig.house()
        .answer(request.number, Some(Grants::of([Need::People, Need::Read])));
    rig.until("the mirror", |rig| rig.is_awake.then_some(()));
    let answer = deck.hear(&rig);
    let key = answer["result"]["key"].as_str().unwrap().to_owned();
    // It only gets what it has asked for.
    assert_eq!(answer["result"]["grants"], json!({ "people": true }));

    let all = deck.get(&rig, "people.all", json!({}));
    assert_eq!(all[0]["name"], "Salem");
    assert_eq!(deck.fail(&rig, "voice.now", json!({})), -32001);
    let id = rig.friend.peer().to_string();
    let person = deck.get(&rig, "people.get", json!({ "id": id }));
    assert_eq!(person["presence"], "offline");
    for (method, params, code) in [
        ("people.get", json!({ "id": "nobody" }), -32002),
        ("people.get", json!({ "person": id }), -32602),
        ("people.get", json!([id]), -32602),
        ("people.fire", json!({}), -32601),
        ("web.fetch", json!({}), -32601),
        ("window.open", json!({ "panel": "x" }), -32601),
        ("listen", json!({ "to": ["voice"] }), -32001),
    ] {
        assert_eq!(deck.fail(&rig, method, params), code, "{method}");
    }
    // Several at once, and one that nobody has to answer.
    deck.say(
        &rig,
        r#"[{"id":1,"method":"people.me"},{"method":"people.me"},5]"#,
    );
    let answers = deck.hear(&rig);
    assert_eq!(answers.as_array().unwrap().len(), 2);
    assert_eq!(answers[0]["result"]["name"], "Rayan");

    // The key opens the door the next time, but not for more than before.
    drop(deck);
    let mut deck = Caller::new(&rig);
    let hello = json!({ "name": "Deck", "key": key, "needs": { "people": "x" } });
    let answer = deck.get(&rig, "hello", hello.clone());
    assert!(answer.get("key").is_none() && answer["grants"]["people"] == true);
    let more = json!({ "name": "Deck", "key": key, "needs": { "write": "To write" } });
    let mut greedy = Caller::new(&rig);
    let line = json!({ "id": 7, "method": "hello", "params": more });
    greedy.say(&rig, &line.to_string());
    let request = asks(&mut rig);
    assert!(request.before.as_ref().unwrap().has(Need::People));
    rig.house().answer(request.number, None);
    assert_eq!(greedy.hear(&rig)["error"]["code"], -32001);

    // Whoever is sent away cannot do anything any more.
    rig.house().dismiss("Deck".to_owned());
    rig.until("nobody", |rig| {
        rig.said
            .iter()
            .any(|news| matches!(news, News::Programs(all) if all.is_empty()))
            .then_some(())
    });
    assert_eq!(deck.fail(&rig, "people.me", json!({})), -32001);
    let mut deck = Caller::new(&rig);
    let line = json!({ "id": 7, "method": "hello", "params": hello });
    deck.say(&rig, &line.to_string());
    asks(&mut rig);
    drop(deck);
    rig.until("no question", |rig| {
        rig.said
            .iter()
            .any(|news| matches!(news, News::AsksNoMore(_)))
            .then_some(())
    });
}

#[test]
fn another_program_hears_what_happens() {
    let mut rig = Rig::new();
    let mut bot = Caller::new(&rig);
    let needs = json!({ "read": "To answer", "write": "To answer" });
    let hello = json!({ "id": 7, "method": "hello", "params": { "name": "Bot", "needs": needs } });
    bot.say(&rig, &hello.to_string());
    let request = asks(&mut rig);
    rig.house()
        .answer(request.number, Some(Grants::of([Need::Read, Need::Write])));
    rig.until("the mirror", |rig| rig.is_awake.then_some(()));
    bot.hear(&rig);
    bot.get(&rig, "listen", json!({ "to": ["messages"] }));
    let said = rig.write(false, text("roll please")).id();
    rig.announce(said);
    let event = bot.hear(&rig);
    assert_eq!(event["method"], "event");
    let note = &event["params"]["said"];
    assert_eq!(
        (&note["text"], &note["id"]),
        (&json!("roll please"), &json!(said.to_string()))
    );
    let params = json!({ "chat": note["chat"], "text": "4", "answers": note["id"] });
    assert_eq!(bot.get(&rig, "messages.send", params), Value::Null);
    let params = json!({ "chat": note["chat"], "count": 5 });
    let all = bot.get(&rig, "messages.before", params);
    assert_eq!(all[0]["text"], "roll please");
    // Bytes travel as text.
    let params = json!({
        "chat": note["chat"], "name": "a.txt", "content": "aGVsbG8=", "text": "",
    });
    assert_eq!(bot.fail(&rig, "files.send", params), -32001);
    let commands = rig.commands();
    assert!(matches!(&commands[..], [Command::Post { reply_to: Some(to), .. }] if *to == said));
}

#[test]
fn files_go_both_ways() {
    let mut rig = Rig::new();
    let id = rig.tester(Grants::of(Need::ALL));
    let mut note = text("with a file");
    note.attachments.push(attachment());
    let message = rig.write(true, note).id();
    let lines = rig.act(&id, "files", &format!("{message}|../b.txt"), 3);
    assert_eq!(lines[0], "(Ok(State::Away), Ok(()))");
    assert!(lines[1].contains("not here"), "{lines:?}");
    assert_eq!(lines[2], "Ok(())");
    let commands = rig.commands();
    let [
        Command::Fetch { of, .. },
        Command::Attach {
            draft,
            path,
            conversation,
        },
    ] = &commands[..]
    else {
        panic!("{commands:?}");
    };
    assert_eq!(
        (of.message, of.position, *conversation),
        (message, 0, rig.group)
    );
    assert_eq!(fs::read(path).unwrap(), b"hello");
    assert!(
        path.starts_with(rig.folder.path().join("plugins")),
        "{path:?}"
    );
    assert_eq!(path.file_name().unwrap(), ".._b.txt");
    // It is sent as soon as it is ready.
    let ready = Draft::Ready(Box::new(attachment()), path.clone());
    rig.house().hear(&Event::Draft(*draft, ready));
    let posted = rig.until("a message", |rig| rig.commands.try_recv().ok());
    assert!(matches!(posted, Command::Post { text, files, .. }
        if text == "a file" && files == [*draft]));
}

#[test]
fn a_trial_says_what_a_plugin_does() {
    let rig = Rig::new();
    let without = TOML
        .replace("files = \"To test it\"\n", "")
        .replace(", \"files\"", "");
    let path = rig.pack(&without, Some(code()), &rig.author);
    let trial = trial::run(&path).unwrap();
    println!("{trial:#?}");
    assert_eq!(trial.version, "0.8.0");
    // One of its models never comes back, and another one crashes.
    for name in ["late", "bad"] {
        let faults = &trial.faults;
        assert!(
            faults.iter().any(|fault| fault.starts_with(name)),
            "{faults:?}"
        );
        assert!(!trial.voices.get(name).is_some_and(|share| *share > 1.0));
    }
    assert!(trial.voices["half"] < 0.5);
    assert_eq!(trial.drawn["panel"], trial.drawn["page"]);
    assert!(trial.calls["window.redraw"] >= 1, "{:?}", trial.calls);
    assert!(trial.used.contains(&Need::Read) && trial.unused.contains(&Need::Groups));
    // It is so quick that all of its work can take less than a millisecond.
    assert!(trial.memory > 0 && trial.size > 10_000);

    // Whoever does not even start says why.
    let crowded = TOML.replace("memory = 32", "memory = 1");
    let path = rig.pack(&crowded, Some(code()), &rig.author);
    let trial = trial::run(&path).unwrap();
    assert!(!trial.is_fine() && trial.calls.is_empty(), "{trial:?}");
    // And whatever is no plugin is not tried at all.
    fs::write(&path, "hello").unwrap();
    trial::run(&path).unwrap_err();
}

/// Everything that LANlah brings along: whether it can be packed, starts, draws and works on
/// voices. Compile it first:
///
/// ```sh
/// cd plugins && cargo build --release --target wasm32-wasip2
/// ```
#[test]
#[ignore = "needs the folder `plugins` compiled"]
fn everything_that_comes_along_works() {
    let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugins"));
    let mut folders: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("plugin.toml").exists() && !path.ends_with("tester"))
        .collect();
    folders.sort();
    assert!(folders.len() >= 9, "{folders:?}");
    let mut rig = Rig::new();
    for folder in folders {
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = Package::pack(&folder, &rig.author).unwrap();
        let path = rig.folder.path().join("some.lanlah");
        fs::write(&path, &bytes).unwrap();
        let id = rig.open(path, Grants::of(Need::ALL));
        let begin = Instant::now();
        let mood = rig.until(&name, |rig| match rig.mood(&id)? {
            Mood::Off | Mood::Busy => None,
            mood => Some(mood),
        });
        assert!(!matches!(mood, Mood::Broken(_)), "{name}: {mood:?}");
        println!("{name}: {} bytes, {:?}", bytes.len(), begin.elapsed());
        let manifest = Arc::clone(&rig.resident(&id).unwrap().manifest);
        for language in ["en", "ar"] {
            rig.house().style(language, true);
            for panel in manifest.panel.iter().chain(&manifest.page) {
                rig.said.clear();
                rig.house().draw(id.clone(), panel.name.clone());
                let view = rig.until(&panel.name, |rig| {
                    rig.said.iter().find_map(|news| match news {
                        News::Drawn(_, _, view) => Some(Arc::clone(view)),
                        _ => None,
                    })
                });
                assert!(!view.parts.is_empty(), "{name}, {}", panel.name);
            }
        }
        for (model, is_noise) in manifest
            .noise
            .iter()
            .map(|model| (model, true))
            .chain(manifest.effect.iter().map(|model| (model, false)))
        {
            let made = Some(Made {
                plugin: id.clone(),
                name: model.name.clone(),
            });
            let mut wish = settings();
            if is_noise {
                (wish.voice.noise, wish.voice.model) = (Noise::Added, made);
            } else {
                wish.voice.effect = made;
            }
            rig.house().configure(&wish);
            let mut machine = rig.until(&model.name, |rig| match rig.commands.try_recv().ok()? {
                // The first ones may still be those that somebody has just taken away.
                Command::Fit(machines) => {
                    let machines = machines.open()?;
                    machines.noise.or(machines.effect)
                }
                _ => None,
            });
            let mut noise = 1_u32;
            let begin = Instant::now();
            for _ in 0..200 {
                let mut block = [0.0; BLOCK].map(|_: f32| {
                    noise = noise.wrapping_mul(48_271) % 0x7fff_ffff;
                    (noise as f32 / 0x4000_0000 as f32 - 1.0) * 0.1
                });
                assert!(machine.run(&mut block), "{name}, {}", model.name);
                assert!(block.iter().all(|sample| sample.is_finite()));
            }
            println!("  {}: {:?} for 2 s", model.name, begin.elapsed());
        }
        // Nobody else should be there for the next one.
        rig.house().remove(id.clone());
        rig.until("the end", |rig| rig.resident(&id).is_none().then_some(()));

        let path = rig.folder.path().join("again.lanlah");
        fs::write(&path, &bytes).unwrap();
        let trial = trial::run(&path).unwrap();
        println!("{trial:#?}");
        assert!(
            trial.is_fine() && trial.unused.is_empty(),
            "{name}: {trial:#?}"
        );
    }
}
