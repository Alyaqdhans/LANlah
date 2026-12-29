//! Somebody who wants something from LANlah: a plugin, or another program on this computer.
//!
//! Every single thing that they ask for is checked here, no matter through which door they have
//! come. What the user has not allowed does not happen.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};

use lanlah_engine::wire::card::{Card, MAX_MOVE, PluginId, is_plugin_name};
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::wire::control::{Availability, Presence};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{MAX_EMOJI, MAX_NAME, MAX_TEXT, Timestamp};
use lanlah_engine::wire::order::{GroupKind, Right};
use lanlah_engine::{
    Archive, Charter, Command, Commander, Interest, Kind, Matter, Paths, Settings, Size, StoreError,
};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::house::{News, Order, Surroundings};
use crate::mirror::{self, Mirror};
use crate::needs::{Grants, Need};
use crate::own::Own;
use crate::status::Status;
use crate::types::{self, Fault};

pub(crate) type Answer<T> = Result<T, Fault>;

/// Messages that somebody can send within [`PACE`].
const MESSAGES: usize = 20;
/// Short notes and notifications.
const NOTES: usize = 5;
const PACE: Duration = Duration::from_secs(10);
/// For how long something is because of what the user has pressed.
const PRESSED: Duration = Duration::from_secs(10);
/// Most messages at once.
const PAGE: u32 = 200;
/// The most that is read of a file at once.
const PIECE: u32 = 1 << 20;
/// The largest file that anybody can send.
const LARGEST: usize = 32 << 20;
/// Longest short note, and longest notification.
const NOTE: usize = 200;
const NOTICE: usize = 600;
/// The room in which a show is watched until the window says how large it is.
const GUESS: Size = Size::new(1280, 720);
/// Numbers of files that plugins send. Those of the window begin with 1.
const FIRST_DRAFT: u64 = 1 << 62;

/// Puts what a group votes on into words: what it is about, what to call people, what holds in
/// the group, and the language.
pub type Wording =
    Arc<dyn Fn(&Matter, &dyn Fn(PeerId) -> String, Option<&Charter>, &str) -> String + Send + Sync>;

/// A message that waits for its file.
#[derive(Clone, Debug)]
pub(crate) struct Parcel {
    pub(crate) chat: ConversationId,
    pub(crate) text: String,
}

/// What all visitors share.
pub(crate) struct Shared {
    pub(crate) mirror: RwLock<Mirror>,
    pub(crate) engine: Commander,
    pub(crate) paths: Paths,
    pub(crate) clock: Clock,
    pub(crate) news: UnboundedSender<News>,
    /// For what only the house can do.
    pub(crate) house: Sender<Order>,
    pub(crate) wording: Wording,
    /// Nobody gets out, because somebody only wants to see what a plugin does.
    pub(crate) is_trial: bool,
    /// Files that are being prepared, by their number.
    pub(crate) parcels: Mutex<HashMap<u64, Parcel>>,
    pub(crate) drafts: AtomicU64,
}

impl Shared {
    pub(crate) fn new(
        surroundings: Surroundings,
        news: UnboundedSender<News>,
        house: Sender<Order>,
    ) -> Self {
        let Surroundings {
            me,
            engine,
            paths,
            clock,
            settings,
            wording,
            is_trial,
        } = surroundings;
        Self {
            mirror: RwLock::new(Mirror::new(me, settings)),
            engine,
            paths,
            clock,
            news,
            house,
            wording,
            is_trial,
            parcels: Mutex::default(),
            drafts: AtomicU64::new(FIRST_DRAFT),
        }
    }

    pub(crate) fn look(&self) -> RwLockReadGuard<'_, Mirror> {
        // Whoever has crashed while changing it has not left anything half done.
        self.mirror.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Only for the house, which hears of everything.
    pub(crate) fn change(&self) -> RwLockWriteGuard<'_, Mirror> {
        self.mirror.write().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn tell(&self, news: News) {
        // The window may already be gone while quitting.
        drop(self.news.send(news));
    }
}

/// Who it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    /// Something that runs inside of LANlah.
    Plugin(PluginId),
    /// Another program, by the name that it has given itself.
    Program(String),
}

/// How often something has happened lately.
#[derive(Debug, Default)]
struct Pace(RefCell<VecDeque<Instant>>);

impl Pace {
    /// Whether it may happen once more.
    fn allows(&self, most: usize) -> bool {
        let mut times = self.0.borrow_mut();
        let now = Instant::now();
        while times.front().is_some_and(|time| now - *time > PACE) {
            times.pop_front();
        }
        let is_fine = times.len() < most;
        if is_fine {
            times.push_back(now);
        }
        is_fine
    }
}

