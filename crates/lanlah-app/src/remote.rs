//! Drives the window through standard input, so that tests can use the real
//! application without a mouse.
//!
//! Only compiled with the `remote` feature, which releases never have. Every line
//! is an order; positions are in the units of the interface:
//!
//! ```text
//! move X Y          move the pointer
//! click X Y         press the left button (also: double, menu for the right one)
//! drag X Y X Y      press, move and release
//! wheel X Y LINES   scroll
//! type TEXT         type text
//! key NAME          press a key, for instance Enter or ctrl+shift+z
//! focus             behave as if the window had the focus
//! behind            behave as if another window had it
//! wait MS           do nothing for a while
//! pictures N MS     wait until the open conversation has so many pictures, but no longer
//! file MS NAME      wait until somebody has sent a file with this name there, but no longer
//! here MS NAME      the same until everything of it has arrived that the user wants to have
//! shows N MS        wait until so many others share something, but no longer
//! watched N MS      wait until there are pictures of so many of them, but no longer
//! size W H          resize the window
//! slow N            let everything move N times slower
//! count             log how many pictures were drawn since the last time
//! shot FILE         save a picture (PPM)
//! open NAME         complain unless this menu or dialog is open, for instance Votes
//! weather           pretend that the connections to others are better and worse ones
//! apart WHAT        pretend that two others cannot reach each other and `ask`, that they do it
//!                   through the user (`open`), or that one is reached `through` the other
//! list FILE         pretend that this is the list of plugins that others have shared
//! release FILE      pretend that this is what is new in versions that are newer than this one
//! away PERCENT      pretend that the open conversation has caught up that far
//! cover on          pretend that something is in front of all windows, or `off` again
//! night on          let the system say that it is dark now, or `off` for the opposite
//! choose FILE       what somebody chooses the next time they are asked for a file
//! hold FILE         hold a file or folder above the window
//! drop FILE         let it go there
//! paste FILE        paste a picture, whatever is in the clipboard
//! switch            go on with the other window, which shows something, or go back
//! close             press what closes the window
//! touch NAME        choose something from the menu of the icon, for instance open or quit
//! notice open       press the latest notice (also: press BUTTON, reply TEXT)
//! windows           leave out everything until `end` if there can be only one window
//! quit              close the window
//! ```

use std::collections::VecDeque;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use iced::advanced::layout::{Layout, Limits, Node};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::keyboard::key::{Code, Named, NativeCode, Physical};
use iced::keyboard::{self, Key, Location, Modifiers};
use iced::time::Instant;
use iced::{Event, Length, Point, Rectangle, Size, Theme, Vector, window};
use lanlah_engine::{Hardware, Record, Second, Viewer, babble};

use crate::app::{self, Message};
use crate::render::{self, Renderer};
use crate::ui::{Element, motion};

/// What still has to happen.
static STEPS: Mutex<VecDeque<Step>> = Mutex::new(VecDeque::new());
/// Pictures drawn since they were counted last.
static DRAWN: AtomicU32 = AtomicU32::new(0);
/// Pictures of the open conversation that are here.
static PICTURES: AtomicUsize = AtomicUsize::new(0);
/// The names of all files that were sent there, and whether they are here.
static FILES: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
/// How many others share something, and what the user watches of that.
static SHOWS: Mutex<(usize, Vec<Arc<Viewer>>)> = Mutex::new((0, Vec::new()));
/// How often somebody looks whether they are.
const GLANCE: Duration = Duration::from_millis(100);
/// Whether the orders are for the window that is not the main one.
static IS_ELSEWHERE: AtomicBool = AtomicBool::new(false);
/// Whether somebody waits for the keys that should do something.
static IS_CATCHING: AtomicBool = AtomicBool::new(false);
/// Whether nobody can see the windows.
static IS_COVERED: AtomicBool = AtomicBool::new(false);
/// What the next dialog for files comes back with.
static CHOSEN: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Clone, Debug)]
enum Step {
    Move(Point),
    Input(Event),
    Wait(Duration),
    /// Something has to be here, or so much time has to pass.
    Await(Thing, Duration),
    Pretend(Pretence),
    Switch,
    /// What comes now needs more than one window.
    Windows,
    End,
    Order(Order),
}

