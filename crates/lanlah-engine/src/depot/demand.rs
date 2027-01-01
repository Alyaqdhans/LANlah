//! What somebody watches of a file while it is still arriving.
//!
//! Whoever reads a film says which bytes they need, and waits for them. Whoever fetches it asks what
//! that is, and for what comes after it, so that it is there when it is needed. Both work in threads
//! of their own and only meet in here.

use std::collections::VecDeque;
use std::io;
use std::ops::Range;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use lanlah_files::{Stock, StockError};
use lanlah_films::Source;
use lanlah_wire::file::Cut;
use tokio::sync::Notify;

/// How many seconds of a film are fetched before they are needed.
const AHEAD: u64 = 30;
/// Bytes that this is at least, because nobody knows yet how many a second has, and at most.
const LEAST: u64 = 4 << 20;
const MOST: u64 = 96 << 20;
/// Bytes that stay in memory after they were read. Films jump back and forth between pictures and
/// sound, and look at their index again and again.
const KEPT: u64 = 4 << 20;
/// How often somebody who waits looks whether that is still of any use.
const LOOK: Duration = Duration::from_millis(30);

#[derive(Default)]
struct State {
    /// What is there of the file, as soon as that is known.
    stock: Option<Arc<Stock>>,
    /// The parts that were asked for last.
    wanted: Range<u64>,
    /// Bytes that are needed for a second.
    pace: u64,
    /// Parts that were read before, what was used last at the end.
    memory: VecDeque<(u64, Bytes)>,
    /// Whether the file is not going to come any more.
    is_gone: bool,
}

/// What is needed of a file, for as long as somebody watches it.
pub(crate) struct Demand {
    size: u64,
    part: u64,
    state: Mutex<State>,
    /// Rings when there is more of it.
    bell: Condvar,
    /// Wakes up whoever fetches it when something else is needed.
    pub(super) changed: Notify,
}

impl std::fmt::Debug for Demand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Demand").finish_non_exhaustive()
    }
}

