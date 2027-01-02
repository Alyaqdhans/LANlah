//! Tries a plugin next to an imagined LANlah with imagined people.
//!
//! Whoever writes a plugin finds out at once whether it works. And whoever wants to know what
//! somebody else's plugin does can look at that without letting it near anything real: nobody gets
//! what it sends, what it reads was never said, and there is no network.
//!
//! It gets everything that it asks for in its `plugin.toml`. Then every command, button and key is
//! used once, everything that it draws is pressed, somebody writes something, its models work on
//! two seconds of noise, and in the end a whole day passes at once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, io};

use lanlah_engine::settings::{Made, Noise};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::wire::control::{Presence, Profile};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::identity::Identity;
use lanlah_engine::wire::op::{Body, Message, Op, Timestamp};
use lanlah_engine::{
    BLOCK, Command, Commander, Content, Event, PeerPreferences, Person, RATE, Settings,
};
use lanlah_store::Store;
use serde::Serialize;
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::house::{House, Mood, News, Player, Resident, Source, Surroundings};
use crate::manifest::{Manifest, Topic, Where};
use crate::mirror::Mirror;
use crate::needs::{Grants, Need};
use crate::package::{Package, PackageError};
use crate::types::{Deed, LogLevel, Part, Spot, View};

/// How long a plugin has to start. Compiling a large one takes a while.
const START: Duration = Duration::from_secs(120);
/// How long everything has to be quiet before the next thing happens.
const QUIET: Duration = Duration::from_millis(120);
/// How long anybody waits for that. A plugin can also be busy for ever.
const BUSY: Duration = Duration::from_secs(8);
/// How long nothing at all happens in the end.
const REST: Duration = Duration::from_millis(1_000);
const DAY: i64 = 24 * 60 * 60 * 1_000;
/// Things that are pressed in one place.
const PRESSES: usize = 24;
/// Lines of what a plugin has done that anybody wants to read.
const DEEDS: usize = 100;
/// The share of the time that a model may take. The rest of the computer has something to do as
/// well.
const SHARE: f32 = 0.5;

/// What a plugin has done while it was tried.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Trial {
    /// How it is called, and who has signed it.
    pub plugin: String,
    /// Three numbers.
    pub version: String,
    /// What has gone wrong. Nothing if everything is fine.
    pub faults: Vec<String>,
    /// How large it is as a file, in bytes.
    pub size: u64,
    /// Milliseconds until it was ready, and that includes compiling it.
    pub start: u64,
    /// Milliseconds that it has worked.
    pub worked: u64,
    /// Bytes of memory that it had in the end.
    pub memory: u64,
    /// How often it has asked for something, such as `messages.send`.
    pub calls: BTreeMap<String, u64>,
    /// What it has made use of.
    pub used: BTreeSet<Need>,
    /// What it has wanted to use without a word about it in its `plugin.toml`.
    pub undeclared: BTreeSet<Need>,
    /// What stands there, but was never used.
    pub unused: BTreeSet<Need>,
    /// Servers that it has wanted to talk to.
    pub servers: BTreeSet<String>,
    /// How many parts it has drawn, by panel, page or card.
    pub drawn: BTreeMap<String, usize>,
    /// The share of the time that every model takes.
    pub voices: BTreeMap<String, f32>,
    /// What it has done with the window and with other people.
    pub deeds: Vec<String>,
    /// What it has written down.
    pub log: Vec<String>,
}

impl Trial {
    /// Whether nothing has gone wrong.
    #[must_use]
    pub fn is_fine(&self) -> bool {
        self.faults.is_empty()
    }
}

