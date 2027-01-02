//! Files: what is wanted, who has it, and what is on its way.
//!
//! Everything that takes a while happens in tasks of its own, which send a [`Report`] when
//! there is something to know. The actor decides who may have what, because it knows the
//! history and everybody who is connected.

mod brake;
mod demand;
mod glance;
mod handing;
mod haul;
mod ledger;
mod plan;
pub(crate) mod rack;

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use lanlah_files::{Origin, PackError, PartSet, Progress, Stock, StockError};
use lanlah_files::{clean_name, free_path, pack};
use lanlah_net::Link;
use lanlah_pictures::{Look, PictureError, Raw};
use lanlah_seal::SealError;
use lanlah_store::{Holding, Whereabouts};
use lanlah_wire::file::{AttachmentId, Held, Listing};
use lanlah_wire::id::{BlobHash, PeerId};
use lanlah_wire::op::{Attachment, Glimpse, Media, Timestamp};
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;
use tokio::time::Instant;

pub(crate) use self::brake::Brake;
pub(crate) use self::demand::Demand;
pub(crate) use self::handing::{Door, Goods, Inquiry};
pub(crate) use self::haul::{End, Settled};
pub(crate) use self::ledger::{Course, Ledger};
pub(crate) use self::rack::{Kind, Rack, picked, text_of};

use self::haul::{Haul, Job, Meter, Order};
use crate::films::{self, Booth, Piece, Screening};
use crate::{LuggageError, settings};

/// Files that LANlah keeps by itself are fetched so many at a time.
const KEPT_AT_ONCE: usize = 6;
/// Files that the user wants to have somewhere else are fetched so many at a time.
const SAVED_AT_ONCE: usize = 3;
/// How often anybody who waits for something is told how far it is.
pub(crate) const TELL: Duration = Duration::from_millis(250);
/// How often others are told what has arrived here.
const SHARE: Duration = Duration::from_millis(500);
/// How many rows of parts they are told about. The longest ones are the most useful.
pub(crate) const ROWS: usize = 100;
/// The same for something of which nothing arrives at the moment, so that this is only told
/// once.
pub(crate) const ALL_ROWS: usize = 10_000;
/// How long it takes until a speed counts fully.
const SMOOTH: Duration = Duration::from_secs(2);
/// Nobody looks into larger files to see whether they are pictures.
const LARGEST_PICTURE: u64 = 200 << 20;
/// Files that stay open for others.
const OPEN: usize = 32;
/// Files of which it is remembered what has moved.
const LEDGERS: usize = 500;

/// Something went wrong with a file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileTrouble {
    /// There is not enough space on the disk.
    Full,
    /// The disk cannot have files as large as this one.
    TooLarge,
    /// It is not there any more, or may not be read.
    Gone,
    /// It has changed since it was sent.
    Changed,
    /// There is more in the folder than LANlah can send at once.
    TooMuch,
    /// Nobody here can take a part out of this film.
    Uncut,
    /// Something else is wrong with the disk.
    Disk(String),
}

impl From<StockError> for FileTrouble {
    fn from(error: StockError) -> Self {
        match error {
            StockError::Full => Self::Full,
            StockError::TooLarge => Self::TooLarge,
            StockError::Missing => Self::Gone,
            StockError::Changed | StockError::Damaged => Self::Changed,
            other => Self::Disk(other.to_string()),
        }
    }
}

impl From<LuggageError> for FileTrouble {
    fn from(error: LuggageError) -> Self {
        match error {
            LuggageError::Seal(SealError::File(error)) => StockError::from(error).into(),
            other => Self::Disk(other.to_string()),
        }
    }
}

impl From<PackError> for FileTrouble {
    fn from(error: PackError) -> Self {
        match error {
            PackError::Changed(_) => Self::Changed,
            PackError::TooMuch => Self::TooMuch,
            PackError::Unreadable { .. } | PackError::Cancelled => Self::Gone,
        }
    }
}

/// How far a file has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// Bytes that are done.
    pub done: u64,
    /// All bytes.
    pub total: u64,
    /// Bytes per second at the moment.
    pub speed: u64,
    /// How many people it comes from at the moment.
    pub sources: usize,
}

/// Something that takes a while has got somewhere.
#[derive(Debug)]
pub(crate) enum Report {
    /// A file is ready to be sent, or cannot be.
    Packed(u64, Result<Box<Ready>, FileTrouble>),
    /// Somebody wants to have something.
    Inquiry(Inquiry),
    /// Something can be handed out.
    Opened(BlobHash, Arc<Stock>),
    /// What is in a folder, or nothing if somebody does not know.
    Listed(BlobHash, Option<Arc<Listing>>),
    /// Something that should be here is not, or not any more what it was. Somebody has begun to
    /// look for it at this time.
    Unreadable(BlobHash, Instant),
    /// Something begins to arrive.
    Receiving(BlobHash, Arc<Stock>),
    /// What has arrived so far was written down.
    Bookmark(BlobHash, Vec<u8>),
    /// Somebody does not have something after all, although the news with this number said so.
    Lost(BlobHash, PeerId, u64),
    /// Nothing more arrives of something.
    Ended(BlobHash, End),
    /// Only what is complete is left of a folder, or nothing at all.
    Trimmed(BlobHash, End),
    /// Something is where it should be.
    Found(BlobHash, Instant),
    /// A film is open, or cannot be. They are counted.
    Opening(u64, Result<Arc<Screening>, FileTrouble>),
    /// Something that the user wants to have has gone there from where it was only watched.
    Moved(BlobHash, Result<PathBuf, FileTrouble>),
    /// Something was copied for the user, or could not be.
    Copied(PathBuf, Result<(), FileTrouble>),
    /// Everything was packed for another computer, or could not be.
    TakenAlong(PathBuf, Result<(), FileTrouble>),
}

