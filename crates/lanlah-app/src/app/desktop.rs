//! LANlah besides its main window: the icon next to the clock, what happens when the window
//! is closed, and how it opens again where it was.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use iced::futures::stream;
use iced::window::{self, Mode};
use iced::{Point, Rectangle, Size, Task};
use lanlah_desktop::{
    Autostart, Carrying, Curfew, Face, Item, Picture, Placement, Shade, Token, Touch, Tray, Watch,
};
use lanlah_engine::settings::{Noise, Theme};
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::{Paths, Settings};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::files::Action;
use super::looks::Worn;
use super::preferences::{self, Page};
use super::{App, Message, SIZE, Tone, plugins, scale, voice};
use crate::releases::Version;
use crate::render;
use crate::splash;
use crate::ui::i18n::{Counted, Phrase};
use crate::ui::opening;
use crate::ui::sign::{self, Call, Mood, Paint};

/// How long a window that comes back has to be there before the logo appears instead. Many
/// graphics cards do not need that long.
const SHORTLY: Duration = Duration::from_millis(200);

/// What can be chosen in the menu of the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Open,
    Answer,
    Decline,
    Mute,
    Deafen,
    Noise,
    LeaveVoice,
    Online,
    Idle,
    Busy,
    Hidden,
    Settings,
    Quit,
    Autostart,
}

impl Choice {
    /// Everything there is, with a name for tests.
    pub(crate) const ALL: [(Self, &str); 14] = [
        (Self::Open, "open"),
        (Self::Answer, "answer"),
        (Self::Decline, "decline"),
        (Self::Mute, "mute"),
        (Self::Deafen, "deafen"),
        (Self::Noise, "noise"),
        (Self::LeaveVoice, "leave"),
        (Self::Online, "online"),
        (Self::Idle, "idle"),
        (Self::Busy, "busy"),
        (Self::Hidden, "hidden"),
        (Self::Settings, "settings"),
        (Self::Quit, "quit"),
        (Self::Autostart, "autostart"),
    ];

    /// The number by which the system knows it.
    const fn number(self) -> u32 {
        self as u32
    }

    fn from_number(number: u32) -> Option<Self> {
        let place = usize::try_from(number).ok()?;
        Self::ALL.get(place).map(|(choice, _)| *choice)
    }

    /// How the user appears to others after that, if that is what it is about.
    const fn availability(self) -> Option<Availability> {
        match self {
            Self::Online => Some(Availability::Online),
            Self::Idle => Some(Availability::Idle),
            Self::Busy => Some(Availability::Busy),
            Self::Hidden => Some(Availability::Hidden),
            _ => None,
        }
    }

    /// Something that can be chosen at the moment.
    fn offer(self, text: impl Into<String>) -> Item {
        Item::Choice {
            id: self.number(),
            text: text.into(),
            is_on: None,
            is_usable: true,
        }
    }

    /// Something that is on or off, and changes when it is chosen.
    fn tick(self, text: impl Into<String>, is_on: bool) -> Item {
        Item::Choice {
            id: self.number(),
            text: text.into(),
            is_on: Some(is_on),
            is_usable: true,
        }
    }
}

/// What the icon says and offers. The pictures follow from that.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    mood: Mood,
    paint: Paint,
    tip: String,
    menu: Vec<Item>,
    is_rtl: bool,
    shade: Shade,
}

impl Look {
    fn face(self) -> Face {
        let pictures = sign::SIDES.map(|side| Picture {
            side,
            #[cfg(target_os = "macos")]
            pixels: sign::stencil(side, self.mood),
            #[cfg(not(target_os = "macos"))]
            pixels: sign::draw(side, self.mood, &self.paint),
        });
        Face {
            pictures: pictures.into(),
            tip: self.tip,
            menu: self.menu,
            is_rtl: self.is_rtl,
            shade: self.shade,
        }
    }
}

/// What LANlah remembers about its window, and about what the user has heard already. Nobody
/// would call that a setting, so it has a file of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Memory {
    /// Width and height of what is in the window, if the size of everything were 100%.
    size: Option<[f32; 2]>,
    is_maximized: bool,
    /// Where the system says it is: from the left and the top, and how wide and high.
    place: Option<[f64; 4]>,
    /// Whether the user has been told that everything goes on without the window.
    is_known: bool,
    /// The newest version of LANlah that the user has been told about.
    told: Option<Version>,
    /// The one that has run here at last. Nobody wrote that down before 0.9.0.
    version: Option<Version>,
}