/// Somebody who wants something.
pub(crate) struct Visitor {
    pub(crate) who: Who,
    pub(crate) grants: Arc<RwLock<Grants>>,
    pub(crate) shared: Arc<Shared>,
    pub(crate) status: Arc<Status>,
    /// What only plugins have.
    pub(crate) own: Own,
    /// The kinds of cards that it can send.
    pub(crate) cards: Vec<String>,
    /// Where files are until they are sent.
    pub(crate) outbox: PathBuf,
    /// When the user has pressed something for the last time.
    pub(crate) pressed: Cell<Option<Instant>>,
    archive: OnceCell<Archive>,
    messages: Pace,
    notes: Pace,
}

/// Reads an identifier.
fn id<T: std::str::FromStr>(text: &str) -> Answer<T> {
    text.parse().map_err(|_odd| Fault::Unknown)
}

fn broken(error: &StoreError) -> Fault {
    Fault::failed(error)
}

/// Cuts a text that is too long, without the control characters that nobody can see.
pub(crate) fn plain(text: &str, longest: usize) -> String {
    let letters = text.chars().filter(|c| !c.is_control() || *c == '\n');
    letters.take(longest).collect::<String>().trim().to_owned()
}

// Whoever asks hands their words over. That is how both doors work.
#[expect(
    clippy::needless_pass_by_value,
    reason = "all calls are made in the same way"
)]
impl Visitor {
    pub(crate) fn new(
        who: Who,
        grants: Arc<RwLock<Grants>>,
        shared: Arc<Shared>,
        status: Arc<Status>,
        own: Own,
        cards: Vec<String>,
        outbox: PathBuf,
    ) -> Self {
        Self {
            who,
            grants,
            shared,
            status,
            own,
            cards,
            outbox,
            pressed: Cell::new(None),
            archive: OnceCell::new(),
            messages: Pace::default(),
            notes: Pace::default(),
        }
    }

    // --- What everything goes through ------------------------------------------------------------

    fn grants(&self) -> RwLockReadGuard<'_, Grants> {
        self.grants.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn refuse<T>(&self, need: Need) -> Answer<T> {
        let text = format!("asked for something that is not allowed: {need}");
        self.status
            .note(self.now(), types::LogLevel::Warning, &text);
        Err(Fault::NotAllowed(need.name().to_owned()))
    }

    /// Whether the user has allowed something.
    pub(crate) fn allowed(&self, need: Need) -> Answer<()> {
        let is_allowed = self.grants().has(need);
        self.status.needed(need, is_allowed);
        if is_allowed {
            Ok(())
        } else {
            self.refuse(need)
        }
    }

    /// The same for one conversation. It has to exist as well.
    fn allowed_in(&self, need: Need, chat: &str) -> Answer<ConversationId> {
        let chat: ConversationId = id(chat)?;
        let is_allowed = self.grants().has_in(need, chat);
        self.status.needed(need, is_allowed);
        if !is_allowed {
            return self.refuse(need);
        }
        let is_known = self.shared.look().chats.contains_key(&chat);
        // Nobody has written anything to them yet.
        let is_new = || self.partner(chat).is_some();
        if is_known || is_new() {
            Ok(chat)
        } else {
            Err(Fault::Unknown)
        }
    }

    /// Whether the user can do something in a group.
    fn needs_right(&self, chat: ConversationId, right: Right) -> Answer<()> {
        let mirror = self.shared.look();
        let is_new = !mirror.chats.contains_key(&chat);
        if is_new || mirror.may(chat, right, self.now()) {
            return Ok(());
        }
        let name = mirror::right_name(right);
        Err(Fault::Failed(format!(
            "the group does not allow that: {name}"
        )))
    }

    /// The other one of a private conversation that has not begun yet.
    fn partner(&self, chat: ConversationId) -> Option<PeerId> {
        let mirror = self.shared.look();
        let mut people = mirror.people.keys();
        let is_theirs = |peer: &&PeerId| ConversationId::direct(mirror.me, **peer) == chat;
        people.find(is_theirs).copied()
    }

    fn now(&self) -> Timestamp {
        self.shared.clock.now()
    }

    fn archive(&self) -> Answer<&Archive> {
        if let Some(archive) = self.archive.get() {
            return Ok(archive);
        }
        let me = self.shared.look().me;
        let archive = Archive::open(&self.shared.paths, me).map_err(|error| broken(&error))?;
        Ok(self.archive.get_or_init(|| archive))
    }

