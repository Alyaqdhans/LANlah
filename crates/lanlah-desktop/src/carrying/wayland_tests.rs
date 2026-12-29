//! A desktop that knows nothing but how to carry files over a window.

use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use wayland_client::protocol::wl_compositor as client_compositor;
use wayland_client::protocol::wl_surface as client_surface;
use wayland_server::backend::ClientData;
use wayland_server::protocol::wl_compositor::{self, WlCompositor};
use wayland_server::protocol::wl_data_device::{self as device, WlDataDevice as Device};
use wayland_server::protocol::wl_data_device_manager::{
    self as manager, WlDataDeviceManager as Manager,
};
use wayland_server::protocol::wl_data_offer::{self as offer, WlDataOffer as Offer};
use wayland_server::protocol::wl_seat::{self as seat, WlSeat as Seat};
use wayland_server::protocol::wl_surface::{self as surface, WlSurface as Surface};
use wayland_server::{Client, DataInit, Display, DisplayHandle, GlobalDispatch, New, Resource};

use super::*;

/// What somebody does with the mouse.
enum Hand {
    /// Comes over the window with something of these kinds.
    Enter(&'static [&'static str]),
    Leave,
    LetGo,
}

/// What a window says about what is above it.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Accepts(Option<String>),
    WouldCopy,
    Receives(String),
    Finishes,
    Destroys,
}

struct Desktop {
    version: u32,
    devices: Vec<Device>,
    surface: Option<Surface>,
    said: Sender<Said>,
    /// What is in the hand, or nothing if whoever carries it never hands it over.
    list: Option<&'static str>,
    /// Those who still wait for it.
    waiting: Vec<OwnedFd>,
}

struct Nobody;

impl ClientData for Nobody {}

impl GlobalDispatch<WlCompositor, ()> for Desktop {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<WlCompositor>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl GlobalDispatch<Seat, ()> for Desktop {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<Seat>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl GlobalDispatch<Manager, ()> for Desktop {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<Manager>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl wayland_server::Dispatch<WlCompositor, ()> for Desktop {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &WlCompositor,
        request: wl_compositor::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let wl_compositor::Request::CreateSurface { id } = request {
            state.surface = Some(data_init.init(id, ()));
        }
    }
}

impl wayland_server::Dispatch<Surface, ()> for Desktop {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &Surface,
        _request: surface::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
    }
}

impl wayland_server::Dispatch<Seat, ()> for Desktop {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &Seat,
        _request: seat::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
    }
}

impl wayland_server::Dispatch<Manager, ()> for Desktop {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &Manager,
        request: manager::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetDataDevice { id, .. } = request {
            state.devices.push(data_init.init(id, ()));
        }
    }
}

impl wayland_server::Dispatch<Device, ()> for Desktop {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &Device,
        request: device::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        if matches!(request, device::Request::Release) {
            state.devices.retain(|device| device != resource);
        }
    }
}

impl wayland_server::Dispatch<Offer, ()> for Desktop {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &Offer,
        request: offer::Request,
        _data: &(),
        _dhandle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        let said = match request {
            offer::Request::Accept { mime_type, .. } => Said::Accepts(mime_type),
            offer::Request::SetActions { .. } => {
                resource.action(manager::DndAction::Copy);
                Said::WouldCopy
            }
            offer::Request::Receive { mime_type, fd } => {
                match state.list {
                    Some(list) => File::from(fd).write_all(list.as_bytes()).unwrap(),
                    None => state.waiting.push(fd),
                }
                Said::Receives(mime_type)
            }
            offer::Request::Finish => Said::Finishes,
            offer::Request::Destroy => Said::Destroys,
            _ => return,
        };
        // The test may be over already.
        drop(state.said.send(said));
    }
}

impl Desktop {
    fn follow(&self, hand: &Hand, display: &DisplayHandle) {
        // Some desktops only know the last one.
        let device = self.devices.last().unwrap();
        match hand {
            Hand::Enter(kinds) => {
                let client = device.client().unwrap();
                let offer = client.create_resource::<Offer, (), Self>(display, self.version, ());
                let offer = offer.unwrap();
                device.data_offer(&offer);
                for kind in *kinds {
                    offer.offer((*kind).to_owned());
                }
                if self.version >= WITH_ACTIONS {
                    offer.source_actions(manager::DndAction::Copy | manager::DndAction::Move);
                }
                device.enter(7, self.surface.as_ref().unwrap(), 10.0, 10.0, Some(&offer));
            }
            Hand::Leave => device.leave(),
            Hand::LetGo => device.drop(),
        }
    }
}

/// A window on such a desktop.
struct Stage {
    connection: Connection,
    hands: Sender<Hand>,
    said: Receiver<Said>,
    /// Whether the desktop can go.
    is_over: Arc<AtomicBool>,
    desktop: Option<JoinHandle<()>>,
}

/// The part of the window that opens it, which is winit in LANlah.
struct Opener;