/// It could not even be tried.
#[derive(Debug, thiserror::Error)]
pub enum TrialError {
    /// It is no plugin.
    #[error(transparent)]
    Package(#[from] PackageError),
    /// There is no room for an imagined LANlah.
    #[error("nothing can be tried here: {0}")]
    Stage(#[from] io::Error),
}

/// An imagined LANlah.
struct Stage {
    /// Is removed in the end, with everything in it.
    _folder: TempDir,
    runtime: Runtime,
    me: Identity,
    friend: Identity,
    clock: Clock,
    /// How many of them have passed so far.
    days: i64,
    store: Store,
    /// What the other one has, who only knows what was said so far.
    theirs: Store,
    ops: Vec<Op>,
    group: ConversationId,
    house: House,
    news: UnboundedReceiver<News>,
    commands: UnboundedReceiver<Command>,
    resident: Option<Resident>,
    drawn: Vec<(Option<OpId>, String, Arc<View>)>,
    /// Cards that the plugin has sent.
    cards: Vec<OpId>,
    trial: Trial,
}

fn imagined(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Somebody who does not exist.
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
        last_seen: Timestamp::now(),
    }
}

fn settings() -> Settings {
    let mut settings = Settings::default();
    "Somebody".clone_into(&mut settings.profile.name);
    settings
}

fn message(text: &str) -> Message {
    Message {
        text: text.to_owned(),
        ..Message::default()
    }
}

impl Stage {
    fn build() -> io::Result<Self> {
        let folder = tempfile::Builder::new().prefix("lanlah-trial").tempdir()?;
        let paths = lanlah_engine::Paths::within(folder.path());
        fs::create_dir_all(paths.data())?;
        let me = Identity::generate().map_err(imagined)?;
        let friend = Identity::generate().map_err(imagined)?;
        let mut store = Store::open(&paths.history(), me.peer()).map_err(imagined)?;
        let (name, emblem) = ("Friends".to_owned(), "🎲".to_owned());
        let members = vec![friend.peer()];
        let created = store.create_group(&me, name, emblem, members);
        let created = created.map_err(imagined)?.0;
        let group = created.header().conversation;
        let theirs = Store::open(&folder.path().join("theirs.db"), friend.peer());
        let theirs = theirs.map_err(imagined)?;
        let (engine, commands) = Commander::detached();
        let clock = Clock::default();
        let (house, news) = House::open(Surroundings {
            me: me.peer(),
            engine,
            paths,
            clock: clock.clone(),
            settings: settings(),
            wording: Arc::new(|matter, _, _, _| format!("{matter:?}")),
            is_trial: true,
        })?;
        Ok(Self {
            _folder: folder,
            runtime: Builder::new_current_thread().enable_all().build()?,
            me,
            friend,
            clock,
            days: 0,
            store,
            theirs,
            ops: vec![created],
            group,
            house,
            news,
            commands,
            resident: None,
            drawn: Vec::new(),
            cards: Vec::new(),
            trial: Trial::default(),
        })
    }

    fn mirror(&self) -> Mirror {
        let mut mirror = Mirror::new(self.me.peer(), settings());
        let friend = person(self.friend.peer(), "Salem");
        mirror.people.insert(friend.id, friend);
        for chat in self.store.conversations().unwrap_or_default() {
            mirror.chats.insert(chat.id, chat);
        }
        mirror.current = Some(self.group);
        mirror
    }

    fn fault(&mut self, what: impl Into<String>) {
        let what = what.into();
        if !self.trial.faults.contains(&what) {
            self.trial.faults.push(what);
        }
    }

    fn did(&mut self, what: String) {
        if self.trial.deeds.len() < DEEDS {
            self.trial.deeds.push(what);
        }
    }