/// Something that others send to the open conversation.
#[derive(Clone, Debug)]
enum Thing {
    /// So many pictures.
    Pictures(usize),
    /// A file with this name, or all of it.
    File(String, bool),
    /// So many shared screens.
    Shows(usize),
    /// Pictures of so many of them.
    Watched(usize),
}

impl Thing {
    fn is_here(&self) -> bool {
        match self {
            Self::Pictures(count) => PICTURES.load(Ordering::Relaxed) >= *count,
            Self::File(name, all) => {
                let files = FILES.lock().unwrap_or_else(PoisonError::into_inner);
                let mut files = files.iter();
                files.any(|(known, is_here)| known == name && (*is_here || !all))
            }
            Self::Shows(count) => shows().0 >= *count,
            Self::Watched(count) => {
                let shows = shows();
                let pictures = shows.1.iter().filter(|viewer| viewer.picture().is_some());
                pictures.count() >= *count
            }
        }
    }
}

fn shows() -> MutexGuard<'static, (usize, Vec<Arc<Viewer>>)> {
    SHOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that is different for everybody from then on.
#[derive(Clone, Debug)]
enum Pretence {
    /// Everything moves so many times slower.
    Slow(u32),
    /// Pictures are counted from the beginning.
    Count,
    /// Nobody can see the windows, or everybody can.
    Cover(bool),
    /// Somebody chooses this in the next dialog for files.
    Choose(PathBuf),
}

impl Pretence {
    fn begin(self) {
        match self {
            Self::Slow(times) => motion::slow_down(times),
            Self::Count => {
                let pictures = DRAWN.swap(0, Ordering::Relaxed);
                tracing::info!(pictures, "drawn since the last time");
            }
            Self::Cover(is_covered) => IS_COVERED.store(is_covered, Ordering::Relaxed),
            Self::Choose(path) => {
                *CHOSEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(path);
            }
        }
    }
}

/// Something only the application can do.
#[derive(Clone, Debug)]
pub(crate) enum Order {
    Shot(PathBuf),
    /// The menu or dialog that has to be open by now.
    Open(String),
    Weather,
    /// What to pretend about two people in different networks.
    Apart(String),
    /// The list of plugins.
    List(PathBuf),
    /// What is new in newer versions.
    Release(PathBuf),
    Paste(PathBuf),
    /// In percent, or `None` if nothing is missing.
    Away(Option<u64>),
    /// Milliseconds that the clock of this computer is said to be ahead.
    Clock(i64),
    /// Whether the system is said to be dark.
    Night(bool),
    /// What somebody chooses in the menu of the icon.
    Touch(app::desktop::Choice),
    /// What they do with the latest notice.
    Notice(String),
    Resize(Size),
    Quit,
}

/// Starts reading orders.
pub(crate) fn start() {
    #[cfg(windows)]
    FOREGROUND.get_or_init(foreground);
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Some(steps) = parse(line.trim_end()) {
                steps_mut(|queue| queue.extend(steps));
            } else {
                tracing::error!(line, "unknown order");
            }
            render::redraw();
        }
    });
}

/// What comes next while there is no window that could do it. Whatever needs one is left out.
pub(crate) fn next_order() -> Option<Order> {
    static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

    let mut until = UNTIL.lock().unwrap_or_else(PoisonError::into_inner);
    if until.is_some_and(|until| Instant::now() < until) {
        return None;
    }
    *until = None;
    match steps_mut(VecDeque::pop_front)? {
        Step::Order(order) => Some(order),
        Step::Wait(duration) => {
            *until = Some(Instant::now() + duration);
            None
        }
        step => {
            tracing::error!(?step, "there is no window for that");
            None
        }
    }
}