impl Memory {
    fn read(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        toml::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(%error, "nobody knows where the window was");
            Self::default()
        })
    }

    /// Writes it down if anything has changed.
    fn write(self, file: &Path) {
        if self == Self::read(file) {
            return;
        }
        let text = toml::to_string(&self).unwrap_or_default();
        if let Err(error) = std::fs::write(file, text) {
            tracing::warn!(%error, "nobody will know where the window was");
        }
    }

    /// What the window looks like when it opens.
    fn window(&self, scale: f32) -> window::Settings {
        let size = self.size.map_or(SIZE, |[width, height]| {
            // Somebody may have edited the file.
            let limit = |value: f32| (value / scale).clamp(100.0, 20_000.0);
            Size::new(limit(width), limit(height))
        });
        window::Settings {
            size,
            maximized: self.is_maximized && self.placement().is_none(),
            // It is shown as soon as it is where it should be.
            visible: self.placement().is_none(),
            ..crate::window()
        }
    }

    fn placement(&self) -> Option<Placement> {
        // Tests have a place of their own.
        let [x, y, width, height] = self.place.filter(|_| !cfg!(feature = "remote"))?;
        Some(Placement {
            x,
            y,
            width,
            height,
            is_maximized: self.is_maximized,
        })
    }

    /// Puts the window where it was and shows it.
    fn restore<T: Send + 'static>(self, id: window::Id) -> Task<T> {
        let Some(place) = self.placement() else {
            return Task::none();
        };
        let put = window::run(id, move |window| place.restore(window)).discard();
        let shown = put.chain(window::set_mode(id, Mode::Windowed));
        if place.is_maximized {
            shown.chain(window::maximize(id, true))
        } else {
            shown
        }
    }
}

/// Everything about the desktop.
pub(crate) struct State {
    /// Whether the main window is open.
    pub(crate) has_window: bool,
    /// Whether there is a place for the icon, and it is there.
    pub(crate) has_place: bool,
    /// Whether LANlah starts together with the computer. The system is asked when somebody
    /// wants to know.
    pub(crate) starts: Option<bool>,
    tray: Option<Tray>,
    look: Option<Look>,
    /// What the system shows of the windows.
    worn: Option<(Shade, Paint)>,
    touches: UnboundedSender<Touch>,
    /// What was open when the window was closed.
    left: Option<ConversationId>,
    /// Whether the window opens when somebody has updated LANlah.
    comes_back: Option<bool>,
    /// Hears of files that somebody carries over the window, where nobody else does.
    pub(super) watch: Option<Arc<Watch>>,
    /// Hears when it is time to go. The system waits for as long as this exists.
    _curfew: Option<Curfew>,
}

impl State {
    /// Also returns what somebody does with the icon.
    pub(super) fn new(
        has_window: bool,
        curfew: Option<Curfew>,
    ) -> (Self, UnboundedReceiver<Touch>) {
        let (touches, list) = mpsc::unbounded_channel();
        #[cfg(target_os = "macos")]
        if !cfg!(feature = "remote") {
            let touches = touches.clone();
            lanlah_desktop::watch_dock(move |touch| {
                // Nobody listens any more while quitting.
                let _ = touches.send(touch);
            });
        }
        let this = Self {
            has_window,
            has_place: false,
            starts: None,
            tray: None,
            look: None,
            worn: None,
            touches,
            left: None,
            comes_back: None,
            watch: None,
            _curfew: curfew,
        };
        (this, list)
    }
}

/// The file with what is remembered about the window.
fn memory(paths: &Paths) -> PathBuf {
    paths.window()
}

/// The newest version that the user has heard about.
pub(super) fn told_version(paths: &Paths) -> Option<Version> {
    Memory::read(&memory(paths)).told
}