    fn send(&self, command: Command) {
        self.shared.engine.send(command);
    }

    fn plugin(&self) -> Answer<&PluginId> {
        match &self.who {
            Who::Plugin(plugin) => Ok(plugin),
            Who::Program(_) => Err(Fault::Unknown),
        }
    }

    /// Messages as this visitor may see them: nothing by people whom the user has blocked.
    fn notes(&self, entries: &[lanlah_engine::Entry]) -> Vec<types::Note> {
        let mirror = self.shared.look();
        let reader = self.plugin().ok();
        let entries = entries.iter();
        let shown = entries.filter(|entry| !mirror.is_blocked(entry.author));
        shown
            .filter_map(|entry| mirror::note(entry, reader))
            .collect()
    }

    // --- People ------------------------------------------------------------------------------------

    pub(crate) fn people_me(&self) -> Answer<types::Someone> {
        self.allowed(Need::People)?;
        let mirror = self.shared.look();
        mirror.someone(mirror.me).ok_or(Fault::Unknown)
    }

    pub(crate) fn people_all(&self) -> Answer<Vec<types::Someone>> {
        self.allowed(Need::People)?;
        let mirror = self.shared.look();
        let people = mirror.people.keys();
        let mut people: Vec<_> = people.filter_map(|peer| mirror.someone(*peer)).collect();
        people.sort_by_cached_key(|one| (one.name.to_lowercase(), one.id.clone()));
        Ok(people)
    }

    pub(crate) fn people_get(&self, person: String) -> Answer<types::Someone> {
        self.allowed(Need::People)?;
        self.shared
            .look()
            .someone(id(&person)?)
            .ok_or(Fault::Unknown)
    }

    pub(crate) fn people_set_presence(&self, presence: types::Presence) -> Answer<()> {
        self.allowed(Need::People)?;
        let availability = match presence {
            types::Presence::Online => Availability::Online,
            types::Presence::Idle => Availability::Idle,
            types::Presence::Busy => Availability::Busy,
            types::Presence::Offline => Availability::Hidden,
        };
        self.shared.tell(News::Availability(availability));
        self.send(Command::SetPresence(Presence {
            availability,
            note: String::new(),
        }));
        Ok(())
    }

    // --- Conversations -------------------------------------------------------------------------------

    pub(crate) fn chats_all(&self) -> Answer<Vec<types::Conversation>> {
        self.allowed(Need::Chats)?;
        let (mirror, now) = (self.shared.look(), self.now());
        let mut chats: Vec<_> = mirror.chats.values().filter(|chat| !chat.hidden).collect();
        chats.sort_by_key(|chat| std::cmp::Reverse((chat.latest, chat.id)));
        let chats = chats.into_iter();
        Ok(chats
            .filter_map(|chat| mirror.conversation(chat.id, now))
            .collect())
    }

    pub(crate) fn chats_get(&self, chat: String) -> Answer<types::Conversation> {
        self.allowed(Need::Chats)?;
        let mirror = self.shared.look();
        mirror
            .conversation(id(&chat)?, self.now())
            .ok_or(Fault::Unknown)
    }

    pub(crate) fn chats_current(&self) -> Answer<Option<String>> {
        self.allowed(Need::Chats)?;
        let current = self.shared.look().current;
        Ok(current.map(|chat| chat.to_string()))
    }

    pub(crate) fn chats_show(&self, chat: String) -> Answer<()> {
        self.allowed(Need::Chats)?;
        let chat = id(&chat)?;
        if !self.shared.look().chats.contains_key(&chat) {
            return Err(Fault::Unknown);
        }
        self.shared.tell(News::Show(chat));
        Ok(())
    }

    pub(crate) fn chats_with_person(&self, person: String) -> Answer<String> {
        self.allowed(Need::Chats)?;
        let (peer, mirror) = (id(&person)?, self.shared.look());
        if peer == mirror.me || !mirror.people.contains_key(&peer) {
            return Err(Fault::Unknown);
        }
        Ok(ConversationId::direct(mirror.me, peer).to_string())
    }

