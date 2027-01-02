//! Files of conversations: who may have what, what is fetched, and what has to go.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lanlah_files::{PartSet, Stock, clean_name, free_path};
use lanlah_net::Link;
use lanlah_pictures::Raw;
use lanlah_store::{Access, Attached, Content, Entry, Holding, Picked, Sought, Standing};
use lanlah_store::{StoreError, Whereabouts};
use lanlah_wire::control::Control;
use lanlah_wire::file::{AttachmentId, Cut, Held, Request};
use lanlah_wire::id::{BlobHash, ConversationId, OpId, PeerId};
use lanlah_wire::op::{Attachment, Body, MAX_MEMBERS, Media, Message, Timestamp};
use tokio::task::spawn_blocking;
use tokio::time::Instant;

use super::inside::{Look, bookmark, has_parts};
use super::{Actor, Session};
use crate::depot::{ALL_ROWS, ROWS, TELL, picked, text_of};
use crate::depot::{Course, End, FileTrouble, Goods, Inquiry, Report, Settled, Way};
use crate::event::{Draft, FileDetails, FileInfo, FileNote, FileState, Partner, Portion};
use crate::films::Piece;
use crate::settings::Fetch;
use crate::{Event, Notice, Pick, films};

/// Files somebody can look for at once.
const SOUGHT: usize = 1000;
/// How often somebody is looked for who has what nobody has had so far.
const SEEK_AGAIN: Duration = Duration::from_secs(30);
/// Lists of who may have something, and questions for it, that came before the message they
/// are about.
const EARLY: usize = 500;
/// Large files somebody is told about when they come back.
const TOLD: usize = 200;
/// How long everything that is on its way may take to stop.
const GOODBYE: Duration = Duration::from_secs(3);
/// Rows of parts that the interface can show of what is here.
const OWN_ROWS: usize = 1000;
/// It is only written down now and then that somebody has looked at a file.
const USED: Duration = Duration::from_hours(24);

/// What the actor remembers about files besides what the depot does.
#[derive(Default)]
pub(super) struct Memory {
    /// Lists of who may have something, by those who have sent it.
    early: HashMap<AttachmentId, (PeerId, Vec<PeerId>)>,
    /// Who looks for something that nobody here has heard of yet.
    seekers: VecDeque<(PeerId, AttachmentId)>,
    /// When somebody is looked for again who has what is missing.
    seek: Option<Instant>,
    /// Whose version does not show files, as far as the user has been told.
    blind: HashSet<PeerId>,
    /// Files whose details are shown, with what was told about them last.
    followed: Vec<(AttachmentId, BlobHash, Option<FileDetails>)>,
    /// What others have of those.
    known: HashMap<BlobHash, HashMap<PeerId, Held>>,
    /// When the details were told last.
    detailed: Option<Instant>,
    /// The folder that the user looks into.
    pub(super) look: Option<Look>,
}

impl Memory {
    pub(super) const fn wake(&self) -> Option<Instant> {
        self.seek
    }

    /// Whether the details of something are shown.
    fn is_followed(&self, hash: BlobHash) -> bool {
        self.followed.iter().any(|(_, known, _)| *known == hash)
    }
}

pub(super) const fn bytes(mebibytes: u32) -> u64 {
    (mebibytes as u64) << 20
}

/// Writes down what the user has picked out of a folder. Nothing if that is all of it.
fn write_picked(files: &PartSet, size: u64, is_here: bool) -> Option<Picked> {
    (!files.is_complete()).then(|| Picked {
        files: postcard::to_stdvec(files).unwrap_or_default(),
        size,
        is_here,
    })
}

/// Whether the user does not want to have the rest of a folder any more, but nobody has tidied
/// up yet.
fn is_called_off(holding: &Holding) -> bool {
    !holding.is_settled() && picked(holding).is_some_and(|files| files.count() == 0)
}

/// Whether something is a film. Older versions do not say so.
fn is_film(file: &Attachment) -> bool {
    let is_file = matches!(file.media, Media::File);
    is_file && (file.film.is_some() || films::is_film(&file.name))
}

/// Whether something is a picture.
const fn is_picture(file: &Attachment) -> bool {
    matches!(file.media, Media::Image { .. })
}

impl Actor {
    /// From how many bytes on a file is only sent once in a conversation.
    pub(super) fn large_in(&self, conversation: ConversationId) -> Result<u64, StoreError> {
        let rule = self.store.rules(conversation)?.large;
        Ok(bytes(rule.unwrap_or(self.settings.files.large)))
    }

    /// The folder for downloads.
    pub(super) fn downloads(&self) -> PathBuf {
        let chosen = self.settings.files.folder.clone();
        chosen.unwrap_or_else(|| self.paths.downloads().to_owned())
    }

    // --- Sending --------------------------------------------------------------

    pub(super) fn attach(
        &mut self,
        draft: u64,
        conversation: ConversationId,
        path: PathBuf,
    ) -> Result<(), StoreError> {
        let large = self.large_in(conversation)?;
        self.depot.pack(draft, path, large);
        Ok(())
    }

    /// Gets a picture ready that was copied from somewhere.
    pub(super) fn paste(
        &mut self,
        draft: u64,
        conversation: ConversationId,
        name: &str,
        picture: Arc<Raw>,
    ) -> Result<(), StoreError> {
        let large = self.large_in(conversation)?;
        self.depot.pack_picture(draft, name, picture, large);
        Ok(())
    }

    /// Gets a part of a film ready.
    pub(super) fn cut(
        &mut self,
        draft: u64,
        conversation: ConversationId,
        piece: Piece,
        name: &str,
    ) -> Result<(), StoreError> {
        let large = self.large_in(conversation)?;
        let folder = self.downloads();
        self.depot.pack_part(draft, piece, name, large, folder);
        Ok(())
    }

    /// Writes a message, together with files that are ready.
    pub(super) fn post(
        &mut self,
        conversation: ConversationId,
        text: &str,
        reply_to: Option<OpId>,
        drafts: &[u64],
    ) -> Result<(), StoreError> {
        if self.store.access(conversation, self.me)? != Access::Full {
            return Err(StoreError::NotMember);
        }
        let Some(ready) = self.depot.take(drafts) else {
            // The interface only sends what is ready.
            tracing::error!("a file was not ready to be sent");
            return Ok(());
        };
        let files = ready.iter().map(|ready| ready.file.clone());
        let message = Message {
            text: text.trim().to_owned(),
            reply_to,
            attachments: files.collect(),
            card: None,
        };
        for ready in ready {
            self.hold_own(ready.holding)?;
            if let Some(trailer) = ready.trailer {
                self.hold_own(trailer)?;
            }
        }
        let attachments = message.attachments.clone();
        let Some(id) = self.write(conversation, Body::Posted(message))? else {
            return Ok(());
        };
        for (position, file) in attachments.iter().enumerate() {
            if file.is_once {
                let of = AttachmentId {
                    message: id,
                    position: position as u8,
                };
                self.offer(conversation, of)?;
            }
        }
        if !attachments.is_empty() {
            self.tidy_soon();
            self.warn_of_old_versions(conversation)?;
        }
        Ok(())
    }

