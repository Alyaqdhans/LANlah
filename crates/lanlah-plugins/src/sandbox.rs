//! Where the code of plugins runs, so that it can do nothing but what it was given.
//!
//! WebAssembly has no way to anything outside of its own memory. Whatever it can call is offered
//! by LANlah, see [`calls`](crate::calls) and [`wasi`](crate::wasi). What is left to look after
//! is that nobody takes all the memory or never comes back.

use std::cell::Cell;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use data_encoding::HEXLOWER;
use lanlah_engine::wire::clock::Clock;
use wasmtime::component::types::ComponentItem;
use wasmtime::component::{
    Component, ComponentNamedList, Instance, Lift, Linker, Lower, ResourceType, TypedFunc,
};
use wasmtime::{Config, Engine, OptLevel, ResourceLimiter, Store, UpdateDeadline};

use crate::calls;
use crate::guest::Guest;
use crate::package::write_whole;
use crate::status::Status;
use crate::voices::Voice;
use crate::wasi::{self, Wasi};

/// How often somebody looks whether anything takes too long.
const BEAT: Duration = Duration::from_millis(10);
/// For how long somebody goes on with that after something has run for the last time. A voice
/// needs a hundred turns a second, and nobody should have to be woken up for each of them.
const LINGER: Duration = Duration::from_secs(2);
/// Most entries in all tables together. They are what functions are called through.
const TABLE: usize = 200_000;

/// Counts the time while something runs in the sandbox, and sleeps otherwise.
#[derive(Clone, Debug)]
struct Ticker {
    start: Instant,
    /// Until when somebody needs it, in milliseconds since the start.
    until: Arc<AtomicU64>,
    thread: Thread,
}

impl Ticker {
    fn start(engine: &Engine) -> std::io::Result<Self> {
        let start = Instant::now();
        let until = Arc::new(AtomicU64::new(0));
        let engine = engine.weak();
        let thread = {
            let until = Arc::clone(&until);
            thread::Builder::new()
                .name("plugin clock".to_owned())
                .stack_size(64 << 10)
                .spawn(move || {
                    loop {
                        let now = start.elapsed().as_millis() as u64;
                        if now >= until.load(Ordering::SeqCst) {
                            thread::park();
                            continue;
                        }
                        thread::sleep(BEAT);
                        match engine.upgrade() {
                            Some(engine) => engine.increment_epoch(),
                            None => return,
                        }
                    }
                })?
        };
        Ok(Self {
            start,
            until,
            thread: thread.thread().clone(),
        })
    }

    /// Goes on for at least this long.
    fn go_on(&self, time: Duration) {
        let now = self.start.elapsed().as_millis() as u64;
        let until = now + time.as_millis() as u64;
        let before = self.until.load(Ordering::SeqCst);
        // Most of the time, somebody has needed it a moment ago.
        if before >= until {
            return;
        }
        let until = until + LINGER.as_millis() as u64;
        let before = self.until.fetch_max(until, Ordering::SeqCst);
        // It has fallen asleep if it was time for that before it could see the new number.
        if before <= self.start.elapsed().as_millis() as u64 {
            self.thread.unpark();
        }
    }
}

/// How long something has taken, without the time that it had to wait for others.
#[derive(Debug)]
pub(crate) struct Watch {
    ticker: Ticker,
    begin: Instant,
    limit: Duration,
    waited: Cell<Duration>,
    /// Set by whoever does not want it to go on.
    is_over: Arc<AtomicBool>,
}

impl Watch {
    /// Begins to count.
    fn begin(&mut self, limit: Duration) {
        self.begin = Instant::now();
        self.limit = limit;
        self.waited.set(Duration::ZERO);
        self.ticker.go_on(limit + BEAT * 4);
    }

    /// The time that it had for itself.
    pub(crate) fn worked(&self) -> Duration {
        self.begin.elapsed().saturating_sub(self.waited.get())
    }

    /// How much of its time is left.
    pub(crate) fn left(&self) -> Duration {
        self.limit.saturating_sub(self.worked())
    }

    /// Does something that takes as long as it takes.
    pub(crate) fn wait<T>(&self, work: impl FnOnce() -> T) -> T {
        let begin = Instant::now();
        let result = work();
        let waited = begin.elapsed();
        self.waited.set(self.waited.get() + waited);
        // Nobody has counted that this one still runs.
        self.ticker.go_on(self.left() + BEAT * 4);
        result
    }

