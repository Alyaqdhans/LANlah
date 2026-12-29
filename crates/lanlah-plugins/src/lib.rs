//! Runs what people add to LANlah, and lets it do only what the user allows.

pub mod author;
mod calls;
mod guest;
mod house;
mod keep;
pub mod looks;
pub mod manifest;
pub mod market;
mod mirror;
pub mod needs;
mod own;
pub mod package;
mod programs;
mod sandbox;
pub mod starter;
mod status;
pub mod trial;
pub mod types;
mod visitor;
mod voices;
mod wasi;
mod web;

#[cfg(test)]
mod tests;

pub use crate::guest::Talents;
pub use crate::house::{
    Candidate, Checked, Files, House, Mood, News, Player, Resident, Source, Surroundings, peek,
};
pub use crate::mirror::Mirror;
pub use crate::programs::{Program, Request};
pub use crate::status::{Line, Status};
pub use crate::visitor::{Who, Wording};