/// Something that is ready to be sent.
#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub(crate) file: Attachment,
    pub(crate) holding: Holding,
    /// What others see of it first, if it is a film.
    pub(crate) trailer: Option<Holding>,
}

/// Something that the user is about to send.
#[derive(Debug)]
struct Draft {
    progress: Arc<Progress>,
    ready: Option<Box<Ready>>,
    /// What the interface knows about it.
    told: Way,
}

/// Something that is on its way.
#[derive(Debug)]
struct Running {
    orders: mpsc::UnboundedSender<Order>,
    place: Whereabouts,
    total: u64,
    meter: Arc<Meter>,
    stock: Option<Arc<Stock>>,
    /// Whether it was told to stop.
    is_stopping: bool,
    /// Whether nobody wants what has come of it any more.
    is_dropped: bool,
    speed: f64,
    /// Bytes that had come at some time.
    before: (Instant, u64),
    /// What others know about what is here.
    told: u64,
}

/// Somebody who has something, or a part of it.
#[derive(Clone, Debug)]
pub(crate) struct Source {
    link: Link,
    /// What they know it as.
    of: AttachmentId,
    held: Held,
    /// The number of the news that say so. When something goes wrong with them, that only counts
    /// if they have not said anything newer since they were asked.
    news: u64,
}

/// Everybody who has something of a file.
type Sources = HashMap<PeerId, Source>;

/// Something that the user wants to have.
#[derive(Clone, Copy, Debug)]
struct Wish {
    place: Whereabouts,
    used: Timestamp,
    is_paused: bool,
}

pub(crate) struct Depot {
    rack: Rack,
    /// Where films are opened.
    booth: Booth,
    reports: mpsc::UnboundedSender<Report>,
    upload: Arc<Brake>,
    download: Arc<Brake>,
    /// Whether others are asked to hold back, because somebody shows something.
    gently: Arc<AtomicBool>,
    drafts: HashMap<u64, Draft>,
    /// Everything that is not here completely, although it should be.
    wishes: HashMap<BlobHash, Wish>,
    running: HashMap<BlobHash, Running>,
    /// What somebody watches while it arrives.
    demands: HashMap<BlobHash, Arc<Demand>>,
    /// What is being tidied up before anything else can happen to it.
    trimming: HashSet<BlobHash>,
    /// Who has something of what is wanted here.
    sources: HashMap<BlobHash, Sources>,
    /// How often anybody has said that they have something.
    news: u64,
    /// Who wants to know what is here.
    seekers: HashMap<BlobHash, HashMap<PeerId, AttachmentId>>,
    /// What cannot go on until the user has done something about it.
    troubles: HashMap<BlobHash, FileTrouble>,
    /// When somebody last looked for something that was not there at least once.
    looked: HashMap<BlobHash, Instant>,
    /// What others have asked for recently, what was used last at the end.
    open: Vec<(BlobHash, Arc<Stock>)>,
    /// What is being opened for them.
    doors: HashMap<BlobHash, Door>,
    /// What has moved of every file.
    ledgers: HashMap<BlobHash, Arc<Ledger>>,
    /// When there is something to tell.
    tell: Option<Instant>,
    /// When others are told what is here.
    share: Instant,
}

/// Bytes per second out of megabits per second, where nothing means that there is no limit.
fn rate(megabits: u16) -> Option<u64> {
    (megabits > 0).then(|| u64::from(megabits) * 1_000_000 / 8)
}

impl Depot {
    pub(crate) fn new(
        rack: Rack,
        booth: Booth,
        settings: &settings::Files,
        reports: mpsc::UnboundedSender<Report>,
    ) -> Self {
        Self {
            rack,
            booth,
            reports,
            upload: Arc::new(Brake::new(rate(settings.upload))),
            download: Arc::new(Brake::new(rate(settings.download))),
            gently: Arc::default(),
            drafts: HashMap::new(),
            wishes: HashMap::new(),
            running: HashMap::new(),
            demands: HashMap::new(),
            trimming: HashSet::new(),
            sources: HashMap::new(),
            news: 0,
            seekers: HashMap::new(),
            troubles: HashMap::new(),
            looked: HashMap::new(),
            open: Vec::new(),
            doors: HashMap::new(),
            ledgers: HashMap::new(),
            tell: None,
            share: Instant::now(),
        }
    }

    pub(crate) const fn rack(&self) -> &Rack {
        &self.rack
    }