    /// What it has done wrong, if it has to end now.
    fn verdict(&self) -> Option<Overdue> {
        if self.is_over.load(Ordering::Relaxed) {
            Some(Overdue::Unwanted)
        } else if self.left().is_zero() {
            Some(Overdue::TooLong)
        } else {
            None
        }
    }
}

/// Why something was ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Overdue {
    #[error("it took too long")]
    TooLong,
    #[error("nobody wants it any more")]
    Unwanted,
}

/// How much memory somebody may have, all of it together.
#[derive(Debug)]
pub(crate) struct Limits {
    most: usize,
    now: usize,
    /// Whether it wanted more than that.
    is_short: bool,
}

impl Limits {
    fn new(most: usize) -> Self {
        Self {
            most,
            now: 0,
            is_short: false,
        }
    }

    pub(crate) fn memory(&self) -> usize {
        self.now
    }
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let sum = self.now.saturating_sub(current).saturating_add(desired);
        let is_fine = sum <= self.most;
        if is_fine {
            self.now = sum;
        } else {
            self.is_short = true;
        }
        Ok(is_fine)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= TABLE)
    }

    // Each of them has its own limits. A plugin consists of several, but not of very many.
    fn instances(&self) -> usize {
        200
    }

    fn tables(&self) -> usize {
        50
    }

    fn memories(&self) -> usize {
        20
    }
}

/// What everything in the sandbox has, whatever it is good for.
#[derive(Debug)]
pub(crate) struct Room {
    pub(crate) watch: Watch,
    pub(crate) limits: Limits,
    pub(crate) wasi: Wasi,
}

/// Something that lives in the sandbox.
pub(crate) trait HasRoom {
    fn room(&self) -> &Room;
    fn room_mut(&mut self) -> &mut Room;
}

/// Code cannot be used.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SandboxError {
    #[error("this computer cannot run plugins: {0}")]
    Computer(String),
    #[error("the code cannot be used: {0}")]
    Code(String),
    #[error("it needs more memory than it may have")]
    Memory,
    #[error(transparent)]
    Overdue(#[from] Overdue),
    #[error("it has stopped: {0}")]
    Crashed(String),
}

/// The first and the last thing that an error says. Everything in between is about where in the
/// code it was, which goes to the log.
fn reason(error: &wasmtime::Error) -> String {
    let first = error.to_string();
    let last = error.root_cause().to_string();
    let first = first
        .lines()
        .next()
        .unwrap_or_default()
        .trim_end_matches(':');
    if last == first || last.is_empty() {
        first.to_owned()
    } else {
        last
    }
}

/// Where the code of all plugins runs.
pub(crate) struct Sandbox {
    engine: Engine,
    ticker: Ticker,
    plugins: Linker<Guest>,
    voices: Linker<Voice>,
}

impl Sandbox {
    pub(crate) fn new() -> Result<Self, SandboxError> {
        Self::build().map_err(|error| SandboxError::Computer(reason(&error)))
    }

    fn build() -> wasmtime::Result<Self> {
        let mut config = Config::new();
        config
            .epoch_interruption(true)
            .cranelift_opt_level(OptLevel::Speed);
        let engine = Engine::new(&config)?;
        let mut plugins = Linker::new(&engine);
        calls::link(&mut plugins)?;
        wasi::link(&mut plugins)?;
        let mut voices = Linker::new(&engine);
        calls::link_voices(&mut voices)?;
        wasi::link(&mut voices)?;
        Ok(Self {
            ticker: Ticker::start(&engine)?,
            engine,
            plugins,
            voices,
        })
    }