    pub(crate) fn chats_create(
        &self,
        name: String,
        emblem: String,
        kind: types::GroupKind,
        members: Vec<String>,
    ) -> Answer<()> {
        self.allowed(Need::Groups)?;
        let name = plain(&name, MAX_NAME);
        if name.is_empty() || emblem.len() > MAX_EMOJI {
            return Err(Fault::wrong("a group needs a name of up to 48 characters"));
        }
        let members = self.members(&members)?;
        self.send(Command::CreateGroup {
            name,
            emblem,
            members,
            kind: match kind {
                types::GroupKind::Friends => GroupKind::Friends,
                types::GroupKind::Equals => GroupKind::Equals,
                types::GroupKind::Class => GroupKind::Class,
                types::GroupKind::News => GroupKind::News,
            },
        });
        Ok(())
    }

    /// People whom the user knows.
    fn members(&self, members: &[String]) -> Answer<Vec<PeerId>> {
        let mirror = self.shared.look();
        let known = members.iter().map(|person| {
            let peer: PeerId = id(person)?;
            let is_known = mirror.people.contains_key(&peer);
            is_known.then_some(peer).ok_or(Fault::Unknown)
        });
        known.collect()
    }

    /// A group in which the user may do something.
    fn group(&self, chat: &str, right: Right) -> Answer<ConversationId> {
        self.allowed(Need::Groups)?;
        let chat = id(chat)?;
        let mirror = self.shared.look();
        let known = mirror.chats.get(&chat).ok_or(Fault::Unknown)?;
        if matches!(known.kind, Kind::Direct(_)) {
            return Err(Fault::wrong("this is not a group"));
        }
        drop(mirror);
        self.needs_right(chat, right)?;
        Ok(chat)
    }

    pub(crate) fn chats_rename(&self, chat: String, name: String) -> Answer<()> {
        let conversation = self.group(&chat, Right::Look)?;
        let name = plain(&name, MAX_NAME);
        if name.is_empty() {
            return Err(Fault::wrong("a group needs a name"));
        }
        self.send(Command::ChangeGroup {
            conversation,
            name: Some(name),
            emblem: None,
        });
        Ok(())
    }

    pub(crate) fn chats_add(&self, chat: String, members: Vec<String>) -> Answer<()> {
        let chat = self.group(&chat, Right::Add)?;
        let members = self.members(&members)?;
        self.send(Command::AddMembers(chat, members));
        Ok(())
    }

    pub(crate) fn chats_remove(&self, chat: String, member: String) -> Answer<()> {
        let chat = self.group(&chat, Right::Remove)?;
        self.send(Command::RemoveMember(chat, id(&member)?));
        Ok(())
    }

    pub(crate) fn chats_leave(&self, chat: String) -> Answer<()> {
        self.allowed(Need::Groups)?;
        let (chat, mirror) = (id(&chat)?, self.shared.look());
        let known = mirror.chats.get(&chat).ok_or(Fault::Unknown)?;
        if matches!(known.kind, Kind::Direct(_)) || !known.joined {
            return Err(Fault::wrong("this is not a group"));
        }
        self.send(Command::RemoveMember(chat, mirror.me));
        Ok(())
    }

    pub(crate) fn chats_mute(&self, chat: String, is_muted: bool) -> Answer<()> {
        self.allowed(Need::Groups)?;
        let interest = if is_muted {
            Interest::Nothing
        } else {
            Interest::Everything
        };
        self.send(Command::SetInterest(id(&chat)?, interest));
        Ok(())
    }

    // --- Messages ------------------------------------------------------------------------------------

    pub(crate) fn messages_before(
        &self,
        chat: String,
        place: Option<u64>,
        count: u32,
    ) -> Answer<Vec<types::Note>> {
        let chat = self.allowed_in(Need::Read, &chat)?;
        let place = place.map(Timestamp::from_raw);
        let count = count.min(PAGE) as usize;
        let entries = self.archive()?.before(chat, place, count);
        Ok(self.notes(&entries.map_err(|error| broken(&error))?))
    }

    pub(crate) fn messages_after(
        &self,
        chat: String,
        place: u64,
        count: u32,
    ) -> Answer<Vec<types::Note>> {
        let chat = self.allowed_in(Need::Read, &chat)?;
        let count = count.min(PAGE) as usize;
        let place = Timestamp::from_raw(place);
        let entries = self.archive()?.after(chat, place, count);
        Ok(self.notes(&entries.map_err(|error| broken(&error))?))
    }

    /// A message that this visitor may read.
    fn entry(&self, message: &str) -> Answer<lanlah_engine::Entry> {
        self.allowed(Need::Read)?;
        let entry = self.archive()?.entry(id(message)?);
        let entry = entry.map_err(|error| broken(&error))?;
        let entry = entry.ok_or(Fault::Unknown)?;
        // If it is somewhere else, not even that is known.
        let is_allowed = self.grants().has_in(Need::Read, entry.conversation);
        is_allowed.then_some(entry).ok_or(Fault::Unknown)
    }

