//! The little that programs expect from every system.
//!
//! Languages come with libraries that want to know what time it is, need random numbers and
//! write somewhere. All of that is here, as WASI 0.2 describes it. There are no files, no
//! network, no arguments and no surroundings, and whoever calls something else is ended.

use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use lanlah_engine::wire::clock::Clock;
use rustls::crypto::{SecureRandom, aws_lc_rs};
use wasmtime::component::{
    ComponentType, Lift, Linker, Lower, Resource, ResourceTable, ResourceType,
};
use wasmtime::{Result, StoreContextMut, bail};

use crate::sandbox::HasRoom;
use crate::status::Status;
use crate::types::LogLevel;

/// The version that is offered. Whoever was made for another 0.2 gets along with it.
pub(crate) const VERSION: &str = "0.2.0";
/// Most things that somebody waits for at the same time.
const WAITING: usize = 1000;
/// Most random bytes at once.
const RANDOM: u64 = 1 << 20;
/// Bytes of a line that has no end.
const LINE: usize = 4000;

/// Where something is written to.
struct Output;
/// Where something could be read from. There is nothing.
struct Input;
/// Why something could not be read or written. There never is one.
struct Problem;
/// A screen on which one could draw. There is none.
struct Terminal;
/// A file. There is none.
struct File;
/// Something to wait for.
struct Pollable(Option<Instant>);

#[derive(ComponentType, Lift, Lower)]
#[component(variant)]
enum StreamError {
    /// This never happens, but it belongs to the interface.
    #[component(name = "last-operation-failed")]
    Failed(Resource<Problem>),
    #[component(name = "closed")]
    Closed,
}

type Streamed<T> = std::result::Result<T, StreamError>;

#[derive(ComponentType, Lift, Lower)]
#[component(record)]
struct Moment {
    seconds: u64,
    nanoseconds: u32,
}

/// What belongs to one of them.
pub(crate) struct Wasi {
    status: Arc<Status>,
    clock: Clock,
    start: Instant,
    /// What was written, but does not make a line yet: as usual, and about mistakes.
    lines: [Vec<u8>; 2],
    table: ResourceTable,
}

impl std::fmt::Debug for Wasi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wasi").finish_non_exhaustive()
    }
}

impl Wasi {
    pub(crate) fn new(status: Arc<Status>, clock: Clock) -> Self {
        let mut table = ResourceTable::new();
        table.set_max_capacity(WAITING);
        Self {
            status,
            clock,
            start: Instant::now(),
            lines: <_>::default(),
            table,
        }
    }

    /// Notes what somebody writes, line by line.
    fn write(&mut self, to: u32, content: &[u8]) {
        let level = [LogLevel::Info, LogLevel::Warning][to as usize % 2];
        let line = &mut self.lines[to as usize % 2];
        for part in content.split_inclusive(|byte| *byte == b'\n') {
            line.extend_from_slice(part);
            if part.ends_with(b"\n") || line.len() > LINE {
                let text = String::from_utf8_lossy(line);
                self.status.note(self.clock.now(), level, &text);
                line.clear();
            }
        }
    }

    /// Notes what has no end yet, because nothing comes after it.
    pub(crate) fn flush(&mut self) {
        for to in 0..2 {
            if !self.lines[to as usize].is_empty() {
                self.write(to, b"\n");
            }
        }
    }
}

/// Random numbers that nobody can guess.
fn random(count: u64) -> Result<Vec<u8>> {
    static SOURCE: OnceLock<&'static dyn SecureRandom> = OnceLock::new();
    if count > RANDOM {
        bail!("nobody needs that many random numbers");
    }
    let source = SOURCE.get_or_init(|| aws_lc_rs::default_provider().secure_random);
    let mut bytes = vec![0; count as usize];
    if source.fill(&mut bytes).is_err() {
        bail!("there are no random numbers");
    }
    Ok(bytes)
}

fn number() -> Result<u64> {
    let bytes = random(8)?;
    Ok(bytes
        .iter()
        .fold(0, |sum, byte| sum << 8 | u64::from(*byte)))
}

/// Waits until a moment, but not longer than there is time for it.
fn sleep<T: HasRoom>(store: &StoreContextMut<'_, T>, until: Option<Instant>) {
    if let Some(until) = until {
        let time = until.saturating_duration_since(Instant::now());
        thread::sleep(time.min(store.data().room().watch.left()));
    }
}

/// In so many nanoseconds. Some of them are further away than anybody can count.
fn later(from: Instant, time: u64) -> Instant {
    let far = || from + Duration::from_hours(24 * 365);
    let until = from.checked_add(Duration::from_nanos(time));
    until.unwrap_or_else(far)
}