/// Whether an older version has run here before this one. From now on, this one has.
pub(super) fn is_updated(paths: &Paths) -> bool {
    let file = memory(paths);
    let was_here = file.exists();
    let known = Memory::read(&file);
    let version = Version::own();
    Memory { version, ..known }.write(&file);
    was_here && known.version < version
}

/// Shows the logo until there is a window, if the user likes that. The window has to be there
/// without it for so long.
pub(crate) fn greet(paths: &Paths, settings: &Settings, worn: &Worn, patience: Duration) {
    let look = &settings.appearance;
    if !look.splash || cfg!(test) {
        return;
    }
    let colors = super::colors(settings, worn, is_dark());
    let memory = Memory::read(&memory(paths));
    let place = memory.placement().map(|place| Rectangle {
        x: place.x as f32,
        y: place.y as f32,
        width: place.width as f32,
        height: place.height as f32,
    });
    // The windows of tests are where nobody sees them, and so is this.
    let away = Rectangle::new(Point::new(-5000.0, 0.0), SIZE);
    splash::begin(splash::Look {
        sheet: colors.sheet,
        ink: colors.ink,
        line: colors.line,
        faint: colors.faint,
        rtl: worn.lang(look).is_rtl(),
        moves: look.motion,
        scale: scale(settings),
        place: place.or(cfg!(feature = "remote").then_some(away)),
        is_maximized: memory.is_maximized,
        patience,
    });
}

/// Whether the system wants everything to be dark, as far as anybody can say that at once.
pub(super) fn is_dark() -> Option<bool> {
    #[cfg(windows)]
    return lanlah_desktop::is_dark();
    #[cfg(not(windows))]
    None
}

/// Opens the main window where it was.
pub(super) fn open_window(paths: &Paths, settings: &Settings) -> (window::Id, Task<Message>) {
    render::expect_main();
    let memory = Memory::read(&memory(paths));
    let (id, opened) = window::open(memory.window(scale(settings)));
    (id, opened.then(move |id| memory.restore(id)))
}

/// Some desktops want to know why a window should come to the front.
pub(super) fn show_token<T: Send + 'static>(id: window::Id, token: Token) -> Task<T> {
    token.map_or_else(Task::none, |token| {
        window::run(id, move |window| lanlah_desktop::activate(window, &token)).discard()
    })
}

/// Everything that arrives, one after the other.
pub(super) fn arrivals<T: Send + 'static>(
    list: UnboundedReceiver<T>,
) -> impl stream::Stream<Item = T> {
    stream::unfold(list, |mut list| async {
        list.recv().await.map(|one| (one, list))
    })
}

/// Hears of files that somebody carries over a window, where the library for windows does not say
/// so. The newest window is the one that counts, see [`Watch::begin`].
pub(super) fn hear_of_files(id: window::Id) -> Task<Message> {
    let (tell, list) = mpsc::unbounded_channel();
    let watch = window::run(id, move |window| {
        let watch = Watch::begin(window, move |what| tell.send(what).is_ok());
        Message::Watched(watch.map(Arc::new))
    });
    let carried = Task::run(arrivals(list), |what| {
        Message::Files(match what {
            Carrying::Above => Action::Hover(true),
            Carrying::Gone => Action::Hover(false),
            Carrying::Dropped(path) => Action::Drop(path),
        })
    });
    Task::batch([watch, carried])
}

impl App {
    // --- The icon ---------------------------------------------------------------

    /// How things are, for everybody who only looks at the icon.
    fn mood(&self) -> Mood {
        let mut people = self.people.values();
        let voices = &self.voice.voices;
        let call = voices.own.map(|_| {
            if voices.is_deafened {
                Call::Deaf
            } else if voices.is_muted {
                Call::Muted
            } else if self.voice.is_talking {
                Call::Talking
            } else {
                Call::Open
            }
        });
        Mood {
            has_news: self.unread() > 0,
            is_alone: !people.any(|person| person.availability().is_some()),
            call,
        }
    }

    /// What the sign of LANlah is drawn with. The colours are those that the user has chosen,
    /// but always for the night, like the icon of the application.
    fn paint(&self) -> Paint {
        let colors = self.worn.colors(true, &self.settings.appearance);
        Paint {
            plate: colors.sheet,
            line: colors.line,
            head: colors.ink,
            grey: colors.muted,
            heard: colors.heard(),
        }
    }

