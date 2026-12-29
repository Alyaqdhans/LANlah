//! A second pair of ears on the connection of the window.
//!
//! The rules are those of `wl_data_device` in the core protocol. Whoever breaks one of them loses
//! the connection, and with it the window, so this is careful with everything that it says.

use std::error::Error;
use std::io::{self, PipeReader, Read};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use raw_window_handle::RawDisplayHandle;
use wayland_backend::client::{Backend, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};

use super::{Carrying, Say, path_of};

/// How programs hand over files: as a list of addresses.
const FILES: &str = "text/uri-list";
/// The longest list that anybody reads, in bytes.
const LONGEST: u64 = 1 << 20;
/// How long somebody may take to hand it over.
const PATIENCE: Duration = Duration::from_secs(5);
/// The first version in which one says what is going to happen to a file.
const WITH_ACTIONS: u32 = 3;

/// Ends the thread when it is dropped, and waits for that.
#[derive(Debug)]
pub(super) struct Watch {
    /// The thread hears when this one is closed.
    door: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub(super) fn begin(display: RawDisplayHandle, say: Say) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = display else {
            return None;
        };
        // SAFETY: The window is open, so its connection exists. This does not close it, and whoever
        // does has dropped this before.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let watch = Self::on(Connection::from_backend(backend), say);
        watch
            .inspect_err(|error| tracing::debug!(%error, "nobody hears of files above the window"))
            .ok()
    }

    fn on(connection: Connection, say: Say) -> io::Result<Self> {
        let (door, bell) = UnixStream::pair()?;
        let thread = thread::Builder::new().name("carrying".to_owned());
        let thread = thread.spawn(move || {
            if let Err(error) = listen(&connection, &bell, say) {
                tracing::debug!(%error, "nobody hears of files above the window any more");
            }
        })?;
        Ok(Self {
            door: Some(door),
            thread: Some(thread),
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.door = None;
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// What is known about something that somebody could hand over.
#[derive(Default)]
struct Offered {
    has_files: AtomicBool,
    /// Whether both sides have agreed on what happens to them.
    is_agreed: AtomicBool,
}

struct Ear {
    say: Say,
    /// What is above the window at the moment.
    above: Option<WlDataOffer>,
    /// What somebody has let go of.
    dropped: Option<WlDataOffer>,
    /// Nobody wants to know any more.
    is_over: bool,
}

impl Ear {
    fn tell(&mut self, what: Carrying) {
        self.is_over |= !(self.say)(what);
    }
}

fn has_files(offer: &WlDataOffer) -> bool {
    let offered = offer.data::<Offered>();
    offered.is_some_and(|offered| offered.has_files.load(Ordering::Relaxed))
}

fn listen(connection: &Connection, bell: &UnixStream, say: Say) -> Result<(), Box<dyn Error>> {
    let (globals, mut queue) = registry_queue_init::<Ear>(connection)?;
    let handle = queue.handle();
    let manager: WlDataDeviceManager = globals.bind(&handle, 1..=WITH_ACTIONS, ())?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    let device = manager.get_data_device(&seat, &handle, ());
    let mut ear = Ear {
        say,
        above: None,
        dropped: None,
        is_over: false,
    };
    while !ear.is_over {
        queue.dispatch_pending(&mut ear)?;
        if let Some(offer) = ear.dropped.take() {
            for path in take(connection, bell, &offer).unwrap_or_default() {
                ear.tell(Carrying::Dropped(path));
            }
            continue;
        }
        connection.flush()?;
        let Some(guard) = connection.prepare_read() else {
            // Something has come in the meantime.
            continue;
        };
        if !wait(guard.connection_fd(), bell, None)? {
            break;
        }
        match guard.read() {
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
            result => drop(result?),
        }
    }
    if device.version() >= 2 {
        device.release();
    }
    connection.flush()?;
    Ok(())
}

/// Waits until there is something to read. Returns `false` when it is time to go.
fn wait(source: BorrowedFd<'_>, bell: &UnixStream, until: Option<Instant>) -> io::Result<bool> {
    let entry = |fd: BorrowedFd<'_>| libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut entries = [entry(source), entry(bell.as_fd())];
    loop {
        let time = until.map_or(-1, |until| {
            let left = until.saturating_duration_since(Instant::now());
            i32::try_from(left.as_millis()).unwrap_or(i32::MAX)
        });
        // SAFETY: Both are open for as long as this takes, and there are two of them.
        let count =
            unsafe { libc::poll(entries.as_mut_ptr(), entries.len() as libc::nfds_t, time) };
        match count {
            0 => return Err(io::ErrorKind::TimedOut.into()),
            1.. => return Ok(entries[1].revents == 0),
            _ => {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
    }
}

/// Lets somebody hand over what they have let go of.
fn take(
    connection: &Connection,
    bell: &UnixStream,
    offer: &WlDataOffer,
) -> io::Result<Vec<PathBuf>> {
    let (from, to) = io::pipe()?;
    offer.receive(FILES.to_owned(), to.as_fd());
    // The other side only sees the end when nobody here can write any more.
    let sent = connection.flush();
    drop(to);
    let list = sent
        .map_err(io::Error::other)
        .and_then(|()| read(from, bell));
    let offered = offer.data::<Offered>();
    let is_agreed = offered.is_some_and(|offered| offered.is_agreed.load(Ordering::Relaxed));
    // Saying that it is done without having agreed on anything would end the connection.
    if offer.version() >= WITH_ACTIONS && is_agreed && list.is_ok() {
        offer.finish();
    }
    offer.destroy();
    let list = list.inspect_err(|error| tracing::debug!(%error, "nobody hands over the files"))?;
    let lines = list.lines().map(str::trim);
    Ok(lines.filter_map(path_of).collect())
}

fn read(mut from: PipeReader, bell: &UnixStream) -> io::Result<String> {
    let until = Instant::now() + PATIENCE;
    let mut list = Vec::new();
    let mut piece = [0; 4096];
    loop {
        if !wait(from.as_fd(), bell, Some(until))? {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let count = from.read(&mut piece)?;
        if count == 0 {
            return String::from_utf8(list).map_err(io::Error::other);
        }
        list.extend_from_slice(&piece[..count]);
        if list.len() as u64 > LONGEST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Ear {
    fn event(
        _state: &mut Self,
        _proxy: &WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Ear: WlDataDeviceManager);

impl Dispatch<WlSeat, ()> for Ear {
    fn event(
        _state: &mut Self,
        _proxy: &WlSeat,
        _event: wl_seat::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataOffer, Offered> for Ear {
    fn event(
        _state: &mut Self,
        _proxy: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &Offered,
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } if mime_type == FILES => {
                data.has_files.store(true, Ordering::Relaxed);
            }
            wl_data_offer::Event::Action { dnd_action } => {
                let is_agreed = dnd_action != WEnum::Value(DndAction::None);
                data.is_agreed.store(is_agreed, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for Ear {
    fn event(
        state: &mut Self,
        _proxy: &WlDataDevice,
        event: wl_data_device::Event,
        _data: &(),
        _conn: &Connection,
        _qhandle: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter {
                serial,
                id: Some(offer),
                ..
            } => {
                if has_files(&offer) {
                    offer.accept(serial, Some(FILES.to_owned()));
                    if offer.version() >= WITH_ACTIONS {
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    state.tell(Carrying::Above);
                } else {
                    offer.accept(serial, None);
                }
                state.above = Some(offer);
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.above.take() {
                    if has_files(&offer) {
                        state.tell(Carrying::Gone);
                    }
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                if let Some(offer) = state.above.take() {
                    if has_files(&offer) {
                        state.dropped = Some(offer);
                    } else {
                        offer.destroy();
                    }
                }
            }
            // What somebody has copied is not meant for this one.
            wl_data_device::Event::Selection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }

    event_created_child!(Ear, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offered::default()),
    ]);
}

#[cfg(test)]
#[path = "wayland_tests.rs"]
mod tests;
