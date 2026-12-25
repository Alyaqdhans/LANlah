//! The single owner of all state.
//!
//! Commands, network events and timers are handled one after the other, so
//! nothing here needs a lock. Database calls take microseconds and happen right
//! here; everything that waits for the network runs elsewhere.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use lanlah_audio::Trouble;
use lanlah_net::{Config, Event as Arrival, Link, Mesh};
use lanlah_store::{Access, Change, Entry, Inserted, Kind, PeerPreferences, PeerRecord};
use lanlah_store::{Store, StoreError};
use lanlah_wire::control::{Availability, Contact, Control, Hello, Holdings, Participation};
use lanlah_wire::control::{Presence, Profile, Show, Subject};
use lanlah_wire::frame;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::identity::Identity;
use lanlah_wire::op::{Body, Message, SignedOp, Timestamp};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::settings::Settings;
use crate::shows::{Cue, REHEARSAL, Theatre};
use crate::voice::{Outcome, Switchboard};
use crate::{Command, Connection, Event, Notice, Part, Paths, Person, Ready};
use crate::{Target, VERSION, VideoError, files};

/// Entries loaded at a time.
const PAGE: usize = 60;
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
/// How often the quality of connections is reported.
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// People somebody may introduce at once.
const MAX_CONTACTS: usize = 256;

/// A connection that is up.
struct Session {
    link: Link,
    /// Whether they have introduced themselves.
    greeted: bool,
    /// Whether others may be told where to find them.
    discoverable: bool,
    /// When they were last asked about a conversation.
    asked: HashMap<ConversationId, Instant>,
    /// Where they say they take part, whether or not they may.
    voice: Option<Participation>,
    /// What they say they show, whether or not they may.
    show: Option<Show>,
}

/// Entries that changed while handling a batch of operations.
#[derive(Default)]
struct Touched {
    added: Vec<OpId>,
    changed: Vec<OpId>,
    membership: bool,
}