    pub(crate) fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }

    pub(crate) fn configure(&self, settings: &settings::Files) {
        self.upload.set(rate(settings.upload));
        self.download.set(rate(settings.download));
    }

    /// Whether whoever hands something over should hold back from now on.
    pub(crate) fn ask_gently(&self, gently: bool) {
        self.gently.store(gently, Ordering::Relaxed);
    }

    /// Answers what somebody asks for from now on.
    pub(crate) fn listen(&self, link: Link) {
        let (rack, brake) = (self.rack.clone(), Arc::clone(&self.upload));
        tokio::spawn(handing::serve(link, rack, brake, self.reports.clone()));
    }

    /// When there is something to tell.
    pub(crate) const fn wake(&self) -> Option<Instant> {
        self.tell
    }

    /// Makes sure that whatever has changed is told soon.
    pub(crate) fn hurry(&mut self) {
        // Several things often change together.
        let soon = Instant::now() + Duration::from_millis(20);
        self.tell = Some(self.tell.map_or(soon, |tell| tell.min(soon)));
    }

    /// Plans the next time to tell something, if anything is going on. Somebody watches how
    /// some files get around, and may still have to hear the latest news about them.
    pub(crate) fn go_on(&mut self, watched: &[BlobHash], has_news: bool) {
        let is_packing = self.drafts.values().any(|draft| draft.ready.is_none());
        let is_busy = |hash| {
            self.ledgers
                .get(hash)
                .is_some_and(|ledger| ledger.is_busy())
        };
        let is_watched = watched.iter().any(|hash| has_news || is_busy(hash));
        let is_active = is_packing || is_watched || !self.running.is_empty();
        self.tell = is_active.then(|| Instant::now() + TELL);
    }

    // --- Drafts -------------------------------------------------------------------------

    /// Gets a file or folder ready for others. Whatever is smaller than `large` is copied, so
    /// that nothing the user does to it later matters.
    pub(crate) fn pack(&mut self, draft: u64, path: PathBuf, large: u64) {
        let booth = self.booth.clone();
        self.prepare(draft, move |rack, progress| {
            prepare(&path, false, large, rack, &booth, progress)
        });
    }

    /// Gets a picture ready for others that was copied from somewhere.
    pub(crate) fn pack_picture(&mut self, draft: u64, name: &str, picture: Arc<Raw>, large: u64) {
        let name = format!("{name}.jxl");
        let booth = self.booth.clone();
        self.prepare(draft, move |rack, progress| {
            let packed = lanlah_pictures::pack(&picture);
            let packed = packed.map_err(|error| FileTrouble::Disk(error.to_string()))?;
            let path = rack.place(&name);
            let written = || {
                fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
                fs::write(&path, packed)
            };
            let ready = written().map_err(|error| StockError::from(error).into());
            let ready = ready.and_then(|()| prepare(&path, true, large, rack, &booth, progress));
            if ready.is_err() {
                rack.clear(&path);
            }
            ready
        });
    }

    /// Gets a part of a film ready for others. If it is only sent once, it belongs to the user and
    /// goes to `folder`, because it may be larger than everything that is kept here.
    pub(crate) fn pack_part(
        &mut self,
        draft: u64,
        piece: Piece,
        name: &str,
        large: u64,
        folder: PathBuf,
    ) {
        let name = format!("{}.mp4", clean_name(name));
        let booth = self.booth.clone();
        self.prepare(draft, move |rack, progress| {
            let mut path = rack.place(&name);
            let ready = films::cut_out(&piece, &path, &booth, progress).and_then(|is_mp4| {
                if !is_mp4 {
                    let other = path.with_extension("mkv");
                    fs::rename(&path, &other).map_err(StockError::from)?;
                    path = other;
                }
                let mut ready = prepare(&path, true, large, rack, &booth, progress)?;
                if ready.file.is_once {
                    let to = move_to(rack, &path, &folder.join(&ready.file.name));
                    ready.holding.path = text_of(&to.map_err(StockError::from)?)?;
                    ready.holding.place = Whereabouts::Own;
                }
                Ok(ready)
            });
            if ready.is_err() {
                rack.clear(&path);
            }
            ready
        });
    }

    fn prepare(
        &mut self,
        draft: u64,
        work: impl FnOnce(&Rack, &Progress) -> Result<Ready, FileTrouble> + Send + 'static,
    ) {
        let progress = Arc::new(Progress::default());
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        let watched = Arc::clone(&progress);
        spawn_blocking(move || {
            let ready = work(&rack, &watched);
            if watched.is_cancelled() {
                if let Ok(ready) = ready {
                    discard(&rack, &ready.holding);
                    ready.trailer.iter().for_each(|own| discard(&rack, own));
                }
                return;
            }
            // The actor may be gone already.
            drop(reports.send(Report::Packed(draft, ready.map(Box::new))));
        });
        let draft_ = Draft {
            progress,
            ready: None,
            told: Way::default(),
        };
        if let Some(before) = self.drafts.insert(draft, draft_) {
            before.progress.cancel();
        }
        self.hurry();
    }

    /// A draft is ready. Returns `false` if the user does not want to send it any more.
    pub(crate) fn packed(&mut self, draft: u64, ready: Result<Box<Ready>, FileTrouble>) -> bool {
        match (self.drafts.get_mut(&draft), ready) {
            (Some(known), Ok(ready)) => {
                known.ready = Some(ready);
                true
            }
            (Some(_), Err(_)) => {
                self.drafts.remove(&draft);
                true
            }
            (None, Ok(ready)) => {
                self.forget(*ready);
                false
            }
            (None, Err(_)) => false,
        }
    }

    /// The user does not want to send something after all.
    pub(crate) fn unpack(&mut self, draft: u64) {
        if let Some(draft) = self.drafts.remove(&draft) {
            draft.progress.cancel();
            if let Some(ready) = draft.ready {
                self.forget(*ready);
            }
        }
    }

    /// Nobody is going to send this.
    fn forget(&mut self, ready: Ready) {
        self.discard(ready.holding);
        if let Some(trailer) = ready.trailer {
            self.discard(trailer);
        }
    }

    /// Takes drafts to send them. Returns nothing unless all of them are ready.
    pub(crate) fn take(&mut self, drafts: &[u64]) -> Option<Vec<Ready>> {
        let is_ready = |draft| {
            let draft: Option<&Draft> = self.drafts.get(draft);
            draft.is_some_and(|draft| draft.ready.is_some())
        };
        if !drafts.iter().all(is_ready) {
            return None;
        }
        let taken = drafts.iter().filter_map(|draft| self.drafts.remove(draft));
        Some(taken.filter_map(|draft| Some(*draft.ready?)).collect())
    }

    /// How far everything is that is being prepared, if that has changed.
    pub(crate) fn drafts(&mut self) -> Vec<(u64, Way)> {
        let mut news = Vec::new();
        for (number, draft) in &mut self.drafts {
            let way = Way {
                done: draft.progress.done(),
                total: draft.progress.total(),
                ..Way::default()
            };
            if draft.ready.is_none() && way != draft.told {
                draft.told = way;
                news.push((*number, way));
            }
        }
        news
    }

    // --- What is here -------------------------------------------------------------------

    /// Removes the files of something that is not needed any more. Those that belong to the
    /// user are left alone.
    pub(crate) fn discard(&mut self, holding: Holding) {
        self.close(holding.hash);
        let rack = self.rack.clone();
        spawn_blocking(move || discard(&rack, &holding));
    }

    /// Removes the files of something that the user does not want to have any more. Their
    /// originals are left alone.
    pub(crate) fn remove(&self, holding: Holding) {
        let rack = self.rack.clone();
        spawn_blocking(move || {
            if holding.place == Whereabouts::Saved
                && let Ok(stock) = rack.open(&holding)
            {
                stock.discard();
            }
            discard(&rack, &holding);
        });
    }

    /// Copies something to where the user wants to have it.
    pub(crate) fn copy(&self, holding: Holding, to: PathBuf) {
        self.save(to, move |rack, to| save(rack, &holding, to.to_owned()));
    }

    /// The same for a single file of a folder, by its position in the listing.
    pub(crate) fn copy_one(&mut self, holding: Holding, file: usize, to: PathBuf) {
        let stock = self.stock(holding.hash);
        self.save(to, move |rack, to| {
            let stock = match stock {
                Some(stock) => stock,
                None => Arc::new(rack.open(&holding)?),
            };
            Ok(stock.save(file, to)?)
        });
    }

    fn save(
        &self,
        to: PathBuf,
        work: impl FnOnce(&Rack, &Path) -> Result<PathBuf, FileTrouble> + Send + 'static,
    ) {
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        spawn_blocking(move || {
            let (path, result) = match work(&rack, &to) {
                Ok(path) => (path, Ok(())),
                Err(trouble) => (to, Err(trouble)),
            };
            drop(reports.send(Report::Copied(path, result)));
        });
    }

    /// Moves something out of the rack to where the user wants to have it, or next to that if there
    /// is something else already.
    pub(crate) fn move_out(&mut self, hash: BlobHash, path: PathBuf, to: PathBuf) {
        self.close(hash);
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        spawn_blocking(move || {
            let moved = move_to(&rack, &path, &to);
            let moved = moved.map_err(|error| StockError::from(error).into());
            drop(reports.send(Report::Moved(hash, moved)));
        });
    }

    /// Something that is already open.
    pub(crate) fn stock(&mut self, hash: BlobHash) -> Option<Arc<Stock>> {
        if let Some(stock) = self.running.get(&hash).and_then(|haul| haul.stock.clone()) {
            return Some(stock);
        }
        let place = self.open.iter().position(|(known, _)| *known == hash)?;
        let used = self.open.remove(place);
        let stock = Arc::clone(&used.1);
        self.open.push(used);
        Some(stock)
    }

    /// Opens something that is here, or of which something is.
    pub(crate) fn open(&self, holding: Holding) {
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        spawn_blocking(move || {
            let time = Instant::now();
            let report = match rack.open(&holding) {
                Ok(stock) => Report::Opened(holding.hash, Arc::new(stock)),
                Err(error) => {
                    tracing::warn!(%error, "a file cannot be opened");
                    Report::Unreadable(holding.hash, time)
                }
            };
            drop(reports.send(report));
        });
    }

    /// Something was opened that others want to have.
    pub(crate) fn opened(&mut self, hash: BlobHash, stock: Arc<Stock>) {
        self.close(hash);
        if self.open.len() == OPEN {
            self.open.remove(0);
        }
        self.open.push((hash, stock));
    }

    /// Something is not what it was. It has to be opened again.
    pub(crate) fn close(&mut self, hash: BlobHash) {
        self.open.retain(|(known, _)| *known != hash);
        self.doors.remove(&hash);
    }

    /// Something that is about to be opened.
    pub(crate) fn door(&mut self, hash: BlobHash) -> Door {
        Arc::clone(self.doors.entry(hash).or_default())
    }

    // --- What is in it ------------------------------------------------------------------

    /// Finds out whether it is known here what is in a folder.
    pub(crate) fn look_up(&self, kind: Kind) {
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        spawn_blocking(move || {
            let listing = rack.load(kind).map(Arc::new);
            drop(reports.send(Report::Listed(kind.hash, listing)));
        });
    }

    /// Asks somebody what is in a folder.
    pub(crate) fn ask_inside(&self, link: Link, of: AttachmentId, kind: Kind) {
        let (rack, brake) = (self.rack.clone(), Arc::clone(&self.download));
        let reports = self.reports.clone();
        tokio::spawn(glance::ask(link, of, kind, rack, brake, reports));
    }

    // --- Who wants what -----------------------------------------------------------------

    /// Somebody wants to know what is here of something, from now on.
    pub(crate) fn seek(&mut self, hash: BlobHash, peer: PeerId, of: AttachmentId) {
        self.seekers.entry(hash).or_default().insert(peer, of);
    }

    /// Everybody who wants to know what is here of something.
    pub(crate) fn seekers(&self, hash: BlobHash) -> Vec<(PeerId, AttachmentId)> {
        let seekers = self.seekers.get(&hash).into_iter().flatten();
        seekers.map(|(peer, of)| (*peer, *of)).collect()
    }

    /// Nobody has to be told anything any more, because everything is known.
    pub(crate) fn forget_seekers(&mut self, hash: BlobHash) {
        self.seekers.remove(&hash);
    }

    /// Somebody is not connected any more.
    pub(crate) fn lose(&mut self, peer: PeerId) {
        self.seekers.retain(|_, seekers| {
            seekers.remove(&peer);
            !seekers.is_empty()
        });
        let hashes: Vec<BlobHash> = self.sources.keys().copied().collect();
        for hash in hashes {
            self.lose_source(hash, peer);
        }
    }

    /// Somebody does not have something any more.
    pub(crate) fn lose_source(&mut self, hash: BlobHash, peer: PeerId) {
        let Some(sources) = self.sources.get_mut(&hash) else {
            return;
        };
        if sources.remove(&peer).is_none() {
            return;
        }
        if sources.is_empty() {
            self.sources.remove(&hash);
        }
        self.order(hash, Order::Lose(peer));
        self.hurry();
    }

    /// Somebody could not hand over what they have according to the news with this number. If
    /// they have said something newer since, they may just have got it back.
    pub(crate) fn doubt_source(&mut self, hash: BlobHash, peer: PeerId, news: u64) {
        let source = self.sources.get(&hash).and_then(|all| all.get(&peer));
        if source.is_some_and(|source| source.news == news) {
            self.lose_source(hash, peer);
        }
    }

    /// Somebody has something of what is wanted here.
    pub(crate) fn hear(&mut self, hash: BlobHash, link: &Link, of: AttachmentId, held: Held) {
        if held == Held::Nothing {
            self.lose_source(hash, link.peer());
            return;
        }
        self.news += 1;
        let source = Source {
            link: link.clone(),
            of,
            held,
            news: self.news,
        };
        let sources = self.sources.entry(hash).or_default();
        sources.insert(link.peer(), source.clone());
        self.order(hash, Order::Source(source));
        self.hurry();
    }

    /// How many people have something of it.
    pub(crate) fn sources(&self, hash: BlobHash) -> usize {
        self.sources.get(&hash).map_or(0, HashMap::len)
    }

    /// What has moved of something, for whoever wants to note more.
    pub(crate) fn ledger(&mut self, hash: BlobHash) -> Arc<Ledger> {
        if self.ledgers.len() >= LEDGERS && !self.ledgers.contains_key(&hash) {
            // Those that somebody holds are in use.
            self.ledgers
                .retain(|_, ledger| Arc::strong_count(ledger) > 1 || ledger.is_busy());
        }
        Arc::clone(self.ledgers.entry(hash).or_default())
    }

    /// Nobody has to know any more how something has got around.
    pub(crate) fn forget_ledger(&mut self, hash: BlobHash) {
        self.ledgers.remove(&hash);
    }

    // --- What is on its way -------------------------------------------------------------

    /// The user wants to have something.
    pub(crate) fn wish(&mut self, holding: &Holding) {
        let wish = Wish {
            place: holding.place,
            used: holding.used,
            is_paused: holding.is_paused,
        };
        self.wishes.insert(holding.hash, wish);
        self.hurry();
    }

    /// Whether something is wanted and not here yet.
    pub(crate) fn is_wanted(&self, hash: BlobHash) -> bool {
        self.wishes.contains_key(&hash)
    }

    /// Whether there is anything to wait for that nobody has at the moment.
    pub(crate) fn is_waiting(&self) -> bool {
        let mut wishes = self.wishes.iter();
        wishes.any(|(hash, wish)| !wish.is_paused && !self.sources.contains_key(hash))
    }

    /// Something is not wanted any more, or it is here. Whatever is on its way stops, and
    /// nothing is left of it.
    pub(crate) fn drop_wish(&mut self, hash: BlobHash) {
        self.wishes.remove(&hash);
        self.stop_watching(hash);
        self.sources.remove(&hash);
        self.troubles.remove(&hash);
        self.stop(hash, true);
        self.hurry();
    }

    /// Something that was wanted is here.
    pub(crate) fn fulfilled(&mut self, hash: BlobHash) {
        self.wishes.remove(&hash);
        self.sources.remove(&hash);
        self.troubles.remove(&hash);
        // Whoever has missed it before that does not know.
        if let Some(last) = self.looked.get_mut(&hash) {
            *last = Instant::now();
        }
    }

    /// The user begins to watch something that is not here completely. What they look at comes
    /// first. If nobody has asked for the file itself, nothing else comes.
    pub(crate) fn watch(&mut self, hash: BlobHash, demand: Arc<Demand>) {
        self.order(hash, Order::Watch(Some(Arc::clone(&demand))));
        if let Some(before) = self.demands.insert(hash, demand) {
            before.give_up();
        }
        self.troubles.remove(&hash);
        let wish = self.wishes.entry(hash).or_insert(Wish {
            place: Whereabouts::Watched,
            used: Timestamp::now(),
            is_paused: true,
        });
        if wish.is_paused {
            (wish.place, wish.is_paused) = (Whereabouts::Watched, false);
        }
        self.hurry();
    }

    /// Lets somebody watch what has come of something before, even if nobody has the rest at the
    /// moment.
    pub(crate) fn supply(&mut self, holding: Holding, demand: &Arc<Demand>) {
        if let Some(stock) = self.stock(holding.hash) {
            return demand.supply_first(stock);
        }
        let (rack, demand) = (self.rack.clone(), Arc::clone(demand));
        spawn_blocking(move || {
            if let Ok(stock) = rack.open(&holding) {
                demand.supply_first(Arc::new(stock));
            }
        });
    }

    /// The user does not watch something any more.
    pub(crate) fn stop_watching(&mut self, hash: BlobHash) {
        let Some(demand) = self.demands.remove(&hash) else {
            return;
        };
        demand.give_up();
        let is_all = |wish: &Wish| wish.place == Whereabouts::Watched;
        if self.wishes.get(&hash).is_some_and(is_all) {
            self.wishes.remove(&hash);
            self.sources.remove(&hash);
            self.stop(hash, false);
        } else {
            self.order(hash, Order::Watch(None));
        }
        self.hurry();
    }

    /// The user wants to have all of something that they have only watched until now, or the other
    /// way round.
    pub(crate) fn change_place(&mut self, hash: BlobHash, place: Whereabouts) {
        if let Some(wish) = self.wishes.get_mut(&hash) {
            wish.place = place;
        }
        if let Some(running) = self.running.get_mut(&hash) {
            running.place = place;
        }
        self.order(hash, Order::Keep(place));
        self.hurry();
    }

    /// The user wants something to wait, or to go on.
    pub(crate) fn pause(&mut self, hash: BlobHash, is_paused: bool) {
        if let Some(wish) = self.wishes.get_mut(&hash) {
            wish.is_paused = is_paused;
        }
        self.troubles.remove(&hash);
        if is_paused {
            self.stop(hash, false);
        }
        self.hurry();
    }

    /// The user has picked something else out of a folder.
    pub(crate) fn pick(&mut self, holding: &Holding) {
        self.order(holding.hash, Order::Pick(picked(holding)));
        if let Some(running) = self.running.get_mut(&holding.hash) {
            running.total = holding.room();
        }
    }

    /// Removes everything of a folder that is not complete. Nothing of it may be on its way.
    pub(crate) fn trim(&mut self, holding: Holding) {
        let hash = holding.hash;
        self.wishes.remove(&hash);
        self.close(hash);
        self.trimming.insert(hash);
        let (rack, reports) = (self.rack.clone(), self.reports.clone());
        spawn_blocking(move || {
            drop(reports.send(Report::Trimmed(hash, trim(&rack, &holding))));
        });
    }

    /// Deletes what has arrived of something that nobody wants any more. If somebody wants it
    /// again, it begins after that.
    fn clear_away(&mut self, hash: BlobHash, stock: Arc<Stock>) {
        self.trimming.insert(hash);
        let reports = self.reports.clone();
        spawn_blocking(move || {
            stock.discard();
            drop(reports.send(Report::Trimmed(hash, End::Dropped)));
        });
    }

    /// Something is tidied up.
    pub(crate) fn trimmed(&mut self, hash: BlobHash) {
        self.trimming.remove(&hash);
        self.hurry();
    }

    /// Whether something is on its way, or about to stop.
    pub(crate) fn is_running(&self, hash: BlobHash) -> bool {
        self.running.contains_key(&hash)
    }

    /// Whether nobody wants any more what is still on its way.
    pub(crate) fn is_dropped(&self, hash: BlobHash) -> bool {
        let running = self.running.get(&hash);
        running.is_some_and(|running| running.is_dropped)
    }

    fn stop(&mut self, hash: BlobHash, is_dropped: bool) {
        self.order(hash, Order::Stop(is_dropped));
        if let Some(running) = self.running.get_mut(&hash) {
            running.is_stopping = true;
            running.is_dropped |= is_dropped;
        }
    }

    /// How far everything is that is arriving, as far as that can be said at once.
    pub(crate) fn bookmarks(&self) -> Vec<(BlobHash, Vec<u8>)> {
        let arriving = self
            .running
            .iter()
            .filter(|(_, running)| !running.is_dropped);
        let bookmarks = arriving.filter_map(|(hash, running)| {
            let stock = running.stock.as_ref()?;
            Some((*hash, stock.hasty_bookmark().encode()))
        });
        bookmarks.collect()
    }

    /// Tells everything to stop, so that it can go on after the next start. Returns how many
    /// there are to wait for.
    pub(crate) fn rest(&mut self) -> usize {
        for draft in self.drafts.values() {
            draft.progress.cancel();
        }
        for hash in self.running.keys().copied().collect::<Vec<_>>() {
            self.stop(hash, false);
        }
        self.running.len()
    }

    fn order(&self, hash: BlobHash, order: Order) {
        if let Some(running) = self.running.get(&hash) {
            // It may just have ended by itself.
            drop(running.orders.send(order));
        }
    }

    /// What is wrong with something that cannot go on.
    pub(crate) fn trouble(&self, hash: BlobHash) -> Option<&FileTrouble> {
        self.troubles.get(&hash)
    }

    /// Whether nobody has looked for something since this time. Several look at once, some of
    /// them take long, and what was seen last counts, not what is reported last.
    pub(crate) fn is_latest(&mut self, hash: BlobHash, time: Instant) -> bool {
        let last = self.looked.entry(hash).or_insert(time);
        *last = time.max(*last);
        *last == time
    }

    /// Something cannot go on until the user does something about it.
    pub(crate) fn note_trouble(&mut self, hash: BlobHash, trouble: FileTrouble) {
        self.troubles.insert(hash, trouble);
    }

    /// Something is all right again. Returns whether it was not before.
    pub(crate) fn clear_trouble(&mut self, hash: BlobHash) -> bool {
        self.troubles.remove(&hash).is_some()
    }

    /// What could begin to arrive now: those that somebody has and for which it is their turn.
    pub(crate) fn due(&self) -> Vec<BlobHash> {
        let count = |place| {
            let running = self.running.values();
            running.filter(|haul| haul.place == place).count()
        };
        let mut due = Vec::new();
        // Nobody who watches something waits until others are done.
        for (place, most) in [
            (Whereabouts::Watched, usize::MAX),
            (Whereabouts::Kept, KEPT_AT_ONCE),
            (Whereabouts::Saved, SAVED_AT_ONCE),
        ] {
            let free = most.saturating_sub(count(place));
            let mut waiting: Vec<_> = self
                .wishes
                .iter()
                .filter(|(hash, wish)| {
                    wish.place == place
                        && !wish.is_paused
                        && !self.running.contains_key(*hash)
                        && !self.trimming.contains(*hash)
                        && !self.troubles.contains_key(*hash)
                        && self.sources.contains_key(*hash)
                })
                .collect();
            // What is new is looked at first.
            waiting.sort_unstable_by_key(|(hash, wish)| (std::cmp::Reverse(wish.used), **hash));
            due.extend(waiting.into_iter().take(free).map(|(hash, _)| *hash));
        }
        due
    }

    /// Begins to fetch something, or goes on with it. Everybody should begin at another
    /// `start`, from 0 to 1.
    pub(crate) fn begin(&mut self, holding: Holding, name: String, start: f64) {
        let hash = holding.hash;
        // From now on, whoever knows what is here is the one that writes it.
        self.close(hash);
        let (orders, receiver) = mpsc::unbounded_channel();
        let meter = Arc::new(Meter::default());
        let ledger = self.ledger(hash);
        ledger.fetch(true);
        let wish = self.wishes.get(&hash).map(|wish| wish.place);
        let (place, total) = (wish.unwrap_or(holding.place), holding.room());
        let haul = Haul {
            job: Job {
                kind: Kind::from(&holding),
                name,
                place,
                picked: picked(&holding),
                path: PathBuf::from(holding.path),
                bookmark: holding.bookmark.unwrap_or_default(),
                start,
            },
            rack: self.rack.clone(),
            orders: receiver,
            reports: self.reports.clone(),
            meter: Arc::clone(&meter),
            brake: Arc::clone(&self.download),
            gently: Arc::clone(&self.gently),
            ledger,
            sources: self.sources.get(&hash).cloned().unwrap_or_default(),
            demand: self.demands.get(&hash).cloned(),
        };
        tokio::spawn(haul.run());
        let running = Running {
            orders,
            place,
            total,
            meter,
            stock: None,
            is_stopping: false,
            is_dropped: false,
            speed: 0.0,
            before: (Instant::now(), 0),
            told: 0,
        };
        self.running.insert(hash, running);
        self.hurry();
    }

    /// Something begins to arrive.
    pub(crate) fn receiving(&mut self, hash: BlobHash, stock: Arc<Stock>) {
        if let Some(running) = self.running.get_mut(&hash) {
            running.stock = Some(stock);
        }
    }

    /// Nothing more arrives of something. Returns what can be handed out of it, and what has
    /// become of it.
    pub(crate) fn ended(&mut self, hash: BlobHash, end: End) -> (Option<Arc<Stock>>, End) {
        self.hurry();
        self.ledger(hash).fetch(false);
        if let (End::Failed(..), Some(demand)) = (&end, self.demands.get(&hash)) {
            demand.give_up();
        }
        match self.running.remove(&hash) {
            Some(running) if running.is_dropped => {
                // It may have come to its end before it heard of that, for instance because it was
                // told to wait. Then everything still lies there.
                let left = running.stock.filter(|_| !matches!(end, End::Dropped));
                if let Some(stock) = left {
                    self.clear_away(hash, stock);
                }
                // Whoever wants it again since then gets it anew.
                (None, End::Dropped)
            }
            Some(running) => {
                // Somebody may have begun to watch it again in the last moment.
                let demand = self.demands.get(&hash).zip(running.stock.as_ref());
                if let Some((demand, stock)) = demand {
                    demand.supply(Arc::clone(stock));
                }
                (running.stock, end)
            }
            None => (None, end),
        }
    }

    /// How far something is, unless it is about to stop.
    pub(crate) fn way(&self, hash: BlobHash) -> Option<Way> {
        let running = self.running.get(&hash)?;
        (!running.is_stopping).then(|| Way {
            done: running
                .meter
                .done
                .load(Ordering::Relaxed)
                .min(running.total),
            total: running.total,
            speed: running.speed as u64,
            sources: self.sources(hash),
        })
    }

    /// Looks how fast everything arrives. Returns what is on its way.
    pub(crate) fn look(&mut self) -> Vec<BlobHash> {
        let now = Instant::now();
        for running in self.running.values_mut() {
            let moved = running.meter.moved.load(Ordering::Relaxed);
            let (since, before) = running.before;
            let time = now.duration_since(since);
            if time < TELL / 2 {
                continue;
            }
            let speed = (moved - before) as f64 / time.as_secs_f64();
            running.speed = if running.speed == 0.0 {
                speed
            } else {
                let share = (time.as_secs_f64() / SMOOTH.as_secs_f64()).min(1.0);
                running.speed + (speed - running.speed) * share
            };
            running.before = (now, moved);
        }
        self.running.keys().copied().collect()
    }

    /// What others have to be told about what has arrived here, now and then.
    pub(crate) fn news(&mut self) -> Vec<(BlobHash, Held)> {
        let now = Instant::now();
        if now < self.share {
            return Vec::new();
        }
        self.share = now + SHARE;
        let mut news = Vec::new();
        for (hash, running) in &mut self.running {
            if !self.seekers.contains_key(hash) {
                continue;
            }
            let Some(stock) = &running.stock else {
                continue;
            };
            let have = stock.have();
            if have.count() != running.told {
                running.told = have.count();
                news.push((*hash, have.held(ROWS)));
            }
        }
        news
    }

    /// Removes whatever nobody knows any more, some time after the start.
    pub(crate) fn tidy(&self, paths: HashSet<PathBuf>, hashes: HashSet<BlobHash>) {
        let (rack, last) = (self.rack.clone(), self.rack.last());
        spawn_blocking(move || rack.tidy(&paths, &hashes, last));
    }
}