    pub(crate) fn messages_get(&self, message: String) -> Answer<types::Note> {
        let entry = self.entry(&message)?;
        self.notes(&[entry]).pop().ok_or(Fault::Unknown)
    }

    pub(crate) fn messages_find(
        &self,
        words: String,
        chat: Option<String>,
        count: u32,
    ) -> Answer<Vec<types::Note>> {
        self.allowed(Need::Read)?;
        let chat = match chat {
            Some(chat) => Some(self.allowed_in(Need::Read, &chat)?),
            None => None,
        };
        let count = count.min(PAGE) as usize;
        let found = self.archive()?.search(&words, chat, count);
        let mut found = found.map_err(|error| broken(&error))?;
        found.retain(|entry| self.grants().has_in(Need::Read, entry.conversation));
        Ok(self.notes(&found))
    }

    /// Makes sure that nobody is flooded, for instance by two plugins that answer each other.
    fn paced(&self) -> Answer<()> {
        let is_fine = self.messages.allows(MESSAGES);
        is_fine
            .then_some(())
            .ok_or_else(|| Fault::failed("too many messages in ten seconds"))
    }

    fn text(text: &str) -> Answer<String> {
        let text = text.trim();
        let is_fine = !text.is_empty() && text.chars().nth(MAX_TEXT).is_none();
        is_fine
            .then(|| text.to_owned())
            .ok_or_else(|| Fault::wrong("a message has between 1 and 8000 characters"))
    }

    pub(crate) fn messages_send(
        &self,
        chat: String,
        text: String,
        answers: Option<String>,
    ) -> Answer<()> {
        let conversation = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(conversation, Right::Write)?;
        let text = Self::text(&text)?;
        let reply_to = answers.as_deref().map(id::<OpId>).transpose()?;
        self.paced()?;
        self.begin(conversation);
        self.send(Command::Post {
            conversation,
            text,
            reply_to,
            files: Vec::new(),
        });
        Ok(())
    }

    /// Begins a private conversation if there is none.
    fn begin(&self, chat: ConversationId) {
        let is_known = self.shared.look().chats.contains_key(&chat);
        if let Some(peer) = self.partner(chat).filter(|_| !is_known) {
            self.send(Command::OpenDirect(peer));
        }
    }

    pub(crate) fn messages_deal(
        &self,
        chat: String,
        text: String,
        card: types::Card,
    ) -> Answer<()> {
        let plugin = self.plugin()?.clone();
        let conversation = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(conversation, Right::Write)?;
        self.needs_right(conversation, Right::Plugins)?;
        let text = Self::text(&text)?;
        if !is_plugin_name(&card.kind) || !self.cards.contains(&card.kind) {
            return Err(Fault::wrong("plugin.toml does not know this kind of card"));
        }
        if card.data.len() > lanlah_engine::wire::card::MAX_CARD {
            return Err(Fault::wrong("a card has up to 16 KiB"));
        }
        self.paced()?;
        self.begin(conversation);
        self.send(Command::Deal {
            conversation,
            text,
            card: Card {
                plugin,
                kind: card.kind,
                data: card.data,
            },
        });
        Ok(())
    }

    pub(crate) fn messages_add_step(
        &self,
        chat: String,
        message: String,
        data: Vec<u8>,
    ) -> Answer<()> {
        self.plugin()?;
        let conversation = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(conversation, Right::React)?;
        if data.len() > MAX_MOVE {
            return Err(Fault::wrong("a step has up to 1 KiB"));
        }
        self.paced()?;
        let message = id(&message)?;
        self.send(Command::Move {
            conversation,
            message,
            data,
        });
        Ok(())
    }

    pub(crate) fn messages_edit(&self, chat: String, message: String, text: String) -> Answer<()> {
        let chat = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(chat, Right::Write)?;
        let text = Self::text(&text)?;
        self.paced()?;
        self.send(Command::Edit(chat, id(&message)?, text));
        Ok(())
    }

    pub(crate) fn messages_delete(&self, chat: String, message: String) -> Answer<()> {
        let chat = self.allowed_in(Need::Write, &chat)?;
        self.paced()?;
        self.send(Command::Delete(chat, id(&message)?));
        Ok(())
    }