    /// Makes something out of the code of a plugin that can run. That takes a while, so it is
    /// kept in the folder of the plugin for the next time.
    pub(crate) fn prepare(&self, code: &[u8], folder: &Path) -> Result<Component, SandboxError> {
        let (made, seal) = self.names(code, folder);
        if let Some(component) = self.remembered(&made, &seal) {
            return Ok(component);
        }
        let begin = Instant::now();
        let component = Component::new(&self.engine, code)
            .map_err(|error| SandboxError::Code(reason(&error)))?;
        tracing::info!(size = code.len(), time = ?begin.elapsed(), "a plugin was compiled");
        forget_compiled(folder);
        let kept = component
            .serialize()
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                write_whole(&made, &bytes)?;
                write_whole(&seal, blake3::hash(&bytes).to_hex().as_bytes())
            });
        if let Err(error) = kept {
            tracing::warn!(%error, "a plugin has to be compiled again the next time");
        }
        Ok(component)
    }

    /// Where the result of some code is kept, and what it has to be. Another version of the
    /// compiler or another processor needs another one.
    fn names(&self, code: &[u8], folder: &Path) -> (PathBuf, PathBuf) {
        let mut hasher = DefaultHasher::new();
        self.engine
            .precompile_compatibility_hash()
            .hash(&mut hasher);
        let here = hasher.finish();
        let code = HEXLOWER.encode(&blake3::hash(code).as_bytes()[..8]);
        let name = folder.join(format!("code-{code}-{here:016x}"));
        (name.with_extension("ready"), name.with_extension("seal"))
    }

    fn remembered(&self, made: &Path, seal: &Path) -> Option<Component> {
        let expected = fs::read_to_string(seal).ok()?;
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(fs::File::open(made).ok()?).ok()?;
        if hasher.finalize().to_hex().as_str() != expected {
            tracing::warn!(?made, "what was compiled before is damaged");
            return None;
        }
        // SAFETY: `prepare` has written this file, as its hash says, and it is still the same.
        // Its name contains everything that makes a difference for the compiler. Whoever can
        // change both files belongs to the user, and could change LANlah itself as well.
        let component = unsafe { Component::deserialize_file(&self.engine, made) };
        component
            .inspect_err(|error| tracing::warn!(%error, "what was compiled before does not fit"))
            .ok()
    }

    /// A place for something that is about to run.
    pub(crate) fn room(
        &self,
        memory: usize,
        status: Arc<Status>,
        clock: Clock,
        is_over: Arc<AtomicBool>,
    ) -> Room {
        Room {
            watch: Watch {
                ticker: self.ticker.clone(),
                begin: Instant::now(),
                limit: Duration::ZERO,
                waited: Cell::new(Duration::ZERO),
                is_over,
            },
            limits: Limits::new(memory),
            wasi: Wasi::new(status, clock),
        }
    }

    /// Brings a plugin to life. Nothing of it has run yet but what its language needs.
    pub(crate) fn plugin(
        &self,
        component: &Component,
        guest: Guest,
        limit: Duration,
    ) -> Result<Running<Guest>, SandboxError> {
        self.open(&self.plugins, component, guest, limit)
    }

    /// The same for something that works on voices.
    pub(crate) fn voice(
        &self,
        component: &Component,
        voice: Voice,
        limit: Duration,
    ) -> Result<Running<Voice>, SandboxError> {
        self.open(&self.voices, component, voice, limit)
    }

    fn open<T: HasRoom + 'static>(
        &self,
        linker: &Linker<T>,
        component: &Component,
        data: T,
        limit: Duration,
    ) -> Result<Running<T>, SandboxError> {
        let mut linker = linker.clone();
        self.fill(&mut linker, component)
            .map_err(|error| SandboxError::Code(reason(&error)))?;
        let mut store = Store::new(&self.engine, data);
        store.limiter(|data| &mut data.room_mut().limits);
        store.epoch_deadline_callback(|store| match store.data().room().watch.verdict() {
            Some(overdue) => Err(overdue.into()),
            None => Ok(UpdateDeadline::Continue(1)),
        });
        let mut running = Running {
            store,
            instance: None,
        };
        let instance = running.run(limit, |store, _| linker.instantiate(store, component))?;
        running.instance = Some(instance);
        Ok(running)
    }
}

/// Something that does not exist here.
struct Nothing;

