//! Shows everything this crate has to offer for a while, and says what somebody does with it.
//!
//! ```text
//! cargo run -p lanlah-desktop --example desk -- <PNG file with an icon> [seconds] [dark|light]
//! ```
//!
//! The menu looks like the system unless it is told otherwise.
//!
//! On macOS, it only works as part of a bundle.

use std::path::{Path, PathBuf};
use std::time::Duration;

use lanlah_desktop::{Button, Face, Herald, Item, Notice, Picture, Reply, Shade, Tray, Urgency};

const COPPER: [u8; 3] = [216, 130, 84];
const LIGHT: [u8; 3] = [240, 240, 230];

fn choice(id: u32, text: &str, is_on: Option<bool>) -> Item {
    Item::Choice {
        id,
        text: text.to_owned(),
        is_on,
        is_usable: true,
    }
}

/// A disc on a dark ground, or on none in the menu bar of macOS.
fn picture(side: u32, color: [u8; 3]) -> Picture {
    let middle = f64::from(side) / 2.0;
    let pixel = |number: u32| {
        let away = |place: u32| f64::from(place) + 0.5 - middle;
        let is_inside = away(number % side).hypot(away(number / side)) < middle * 0.6;
        let [red, green, blue] = if is_inside { color } else { [12, 32, 30] };
        let has_ground = is_inside || !cfg!(target_os = "macos");
        [red, green, blue, if has_ground { 255 } else { 0 }]
    };
    Picture {
        side,
        pixels: (0..side * side).flat_map(pixel).collect(),
    }
}

fn face(color: [u8; 3], tip: &str) -> Face {
    let kinds = vec![
        choice(21, "On the line", Some(true)),
        choice(22, "Do not disturb", Some(false)),
    ];
    Face {
        pictures: [16, 20, 24, 32, 48].map(|side| picture(side, color)).into(),
        tip: tip.to_owned(),
        menu: vec![
            choice(1, "Open LANlah", None),
            Item::Line,
            Item::Menu {
                text: "الحالة".to_owned(),
                items: kinds,
            },
            Item::Line,
            choice(2, "Quit", None),
        ],
        is_rtl: false,
        shade: match std::env::args().nth(3).as_deref() {
            Some(name) => Shade {
                is_dark: name == "dark",
                is_usual: false,
            },
            None => Shade::default(),
        },
    }
}

/// Everything there is to see.
struct Show {
    tray: Tray,
    herald: Herald,
    icon: PathBuf,
}

/// Seconds after which each step comes. The last one takes as long as somebody wants.
const PAUSES: [u64; 4] = [2, 8, 2, 20];

impl Show {
    #[expect(clippy::print_stdout, reason = "that is all it does")]
    fn new(icon: &Path) -> std::io::Result<Self> {
        struct Nothing;
        impl raw_window_handle::HasWindowHandle for Nothing {
            fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
                let view = raw_window_handle::AppKitWindowHandle::new(std::ptr::NonNull::dangling());
                Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(view.into()) })
            }
        }
        lanlah_desktop::wear(&Nothing, &[picture(512, [80, 200, 140])]);
        let tray = Tray::show(face(COPPER, "LANlah"), |touch| println!("icon: {touch:?}"))?;
        let answered = |answer| println!("notice: {answer:?}");
        let herald = Herald::new(icon.to_owned(), answered)?;
        println!("everything is there");
        let icon = icon.to_owned();
        Ok(Self { tray, herald, icon })
    }

    #[expect(clippy::print_stdout, reason = "that is all it does")]
    fn step(&mut self, number: usize) {
        let message = Notice {
            tag: "chat".to_owned(),
            title: "LAN party".to_owned(),
            text: "Basma: Who brings the long cable?".to_owned(),
            picture: Some(self.icon.clone()),
            reply: Some(Reply {
                hint: "Write to LAN party".to_owned(),
                send: "Send".to_owned(),
            }),
            has_sound: true,
            ..Notice::default()
        };
        let button = |id: &str, text: &str| Button {
            id: id.to_owned(),
            text: text.to_owned(),
        };
        match number {
            0 => {
                self.herald.tell(message);
                self.tray.change(face(LIGHT, "LANlah\n1 new message"));
                println!("a message has arrived");
            }
            1 => {
                self.herald.tell(Notice {
                    text: "سالم: أنا <b>أحضره</b> & more".to_owned(),
                    urgency: Urgency::Quiet,
                    ..message
                });
                println!("another one has taken its place");
            }
            2 => {
                self.herald.tell(Notice {
                    tag: "call".to_owned(),
                    title: "Basma".to_owned(),
                    text: "is calling you".to_owned(),
                    buttons: vec![button("decline", "Decline"), button("answer", "Answer")],
                    urgency: Urgency::Call,
                    ..Notice::default()
                });
                println!("somebody calls");
            }
            _ => {
                self.herald.withdraw("call");
                self.herald.withdraw("chat");
                println!("nobody calls any more");
            }
        }
    }
}

fn arguments() -> (PathBuf, [u64; 4]) {
    let mut arguments = std::env::args().skip(1);
    let icon = PathBuf::from(arguments.next().unwrap_or_default());
    let mut pauses = PAUSES;
    if let Some(seconds) = arguments.next().and_then(|text| text.parse().ok()) {
        pauses[3] = seconds;
    }
    (icon, pauses)
}

#[cfg(not(target_os = "macos"))]
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let (icon, pauses) = arguments();
    let mut show = Show::new(&icon)?;
    for (number, seconds) in pauses.into_iter().enumerate() {
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        show.step(number);
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    Ok(())
}

/// The menu bar and the Dock belong to the main thread, which only works on events there.
#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    use std::cell::RefCell;

    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate};
    use objc2_foundation::NSObject;

    thread_local! {
        static SHOW: RefCell<Option<Show>> = const { RefCell::new(None) };
    }

    define_class!(
        // SAFETY: Its parent allows everything, and it has no `Drop` of its own.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DeskDelegate"]
        struct Delegate;

        // SAFETY: The parent has all of this.
        unsafe impl NSObjectProtocol for Delegate {}

        // SAFETY: All methods are optional.
        unsafe impl NSApplicationDelegate for Delegate {}
    );

    let (icon, pauses) = arguments();
    let main = MainThreadMarker::new().ok_or_else(|| std::io::Error::other("another thread"))?;
    let application = NSApplication::sharedApplication(main);
    // SAFETY: This is how every object of the parent begins.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(main), init] };
    application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    application.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        DispatchQueue::main().exec_async(move || {
            lanlah_desktop::watch_dock(|touch| eprintln!("dock: {touch:?}"));
            let show = Show::new(&icon).inspect_err(|error| eprintln!("{error}"));
            SHOW.set(show.ok());
        });
        for (number, seconds) in pauses.into_iter().enumerate() {
            std::thread::sleep(Duration::from_secs(seconds));
            DispatchQueue::main().exec_async(move || {
                SHOW.with_borrow_mut(|show| show.iter_mut().for_each(|show| show.step(number)));
            });
        }
        std::thread::sleep(Duration::from_secs(2));
        DispatchQueue::main().exec_async(|| {
            drop(SHOW.take());
            std::process::exit(0);
        });
    });
    application.run();
    Ok(())
}
