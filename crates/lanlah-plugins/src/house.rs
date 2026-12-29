//! Looks after all plugins: where they are kept, which of them run, and what they get to hear.
//!
//! Like the engine, it is one thread that gets [orders](Order) and answers with [`News`].
//! Everything that takes a while happens elsewhere, and the window never waits for it.

mod callers;
mod fitting;
mod happenings;
mod lodgers;
mod worker;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use lanlah_engine::settings::Made;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::Timestamp;
use lanlah_engine::{Commander, Event, Machines, Paths, Settings};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;

use self::worker::Worker;
use crate::guest::{Handle, Report, Talents, Task};
use crate::manifest::Manifest;
use crate::mirror::{self, Mirror};
use crate::needs::{Extent, Grants, Need};
use crate::programs::{self, Program, Request, Visit};
use crate::status::Status;
use crate::types::{Dealt, Deed, Draft, NoteTone, Shown, Verdict, View};
use crate::visitor::{Who, Wording};
use crate::voices::Scrap;

/// How long the user waits for a plugin that looks at something before it is sent or shown.
const PATIENCE: Duration = Duration::from_millis(200);
/// Where a plugin comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// Somebody has given the file to the user.
    #[default]
    File,
    /// It is from the public list.
    List,
    /// The user is writing it, in this folder.
    Folder(PathBuf),
}

/// How a plugin is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mood {
    /// The user has switched it off.
    Off,
    /// It is being prepared, or about to stop.
    Busy,
    /// It runs, and can do this.
    Here(Talents),
    /// Nothing of it has to run, because it consists of files or only works on voices.
    Quiet,
    /// It has stopped, and this is why.
    Broken(String),
}

/// A plugin that the user has added.
#[derive(Clone, Debug)]
pub struct Resident {
    /// Its name, and who has signed it.
    pub id: PluginId,
    /// What it says about itself.
    pub manifest: Arc<Manifest>,
    /// Everything in it but the code.
    pub files: Files,
    /// The hash of all of that.
    pub hash: [u8; 32],
    /// How large its file is.
    pub size: u64,
    /// Where it comes from.
    pub source: Source,
    /// When it was added.
    pub added: Timestamp,
    /// What the user has allowed.
    pub grants: Grants,
    /// How it is doing.
    pub mood: Mood,
    /// What it has done.
    pub status: Arc<Status>,
    /// Where everything of it is.
    pub folder: PathBuf,
}

/// Everything in a plugin but its code, by the paths of the files.
pub type Files = Arc<BTreeMap<String, Vec<u8>>>;

/// Looks into a plugin before the house is open, because what the window looks like has to be
/// right from the first picture on.
///
/// Nothing if the plugin is not there, is switched off, or cannot be read.
#[must_use]
pub fn peek(paths: &Paths, plugin: &PluginId) -> Option<(Arc<Manifest>, [u8; 32], Files)> {
    let folder = paths.data().join(lodgers::HOME);
    let (id, lodger) = lodgers::open(&folder.join(lodgers::folder_name(plugin))).ok()?;
    let is_there = id == *plugin && lodger.state.is_on;
    is_there.then_some((lodger.manifest, lodger.hash, lodger.files))
}

/// A plugin that the user could add.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// Its name, and who has signed it.
    pub id: PluginId,
    /// What it says about itself.
    pub manifest: Arc<Manifest>,
    /// The hash of everything in it.
    pub hash: [u8; 32],
    /// How large its file is.
    pub size: u64,
    /// Everything in it, and how large that is.
    pub contents: Vec<(String, usize)>,
    /// The version that is there already, and what the user has allowed that one.
    pub before: Option<(String, Grants)>,
    /// Where it comes from.
    pub source: Source,
    package: Arc<Vec<u8>>,
}

