//! What others have made for voices: models that remove noise, and effects.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use crate::cleaner::{Effort, Pace};
use crate::{BLOCK, SILENCE_BLOCK};

/// How many blocks of silence something gets to hear once nobody listens any more. So nothing
/// that it still remembers can be heard later.
const REST: u32 = 20;

/// Something that works on the voice of the user, 480 samples for 10 ms at a time.
///
/// It is called from the thread that all voices depend on. So it must not wait for anybody, and
/// whoever drops it there has to be quick as well.
pub trait Machine: Send {
    /// Works on a block. Says whether that went well. If not, the block stays as it was, and
    /// nobody asks for it again.
    fn run(&mut self, block: &mut [f32; BLOCK]) -> bool;
}

/// What works on the voice of the user in addition to what LANlah brings along.
#[derive(Default)]
pub struct Machines {
    /// Removes noise, if that is what the [settings](crate::Noise::Added) say.
    pub noise: Option<Box<dyn Machine>>,
    /// Changes the voice after that.
    pub effect: Option<Box<dyn Machine>>,
}

impl fmt::Debug for Machines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Machines")
            .field("noise", &self.noise.is_some())
            .field("effect", &self.effect.is_some())
            .finish()
    }
}

/// Machines on their way to the voices. All copies are the same one, and only the first one who
/// opens it finds something.
#[derive(Clone, Debug, Default)]
pub struct Crate(Arc<Mutex<Option<Machines>>>);

impl Crate {
    /// Packs machines.
    #[must_use]
    pub fn new(machines: Machines) -> Self {
        Self(Arc::new(Mutex::new(Some(machines))))
    }

    /// Unpacks them.
    #[must_use]
    pub fn open(&self) -> Option<Machines> {
        let mut inside = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        inside.take()
    }
}

/// A machine that works, and how it is doing.
pub(crate) struct Fitted {
    machine: Box<dyn Machine>,
    pace: Pace,
    /// Blocks of silence that it still has to hear.
    rest: u32,
}

impl Fitted {
    pub(crate) fn new(machine: Box<dyn Machine>) -> Self {
        Self {
            machine,
            pace: Pace::default(),
            rest: 0,
        }
    }

    /// What it takes, once that is known.
    pub(crate) fn effort(&self) -> Option<Effort> {
        self.pace.effort()
    }

    /// It gets another chance, unless it has failed.
    pub(crate) fn begin(&mut self) {
        self.pace.begin();
    }

    /// Works on a block that somebody hears. Says whether it has done so.
    pub(crate) fn run(&mut self, block: &mut [f32; BLOCK], is_heard: bool) -> bool {
        if !self.pace.can_go_on() {
            return false;
        }
        if is_heard {
            self.rest = REST;
            self.work(block)
        } else {
            if self.rest > 0 {
                self.rest -= 1;
                self.work(&mut SILENCE_BLOCK.clone());
            }
            false
        }
    }

    fn work(&mut self, block: &mut [f32; BLOCK]) -> bool {
        let before = *block;
        let begin = Instant::now();
        let is_fine = self.machine.run(block) && block.iter().all(|sample| sample.is_finite());
        self.pace.note(begin);
        if is_fine {
            for sample in block {
                *sample = sample.clamp(-1.0, 1.0);
            }
        } else {
            self.pace.give_up();
            *block = before;
        }
        is_fine
    }
}