fn pollable<T: HasRoom>(
    store: &mut StoreContextMut<'_, T>,
    until: Option<Instant>,
) -> Result<(Resource<Pollable>,)> {
    let table = &mut store.data_mut().room_mut().wasi.table;
    Ok((table.push(Pollable(until))?,))
}

/// Offers all of it.
pub(crate) fn link<T: HasRoom + 'static>(linker: &mut Linker<T>) -> Result<()> {
    io(linker)?;
    clocks(linker)?;
    cli(linker)?;
    surroundings(linker)
}

fn io<T: HasRoom + 'static>(linker: &mut Linker<T>) -> Result<()> {
    let mut place = linker.instance(&format!("wasi:io/error@{VERSION}"))?;
    place.resource("error", ResourceType::host::<Problem>(), |_, _| Ok(()))?;

    let mut place = linker.instance(&format!("wasi:io/poll@{VERSION}"))?;
    place.resource(
        "pollable",
        ResourceType::host::<Pollable>(),
        |mut store, number| {
            let table = &mut store.data_mut().room_mut().wasi.table;
            table.delete(Resource::<Pollable>::new_own(number))?;
            Ok(())
        },
    )?;
    place.func_wrap(
        "[method]pollable.ready",
        |store: StoreContextMut<'_, T>, (this,): (Resource<Pollable>,)| {
            let until = store.data().room().wasi.table.get(&this)?.0;
            Ok((until.is_none_or(|until| until <= Instant::now()),))
        },
    )?;
    place.func_wrap(
        "[method]pollable.block",
        |store: StoreContextMut<'_, T>, (this,): (Resource<Pollable>,)| {
            let until = store.data().room().wasi.table.get(&this)?.0;
            sleep(&store, until);
            Ok(())
        },
    )?;
    place.func_wrap(
        "poll",
        |store: StoreContextMut<'_, T>, (all,): (Vec<Resource<Pollable>>,)| {
            let table = &store.data().room().wasi.table;
            let times = all.iter().map(|one| Ok(table.get(one)?.0));
            let times: Vec<Option<Instant>> = times.collect::<Result<_>>()?;
            // Whatever is ready at once is less than any moment.
            sleep(&store, times.iter().min().copied().flatten());
            let now = Instant::now();
            let ready = times.iter().enumerate();
            let ready = ready.filter(|(_, until)| until.is_none_or(|until| until <= now));
            let ready: Vec<u32> = ready.map(|(position, _)| position as u32).collect();
            Ok((ready,))
        },
    )?;

    let mut place = linker.instance(&format!("wasi:io/streams@{VERSION}"))?;
    place.resource("input-stream", ResourceType::host::<Input>(), |_, _| Ok(()))?;
    place.resource("output-stream", ResourceType::host::<Output>(), |_, _| {
        Ok(())
    })?;
    for name in ["read", "blocking-read"] {
        place.func_wrap(
            &format!("[method]input-stream.{name}"),
            |_: StoreContextMut<'_, T>, _: (Resource<Input>, u64)| {
                Ok((Streamed::<Vec<u8>>::Err(StreamError::Closed),))
            },
        )?;
    }
    place.func_wrap(
        "[method]input-stream.subscribe",
        |mut store: StoreContextMut<'_, T>, _: (Resource<Input>,)| pollable(&mut store, None),
    )?;
    place.func_wrap(
        "[method]output-stream.subscribe",
        |mut store: StoreContextMut<'_, T>, _: (Resource<Output>,)| pollable(&mut store, None),
    )?;
    place.func_wrap(
        "[method]output-stream.check-write",
        |_: StoreContextMut<'_, T>, _: (Resource<Output>,)| Ok((Streamed::<u64>::Ok(LINE as u64),)),
    )?;
    for name in ["write", "blocking-write-and-flush"] {
        place.func_wrap(
            &format!("[method]output-stream.{name}"),
            |mut store: StoreContextMut<'_, T>, (this, content): (Resource<Output>, Vec<u8>)| {
                store.data_mut().room_mut().wasi.write(this.rep(), &content);
                Ok((Streamed::<()>::Ok(()),))
            },
        )?;
    }
    for name in ["flush", "blocking-flush"] {
        place.func_wrap(
            &format!("[method]output-stream.{name}"),
            |_: StoreContextMut<'_, T>, _: (Resource<Output>,)| Ok((Streamed::<()>::Ok(()),)),
        )?;
    }
    Ok(())
}