    fn look(&self) -> Look {
        Look {
            mood: self.mood(),
            paint: self.paint(),
            tip: self.tip(),
            menu: self.touchables(),
            is_rtl: self.ui.rtl(),
            shade: self.shade(),
        }
    }

    /// What everything should look like that the system draws.
    fn shade(&self) -> Shade {
        Shade {
            is_dark: self.ui.colors.is_dark(),
            is_usual: self.settings.appearance.theme == Theme::System,
        }
    }

    /// Lets everything that the system shows of a window look like what is in it: its frame, and
    /// the picture in the title bar and the taskbar.
    pub(super) fn dye(&self, id: window::Id) -> Task<Message> {
        let (shade, paint) = (self.shade(), self.paint());
        let pictures = sign::SIDES
            .into_iter()
            .chain(sign::DOCK)
            .map(|side| Picture {
                side,
                pixels: sign::draw(side, Mood::default(), &paint),
            });
        let pictures: Vec<Picture> = pictures.collect();
        #[cfg(target_os = "linux")]
        let icon = pictures.last().and_then(|picture| {
            let pixels = picture.pixels.clone();
            window::icon::from_rgba(pixels, picture.side, picture.side).ok()
        });
        let dyed = window::run(id, move |window| {
            shade.dye(window);
            lanlah_desktop::wear(window, &pictures);
        });
        #[cfg(target_os = "linux")]
        if let Some(icon) = icon {
            return Task::batch([dyed.discard(), window::set_icon(id, icon)]);
        }
        dyed.discard()
    }

    /// Does that for all windows as soon as they look different.
    pub(super) fn follow_shade(&mut self) -> Task<Message> {
        let worn = Some((self.shade(), self.paint()));
        if self.desktop.worn == worn {
            return Task::none();
        }
        self.desktop.worn = worn;
        let main = self.desktop.has_window.then_some(self.window);
        let all = main.into_iter().chain(self.show.windows());
        Task::batch(all.map(|id| self.dye(id)))
    }

    /// The name of where the user talks, if they do.
    fn voice_name(&self) -> Option<String> {
        let chat = self.chats.get(&self.voice.place()?)?;
        Some(self.conversation_name(&chat.info))
    }

    /// What the icon says about itself.
    fn tip(&self) -> String {
        let news = match self.unread() {
            0 => None,
            unread => Some(Counted::NewMessages.say(self.ui.lang, unread as usize)),
        };
        let voices = &self.voice.voices;
        let off = if voices.is_deafened {
            Some(Phrase::SoundIsOff)
        } else if voices.is_muted {
            Some(Phrase::MicrophoneIsOff)
        } else {
            None
        };
        let off = off.filter(|_| voices.own.is_some());
        let lines = std::iter::once("LANlah".to_owned());
        let lines = lines.chain(news).chain(self.voice_name());
        let lines = lines.chain(off.map(|phrase| self.ui.say(phrase).to_owned()));
        lines.collect::<Vec<_>>().join("\n")
    }