/// So many pictures of the open conversation are here.
pub(crate) fn count_pictures(count: usize) {
    PICTURES.store(count, Ordering::Relaxed);
}

/// Files with these names were sent to the open conversation, and some of them are here.
pub(crate) fn note_files(files: Vec<(String, bool)>) {
    *FILES.lock().unwrap_or_else(PoisonError::into_inner) = files;
}

/// So many others share something, and this is what the user watches.
pub(crate) fn note_shows(others: usize, watched: Vec<Arc<Viewer>>) {
    *shows() = (others, watched);
}

/// What somebody has chosen in a dialog for files, if they were told to.
pub(crate) fn chosen() -> Option<PathBuf> {
    CHOSEN.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Whether nobody can see the windows, for all anybody knows.
pub(crate) fn is_covered() -> bool {
    IS_COVERED.load(Ordering::Relaxed)
}

/// Whether the next keys are chosen for something.
pub(crate) fn catch_keys(is_catching: bool) {
    IS_CATCHING.store(is_catching, Ordering::Relaxed);
}

/// Devices that only exist in memory. A test must neither listen to whoever is
/// using the computer nor make a sound.
pub(crate) fn hardware() -> Hardware {
    Hardware::Imagined {
        microphone: babble(0),
        speakers: Arc::new(|_| {}),
    }
}

/// What somebody gets to hear whose connection is too weak.
pub(crate) fn weak(is_twice: bool) -> lanlah_engine::Serving {
    let shape = |bitrate| lanlah_engine::Shape {
        bitrate,
        packet: Duration::from_millis(40),
    };
    lanlah_engine::Serving {
        voice: shape(24_000),
        show: Some(shape(48_000)),
        is_lighter: true,
        is_twice,
    }
}

/// What a connection could have been like lately: a good one, one that is busy, one that
/// loses packets, and one that is hardly worth mentioning, in turn.
pub(crate) fn weather(number: usize) -> Record {
    let second = |second: u32| {
        // The same every time, but it does not look like that.
        let noise = |speed: f32| (second as f32 * speed + number as f32).sin();
        let shiver = noise(2.3) * noise(1.7) + 0.6 * noise(5.1);
        let (usual, worst, loss) = match number % 4 {
            0 => (24.0 + 1.5 * shiver, 5.0, 0),
            1 => {
                let rush = if (110..170).contains(&second) {
                    60.0
                } else {
                    0.0
                };
                (52.0 + rush + 7.0 * shiver, 18.0, 0)
            }
            2 => {
                let is_lossy = noise(0.21) > 0.3 && noise(3.3) > 0.0;
                (78.0 + 34.0 * shiver, 60.0, if is_lossy { 9 } else { 1 })
            }
            _ => (2.0 + 0.3 * shiver, 1.0, 0),
        };
        let time = |millis: f32| Duration::from_secs_f32(millis.max(0.2) / 1000.0);
        let mut second = Second::measured(time(usual), time(usual + worst), 100 - loss, loss);
        second.up.sound = 9_600;
        second.down.sound = 11_200;
        second.up.pictures = if number == 1 { 540_000 } else { 0 };
        second
    };
    Record::imagined((0..300).map(second))
}

/// The window the user was working in before ours opened.
#[cfg(windows)]
static FOREGROUND: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

#[cfg(windows)]
fn foreground() -> usize {
    // SAFETY: Has no preconditions.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as usize }
}

/// Gives the keyboard back to the window the user was working in.
fn step_back() {
    #[cfg(windows)]
    if let Some(&window) = FOREGROUND.get() {
        // SAFETY: A window that does not exist any more is ignored.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(window as _);
        }
    }
}

fn steps_mut<T>(work: impl FnOnce(&mut VecDeque<Step>) -> T) -> T {
    work(&mut STEPS.lock().unwrap_or_else(PoisonError::into_inner))
}