/// Moves something out of the rack, and returns where it is then: if there is something else
/// already, it gets another name.
fn move_to(rack: &Rack, from: &Path, to: &Path) -> io::Result<PathBuf> {
    let folder = to.parent().unwrap_or(Path::new(""));
    let name = to.file_name().and_then(OsStr::to_str).unwrap_or("film");
    fs::create_dir_all(folder)?;
    let to = free_path(folder, name, false);
    // That only works on the same disk.
    if fs::rename(from, &to).is_err() {
        fs::copy(from, &to)?;
    }
    rack.clear(from);
    Ok(to)
}

/// Copies something to where the user wants to have it, and returns where it is.
fn save(rack: &Rack, holding: &Holding, to: PathBuf) -> Result<PathBuf, FileTrouble> {
    let ending = |path: &Path| path.extension().map(OsStr::to_ascii_lowercase);
    let own = Path::new(&holding.path);
    if !holding.is_folder
        && ending(own).is_some_and(|ending| ending == "jxl")
        && ending(&to).is_some_and(|ending| ending == "png")
    {
        // Not every program knows JPEG XL yet.
        let png = lanlah_pictures::to_png(own).map_err(|error| match error {
            PictureError::File(error) => StockError::from(error).into(),
            _ => FileTrouble::Changed,
        })?;
        fs::write(&to, png).map_err(StockError::from)?;
        return Ok(to);
    }
    let copy = rack::copy(&rack.open(holding)?, to.clone(), &Progress::default())?;
    Ok(copy.map_or(to, |copy| copy.root()))
}

