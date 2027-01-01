//! AV1 with the processor.
//!
//! Every client can do this, whatever its system and its graphics adapter are.
//! For programs and documents it is also the best there is: AV1 knows that letters
//! repeat and that programs have few colours, and it needs a fraction of the bits
//! of any other format for a picture without a flaw. Because little changes, that
//! costs little time. Games and films are too much for it on most computers, which
//! is what graphics adapters are for.

mod decoder;
mod encoder;
mod novelty;
mod references;

pub(crate) use decoder::Decoder;
pub(crate) use encoder::{Encoder, check};
pub(crate) use references::KEPT;