pub(crate) struct Actor {
    me: PeerId,
    identity: Identity,
    store: Store,
    settings: Settings,
    paths: Paths,
    mesh: Mesh,
    events: mpsc::UnboundedSender<Event>,
    people: HashMap<PeerId, Person>,
    sessions: HashMap<PeerId, Session>,
    presence: Presence,
    /// Conversations other members should be asked to compare, and when.
    gossip: HashMap<ConversationId, Instant>,
    unsaved: Option<Instant>,
    watch: Option<Instant>,
    voices: Switchboard,
    /// When the ways of voices are looked at next.
    look: Option<Instant>,
    theatre: Theatre,
    /// When the director looks at the viewers next.
    rehearsal: Option<Instant>,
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
        identity: Identity,
        store: Store,
        people: &[PeerRecord],
        settings: Settings,
        paths: Paths,
        mesh: Mesh,
        voices: Switchboard,
        theatre: Theatre,
        events: mpsc::UnboundedSender<Event>,
    ) -> Self {
        // Whoever was reachable last time probably still is.
        for person in people {
            if let Some(address) = person.address {
                mesh.learn(person.id, address);
            }
        }
        let people: HashMap<_, _> = people
            .iter()
            .map(|record| (record.id, Person::remembered(record)))
            .collect();
        for person in people.values() {
            voices.set_volume(person.id, &person.preferences);
        }
        Self {
            me: identity.peer(),
            identity,
            store,
            settings,
            paths,
            mesh,
            events,
            people,
            sessions: HashMap::new(),
            presence: Presence::default(),
            gossip: HashMap::new(),
            unsaved: None,
            watch: None,
            voices,
            look: None,
            theatre,
            rehearsal: None,
        }
    }

    pub(crate) async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        mut arrivals: mpsc::Receiver<Arrival>,
        mut cues: mpsc::UnboundedReceiver<Cue>,
    ) {
        let conversations = self.store.conversations();
        let conversations = self.check(conversations).unwrap_or_default();
        self.emit(Event::Ready(Box::new(Ready {
            me: self.me,
            port: self.mesh.port(),
            people: self.people.values().cloned().collect(),
            conversations,
        })));
        loop {
            let wake = self
                .gossip
                .values()
                .copied()
                .chain(self.unsaved)
                .chain(self.watch)
                .chain(self.look)
                .chain(self.rehearsal)
                .chain(self.voices.wake())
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
                },
                () = sleep_until(wake) => self.tick(),
            };
            self.check(result);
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
        self.mesh.quit().await;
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
                tracing::error!(%error, "something could not be stored or read");
                self.emit(Event::Notice(match error {
                    StoreError::NotMember => Notice::NotMember,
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
        match command {
            Command::Configure(settings) => self.configure(*settings)?,
            Command::SetPresence(presence) => {
                self.presence = presence.sanitized();
                self.tell_everybody(&Control::Presence(self.presence.clone()));
            }
            Command::SetPreferences(peer, preferences) => {
                self.store.save_preferences(peer, &preferences)?;
                self.voices.set_volume(peer, &preferences);
                if let Some(session) = self.sessions.get(&peer) {
                    self.theatre
                        .set_hearing(&session.link, preferences.show() > 0.0);
                }
                self.person(peer).preferences = preferences;
                self.show_person(peer);
                self.update_mesh()?;
            }
            Command::Introduce(peer, address) => self.mesh.learn(peer, address),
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
            } => {
                let created = self
                    .store
                    .create_group(&self.identity, name, emblem, members)?;
                let conversation = created.1.conversation;
                self.publish(&created.0.signed().clone(), created.1, &[])?;
                self.emit(Event::Opened(conversation));
                self.update_mesh()?;
            }
            Command::ChangeGroup {
                conversation,
                name,
                emblem,
            } => self.write(conversation, Body::GroupChanged { name, emblem })?,
            Command::AddMembers(conversation, peers) => {
                self.write(
                    conversation,
                    Body::MembersAdded {
                        peers: peers.clone(),
                    },
                )?;
                // They hold nothing of the group yet.
                for peer in peers {
                    self.compare(peer, &[conversation])?;
                }
                self.update_mesh()?;
            }
            Command::RemoveMember(conversation, peer) => {
                self.write(conversation, Body::MemberRemoved { peer })?;
            }
            Command::Post {
                conversation,
                text,
                reply_to,
            } => {
                let message = Message {
                    text: text.trim().to_owned(),
                    reply_to,
                    attachments: Vec::new(),
                };
                self.write(conversation, Body::Posted(message))?;
            }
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
            } => self.write(conversation, Body::Reacted { target, emoji, on })?,
            Command::Pin(conversation, target, on) => {
                self.write(conversation, Body::Pinned { target, on })?;
            }
            Command::Load(conversation, part) => self.load(conversation, part)?,
            Command::LoadPinned(conversation) => {
                let pinned = self.store.pinned(conversation)?;
                self.emit(Event::Pinned(conversation, pinned));
            }
            Command::Search(query, conversation) => {
                let entries = self.store.search(&query, conversation, MATCHES)?;
                self.emit(Event::Found {
                    query,
                    conversation,
                    entries,
                });
            }
            Command::MarkRead(conversation, up_to) => self.mark_read(conversation, up_to)?,
            Command::SetMuted(conversation, muted) => {
                self.store.set_muted(conversation, muted)?;
                self.show_conversation(conversation)?;
            }
            Command::Clear(conversation) => {
                self.store.clear(conversation)?;
                self.show_conversation(conversation)?;
                self.emit(Event::Reload(conversation));
            }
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
            Command::ListDevices => self.voices.audio().list(),
            Command::StartShow(target) => self.start_show(target)?,
            Command::EndShow => self.end_show()?,
            Command::WatchShow(peer, room) => {
                let hears = self.person(peer).preferences.show() > 0.0;
                if let Some(session) = self.sessions.get(&peer)
                    && self.voices.is_with(peer)
                {
                    self.theatre.watch(&session.link, room, hears);
                }
            }
            Command::LeaveShow(peer) => {
                let link = self.sessions.get(&peer).map(|session| &session.link);
                self.theatre.look_away(peer, link);
            }
            Command::Watch(on) => self.watch = on.then(Instant::now),
            Command::Quit => {}
        }
        Ok(())
    }

    fn configure(&mut self, settings: Settings) -> Result<(), StoreError> {
        let before = std::mem::replace(&mut self.settings, settings);
        if before == self.settings {
            return Ok(());
        }
        self.unsaved = Some(Instant::now() + SAVE_AFTER);
        if before.profile != self.settings.profile {
            self.tell_everybody(&Control::Profile(self.profile()));
        }
        if before.network != self.settings.network {
            self.update_mesh()?;
        }
        if before.voice != self.settings.voice {
            let voice = self.settings.voice.to_audio();
            self.voices.audio().configure(voice);
        }
        if before.show != self.settings.show {
            self.theatre.set_fidelity(self.settings.show.to_video());
            let sound = self.settings.show.to_sound();
            if let Some(show) = self.theatre.set_sound(sound) {
                self.tell_members(show.conversation, &Control::Show(Some(show)))?;
            }
        }
        Ok(())
    }

    fn load(&self, conversation: ConversationId, part: Part) -> Result<(), StoreError> {
        // One more than wanted tells whether there is more.
        let before = |time, limit| -> Result<_, StoreError> {
            let mut entries = self.store.timeline(conversation, time, limit + 1)?;
            let more = entries.len() > limit;
            if more {
                entries.remove(0);
            }
            Ok((entries, more))
        };
        let after = |time, limit| -> Result<_, StoreError> {
            let mut entries = self.store.newer(conversation, time, limit + 1)?;
            let more = entries.len() > limit;
            entries.truncate(limit);
            Ok((entries, more))
        };
        let (entries, older, newer) = match part {
            Part::Newest => {
                let (entries, older) = before(None, PAGE)?;
                (entries, older, false)
            }
            Part::Before(time) => {
                let (entries, older) = before(Some(time), PAGE)?;
                (entries, older, true)
            }
            Part::After(time) => {
                let (entries, newer) = after(time, PAGE)?;
                (entries, true, newer)
            }
            Part::Around(time) => {
                let just_after = Timestamp::from_raw(time.as_raw().saturating_add(1));
                let (mut entries, older) = before(Some(just_after), PAGE / 2)?;
                let (rest, newer) = after(time, PAGE / 2)?;
                entries.extend(rest);
                (entries, older, newer)
            }
        };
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
        if let Err(error) = files::write_atomically(&self.paths.settings(), text.as_bytes()) {
            tracing::error!(%error, "the settings could not be stored");
            self.emit(Event::Notice(Notice::SettingsFailed(error.to_string())));
        }
    }

    fn update_mesh(&self) -> Result<(), StoreError> {
        let choices = self
            .people
            .values()
            .map(|person| (person.id, &person.preferences));
        self.mesh
            .configure(configuration(&self.settings, &self.store, choices)?);
        Ok(())
    }

    /// Writes an operation by the user and hands it to everybody concerned.
    fn write(&mut self, conversation: ConversationId, body: Body) -> Result<(), StoreError> {
        let before = self.members(conversation)?;
        let (op, change) = self.store.append(&self.identity, conversation, body)?;
        self.publish(&op.signed().clone(), change, &before)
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
        let mut touched = Touched::default();
        touched.note(change);
        self.show_touched(change.conversation, touched)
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
        let partner = match known.kind {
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
        self.look = Some(Instant::now() + WATCH_EVERY);
        self.follow(outcomes)
    }

    /// Does what follows from something that happened to voices.
    fn follow(&mut self, outcomes: Vec<Outcome>) -> Result<(), StoreError> {
        for outcome in outcomes {
            match outcome {
                Outcome::Tell(conversation) => {
                    let own = self.voices.participation();
                    let own = own.filter(|own| own.conversation == conversation);
                    self.tell_members(conversation, &Control::Voice(own))?;
                }
                Outcome::Called(conversation, seconds) => {
                    self.write(conversation, Body::Called { seconds })?;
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
            let id = participation.conversation;
            let is_shared = self.store.access(id, peer)? == Access::Full
                && self.store.access(id, self.me)? == Access::Full;
            allowed = is_shared.then_some(participation);
        }
        let is_quiet = self.presence.availability == Availability::Busy
            || self
                .store
                .conversation(ConversationId::direct(self.me, peer))?
                .is_some_and(|conversation| conversation.muted);
        let outcomes = self.voices.moved(link, allowed, is_quiet);
        if !self.voices.is_with(peer) {
            self.theatre.seat(link, None);
        }
        self.follow(outcomes)
    }

    /// The members of a conversation may have changed. Whoever is gone leaves its
    /// voice as well, and whoever is new learns who is there.
    fn check_voice(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let is_here = |participation: &Participation| participation.conversation == conversation;
        if let Some(own) = self.voices.participation().filter(is_here) {
            if self.store.access(conversation, self.me)? == Access::Full {
                self.tell_members(conversation, &Control::Voice(Some(own)))?;
                if let Some(show) = self.theatre.own() {
                    self.tell_members(conversation, &Control::Show(Some(show)))?;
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
        self.end_show()?;
        let subject = match &target {
            Target::Window(_) => Subject::Window,
            Target::Chosen(choice) if choice.is_window() => Subject::Window,
            _ => Subject::Screen,
        };
        let since = Timestamp::now();
        let show = Show {
            id: since.as_millis() as u32,
            conversation: own.conversation,
            since,
            subject,
            has_sound: false,
        };
        let fidelity = self.settings.show.to_video();
        match self.theatre.start(show, target, fidelity) {
            Ok(show) => self.tell_members(own.conversation, &Control::Show(Some(show))),
            Err(error) => {
                let error = VideoError::Broken(error.to_string());
                self.emit(Event::Notice(Notice::ShowFailed(error)));
                Ok(())
            }
        }
    }

    fn end_show(&mut self) -> Result<(), StoreError> {
        let Some(show) = self.theatre.own() else {
            return Ok(());
        };
        self.theatre.end();
        self.rehearsal = None;
        self.tell_members(show.conversation, &Control::Show(None))
    }

    /// What the user shows cannot go on.
    fn fail_show(&mut self, show: u32, error: VideoError) -> Result<(), StoreError> {
        if self.theatre.own().is_some_and(|own| own.id == show) {
            self.emit(Event::Notice(Notice::ShowFailed(error)));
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
            session.show = show;
        }
        let mut allowed = None;
        if let Some(show) = show {
            let id = show.conversation;
            let is_shared = self.store.access(id, peer)? == Access::Full
                && self.store.access(id, self.me)? == Access::Full;
            allowed = is_shared.then_some(show);
        }
        self.theatre.hear(link, allowed);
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

    // --- The network ----------------------------------------------------------

    fn arrive(&mut self, arrival: Arrival) -> Result<(), StoreError> {
        match arrival {
            Arrival::Up(link) => self.greet(link),
            Arrival::Down { peer, .. } => {
                if self
                    .sessions
                    .remove(&peer)
                    .is_some_and(|session| session.greeted)
                {
                    self.voices.lose(peer);
                    self.theatre.lose(peer);
                    self.remember(peer)?;
                    let person = self.person(peer);
                    person.connection = None;
                    person.last_seen = Timestamp::now();
                    self.show_person(peer);
                }
                Ok(())
            }
            Arrival::Message { link, message } => self.receive(&link, message),
            Arrival::Networks(networks) => {
                self.emit(Event::Networks(networks));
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

    /// Introduces the user on a new connection and compares logs.
    fn greet(&mut self, link: Link) -> Result<(), StoreError> {
        let peer = link.peer();
        link.send(&Control::Hello(Hello {
            version: VERSION.to_owned(),
            profile: self.profile(),
            presence: self.presence.clone(),
            discoverable: self.settings.network.visible,
        }));
        self.voices.listen(link.clone(), self.theatre.ear(peer));
        self.theatre.listen(link.clone());
        if let Some(own) = self.voices.participation()
            && self.store.access(own.conversation, peer)? == Access::Full
        {
            link.send(&Control::Voice(Some(own)));
            if let Some(show) = self.theatre.own() {
                link.send(&Control::Show(Some(show)));
            }
        }
        let session = Session {
            link,
            greeted: false,
            discoverable: false,
            asked: HashMap::new(),
            voice: None,
            show: None,
        };
        if self.sessions.insert(peer, session).is_some() {
            // They have started again. Whether they still take part in a voice is
            // for them to say.
            self.voices.lose(peer);
            self.theatre.lose(peer);
        }
        let shared = self.store.shared_with(peer)?;
        self.compare(peer, &shared)
    }

    /// Asks somebody to compare logs.
    fn compare(&self, peer: PeerId, conversations: &[ConversationId]) -> Result<(), StoreError> {
        let Some(session) = self.sessions.get(&peer) else {
            return Ok(());
        };
        for part in conversations.chunks(COMPARED) {
            let holdings = part.iter().map(|id| self.store.holdings(*id));
            session.link.send(&Control::Sync {
                holdings: holdings.collect::<Result<_, _>>()?,
                reply: false,
            });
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
                self.person(peer).presence = presence.sanitized();
                self.show_person(peer);
            }
            Control::Sync { holdings, reply } => self.answer(link, &holdings, reply)?,
            Control::Ops { ops, more } => self.take(link, ops, more)?,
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
                self.theatre
                    .seat(link, watching.filter(|_| self.voices.is_with(peer)));
                self.rehearse();
            }
            Control::Refresh(show) => self.theatre.refresh(peer, show),
            Control::Contacts(contacts) => {
                for contact in contacts.into_iter().take(MAX_CONTACTS) {
                    self.mesh.learn(contact.peer, contact.address);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Somebody introduced themselves; they count as connected from now on.
    fn meet(&mut self, link: &Link, hello: Hello) -> Result<(), StoreError> {
        let peer = link.peer();
        let Some(session) = self.sessions.get_mut(&peer) else {
            return Ok(());
        };
        session.greeted = true;
        session.discoverable = hello.discoverable;
        let person = self.person(peer);
        person.profile = hello.profile.sanitized();
        person.presence = hello.presence.sanitized();
        person.version = Some(lanlah_wire::control::clean(&hello.version, 32));
        person.last_seen = Timestamp::now();
        person.connection = Some(Connection {
            address: link.address(),
            kind: link.kind(),
        });
        self.remember(peer)?;
        self.show_person(peer);
        self.introduce(peer);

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

    /// Tells a newcomer and everybody on the same kind of network about each
    /// other. This completes the mesh where calls cannot be broadcast.
    fn introduce(&self, newcomer: PeerId) {
        let Some(session) = self.sessions.get(&newcomer) else {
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
                other.greeted
                    && other.link.peer() != newcomer
                    && other.link.kind() == session.link.kind()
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

    /// Hands over what the other side lacks, and asks for what it has more of.
    fn answer(&self, link: &Link, theirs: &[Holdings], reply: bool) -> Result<(), StoreError> {
        let mut behind = Vec::new();
        for theirs in theirs.iter().take(COMPARED) {
            let conversation = theirs.conversation;
            let access = self.store.access(conversation, link.peer())?;
            if access != Access::Nothing {
                let (ops, more) = self.batch(theirs, access)?;
                if !ops.is_empty() {
                    link.send(&Control::Ops { ops, more });
                }
            }
            if !reply {
                let ours = self.store.holdings(conversation)?;
                let lacking = theirs.heads.iter().any(|(author, theirs)| {
                    let held = ours.heads.iter().find(|(known, _)| known == author);
                    held.is_none_or(|(_, ours)| ours < theirs)
                });
                if lacking {
                    behind.push(ours);
                }
            }
        }
        if !behind.is_empty() {
            link.send(&Control::Sync {
                holdings: behind,
                reply: true,
            });
        }
        Ok(())
    }

    /// The next operations somebody lacks, and whether there are more.
    fn batch(
        &self,
        theirs: &Holdings,
        access: Access,
    ) -> Result<(Vec<SignedOp>, bool), StoreError> {
        let missing = self.store.missing(theirs, BATCH + 1)?;
        let mut ops = Vec::with_capacity(missing.len());
        let mut size = 0;
        for (header, op) in missing {
            if !access.covers(header.time) {
                continue;
            }
            size += op.size();
            if ops.len() == BATCH || (size > BATCH_BYTES && !ops.is_empty()) {
                return Ok((ops, true));
            }
            ops.push(op);
        }
        Ok((ops, false))
    }

    /// Applies operations received from somebody, whoever wrote them.
    fn take(&mut self, link: &Link, ops: Vec<SignedOp>, more: bool) -> Result<(), StoreError> {
        let peer = link.peer();
        let mut touched: HashMap<ConversationId, Touched> = HashMap::new();
        let mut incomplete: HashSet<ConversationId> = HashSet::new();
        let mut last = None;
        for signed in ops {
            let op = match signed.verify() {
                Ok(op) => op,
                Err(error) => {
                    tracing::warn!(%error, ?peer, "refused an operation");
                    continue;
                }
            };
            let conversation = op.header().conversation;
            last = Some(conversation);
            match self.store.insert(&op)? {
                Inserted::Applied(change) => touched.entry(conversation).or_default().note(change),
                Inserted::Known => {}
                Inserted::Gap | Inserted::Refused => {
                    incomplete.insert(conversation);
                }
            }
        }

        // An honest sender with more to give made progress just now.
        if more && let Some(conversation) = last.filter(|id| touched.contains_key(id)) {
            incomplete.remove(&conversation);
            link.send(&Control::Sync {
                holdings: vec![self.store.holdings(conversation)?],
                reply: true,
            });
        }
        let now = Instant::now();
        if let Some(session) = self.sessions.get_mut(&peer) {
            incomplete.retain(|conversation| {
                let asked = session.asked.insert(*conversation, now);
                asked.is_none_or(|at| now - at > ASK_AGAIN)
            });
            for conversation in incomplete {
                link.send(&Control::Sync {
                    holdings: vec![self.store.holdings(conversation)?],
                    reply: true,
                });
            }
        }

        let mut membership = false;
        for (conversation, touched) in touched {
            membership |= touched.membership;
            self.gossip.entry(conversation).or_insert(now + GOSSIP);
            self.show_touched(conversation, touched)?;
        }
        if membership {
            self.update_mesh()?;
        }
        Ok(())
    }

    /// Plans the next look at the viewers, if there are any.
    fn rehearse(&mut self) {
        self.rehearsal = self
            .theatre
            .is_watched()
            .then(|| Instant::now() + REHEARSAL);
    }

    // --- Timers ---------------------------------------------------------------

    fn tick(&mut self) -> Result<(), StoreError> {
        let now = Instant::now();
        if self.unsaved.is_some_and(|due| due <= now) {
            self.save_settings();
        }
        if self.watch.is_some_and(|due| due <= now) {
            self.watch = Some(now + WATCH_EVERY);
            let quality = |(peer, session): (&PeerId, &Session)| (*peer, session.link.quality());
            self.emit(Event::Quality(self.sessions.iter().map(quality).collect()));
        }
        if self.look.is_some_and(|due| due <= now) {
            self.look = Some(now + WATCH_EVERY);
            self.voices.look();
            self.theatre.look();
        }
        if self.rehearsal.is_some_and(|due| due <= now) {
            self.theatre.direct();
            self.rehearse();
        }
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

    /// Stores how somebody looks and where they were reached.
    fn remember(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let Some(person) = self.people.get(&peer) else {
            return Ok(());
        };
        let address = person.connection.map(|connection| connection.address);
        self.store.save_peer(peer, &person.profile, address)
    }

    fn members(&self, conversation: ConversationId) -> Result<Vec<PeerId>, StoreError> {
        let conversation = self.store.conversation(conversation)?;
        Ok(conversation.map(|c| c.members).unwrap_or_default())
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
            self.check_voice(id)?;
        }
        if touched.added.len() > RELOAD {
            self.emit(Event::Reload(id));
            return Ok(());
        }
        let load = |ids: Vec<OpId>| -> Result<Vec<Entry>, StoreError> {
            let entries = ids.into_iter().map(|id| self.store.entry(id));
            entries.filter_map(Result::transpose).collect()
        };
        let (added, changed) = (load(touched.added)?, load(touched.changed)?);
        if !added.is_empty() || !changed.is_empty() {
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
    fn note(&mut self, change: Change) {
        self.membership |= change.conversation_changed;
        let Some(entry) = change.entry else {
            return;
        };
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