    pub(crate) fn messages_react(
        &self,
        chat: String,
        message: String,
        emoji: String,
        is_on: bool,
    ) -> Answer<()> {
        let conversation = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(conversation, Right::React)?;
        if emoji.is_empty() || emoji.len() > MAX_EMOJI {
            return Err(Fault::wrong("this is not an emoji"));
        }
        self.paced()?;
        self.send(Command::React {
            conversation,
            message: id(&message)?,
            emoji,
            on: is_on,
        });
        Ok(())
    }

    pub(crate) fn messages_pin(&self, chat: String, message: String, is_on: bool) -> Answer<()> {
        let chat = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(chat, Right::Pin)?;
        self.paced()?;
        self.send(Command::Pin(chat, id(&message)?, is_on));
        Ok(())
    }

    // --- Votes ---------------------------------------------------------------------------------------

    pub(crate) fn votes_open(&self, chat: String) -> Answer<Vec<types::Proposal>> {
        let chat = self.allowed_in(Need::Read, &chat)?;
        let open = self.archive()?.open_proposals(chat);
        let open = open.map_err(|error| broken(&error))?;
        let mirror = self.shared.look();
        let charter = mirror.chats.get(&chat).and_then(|chat| chat.kind.charter());
        let name = |peer| mirror.name(peer);
        let all = |peers: &[PeerId]| peers.iter().map(PeerId::to_string).collect();
        let open = open.into_iter().map(|proposal| types::Proposal {
            id: proposal.id.to_string(),
            by: proposal.author.to_string(),
            text: (self.shared.wording)(
                &proposal.matter,
                &name,
                charter.map(|charter| &**charter),
                &mirror.language,
            ),
            agree: all(&proposal.agree),
            disagree: all(&proposal.disagree),
            undecided: all(&proposal.undecided),
            needed: proposal.needed() as u32,
            ends: proposal.ends.as_millis(),
        });
        Ok(open.collect())
    }

    pub(crate) fn votes_vote(&self, chat: String, message: String, agrees: bool) -> Answer<()> {
        let conversation = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(conversation, Right::Vote)?;
        self.paced()?;
        self.send(Command::Vote {
            conversation,
            proposal: id(&message)?,
            agrees,
        });
        Ok(())
    }

    // --- Voices --------------------------------------------------------------------------------------

    pub(crate) fn voice_now(&self) -> Answer<types::VoiceState> {
        self.allowed(Need::Voice)?;
        let mirror = self.shared.look();
        let voices = &mirror.voices;
        Ok(types::VoiceState {
            chat: voices.own.map(|own| own.conversation.to_string()),
            is_muted: voices.is_muted,
            is_deafened: voices.is_deafened,
            calls: voices.calls.iter().map(PeerId::to_string).collect(),
        })
    }

    pub(crate) fn voice_talkers(&self) -> Answer<Vec<types::Talker>> {
        self.allowed(Need::Voice)?;
        Ok(self.shared.look().talkers())
    }

    pub(crate) fn voice_join(&self, chat: String) -> Answer<()> {
        self.allowed(Need::Voice)?;
        let chat = id(&chat)?;
        if !self.shared.look().chats.contains_key(&chat) {
            return Err(Fault::Unknown);
        }
        self.needs_right(chat, Right::Join)?;
        self.send(Command::JoinVoice(chat));
        Ok(())
    }

    pub(crate) fn voice_leave(&self) -> Answer<()> {
        self.allowed(Need::Voice)?;
        self.send(Command::LeaveVoice);
        Ok(())
    }

    pub(crate) fn voice_mute(&self, is_muted: bool) -> Answer<()> {
        self.allowed(Need::Voice)?;
        self.send(Command::Mute(is_muted));
        Ok(())
    }

    pub(crate) fn voice_deafen(&self, is_deafened: bool) -> Answer<()> {
        self.allowed(Need::Voice)?;
        self.send(Command::Deafen(is_deafened));
        Ok(())
    }

    /// The models and effects of a plugin have read something from what it keeps that is
    /// different now.
    pub(crate) fn voice_renew(&self) -> Answer<()> {
        self.allowed(Need::OwnVoice)?;
        let order = Order::Renew(self.plugin()?.clone());
        // It only stops when LANlah does.
        drop(self.shared.house.send(order));
        Ok(())
    }

    pub(crate) fn voice_set_volume(&self, who: String, percent: u32) -> Answer<()> {
        self.allowed(Need::Voice)?;
        let mirror = self.shared.look();
        let peer = id(&who)?;
        let person = mirror.people.get(&peer).ok_or(Fault::Unknown)?;
        let mut preferences = person.preferences.clone();
        preferences.volume = percent.min(200) as f32 / 100.0;
        preferences.muted = false;
        self.send(Command::SetPreferences(peer, preferences));
        Ok(())
    }

