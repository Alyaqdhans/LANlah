//! What plugins do to the voice of the user: models that remove noise, and effects.
//!
//! These have an instance of their own, which works in the thread that all voices depend on. So
//! there is no way from there to anything else, and whatever takes too long or fails is replaced
//! by what LANlah brings along.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lanlah_engine::wire::clock::Clock;
use lanlah_engine::{BLOCK, Machine};
use wasmtime::component::{ResourceAny, TypedFunc, WasmList};
use wasmtime::{AsContextMut, bail};

use crate::keep::Keep;
use crate::own::kept;
use crate::sandbox::{HasRoom, Room, Running, Sandbox, SandboxError};
use crate::status::Status;
use crate::types::{Fault, LogLevel};
use crate::visitor::Answer;

/// How long it may take to load a model.
const START: Duration = Duration::from_secs(10);
/// How long a block may take. That can already be heard, so it does not happen twice. While many
/// tests run at once, a thread without any priority can stand still for longer than that.
const BLOCK_TIME: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 100 });

/// What something has that works on voices.
pub(crate) struct Voice {
    room: Room,
    status: Arc<Status>,
    clock: Clock,
    /// Only there until it begins to work, because it must not wait for a disk after that.
    keep: Option<Keep>,
}

impl HasRoom for Voice {
    fn room(&self) -> &Room {
        &self.room
    }

    fn room_mut(&mut self) -> &mut Room {
        &mut self.room
    }
}

impl Voice {
    fn keep(&self) -> Answer<&Keep> {
        let late = || Fault::failed("a voice can only read this while it is being prepared");
        self.keep.as_ref().ok_or_else(late)
    }

    pub(crate) fn keep_get(&self, key: &str) -> Answer<Option<Vec<u8>>> {
        self.keep()?.get(key).map_err(|error| kept(&error))
    }

    pub(crate) fn keep_keys(&self, prefix: &str) -> Answer<Vec<String>> {
        self.keep()?.keys(prefix).map_err(|error| kept(&error))
    }

    pub(crate) fn note(&self, level: LogLevel, text: &str) {
        self.status.note(self.clock.now(), level, text);
    }
}

/// Which of the two it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Noise,
    Effect,
}

impl Kind {
    /// Its interface, the resource in there, and what that does.
    const fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Noise => ("noise", "cleaner", "clean"),
            Self::Effect => ("effects", "effect", "change"),
        }
    }
}

/// What a machine needs to get going.
pub(crate) struct Order<'a> {
    pub(crate) kind: Kind,
    /// Which one it is, as the plugin calls it.
    pub(crate) name: String,
    pub(crate) code: &'a [u8],
    pub(crate) folder: &'a Path,
    pub(crate) memory: usize,
    pub(crate) status: Arc<Status>,
    pub(crate) clock: Clock,
}

/// Something that is not needed any more. Taking it apart can take a while.
pub(crate) type Scrap = Box<dyn Send>;
/// Takes such things away.
pub(crate) type Collector = Box<dyn Fn(Scrap) + Send>;

/// What it works on, and which one it is.
type Heard = (ResourceAny, Arc<[f32]>);

/// Something that works on voices.
struct Model {
    /// Nothing only while it is taken apart.
    running: Option<Running<Voice>>,
    this: ResourceAny,
    work: TypedFunc<Heard, (WasmList<f32>,)>,
    /// What it gets to hear. It is used again for every block.
    heard: Arc<[f32]>,
    name: String,
    scrap: Collector,
}

/// Prepares something that works on voices. That can take a while, so nobody should wait for it
/// who has something else to do.
pub(crate) fn build(
    sandbox: &Sandbox,
    order: Order<'_>,
    scrap: Collector,
) -> Result<Box<dyn Machine>, SandboxError> {
    let component = sandbox.prepare(order.code, order.folder)?;
    let keep = Keep::open(&order.folder.join("keep.db")).ok();
    let is_over = Arc::new(AtomicBool::new(false));
    let voice = Voice {
        room: sandbox.room(
            order.memory,
            Arc::clone(&order.status),
            order.clock.clone(),
            is_over,
        ),
        status: order.status,
        clock: order.clock,
        keep,
    };
    let mut running = sandbox.voice(&component, voice, START)?;
    let (interface, resource, work) = order.kind.names();
    let missing = || SandboxError::Code(format!("it does not export {interface}"));
    let make = running
        .find::<(String,), (ResourceAny,)>(interface, &format!("[constructor]{resource}"))?;
    let work = running.find(interface, &format!("[method]{resource}.{work}"))?;
    let (make, work) = make.zip(work).ok_or_else(missing)?;
    let name = order.name.clone();
    let (this,) = running.run(START, |store, _| make.call(store, (name,)))?;
    let mut model = Model {
        running: Some(running),
        this,
        work,
        heard: Arc::new([0.0; BLOCK]),
        name: order.name,
        scrap,
    };
    // The first block takes longer than all others, so nobody should hear that. And whoever
    // cannot do this will not be able to do anything later.
    model.work(&mut [0.0; BLOCK])?;
    if let Some(running) = &mut model.running {
        running.store.data_mut().keep = None;
    }
    Ok(Box::new(model))
}

impl Model {
    fn work(&mut self, block: &mut [f32; BLOCK]) -> Result<(), SandboxError> {
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        // Nobody else has it between two blocks.
        match Arc::get_mut(&mut self.heard) {
            Some(heard) => heard.copy_from_slice(block),
            None => self.heard = Arc::from(&block[..]),
        }
        let (this, work, heard) = (self.this, self.work, Arc::clone(&self.heard));
        running.run(BLOCK_TIME, |store, _| {
            let (said,) = work.call(&mut *store, (this, heard))?;
            let mut store = store.as_context_mut();
            let said = said.iter(&mut store)?;
            if said.len() != BLOCK {
                bail!("it has returned {} samples instead of {BLOCK}", said.len());
            }
            for (sample, said) in block.iter_mut().zip(said) {
                *sample = said?;
            }
            Ok(())
        })
    }
}

impl Machine for Model {
    fn run(&mut self, block: &mut [f32; BLOCK]) -> bool {
        let result = self.work(block);
        if let Err(error) = &result
            && let Some(running) = &self.running
        {
            let text = format!("{}: {error}", self.name);
            running.store.data().note(LogLevel::Error, &text);
        }
        result.is_ok()
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        // This can happen where nobody has time for it.
        if let Some(running) = self.running.take() {
            (self.scrap)(Box::new(running.store));
        }
    }
}
