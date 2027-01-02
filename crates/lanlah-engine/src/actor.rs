//! The single owner of all state.
//!
//! Commands, network events and timers are handled one after the other, so
//! nothing here needs a lock. Database calls take microseconds and happen right
//! here; everything that waits for the network runs elsewhere.

mod bridges;
mod catalogue;
mod catching_up;
mod clock;
mod files;
mod films;
mod inside;
mod keeping;
mod names;
mod rights;

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lanlah_audio::{Sound, Trouble};
use lanlah_net::{Config, Event as Arrival, Link, Mesh};
use lanlah_punctual::Turn;
use lanlah_seal::Password;
use lanlah_store::{Access, Change, Entry, Interest, Kind, PeerPreferences, PeerRecord, Refusal};
use lanlah_store::{Store, StoreError};
use lanlah_wire::clock::Clock;
use lanlah_wire::control::{Availability, Contact, Control, Hello, Participation};
use lanlah_wire::control::{Hand, Presence, Profile, Show, Style, Subject, Watching};
use lanlah_wire::frame;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::Identity;
use lanlah_wire::op::{Body, Message, SignedOp, Timestamp};
use lanlah_wire::order::Right;
use tokio::sync::mpsc;
use tokio::time::Instant;

pub(crate) use self::films::Cinema;
use crate::backlog::Backlog;
use crate::clocks::Clocks;
use crate::depot::{Depot, Report};
use crate::files::write_atomically;
use crate::films::Piece;
use crate::luggage::{self, Packing};
use crate::settings::{Noise, Settings, Wire};
use crate::shows::{Cue, SILENCE, Theatre};
use crate::voice::{Outcome, Switchboard};
use crate::{Command, Connection, Event, FileTrouble, Notice, Part, Paths, Person, Ready};
use crate::{Target, VERSION, VideoError};

/// Entries loaded at a time.
const PAGE: usize = 60;
/// Entries loaded again at a time.
const SPAN: usize = 400;
/// Matches shown for a search.
const MATCHES: usize = 100;
/// Beyond this many new entries at once, loading again beats adding them.
const RELOAD: usize = 200;
/// Operations handed over at a time.
const BATCH: usize = 1000;
/// Bytes of operations handed over at a time, well below the largest frame.
const BATCH_BYTES: usize = 512 * 1024;
/// Conversations compared in one message.
const COMPARED: usize = 64;
/// How long after new operations other members are asked to compare logs. This
/// is how messages reach people their author is not connected to.
const GOSSIP: Duration = Duration::from_secs(2);
/// Pause between asking one person twice about the same conversation.
const ASK_AGAIN: Duration = Duration::from_secs(3);
/// Settings are written once they have not changed for this long.
const SAVE_AFTER: Duration = Duration::from_millis(400);
/// How often the ways of voices are looked at.
const LOOK_EVERY: Duration = lanlah_net::LOOK;
/// People somebody may introduce at once.
const MAX_CONTACTS: usize = 256;

/// A connection that is up.
struct Session {
    link: Link,
    /// Which version they use. Nothing until they have introduced themselves.
    version: Option<(u32, u32)>,
    /// Whether others may be told where to find them.
    discoverable: bool,
    /// When they were last asked about a conversation.
    asked: HashMap<ConversationId, Instant>,
    /// What they were last told about what is held here.
    told: HashMap<ConversationId, [u8; 8]>,
    /// Conversations for which they were asked about what others did not have any more.
    searched: HashSet<ConversationId>,
    /// Where they say they take part, whether or not they may.
    voice: Option<Participation>,
    /// What they say they show, whether or not they may.
    show: Option<Show>,
    /// The same as far as they may, and as far as the user may watch it.
    heard: Option<Show>,
    /// How they would like to watch what the user shows, whether or not they may.
    watching: Option<Watching>,
    /// The same as far as they may.
    seated: Option<Watching>,
    /// What they would like to do, but may not.
    hand: Option<Hand>,
    /// Whether they want files that are sent to them to hold back.
    gently: bool,
    /// What was said about the list of plugins.
    catalogue: catalogue::Talk,
    /// What they were last told about the names that are known here.
    known: Vec<(PeerId, Timestamp)>,
}

impl Session {
    /// Whether they have introduced themselves.
    const fn is_greeted(&self) -> bool {
        self.version.is_some()
    }

    /// Whether they and somebody else are in the same kind of network, so that they may be able to
    /// connect to each other.
    fn is_near(&self, other: &Self) -> bool {
        self.link.kind() == other.link.kind()
    }

    /// Whether they and somebody else have heard where to find each other.
    fn is_introduced_to(&self, other: &Self) -> bool {
        self.is_near(other) && self.discoverable && other.discoverable
    }

    /// Whether they say what they hold and ask for what they lack.
    fn asks(&self) -> bool {
        self.version >= Some((0, 4))
    }

    /// Whether they know what to do with files.
    fn takes_files(&self) -> bool {
        self.version >= Some((0, 5))
    }

    /// Whether they know that somebody may watch what they show without seeing it.
    fn knows_glances(&self) -> bool {
        self.version >= Some((0, 6))
    }

    /// Whether they give letters the colour of the line that belongs to them.
    fn knows_tints(&self) -> bool {
        self.version >= Some((1, 1))
    }

    /// Whether they can put pictures together that come in pieces, go on from an older picture
    /// when they have missed something, and say for how long they hold something back.
    fn knows_pieces(&self) -> bool {
        self.version >= Some((0, 7))
    }
}

/// The first two numbers of a version.
fn version_of(text: &str) -> (u32, u32) {
    let mut parts = text.split('.').map_while(|part| part.parse().ok());
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

/// Entries that changed while handling a batch of operations.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each of them is a question of its own"
)]
#[derive(Default)]
struct Touched {
    added: Vec<OpId>,
    changed: Vec<OpId>,
    membership: bool,
    /// New entries that files came with.
    files: Vec<OpId>,
    /// Whether files may have gone with something.
    has_lost_files: bool,
    /// Whether it is known better now when something was written that is there already.
    has_new_dates: bool,
    /// Whether something counts now that did not before, or the other way round.
    has_shifted: bool,
}

pub(crate) struct Actor {
    me: PeerId,
    /// Which version it tells others it is.
    version: &'static str,
    identity: Arc<Identity>,
    store: Store,
    settings: Settings,
    paths: Paths,
    /// What time it is, and whose clock is wrong.
    clock: Clock,
    clocks: Clocks,
    told: clock::Told,
    /// When the clock is looked at next.
    watch: Instant,
    mesh: Mesh,
    events: mpsc::UnboundedSender<Event>,
    people: HashMap<PeerId, Person>,
    names: names::Names,
    bridges: bridges::Bridges,
    sessions: HashMap<PeerId, Session>,
    presence: Presence,
    /// Other computers that use the identity of the user at the same time.
    twins: HashSet<IpAddr>,
    /// Conversations other members should be asked to compare, and when.
    gossip: HashMap<ConversationId, Instant>,
    /// What is missing here and who has it.
    backlog: Backlog,
    /// When old messages are looked for next.
    tidy: Instant,
    unsaved: Option<Instant>,
    voices: Switchboard,
    /// When the ways of voices are looked at next.
    look: Option<Instant>,
    standing: rights::Standing,
    theatre: Theatre,
    /// When the director looks at the viewers next.
    rehearsal: Option<Instant>,
    /// Whether files hold back for something that is shown.
    gently: bool,
    /// The list of plugins that the user has, for others who would like to have it.
    catalogue: Option<crate::Packed>,
    depot: Depot,
    memory: files::Memory,
    cinema: Cinema,
}

