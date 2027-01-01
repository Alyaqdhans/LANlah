//! Files as LANlah sends and receives them.
//!
//! - [`pack`] reads a file or a folder and works out the hashes that others check it with.
//! - A [`Stock`] is what this computer has of something that was sent, complete or not.
//!   It takes parts in any order, checks every one of them, and hands them out again.
//! - [`PartSet`] says which parts somebody has.
//!
//! Names come from other people and other systems, so [`clean_name`] makes them harmless
//! before anything is stored under them.

mod names;
mod pack;
mod parts;
mod stock;
mod system;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub use crate::names::{clean_name, free_path, short_name};
pub use crate::pack::{PackError, Packed, pack};
pub use crate::parts::PartSet;
pub use crate::stock::{Bookmark, Origin, Places, Stock, StockError};
pub use crate::system::free_space;

/// How far something has come that takes a while, for whoever waits for it. They can also
/// call it off.
#[derive(Debug, Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    is_cancelled: AtomicBool,
}

impl Progress {
    /// Bytes that are done.
    #[must_use]
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// All bytes, as far as that is known.
    #[must_use]
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// Whether it was called off.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.is_cancelled.load(Ordering::Relaxed)
    }

    /// Calls it off. It ends soon after that.
    pub fn cancel(&self) {
        self.is_cancelled.store(true, Ordering::Relaxed);
    }

    /// Says how far it is. Whatever follows comes on top of that.
    pub fn set(&self, done: u64, total: u64) {
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done, Ordering::Relaxed);
    }

    fn expect(&self, bytes: u64) {
        self.total.fetch_add(bytes, Ordering::Relaxed);
    }

    fn advance(&self, bytes: u64) {
        self.done.fetch_add(bytes, Ordering::Relaxed);
    }
}
