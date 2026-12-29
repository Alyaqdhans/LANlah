//! The language LANlah peers speak to each other.
//!
//! This crate performs no I/O. It defines:
//!
//! - [`id`]: identifiers for people, conversations, operations and files.
//! - [`identity`]: the Ed25519 key that *is* a person's identity.
//! - [`op`]: signed, append-only operations. Chat history is a replicated log of
//!   these, so any member can hand it to any other member without being trusted.
//! - [`order`]: roles and rights in groups, and what is decided about them.
//! - [`control`]: messages exchanged on the control stream of a connection.
//! - [`nameplate`]: names that people sign, so that others can pass them on.
//! - [`frame`]: length-delimited framing for control messages.
//! - [`sound`]: pieces of voices and of what a show sounds like, which travel next
//!   to the control stream.
//! - [`show`]: captions for the pictures of screens that somebody shares.
//! - [`piece`]: how these pictures are cut into pieces that people hand to each other.
//! - [`file`]: how files are cut into parts that can be checked on their own, listed
//!   and asked for.
//! - [`clock`]: the time, also if the clock of the computer is wrong.
//!
//! Everything is encoded with [`postcard`]. Enums only ever grow at the end, and
//! a peer that cannot decode a message skips it, so older and newer versions can
//! talk to each other.

pub mod card;
pub mod clock;
pub mod control;
pub mod file;
pub mod frame;
pub mod id;
pub mod identity;
pub mod nameplate;
pub mod op;
pub mod order;
pub mod piece;
pub mod show;
pub mod sound;

/// Application protocol negotiated during the TLS handshake.
///
/// Bump the number only for changes that older versions cannot skip over.
pub const ALPN: &[u8] = b"lanlah/1";