    /// What can be done without the window.
    fn touchables(&self) -> Vec<Item> {
        let ui = &self.ui;
        let mut menu = vec![Choice::Open.offer(ui.say(Phrase::OpenLanlah))];
        if self.is_new() {
            menu.extend([Item::Line, Choice::Quit.offer(ui.say(Phrase::QuitLanlah))]);
            return menu;
        }
        let voices = &self.voice.voices;
        if let Some(peer) = voices.calls.first() {
            let text = format!("{} {}", self.name(*peer), ui.say(Phrase::IsCalling));
            menu.extend([
                Item::Line,
                title(text),
                Choice::Answer.offer(ui.say(Phrase::AnswerCall)),
                Choice::Decline.offer(ui.say(Phrase::DeclineCall)),
            ]);
        }
        if let Some(name) = self.voice_name() {
            // These have a tick as long as they are on.
            let is_heard = !voices.is_muted && !voices.is_deafened;
            let is_clean = self.settings.voice.noise != Noise::Kept;
            menu.extend([
                Item::Line,
                title(name),
                Choice::Mute.tick(ui.say(Phrase::MicrophoneTitle), is_heard),
                Choice::Deafen.tick(ui.say(Phrase::Sound), !voices.is_deafened),
                Choice::Noise.tick(ui.say(Phrase::NoiseRemoval), is_clean),
                Choice::LeaveVoice.offer(ui.say(Phrase::LeaveVoice)),
            ]);
        }
        let kinds = [
            (Choice::Online, Phrase::Online),
            (Choice::Idle, Phrase::Idle),
            (Choice::Busy, Phrase::Busy),
            (Choice::Hidden, Phrase::Hidden),
        ];
        let kinds = kinds.map(|(choice, phrase)| Item::Choice {
            id: choice.number(),
            text: ui.say(phrase).to_owned(),
            is_on: Some(choice.availability() == Some(self.availability)),
            is_usable: true,
        });
        menu.extend([
            Item::Line,
            Item::Menu {
                text: ui.say(Phrase::HowYouAppear).to_owned(),
                items: kinds.into(),
            },
            Item::Line,
        ]);
        let starts = self.desktop.starts;
        menu.extend(starts.map(|starts| Choice::Autostart.tick(ui.say(Phrase::Autostart), starts)));
        menu.extend([
            Choice::Settings.offer(ui.say(Phrase::Settings)),
            Item::Line,
            Choice::Quit.offer(ui.say(Phrase::QuitLanlah)),
        ]);
        menu
    }

    /// Lets the icon say how things are now.
    pub(super) fn show_icon(&mut self) {
        if !self.settings.desktop.icon || self.engine.is_none() {
            self.desktop.tray = None;
            self.desktop.look = None;
            // On macOS, there is always one in the Dock.
            self.desktop.has_place = cfg!(target_os = "macos");
            return;
        }
        let look = self.look();
        if self.desktop.look.as_ref() == Some(&look) {
            return;
        }
        self.desktop.look = Some(look.clone());
        if cfg!(feature = "remote") {
            // Tests stay out of the way of whoever is using the computer.
            tracing::debug!(?look, "the icon would look like this");
            self.desktop.has_place = true;
            return;
        }
        if let Some(tray) = &mut self.desktop.tray {
            tray.change(look.face());
            return;
        }
        let touches = self.desktop.touches.clone();
        let shown = Tray::show(look.face(), move |touch| {
            // Nobody listens any more while quitting.
            let _ = touches.send(touch);
        });
        match shown {
            Ok(tray) => {
                self.desktop.tray = Some(tray);
                // On Linux, it takes a moment until somebody knows.
                self.desktop.has_place = cfg!(any(windows, target_os = "macos"));
            }
            Err(error) => tracing::warn!(%error, "there is no icon"),
        }
    }

    /// Somebody has done something with the icon.
    pub(super) fn handle_touch(&mut self, touch: Touch) -> Task<Message> {
        match touch {
            Touch::Icon(token) => self.raise(token),
            Touch::Choice(number, token) => match Choice::from_number(number) {
                Some(choice) => self.choose_outside(choice, token),
                None => Task::none(),
            },
            Touch::Place(is_there) => {
                self.desktop.has_place = is_there;
                Task::none()
            }
            Touch::Quit => {
                tracing::info!("it is time to go");
                self.quit()
            }
            Touch::Open(what) => {
                if let Some(what) = plugins::opened(what.as_os_str()) {
                    self.open_from_outside(what);
                }
                self.raise(None)
            }
            _ => Task::none(),
        }
    }

    /// Somebody has chosen something without looking at the window.
    pub(super) fn choose_outside(&mut self, choice: Choice, token: Token) -> Task<Message> {
        if let Some(availability) = choice.availability() {
            return self.handle(Message::SetAvailability(availability));
        }
        let caller = self.voice.voices.calls.first().copied();
        match choice {
            Choice::Open => self.raise(token),
            Choice::Settings => {
                let raised = self.raise(token);
                let open = preferences::Action::Open(Page::Profile);
                Task::batch([raised, self.handle_preferences(open)])
            }
            Choice::Quit => self.quit(),
            Choice::Autostart => self.set_autostart(self.desktop.starts != Some(true)),
            Choice::Mute => self.handle_voice(voice::Action::Mute),
            Choice::Deafen => self.handle_voice(voice::Action::Deafen),
            Choice::Noise => self.handle_voice(voice::Action::Noise),
            Choice::LeaveVoice => self.handle_voice(voice::Action::Leave),
            Choice::Answer => caller.map_or_else(Task::none, |peer| {
                self.handle_voice(voice::Action::Answer(peer))
            }),
            Choice::Decline => caller.map_or_else(Task::none, |peer| {
                self.handle_voice(voice::Action::Decline(peer))
            }),
            Choice::Online | Choice::Idle | Choice::Busy | Choice::Hidden => Task::none(),
        }
    }