/// What the house has to say to the window.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum News {
    /// Somebody wants to know what happens. The window has to [say](House::wake) what holds
    /// at the moment.
    Wanted,
    /// All plugins, whenever something about one of them has changed.
    Residents(Vec<Resident>),
    /// Somebody has looked at a file, and could add it.
    Candidate(Box<Candidate>),
    /// It is no plugin, or damaged. This is why, in English.
    NoCandidate(PathBuf, String),
    /// A plugin is there now, for the first time or in another version.
    Added(PluginId),
    /// A plugin has drawn a panel or a page.
    Drawn(PluginId, String, Arc<View>),
    /// A plugin has drawn a card.
    CardDrawn(PluginId, OpId, Arc<View>),
    /// Something that should work on the voice of the user does not, or does now.
    Fitted(Made, Result<(), String>),
    /// Everybody else on this computer whom the user has let in, whenever that changes.
    Programs(Vec<Program>),
    /// Another program wants to be let in. The user has to [answer](House::answer).
    Asks(Request),
    /// It does not wait for that any more.
    AsksNoMore(u64),

    /// Change whether the user can be reached. The engine knows about it.
    Availability(Availability),
    /// Show a conversation.
    Show(ConversationId),
    /// Let the user choose something to show to others.
    ChooseShow,
    /// Show a short note.
    Say(Who, String, NoteTone),
    /// Tell the user something, even if they do something else.
    Notify(Who, String, String),
    /// Put something into the place where the user writes.
    Insert(String),
    /// Put something onto the clipboard.
    Copy(String),
    /// Open a page in the browser.
    Visit(String),
    /// Use these settings.
    Configure(Box<Settings>),
    /// Open a panel.
    Open(PluginId, String),
    /// Close it.
    Close(PluginId),
    /// Whatever a plugin has drawn is not true any more.
    Redraw(PluginId),
}

/// What the house needs to get going.
pub struct Surroundings {
    /// Who the user is.
    pub me: PeerId,
    /// Asks the engine for something.
    pub engine: Commander,
    /// Where everything is kept.
    pub paths: Paths,
    /// What time it is.
    pub clock: Clock,
    /// The settings at the moment.
    pub settings: Settings,
    /// Says what a group votes on.
    pub wording: Wording,
    /// Whether nobody gets out, because this is only a [trial](crate::trial).
    pub is_trial: bool,
}

impl std::fmt::Debug for Surroundings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Surroundings").finish_non_exhaustive()
    }
}

/// Something for the house to do.
pub(crate) enum Order {
    Wake(Box<Mirror>),
    Hear(Box<Event>),
    Turn(Option<ConversationId>),
    Configure(Box<Settings>),
    Style(String, bool),
    SetAvailability(Availability),
    LookAt(PathBuf, Source),
    Add(Box<Candidate>, Grants),
    Remove(PluginId),
    Switch(PluginId, bool),
    Again(PluginId),
    Allow(PluginId, Need, Extent),
    Give(PluginId, Task),
    /// A plugin that runs has something to say. The number tells which time it is that it runs.
    Report(PluginId, u64, Report),
    /// The models of a plugin have to be prepared once more.
    Renew(PluginId),
    /// Machines for the voice are ready, unless something else is wanted by now.
    Fit(u64, Machines, Vec<(Made, Result<(), String>)>),
    Scrap(Scrap),
    /// Something about other programs.
    Visit(Visit),
    Quit,
}

/// Which plugins look at messages, and how to reach them.
type Filters = Arc<RwLock<Vec<Filter>>>;

#[derive(Clone)]
struct Filter {
    grants: Arc<RwLock<Grants>>,
    handle: Handle,
}

/// What has become of something that the user wants to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Checked {
    /// It can be sent like this.
    Fine(String),
    /// It is not sent, because a plugin does not want that. Says why.
    Stopped(String),
}

/// The place where all plugins live.
pub struct House {
    orders: Sender<Order>,
    is_awake: Arc<AtomicBool>,
    filters: Filters,
    /// How many other programs have been here.
    called: AtomicU64,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for House {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("House").finish_non_exhaustive()
    }
}

impl House {
    /// Opens it. Plugins that were there before come back by themselves.
    ///
    /// # Errors
    ///
    /// Fails when the system has no room for another thread.
    pub fn open(surroundings: Surroundings) -> std::io::Result<(Self, UnboundedReceiver<News>)> {
        let (news, letters) = unbounded_channel();
        let (orders, inbox) = mpsc::channel();
        let is_awake = Arc::new(AtomicBool::new(false));
        let filters = Filters::default();
        let worker = Worker::new(
            surroundings,
            news,
            orders.clone(),
            Arc::clone(&is_awake),
            Arc::clone(&filters),
        );
        let thread = thread::Builder::new()
            .name("plugins".to_owned())
            .spawn(move || worker.run(&inbox))?;
        let house = Self {
            orders,
            is_awake,
            filters,
            called: AtomicU64::new(1),
            thread: Mutex::new(Some(thread)),
        };
        Ok((house, letters))
    }