    /// Some of those who are there may not see that there is a file. The user hears about
    /// everybody once.
    fn warn_of_old_versions(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let mut blind = self.members(conversation)?;
        blind.retain(|peer| {
            let session = self.sessions.get(peer);
            session.is_some_and(|session| session.is_greeted() && !session.takes_files())
                && self.memory.blind.insert(*peer)
        });
        if !blind.is_empty() {
            self.emit(Event::Notice(Notice::NoFiles(blind)));
        }
        Ok(())
    }

    /// Something that the user sends is here.
    fn hold_own(&mut self, mut holding: Holding) -> Result<(), StoreError> {
        let hash = holding.hash;
        let now = self.clock.now();
        holding.used = now;
        if let Some(known) = self.store.holding(hash)? {
            let is_there = known.is_complete() && Path::new(&known.path).exists();
            if is_there && holding.place == Whereabouts::Kept {
                // It was sent before.
                self.depot.discard(holding);
                return self.store.mark_used(hash, now);
            }
            if !known.is_complete() {
                self.depot.drop_wish(hash);
            }
            if known.path != holding.path {
                self.depot.discard(known);
            }
        }
        self.depot.close(hash);
        self.store.hold(&holding)?;
        self.tell_seekers(hash, &Held::Everything);
        Ok(())
    }

    /// Whoever is there may have a large file.
    fn offer(&mut self, conversation: ConversationId, of: AttachmentId) -> Result<(), StoreError> {
        let members = self.members(conversation)?.into_iter();
        let there: Vec<PeerId> = members
            .filter(|peer| self.sessions.get(peer).is_some_and(Session::takes_files))
            .collect();
        for peer in &there {
            self.store
                .set_standing(of, *peer, Some(Standing::Allowed))?;
        }
        self.show_files(&[of])?;
        self.tell_allowed(of, None)
    }

    /// Tells everybody who may have a large file of the user or has got it who else may have
    /// it, so that they can hand it to each other. `also` is told in any case.
    fn tell_allowed(&self, of: AttachmentId, also: Option<PeerId>) -> Result<(), StoreError> {
        let standings = self.store.standings(of)?;
        let allowed = Control::Allow {
            of,
            peers: with(&standings, Standing::Allowed),
        };
        for (peer, standing) in standings {
            let concerns = matches!(standing, Standing::Allowed | Standing::Served);
            if (concerns || also == Some(peer))
                && let Some(session) = self.sessions.get(&peer)
            {
                session.link.send(&allowed);
            }
        }
        Ok(())
    }

    // --- New messages ---------------------------------------------------------

    /// New messages with files have arrived. Fetches whatever the user wants to have without
    /// being asked.
    pub(super) fn consider(&mut self, messages: &[OpId]) -> Result<(), StoreError> {
        for message in messages {
            // Others may have been faster.
            let seekers = std::mem::take(&mut self.memory.seekers).into_iter();
            let (known, later): (Vec<_>, _) = seekers.partition(|(_, of)| of.message == *message);
            self.memory.seekers = later.into();
            for (peer, of) in known {
                if let Some(link) = self.sessions.get(&peer).map(|s| s.link.clone()) {
                    self.hear_seek(&link, vec![of])?;
                }
            }
            for position in 0.. {
                let of = AttachmentId {
                    message: *message,
                    position,
                };
                let Some(attached) = self.store.attached(of)? else {
                    break;
                };
                self.consider_one(of, &attached)?;
                // Everybody sees what a film looks like, even if they never watch it.
                if let Some(trailer) = self.store.attached(of.trailer())? {
                    self.consider_one(of.trailer(), &trailer)?;
                }
            }
        }
        Ok(())
    }

    fn consider_one(&mut self, of: AttachmentId, attached: &Attached) -> Result<(), StoreError> {
        let file = &attached.file;
        if attached.author == self.me && !self.store.is_shared() {
            // It has been here from the start.
            return Ok(());
        }
        if file.is_once {
            // Only its sender knows who may have it, and may have said so already.
            if let Some((sender, peers)) = self.memory.early.remove(&of)
                && sender == attached.author
            {
                self.take_list(of, attached, &peers)?;
            }
            return Ok(());
        }
        let settings = &self.settings.files;
        let is_wanted = match settings.fetch {
            // Films come when somebody watches them.
            Fetch::Everything => settings.fetch_films || !is_film(file),
            Fetch::Pictures => is_picture(file) || of.film().is_some(),
            Fetch::Nothing => false,
        };
        let is_blocked = self
            .people
            .get(&attached.author)
            .is_some_and(|person| person.preferences.blocked);
        if is_wanted
            && !is_blocked
            && file.size < self.large_in(attached.conversation)?
            && self.store.holding(file.hash)?.is_none()
        {
            // What is old goes first, no matter when it arrives.
            self.want(attached, None, attached.time, None)?;
        }
        Ok(())
    }

    /// Something should be here as soon as possible, or some files of it.
    fn want(
        &mut self,
        attached: &Attached,
        to: Option<PathBuf>,
        used: Timestamp,
        pick: Option<&Pick>,
    ) -> Result<(), StoreError> {
        let file = &attached.file;
        let is_large = file.is_once || file.size >= self.large_in(attached.conversation)?;
        let is_folder = matches!(file.media, Media::Folder { .. });
        let (place, path) = match to {
            Some(path) => (Whereabouts::Saved, path),
            None if is_large => {
                let name = clean_name(&file.name);
                (
                    Whereabouts::Saved,
                    free_path(&self.downloads(), &name, is_folder),
                )
            }
            None => (Whereabouts::Kept, self.depot.rack().place(&file.name)),
        };
        let Ok(path) = text_of(&path) else {
            self.emit(Event::Notice(Notice::FileNotSaved(path, FileTrouble::Gone)));
            return Ok(());
        };
        let holding = Holding {
            hash: file.hash,
            is_folder,
            size: file.size,
            place,
            path,
            bookmark: Some(Vec::new()),
            picked: pick.and_then(|pick| write_picked(&pick.files, pick.size, false)),
            is_paused: false,
            used,
        };
        self.store.hold(&holding)?;
        self.depot.wish(&holding);
        self.seek(Some(file.hash), None)?;
        self.show_content(file.hash)
    }

    // --- Looking for files ----------------------------------------------------