fn millis(text: &str) -> Option<Duration> {
    text.parse().ok().map(Duration::from_millis)
}

/// Waits for something: `pictures N MS`, `shows N MS`, `watched N MS`, `file MS NAME` or
/// `here MS NAME`.
fn awaited(name: &str, rest: &str) -> Option<Step> {
    let (first, second) = rest.split_once(' ')?;
    let (thing, patience) = match name {
        "pictures" => (Thing::Pictures(first.parse().ok()?), second),
        "shows" => (Thing::Shows(first.parse().ok()?), second),
        "watched" => (Thing::Watched(first.parse().ok()?), second),
        _ => (Thing::File(second.to_owned(), name == "here"), first),
    };
    Some(Step::Await(thing, millis(patience)?))
}

fn parse(line: &str) -> Option<Vec<Step>> {
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    let numbers: Vec<f32> = rest
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    let point = |at: usize| Some(Point::new(*numbers.get(at)?, *numbers.get(at + 1)?));
    let mouse = |event| Step::Input(Event::Mouse(event));
    let click = |at, button| {
        [
            Step::Move(at),
            mouse(mouse::Event::ButtonPressed(button)),
            mouse(mouse::Event::ButtonReleased(button)),
        ]
    };
    Some(match name {
        "" => Vec::new(),
        "move" => vec![Step::Move(point(0)?)],
        "click" => click(point(0)?, mouse::Button::Left).into(),
        "double" => vec![click(point(0)?, mouse::Button::Left); 2].concat(),
        "menu" => click(point(0)?, mouse::Button::Right).into(),
        "drag" => vec![
            Step::Move(point(0)?),
            mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Step::Move(point(2)?),
            mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ],
        "wheel" => {
            let delta = mouse::ScrollDelta::Lines {
                x: 0.0,
                y: *numbers.get(2)?,
            };
            vec![
                Step::Move(point(0)?),
                mouse(mouse::Event::WheelScrolled { delta }),
            ]
        }
        "type" => rest
            .chars()
            .map(|c| {
                press(
                    Key::Character(c.to_string().into()),
                    None,
                    Modifiers::empty(),
                    Some(c),
                )
            })
            .collect(),
        "key" => vec![key(rest)?],
        "hold" => vec![Step::Input(Event::Window(window::Event::FileHovered(
            rest.into(),
        )))],
        "drop" => vec![Step::Input(Event::Window(window::Event::FileDropped(
            rest.into(),
        )))],
        "focus" => vec![Step::Input(Event::Window(window::Event::Focused))],
        "behind" => vec![Step::Input(Event::Window(window::Event::Unfocused))],
        "wait" => vec![Step::Wait(millis(rest)?)],
        "pictures" | "shows" | "watched" | "file" | "here" => vec![awaited(name, rest)?],
        "slow" => vec![Step::Pretend(Pretence::Slow(rest.parse().ok()?))],
        "count" => vec![Step::Pretend(Pretence::Count)],
        "cover" => vec![Step::Pretend(Pretence::Cover(rest == "on"))],
        "choose" => vec![Step::Pretend(Pretence::Choose(rest.into()))],
        "switch" => vec![Step::Switch],
        "windows" => vec![Step::Windows],
        "end" => vec![Step::End],
        "size" => vec![Step::Order(Order::Resize(Size::new(
            *numbers.first()?,
            *numbers.get(1)?,
        )))],
        // The picture is taken after this frame, which must stay as it is.
        "shot" => {
            vec![
                Step::Order(Order::Shot(rest.into())),
                Step::Wait(Duration::from_millis(150)),
            ]
        }
        "open" => vec![Step::Order(Order::Open(rest.to_owned()))],
        "paste" => vec![Step::Order(Order::Paste(rest.into()))],
        "weather" => vec![Step::Order(Order::Weather)],
        "list" => vec![Step::Order(Order::List(rest.into()))],
        "release" => vec![Step::Order(Order::Release(rest.into()))],
        "away" => {
            let percent = rest.parse().ok()?;
            let percent = Some(percent).filter(|percent| *percent < 100);
            vec![Step::Order(Order::Away(percent))]
        }
        "clock" => vec![Step::Order(Order::Clock(rest.parse().ok()?))],
        "night" => vec![Step::Order(Order::Night(rest == "on"))],
        "close" => vec![Step::Input(Event::Window(window::Event::CloseRequested))],
        "touch" => {
            let mut all = app::desktop::Choice::ALL.into_iter();
            let (choice, _) = all.find(|(_, name)| *name == rest)?;
            vec![Step::Order(Order::Touch(choice))]
        }
        "notice" => vec![Step::Order(Order::Notice(rest.to_owned()))],
        "apart" => vec![Step::Order(Order::Apart(rest.to_owned()))],
        "quit" => vec![Step::Order(Order::Quit)],
        _ => return None,
    })
}