    fn order(&self, order: Order) {
        // It only stops when LANlah does.
        drop(self.orders.send(order));
    }

    fn tell(&self, order: impl FnOnce() -> Order) {
        if self.is_awake.load(Ordering::Relaxed) {
            self.order(order());
        }
    }

    /// Says what holds at the moment, once [somebody wants](News::Wanted) to know. From then on,
    /// everything that happens has to follow.
    pub fn wake(&self, mirror: Mirror) {
        self.is_awake.store(true, Ordering::Relaxed);
        self.order(Order::Wake(Box::new(mirror)));
    }

    /// Says what has happened. That costs nothing as long as nobody wants to know.
    pub fn hear(&self, event: &Event) {
        if Mirror::is_news(event) {
            self.tell(|| Order::Hear(Box::new(event.clone())));
        }
    }

    /// Says which conversation the user looks at.
    pub fn turn(&self, current: Option<ConversationId>) {
        self.tell(|| Order::Turn(current));
    }

    /// Says what the user has set. This matters even if nobody listens, because of the voice.
    pub fn configure(&self, settings: &Settings) {
        self.order(Order::Configure(Box::new(settings.clone())));
    }

    /// Says which language the window speaks, and whether it is dark.
    pub fn style(&self, language: &str, is_dark: bool) {
        self.tell(|| Order::Style(language.to_owned(), is_dark));
    }

    /// Says whether the user wants to be reached.
    pub fn set_availability(&self, availability: Availability) {
        self.tell(|| Order::SetAvailability(availability));
    }

    /// Looks at a file, which may be a plugin.
    pub fn look_at(&self, path: PathBuf, source: Source) {
        self.order(Order::LookAt(path, source));
    }

    /// Adds a plugin, or another version of one that is there already.
    pub fn add(&self, candidate: Box<Candidate>, grants: Grants) {
        self.order(Order::Add(candidate, grants));
    }

    /// Removes a plugin with everything that it has kept.
    pub fn remove(&self, plugin: PluginId) {
        self.order(Order::Remove(plugin));
    }

    /// Switches a plugin on or off.
    pub fn switch(&self, plugin: PluginId, is_on: bool) {
        self.order(Order::Switch(plugin, is_on));
    }

    /// Starts a plugin once more, for instance after it has stopped by itself.
    pub fn start_again(&self, plugin: PluginId) {
        self.order(Order::Again(plugin));
    }

    /// Changes what a plugin may do.
    pub fn allow(&self, plugin: PluginId, need: Need, extent: Extent) {
        self.order(Order::Allow(plugin, need, extent));
    }

    /// The user has pressed something that belongs to a plugin.
    pub fn act(&self, plugin: PluginId, deed: Deed) {
        self.order(Order::Give(plugin, Task::Act(deed)));
    }

    /// Lets a plugin draw one of its panels, or its page in the settings.
    pub fn draw(&self, plugin: PluginId, name: String) {
        self.order(Order::Give(plugin, Task::Draw(name)));
    }

    /// Lets a plugin notice that a lot of time has passed.
    pub(crate) fn wonder(&self, plugin: PluginId) {
        self.order(Order::Give(plugin, Task::Wonder));
    }

    /// Lets a plugin draw one of its cards.
    pub fn draw_card(&self, message: OpId, dealt: &lanlah_engine::Dealt, by: PeerId, me: Player) {
        let plugin = dealt.card.plugin.clone();
        let card = Box::new(card(message, dealt, by, me));
        self.order(Order::Give(plugin, Task::DrawCard(message, card)));
    }

    /// The user has pressed something on a card.
    pub fn press(
        &self,
        chat: ConversationId,
        message: OpId,
        dealt: &lanlah_engine::Dealt,
        by: PeerId,
        me: Player,
        pressed: (String, Option<String>),
    ) {
        let plugin = dealt.card.plugin.clone();
        let card = Box::new(card(message, dealt, by, me));
        let task = Task::Press(chat, message, card, pressed.0, pressed.1);
        self.order(Order::Give(plugin, task));
    }

    /// Whether anybody looks at what is sent or shown in a conversation.
    #[must_use]
    pub fn filters(&self, chat: ConversationId, need: Need) -> bool {
        !self.filters_for(chat, need).is_empty()
    }

