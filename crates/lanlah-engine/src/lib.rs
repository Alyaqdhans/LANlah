//! Everything LANlah does, without its user interface.
//!
//! [`Engine::start`] runs the whole client on threads of its own. An interface
//! sends it [`Command`]s and shows what its [`Event`]s say. Nothing in here
//! waits for the interface, and the interface never waits for the engine, so
//! neither a slow network nor a slow disk can make the window stutter.

mod actor;
mod archive;
mod backlog;
mod clocks;
mod command;
mod depot;
mod event;
mod farewell;
mod files;
mod films;
mod luggage;
mod paths;
mod route;
pub mod settings;
mod shows;
mod steady;
mod voice;

#[cfg(test)]
mod tests;

use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use lanlah_audio::AudioError;
use lanlah_net::{Mesh, NetError};
use lanlah_punctual::Turn;
use lanlah_store::Store;
use lanlah_wire::clock::Clock;
use lanlah_wire::identity::IdentityError;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::mpsc;

pub use lanlah_audio::{
    BLOCK, Crate, Device, Devices, Effort, Hardware, Level, Machine, Machines, RATE, Reception,
    Recording, RecordingError, Shape, Side, Sound, Trouble, babble,
};
pub use lanlah_files::{PartSet, Places, clean_name, free_path};
pub use lanlah_net::{Network, NetworkKind, Past, Record, Second, Summary, Traffic};
pub use lanlah_pictures as pictures;
pub use lanlah_seal::{Password, SealError};
pub use lanlah_store::{
    Arrival, Audit, Brought, Chain, Charter, Content, Conversation, Dealt, Decree, Doubt, Effect,
    Entry, Exception, Exile, Flaw, Forgotten, Interest, Keep, Kind, Knot, LAST, Matter, Moment,
    Move, Office, Origin, Original, Outcome, PeerPreferences, Preview, Proposal, Quote, Reaction,
    Reason, Refusal, Role, Rules, SILENCE, Standing, StoreError, Tie, Tied, Usage, Verdict,
    Version, Vote, Whereabouts, fold,
};
pub use lanlah_video::{
    Card, Catalogue, Choice, Colours, Figures, Format, Label, Maker, Making, Makings, Offer,
    Planes, Scene, Scenery, Size, Source, Target, VideoError, Viewer, can_show, choose, encode_on,
    has_dialog,
};
pub use lanlah_wire as wire;

pub use crate::archive::Archive;
pub use crate::backlog::{Giver, Progress};
pub use crate::command::{Command, Packed, Part, Pick};
pub use crate::depot::{FileTrouble, Way};
pub use crate::event::FilmNews;
pub use crate::event::{Bridge, Stored};
pub use crate::event::{Connection, Draft, Event, FileDetails, FileInfo, FileNote, FileState};
pub use crate::event::{Handover, Inside, Insight, Notice, Partner, Person, Portion, Ready};
pub use crate::farewell::remove_everything;
pub use crate::files::{Lock, load_settings};
pub use crate::films::{
    Booth, Canvas, Contents, ENDINGS as FILM_ENDINGS, FilmPreview, FilmState, FilmTrouble,
    Key as FilmKey, Screening, Track, TrackKind, is_film, project,
};
pub use crate::luggage::{Guest, LuggageError, move_in, turn_away, unpack, welcome};
pub use crate::paths::Paths;
pub use crate::route::Serving;
pub use crate::settings::Settings;
pub use crate::shows::{Bell, Flow, Passing, Share, Shows};
pub use crate::voice::{GRACE, Voices};

use crate::clocks::Clocks;
use crate::depot::{Depot, Rack};
use crate::shows::Theatre;
use crate::voice::Switchboard;