    // --- Shows ---------------------------------------------------------------------------------------

    pub(crate) fn shows_all(&self) -> Answer<Vec<types::Show>> {
        self.allowed(Need::Shows)?;
        Ok(self.shared.look().all_shows())
    }

    pub(crate) fn shows_choose(&self) -> Answer<()> {
        self.allowed(Need::Shows)?;
        if self.shared.look().voices.own.is_none() {
            return Err(Fault::failed("the user does not talk to anybody"));
        }
        self.shared.tell(News::ChooseShow);
        Ok(())
    }

    pub(crate) fn shows_end(&self) -> Answer<()> {
        self.allowed(Need::Shows)?;
        self.send(Command::EndShow);
        Ok(())
    }

    pub(crate) fn shows_watch(&self, who: String) -> Answer<()> {
        self.allowed(Need::Shows)?;
        let peer = id(&who)?;
        let mirror = self.shared.look();
        if !mirror.shows.iter().any(|(other, _)| *other == peer) {
            return Err(Fault::Unknown);
        }
        self.send(Command::WatchShow(peer, GUESS));
        Ok(())
    }

    pub(crate) fn shows_leave(&self, who: String) -> Answer<()> {
        self.allowed(Need::Shows)?;
        self.send(Command::LeaveShow(id(&who)?));
        Ok(())
    }

    // --- Files ---------------------------------------------------------------------------------------

    fn attachment(&self, message: &str, position: u8) -> Answer<AttachmentId> {
        self.allowed(Need::Files)?;
        let entry = self.entry(message)?;
        let count = self.notes(std::slice::from_ref(&entry)).pop();
        let count = count.map_or(0, |note| note.attachments.len());
        let of = AttachmentId {
            message: entry.id,
            position,
        };
        (usize::from(position) < count)
            .then_some(of)
            .ok_or(Fault::Unknown)
    }

    pub(crate) fn files_find(&self, message: String, position: u8) -> Answer<types::FileState> {
        let of = self.attachment(&message, position)?;
        let path = self.archive()?.path(of).map_err(|error| broken(&error))?;
        Ok(if path.is_some() {
            types::FileState::Here
        } else if self.shared.look().arriving.contains(&of) {
            types::FileState::Arriving
        } else {
            types::FileState::Away
        })
    }

    pub(crate) fn files_fetch(&self, message: String, position: u8) -> Answer<()> {
        let of = self.attachment(&message, position)?;
        self.send(Command::Fetch {
            of,
            to: None,
            anyway: false,
            pick: None,
        });
        Ok(())
    }

    pub(crate) fn files_read(
        &self,
        message: String,
        position: u8,
        offset: u64,
        length: u32,
    ) -> Answer<Vec<u8>> {
        let of = self.attachment(&message, position)?;
        let path = self.archive()?.path(of).map_err(|error| broken(&error))?;
        let path = path.ok_or_else(|| Fault::failed("the file is not here"))?;
        if path.is_dir() {
            return Err(Fault::wrong("this is a folder"));
        }
        let mut file = fs::File::open(path).map_err(Fault::failed)?;
        file.seek(SeekFrom::Start(offset)).map_err(Fault::failed)?;
        let mut piece = Vec::new();
        file.take(length.min(PIECE).into())
            .read_to_end(&mut piece)
            .map_err(Fault::failed)?;
        Ok(piece)
    }

    pub(crate) fn files_send(
        &self,
        chat: String,
        name: String,
        content: Vec<u8>,
        text: String,
    ) -> Answer<()> {
        self.allowed(Need::Files)?;
        let chat = self.allowed_in(Need::Write, &chat)?;
        self.needs_right(chat, Right::Write)?;
        self.needs_right(chat, Right::SendFiles)?;
        if content.is_empty() || content.len() > LARGEST {
            return Err(Fault::wrong("a file has between 1 byte and 32 MiB"));
        }
        self.paced()?;
        let draft = self.shared.drafts.fetch_add(1, Ordering::Relaxed);
        // Two files can have the same name.
        let folder = self.outbox.join(draft.to_string());
        fs::create_dir_all(&folder).map_err(Fault::failed)?;
        let path = folder.join(lanlah_engine::clean_name(&name));
        fs::write(&path, content).map_err(Fault::failed)?;
        let text = text.trim().chars().take(MAX_TEXT).collect();
        let parcels = &self.shared.parcels;
        let mut parcels = parcels.lock().unwrap_or_else(PoisonError::into_inner);
        parcels.insert(draft, Parcel { chat, text });
        drop(parcels);
        self.begin(chat);
        self.send(Command::Attach {
            draft,
            conversation: chat,
            path,
        });
        Ok(())
    }