    fn filters_for(&self, chat: ConversationId, need: Need) -> Vec<Handle> {
        let filters = self.filters.read().unwrap_or_else(PoisonError::into_inner);
        let wanted = filters.iter().filter(|filter| {
            let grants = filter.grants.read().unwrap_or_else(PoisonError::into_inner);
            grants.has_in(need, chat)
        });
        wanted.map(|filter| filter.handle.clone()).collect()
    }

    /// Lets plugins look at something before it is sent. Whoever takes too long is not asked.
    pub fn check(
        &self,
        chat: ConversationId,
        text: String,
    ) -> impl Future<Output = Checked> + Send + 'static {
        let filters = self.filters_for(chat, Need::ChangeSent);
        async move {
            let mut text = text;
            for filter in filters {
                let (answer, wait) = oneshot::channel();
                let draft = Draft {
                    chat: chat.to_string(),
                    text: text.clone(),
                };
                filter.give(Task::Check(draft, answer));
                match timeout(PATIENCE, wait).await {
                    Ok(Ok(Verdict::Change(other))) if !other.trim().is_empty() => text = other,
                    Ok(Ok(Verdict::Stop(why))) => return Checked::Stopped(why),
                    Ok(Ok(_)) => {}
                    Ok(Err(_)) | Err(_) => tracing::debug!("a plugin did not look in time"),
                }
            }
            Checked::Fine(text)
        }
    }

    /// Lets plugins change how messages look before anybody sees them. Nothing for those that
    /// stay as they are.
    pub fn read(
        &self,
        chat: ConversationId,
        messages: Vec<(OpId, PeerId, String)>,
    ) -> impl Future<Output = Vec<Option<String>>> + Send + 'static {
        let filters = self.filters_for(chat, Need::ChangeShown);
        async move {
            let mut changed = vec![None; messages.len()];
            for filter in filters {
                let (answer, wait) = oneshot::channel();
                let shown = messages.iter().zip(&changed);
                let shown = shown.map(|((id, author, text), changed)| Shown {
                    chat: chat.to_string(),
                    id: id.to_string(),
                    author: author.to_string(),
                    text: changed.clone().unwrap_or_else(|| text.clone()),
                });
                filter.give(Task::Read(shown.collect(), answer));
                if let Ok(Ok(texts)) = timeout(PATIENCE, wait).await {
                    for (changed, text) in changed.iter_mut().zip(texts) {
                        *changed = text.or(changed.take());
                    }
                }
            }
            changed
        }
    }

    /// Speaks with another program on this computer until it leaves. `path` says where that
    /// program is, if the system knows.
    pub fn serve(
        &self,
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        path: Option<PathBuf>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let number = self.called.fetch_add(1, Ordering::Relaxed);
        programs::serve(stream, number, path, self.orders.clone())
    }

    /// Says whether a program [can come in](News::Asks), and what it may do. That is remembered.
    pub fn answer(&self, request: u64, grants: Option<Grants>) {
        self.order(Order::Visit(Visit::Answer(request, grants)));
    }

    /// Changes what a program may do.
    pub fn allow_program(&self, name: String, need: Need, extent: Extent) {
        self.order(Order::Visit(Visit::Allow(name, need, extent)));
    }

    /// Forgets a program. It has to ask again.
    pub fn dismiss(&self, name: String) {
        self.order(Order::Visit(Visit::Dismiss(name)));
    }

    /// Ends all plugins and waits a moment for them. After that, nobody is here any more.
    pub fn close(&self) {
        self.order(Order::Quit);
        let thread = self.thread.lock();
        let thread = thread.unwrap_or_else(PoisonError::into_inner).take();
        if let Some(thread) = thread {
            drop(thread.join());
        }
    }
}

/// Who looks at a card, and whether they can do something with it.
#[derive(Clone, Copy, Debug)]
pub struct Player {
    /// The user.
    pub me: PeerId,
    /// Whether they may do something with it.
    pub is_open: bool,
}

fn card(message: OpId, dealt: &lanlah_engine::Dealt, by: PeerId, player: Player) -> Dealt {
    Dealt {
        id: message.to_string(),
        author: by.to_string(),
        me: player.me.to_string(),
        is_open: player.is_open,
        card: mirror::card(&dealt.card),
        steps: mirror::steps(&dealt.moves),
    }
}