    // --- The window ---------------------------------------------------------------

    /// Whether everything goes on when the window is closed. Without an icon, nobody would
    /// see that it does, so then it only does if somebody wants that.
    pub(crate) fn stays(&self) -> bool {
        let wish = self.settings.desktop.stays;
        !self.is_new() && wish.unwrap_or(self.desktop.has_place)
    }

    /// Writes down where the window is.
    pub(super) fn remember_window(&self) -> Task<Message> {
        // While a show fills the screen, the window is not where it belongs.
        if !self.desktop.has_window || self.show.filled.is_some() {
            return Task::none();
        }
        let (id, file, size) = (self.window, memory(&self.paths), self.full_size);
        window::is_maximized(id)
            .then(move |is_maximized| {
                let file = file.clone();
                window::run(id, move |window| {
                    let mut memory = Memory::read(&file);
                    let place = Placement::of(window);
                    let is_maximized = place.map_or(is_maximized, |place| place.is_maximized);
                    if !is_maximized {
                        memory.size = Some([size.width, size.height]);
                    }
                    memory.is_maximized = is_maximized;
                    memory.place = place.map(|p| [p.x, p.y, p.width, p.height]);
                    memory.write(&file);
                })
            })
            .discard()
    }

    /// Closes the window, and everything else goes on.
    pub(super) fn hide(&mut self) -> Task<Message> {
        // The user sees that first. Everything else may take a moment.
        splash::end();
        render::put_away();
        let closed = self.remember_window().chain(window::close(self.window));
        self.end_trial();
        self.desktop.has_window = false;
        self.is_focused = false;
        self.show.filled = None;
        self.leave_film();
        self.end_cutting();
        self.files.viewed = None;
        self.leave_inside();
        self.dialog = None;
        self.menu = None;
        self.form = None;
        if let Some(chat) = self.current_mut() {
            chat.leave();
        }
        self.desktop.left = self.open.take();
        let file = memory(&self.paths);
        let known = Memory::read(&file);
        if !known.is_known {
            let is_known = true;
            Memory { is_known, ..known }.write(&file);
            self.tell_that_it_stays();
        }
        closed
    }

    /// Nobody has to tell the user about this version again.
    pub(super) fn remember_news(&self, version: Version) {
        let file = memory(&self.paths);
        let known = Memory::read(&file);
        let told = Some(version);
        Memory { told, ..known }.write(&file);
    }

    /// Whoever replaces the program with a newer one can start it again just as it was.
    pub(super) fn follow_window(&mut self) {
        let has_window = self.desktop.has_window;
        if self.desktop.comes_back != Some(has_window) {
            self.desktop.comes_back = Some(has_window);
            lanlah_desktop::come_back(&self.options.at_start(!has_window));
        }
    }

    /// The first window since the start has an entrance. Whoever comes back to it later has
    /// something in mind.
    pub(super) fn enter(&mut self) {
        if self.desktop.has_window && opening::is_first() {
            self.open_slowly();
        }
    }

    /// Lets one line draw what comes next in the window, if the user likes that.
    pub(super) fn open_slowly(&self) {
        if self.settings.appearance.opening {
            opening::announce();
        }
    }

