//! Threads that have their turn in time, and timers that go off when they should.
//!
//! A game or something that is being built can keep the whole processor busy. Then everybody has
//! to wait for a turn, and if LANlah waits like all the others, a voice comes half a second late or
//! not at all. But whatever has to be on time takes next to no time: a packet, a piece of sound, a
//! picture that the graphics adapter encodes. So such threads go first, which nobody else notices,
//! and whatever can wait goes last.
//!
//! No system needs special rights for that, not even Linux, if `RealtimeKit` is there, which
//! nearly every desktop has.

#[cfg(target_os = "linux")]
mod kit;
mod rush;
mod timers;
mod turns;

pub use rush::Rush;
pub use timers::Precision;
pub use turns::Turn;