/// How the mesh should behave given the settings and everybody known.
pub(crate) fn mesh_config<'a>(
    settings: &Settings,
    store: &Store,
    people: impl IntoIterator<Item = &'a PeerRecord>,
) -> Result<Config, StoreError> {
    let choices = people
        .into_iter()
        .map(|person| (person.id, &person.preferences));
    configuration(settings, store, choices)
}

fn configuration<'a>(
    settings: &Settings,
    store: &Store,
    choices: impl Iterator<Item = (PeerId, &'a PeerPreferences)>,
) -> Result<Config, StoreError> {
    let network = &settings.network;
    let mut config = Config {
        port: network.port,
        discovery_port: network.discovery_port,
        visible: network.visible,
        ignored_networks: network.ignored.clone(),
        manual: network.manual.clone(),
        known: HashSet::new(),
        blocked: HashSet::new(),
    };
    for conversation in store.conversations()? {
        config.known.extend(conversation.members);
    }
    for (peer, preferences) in choices {
        if preferences.favorite {
            config.known.insert(peer);
        }
        if preferences.blocked {
            config.blocked.insert(peer);
        }
    }
    Ok(config)
}

impl Actor {
    #[expect(clippy::too_many_arguments, reason = "called in a single place")]
    pub(crate) fn new(
        identity: Arc<Identity>,
        mut store: Store,
        people: &[PeerRecord],
        settings: Settings,
        paths: Paths,
        clock: Clock,
        clocks: Clocks,
        mesh: Mesh,
        voices: Switchboard,
        mut theatre: Theatre,
        depot: Depot,
        cinema: Cinema,
        events: mpsc::UnboundedSender<Event>,
    ) -> Self {
        let me = identity.peer();
        let names = names::Names::remembered(people);
        // The name of the user is kept like all others, but they are nobody they could meet.
        let people = people.iter().filter(|record| record.id != me);
        // Whoever was reachable last time probably still is.
        for person in people.clone() {
            if let Some(address) = person.address {
                mesh.learn(person.id, address);
            }
        }
        mesh.set_bridge_limit(settings.network.to_bridge_limit());
        let people: HashMap<_, _> = people
            .map(|record| (record.id, Person::remembered(record)))
            .collect();
        for person in people.values() {
            voices.set_volume(person.id, &person.preferences);
            theatre.choose(person.id, person.preferences.show_style);
        }
        store.set_wishes(settings.storage.to_wishes());
        Self {
            me,
            version: VERSION,
            identity,
            store,
            settings,
            paths,
            clock,
            clocks,
            told: clock::Told::default(),
            watch: Instant::now(),
            mesh,
            events,
            people,
            names,
            bridges: bridges::Bridges::default(),
            sessions: HashMap::new(),
            presence: Presence::default(),
            twins: HashSet::new(),
            gossip: HashMap::new(),
            backlog: Backlog::default(),
            tidy: Instant::now() + keeping::TIDY_FIRST,
            unsaved: None,
            voices,
            look: None,
            standing: rights::Standing::default(),
            theatre,
            rehearsal: None,
            gently: false,
            catalogue: None,
            depot,
            memory: files::Memory::default(),
            cinema,
        }
    }

    /// Lets it tell others that it is this version.
    pub(crate) fn saying(self, version: &'static str) -> Self {
        Self { version, ..self }
    }