    /// Takes in whatever the plugin has done. Returns whether there was anything.
    fn listen(&mut self) -> bool {
        let mut is_new = false;
        while let Ok(news) = self.news.try_recv() {
            is_new = true;
            match news {
                News::Wanted => self.house.wake(self.mirror()),
                News::Residents(all) => {
                    let resident = all.into_iter().next();
                    if let Some(Mood::Broken(why)) = resident.as_ref().map(|one| &one.mood) {
                        // A crash says that itself.
                        let why = why.strip_prefix("it has stopped: ").unwrap_or(why);
                        self.fault(format!("it has stopped: {why}"));
                    }
                    self.resident = resident;
                }
                News::Drawn(_, name, view) => self.drawn.push((None, name, view)),
                News::CardDrawn(_, message, view) => {
                    self.drawn.push((Some(message), "a card".to_owned(), view));
                }
                News::Fitted(made, Err(why)) => self.fault(format!("{}: {why}", made.name)),
                News::Say(_, text, _) => self.did(format!("said: {text}")),
                News::Notify(_, title, text) => self.did(format!("notified: {title}: {text}")),
                News::Insert(text) => self.did(format!("wrote for the user: {text}")),
                News::Copy(text) => self.did(format!("copied: {text}")),
                News::Visit(address) => self.did(format!("opened {address}")),
                News::Configure(_) => self.did("changed the settings".to_owned()),
                News::Open(_, panel) => self.did(format!("opened the panel {panel}")),
                News::ChooseShow => self.did("asked what to show".to_owned()),
                News::Show(_) => self.did("went to another conversation".to_owned()),
                _ => {}
            }
        }
        while let Ok(command) = self.commands.try_recv() {
            is_new = true;
            self.obey(command);
        }
        is_new
    }

    /// Does what a real LANlah would do, as far as the plugin could notice it.
    fn obey(&mut self, command: Command) {
        let group = self.group;
        match command {
            Command::Post { text, .. } => {
                self.did(format!("sent: {text}"));
                self.write(true, message(&text));
            }
            Command::Deal { text, card, .. } => {
                self.did(format!("sent a card, and for all others: {text}"));
                let card = Some(card);
                if let Some(id) = self.write(
                    true,
                    Message {
                        card,
                        ..message(&text)
                    },
                ) {
                    self.cards.push(id);
                }
            }
            Command::Move { message, data, .. } => {
                let body = Body::Moved {
                    target: message,
                    data,
                };
                if let Ok((op, _)) = self.store.append(&self.me, group, body) {
                    self.ops.push(op);
                    self.did("did something with a card".to_owned());
                }
            }
            // Nobody has to know about these.
            Command::Fit(_) | Command::Configure(_) => {}
            other => {
                let text: String = format!("{other:?}").chars().take(200).collect();
                self.did(text);
            }
        }
    }

    /// Writes something into the group, and lets the plugin know.
    fn write(&mut self, by_me: bool, message: Message) -> Option<OpId> {
        let body = Body::Posted(message);
        let op = if by_me {
            self.store.append(&self.me, self.group, body).ok()?.0
        } else {
            for op in &self.ops {
                self.theirs.insert(op, None).ok()?;
            }
            let op = self.theirs.append(&self.friend, self.group, body).ok()?.0;
            self.store.insert(&op, None).ok()?;
            op
        };
        let id = op.id();
        self.ops.push(op);
        let entry = self.store.entry(id).ok()??;
        self.house.hear(&Event::Entries {
            conversation: self.group,
            added: vec![entry],
            changed: Vec::new(),
        });
        Some(id)
    }