impl Sandbox {
    /// Libraries ask for a lot that they never use, or only in other places. Whoever really calls
    /// something of that is ended.
    ///
    /// Wasmtime could do this as well, but it hides everything that is there in another version.
    fn fill<T: 'static>(
        &self,
        linker: &mut Linker<T>,
        component: &Component,
    ) -> wasmtime::Result<()> {
        let mut resources = Vec::new();
        for (interface, item) in component.component_type().imports(&self.engine) {
            let ComponentItem::ComponentInstance(inside) = item.ty else {
                continue;
            };
            let mut place = linker.instance(&here(interface))?;
            for (name, item) in inside.exports(&self.engine) {
                match item.ty {
                    ComponentItem::ComponentFunc(_) => {
                        let text = format!("there is no {interface}#{name} here");
                        // Whatever is there already stays, and this is refused.
                        drop(place.func_new(name, move |_, _, _, _| {
                            Err(wasmtime::Error::msg(text.clone()))
                        }));
                    }
                    // Only the first one that is the same needs a place.
                    ComponentItem::Resource(ty) if !resources.contains(&ty) => {
                        resources.push(ty);
                        let ty = ResourceType::host::<Nothing>();
                        drop(place.resource(name, ty, |_, _| Ok(())));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

/// How an interface is called here that somebody knows in another version, if they get along.
fn here(interface: &str) -> String {
    let versions = [("lanlah:plugin/", calls::VERSION), ("wasi:", wasi::VERSION)];
    for (package, version) in versions {
        // The second number has to be the same, and nobody cares about the third one.
        let track = version.rsplit_once('.').map_or(version, |(track, _)| track);
        if interface.starts_with(package)
            && let Some((name, other)) = interface.split_once('@')
            && let Some((other, _)) = other.rsplit_once('.')
            && other == track
        {
            return format!("{name}@{version}");
        }
    }
    interface.to_owned()
}

/// Removes what was compiled before, for instance with another version.
fn forget_compiled(folder: &Path) {
    let Ok(all) = fs::read_dir(folder) else {
        return;
    };
    for path in all.flatten().map(|entry| entry.path()) {
        let is_compiled = path
            .extension()
            .is_some_and(|ending| ending == "ready" || ending == "seal");
        if is_compiled {
            drop(fs::remove_file(path));
        }
    }
}

/// Something that was brought to life.
pub(crate) struct Running<T: 'static> {
    pub(crate) store: Store<T>,
    /// Nothing only until it is there.
    instance: Option<Instance>,
}

impl<T: HasRoom + 'static> Running<T> {
    /// Lets it do something, but not for longer than this. If that goes wrong, it must not be
    /// used any more.
    pub(crate) fn run<R>(
        &mut self,
        limit: Duration,
        work: impl FnOnce(&mut Store<T>, Option<&Instance>) -> wasmtime::Result<R>,
    ) -> Result<R, SandboxError> {
        self.store.data_mut().room_mut().watch.begin(limit);
        self.store.set_epoch_deadline(1);
        let result = work(&mut self.store, self.instance.as_ref());
        let room = self.store.data_mut().room_mut();
        room.wasi.flush();
        let is_short = std::mem::take(&mut room.limits.is_short);
        result.map_err(|error| {
            tracing::debug!(?error, "something in the sandbox has failed");
            if let Some(overdue) = error.downcast_ref::<Overdue>() {
                SandboxError::Overdue(*overdue)
            } else if is_short {
                SandboxError::Memory
            } else {
                SandboxError::Crashed(reason(&error))
            }
        })
    }

    /// Finds something that it offers. Nothing if it does not.
    pub(crate) fn find<Params, Results>(
        &mut self,
        interface: &str,
        name: &str,
    ) -> Result<Option<TypedFunc<Params, Results>>, SandboxError>
    where
        Params: ComponentNamedList + Lower,
        Results: ComponentNamedList + Lift,
    {
        let Some(instance) = &self.instance else {
            return Ok(None);
        };
        let place = calls::interface(interface);
        let Some(place) = instance.get_export_index(&mut self.store, None, &place) else {
            return Ok(None);
        };
        let Some(index) = instance.get_export_index(&mut self.store, Some(&place), name) else {
            return Ok(None);
        };
        let found = instance.get_typed_func(&mut self.store, index);
        found
            .map(Some)
            .map_err(|error| SandboxError::Code(format!("{interface}.{name}: {}", reason(&error))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_that_get_along_are_the_same() {
        assert_eq!(here("wasi:io/poll@0.2.12"), "wasi:io/poll@0.2.0");
        assert_eq!(here("wasi:io/poll@0.3.0"), "wasi:io/poll@0.3.0");
        let people = format!("lanlah:plugin/people@{}", calls::VERSION);
        assert_eq!(here(&people), people);
        assert_eq!(here("lanlah:plugin/people@0.8.77"), people);
        for other in ["lanlah:plugin/people@1.0.0", "other:thing/x@0.2.1", "plain"] {
            assert_eq!(here(other), other);
        }
    }

    #[test]
    fn memory_is_counted_together() {
        let mut limits = Limits::new(100);
        assert!(limits.memory_growing(0, 60, None).unwrap());
        assert!(limits.memory_growing(0, 30, None).unwrap());
        assert!(!limits.memory_growing(30, 50, None).unwrap());
        assert!(limits.is_short);
        assert!(limits.memory_growing(30, 40, None).unwrap());
        assert_eq!(limits.memory(), 100);
        assert!(limits.table_growing(0, 10, None).unwrap());
        assert!(!limits.table_growing(0, TABLE + 1, None).unwrap());
    }
}
