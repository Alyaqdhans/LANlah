//! Fetches a file from everybody who has some of it.
//!
//! Every haul is a task of its own. It is told who has what, asks as many people at once as
//! there are, writes down now and then how far it has come, and says how it has ended.
//!
//! If somebody watches what it fetches, what they look at comes first, see [`Demand`]. If they only
//! watch it, nothing else comes.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use lanlah_files::{Bookmark, PartSet, Stock, StockError, free_path};
use lanlah_net::{Hangup, Link, Reply};
use lanlah_store::Whereabouts;
use lanlah_wire::file::{AttachmentId, COMING, Listing, Request};
use lanlah_wire::id::PeerId;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::{AbortHandle, JoinHandle, JoinSet, spawn_blocking};
use tokio::time::{Instant, MissedTickBehavior};

use super::brake::Brake;
use super::demand::Demand;
use super::ledger::{Course, Ledger, Passage};
use super::plan::Plan;
use super::rack::{Kind, Rack};
use super::{FileTrouble, Report, Source};

/// Bytes that are taken from the network at once.
const PIECE: usize = 64 * 1024;
/// After this time without anything, nothing more is expected of a question.
const PATIENCE: Duration = Duration::from_secs(60);
/// How often in a row somebody may fail before they are not asked any more.
const FAILURES: u32 = 5;
/// How often it is written down how far everything has come.
const BOOKMARK: Duration = Duration::from_secs(15);
/// How often a haul looks whether there is something else to do.
const LOOK: Duration = Duration::from_millis(250);
/// Parts that are written at the same time at most.
const WRITING: u32 = 64;

/// What is fetched, and where to.
#[derive(Debug)]
pub(super) struct Job {
    pub(super) kind: Kind,
    /// Its name, unless it is already clear what it is called here.
    pub(super) name: String,
    pub(super) place: Whereabouts,
    pub(super) path: PathBuf,
    /// What has arrived before.
    pub(super) bookmark: Vec<u8>,
    /// Which files of a folder are wanted, if that is not all of them.
    pub(super) picked: Option<PartSet>,
    /// Where to begin, from 0 to 1. That should be somewhere else for everybody.
    pub(super) start: f64,
}

/// What a haul is told.
#[derive(Debug)]
pub(super) enum Order {
    /// Somebody has some of it.
    Source(Source),
    /// Somebody is gone or has nothing any more.
    Lose(PeerId),
    /// Other files of the folder are wanted from now on.
    Pick(Option<PartSet>),
    /// Somebody watches it from now on, or nobody does.
    Watch(Option<Arc<Demand>>),
    /// All of it is wanted from now on, for this kind of place. Until now, somebody has only watched
    /// it.
    Keep(Whereabouts),
    /// Stop. What has arrived stays, unless it is `true` that nobody wants it any more.
    Stop(bool),
}

/// How a haul has ended.
#[derive(Debug)]
pub(crate) enum End {
    /// Everything is there, under this path.
    Done(PathBuf),
    /// The same for whatever was wanted of a folder.
    Settled(Box<Settled>),
    /// It was told to stop, and what has arrived can be used later.
    Stopped(Vec<u8>),
    /// It was told to stop, and nothing of it is left.
    Dropped,
    /// It cannot go on.
    Failed(FileTrouble, Vec<u8>),
}

/// Everything is there that was wanted of a folder.
#[derive(Debug)]
pub(crate) struct Settled {
    pub(crate) path: PathBuf,
    pub(crate) bookmark: Vec<u8>,
    /// What was wanted.
    pub(crate) wanted: Option<PartSet>,
    /// The files that are there, and how many bytes they have.
    pub(crate) files: PartSet,
    pub(crate) size: u64,
}

impl Settled {
    /// Finds out what is there. Whoever asks has made sure that nothing else is wanted.
    /// Returns nothing if the folder is complete.
    pub(super) fn of(stock: &Stock, wanted: Option<PartSet>) -> Option<Self> {
        Some(Self {
            files: stock.choice()?,
            path: stock.root(),
            bookmark: written(stock, true),
            wanted,
            size: stock.size(),
        })
    }
}

/// How far a haul has come, for whoever wants to know.
#[derive(Debug, Default)]
pub(super) struct Meter {
    /// Bytes that are there or on their way to the disk.
    pub(super) done: AtomicU64,
    /// Bytes that have come through the network, whether or not they were of any use.
    pub(super) moved: AtomicU64,
}