    pub(crate) async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut arrivals: mpsc::Receiver<Arrival>,
        mut cues: mpsc::UnboundedReceiver<Cue>,
        mut reports: mpsc::UnboundedReceiver<Report>,
    ) {
        self.open_up();
        loop {
            Turn::follow();
            let wake = self
                .gossip
                .values()
                .copied()
                .chain(self.unsaved)
                .chain(self.look)
                .chain(self.rehearsal)
                .chain(self.voices.wake())
                .chain(self.backlog.wake())
                .chain(self.depot.wake())
                .chain(self.memory.wake())
                .chain(self.cinema.wake())
                .chain(self.told.wake())
                .chain(self.standing.wake())
                .chain(self.bridges.wake())
                .chain([self.tidy, self.watch])
                .min();
            let result = tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Quit) | None => break,
                    Some(command) => self.handle(command),
                },
                Some(arrival) = arrivals.recv() => self.arrive(arrival),
                Some(cue) = cues.recv() => match cue {
                    Cue::Ended(show, error) => self.fail_show(show, error),
                    Cue::Silent(show, trouble) => self.silence_show(show, trouble),
                    Cue::Unreadable(peer) => {
                        if let Some(session) = self.sessions.get(&peer) {
                            self.theatre.ask_again(&session.link);
                        }
                        Ok(())
                    }
                    Cue::Glance(peer) => {
                        if let Some(session) = self.sessions.get(&peer) {
                            self.theatre.glance(&session.link);
                        }
                        Ok(())
                    }
                    Cue::Measured(rate) => {
                        self.theatre.measured(rate);
                        Ok(())
                    }
                },
                Some(report) = reports.recv() => self.hear_report(report),
                () = sleep_until(wake) => self.tick(),
            };
            self.check(result);
            let result = self.settle_rights();
            self.check(result);
            self.make_room();
        }
        let outcomes = self.voices.leave();
        let result = self.follow(outcomes);
        self.check(result);
        if self.unsaved.is_some() {
            self.save_settings();
        }
        for id in self.sessions.keys().copied().collect::<Vec<_>>() {
            let result = self.remember(id);
            self.check(result);
        }
        let result = self.store.note_clock(self.clocks.note());
        self.check(result);
        let result = self.note_files();
        self.check(result);
        let mut left = self.rest_files();
        let latest = Self::goodbye();
        while left > 0
            && let Ok(Some(report)) = tokio::time::timeout_at(latest, reports.recv()).await
        {
            left -= usize::from(matches!(report, Report::Ended(..)));
            let result = self.hear_report(report);
            self.check(result);
        }
        self.mesh.quit().await;
    }

    /// Gets everything ready and says so. Interfaces rely on that being the first thing they
    /// hear, so whatever else there is to say has to wait until then.
    fn open_up(&mut self) {
        let dates = self.correct_first();
        let name = self.sign_name().map(drop);
        let files = self.resume_files();
        let (conversations, listed) = match self.store.conversations() {
            Ok(conversations) => (conversations, Ok(())),
            Err(error) => (Vec::new(), Err(error)),
        };
        self.emit(Event::Ready(Box::new(Ready {
            me: self.me,
            port: self.mesh.port(),
            people: self.people.values().cloned().collect(),
            conversations,
            clock: self.clock.clone(),
        })));
        for result in [dates, name, files, listed] {
            self.check(result);
        }
        let result = self.take_over_files();
        self.check(result);
    }

    fn emit(&self, event: Event) {
        // The interface may already be gone while quitting.
        drop(self.events.send(event));
    }

    /// Tells the user about a problem instead of failing.
    fn check<T>(&self, result: Result<T, StoreError>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                if !matches!(error, StoreError::NotAllowed(_)) {
                    tracing::error!(%error, "something could not be stored or read");
                }
                self.emit(Event::Notice(match error {
                    StoreError::NotMember => Notice::NotMember,
                    StoreError::NotAllowed(refusal) => Notice::Refused(refusal),
                    StoreError::Invalid(_) => Notice::OutOfLimits,
                    other => Notice::StorageFailed(other.to_string()),
                }));
                None
            }
        }
    }

    // --- Commands -------------------------------------------------------------

    #[expect(
        clippy::too_many_lines,
        reason = "one short arm per command reads best in one place"
    )]
    fn handle(&mut self, command: Command) -> Result<(), StoreError> {
        // Whatever is written now needs the right time.
        self.watch_clock()?;
        match command {
            Command::Bridge((a, b), allows) => self.decide_for_now(a, b, allows),
            Command::Configure(settings) => self.configure(*settings)?,
            Command::SetPresence(presence) => {
                self.presence = presence.sanitized();
                self.tell_everybody(&Control::Presence(self.presence.clone()));
            }
            Command::SetPreferences(peer, preferences) => {
                self.store.save_preferences(peer, &preferences)?;
                self.voices.set_volume(peer, &preferences);
                self.theatre.choose(peer, preferences.show_style);
                if let Some(session) = self.sessions.get(&peer) {
                    self.theatre
                        .set_hearing(&session.link, preferences.show() > 0.0);
                }
                self.person(peer).preferences = preferences;
                self.show_person(peer);
                self.update_mesh()?;
                self.wake_offers(peer);
            }
            Command::Forget(peer) => self.forget(peer)?,
            Command::Introduce(peer, address) => self.mesh.learn(peer, address),
            // Nobody writes to themselves.
            Command::OpenDirect(peer) if peer == self.me => {}
            Command::OpenDirect(peer) => {
                let conversation = self.store.open_direct(peer)?;
                self.show_conversation(conversation)?;
                self.emit(Event::Opened(conversation));
                self.update_mesh()?;
            }
            Command::CreateGroup {
                name,
                emblem,
                members,
                kind,
            } => {
                let created = self
                    .store
                    .create_group(&self.identity, name, emblem, members)?;
                let conversation = created.1.conversation;
                self.publish(&created.0.signed().clone(), created.1, &[])?;
                let orders = kind.orders(self.me);
                if !orders.is_empty() {
                    self.write(conversation, Body::Ordered { orders })?;
                }
                self.emit(Event::Opened(conversation));
                self.update_mesh()?;
            }
            Command::ChangeGroup {
                conversation,
                name,
                emblem,
            } => {
                self.write(conversation, Body::GroupChanged { name, emblem })?;
            }
            Command::AddMembers(conversation, peers) => {
                self.write(conversation, Body::MembersAdded { peers })?;
            }
            Command::RemoveMember(conversation, peer) => {
                self.write(conversation, Body::MemberRemoved { peer })?;
            }
            Command::KeepOut {
                conversation,
                peer,
                until,
            } => self.keep_out(conversation, peer, until)?,
            Command::Order(conversation, orders) => {
                self.write(conversation, Body::Ordered { orders })?;
            }
            Command::Suggest(conversation, orders) => {
                self.write(conversation, Body::Suggested { orders })?;
            }
            Command::RaiseHand(conversation, wants) => self.raise_hand(conversation, wants)?,
            Command::LowerHand(conversation, peer) => self.lower_hand(conversation, peer)?,
            Command::Post {
                conversation,
                text,
                reply_to,
                files,
            } => self.post(conversation, &text, reply_to, &files)?,
            Command::Deal {
                conversation,
                text,
                card,
            } => {
                let message = Message {
                    text: text.trim().to_owned(),
                    card: Some(card),
                    ..Message::default()
                };
                self.write(conversation, Body::Posted(message))?;
            }
            Command::Move {
                conversation,
                message: target,
                data,
            } => {
                self.write(conversation, Body::Moved { target, data })?;
            }
            Command::Attach {
                draft,
                conversation,
                path,
            } => self.attach(draft, conversation, path)?,
            Command::Paste {
                draft,
                conversation,
                name,
                picture,
            } => self.paste(draft, conversation, &name, picture)?,
            Command::Cut {
                draft,
                conversation,
                path,
                name,
                times,
                size,
            } => {
                let piece = Piece { path, times, size };
                self.cut(draft, conversation, piece, &name)?;
            }
            Command::Detach(draft) => self.depot.unpack(draft),
            Command::Fetch {
                of,
                to,
                anyway,
                pick,
            } => self.fetch_file(of, to, anyway, pick)?,
            Command::Pause(of) => self.pause_file(of)?,
            Command::Cancel(of) => self.cancel_file(of)?,
            Command::AskFor(of) => self.ask_for(of)?,
            Command::Give { of, peer, agrees } => self.give(of, peer, agrees)?,
            Command::ShowDetails(files) => self.follow_files(files)?,
            Command::LookInside(of) => self.look_inside(of)?,
            Command::SaveAs(of, path) => self.save_file(of, path)?,
            Command::SaveOne { of, file, to } => self.save_one(of, file, to)?,
            Command::Watch(of, begin) => self.watch(of, begin)?,
            Command::WatchFile(path, begin) => self.watch_file(path, begin)?,
            Command::StopWatching => self.stop_watching()?,
            Command::RemoveFile(of) => self.remove_file(of)?,
            Command::RemoveFiles => self.remove_files()?,
            Command::Edit(conversation, target, text) => {
                let text = text.trim().to_owned();
                self.write(conversation, Body::Edited { target, text })?;
            }
            Command::Delete(conversation, target) => {
                self.write(conversation, Body::Deleted { target })?;
            }
            Command::React {
                conversation,
                message: target,
                emoji,
                on,
            } => {
                self.write(conversation, Body::Reacted { target, emoji, on })?;
            }
            Command::Pin(conversation, target, on) => {
                self.write(conversation, Body::Pinned { target, on })?;
            }
            Command::Load(conversation, part) => self.load(conversation, part)?,
            Command::LoadPinned(conversation) => {
                let pinned = self.store.pinned(conversation)?;
                self.show_files_of(&pinned)?;
                self.emit(Event::Pinned(conversation, pinned));
            }
            Command::Search(query, conversation) => {
                let entries = self.store.search(&query, conversation, MATCHES)?;
                self.show_files_of(&entries)?;
                self.emit(Event::Found {
                    query,
                    conversation,
                    entries,
                });
            }
            Command::MarkRead(conversation, up_to) => self.mark_read(conversation, up_to)?,
            Command::SetInterest(conversation, interest) => {
                self.store.set_interest(conversation, interest)?;
                self.show_conversation(conversation)?;
            }
            Command::Clear(conversation) => self.clear(conversation)?,
            Command::SetKeep(conversation, keep) => {
                self.store.set_own_keep(conversation, keep)?;
                self.inspect(conversation)?;
                self.tidy_soon();
            }
            Command::Propose(conversation, rule) => {
                self.write(conversation, Body::Proposed { rule })?;
            }
            Command::Vote {
                conversation,
                proposal: target,
                agrees,
            } => {
                self.write(conversation, Body::Voted { target, agrees })?;
            }
            Command::Inspect(conversation) => self.inspect(conversation)?,
            Command::Audit(conversation) => self.audit(conversation),
            Command::LoadVersions(message) => {
                let versions = self.store.versions(message)?;
                self.emit(Event::Versions(message, versions));
            }
            Command::LoadOrigin(message) => {
                if let Some(origin) = self.store.origin(message)? {
                    self.emit(Event::Origin(Box::new(origin)));
                }
            }
            Command::Measure => self.measure()?,
            Command::Typing(conversation) => {
                if self.settings.chat.typing_notices {
                    self.tell_members(conversation, &Control::Typing(conversation))?;
                }
            }
            Command::JoinVoice(conversation) => self.join_voice(conversation)?,
            Command::LeaveVoice => {
                let outcomes = self.voices.leave();
                self.follow(outcomes)?;
            }
            Command::Decline(peer) => {
                self.voices.decline(peer);
                if let Some(session) = self.sessions.get(&peer) {
                    let conversation = ConversationId::direct(self.me, peer);
                    session.link.send(&Control::Decline(conversation));
                }
            }
            Command::Mute(is_muted) => {
                let outcomes = self.voices.mute(is_muted);
                self.follow(outcomes)?;
            }
            Command::Deafen(is_deafened) => {
                let outcomes = self.voices.deafen(is_deafened);
                self.follow(outcomes)?;
            }
            Command::PressToTalk(is_held) => self.voices.audio().press(is_held),
            Command::TryMicrophone(is_trying) => self.voices.audio().test(is_trying),
            Command::Fit(machines) => {
                self.voices.audio().fit(machines.open().unwrap_or_default());
            }
            Command::Dub(recordings) => self.voices.audio().dub(recordings),
            Command::Chime(sound) => self.voices.audio().play(sound),
            Command::Catalogue(list) => self.keep_catalogue(list),
            Command::ListDevices => self.voices.audio().list(),
            Command::StartShow(target) => {
                self.start_show(target)?;
                if self.theatre.own().is_some() {
                    self.voices.click(Sound::Share);
                }
            }
            Command::EndShow => {
                if self.theatre.own().is_some() {
                    self.voices.click(Sound::Unshare);
                }
                self.end_show()?;
            }
            Command::WatchShow(peer, room) => {
                let hears = self.person(peer).preferences.show() > 0.0;
                if let Some(session) = self.sessions.get(&peer)
                    && self.voices.is_with(peer)
                {
                    let is_understood = session.knows_glances();
                    let repairs = session.knows_pieces();
                    self.theatre
                        .watch(&session.link, room, hears, is_understood, repairs);
                    self.plan_rehearsal();
                }
            }
            Command::LeaveShow(peer) => {
                let link = self.sessions.get(&peer).map(|session| &session.link);
                self.theatre.look_away(peer, link);
            }
            Command::TakeAlong { password, to } => self.take_along(password, to),
            Command::Quit => {}
        }
        Ok(())
    }

    /// Packs everything that the user needs on another computer.
    fn take_along(&self, password: Password, to: PathBuf) {
        let packing = Packing {
            identity: self.identity.as_pkcs8().to_vec(),
            settings: self.settings.to_toml(),
            history: self.paths.history(),
            plugins: self.paths.plugins(),
            password,
            to,
        };
        let reports = self.depot.reports();
        tokio::task::spawn_blocking(move || {
            let packed = luggage::pack(&packing).map(drop);
            let packed = packed.map_err(FileTrouble::from);
            // The actor may be gone already.
            drop(reports.send(Report::TakenAlong(packing.to, packed)));
        });
    }

    fn configure(&mut self, settings: Settings) -> Result<(), StoreError> {
        let before = std::mem::replace(&mut self.settings, settings);
        if before == self.settings {
            return Ok(());
        }
        self.unsaved = Some(Instant::now() + SAVE_AFTER);
        if before.profile != self.settings.profile {
            self.tell_everybody(&Control::Profile(self.profile()));
            self.tell_name()?;
        }
        if before.appearance.wire != self.settings.appearance.wire {
            self.show_tint(None);
        }
        if before.network != self.settings.network {
            self.theatre.set_limit(self.settings.network.to_limit());
            self.mesh
                .set_bridge_limit(self.settings.network.to_bridge_limit());
            self.review_bridges();
            // This looks at the clocks as well.
            self.update_mesh()?;
        }
        if before.files != self.settings.files {
            self.depot.configure(&self.settings.files);
            self.tidy_soon();
        }
        if before.storage != self.settings.storage {
            self.store.set_wishes(self.settings.storage.to_wishes());
            self.tidy_soon();
        }
        if before.voice != self.settings.voice {
            self.voices.configure(&self.settings.voice);
            let keeps_noise = self.settings.voice.noise == Noise::Kept;
            if keeps_noise != (before.voice.noise == Noise::Kept) {
                self.voices.click(if keeps_noise {
                    Sound::Noisy
                } else {
                    Sound::Quiet
                });
            }
        }
        if before.show != self.settings.show {
            self.theatre.set_fidelity(self.settings.show.to_video());
            self.theatre.set_pausing(self.settings.show.pause_unseen);
            self.theatre.set_helping(self.settings.show.hand_on);
            for session in self.sessions.values() {
                self.theatre.glance(&session.link);
            }
            let sound = self.settings.show.to_sound();
            if let Some(show) = self.theatre.set_sound(sound) {
                self.tell_members(show.conversation, &Control::Show(Some(show)))?;
            }
            let style = self.settings.show.style;
            if let Some(own) = self.theatre.own().filter(|_| before.show.style != style) {
                let show = own.id;
                self.tell_members(own.conversation, &Control::Style { show, style })?;
            }
        }
        Ok(())
    }

    fn load(&mut self, conversation: ConversationId, part: Part) -> Result<(), StoreError> {
        let entries = match part {
            Part::Newest => self.store.timeline(conversation, None, PAGE)?,
            Part::Before(time) => self.store.timeline(conversation, Some(time), PAGE)?,
            Part::After(time) => self.store.newer(conversation, time, PAGE)?,
            Part::Around(time) => {
                let just_after = Timestamp::from_raw(time.as_raw().saturating_add(1));
                let store = &self.store;
                let mut entries = store.timeline(conversation, Some(just_after), PAGE / 2)?;
                entries.extend(store.newer(conversation, time, PAGE / 2)?);
                entries
            }
            Part::Between(first, last) => {
                let just_before = Timestamp::from_raw(first.as_raw().saturating_sub(1));
                let mut entries = self.store.newer(conversation, just_before, SPAN)?;
                entries.retain(|entry| entry.place <= last);
                entries
            }
        };
        let (older, newer) = match (entries.first(), entries.last()) {
            (Some(first), Some(last)) => {
                self.store.goes_on(conversation, first.place, last.place)?
            }
            _ => (false, false),
        };
        self.show_files_of(&entries)?;
        self.emit(Event::History {
            conversation,
            entries,
            part,
            older,
            newer,
        });
        Ok(())
    }

    fn save_settings(&mut self) {
        self.unsaved = None;
        let text = self.settings.to_toml();
        if let Err(error) = write_atomically(&self.paths.settings(), text.as_bytes()) {
            tracing::error!(%error, "the settings could not be stored");
            self.emit(Event::Notice(Notice::SettingsFailed(error.to_string())));
        }
    }

    /// Something has changed about whom the user has something to do with.
    fn update_mesh(&mut self) -> Result<(), StoreError> {
        let choices = self
            .people
            .values()
            .map(|person| (person.id, &person.preferences));
        self.mesh
            .configure(configuration(&self.settings, &self.store, choices)?);
        self.settle_clock()
    }

    /// Writes an operation by the user and hands it to everybody concerned. Returns the entry
    /// that has come of it.
    fn write(
        &mut self,
        conversation: ConversationId,
        body: Body,
    ) -> Result<Option<OpId>, StoreError> {
        let before = self.members(conversation)?;
        let (op, change) = self.store.append(&self.identity, conversation, body)?;
        let entry = change.entry;
        self.publish(&op.signed().clone(), change, &before)?;
        // Whoever has just come into a group holds nothing of it yet. That can also be because
        // of a vote.
        let mut new = self.members(conversation)?;
        new.retain(|member| !before.contains(member));
        if !new.is_empty() {
            for peer in new {
                self.compare(peer, &[conversation])?;
            }
            self.update_mesh()?;
        }
        Ok(entry)
    }

    fn publish(
        &mut self,
        op: &SignedOp,
        change: Change,
        before: &[PeerId],
    ) -> Result<(), StoreError> {
        let frame = frame::encode(&Control::Ops {
            ops: vec![op.clone()],
            more: false,
        });
        let mut audience: HashSet<PeerId> = before.iter().copied().collect();
        audience.extend(self.members(change.conversation)?);
        for peer in audience {
            if let Some(session) = self.sessions.get(&peer) {
                session.link.send_encoded(frame.clone());
            }
        }
        let conversation = change.conversation;
        let mut touched = Touched::default();
        touched.note(change);
        self.show_touched(conversation, touched)
    }

    fn mark_read(
        &mut self,
        conversation: ConversationId,
        up_to: Timestamp,
    ) -> Result<(), StoreError> {
        self.store.mark_read(conversation, up_to)?;
        self.show_conversation(conversation)?;
        if self.settings.chat.read_receipts {
            self.tell_members(
                conversation,
                &Control::Seen {
                    conversation,
                    up_to,
                },
            )?;
        }
        Ok(())
    }

    // --- Voices ---------------------------------------------------------------

    fn join_voice(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let Some(known) = self.store.conversation(conversation)?.filter(|c| c.joined) else {
            return Err(StoreError::NotMember);
        };
        if !self.may(conversation, self.me, Right::Join)? {
            return Err(StoreError::NotAllowed(Refusal::Lacks(Right::Join)));
        }
        let partner = match known.kind {
            // Version 1.0.0 let users write to themselves, and what they wrote is still there.
            Kind::Direct(peer) if peer == self.me => return Ok(()),
            Kind::Direct(peer) => Some(peer),
            Kind::Group { .. } => None,
        };
        if let Some(peer) = partner
            && let Some(version) = self.people.get(&peer).and_then(|p| p.version.as_deref())
            && version.starts_with("0.1.")
        {
            self.emit(Event::Notice(Notice::NoVoice(peer)));
            return Ok(());
        }
        let sessions = &self.sessions;
        let link = |peer| Some(sessions.get(&peer)?.link.clone());
        let outcomes = self.voices.join(conversation, partner, &link);
        self.look = Some(Instant::now() + LOOK_EVERY);
        self.follow(outcomes)
    }

    /// Does what follows from something that happened to voices.
    fn follow(&mut self, outcomes: Vec<Outcome>) -> Result<(), StoreError> {
        self.standing.hurry();
        for outcome in outcomes {
            match outcome {
                Outcome::Tell(conversation) => {
                    let own = self.voices.participation();
                    let own = own.filter(|own| own.conversation == conversation);
                    self.tell_members(conversation, &Control::Voice(own))?;
                }
                Outcome::Called(conversation, seconds) => {
                    match self.write(conversation, Body::Called { seconds }) {
                        // Whoever was removed from a group leaves its voice, but writes nothing.
                        Err(StoreError::NotAllowed(_) | StoreError::NotMember) => {}
                        other => drop(other?),
                    }
                }
            }
        }
        let own = self.voices.participation();
        if own.is_none() {
            self.look = None;
        }
        // What the user shows belongs to a voice, and so does what they watch.
        let place = own.map(|own| own.conversation);
        if self
            .theatre
            .own()
            .is_some_and(|show| place != Some(show.conversation))
        {
            self.end_show()?;
        }
        self.leave_shows();
        Ok(())
    }

    /// Somebody joined or left a voice, or changed how they take part.
    fn move_voice(
        &mut self,
        link: &Link,
        participation: Option<Participation>,
    ) -> Result<(), StoreError> {
        let peer = link.peer();
        if let Some(session) = self.sessions.get_mut(&peer) {
            session.voice = participation;
        }
        let mut allowed = None;
        if let Some(participation) = participation {
            let is_shared = self.shares(participation.conversation, peer, Right::Join)?;
            allowed = is_shared.then_some(participation);
        }
        let is_quiet = self.presence.availability == Availability::Busy
            || self
                .store
                .conversation(ConversationId::direct(self.me, peer))?
                .is_some_and(|conversation| conversation.interest == Interest::Nothing);
        let outcomes = self.voices.moved(link, allowed, is_quiet);
        if !self.voices.is_with(peer)
            && let Some(session) = self.sessions.get_mut(&peer)
        {
            // Nobody gets a picture without asking for it, not even if they come back.
            session.watching = None;
        }
        self.settle_seat(peer)?;
        self.follow(outcomes)
    }

    /// The members of a conversation may have changed. Whoever is gone leaves its
    /// voice as well, and whoever is new learns who is there.
    fn check_voice(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let is_here = |participation: &Participation| participation.conversation == conversation;
        if let Some(own) = self.voices.participation().filter(is_here) {
            if self.store.access(conversation, self.me)? == Access::Full {
                self.tell_members(conversation, &Control::Voice(Some(own)))?;
                for message in self.poster() {
                    self.tell_members(conversation, &message)?;
                }
            } else {
                let outcomes = self.voices.leave();
                self.follow(outcomes)?;
            }
        }
        let others: Vec<_> = self
            .sessions
            .values()
            .filter_map(|session| Some((session.link.clone(), session.voice.filter(is_here)?)))
            .collect();
        for (link, participation) in others {
            self.move_voice(&link, Some(participation))?;
        }
        let shows: Vec<_> = self
            .sessions
            .values()
            .filter_map(|session| Some((session.link.clone(), session.show?)))
            .filter(|(_, show)| show.conversation == conversation)
            .collect();
        for (link, show) in shows {
            self.hear_show(&link, Some(show))?;
        }
        Ok(())
    }

    // --- Shows ----------------------------------------------------------------

    fn start_show(&mut self, target: Target) -> Result<(), StoreError> {
        let Some(own) = self.voices.participation() else {
            return Ok(());
        };
        if !self.may(own.conversation, self.me, Right::Show)? {
            return Err(StoreError::NotAllowed(Refusal::Lacks(Right::Show)));
        }
        self.end_show()?;
        let subject = match &target {
            Target::Window(_) => Subject::Window,
            Target::Chosen(choice) if choice.is_window() => Subject::Window,
            _ => Subject::Screen,
        };
        let since = self.clock.now();
        let show = Show {
            id: since.as_millis() as u32,
            conversation: own.conversation,
            since,
            subject,
            has_sound: false,
        };
        let fidelity = self.settings.show.to_video();
        if let Err(error) = self.theatre.start(show, target, fidelity) {
            let error = VideoError::Broken(error.to_string());
            self.emit(Event::Notice(Notice::ShowFailed(error)));
        }
        for message in self.poster() {
            self.tell_members(own.conversation, &message)?;
        }
        Ok(())
    }

    /// What others have to know about the show of the user, if there is one.
    fn poster(&self) -> impl Iterator<Item = Control> + use<> {
        let style = self.settings.show.style;
        self.theatre
            .own()
            .into_iter()
            .flat_map(move |own| {
                let show = own.id;
                // Without this message, it is up to them.
                let wish = (style != Style::default()).then_some(Control::Style { show, style });
                [Control::Show(Some(own))].into_iter().chain(wish)
            })
            .chain(self.theatre.list())
    }

    fn end_show(&mut self) -> Result<(), StoreError> {
        let Some(show) = self.theatre.own() else {
            return Ok(());
        };
        self.theatre.end();
        self.plan_rehearsal();
        self.tell_members(show.conversation, &Control::Show(None))
    }

    /// What the user shows cannot go on.
    fn fail_show(&mut self, show: u32, error: VideoError) -> Result<(), StoreError> {
        if self.theatre.own().is_some_and(|own| own.id == show) {
            self.emit(Event::Notice(Notice::ShowFailed(error)));
            self.voices.click(Sound::Unshare);
            self.end_show()?;
        }
        Ok(())
    }

    /// What the user shows goes on without its sound.
    fn silence_show(&mut self, show: u32, trouble: Trouble) -> Result<(), StoreError> {
        if let Some(show) = self.theatre.silence(show) {
            self.emit(Event::Notice(Notice::ShowSilent(trouble)));
            self.tell_members(show.conversation, &Control::Show(Some(show)))?;
        }
        Ok(())
    }

    /// Somebody shows something, or nothing any more.
    fn hear_show(&mut self, link: &Link, show: Option<Show>) -> Result<(), StoreError> {
        let peer = link.peer();
        if let Some(session) = self.sessions.get_mut(&peer) {
            let before = std::mem::replace(&mut session.show, show);
            if before.is_none() && show.is_some() && self.voices.is_with(peer) {
                self.voices.audio().play(Sound::Share);
            }
        }
        // Even if it is the same show, they may have forgotten who watches it.
        if let Some(session) = self.sessions.get_mut(&peer) {
            session.heard = None;
        }
        self.settle_show(peer)?;
        if self
            .sessions
            .get(&peer)
            .is_some_and(|session| session.heard.is_none())
        {
            self.theatre.hear(link, None);
        }
        Ok(())
    }

    /// Stops watching everybody who is not in the voice of the user any more.
    fn leave_shows(&self) {
        for peer in self.theatre.watched() {
            if !self.voices.is_with(peer) {
                let link = self.sessions.get(&peer).map(|session| &session.link);
                self.theatre.look_away(peer, link);
            }
        }
    }

    /// Files hold back for what people show. Does that whenever there is something new.
    fn make_room(&mut self) {
        let gently = self.theatre.needs_room();
        if std::mem::replace(&mut self.gently, gently) == gently {
            return;
        }
        self.depot.ask_gently(gently);
        for session in self.sessions.values() {
            session.link.set_gently(gently || session.gently);
        }
    }

    // --- The network ----------------------------------------------------------

    fn arrive(&mut self, arrival: Arrival) -> Result<(), StoreError> {
        self.watch_clock()?;
        match arrival {
            Arrival::Up(link) => self.greet(link),
            Arrival::Down { peer, farewell } => {
                let session = self.sessions.remove(&peer);
                self.lose_bridges(peer, farewell);
                self.lose_source(peer)?;
                self.depot.lose(peer);
                self.depot.hurry();
                self.clocks.lose(peer);
                self.settle_clock()?;
                self.standing.hurry();
                if session.is_some_and(|session| session.is_greeted()) {
                    self.voices.lose(peer);
                    self.theatre.lose(peer);
                    self.note_seen(peer);
                    self.remember(peer)?;
                    let person = self.person(peer);
                    person.connection = None;
                    person.ahead = None;
                    self.show_person(peer);
                }
                Ok(())
            }
            Arrival::Message { link, message } => self.receive(&link, message),
            Arrival::Networks(networks) => {
                self.emit(Event::Networks(networks));
                Ok(())
            }
            Arrival::Twin(address) => {
                // Whoever has never moved can hardly have forgotten another computer.
                if self.store.is_shared() && self.twins.insert(address.ip()) {
                    self.emit(Event::Notice(Notice::Twin(address.ip())));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn profile(&self) -> Profile {
        let own = &self.settings.profile;
        Profile {
            name: own.name.clone(),
            about: own.about.clone(),
            avatar: None,
        }
        .sanitized()
    }

    /// Introduces the user on a new connection.
    fn greet(&mut self, link: Link) -> Result<(), StoreError> {
        let peer = link.peer();
        link.send(&Control::Hello(Hello {
            version: self.version.to_owned(),
            profile: self.profile(),
            presence: self.presence.clone(),
            discoverable: self.settings.network.visible,
        }));
        link.send(&self.clocks.own());
        self.voices.listen(link.clone(), self.theatre.ear(peer));
        self.theatre.listen(link.clone());
        self.depot.listen(link.clone());
        if let Some(own) = self.voices.participation()
            && self.store.access(own.conversation, peer)? == Access::Full
        {
            link.send(&Control::Voice(Some(own)));
            for message in self.poster() {
                link.send(&message);
            }
        }
        self.greet_with_hand(&link)?;
        let session = Session {
            link,
            version: None,
            discoverable: false,
            asked: HashMap::new(),
            told: HashMap::new(),
            searched: HashSet::new(),
            voice: None,
            show: None,
            heard: None,
            watching: None,
            seated: None,
            hand: None,
            gently: false,
            catalogue: catalogue::Talk::default(),
            known: Vec::new(),
        };
        session.link.set_gently(self.gently);
        if self.sessions.insert(peer, session).is_some() {
            // They have started again. Whether they still take part in a voice is
            // for them to say.
            self.voices.lose(peer);
            self.theatre.lose(peer);
            self.depot.lose(peer);
            self.lose_source(peer)?;
        }
        Ok(())
    }

    fn receive(&mut self, link: &Link, message: Control) -> Result<(), StoreError> {
        let peer = link.peer();
        match message {
            Control::Hello(hello) => self.meet(link, hello)?,
            Control::Profile(profile) => {
                self.person(peer).profile = profile.sanitized();
                self.remember(peer)?;
                self.show_person(peer);
            }
            Control::Presence(presence) => {
                // Others could see them until now.
                self.note_seen(peer);
                self.person(peer).presence = presence.sanitized();
                self.remember(peer)?;
                self.show_person(peer);
            }
            Control::Tint(number) => self.hear_tint(peer, number)?,
            Control::Sync { holdings, reply } => self.answer(link, &holdings, reply)?,
            Control::Ops { ops, more } => self.take(link, ops, more)?,
            Control::States(states) => self.hear_states(link, states)?,
            Control::Fetch {
                conversation,
                stretches,
            } => self.hand_over(link, conversation, &stretches)?,
            Control::Pieces {
                conversation,
                pieces,
                is_last,
            } => self.take_pieces(link, conversation, pieces, is_last)?,
            Control::Seek(list) => self.hear_seek(link, list)?,
            Control::Holds { of, parts } => self.hear_holds(link, of, parts)?,
            Control::Ask(of) => self.hear_ask(link, of)?,
            Control::Allow { of, peers } => self.hear_allow(link, of, peers)?,
            Control::Time { now, is_proven } => {
                if self.sessions.get(&peer).is_some_and(Session::is_greeted) {
                    self.clocks.hear(peer, now, is_proven);
                    self.settle_clock()?;
                }
            }
            Control::Typing(conversation) => {
                if self.store.access(conversation, peer)? == Access::Full {
                    self.emit(Event::Typing(conversation, peer));
                }
            }
            Control::Seen {
                conversation,
                up_to,
            } => {
                if self.store.access(conversation, peer)? == Access::Full {
                    self.emit(Event::Seen(conversation, peer, up_to));
                }
            }
            Control::Voice(participation) => self.move_voice(link, participation)?,
            Control::Decline(conversation) => {
                let outcomes = self.voices.declined(peer, conversation);
                if !outcomes.is_empty() {
                    self.emit(Event::Notice(Notice::Declined(peer)));
                }
                self.follow(outcomes)?;
            }
            Control::Show(show) => self.hear_show(link, show)?,
            Control::Watch(watching) => {
                if let Some(session) = self.sessions.get_mut(&peer) {
                    session.watching = watching;
                }
                self.settle_seat(peer)?;
            }
            Control::Hand(hand) => self.hear_hand(peer, hand)?,
            Control::Lower {
                conversation,
                peer: about,
            } => self.hear_lower(peer, conversation, about)?,
            Control::Refresh(show) => self.theatre.refresh(peer, show),
            Control::Circle(circle) => {
                self.theatre.gather(peer, circle, &self.companions());
                self.plan_rehearsal();
            }
            Control::Repair { show, layer, have } => self.theatre.repair(peer, show, layer, &have),
            Control::Help(help) => self.theatre.hear_help(peer, &help),
            Control::Miss {
                show,
                picture,
                pieces,
            } => self.theatre.miss(peer, show, picture, pieces),
            Control::Style { show, style } => self.theatre.wish(peer, show, style),
            Control::Watchers { show, peers } => self.theatre.note_watchers(peer, show, peers),
            Control::Catalogue(said) => self.hear_catalogue(link, said),
            Control::Known(known) => self.hear_known(link, known)?,
            Control::Names(plates) => self.hear_names(link, plates)?,
            Control::Bridge(about, word) => self.hear_bridge(link, about, word)?,
            Control::Patience { show, wait } => self.theatre.set_patience(peer, show, wait),
            Control::Contacts(contacts) => {
                for contact in contacts.into_iter().take(MAX_CONTACTS) {
                    self.mesh.learn(contact.peer, contact.address);
                    self.note_introduction(peer, contact.peer);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Somebody introduced themselves; they count as connected from now on, and logs can be
    /// compared.
    fn meet(&mut self, link: &Link, hello: Hello) -> Result<(), StoreError> {
        let peer = link.peer();
        let Some(session) = self.sessions.get_mut(&peer) else {
            return Ok(());
        };
        session.version = Some(version_of(&hello.version));
        session.discoverable = hello.discoverable;
        let person = self.person(peer);
        person.profile = hello.profile.sanitized();
        person.presence = hello.presence.sanitized();
        person.version = Some(lanlah_wire::control::clean(&hello.version, 32));
        let now = std::time::Instant::now();
        person.connection = Some(Connection {
            address: link.address(),
            kind: link.kind(),
            through: link.through(),
            since: now.checked_sub(link.age()).unwrap_or(now),
            record: link.record(),
        });
        self.note_seen(peer);
        self.remember(peer)?;
        self.show_person(peer);
        self.show_tint(Some(peer));
        self.introduce(peer);
        if link.through().is_none() {
            self.end_detours(peer);
        }
        self.offer_bridges(peer)?;
        let shared = self.store.shared_with(peer)?;
        self.compare(peer, &shared)?;
        self.compare_names(peer)?;
        self.greet_with_files(peer)?;
        self.greet_with_catalogue(peer);

        if self.settings.chat.read_receipts {
            for id in self.store.shared_with(peer)? {
                let read = self.store.conversation(id)?.map(|c| c.read_up_to);
                if let Some(up_to) = read.filter(|time| *time > Timestamp::default()) {
                    link.send(&Control::Seen {
                        conversation: id,
                        up_to,
                    });
                }
            }
        }
        Ok(())
    }

    /// Somebody has said which colour their line has.
    fn hear_tint(&mut self, peer: PeerId, number: u8) -> Result<(), StoreError> {
        let wire = Wire::from_number(number);
        // Nobody makes others write the same thing again and again.
        if self.person(peer).wire != wire {
            self.person(peer).wire = wire;
            self.store.save_tint(peer, number)?;
            self.show_person(peer);
        }
        Ok(())
    }

    /// Tells somebody, or everybody, which colour the line of the user has.
    fn show_tint(&self, only: Option<PeerId>) {
        let message = Control::Tint(self.settings.appearance.wire.number());
        let sessions = self.sessions.values().filter(|session| {
            let is_meant = only.is_none_or(|only| session.link.peer() == only);
            is_meant && session.is_greeted() && session.knows_tints()
        });
        for session in sessions {
            session.link.send(&message);
        }
    }

    /// Tells a newcomer and everybody on the same kind of network about each
    /// other. This completes the mesh where calls cannot be broadcast.
    fn introduce(&self, newcomer: PeerId) {
        let session = self.sessions.get(&newcomer);
        // Where somebody is found who is reached through somebody else means nothing to others.
        let Some(session) = session.filter(|session| session.link.through().is_none()) else {
            return;
        };
        let contact = |link: &Link| Contact {
            peer: link.peer(),
            address: link.address(),
        };
        let others: Vec<&Session> = self
            .sessions
            .values()
            .filter(|other| {
                other.is_greeted() && other.link.peer() != newcomer && other.is_near(session)
            })
            .collect();
        if session.discoverable {
            let message = Control::Contacts(vec![contact(&session.link)]);
            for other in &others {
                other.link.send(&message);
            }
        }
        let known: Vec<Contact> = others
            .iter()
            .filter(|other| other.discoverable)
            .map(|other| contact(&other.link))
            .collect();
        if !known.is_empty() {
            session.link.send(&Control::Contacts(known));
        }
    }

    /// The connections to everybody in the same voice.
    fn companions(&self) -> Vec<Link> {
        let sessions = self.sessions.values();
        let with = sessions.filter(|session| self.voices.is_with(session.link.peer()));
        with.map(|session| session.link.clone()).collect()
    }

    /// Plans the next look at the viewers, if there are any, or if the user hands something on.
    fn plan_rehearsal(&mut self) {
        let next = self.theatre.pause().map(|pause| Instant::now() + pause);
        // Nothing is put off by planning again.
        self.rehearsal = next.map(|next| self.rehearsal.map_or(next, |due| due.min(next)));
    }

    // --- Timers ---------------------------------------------------------------

    fn tick(&mut self) -> Result<(), StoreError> {
        let now = Instant::now();
        self.watch_clock()?;
        if self.unsaved.is_some_and(|due| due <= now) {
            self.save_settings();
        }
        if self.look.is_some_and(|due| due <= now) {
            self.look = Some(now + LOOK_EVERY);
            self.theatre.look();
            self.voices.look(&self.theatre);
        }
        if self.rehearsal.take_if(|due| *due <= now).is_some() {
            let companions = self.companions();
            // Whoever gets the word now has an answer soon, and nobody should be late for that.
            self.speakers_to_be()
                .for_each(|peer| self.voices.expect(peer));
            let is_talked = |but| self.voices.is_talked(but, SILENCE);
            self.theatre.rehearse(&companions, is_talked);
            if let Some((conversation, news)) = self.theatre.news() {
                self.tell_members(conversation, &news)?;
            }
            self.plan_rehearsal();
        }
        if self.tidy <= now {
            self.tidy()?;
        }
        self.check_backlog(now)?;
        self.tick_files(now)?;
        if self.voices.wake().is_some_and(|due| due <= now) {
            let (outcomes, silent) = self.voices.tick();
            if let Some(peer) = silent {
                self.emit(Event::Notice(Notice::NoAnswer(peer)));
            }
            self.follow(outcomes)?;
        }
        let due: Vec<ConversationId> = self
            .gossip
            .iter()
            .filter(|(_, due)| **due <= now)
            .map(|(id, _)| *id)
            .collect();
        self.take_offers(now)?;
        for conversation in due {
            self.gossip.remove(&conversation);
            for member in self.members(conversation)? {
                self.compare(member, &[conversation])?;
            }
        }
        Ok(())
    }

    // --- State ----------------------------------------------------------------

    fn person(&mut self, id: PeerId) -> &mut Person {
        self.people
            .entry(id)
            .or_insert_with(|| Person::stranger(id))
    }

    /// Writes down that somebody can be seen right now. Whoever appears offline does not want anybody
    /// to know when they are here.
    fn note_seen(&mut self, peer: PeerId) {
        let now = self.clock.now();
        let person = self.person(peer);
        let is_hidden = person.presence.availability == Availability::Hidden;
        // Everybody who is known has such a time.
        if !is_hidden || person.last_seen == Timestamp::default() {
            person.last_seen = now;
        }
    }

    fn clear(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        self.store.clear(conversation)?;
        self.tidy = Instant::now();
        self.show_conversation(conversation)?;
        self.emit(Event::Reload(conversation));
        Ok(())
    }

    /// Removes somebody who cannot be seen, and everything that only has to do with them.
    fn forget(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let is_listed =
            |person: &Person| person.availability().is_none() && !person.preferences.blocked;
        if !self.people.get(&peer).is_some_and(is_listed) {
            return Ok(());
        }
        self.clear(ConversationId::direct(self.me, peer))?;
        let mut choices = PeerPreferences::default();
        self.voices.set_volume(peer, &choices);
        self.theatre.choose(peer, choices.show_style);
        // Whoever only appears to be away is still connected. Nobody has to hear of that.
        if !self.sessions.contains_key(&peer) && self.store.forget_peer(peer)? {
            self.people.remove(&peer);
            self.mesh.forget(peer);
            self.emit(Event::Forgotten(peer));
        } else {
            choices.removed = true;
            self.store.save_preferences(peer, &choices)?;
            self.person(peer).preferences = choices;
            self.show_person(peer);
        }
        self.update_mesh()
    }

    /// Stores how somebody looks and where they were reached.
    fn remember(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let Some(person) = self.people.get_mut(&peer) else {
            return Ok(());
        };
        if person.preferences.removed && person.availability().is_some() {
            person.preferences.removed = false;
            self.store.save_preferences(peer, &person.preferences)?;
        }
        let direct = |known: &&Connection| known.through.is_none();
        let known = person.connection.as_ref().filter(direct);
        let address = known.map(|known| known.address);
        let seen = person.last_seen;
        self.store.save_peer(peer, &person.profile, address, seen)
    }

    fn members(&self, conversation: ConversationId) -> Result<Vec<PeerId>, StoreError> {
        let conversation = self.store.conversation(conversation)?;
        Ok(conversation.map_or_default(|c| c.members))
    }

    fn tell_everybody(&self, message: &Control) {
        let frame = frame::encode(message);
        for session in self.sessions.values() {
            session.link.send_encoded(frame.clone());
        }
    }

    fn tell_members(&self, id: ConversationId, message: &Control) -> Result<(), StoreError> {
        let frame = frame::encode(message);
        for member in self.members(id)? {
            if let Some(session) = self.sessions.get(&member) {
                session.link.send_encoded(frame.clone());
            }
        }
        Ok(())
    }

    fn show_person(&self, peer: PeerId) {
        if let Some(person) = self.people.get(&peer) {
            self.emit(Event::Person(Box::new(person.clone())));
        }
    }

    fn show_conversation(&self, id: ConversationId) -> Result<(), StoreError> {
        if self.store.access(id, self.me)? != Access::Nothing
            && let Some(conversation) = self.store.conversation(id)?
        {
            self.emit(Event::Conversation(Box::new(conversation)));
        }
        Ok(())
    }

    fn show_touched(&mut self, id: ConversationId, touched: Touched) -> Result<(), StoreError> {
        self.show_conversation(id)?;
        if touched.membership {
            // Somebody who proposes something alone has decided it already.
            self.tidy_soon();
            self.standing.hurry();
            self.check_voice(id)?;
            for member in self.members(id)? {
                self.compare_names(member)?;
                self.offer_bridges(member)?;
                self.wake_offers(member);
            }
        }
        if touched.has_shifted {
            self.look_for_lost(id)?;
        }
        if touched.has_lost_files {
            self.drop_orphans()?;
        }
        self.consider(&touched.files)?;
        if touched.has_new_dates || touched.has_shifted {
            self.emit(Event::Reload(id));
        }
        if touched.added.len() > RELOAD {
            self.tidy_soon();
            self.emit(Event::Reload(id));
            return Ok(());
        }
        let load = |ids: Vec<OpId>| -> Result<Vec<Entry>, StoreError> {
            let entries = ids.into_iter().map(|id| self.store.entry(id));
            entries.filter_map(Result::transpose).collect()
        };
        let (added, changed) = (load(touched.added)?, load(touched.changed)?);
        let is_decided = |entry: &Entry| match &entry.content {
            lanlah_store::Content::Proposal(proposal) => {
                proposal.outcome != lanlah_store::Outcome::Open
            }
            _ => false,
        };
        if changed.iter().any(is_decided) {
            self.tidy_soon();
        }
        if !added.is_empty() || !changed.is_empty() {
            self.show_files_of(&added)?;
            self.emit(Event::Entries {
                conversation: id,
                added,
                changed,
            });
        }
        Ok(())
    }
}

impl Touched {
    const fn is_empty(&self) -> bool {
        let is_same = !self.membership && !self.has_new_dates && !self.has_shifted;
        is_same && self.added.is_empty() && self.changed.is_empty()
    }

    fn note(&mut self, change: Change) {
        self.membership |= change.conversation_changed;
        self.has_new_dates |= change.has_new_dates;
        self.has_shifted |= change.has_shifted;
        self.has_lost_files |= change.has_shifted;
        self.files.extend(change.revived);
        let Some(entry) = change.entry else {
            return;
        };
        if change.has_files && change.added {
            self.files.push(entry);
        }
        self.has_lost_files |= change.has_files && !change.added;
        if change.added {
            self.added.push(entry);
        } else if !self.added.contains(&entry) && !self.changed.contains(&entry) {
            self.changed.push(entry);
        }
    }
}

async fn sleep_until(wake: Option<Instant>) {
    match wake {
        Some(wake) => tokio::time::sleep_until(wake).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_told_apart() {
        for (text, version) in [
            ("0.4.0", (0, 4)),
            ("0.10.2", (0, 10)),
            ("1.0", (1, 0)),
            ("0.5.0-beta.1", (0, 5)),
            ("4", (4, 0)),
            ("", (0, 0)),
            ("abc", (0, 0)),
        ] {
            assert_eq!(version_of(text), version, "{text}");
        }
    }
}