    /// Brings the window to the front, and opens it if there is none. Some desktops only allow
    /// that with a token that they have given to somebody.
    pub(super) fn raise(&mut self, token: Token) -> Task<Message> {
        if self.desktop.has_window {
            if cfg!(feature = "remote") {
                // Tests stay out of the way of whoever is using the computer.
                tracing::info!("the window would come to the front now");
                return Task::none();
            }
            return window::minimize(self.window, false)
                .chain(window::gain_focus(self.window))
                .chain(show_token(self.window, token));
        }
        greet(&self.paths, &self.settings, &self.worn, SHORTLY);
        let (id, opened) = open_window(&self.paths, &self.settings);
        let opened = opened.chain(show_token(id, token));
        self.window = id;
        self.desktop.has_window = true;
        self.enter();
        self.is_focused = true;
        // It goes on where it was.
        let left = self.desktop.left.take();
        let shown = left.map_or_else(Task::none, |conversation| self.show(conversation));
        Task::batch([opened, shown])
    }

    // --- Starting together with the computer ----------------------------------------

    /// Looks after what the last time has left on this computer.
    pub(super) fn wake_up(&mut self) {
        self.tidy_updates();
        self.follow_autostart();
        self.ask_autostart();
    }

    /// What the system starts together with the computer.
    fn autostart(&self) -> std::io::Result<Autostart> {
        Autostart::new(self.options.at_start(self.settings.desktop.hidden))
    }

    /// Asks the system whether it starts LANlah together with the computer.
    pub(super) fn ask_autostart(&mut self) {
        if cfg!(feature = "remote") {
            // Tests must not change what the computer does for whoever is using it.
            self.desktop.starts.get_or_insert(false);
            return;
        }
        self.desktop.starts = self.autostart().ok().map(|autostart| autostart.is_on());
    }

    /// Lets LANlah start together with the computer, or not any more.
    pub(super) fn set_autostart(&mut self, is_on: bool) -> Task<Message> {
        if cfg!(feature = "remote") {
            self.desktop.starts = Some(is_on);
            return Task::none();
        }
        let done = self.autostart().and_then(|autostart| autostart.set(is_on));
        self.ask_autostart();
        match done {
            Ok(()) => Task::none(),
            Err(error) => {
                tracing::error!(%error, "nothing can be started together with the computer");
                self.toast(Tone::Bad, self.ui.say(Phrase::AutostartFailed))
            }
        }
    }

    /// Whether the window opens is part of what the system starts.
    pub(super) fn update_autostart(&mut self) -> Task<Message> {
        if self.desktop.starts == Some(true) {
            self.set_autostart(true)
        } else {
            Task::none()
        }
    }

    /// The program may be somewhere else than it was when that was switched on.
    fn follow_autostart(&self) {
        if cfg!(any(feature = "remote", debug_assertions)) {
            return;
        }
        if let Err(error) = self.autostart().and_then(|autostart| autostart.follow()) {
            tracing::warn!(%error, "the system may look for LANlah where it is not any more");
        }
    }
}

/// A line in a menu that only says something.
fn title(text: String) -> Item {
    Item::Choice {
        id: u32::MAX,
        text,
        is_on: None,
        is_usable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_lead_back_to_choices() {
        for (choice, name) in Choice::ALL {
            assert_eq!(Choice::from_number(choice.number()), Some(choice), "{name}");
        }
        assert_eq!(Choice::from_number(u32::MAX), None);
    }

    #[test]
    fn a_damaged_memory_is_forgotten() {
        let folder = std::env::temp_dir().join(format!("lanlah-window-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("window.toml");
        assert_eq!(Memory::read(&file), Memory::default());
        let memory = Memory {
            size: Some([800.0, 600.0]),
            is_maximized: true,
            place: Some([-1200.0, 40.0, 816.0, 639.0]),
            is_known: true,
            told: Version::parse("0.7.1"),
            version: Version::parse("0.7.0"),
        };
        memory.write(&file);
        assert_eq!(Memory::read(&file), memory);
        std::fs::write(&file, "size = \"large\"").unwrap();
        assert_eq!(Memory::read(&file), Memory::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_window_has_its_size_whatever_the_scale() {
        let memory = Memory {
            size: Some([900.0, 600.0]),
            ..Memory::default()
        };
        assert_eq!(memory.window(1.5).size, Size::new(600.0, 400.0));
        assert_eq!(Memory::default().window(1.5).size, SIZE);
        let nonsense = Memory {
            size: Some([f32::INFINITY, -3.0]),
            ..Memory::default()
        };
        assert_eq!(nonsense.window(1.0).size, Size::new(20_000.0, 100.0));
    }
}