impl Dispatch<WlRegistry, GlobalListContents> for Opener {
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

delegate_noop!(Opener: client_compositor::WlCompositor);
delegate_noop!(Opener: ignore client_surface::WlSurface);

impl Stage {
    /// Nothing without the library that every program on Wayland uses.
    fn new(version: u32, list: Option<&'static str>) -> Option<Self> {
        let (here, there) = UnixStream::pair().unwrap();
        let (tell, said) = mpsc::channel();
        let (hands, orders) = mpsc::channel::<Hand>();
        let is_over = Arc::new(AtomicBool::new(false));
        let closes = Arc::clone(&is_over);
        let desktop = thread::spawn(move || {
            let mut display = Display::<Desktop>::new().unwrap();
            let mut handle = display.handle();
            handle.create_global::<Desktop, WlCompositor, ()>(4, ());
            handle.create_global::<Desktop, Seat, ()>(1, ());
            handle.create_global::<Desktop, Manager, ()>(version, ());
            handle.insert_client(there, Arc::new(Nobody)).unwrap();
            let mut desktop = Desktop {
                version,
                devices: Vec::new(),
                surface: None,
                said: tell,
                list,
                waiting: Vec::new(),
            };
            while !closes.load(Ordering::Relaxed) {
                display.dispatch_clients(&mut desktop).unwrap();
                // Nobody can carry anything over a window that does not listen yet.
                let is_ready = desktop.surface.is_some() && !desktop.devices.is_empty();
                match is_ready.then(|| orders.try_recv()) {
                    Some(Ok(hand)) => desktop.follow(&hand, &handle),
                    _ => thread::sleep(Duration::from_millis(1)),
                }
                display.flush_clients().unwrap();
            }
        });
        let Ok(connection) = Connection::from_socket(here) else {
            println!("libwayland-client is not here, so nothing was tried");
            is_over.store(true, Ordering::Relaxed);
            return None;
        };
        let (globals, queue) = registry_queue_init::<Opener>(&connection).unwrap();
        let compositor: client_compositor::WlCompositor =
            globals.bind(&queue.handle(), 4..=4, ()).unwrap();
        compositor.create_surface(&queue.handle(), ());
        connection.flush().unwrap();
        Some(Self {
            connection,
            hands,
            said,
            is_over,
            desktop: Some(desktop),
        })
    }

    fn does(&self, hand: Hand) {
        self.hands.send(hand).unwrap();
    }

    fn watch(&self) -> (Watch, Receiver<Carrying>) {
        let (tell, heard) = mpsc::channel();
        let watch = Watch::on(
            self.connection.clone(),
            Box::new(move |what| tell.send(what).is_ok()),
        );
        (watch.unwrap(), heard)
    }

    fn said(&self) -> Said {
        self.said.recv_timeout(PATIENCE).unwrap()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        let result = self.desktop.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn next(heard: &Receiver<Carrying>) -> Carrying {
    heard.recv_timeout(PATIENCE).unwrap()
}

const LIST: &str = "file:///home/me/my%20notes.txt\r\n# a remark\r\nhttps://example.org/a\r\nfile:///tmp/%D9%86\r\n";

#[test]
fn files_come_out_of_the_hand() {
    for version in [WITH_ACTIONS, 1] {
        let Some(stage) = Stage::new(version, Some(LIST)) else {
            return;
        };
        let (watch, heard) = stage.watch();
        stage.does(Hand::Enter(&["text/plain", FILES]));
        assert_eq!(next(&heard), Carrying::Above);
        assert_eq!(stage.said(), Said::Accepts(Some(FILES.to_owned())));
        // Somebody thinks better of it.
        if version >= WITH_ACTIONS {
            assert_eq!(stage.said(), Said::WouldCopy);
        }
        stage.does(Hand::Leave);
        assert_eq!(next(&heard), Carrying::Gone);
        assert_eq!(stage.said(), Said::Destroys);

        stage.does(Hand::Enter(&[FILES]));
        assert_eq!(next(&heard), Carrying::Above);
        stage.said();
        if version >= WITH_ACTIONS {
            stage.said();
        }
        stage.does(Hand::LetGo);
        assert_eq!(
            next(&heard),
            Carrying::Dropped("/home/me/my notes.txt".into())
        );
        assert_eq!(next(&heard), Carrying::Dropped("/tmp/ن".into()));
        assert_eq!(stage.said(), Said::Receives(FILES.to_owned()));
        // Older desktops do not know that word, and would end the connection.
        if version >= WITH_ACTIONS {
            assert_eq!(stage.said(), Said::Finishes);
        }
        assert_eq!(stage.said(), Said::Destroys);
        drop(watch);
        heard.try_recv().unwrap_err();
    }
}

#[test]
fn whatever_is_no_file_passes_by() {
    let Some(stage) = Stage::new(WITH_ACTIONS, Some("a word")) else {
        return;
    };
    let (_watch, heard) = stage.watch();
    stage.does(Hand::Enter(&["text/plain"]));
    assert_eq!(stage.said(), Said::Accepts(None));
    stage.does(Hand::LetGo);
    assert_eq!(stage.said(), Said::Destroys);
    // The next one is heard again, and nothing before that.
    stage.does(Hand::Enter(&[FILES]));
    assert_eq!(next(&heard), Carrying::Above);
}

#[test]
fn nobody_waits_for_somebody_who_never_hands_it_over() {
    let Some(stage) = Stage::new(WITH_ACTIONS, None) else {
        return;
    };
    let (watch, heard) = stage.watch();
    stage.does(Hand::Enter(&[FILES]));
    assert_eq!(next(&heard), Carrying::Above);
    stage.does(Hand::LetGo);
    let is_asked = |said: Said| said == Said::Receives(FILES.to_owned());
    while !is_asked(stage.said()) {}
    let begin = Instant::now();
    drop(watch);
    assert!(begin.elapsed() < PATIENCE / 2, "{:?}", begin.elapsed());
    heard.try_recv().unwrap_err();
}

#[test]
fn a_new_window_listens_anew() {
    let Some(stage) = Stage::new(WITH_ACTIONS, Some(LIST)) else {
        return;
    };
    let (first, _) = stage.watch();
    let (second, heard) = stage.watch();
    drop(first);
    stage.does(Hand::Enter(&[FILES]));
    assert_eq!(next(&heard), Carrying::Above);
    drop(second);
}