    /// Asks everybody who may have it for something that is wanted, or for everything. `only`
    /// asks a single person.
    pub(super) fn seek(
        &mut self,
        what: Option<BlobHash>,
        only: Option<PeerId>,
    ) -> Result<(), StoreError> {
        let sought = self.store.sought(what, SOUGHT)?;
        if sought.is_empty() {
            return Ok(());
        }
        let mut members: HashMap<ConversationId, Vec<(PeerId, Access)>> = HashMap::new();
        for sought in &sought {
            if members.contains_key(&sought.conversation) {
                continue;
            }
            let mut found = Vec::new();
            for peer in self.members(sought.conversation)? {
                let takes_files = self.sessions.get(&peer).is_some_and(Session::takes_files);
                if takes_files && only.is_none_or(|only| only == peer) {
                    found.push((peer, self.store.access(sought.conversation, peer)?));
                }
            }
            members.insert(sought.conversation, found);
        }
        let mut lists: HashMap<PeerId, Vec<AttachmentId>> = HashMap::new();
        let mut asked: HashSet<(PeerId, BlobHash)> = HashSet::new();
        for Sought {
            hash,
            of,
            conversation,
            place,
        } in sought
        {
            for (peer, access) in &members[&conversation] {
                // One message is enough for them to know what it is about.
                if access.covers(place) && asked.insert((*peer, hash)) {
                    lists.entry(*peer).or_default().push(of);
                }
            }
        }
        for (peer, list) in lists {
            if let Some(session) = self.sessions.get(&peer) {
                session.link.send(&Control::Seek(list));
            }
        }
        self.memory
            .seek
            .get_or_insert_with(|| Instant::now() + SEEK_AGAIN);
        Ok(())
    }