fn clocks<T: HasRoom + 'static>(linker: &mut Linker<T>) -> Result<()> {
    let nanoseconds = |time: Duration| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
    let mut place = linker.instance(&format!("wasi:clocks/monotonic-clock@{VERSION}"))?;
    place.func_wrap("now", move |store: StoreContextMut<'_, T>, (): ()| {
        let start = store.data().room().wasi.start;
        Ok((nanoseconds(start.elapsed()),))
    })?;
    place.func_wrap("resolution", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((1000_u64,))
    })?;
    place.func_wrap(
        "subscribe-duration",
        |mut store: StoreContextMut<'_, T>, (time,): (u64,)| {
            pollable(&mut store, Some(later(Instant::now(), time)))
        },
    )?;
    place.func_wrap(
        "subscribe-instant",
        |mut store: StoreContextMut<'_, T>, (time,): (u64,)| {
            let start = store.data().room().wasi.start;
            pollable(&mut store, Some(later(start, time)))
        },
    )?;

    let mut place = linker.instance(&format!("wasi:clocks/wall-clock@{VERSION}"))?;
    place.func_wrap("now", |store: StoreContextMut<'_, T>, (): ()| {
        let now = store.data().room().wasi.clock.now().as_millis();
        Ok((Moment {
            seconds: now / 1000,
            nanoseconds: (now % 1000) as u32 * 1_000_000,
        },))
    })?;
    place.func_wrap("resolution", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((Moment {
            seconds: 0,
            nanoseconds: 1_000_000,
        },))
    })
}

fn cli<T: HasRoom + 'static>(linker: &mut Linker<T>) -> Result<()> {
    let mut place = linker.instance(&format!("wasi:cli/environment@{VERSION}"))?;
    place.func_wrap("get-environment", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((Vec::<(String, String)>::new(),))
    })?;
    place.func_wrap("get-arguments", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((Vec::<String>::new(),))
    })?;
    place.func_wrap("initial-cwd", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((None::<String>,))
    })?;

    let mut place = linker.instance(&format!("wasi:cli/exit@{VERSION}"))?;
    place.func_wrap(
        "exit",
        |_: StoreContextMut<'_, T>, _: (std::result::Result<(), ()>,)| -> Result<()> {
            bail!("it has ended itself")
        },
    )?;

    let mut place = linker.instance(&format!("wasi:cli/stdin@{VERSION}"))?;
    place.func_wrap("get-stdin", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((Resource::<Input>::new_own(0),))
    })?;
    for (number, name) in ["stdout", "stderr"].into_iter().enumerate() {
        let mut place = linker.instance(&format!("wasi:cli/{name}@{VERSION}"))?;
        place.func_wrap(
            &format!("get-{name}"),
            move |_: StoreContextMut<'_, T>, (): ()| {
                Ok((Resource::<Output>::new_own(number as u32),))
            },
        )?;
    }
    for name in ["input", "output"] {
        let mut place = linker.instance(&format!("wasi:cli/terminal-{name}@{VERSION}"))?;
        let name = format!("terminal-{name}");
        place.resource(&name, ResourceType::host::<Terminal>(), |_, _| Ok(()))?;
    }
    for name in ["stdin", "stdout", "stderr"] {
        let mut place = linker.instance(&format!("wasi:cli/terminal-{name}@{VERSION}"))?;
        place.func_wrap(
            &format!("get-terminal-{name}"),
            |_: StoreContextMut<'_, T>, (): ()| Ok((None::<Resource<Terminal>>,)),
        )?;
    }
    Ok(())
}

fn surroundings<T: HasRoom + 'static>(linker: &mut Linker<T>) -> Result<()> {
    for name in ["random", "insecure"] {
        let mut place = linker.instance(&format!("wasi:random/{name}@{VERSION}"))?;
        let prefix = if name == "random" { "" } else { "insecure-" };
        place.func_wrap(
            &format!("get-{prefix}random-bytes"),
            |_: StoreContextMut<'_, T>, (count,): (u64,)| Ok((random(count)?,)),
        )?;
        place.func_wrap(
            &format!("get-{prefix}random-u64"),
            |_: StoreContextMut<'_, T>, (): ()| Ok((number()?,)),
        )?;
    }
    let mut place = linker.instance(&format!("wasi:random/insecure-seed@{VERSION}"))?;
    place.func_wrap("insecure-seed", |_: StoreContextMut<'_, T>, (): ()| {
        Ok(((number()?, number()?),))
    })?;

    let mut place = linker.instance(&format!("wasi:filesystem/types@{VERSION}"))?;
    place.resource("descriptor", ResourceType::host::<File>(), |_, _| Ok(()))?;
    let mut place = linker.instance(&format!("wasi:filesystem/preopens@{VERSION}"))?;
    place.func_wrap("get-directories", |_: StoreContextMut<'_, T>, (): ()| {
        Ok((Vec::<(Resource<File>, String)>::new(),))
    })
}