/// Keeps what others see of a film first. Returns what has to be said about that.
fn keep_trailer(rack: &Rack, content: &[u8]) -> Result<Holding, FileTrouble> {
    let path = rack.place("trailer");
    fs::create_dir_all(path.parent().unwrap_or(Path::new(""))).map_err(StockError::from)?;
    fs::write(&path, content).map_err(StockError::from)?;
    let packed = pack(&path, &Progress::default())?;
    let kind = Kind {
        hash: packed.hash,
        is_folder: false,
        size: packed.listing.size(),
    };
    rack.save(kind, &packed.listing).map_err(StockError::from)?;
    Ok(Holding {
        hash: packed.hash,
        is_folder: false,
        size: kind.size,
        place: Whereabouts::Kept,
        path: text_of(&path)?,
        bookmark: None,
        picked: None,
        is_paused: false,
        used: Timestamp::now(),
    })
}

/// Gets a file or folder ready for others. If it `is_placed`, it is in the rack already.
fn prepare(
    path: &Path,
    is_placed: bool,
    large: u64,
    rack: &Rack,
    booth: &Booth,
    progress: &Progress,
) -> Result<Ready, FileTrouble> {
    let is_film = path.is_file() && path.to_str().is_some_and(films::is_film);
    // Both take a while, and read the same.
    let (packed, film) = thread::scope(|scope| {
        let film = is_film.then(|| scope.spawn(|| films::describe(path, booth)));
        let packed = pack(path, progress);
        (packed, film.and_then(|film| film.join().ok().flatten()))
    });
    let packed = packed?;
    let (mut film, trailer) = film.map_or((None, None), |(film, trailer)| (Some(film), trailer));
    let trailer = trailer.and_then(|content| keep_trailer(rack, &content).ok());
    if let (Some(film), Some(trailer)) = (&mut film, &trailer) {
        film.trailer = Some((trailer.hash, trailer.size as u32));
    }
    let size = packed.listing.size();
    let kind = Kind {
        hash: packed.hash,
        is_folder: packed.is_folder,
        size,
    };
    rack.save(kind, &packed.listing).map_err(StockError::from)?;
    let media = if packed.is_folder {
        let files = packed.listing.files.len() as u32;
        Media::Folder { files }
    } else {
        picture(path, size).unwrap_or(Media::File)
    };
    let is_once = size >= large;
    let listing = Arc::new(packed.listing);
    let own = Stock::complete(listing, path.to_owned(), packed.is_folder, Origin::Own);
    let (place, path) = if is_placed {
        (Whereabouts::Kept, path.to_owned())
    } else if is_once {
        (
            Whereabouts::Own,
            std::path::absolute(path).map_err(StockError::from)?,
        )
    } else {
        let copied = rack::copy(&own, rack.place(&packed.name), progress)?;
        let copied = copied.ok_or(FileTrouble::Gone)?;
        (Whereabouts::Kept, copied.root())
    };
    let holding = Holding {
        hash: packed.hash,
        is_folder: packed.is_folder,
        size,
        place,
        path: text_of(&path)?,
        bookmark: None,
        picked: None,
        is_paused: false,
        used: Timestamp::now(),
    };
    let file = Attachment {
        hash: packed.hash,
        name: packed.name,
        size,
        media,
        is_once,
        film,
    };
    Ok(Ready {
        file,
        holding,
        trailer,
    })
}