    // --- The window ------------------------------------------------------------------------------------

    pub(crate) fn window_say(&self, text: String, tone: types::NoteTone) {
        let text = plain(&text, NOTE);
        if !text.is_empty() && self.notes.allows(NOTES) {
            let who = self.who.clone();
            self.shared.tell(News::Say(who, text, tone));
        }
    }

    pub(crate) fn window_notify(&self, title: String, text: String) -> Answer<()> {
        self.allowed(Need::Notify)?;
        if !self.notes.allows(NOTES) {
            return Err(Fault::failed("too many in ten seconds"));
        }
        let (title, text) = (plain(&title, NOTE), plain(&text, NOTICE));
        self.shared
            .tell(News::Notify(self.who.clone(), title, text));
        Ok(())
    }

    /// Whether the user has pressed something for this visitor a moment ago.
    pub(crate) fn was_pressed(&self) -> Answer<()> {
        let pressed = self.pressed.get();
        let is_recent = pressed.is_some_and(|pressed| pressed.elapsed() < PRESSED);
        is_recent
            .then_some(())
            .ok_or_else(|| Fault::failed("the user has not pressed anything"))
    }

    pub(crate) fn window_insert(&self, text: String) {
        let text: String = text.chars().take(MAX_TEXT).collect();
        if self.was_pressed().is_ok() {
            self.shared.tell(News::Insert(text));
        }
    }

    pub(crate) fn window_copy(&self, text: String) -> Answer<()> {
        self.allowed(Need::Clipboard)?;
        self.was_pressed()?;
        self.shared.tell(News::Copy(text));
        Ok(())
    }

    pub(crate) fn window_visit(&self, address: String) -> Answer<()> {
        self.was_pressed()?;
        let is_page = address.starts_with("https://")
            && address.len() <= 2000
            && !address.chars().any(|c| c.is_control() || c.is_whitespace());
        if !is_page {
            return Err(Fault::wrong("an address begins with https://"));
        }
        self.shared.tell(News::Visit(address));
        Ok(())
    }

    pub(crate) fn window_language(&self) -> String {
        self.shared.look().language.clone()
    }

    pub(crate) fn window_is_dark(&self) -> bool {
        self.shared.look().is_dark
    }

    // --- Settings ----------------------------------------------------------------------------------------

    fn all_settings(&self) -> Answer<Value> {
        self.allowed(Need::Settings)?;
        serde_json::to_value(&self.shared.look().settings).map_err(Fault::failed)
    }

    pub(crate) fn settings_names(&self) -> Answer<Vec<String>> {
        fn walk(value: &Value, name: &str, names: &mut Vec<String>) {
            match value {
                Value::Object(inside) if !inside.is_empty() => {
                    for (part, value) in inside {
                        let name = if name.is_empty() {
                            part.clone()
                        } else {
                            format!("{name}.{part}")
                        };
                        walk(value, &name, names);
                    }
                }
                _ => names.push(name.to_owned()),
            }
        }
        let mut names = Vec::new();
        walk(&self.all_settings()?, "", &mut names);
        names.sort();
        Ok(names)
    }

    pub(crate) fn settings_get(&self, name: String) -> Answer<String> {
        let all = self.all_settings()?;
        let mut place = &all;
        for part in name.split('.') {
            place = place.get(part).ok_or(Fault::Unknown)?;
        }
        Ok(place.to_string())
    }

    pub(crate) fn settings_set(&self, name: String, value: String) -> Answer<()> {
        let mut all = self.all_settings()?;
        let mut place = &mut all;
        for part in name.split('.') {
            place = place.get_mut(part).ok_or(Fault::Unknown)?;
        }
        *place = serde_json::from_str(&value).map_err(|error| Fault::wrong(error.to_string()))?;
        let settings: Settings =
            serde_json::from_value(all).map_err(|error| Fault::wrong(error.to_string()))?;
        // Whatever makes no sense is put back into its limits there.
        let (settings, _) = Settings::from_toml(&settings.to_toml());
        self.shared.tell(News::Configure(Box::new(settings)));
        Ok(())
    }
}