/// Version of the application, as shown to other people.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The client could not be started.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartError {
    /// Another LANlah already uses this data folder.
    #[error("LANlah is already running")]
    AlreadyRunning,
    /// The operating system did not say where application data belongs.
    #[error("the folder for application data is unknown")]
    NoHome,
    /// The data folder cannot be used.
    #[error("the data folder cannot be used: {0}")]
    Files(#[from] io::Error),
    /// The stored identity cannot be used.
    #[error(transparent)]
    Identity(#[from] IdentityError),
    /// The chat history cannot be used.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The network cannot be used.
    #[error(transparent)]
    Net(#[from] NetError),
    /// The sound cannot be used.
    #[error(transparent)]
    Audio(#[from] AudioError),
}

/// What an engine finds around it.
#[derive(Clone, Debug, Default)]
pub struct Surroundings {
    /// What records and plays.
    pub hardware: Hardware,
    /// Rings whenever there is a new picture of a show.
    pub bell: Bell,
    /// Where films are opened. They come from others, so that should be in a process of its own.
    pub booth: Booth,
    /// Says what time it is.
    pub clock: Clock,
    /// Which version it says it is, if that is not the truth.
    pub version: Option<&'static str>,
    /// How much later it hears what has become of a file, as on a slow computer.
    #[cfg(test)]
    pub(crate) lag: Duration,
}

/// Everything that waits for the network happens in here. While somebody talks, shows or watches
/// something, it goes before other programs, or voices would be late next to a game that needs the
/// whole processor.
fn runtime() -> io::Result<Runtime> {
    Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("lanlah-net")
        // Only those that send and receive hear of that. Others do work that takes a while.
        .on_thread_unpark(Turn::follow)
        .enable_all()
        .build()
}

/// Asks an [`Engine`] to do something, from wherever that is wanted.
#[derive(Clone, Debug)]
pub struct Commander(mpsc::UnboundedSender<Command>);

impl Commander {
    /// The same as [`Engine::send`]. Nothing happens if the engine has stopped.
    pub fn send(&self, command: Command) {
        // Whoever still wants something then is about to stop as well.
        drop(self.0.send(command));
    }

    /// One that nobody listens to, but the receiver.
    #[must_use]
    pub fn detached() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (commands, queue) = mpsc::unbounded_channel();
        (Self(commands), queue)
    }
}

/// A running client.
#[derive(Debug)]
pub struct Engine {
    commands: mpsc::UnboundedSender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// Starts the client with the data in `paths`.
    ///
    /// The first event is always [`Event::Ready`].
    ///
    /// # Errors
    ///
    /// Fails when the stored data or the network cannot be used.
    pub fn start(
        paths: Paths,
        settings: Settings,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), StartError> {
        Self::start_in(paths, settings, Surroundings::default())
    }

    /// Like [`Engine::start`], but in other surroundings.
    ///
    /// # Errors
    ///
    /// Fails when the stored data or the network cannot be used.
    pub fn start_in(
        paths: Paths,
        settings: Settings,
        surroundings: Surroundings,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Event>), StartError> {
        let identity = Arc::new(files::load_identity(&paths.identity())?);
        let Surroundings {
            hardware,
            bell,
            booth,
            clock,
            version,
            #[cfg(test)]
            lag,
        } = surroundings;
        let mut store = Store::open(&paths.history(), identity.peer())?;
        store.set_clock(clock.clone());
        let clocks = Clocks::new(clock.clone(), store.clock_note()?);
        let people = store.peers()?;
        let config = actor::mesh_config(&settings, &store, &people)?;

        let runtime = runtime()?;
        let (mesh, arrivals) = {
            let _entered = runtime.enter();
            Mesh::start(&identity, config)?
        };

        let (commands, queue) = mpsc::unbounded_channel();
        let (events, receiver) = mpsc::unbounded_channel();
        let me = identity.peer();
        let voices = Switchboard::new(me, &settings, hardware, clock.clone(), events.clone())?;
        let (stage, cues) = mpsc::unbounded_channel();
        let film_bell = bell.clone();
        let audio = Arc::clone(voices.audio());
        let theatre = Theatre::new(
            Arc::clone(&identity),
            events.clone(),
            stage,
            bell,
            audio,
            mesh.line(),
            &settings,
        );
        let (clerks, reports) = mpsc::unbounded_channel();
        #[cfg(test)]
        let reports = tests::later(reports, lag, &runtime);
        let rack = Rack::new(paths.files());
        let depot = Depot::new(rack, booth.clone(), &settings.files, clerks);
        let cinema = actor::Cinema::new(booth, film_bell);
        let actor = actor::Actor::new(
            identity, store, &people, settings, paths, clock, clocks, mesh, voices, theatre, depot,
            cinema, events,
        );
        let actor = actor.saying(version.unwrap_or(VERSION));
        let thread = std::thread::Builder::new()
            .name("lanlah-engine".to_owned())
            .spawn(move || {
                runtime.block_on(actor.run(queue, arrivals, cues, reports));
                runtime.shutdown_timeout(Duration::from_secs(1));
            })?;
        let engine = Self {
            commands,
            thread: Some(thread),
        };
        Ok((engine, receiver))
    }

    /// Asks the client to do something.
    pub fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::error!("the engine has stopped");
        }
    }

    /// Lets others ask for something as well.
    #[must_use]
    pub fn commander(&self) -> Commander {
        Commander(self.commands.clone())
    }

    /// Says goodbye to everybody and waits until all data is written.
    pub fn quit(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(thread) = self.thread.take() {
            // The engine may have stopped by itself.
            drop(self.commands.send(Command::Quit));
            if thread.join().is_err() {
                tracing::error!("the engine crashed");
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}