    /// Waits until the plugin has nothing to do any more.
    fn settle(&mut self) {
        let begin = Instant::now();
        let mut last = begin;
        let mut worked = Duration::ZERO;
        while last.elapsed() < QUIET && begin.elapsed() < BUSY {
            let is_new = self.listen();
            let status = self.resident.as_ref().map(|resident| &resident.status);
            let now = status.map_or(Duration::ZERO, |status| status.worked());
            if is_new || now != worked {
                (last, worked) = (Instant::now(), now);
            }
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    fn is_well(&self) -> bool {
        let mood = self.resident.as_ref().map(|resident| &resident.mood);
        matches!(mood, Some(Mood::Here(_) | Mood::Quiet))
    }

    fn act(&mut self, id: &PluginId, name: &str, spot: Spot, value: Option<String>) {
        if !self.is_well() {
            return;
        }
        let name = name.to_owned();
        self.house.act(id.clone(), Deed { name, spot, value });
        self.settle();
    }

    // --- What happens --------------------------------------------------------------------------------

    /// Adds the plugin, with everything that it asks for.
    fn add(&mut self, file: &Path, manifest: &Manifest) {
        self.house.look_at(file.to_owned(), Source::File);
        let begin = Instant::now();
        let candidate = loop {
            match self.news.try_recv() {
                Ok(News::Candidate(candidate)) => break candidate,
                Ok(News::NoCandidate(_, why)) => return self.fault(why),
                _ if begin.elapsed() > START => return self.fault("nobody has looked at it"),
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        let begin = Instant::now();
        let grants = Grants::of(manifest.needs.keys().copied());
        self.house.add(candidate, grants);
        while begin.elapsed() < START {
            self.listen();
            let mood = self.resident.as_ref().map(|resident| &resident.mood);
            if matches!(mood, Some(Mood::Here(_) | Mood::Quiet | Mood::Broken(_))) {
                self.trial.start = millis(begin.elapsed());
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.fault("it does not start");
    }

    /// Lets a day pass, and whatever the plugin had in mind for that time happens.
    fn pass_a_day(&mut self, id: &PluginId) {
        self.days += 1;
        self.clock.imagine(self.days * DAY);
        self.house.wonder(id.clone());
        self.settle();
    }

    /// Uses every command, button and key once.
    fn use_everything(&mut self, id: &PluginId, manifest: &Manifest) {
        let chat = self.group.to_string();
        let friend = self.friend.peer().to_string();
        for command in &manifest.command {
            let spot = Spot::Chat(chat.clone());
            let example = command.takes.as_ref().map(|takes| takes.say("en"));
            self.act(id, &command.name, spot.clone(), None);
            if let Some(example) = example {
                self.act(id, &command.name, spot, Some(example.to_owned()));
            }
        }
        let said = self.write(
            false,
            message("What do you think of **this**? https://example.org"),
        );
        self.settle();
        for button in &manifest.button {
            let spot = match (button.at, said) {
                (Where::Message, Some(said)) => Spot::Message((chat.clone(), said.to_string())),
                (Where::Person, _) => Spot::Person((friend.clone(), Some(chat.clone()))),
                _ => Spot::Chat(chat.clone()),
            };
            self.act(id, &button.name, spot, None);
        }
        for key in &manifest.key {
            self.act(id, &key.name, Spot::Key(Some(chat.clone())), None);
        }
    }

    /// Everything that somebody can press in what was drawn.
    fn presses(view: &View) -> Vec<(String, Option<String>)> {
        let presses = view.parts.iter().filter_map(|part| match part {
            Part::Button(button) => button.is_possible.then(|| (button.name.clone(), None)),
            Part::Field(field) => Some((field.name.clone(), Some("something".to_owned()))),
            Part::Switch(switch) => Some((switch.name.clone(), Some((!switch.is_on).to_string()))),
            Part::Tick(tick) => Some((tick.name.clone(), Some((!tick.is_done).to_string()))),
            Part::Choice(choice) => {
                let mut options = choice.options.iter();
                let other = options.find(|(name, _)| Some(name) != choice.chosen.as_ref())?;
                Some((choice.name.clone(), Some(other.0.clone())))
            }
            Part::Board(board) => {
                let free = board.squares.iter().position(|square| square.is_free)?;
                Some((board.name.clone(), Some(free.to_string())))
            }
            _ => None,
        });
        presses.take(PRESSES).collect()
    }

    /// The last thing that was drawn, unless nothing was.
    fn take_view(&mut self, name: &str) -> Option<Arc<View>> {
        let (_, _, view) = self.drawn.pop()?;
        self.drawn.clear();
        if view.top.is_empty() {
            self.fault(format!("{name}: there is nothing in it"));
        }
        self.trial.drawn.insert(name.to_owned(), view.parts.len());
        Some(view)
    }

    /// Opens every panel and page, and presses everything in there.
    fn open_everything(&mut self, id: &PluginId, manifest: &Manifest) {
        for panel in manifest.panel.iter().chain(&manifest.page) {
            for language in ["ar", "en"] {
                if !self.is_well() {
                    return;
                }
                self.house.style(language, language == "en");
                self.drawn.clear();
                self.house.draw(id.clone(), panel.name.clone());
                self.settle();
            }
            let Some(view) = self.take_view(&panel.name) else {
                self.fault(format!("{}: nothing was drawn", panel.name));
                continue;
            };
            for (name, value) in Self::presses(&view) {
                let spot = Spot::Panel((panel.name.clone(), Some(self.group.to_string())));
                self.act(id, &name, spot, value);
                self.house.draw(id.clone(), panel.name.clone());
                self.settle();
            }
            self.take_view(&panel.name);
        }
    }

    /// Lets both of them play with the cards that the plugin has sent.
    fn play(&mut self) {
        for turn in 0..self.cards.len().min(6) {
            let id = self.cards[turn];
            for player in [self.friend.peer(), self.me.peer()] {
                let entry = self.store.entry(id).ok().flatten();
                let Some(Content::Message {
                    card: Some(dealt), ..
                }) = entry.map(|entry| entry.content)
                else {
                    continue;
                };
                if !self.is_well() {
                    return;
                }
                let (chat, by) = (self.group, self.me.peer());
                let me = Player {
                    me: player,
                    is_open: true,
                };
                self.drawn.clear();
                self.house.draw_card(id, &dealt, by, me);
                self.settle();
                let kind = format!("the card {}", dealt.card.kind);
                let Some(view) = self.take_view(&kind) else {
                    self.fault(format!("{kind}: nothing was drawn"));
                    continue;
                };
                for pressed in Self::presses(&view) {
                    self.house.press(chat, id, &dealt, by, me, pressed);
                }
                self.settle();
            }
        }
    }

    /// Lets the plugin hear of all kinds of things.
    fn happen(&mut self, manifest: &Manifest) {
        let friend = person(self.friend.peer(), "Salem the second");
        self.house.hear(&Event::Typing(self.group, friend.id));
        self.house.hear(&Event::Person(Box::new(friend)));
        self.house.hear(&Event::Voices(Box::default()));
        self.house.turn(None);
        self.house.turn(Some(self.group));
        self.house.configure(&settings());
        self.settle();
        for text in [
            "hello",
            "أهلًا يا سالم",
            "/roll 2d6",
            "see you on Friday at 8",
        ] {
            self.write(false, message(text));
            self.settle();
        }
        let texts = ["teh cat :shrug:", "a text about nothing"];
        if manifest.needs.contains_key(&Need::ChangeSent) {
            for text in texts {
                let checked = self.house.check(self.group, text.to_owned());
                let checked = self.runtime.block_on(checked);
                self.did(format!(
                    "looked at `{text}` before it was sent: {checked:?}"
                ));
            }
        }
        if manifest.needs.contains_key(&Need::ChangeShown) {
            let by = self.friend.peer();
            let messages = texts.map(|text| (OpId::from_bytes([7; 16]), by, text.to_owned()));
            let read = self.house.read(self.group, messages.to_vec());
            let read = self.runtime.block_on(read);
            self.did(format!(
                "looked at {texts:?} before they were shown: {read:?}"
            ));
        }
    }

    /// Lets every model and effect work on two seconds of noise.
    fn speak(&mut self, id: &PluginId, manifest: &Manifest) {
        let noises = manifest.noise.iter().map(|model| (model, true));
        let effects = manifest.effect.iter().map(|model| (model, false));
        for (model, is_noise) in noises.chain(effects) {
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
            self.settle();
            self.house.configure(&wish);
            let begin = Instant::now();
            let faults = self.trial.faults.len();
            let machine = loop {
                if let Ok(Command::Fit(machines)) = self.commands.try_recv() {
                    // The first ones can still be those that were just taken away.
                    let machines = machines.open().unwrap_or_default();
                    if let Some(machine) = machines.noise.or(machines.effect) {
                        break Some(machine);
                    }
                }
                self.listen_to_news();
                if begin.elapsed() > START || self.trial.faults.len() > faults {
                    break None;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            let Some(mut machine) = machine else {
                if self.trial.faults.len() == faults {
                    self.fault(format!("{}: it is not there", model.name));
                }
                continue;
            };
            let mut noise = 1_u32;
            let begin = Instant::now();
            let blocks = 2 * RATE as usize / BLOCK;
            for _ in 0..blocks {
                let mut block = [0.0; BLOCK].map(|_: f32| {
                    noise = noise.wrapping_mul(48_271) % 0x7fff_ffff;
                    (noise as f32 / 0x4000_0000 as f32 - 1.0) * 0.1
                });
                if !machine.run(&mut block) {
                    self.fault(format!("{}: it has stopped", model.name));
                    break;
                }
                if block.iter().any(|sample| !sample.is_finite()) {
                    self.fault(format!("{}: this is no sound any more", model.name));
                    break;
                }
            }
            let share = begin.elapsed().as_secs_f32() / 2.0;
            if share > SHARE {
                let percent = share * 100.0;
                self.fault(format!(
                    "{}: it takes {percent:.0} % of the time",
                    model.name
                ));
            }
            self.trial.voices.insert(model.name.clone(), share);
        }
    }

    /// Only the faults of machines, while somebody waits for one.
    fn listen_to_news(&mut self) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::Fitted(made, Err(why)) => self.fault(format!("{}: {why}", made.name)),
                News::Residents(all) => self.resident = all.into_iter().next(),
                _ => {}
            }
        }
    }

    /// Writes down what is known in the end.
    fn sum_up(&mut self, manifest: &Manifest) {
        let Some(resident) = &self.resident else {
            return;
        };
        let status = Arc::clone(&resident.status);
        let trial = &mut self.trial;
        (trial.worked, trial.memory) = (millis(status.worked()), status.memory());
        let calls = status.every_call().into_iter();
        trial.calls = calls
            .map(|(name, count)| (name.to_owned(), count))
            .collect();
        trial.servers = status.servers();
        let asked = status.needs();
        trial.used = manifest.hears.iter().copied().map(Topic::needs).collect();
        trial.used.extend(asked.keys().copied());
        if !trial.voices.is_empty() {
            trial.used.insert(Need::OwnVoice);
        }
        // These two are used by whoever looks at messages, without a call.
        for need in [Need::ChangeSent, Need::ChangeShown] {
            if manifest.needs.contains_key(&need) {
                trial.used.insert(need);
            }
        }
        let declared = |need: &Need| manifest.needs.contains_key(need);
        trial.undeclared = trial
            .used
            .iter()
            .copied()
            .filter(|n| !declared(n))
            .collect();
        trial.used.retain(declared);
        let declared = manifest.needs.keys().copied();
        trial.unused = declared.filter(|need| !trial.used.contains(need)).collect();
        let lines = status.lines().into_iter();
        trial.log = lines
            .map(|line| match line.level {
                LogLevel::Info => line.text,
                level => format!("{}: {}", format!("{level:?}").to_lowercase(), line.text),
            })
            .collect();
        for need in self.trial.undeclared.clone() {
            self.fault(format!(
                "it wants `{need}`, but plugin.toml does not say so"
            ));
        }
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// Tries a plugin. That takes some seconds.
///
/// # Errors
///
/// Fails if this is no plugin, or if there is no room for an imagined LANlah. Everything that the
/// plugin does wrong is one of its [faults](Trial::faults).
pub fn run(file: &Path) -> Result<Trial, TrialError> {
    let package = Package::open(file)?;
    let (id, manifest) = (&package.id, &package.manifest);
    let mut stage = Stage::build()?;
    stage.trial.plugin = id.to_string();
    stage.trial.version.clone_from(&manifest.version);
    stage.trial.size = package.size;
    stage.add(file, manifest);
    if stage.is_well() {
        stage.use_everything(id, manifest);
        stage.pass_a_day(id);
        stage.open_everything(id, manifest);
        stage.play();
        stage.happen(manifest);
        stage.speak(id, manifest);
        stage.pass_a_day(id);
        let begin = Instant::now();
        while begin.elapsed() < REST {
            stage.listen();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    stage.sum_up(manifest);
    stage.house.close();
    Ok(stage.trial)
}