/// What others should know about a picture, if it is one.
fn picture(path: &Path, size: u64) -> Option<Media> {
    let Look {
        width,
        height,
        blur,
    } = (size <= LARGEST_PICTURE)
        .then(|| lanlah_pictures::look(path))
        .flatten()?;
    Some(Media::Image {
        width,
        height,
        preview: Glimpse { blur }.encode(),
    })
}

/// Removes everything of a folder that is not complete, and all of anything else.
pub(crate) fn trim(rack: &Rack, holding: &Holding) -> End {
    let end = rack.open(holding).map_or(End::Dropped, |stock| {
        if !holding.is_folder {
            stock.discard();
            return End::Dropped;
        }
        let nothing = PartSet::none(stock.listing().files.len() as u64);
        if let Err(error) = stock.choose(Some(&nothing)) {
            tracing::warn!(%error, "a folder could not be tidied up");
        }
        match Settled::of(&stock, picked(holding)) {
            Some(left) if left.files.count() > 0 => End::Settled(left.into()),
            Some(_) => {
                stock.discard();
                End::Dropped
            }
            None => End::Done(stock.root()),
        }
    });
    if matches!(end, End::Dropped) {
        discard(rack, holding);
    }
    end
}

fn discard(rack: &Rack, holding: &Holding) {
    if holding.place != Whereabouts::Own {
        rack.clear(Path::new(&holding.path));
    }
}