fn press(key: Key, code: Option<Code>, modifiers: Modifiers, text: Option<char>) -> Step {
    let unknown = Physical::Unidentified(NativeCode::Unidentified);
    Step::Input(Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        key,
        physical_key: code.map_or(unknown, Physical::Code),
        location: Location::Standard,
        modifiers,
        text: text.map(|c| c.to_string().into()),
        repeat: false,
    }))
}

fn key(combination: &str) -> Option<Step> {
    let mut modifiers = Modifiers::empty();
    let mut parts = combination.split('+').rev();
    let name = parts.next()?;
    for modifier in parts {
        modifiers |= match modifier {
            "ctrl" => Modifiers::COMMAND,
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            _ => return None,
        };
    }
    let named = match name {
        "Enter" => Named::Enter,
        "Escape" => Named::Escape,
        "Backspace" => Named::Backspace,
        "Delete" => Named::Delete,
        "Up" => Named::ArrowUp,
        "Down" => Named::ArrowDown,
        "Left" => Named::ArrowLeft,
        "Right" => Named::ArrowRight,
        "Home" => Named::Home,
        "End" => Named::End,
        "PageUp" => Named::PageUp,
        "PageDown" => Named::PageDown,
        "Tab" => Named::Tab,
        "Space" => Named::Space,
        "Menu" => Named::ContextMenu,
        "F8" => Named::F8,
        "F9" => Named::F9,
        character => {
            let code = (character == "m").then_some(Code::KeyM);
            let key = Key::Character(character.into());
            return Some(press(key, code, modifiers, None));
        }
    };
    // Where they are on the keyboard only matters for those that somebody chooses.
    let code = match named {
        Named::F8 => Some(Code::F8),
        Named::F9 => Some(Code::F9),
        _ => None,
    };
    Some(press(Key::Named(named), code, modifiers, None))
}

/// Tells the application what it would have heard about real input.
fn hear(input: Event, window: window::Id, shell: &mut Shell<'_, Message>) {
    let is_catching = IS_CATCHING.load(Ordering::Relaxed);
    if let Some(chord) = is_catching.then(|| app::keys::catch(&input)).flatten() {
        shell.publish(Message::Keys(app::keys::Action::Caught(chord)));
    }
    if let Some(message) = app::listen(input, shell.event_status(), window) {
        shell.publish(message);
    }
}

/// Performs the orders on whatever it contains.
pub(crate) struct Puppet<'a> {
    content: Element<'a, Message>,
    window: window::Id,
    is_main: bool,
}

impl<'a> Puppet<'a> {
    pub(crate) fn new(content: Element<'a, Message>, window: window::Id, is_main: bool) -> Self {
        Self {
            content,
            window,
            is_main,
        }
    }
}