/// Bytes of a part that has not arrived completely. They do not count if it never does.
struct Pending<'a> {
    meter: &'a Meter,
    bytes: u64,
}

impl Pending<'_> {
    fn add(&mut self, bytes: usize) {
        self.bytes += bytes as u64;
        self.meter.done.fetch_add(bytes as u64, Ordering::Relaxed);
        self.meter.moved.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    fn arrived(mut self) {
        self.bytes = 0;
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.meter.done.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// Why a question was not answered.
#[derive(Debug)]
pub(super) enum Failure {
    /// Somebody has hung up.
    Gone,
    /// They do not have it, or this user may not have it.
    Missing,
    /// What they have sent is not what it should be.
    Damaged,
    /// Something is wrong on this computer.
    Own(StockError),
}

impl From<Hangup> for Failure {
    fn from(_: Hangup) -> Self {
        Self::Gone
    }
}

impl From<StockError> for Failure {
    fn from(error: StockError) -> Self {
        match error {
            StockError::Damaged => Self::Damaged,
            error => Self::Own(error),
        }
    }
}

/// A part that is on the disk.
struct Arrived {
    part: u64,
    from: PeerId,
    /// Whether there is nothing left to do.
    is_last: bool,
}

/// An answer on its way.
struct Incoming<'a> {
    reply: Reply,
    meter: &'a Meter,
    brake: &'a Brake,
    /// Notes whatever comes, if it is a part of a file.
    passage: Option<&'a Passage>,
}

impl<'a> Incoming<'a> {
    async fn ask(
        link: &Link,
        request: &Request,
        meter: &'a Meter,
        brake: &'a Brake,
        passage: Option<&'a Passage>,
    ) -> Result<Self, Failure> {
        let question = postcard::to_stdvec(request).map_err(|_impossible| Failure::Gone)?;
        let mut reply = link.ask(question.into()).await?;
        let first = tokio::time::timeout(PATIENCE, reply.next(1)).await;
        match first.map_err(|_too_slow| Failure::Gone)??.as_deref() {
            Some([COMING]) => Ok(Self {
                reply,
                meter,
                brake,
                passage,
            }),
            _ => Err(Failure::Missing),
        }
    }

    /// Waits for the next so many bytes.
    async fn take(&mut self, size: usize) -> Result<Bytes, Failure> {
        let mut pending = Pending {
            meter: self.meter,
            bytes: 0,
        };
        let mut content = BytesMut::with_capacity(size);
        while content.len() < size {
            let most = (size - content.len()).min(PIECE);
            let piece = tokio::time::timeout(PATIENCE, self.reply.next(most)).await;
            let piece = piece.map_err(|_too_slow| Failure::Gone)??;
            let piece = piece.ok_or(Failure::Gone)?;
            self.brake.pass(piece.len()).await;
            pending.add(piece.len());
            if let Some(passage) = self.passage {
                passage.add(piece.len());
            }
            content.extend_from_slice(&piece);
        }
        pending.arrived();
        Ok(content.freeze())
    }
}

/// Asks somebody what is in it.
pub(super) async fn ask_for_listing(
    link: Link,
    of: AttachmentId,
    kind: Kind,
    brake: Arc<Brake>,
) -> Result<Listing, Failure> {
    // It is not a part of what was sent.
    let meter = Meter::default();
    let mut answer = Incoming::ask(&link, &Request::Listing(of), &meter, &brake, None).await?;
    let mut content = BytesMut::new();
    loop {
        let piece = tokio::time::timeout(PATIENCE, answer.reply.next(PIECE)).await;
        let Some(piece) = piece.map_err(|_too_slow| Failure::Gone)?? else {
            break;
        };
        content.extend_from_slice(&piece);
        if content.len() > kind.listing_size() {
            return Err(Failure::Damaged);
        }
    }
    let read = spawn_blocking(move || kind.read(&content)).await;
    read.ok().flatten().ok_or(Failure::Damaged)
}

/// Asks somebody for parts that follow each other.
async fn ask_for_parts(
    link: Link,
    of: AttachmentId,
    parts: Range<u64>,
    tools: Tools,
) -> Result<(), Failure> {
    let Tools {
        stock,
        meter,
        brake,
        gently,
        ledger,
        writing,
        arrived,
    } = tools;
    let request = Request::Parts {
        of,
        first: parts.start,
        count: (parts.end - parts.start) as u32,
        gently: gently.load(Ordering::Relaxed),
    };
    let from = link.peer();
    let passage = ledger.note(from, Course::Here, parts.clone());
    let mut answer = Incoming::ask(&link, &request, &meter, &brake, Some(&passage)).await?;
    // While a part is being written, the next one can already arrive.
    let mut before: Option<JoinHandle<Result<(), StockError>>> = None;
    for part in parts {
        let content = answer.take(stock.part_size(part)).await?;
        passage.arrived();
        if let Some(before) = before.take() {
            before.await.map_err(|_stopped| Failure::Gone)??;
        }
        let permit = Arc::clone(&writing).acquire_owned().await;
        let permit = permit.map_err(|_stopped| Failure::Gone)?;
        let (stock, arrived) = (Arc::clone(&stock), arrived.clone());
        before = Some(spawn_blocking(move || {
            let is_last = stock.write(part, &content)?;
            // Nobody listens any more if it was told to stop.
            drop(arrived.send(Arrived {
                part,
                from,
                is_last,
            }));
            drop(permit);
            Ok(())
        }));
    }
    if let Some(before) = before {
        before.await.map_err(|_stopped| Failure::Gone)??;
    }
    Ok(())
}

/// What everybody needs who fetches a row of parts.
#[derive(Clone)]
struct Tools {
    stock: Arc<Stock>,
    meter: Arc<Meter>,
    brake: Arc<Brake>,
    gently: Arc<AtomicBool>,
    ledger: Arc<Ledger>,
    /// Whoever writes something has a permit.
    writing: Arc<Semaphore>,
    arrived: mpsc::UnboundedSender<Arrived>,
}

/// Why a haul does not go on.
enum Stop {
    Told(bool),
    /// Something else is wanted, so it begins anew with that.
    Picked,
    Failed(StockError),
}

/// Fetches one file or folder.
pub(super) struct Haul {
    pub(super) job: Job,
    pub(super) rack: Rack,
    pub(super) orders: mpsc::UnboundedReceiver<Order>,
    pub(super) reports: mpsc::UnboundedSender<Report>,
    pub(super) meter: Arc<Meter>,
    pub(super) brake: Arc<Brake>,
    /// Whether others are asked to hold back.
    pub(super) gently: Arc<AtomicBool>,
    pub(super) ledger: Arc<Ledger>,
    /// Everybody who has some of it.
    pub(super) sources: HashMap<PeerId, Source>,
    /// What somebody who watches it needs.
    pub(super) demand: Option<Arc<Demand>>,
}

/// What has come of a question for some parts.
struct Outcome {
    row: u64,
    peer: PeerId,
    /// The number of the news because of which they were asked.
    news: u64,
    result: Result<(), Failure>,
}

impl Haul {
    pub(super) async fn run(mut self) {
        let hash = self.job.kind.hash;
        let end = match self.prepare().await {
            Ok(stock) => {
                // Whatever happens from now on, it is known that this is what lies there. Nothing
                // has come yet that would have to be on the disk first.
                let begun = written(&stock, false);
                let receiving = Report::Receiving(hash, Arc::clone(&stock));
                for report in [receiving, Report::Bookmark(hash, begun)] {
                    // The actor may be gone already.
                    drop(self.reports.send(report));
                }
                if let Some(demand) = &self.demand {
                    demand.supply(Arc::clone(&stock));
                }
                let stop = loop {
                    let writing = Arc::new(Semaphore::new(WRITING as usize));
                    let stop = self.work(&stock, &writing).await;
                    // Whatever is being written comes to its end first, and nothing else begins.
                    let all = writing.acquire_many(WRITING).await;
                    writing.close();
                    drop(all);
                    if !matches!(stop, Err(Stop::Picked)) {
                        break stop;
                    }
                    if let Err(stop) = self.pick(&stock).await {
                        break Err(stop);
                    }
                };
                Self::finish(stock, stop, self.job.picked.take()).await
            }
            Err(Stop::Told(true)) => End::Dropped,
            Err(Stop::Told(false) | Stop::Picked) => End::Stopped(self.job.bookmark),
            Err(Stop::Failed(error)) => End::Failed(error.into(), self.job.bookmark),
        };
        drop(self.reports.send(Report::Ended(hash, end)));
    }

    /// Gets ready for something else that is wanted. What is there of it stays.
    async fn pick(&self, stock: &Arc<Stock>) -> Result<(), Stop> {
        let (stock, picked) = (Arc::clone(stock), self.job.picked.clone());
        let picked = spawn_blocking(move || stock.choose(picked.as_ref())).await;
        let picked = picked.map_err(|_stopped| Stop::Told(false))?;
        picked.map_err(Stop::Failed)
    }

    /// Puts everything away.
    async fn finish(stock: Arc<Stock>, stop: Result<(), Stop>, picked: Option<PartSet>) -> End {
        let last = spawn_blocking(move || {
            let end = match stop {
                Err(Stop::Told(true)) => {
                    stock.discard();
                    return End::Dropped;
                }
                Err(Stop::Failed(error)) => End::Failed(error.into(), written(&stock, true)),
                Err(Stop::Told(false) | Stop::Picked) if !stock.is_complete() => {
                    End::Stopped(written(&stock, true))
                }
                // The last part may have come in the moment in which it was told to stop.
                Ok(()) | Err(Stop::Told(false) | Stop::Picked) => Settled::of(&stock, picked)
                    .map_or_else(|| End::Done(stock.root()), |end| End::Settled(end.into())),
            };
            stock.rest();
            end
        });
        last.await.unwrap_or(End::Stopped(Vec::new()))
    }

    // --- Getting ready ------------------------------------------------------------------

    /// Finds out what is in it, and makes room for that.
    async fn prepare(&mut self) -> Result<Arc<Stock>, Stop> {
        let (rack, kind) = (self.rack.clone(), self.job.kind);
        let known = spawn_blocking(move || rack.load(kind)).await;
        let listing = if let Some(listing) = known.ok().flatten() {
            listing
        } else {
            let listing = self.look_inside().await?;
            let rack = self.rack.clone();
            let saved = spawn_blocking(move || {
                rack.save(kind, &listing)?;
                Ok(listing)
            });
            let gone = |_stopped| Stop::Told(false);
            saved.await.map_err(gone)?.map_err(Stop::Failed)?
        };

        let bookmark = Bookmark::decode(&self.job.bookmark);
        let bookmark = bookmark.filter(|known| known.have().count() > 0);
        let (path, name, place) = (self.job.path.clone(), self.job.name.clone(), self.job.place);
        let picked = self.job.picked.clone();
        let open = move || {
            let (listing, picked) = (Arc::new(listing), picked.as_ref());
            if let Some(bookmark) = bookmark {
                return Stock::resume(listing, path, kind.is_folder, &bookmark, picked);
            }
            if place == Whereabouts::Watched {
                return Stock::begin_loosely(listing, path);
            }
            let path = match (place, path.parent()) {
                // Something else may have taken the name in the meantime.
                (Whereabouts::Saved, Some(folder)) => free_path(folder, &name, kind.is_folder),
                _ => path,
            };
            Stock::begin(listing, path, kind.is_folder, picked)
        };
        let gone = |_stopped| Stop::Told(false);
        let stock = spawn_blocking(open).await.map_err(gone)?;
        stock.map(Arc::new).map_err(Stop::Failed)
    }

    /// Asks one after the other what is in it.
    async fn look_inside(&mut self) -> Result<Listing, Stop> {
        let mut failed = HashSet::new();
        loop {
            let mut sources = self.sources.iter();
            let source = sources.find(|(peer, _)| !failed.contains(*peer));
            let Some((peer, source)) = source else {
                // Somebody else may come, or one of them may come back.
                match self.orders.recv().await {
                    Some(Order::Source(source)) => {
                        failed.remove(&source.link.peer());
                        self.sources.insert(source.link.peer(), source);
                    }
                    Some(Order::Lose(peer)) => {
                        self.sources.remove(&peer);
                    }
                    Some(Order::Stop(is_dropped)) => return Err(Stop::Told(is_dropped)),
                    Some(order) => self.note(order),
                    None => return Err(Stop::Told(false)),
                }
                continue;
            };
            let (peer, news) = (*peer, source.news);
            let (link, brake) = (source.link.clone(), Arc::clone(&self.brake));
            let ask = ask_for_listing(link, source.of, self.job.kind, brake);
            tokio::pin!(ask);
            let answer = loop {
                tokio::select! {
                    answer = &mut ask => break answer,
                    order = self.orders.recv() => match order {
                        Some(Order::Source(source)) => {
                            self.sources.insert(source.link.peer(), source);
                        }
                        Some(Order::Lose(peer)) => {
                            self.sources.remove(&peer);
                        }
                        Some(Order::Stop(is_dropped)) => return Err(Stop::Told(is_dropped)),
                        Some(order) => self.note(order),
                        None => return Err(Stop::Told(false)),
                    }
                }
            };
            match answer {
                Ok(listing) => return Ok(listing),
                Err(failure) => {
                    tracing::debug!(?peer, ?failure, "nobody knows yet what is in a file");
                    if self.is_up_to_date(peer, news) {
                        failed.insert(peer);
                        let hash = self.job.kind.hash;
                        drop(self.reports.send(Report::Lost(hash, peer, news)));
                    }
                }
            }
        }
    }

    /// Takes note of what is wanted from now on. Who has something is not decided in here.
    fn note(&mut self, order: Order) {
        match order {
            Order::Pick(picked) => self.job.picked = picked,
            Order::Watch(demand) => self.demand = demand,
            Order::Keep(place) => self.job.place = place,
            Order::Source(_) | Order::Lose(_) | Order::Stop(_) => {}
        }
    }

    // --- Fetching -----------------------------------------------------------------------

    /// Says what goes first, and takes back what nobody needs any more.
    fn prefer(&self, plan: &mut Plan, rows: &mut HashMap<u64, AbortHandle>) {
        let wishes = self.demand.as_ref().map(|demand| demand.wishes());
        let is_all = self.job.place == Whereabouts::Watched;
        plan.wish(wishes.unwrap_or_default(), is_all);
        for row in plan.call_off() {
            if let Some(row) = rows.remove(&row) {
                row.abort();
            }
        }
    }

    /// Does what it is told while something arrives.
    fn obey(&mut self, order: Order, plan: &mut Plan, stock: &Arc<Stock>) -> Result<(), Stop> {
        match order {
            Order::Source(source) => {
                let peer = source.link.peer();
                let has = PartSet::of(&source.held, stock.parts());
                plan.hear(peer, has, Instant::now());
                self.sources.insert(peer, source);
            }
            Order::Lose(peer) => {
                plan.lose(peer);
                self.sources.remove(&peer);
            }
            Order::Pick(picked) => {
                self.job.picked = picked;
                return Err(Stop::Picked);
            }
            Order::Stop(is_dropped) => return Err(Stop::Told(is_dropped)),
            order => {
                self.note(order);
                if let Some(demand) = &self.demand {
                    demand.supply(Arc::clone(stock));
                }
            }
        }
        Ok(())
    }

    async fn work(&mut self, stock: &Arc<Stock>, writing: &Arc<Semaphore>) -> Result<(), Stop> {
        if stock.is_settled() {
            return Ok(());
        }
        let hash = self.job.kind.hash;
        let part = stock.listing().cut().part();
        let start = (stock.parts() as f64 * self.job.start) as u64;
        let chance = RandomState::new().build_hasher().finish();
        let mut plan = Plan::new(stock.unneeded(), part, start, chance);
        self.meter.done.store(stock.size(), Ordering::Relaxed);
        for (peer, source) in &self.sources {
            let has = PartSet::of(&source.held, stock.parts());
            plan.hear(*peer, has, Instant::now());
        }

        let (arrived, mut arrivals) = mpsc::unbounded_channel();
        let tools = Tools {
            stock: Arc::clone(stock),
            meter: Arc::clone(&self.meter),
            brake: Arc::clone(&self.brake),
            gently: Arc::clone(&self.gently),
            ledger: Arc::clone(&self.ledger),
            writing: Arc::clone(writing),
            arrived,
        };
        let mut tasks: JoinSet<Outcome> = JoinSet::new();
        // How to call off what somebody was asked for, by the number of the row.
        let mut rows: HashMap<u64, AbortHandle> = HashMap::new();
        let mut look = tokio::time::interval(LOOK);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut last = Instant::now();
        let mut is_changed = false;
        loop {
            self.prefer(&mut plan, &mut rows);
            self.ask(&mut plan, &mut tasks, &mut rows, &tools);
            let demand = self.demand.clone();
            let changed = async {
                match &demand {
                    Some(demand) => demand.changed.notified().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                order = self.orders.recv() => {
                    self.obey(order.ok_or(Stop::Told(false))?, &mut plan, stock)?;
                }
                () = changed => {}
                Some(arrived) = arrivals.recv() => {
                    if let Some(demand) = &self.demand {
                        demand.ring();
                    }
                    if arrived.is_last {
                        return Ok(());
                    }
                    is_changed = true;
                    if !plan.arrived(arrived.part, arrived.from) {
                        // Somebody else was faster.
                        let size = stock.part_size(arrived.part) as u64;
                        self.meter.done.fetch_sub(size, Ordering::Relaxed);
                    }
                }
                Some(ended) = tasks.join_next(), if !tasks.is_empty() => {
                    // Nothing in there panics. If it was called off, the plan knows that.
                    let Ok(outcome) = ended else { continue };
                    rows.remove(&outcome.row);
                    self.judge(&mut plan, outcome)?;
                }
                _ = look.tick() => {}
            }
            if plan.is_complete() && arrivals.is_empty() && !plan.is_waiting() {
                if stock.is_settled() {
                    return Ok(());
                }
                if !stock.is_finishing() {
                    // Something had changed on the disk since the last start.
                    plan.correct(stock.unneeded());
                    self.meter.done.store(stock.size(), Ordering::Relaxed);
                }
            }
            if is_changed && last.elapsed() > BOOKMARK {
                (last, is_changed) = (Instant::now(), false);
                let (stock, reports) = (Arc::clone(stock), self.reports.clone());
                spawn_blocking(move || {
                    let bookmark = written(&stock, false);
                    drop(reports.send(Report::Bookmark(hash, bookmark)));
                });
            }
        }
    }

    /// Asks everybody for as much as they can answer.
    fn ask(
        &self,
        plan: &mut Plan,
        tasks: &mut JoinSet<Outcome>,
        rows: &mut HashMap<u64, AbortHandle>,
        tools: &Tools,
    ) {
        let now = Instant::now();
        // One question after the other, so that nobody gets more to do than the others.
        let mut idle = plan.idle(now);
        while !idle.is_empty() {
            idle.retain(|peer| {
                let Some(source) = self.sources.get(peer) else {
                    return false;
                };
                let Some((row, parts)) = plan.next(*peer, now) else {
                    return false;
                };
                let ask = ask_for_parts(source.link.clone(), source.of, parts, tools.clone());
                let (peer, news) = (*peer, source.news);
                let asked = tasks.spawn(async move {
                    Outcome {
                        row,
                        peer,
                        news,
                        result: ask.await,
                    }
                });
                rows.insert(row, asked);
                plan.has_time(peer, now)
            });
        }
    }

    /// Whether somebody has not said anything about what they have since the news with this number.
    fn is_up_to_date(&self, peer: PeerId, news: u64) -> bool {
        let source = self.sources.get(&peer);
        source.is_none_or(|source| source.news == news)
    }

    /// Draws conclusions from how a question was answered.
    fn judge(&mut self, plan: &mut Plan, outcome: Outcome) -> Result<(), Stop> {
        let Outcome {
            row,
            peer,
            news,
            result,
        } = outcome;
        let failures = plan.ended(row, matches!(result, Err(Failure::Gone)), Instant::now());
        match result {
            Ok(()) => return Ok(()),
            Err(Failure::Own(error)) => return Err(Stop::Failed(error)),
            Err(Failure::Gone) if failures < FAILURES => return Ok(()),
            Err(Failure::Damaged) => tracing::warn!(?peer, "somebody has sent a damaged part"),
            Err(Failure::Gone | Failure::Missing) => {}
        }
        if !self.is_up_to_date(peer, news) {
            // They may just have got it back.
            return Ok(());
        }
        plan.lose(peer);
        self.sources.remove(&peer);
        let hash = self.job.kind.hash;
        drop(self.reports.send(Report::Lost(hash, peer, news)));
        Ok(())
    }
}

/// How far something has come, as it is stored. If the disk does not confirm that, what is known
/// has to do, because everything is checked once more before it is complete.
fn written(stock: &Stock, is_last: bool) -> Vec<u8> {
    let bookmark = stock.bookmark(is_last).unwrap_or_else(|error| {
        tracing::warn!(%error, "a file could not be stored");
        stock.hasty_bookmark()
    });
    bookmark.encode()
}