    /// What somebody may have, if it exists.
    fn granted(&self, peer: PeerId, of: AttachmentId) -> Result<Option<Attached>, StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(None);
        };
        let access = self.store.access(attached.conversation, peer)?;
        let mut may = access.covers(attached.place);
        // Whoever only watches something does not have it afterwards.
        if may && attached.file.is_once && !is_film(&attached.file) && attached.author != peer {
            may = with(&self.store.standings(of)?, Standing::Allowed).contains(&peer);
        }
        Ok(may.then_some(attached))
    }

    /// What is here of something.
    fn held(&mut self, hash: BlobHash) -> Result<Held, StoreError> {
        if self.depot.trouble(hash).is_some() {
            return Ok(Held::Nothing);
        }
        let Some(holding) = self.store.holding(hash)? else {
            return Ok(Held::Nothing);
        };
        if holding.is_complete() {
            return Ok(Held::Everything);
        }
        let stock = self.depot.stock(hash).map(|stock| stock.have());
        if self.depot.is_running(hash) {
            return Ok(stock.map_or(Held::Nothing, |have| have.held(ROWS)));
        }
        // What was picked out of a folder, or has to wait, is of use to others as well.
        let have = stock.or_else(|| Some(bookmark(&holding)?.have().clone()));
        Ok(have.map_or(Held::Nothing, |have| have.held(ALL_ROWS)))
    }

    /// Somebody looks for something.
    pub(super) fn hear_seek(
        &mut self,
        link: &Link,
        list: Vec<AttachmentId>,
    ) -> Result<(), StoreError> {
        let peer = link.peer();
        for of in list.into_iter().take(SOUGHT) {
            let Some(attached) = self.granted(peer, of)? else {
                if self.memory.seekers.len() == EARLY {
                    self.memory.seekers.pop_front();
                }
                self.memory.seekers.push_back((peer, of));
                continue;
            };
            let hash = attached.file.hash;
            let parts = self.held(hash)?;
            if parts != Held::Everything {
                // They are told as soon as there is more.
                self.depot.seek(hash, peer, of);
            }
            if parts != Held::Nothing {
                link.send(&Control::Holds { of, parts });
            }
        }
        Ok(())
    }

    /// Somebody has something.
    pub(super) fn hear_holds(
        &mut self,
        link: &Link,
        of: AttachmentId,
        parts: Held,
    ) -> Result<(), StoreError> {
        let peer = link.peer();
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let is_own = attached.author == self.me && attached.file.is_once;
        if is_own
            && parts == Held::Everything
            && with(&self.store.standings(of)?, Standing::Allowed).contains(&peer)
        {
            // Once is enough.
            self.store.set_standing(of, peer, Some(Standing::Served))?;
            self.show_files(&[of])?;
        }
        let hash = attached.file.hash;
        if self.memory.is_followed(hash) {
            let known = self.memory.known.entry(hash).or_default();
            known.insert(peer, parts.clone());
            self.depot.hurry();
        }
        if parts != Held::Nothing {
            self.note_source(hash, link, of);
        }
        if self.depot.is_wanted(hash) {
            self.depot.hear(hash, link, of, parts);
        }
        Ok(())
    }

    /// Tells everybody who waits for something how much of it is here.
    fn tell_seekers(&mut self, hash: BlobHash, parts: &Held) {
        for (peer, of) in self.depot.seekers(hash) {
            if let Some(session) = self.sessions.get(&peer) {
                let parts = parts.clone();
                session.link.send(&Control::Holds { of, parts });
            }
        }
        if *parts == Held::Everything {
            self.depot.forget_seekers(hash);
        }
    }

    /// Somebody has connected.
    pub(super) fn greet_with_files(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let Some(session) = self
            .sessions
            .get(&peer)
            .filter(|session| session.takes_files())
        else {
            return Ok(());
        };
        // Who may have large files may have changed while they were away.
        for (of, standing) in self.store.standings_between(self.me, peer, TOLD)? {
            let peers = with(&self.store.standings(of)?, Standing::Allowed);
            // Whoever has it only has to know who else needs it.
            if standing != Standing::Asks && !(standing == Standing::Served && peers.is_empty()) {
                session.link.send(&Control::Allow { of, peers });
            }
        }
        for (of, standing) in self.store.standings_between(peer, self.me, TOLD)? {
            if standing == Standing::Asks {
                session.link.send(&Control::Ask(of));
            }
        }
        let followed = self.memory.followed.iter().map(|(of, ..)| *of);
        self.look_around(&followed.collect::<Vec<_>>(), Some(peer))?;
        self.ask_newcomer(peer)?;
        self.ask_about_film(peer)?;
        self.seek(None, Some(peer))
    }

    // --- Large files ----------------------------------------------------------

    /// Somebody has missed a large file of the user and would like to have it.
    pub(super) fn hear_ask(&mut self, link: &Link, of: AttachmentId) -> Result<(), StoreError> {
        let peer = link.peer();
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let access = self.store.access(attached.conversation, peer)?;
        if attached.author != self.me || !attached.file.is_once || !access.covers(attached.place) {
            return Ok(());
        }
        let standings = self.store.standings(of)?;
        let known = standings.iter().find(|(known, _)| *known == peer);
        match known.map(|(_, standing)| *standing) {
            Some(Standing::Allowed) => self.tell_allowed(of, Some(peer)),
            Some(Standing::Asks) => Ok(()),
            _ if self.settings.files.give => self.give(of, peer, true),
            _ => {
                self.store.set_standing(of, peer, Some(Standing::Asks))?;
                self.emit(Event::Notice(Notice::FileWanted(peer, note(of, &attached))));
                self.show_files(&[of])
            }
        }
    }

    /// The user has decided whether somebody gets a large file.
    pub(super) fn give(
        &mut self,
        of: AttachmentId,
        peer: PeerId,
        agrees: bool,
    ) -> Result<(), StoreError> {
        let standing = if agrees {
            Standing::Allowed
        } else {
            Standing::Refused
        };
        self.store.set_standing(of, peer, Some(standing))?;
        self.show_files(&[of])?;
        self.tell_allowed(of, Some(peer))
    }

    /// The user would like to have a large file that they have missed.
    pub(super) fn ask_for(&mut self, of: AttachmentId) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)?.filter(|sent| sent.file.is_once) else {
            return Ok(());
        };
        self.store.set_standing(of, self.me, Some(Standing::Asks))?;
        if let Some(session) = self.sessions.get(&attached.author) {
            session.link.send(&Control::Ask(of));
        }
        self.show_files(&[of])
    }

    /// Somebody says who may have a large file.
    pub(super) fn hear_allow(
        &mut self,
        link: &Link,
        of: AttachmentId,
        peers: Vec<PeerId>,
    ) -> Result<(), StoreError> {
        if peers.len() > MAX_MEMBERS {
            return Ok(());
        }
        match self.store.attached(of)? {
            Some(attached) if attached.author == link.peer() && attached.file.is_once => {
                self.take_list(of, &attached, &peers)
            }
            Some(_) => Ok(()),
            None => {
                // The message may still be missing.
                if self.memory.early.len() < EARLY {
                    self.memory.early.insert(of, (link.peer(), peers));
                }
                Ok(())
            }
        }
    }

    fn take_list(
        &mut self,
        of: AttachmentId,
        attached: &Attached,
        peers: &[PeerId],
    ) -> Result<(), StoreError> {
        let before = self.store.standings(of)?;
        let own = before.iter().find(|(peer, _)| *peer == self.me);
        let own = own.map(|(_, standing)| *standing);
        for peer in with(&before, Standing::Allowed) {
            if !peers.contains(&peer) {
                self.store.set_standing(of, peer, None)?;
            }
        }
        for peer in peers {
            self.store
                .set_standing(of, *peer, Some(Standing::Allowed))?;
        }
        let is_allowed = peers.contains(&self.me);
        let has_asked = own == Some(Standing::Asks);
        if has_asked {
            if !is_allowed {
                let refused = Some(Standing::Refused);
                self.store.set_standing(of, self.me, refused)?;
            }
            let notice = Notice::FileAnswered(attached.author, note(of, attached), is_allowed);
            self.emit(Event::Notice(notice));
        }
        self.show_files(&[of])?;
        if !is_allowed {
            return Ok(());
        }
        let holding = self.store.holding(attached.file.hash)?;
        let settings = &self.settings.files;
        let fits = || -> Result<bool, StoreError> {
            let taken = self.store.size_of(Whereabouts::Saved)?;
            let taken = taken.saturating_add(attached.file.size);
            Ok(settings.fetch_large && taken <= bytes(settings.large_room))
        };
        if holding.is_none() && (has_asked || fits()?) {
            return self.want(attached, None, self.clock.now(), None);
        }
        if holding.is_some_and(|holding| !holding.is_settled()) {
            self.seek(Some(attached.file.hash), None)?;
        }
        Ok(())
    }

    // --- What the user wants --------------------------------------------------

    pub(super) fn fetch_file(
        &mut self,
        of: AttachmentId,
        to: Option<PathBuf>,
        anyway: bool,
        pick: Option<Pick>,
    ) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let hash = attached.file.hash;
        let pick = pick.filter(|pick| {
            matches!(attached.file.media, Media::Folder { .. }) && pick.files.count() > 0
        });
        let known = self.store.holding(hash)?;
        if let Some(holding) = known.clone()
            && holding.place == Whereabouts::Watched
        {
            return self.fetch_watched(of, &attached, holding, to, anyway);
        }
        if let Some(holding) = &known
            && (holding.is_complete() || (holding.is_settled() && pick.is_none()))
        {
            if self.depot.trouble(hash).is_some() {
                // Perhaps it is back.
                self.look_after(vec![holding.clone()]);
            }
            return Ok(());
        }
        // Nobody has to be asked again before it goes on as it was.
        let room = known.as_ref().map_or(0, Holding::room);
        let size = match &pick {
            Some(pick) if !pick.files.is_complete() => pick.size,
            None if known.is_some() => room,
            _ => attached.file.size,
        };
        let is_large =
            attached.file.is_once || attached.file.size >= self.large_in(attached.conversation)?;
        if is_large && !anyway && size > room {
            let taken = self.store.size_of(Whereabouts::Saved)?;
            let most = bytes(self.settings.files.large_room);
            if taken.saturating_sub(room).saturating_add(size) > most {
                self.emit(Event::TooMuch { of, taken, most });
                return Ok(());
            }
        }
        let Some(mut holding) = known else {
            return self.want(&attached, to, self.clock.now(), pick.as_ref());
        };
        if !holding.is_paused && pick.is_none() && self.depot.way(hash).is_some() {
            // It is coming already, and further than what is written down about it.
            return Ok(());
        }
        if let Some(pick) = pick {
            holding.picked = write_picked(&pick.files, pick.size, false);
        }
        holding.is_paused = false;
        self.store.hold(&holding)?;
        self.depot.wish(&holding);
        self.depot.pause(hash, false);
        self.depot.pick(&holding);
        self.seek(Some(hash), None)?;
        self.show_content(hash)
    }

    pub(super) fn pause_file(&mut self, of: AttachmentId) -> Result<(), StoreError> {
        let Some(mut holding) = self.unfinished(of)? else {
            return Ok(());
        };
        holding.is_paused = true;
        self.store.hold(&holding)?;
        if self.cinema.shows(holding.hash) {
            // What is being watched still comes.
            let place = Whereabouts::Watched;
            self.depot.change_place(holding.hash, place);
        } else {
            self.depot.pause(holding.hash, true);
        }
        self.show_content(holding.hash)
    }

    pub(super) fn cancel_file(&mut self, of: AttachmentId) -> Result<(), StoreError> {
        let Some(mut holding) = self.unfinished(of)? else {
            return Ok(());
        };
        let hash = holding.hash;
        let Some(files) = picked(&holding) else {
            self.give_up(holding)?;
            return self.show_content(hash);
        };
        // Whoever has picked something keeps what is here already.
        holding.picked = write_picked(&PartSet::none(files.size()), 0, false);
        holding.is_paused = true;
        self.store.hold(&holding)?;
        self.depot.pause(hash, true);
        if !self.depot.is_running(hash) {
            self.depot.trim(holding);
        }
        Ok(())
    }

    fn unfinished(&self, of: AttachmentId) -> Result<Option<Holding>, StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(None);
        };
        let holding = self.store.holding(attached.file.hash)?;
        let is_wanted = |holding: &Holding| holding.place != Whereabouts::Watched;
        Ok(holding.filter(|holding| !holding.is_settled() && is_wanted(holding)))
    }

    /// Removes something from this computer, whether or not it has arrived completely. The
    /// original of the user stays where it is.
    pub(super) fn give_up(&mut self, holding: Holding) -> Result<(), StoreError> {
        self.store.release(holding.hash)?;
        self.miss_film(holding.hash)?;
        self.depot.close(holding.hash);
        if !holding.is_complete() {
            self.depot.drop_wish(holding.hash);
            self.depot.forget_ledger(holding.hash);
        }
        self.depot.remove(holding);
        Ok(())
    }

    pub(super) fn remove_file(&mut self, of: AttachmentId) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let hash = attached.file.hash;
        if let Some(holding) = self.store.holding(hash)? {
            self.give_up(holding)?;
            self.show_content(hash)?;
        }
        Ok(())
    }

    /// Removes everything that LANlah keeps by itself.
    pub(super) fn remove_files(&mut self) -> Result<(), StoreError> {
        for holding in self.store.all_holdings()? {
            if matches!(holding.place, Whereabouts::Kept | Whereabouts::Watched) {
                let hash = holding.hash;
                self.give_up(holding)?;
                self.show_content(hash)?;
            }
        }
        self.measure()
    }

    /// Copies something that is here to where the user wants to have it.
    pub(super) fn save_file(&mut self, of: AttachmentId, to: PathBuf) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        let holding = self.store.holding(attached.file.hash)?;
        if let Some(holding) = holding.filter(Holding::is_settled) {
            self.depot.copy(holding, to);
        }
        Ok(())
    }

    /// The same for a single file of a folder.
    pub(super) fn save_one(
        &mut self,
        of: AttachmentId,
        file: usize,
        to: PathBuf,
    ) -> Result<(), StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(());
        };
        if let Some(holding) = self.store.holding(attached.file.hash)? {
            self.depot.copy_one(holding, file, to);
        }
        Ok(())
    }

    // --- News from the depot --------------------------------------------------

    pub(super) fn hear_report(&mut self, report: Report) -> Result<(), StoreError> {
        match report {
            Report::Packed(draft, ready) => {
                let news = match &ready {
                    Ok(ready) => {
                        let path = PathBuf::from(&ready.holding.path);
                        Draft::Ready(Box::new(ready.file.clone()), path)
                    }
                    Err(trouble) => Draft::Failed(trouble.clone()),
                };
                if self.depot.packed(draft, ready) {
                    self.emit(Event::Draft(draft, news));
                }
            }
            Report::Inquiry(inquiry) => self.answer_inquiry(inquiry)?,
            Report::Opened(hash, stock) => {
                self.depot.opened(hash, stock);
                self.note_opened(hash);
            }
            Report::Listed(hash, listing) => self.hear_listed(hash, listing)?,
            Report::Unreadable(hash, time) => {
                if self.depot.is_latest(hash, time) {
                    self.miss(hash)?;
                }
                self.look_up_inside(hash);
            }
            Report::Found(hash, time) => {
                if self.depot.trouble(hash).is_some() && self.depot.is_latest(hash, time) {
                    self.depot.clear_trouble(hash);
                    let held = self.held(hash)?;
                    self.tell_seekers(hash, &held);
                    self.show_content(hash)?;
                }
            }
            Report::Receiving(hash, stock) => {
                if !self.depot.is_dropped(hash)
                    && let Some(mut holding) = self.store.holding(hash)?
                    && !holding.is_complete()
                    && let Ok(path) = text_of(&stock.root())
                {
                    // It may have got another name.
                    holding.path = path;
                    self.store.hold(&holding)?;
                }
                self.depot.receiving(hash, stock);
            }
            // It is about something that was removed. The user may want it again since then, and
            // that begins somewhere else.
            Report::Bookmark(hash, _) if self.depot.is_dropped(hash) => {}
            Report::Bookmark(hash, bookmark) => self.write_bookmark(hash, bookmark)?,
            Report::Lost(hash, peer, news) => self.depot.doubt_source(hash, peer, news),
            Report::Ended(hash, end) => self.finish(hash, end)?,
            Report::Trimmed(hash, end) => {
                self.depot.trimmed(hash);
                let holding = self.store.holding(hash)?;
                // Otherwise, the user has picked something again in the meantime.
                if holding.is_some_and(|holding| is_called_off(&holding)) {
                    if matches!(end, End::Dropped) {
                        self.store.release(hash)?;
                    }
                    self.finish(hash, end)?;
                }
            }
            Report::Opening(number, screening) => self.hear_opening(number, screening)?,
            Report::Moved(hash, path) => self.hear_moved(hash, path)?,
            Report::Copied(path, result) => self.tell_saved(path, result),
            Report::TakenAlong(path, result) => {
                if result.is_ok() {
                    self.store.share()?;
                }
                self.tell_saved(path, result);
            }
        }
        Ok(())
    }

    /// Tells the user what has come of something that they wanted to have somewhere.
    fn tell_saved(&self, path: PathBuf, result: Result<(), FileTrouble>) {
        self.emit(Event::Notice(match result {
            Ok(()) => Notice::FileSaved(path),
            Err(trouble) => Notice::FileNotSaved(path, trouble),
        }));
    }

    /// Somebody wants to have a piece of something.
    fn answer_inquiry(&mut self, inquiry: Inquiry) -> Result<(), StoreError> {
        let Inquiry {
            peer,
            request,
            reply,
        } = inquiry;
        if let Request::Parts { gently, .. } = request
            && let Some(session) = self.sessions.get_mut(&peer)
        {
            session.gently = gently;
            session.link.set_gently(gently || self.gently);
        }
        let mut goods = None;
        let of = request.attachment();
        if let Some(attached) = self.granted(peer, of)? {
            let hash = attached.file.hash;
            if self.memory.is_followed(hash) {
                self.depot.hurry();
            }
            let is_fine = self.depot.trouble(hash).is_none();
            let holding = self.store.holding(hash)?;
            let own = holding.as_ref();
            if !is_fine || own.is_some_and(|holding| holding.place == Whereabouts::Own) {
                // An original can be gone at any time, and come back. Then they are told.
                self.depot.seek(hash, peer, of);
            }
            if let Some(holding) = holding.filter(|_| is_fine) {
                goods = match self.depot.stock(hash) {
                    Some(stock) => Some(Goods::Open(hash, stock)),
                    // Whoever writes it is about to open it as well.
                    None if self.depot.is_running(hash) => None,
                    None if has_parts(&holding) => {
                        Some(Goods::Closed(Box::new(holding), self.depot.door(hash)))
                    }
                    None => None,
                };
            }
        }
        let goods = goods.map(|goods| {
            let hash = match &goods {
                Goods::Open(hash, _) => *hash,
                Goods::Closed(holding, _) => holding.hash,
            };
            (goods, self.depot.ledger(hash))
        });
        // They may have hung up already.
        drop(reply.send(goods));
        Ok(())
    }

    fn write_bookmark(&mut self, hash: BlobHash, bookmark: Vec<u8>) -> Result<(), StoreError> {
        if let Some(mut holding) = self.store.holding(hash)?
            && !holding.is_complete()
        {
            holding.bookmark = Some(bookmark);
            self.store.hold(&holding)?;
        }
        Ok(())
    }

    /// Nothing more arrives of something, for whatever reason.
    fn finish(&mut self, hash: BlobHash, end: End) -> Result<(), StoreError> {
        let (stock, end) = self.depot.ended(hash, end);
        match end {
            End::Done(path) => {
                let Some(mut holding) = self.store.holding(hash)? else {
                    // Nobody wants it any more since a moment ago.
                    return Ok(());
                };
                holding.path = text_of(&path).unwrap_or(holding.path);
                holding.bookmark = None;
                holding.picked = None;
                holding.is_paused = false;
                self.keep_watched(&mut holding)?;
                self.store.hold(&holding)?;
                self.depot.fulfilled(hash);
                if let Some(stock) = stock {
                    self.depot.opened(hash, stock);
                }
                self.move_out(&holding)?;
                self.tell_seekers(hash, &Held::Everything);
                self.thank(hash)?;
                self.tidy_soon();
            }
            End::Settled(settled) => self.note_settled(hash, *settled, stock)?,
            End::Stopped(bookmark) => {
                self.write_bookmark(hash, bookmark)?;
                if let Some(stock) = stock {
                    // What has come until now can still be handed out.
                    self.depot.opened(hash, stock);
                }
            }
            End::Dropped => {}
            End::Failed(trouble, bookmark) => {
                tracing::warn!(?trouble, "a file could not be received");
                self.write_bookmark(hash, bookmark)?;
                self.depot.note_trouble(hash, trouble);
            }
        }
        if let Some(holding) = self.store.holding(hash)?.filter(is_called_off) {
            self.depot.clear_trouble(hash);
            self.depot.trim(holding);
        }
        self.show_content(hash)
    }

    /// Everything that was wanted of a folder is here.
    fn note_settled(
        &mut self,
        hash: BlobHash,
        settled: Settled,
        stock: Option<Arc<Stock>>,
    ) -> Result<(), StoreError> {
        let Some(mut holding) = self.store.holding(hash)? else {
            return Ok(());
        };
        holding.path = text_of(&settled.path).unwrap_or(holding.path);
        holding.bookmark = Some(settled.bookmark);
        // The user may have picked something else in the last moment. Then it goes on.
        if picked(&holding) == settled.wanted {
            holding.picked = write_picked(&settled.files, settled.size, true);
            holding.is_paused = true;
            self.depot.fulfilled(hash);
        }
        self.store.hold(&holding)?;
        if let Some(stock) = stock {
            self.depot.opened(hash, stock);
        }
        let held = self.held(hash)?;
        self.tell_seekers(hash, &held);
        self.tidy_soon();
        Ok(())
    }

    /// Tells those who have sent something only once that it is here.
    fn thank(&mut self, hash: BlobHash) -> Result<(), StoreError> {
        for of in self.store.attachments_of(hash)? {
            let Some(attached) = self.store.attached(of)? else {
                continue;
            };
            let own = self.store.standings(of)?;
            if attached.author == self.me || !with(&own, Standing::Allowed).contains(&self.me) {
                continue;
            }
            self.store
                .set_standing(of, self.me, Some(Standing::Served))?;
            if let Some(session) = self.sessions.get(&attached.author) {
                let parts = Held::Everything;
                session.link.send(&Control::Holds { of, parts });
            }
        }
        Ok(())
    }

    /// Something that should be here is not.
    fn miss(&mut self, hash: BlobHash) -> Result<(), StoreError> {
        self.depot.close(hash);
        let holding = self.store.holding(hash)?.filter(Holding::is_settled);
        let Some(holding) = holding else {
            return Ok(());
        };
        if !holding.is_complete() && Path::new(&holding.path).exists() {
            // Only something in it is gone, and whoever has asked for that hears about it.
            return Ok(());
        }
        if holding.place == Whereabouts::Own {
            // It may be on a disk that comes back.
            self.depot.note_trouble(hash, FileTrouble::Gone);
        } else {
            self.store.release(hash)?;
            self.depot.discard(holding);
        }
        self.show_content(hash)
    }

    // --- Timers ---------------------------------------------------------------

    /// Begins with whatever can begin, and tells how everything is going.
    pub(super) fn tick_files(&mut self, now: Instant) -> Result<(), StoreError> {
        if self.memory.seek.is_some_and(|due| due <= now) {
            self.memory.seek = None;
            if self.depot.is_waiting() {
                self.seek(None, None)?;
            }
        }
        self.tick_films(now)?;
        if self.depot.wake().is_none_or(|due| due > now) {
            return Ok(());
        }
        for hash in self.depot.due() {
            self.begin(hash)?;
        }
        for (draft, way) in self.depot.drafts() {
            self.emit(Event::Draft(draft, Draft::Packing(way)));
        }
        for hash in self.depot.look() {
            self.show_content(hash)?;
        }
        for (hash, parts) in self.depot.news() {
            self.tell_seekers(hash, &parts);
        }
        // Many people can have news at the same time, but nobody can read that fast.
        let is_due = |last: Instant| now.duration_since(last) >= TELL;
        let is_due = self.memory.detailed.is_none_or(is_due);
        if is_due {
            self.memory.detailed = Some(now);
            self.show_details()?;
            self.show_inside()?;
        }
        let watched = self.memory.followed.iter().map(|(_, hash, _)| *hash);
        let watched = watched.chain(self.memory.look.as_ref().map(Look::hash));
        let watched: Vec<BlobHash> = watched.collect();
        self.depot.go_on(&watched, !is_due);
        Ok(())
    }

    fn begin(&mut self, hash: BlobHash) -> Result<(), StoreError> {
        let first = self.store.attachments_of(hash)?.first().copied();
        let attached = match first {
            Some(of) => self.store.attached(of)?,
            None => None,
        };
        let holding = self.store.holding(hash)?;
        match (attached, holding) {
            (Some(attached), Some(holding)) if !holding.is_settled() => {
                // Everybody gets something else first, so that they can hand it to each other.
                let mut members = self.members(attached.conversation)?;
                members.retain(|peer| *peer != attached.author);
                members.sort_unstable();
                let place = members.iter().position(|peer| *peer == self.me);
                let start = place.unwrap_or(0) as f64 / members.len().max(1) as f64;
                let name = clean_name(&attached.file.name);
                self.depot.begin(holding, name, start);
            }
            _ => self.depot.drop_wish(hash),
        }
        Ok(())
    }

    /// Goes on with everything that had not arrived when LANlah was running the last time,
    /// and removes what was left behind.
    pub(super) fn resume_files(&mut self) -> Result<(), StoreError> {
        let holdings = self.store.all_holdings()?;
        for holding in &holdings {
            if holding.is_settled() {
                self.move_out(holding)?;
            } else if holding.place == Whereabouts::Watched {
                // Nobody watches it at the moment.
            } else if is_called_off(holding) {
                self.depot.trim(holding.clone());
            } else {
                self.depot.wish(holding);
            }
        }
        let paths = holdings.iter().map(|holding| PathBuf::from(&holding.path));
        let hashes = holdings.iter().map(|holding| holding.hash);
        self.depot.tidy(paths.collect(), hashes.collect());
        Ok(())
    }

    /// Files whose messages have arrived before an update come now, as if they were new.
    pub(super) fn take_over_files(&mut self) -> Result<(), StoreError> {
        let messages = self.store.taken_over();
        self.consider(&messages)
    }

    /// Writes down how far everything is before it comes to a stop. That waits for the disk, and a
    /// busy one can take longer than there is time. Then a large file would have to come again.
    pub(super) fn note_files(&mut self) -> Result<(), StoreError> {
        for (hash, bookmark) in self.depot.bookmarks() {
            self.write_bookmark(hash, bookmark)?;
        }
        Ok(())
    }

    /// Lets everything come to a stop, so that it can go on after the next start.
    pub(super) fn rest_files(&mut self) -> usize {
        self.depot.rest()
    }

    pub(super) fn goodbye() -> Instant {
        Instant::now() + GOODBYE
    }

    /// Removes files that no message needs any more, and those that are too many.
    pub(super) fn tidy_files(&mut self) -> Result<(), StoreError> {
        self.drop_orphans()?;
        self.store.forget_dropped()?;
        self.tidy_films()?;
        let most = bytes(self.settings.files.room);
        let usual = bytes(crate::settings::Files::default().room);
        for holding in self.store.excess(most, usual)? {
            let hash = holding.hash;
            self.give_up(holding)?;
            self.store.note_dropped(hash)?;
            self.show_content(hash)?;
        }
        Ok(())
    }

    /// Removes files that no message needs any more. What belongs to the user stays.
    pub(super) fn drop_orphans(&mut self) -> Result<(), StoreError> {
        for holding in self.store.orphans()? {
            if holding.is_settled() && holding.place == Whereabouts::Saved {
                self.store.release(holding.hash)?;
                self.depot.close(holding.hash);
            } else {
                self.give_up(holding)?;
            }
        }
        Ok(())
    }

    // --- Telling the interface ------------------------------------------------

    /// Tells what there is to know about the files of entries that are about to be shown.
    pub(super) fn show_files_of(&mut self, entries: &[Entry]) -> Result<(), StoreError> {
        let mut news = Vec::new();
        let mut here = Vec::new();
        let now = self.clock.now();
        let long_ago = now.shifted(-(USED.as_millis() as i64));
        for entry in entries {
            let Content::Message { attachments, .. } = &entry.content else {
                continue;
            };
            for (position, file) in attachments.iter().enumerate() {
                let of = AttachmentId {
                    message: entry.id,
                    position: position as u8,
                };
                news.push((of, self.info(of, file, entry.author)?));
                let mut hashes = vec![file.hash];
                // What a film looks like is a file of its own that nobody sees as one.
                let trailer = file.film.as_ref().and_then(|film| film.trailer);
                if trailer.is_some()
                    && let Some(attached) = self.store.attached(of.trailer())?
                {
                    let info = self.info(of.trailer(), &attached.file, entry.author)?;
                    news.push((of.trailer(), info));
                    hashes.push(attached.file.hash);
                }
                for hash in hashes {
                    if let Some(holding) = self.store.holding(hash)?
                        && holding.is_settled()
                    {
                        if holding.used < long_ago {
                            self.store.mark_used(hash, now)?;
                        }
                        here.push(holding);
                    }
                }
            }
        }
        if !news.is_empty() {
            self.emit(Event::Files(news));
        }
        self.look_after(here);
        Ok(())
    }

    /// Makes sure that files are still where they should be. The disk may take its time.
    fn look_after(&self, holdings: Vec<Holding>) {
        if holdings.is_empty() {
            return;
        }
        let reports = self.depot.reports();
        spawn_blocking(move || {
            for holding in holdings {
                let time = Instant::now();
                let report = if Path::new(&holding.path).exists() {
                    Report::Found(holding.hash, time)
                } else {
                    Report::Unreadable(holding.hash, time)
                };
                drop(reports.send(report));
            }
        });
    }

    fn show_files(&self, files: &[AttachmentId]) -> Result<(), StoreError> {
        let mut news = Vec::with_capacity(files.len());
        for of in files {
            if let Some(attached) = self.store.attached(*of)? {
                news.push((*of, self.info(*of, &attached.file, attached.author)?));
            }
        }
        if !news.is_empty() {
            self.emit(Event::Files(news));
        }
        Ok(())
    }

    /// The details of these files are shown from now on, and of no others.
    pub(super) fn follow_files(&mut self, files: Vec<AttachmentId>) -> Result<(), StoreError> {
        let mut before = std::mem::take(&mut self.memory.followed);
        let mut new = Vec::new();
        for of in files {
            if let Some(place) = before.iter().position(|(known, ..)| *known == of) {
                let known = before.swap_remove(place);
                self.memory.followed.push(known);
            } else if let Some(attached) = self.store.attached(of)? {
                let hash = attached.file.hash;
                self.memory.followed.push((of, hash, None));
                new.push(of);
            }
        }
        self.look_around(&new, None)?;
        let followed = self.memory.followed.iter();
        let hashes: HashSet<BlobHash> = followed.map(|(_, hash, _)| *hash).collect();
        self.memory.known.retain(|hash, _| hashes.contains(hash));
        self.memory.detailed = None;
        self.depot.hurry();
        Ok(())
    }

    /// Asks everybody whom it concerns how much they have of some files. `only` asks a single
    /// person.
    pub(super) fn look_around(
        &self,
        files: &[AttachmentId],
        only: Option<PeerId>,
    ) -> Result<(), StoreError> {
        let mut lists: HashMap<PeerId, Vec<AttachmentId>> = HashMap::new();
        for of in files {
            let Some(attached) = self.store.attached(*of)? else {
                continue;
            };
            for peer in self.concerned(&attached)? {
                if only.is_none_or(|only| only == peer) {
                    lists.entry(peer).or_default().push(*of);
                }
            }
        }
        for (peer, list) in lists {
            if let Some(session) = self.sessions.get(&peer) {
                for part in list.chunks(SOUGHT) {
                    session.link.send(&Control::Seek(part.to_vec()));
                }
            }
        }
        Ok(())
    }

    /// Everybody else who is there and could have something.
    fn concerned(&self, attached: &Attached) -> Result<Vec<PeerId>, StoreError> {
        let mut found = Vec::new();
        for peer in self.members(attached.conversation)? {
            let takes_files = self.sessions.get(&peer).is_some_and(Session::takes_files);
            if takes_files
                && self
                    .store
                    .access(attached.conversation, peer)?
                    .covers(attached.place)
            {
                found.push(peer);
            }
        }
        Ok(found)
    }

    /// Tells how the files get around whose details are shown.
    fn show_details(&mut self) -> Result<(), StoreError> {
        let mut news = Vec::new();
        for place in 0..self.memory.followed.len() {
            let (of, hash, told) = &self.memory.followed[place];
            let (of, hash) = (*of, *hash);
            let is_first = told.is_none();
            let Some(details) = self.details(of, hash)? else {
                continue;
            };
            let told = &mut self.memory.followed[place].2;
            if is_first || told.as_ref() != Some(&details) {
                *told = Some(details.clone());
                news.push((of, details));
            }
        }
        if !news.is_empty() {
            self.emit(Event::Details(news));
        }
        Ok(())
    }

    /// Everything there is to know about how something gets around.
    fn details(
        &mut self,
        of: AttachmentId,
        hash: BlobHash,
    ) -> Result<Option<FileDetails>, StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(None);
        };
        let file = &attached.file;
        let cut = Cut::of(file.size);
        let is_folder = matches!(file.media, Media::Folder { .. });
        let holding = self.store.holding(hash)?;
        let is_fine = self.depot.trouble(hash).is_none();
        let stock = self.depot.stock(hash);
        let bookmark = holding.as_ref().and_then(bookmark);
        let parts = match (&stock, &bookmark) {
            (Some(stock), _) => Some(stock.parts()),
            (None, Some(bookmark)) if bookmark.have().size() > 0 => Some(bookmark.have().size()),
            _ => (!is_folder).then(|| cut.count(file.size)),
        };
        let held = match (holding.filter(|_| is_fine), stock) {
            (None, _) => Held::Nothing,
            (Some(holding), _) if holding.is_complete() => Held::Everything,
            (Some(_), Some(stock)) => stock.have().held(OWN_ROWS),
            (Some(_), None) => {
                bookmark.map_or(Held::Nothing, |bookmark| bookmark.have().held(OWN_ROWS))
            }
        };
        let ledger = self.depot.ledger(hash);
        ledger.measure();
        let known = self.memory.known.get(&hash);
        let mut people = self.concerned(&attached)?;
        people.extend(ledger.people());
        people.extend(known.into_iter().flat_map(HashMap::keys));
        people.sort_unstable();
        people.dedup();
        let people = people.into_iter().filter(|peer| *peer != self.me);
        let people = people.map(|peer| Partner {
            peer,
            held: known
                .and_then(|known| known.get(&peer))
                .cloned()
                .unwrap_or_default(),
            gives: ledger.read(peer, Course::Here),
            takes: ledger.read(peer, Course::There),
        });
        Ok(Some(FileDetails {
            parts,
            part: cut.part(),
            held,
            time: ledger.spent(),
            people: people.collect(),
        }))
    }

    /// Tells what has become of something, wherever it was sent.
    pub(super) fn show_content(&self, hash: BlobHash) -> Result<(), StoreError> {
        self.show_files(&self.store.attachments_of(hash)?)
    }

    fn info(
        &self,
        of: AttachmentId,
        file: &Attachment,
        author: PeerId,
    ) -> Result<FileInfo, StoreError> {
        let standings = if file.is_once {
            self.store.standings(of)?
        } else {
            Vec::new()
        };
        let own = standings.iter().find(|(peer, _)| *peer == self.me);
        let own = own.map(|(_, standing)| *standing);
        let hash = file.hash;
        let holding = self.store.holding(hash)?;
        // What was only watched goes away again, so it is not here.
        let holding = holding.filter(|holding| holding.place != Whereabouts::Watched);
        let picked = holding.as_ref().and_then(|holding| {
            Some(Portion {
                files: picked(holding)?.count(),
                size: holding.room(),
            })
        });
        let state = match (holding, self.depot.trouble(hash)) {
            (Some(_), Some(trouble)) => FileState::Failed(trouble.clone()),
            (Some(holding), None) if holding.is_settled() => FileState::Here {
                path: PathBuf::from(holding.path),
                place: holding.place,
            },
            (Some(holding), None) => {
                let total = holding.room();
                let before = Way {
                    done: bookmark(&holding).map_or(0, |known| known.size(file.size).min(total)),
                    total,
                    ..Way::default()
                };
                match self.depot.way(hash) {
                    _ if holding.is_paused => FileState::Paused(before),
                    // Whoever had it may be gone. At the end, nobody is needed any more.
                    Some(way) if way.sources == 0 && way.done < way.total => {
                        FileState::Waiting(way)
                    }
                    Some(way) => FileState::Arriving(way),
                    None if self.depot.sources(hash) > 0 => FileState::Arriving(before),
                    None => FileState::Waiting(before),
                }
            }
            (None, _) if file.is_once && author != self.me => match own {
                Some(Standing::Allowed) => FileState::Away,
                Some(Standing::Asks) => FileState::Asked,
                Some(Standing::Refused) => FileState::Refused,
                Some(Standing::Served) | None => FileState::Missed,
            },
            (None, _) => FileState::Away,
        };
        let made_room = state == FileState::Away && self.store.was_dropped(hash)?;
        Ok(FileInfo {
            state,
            picked,
            standings,
            watched: self.watched(hash, file.size),
            made_room,
        })
    }
}

fn note(of: AttachmentId, attached: &Attached) -> FileNote {
    FileNote {
        of,
        name: attached.file.name.clone(),
        conversation: attached.conversation,
        place: attached.place,
    }
}

/// Everybody who stands to something in a certain way.
fn with(standings: &[(PeerId, Standing)], wanted: Standing) -> Vec<PeerId> {
    let standings = standings.iter();
    standings
        .filter(|(_, standing)| *standing == wanted)
        .map(|(peer, _)| *peer)
        .collect()
}