#[derive(Default)]
struct State {
    /// Where the pointer has been told to be.
    pointer: Option<Point>,
    waits_until: Option<Instant>,
    has_started: bool,
    /// Whether steps are left out.
    skips: bool,
}

impl State {
    fn cursor(&self, real: mouse::Cursor) -> mouse::Cursor {
        self.pointer.map_or(real, mouse::Cursor::Available)
    }
}

impl Widget<Message, Theme, Renderer> for Puppet<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Tree {
            state, children, ..
        } = tree;
        let state = state.downcast_mut::<State>();
        // The real mouse must not interfere.
        if state.pointer.is_some() && matches!(event, Event::Mouse(_)) {
            return;
        }
        let content = self.content.as_widget_mut();
        let mut forward = |event: &Event, cursor, shell: &mut Shell<'_, Message>| {
            let child = &mut children[0];
            content.update(
                child, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        };
        forward(event, state.cursor(cursor), shell);

        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        if !std::mem::replace(&mut state.has_started, true) {
            step_back();
        }
        if IS_ELSEWHERE.load(Ordering::Relaxed) == self.is_main {
            return;
        }
        if let Some(until) = state.waits_until.filter(|until| now < until) {
            shell.request_redraw_at(until);
            return;
        }
        state.waits_until = None;
        let input = match steps_mut(VecDeque::pop_front) {
            None => return,
            Some(Step::End) => {
                state.skips = false;
                shell.request_redraw();
                return;
            }
            Some(_) if state.skips => {
                shell.request_redraw();
                return;
            }
            Some(Step::Move(position)) => {
                state.pointer = Some(position);
                Event::Mouse(mouse::Event::CursorMoved { position })
            }
            Some(Step::Input(input)) => input,
            Some(Step::Wait(duration)) => {
                state.waits_until = Some(*now + duration);
                shell.request_redraw();
                return;
            }
            Some(Step::Await(thing, patience)) => {
                if thing.is_here() {
                } else if patience.is_zero() {
                    tracing::error!(?thing, "it has not come");
                } else {
                    let rest = Step::Await(thing, patience.saturating_sub(GLANCE));
                    steps_mut(|steps| steps.push_front(rest));
                    state.waits_until = Some(*now + GLANCE);
                }
                shell.request_redraw();
                return;
            }
            Some(Step::Pretend(pretence)) => {
                pretence.begin();
                shell.request_redraw();
                return;
            }
            Some(Step::Windows) => {
                state.skips = !render::has_windows();
                shell.request_redraw();
                return;
            }
            Some(Step::Switch) => {
                IS_ELSEWHERE.store(self.is_main, Ordering::Relaxed);
                render::redraw();
                return;
            }
            Some(Step::Order(order)) => {
                shell.publish(Message::Remote(self.window, order));
                shell.request_redraw();
                return;
            }
        };
        let mut messages = Vec::new();
        let mut inner = Shell::new(&mut messages);
        forward(&input, state.cursor(cursor), &mut inner);
        hear(input, self.window, &mut inner);
        shell.merge(inner, |message| message);
        shell.request_redraw();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let cursor = tree.state.downcast_ref::<State>().cursor(cursor);
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        DRAWN.fetch_add(1, Ordering::Relaxed);
        let cursor = tree.state.downcast_ref::<State>().cursor(cursor);
        let content = self.content.as_widget();
        content.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_are_understood() {
        assert_eq!(parse("click 10 20").map(|steps| steps.len()), Some(3));
        assert_eq!(parse("type مرحبا").map(|steps| steps.len()), Some(5));
        assert!(matches!(
            parse("key ctrl+k").as_deref(),
            Some([Step::Input(Event::Keyboard(keyboard::Event::KeyPressed { modifiers, .. }))])
                if modifiers.command()
        ));
        assert!(matches!(
            parse("size 640 480").as_deref(),
            Some([Step::Order(Order::Resize(_))])
        ));
        assert!(parse("dance").is_none());
        assert!(parse("click 10").is_none());
    }
}