impl Demand {
    /// For a file of this size.
    pub(crate) fn new(size: u64) -> Self {
        Self {
            size,
            part: Cut::of(size).part(),
            state: Mutex::default(),
            bell: Condvar::new(),
            changed: Notify::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// It is known now where the file is.
    pub(super) fn supply(&self, stock: Arc<Stock>) {
        self.state().stock = Some(stock);
        self.bell.notify_all();
    }

    /// So much is there from before. Whoever fetches the rest knows better.
    pub(super) fn supply_first(&self, stock: Arc<Stock>) {
        self.state().stock.get_or_insert(stock);
        self.bell.notify_all();
    }

    /// Another part is there.
    pub(super) fn ring(&self) {
        self.bell.notify_all();
    }

    /// Nobody has to wait any more.
    pub(crate) fn give_up(&self) {
        self.state().is_gone = true;
        self.bell.notify_all();
    }

    /// The parts that are needed, the most urgent ones first.
    pub(super) fn wishes(&self) -> Vec<Range<u64>> {
        let state = self.state();
        if state.wanted.is_empty() {
            return Vec::new();
        }
        let parts = self.size.div_ceil(self.part);
        let ahead = (state.pace * AHEAD).clamp(LEAST, MOST).div_ceil(self.part);
        let end = state.wanted.end.saturating_add(ahead).min(parts);
        vec![state.wanted.clone(), state.wanted.end..end]
    }

    /// What can be watched without waiting, in bytes.
    pub(crate) fn here(&self) -> Vec<Range<u64>> {
        let Some(stock) = self.state().stock.clone() else {
            return Vec::new();
        };
        let have = stock.have();
        let rows = have
            .rows()
            .map(|(first, count)| first * self.part..((first + count) * self.part).min(self.size));
        rows.collect()
    }

    /// Waits for a part. Meanwhile, those up to `last` are fetched as well.
    fn wait_for(&self, part: u64, last: u64, is_wanted: &dyn Fn() -> bool) -> io::Result<Bytes> {
        let mut state = self.state();
        let wanted = part..last + 1;
        if state.wanted != wanted {
            state.wanted = wanted;
            self.changed.notify_one();
        }
        if let Some(place) = state.memory.iter().position(|(known, _)| *known == part)
            && let Some(found) = state.memory.remove(place)
        {
            let content = found.1.clone();
            state.memory.push_back(found);
            return Ok(content);
        }
        loop {
            if let Some(stock) = state.stock.clone().filter(|stock| stock.has(part)) {
                drop(state);
                match stock.read(part) {
                    Ok(content) => {
                        self.remember(part, content.clone());
                        return Ok(content);
                    }
                    // It is being moved to where it belongs.
                    Err(StockError::Missing) => {}
                    Err(error) => return Err(io::Error::other(error)),
                }
                state = self.state();
            }
            if !is_wanted() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if state.is_gone {
                return Err(io::ErrorKind::NotFound.into());
            }
            let waited = self.bell.wait_timeout(state, LOOK);
            (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn remember(&self, part: u64, content: Bytes) {
        let mut state = self.state();
        let most = (KEPT / self.part).max(2) as usize;
        while state.memory.len() >= most {
            state.memory.pop_front();
        }
        state.memory.push_back((part, content));
    }
}

impl Source for Demand {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(
        &self,
        offset: u64,
        into: &mut [u8],
        is_wanted: &dyn Fn() -> bool,
    ) -> io::Result<usize> {
        let end = self.size.min(offset.saturating_add(into.len() as u64));
        if offset >= end {
            return Ok(0);
        }
        let last = (end - 1) / self.part;
        let mut place = offset;
        while place < end {
            let part = place / self.part;
            let content = self.wait_for(part, last, is_wanted)?;
            let from = (place - part * self.part) as usize;
            let rest = content.get(from..).unwrap_or_default();
            let count = rest.len().min((end - place) as usize);
            if count == 0 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let done = (place - offset) as usize;
            into[done..done + count].copy_from_slice(&rest[..count]);
            place += count as u64;
        }
        Ok((end - offset) as usize)
    }

    fn pace(&self, bytes: u64) {
        self.state().pace = bytes;
        self.changed.notify_one();
    }

    fn here(&self) -> Vec<Range<u64>> {
        Self::here(self)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Instant;

    use lanlah_files::{Progress, pack};

    use super::*;

    const PART: u64 = 256 * 1024;

    /// A file with something in it, and one that begins to arrive.
    fn files(folder: &tempfile::TempDir, size: usize) -> (Vec<u8>, Stock, Arc<Stock>) {
        let content: Vec<u8> = (0..size).map(|place| (place / 977) as u8).collect();
        let path = folder.path().join("film.mp4");
        std::fs::write(&path, &content).unwrap();
        let packed = pack(&path, &Progress::default()).unwrap();
        let listing = Arc::new(packed.listing);
        let origin = lanlah_files::Origin::Own;
        let own = Stock::complete(Arc::clone(&listing), path, false, origin);
        let to: PathBuf = folder.path().join("arriving.mp4");
        let arriving = Arc::new(Stock::begin_loosely(listing, to).unwrap());
        (content, own, arriving)
    }

    #[test]
    fn whoever_reads_waits_for_what_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        let (content, own, arriving) = files(&folder, 3_000_000);
        let demand = Arc::new(Demand::new(content.len() as u64));
        assert_eq!(demand.wishes(), []);
        let reader = {
            let demand = Arc::clone(&demand);
            thread::spawn(move || {
                let mut into = vec![0; 400_000];
                let count = demand.read(1_400_000, &mut into, &|| true).unwrap();
                into.truncate(count);
                into
            })
        };
        while demand.wishes().is_empty() {
            thread::yield_now();
        }
        // Parts 5 and 6, and then all others, because that is not much.
        assert_eq!(demand.wishes(), [5..7, 7..12]);
        demand.supply(Arc::clone(&arriving));
        for part in [9, 6, 5] {
            arriving.write(part, &own.read(part).unwrap()).unwrap();
            demand.ring();
        }
        assert_eq!(reader.join().unwrap(), content[1_400_000..1_800_000]);
        assert_eq!(demand.here(), [5 * PART..7 * PART, 9 * PART..10 * PART]);

        // What was read before comes from memory, and at the end there is less.
        let mut into = vec![0; 100];
        assert_eq!(demand.read(1_400_000, &mut into, &|| false).unwrap(), 100);
        arriving.write(11, &own.read(11).unwrap()).unwrap();
        assert_eq!(demand.read(2_999_990, &mut into, &|| true).unwrap(), 10);
        assert_eq!(demand.read(3_000_000, &mut into, &|| true).unwrap(), 0);
        assert_eq!(into[..10], content[2_999_990..]);
    }

    #[test]
    fn nobody_waits_longer_than_that_is_of_use() {
        let folder = tempfile::tempdir().unwrap();
        let (content, _, arriving) = files(&folder, 1_000_000);
        let demand = Arc::new(Demand::new(content.len() as u64));
        demand.supply(arriving);
        let mut into = vec![0; 10];
        let is_wanted = AtomicBool::new(true);
        thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                let wanted = || is_wanted.load(Ordering::Relaxed);
                demand.read(0, &mut into, &wanted).unwrap_err().kind()
            });
            thread::sleep(Duration::from_millis(20));
            is_wanted.store(false, Ordering::Relaxed);
            let begin = Instant::now();
            assert_eq!(waiting.join().unwrap(), io::ErrorKind::Interrupted);
            assert!(begin.elapsed() < Duration::from_millis(200));
        });
        demand.give_up();
        let error = demand.read(0, &mut into, &|| true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn so_much_is_fetched_ahead_as_a_film_needs() {
        let demand = Demand::new(100 << 30);
        let part = demand.part;
        demand.state().wanted = 10..11;
        let ahead = |demand: &Demand| {
            let wishes = demand.wishes();
            (wishes[1].end - wishes[1].start) * part
        };
        assert_eq!(ahead(&demand), LEAST);
        demand.pace(1 << 20);
        assert_eq!(ahead(&demand), 30 << 20);
        demand.pace(1 << 30);
        assert_eq!(ahead(&demand), MOST);
    }
}
