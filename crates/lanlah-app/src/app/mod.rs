//! The state of the application and everything that changes it.
//!
//! Views only read the [`App`] and describe what the user did with a
//! [`Message`]. [`App::update`] is the single place where anything happens.

pub(crate) mod bridges;
pub(crate) mod changes;
pub(crate) mod chat;
pub(crate) mod cutting;
pub(crate) mod desktop;
pub(crate) mod dialog;
pub(crate) mod files;
pub(crate) mod films;
pub(crate) mod finding;
mod front;
pub(crate) mod inside;
pub(crate) mod keeping;
pub(crate) mod keys;
pub(crate) mod load;
pub(crate) mod looks;
pub(crate) mod market;
pub(crate) mod moving;
pub(crate) mod news;
pub(crate) mod notices;
pub(crate) mod plugins;
pub(crate) mod preferences;
pub(crate) mod rights;
pub(crate) mod show;
pub(crate) mod twins;
pub(crate) mod update;
pub(crate) mod voice;
mod writing;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use emojis::Emoji;
use iced::advanced::widget::Id;
use iced::futures::stream;
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key, Modifiers};
use iced::theme::Mode;
use iced::widget::operation;
use iced::window::{self, Screenshot, UserAttention};
use iced::{Event as Input, Size, Subscription, Task, clipboard, event, system, time};
use lanlah_desktop::{Answer, Curfew, Door, Knock, Touch, Watch};
use lanlah_engine::settings::{Density, Graphics, Key as KeyName, Theme};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::clock::Clock;
use lanlah_engine::wire::control::{Availability, Presence, clean};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{MAX_NAME, Timestamp};
use lanlah_engine::{
    Command, Connection, Content, Conversation, Engine, Entry, Event, Interest, Kind, Lock,
    Network, Notice, Offer, Part, Paths, PeerPreferences, Person, Ready, Record, Settings,
};
use lanlah_plugins::House;
use lanlah_plugins::needs::Need;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::options::Options;
use crate::releases::Version;
use crate::render::{self, Gpu};
use crate::splash;
use crate::ui::field::Draft;
use crate::ui::floating::Place;
use crate::ui::fonts::Lettering;
use crate::ui::format::Format;
use crate::ui::i18n::{self, Phrase};
use crate::ui::list::{Sight, key_of};
use crate::ui::motion;
use crate::ui::theme::{Colors, Fade};
use crate::ui::{Ui, emoji, fonts, meant, orders};
use chat::{Chat, Purpose};
pub(crate) use desktop::greet;
use dialog::{Dialog, Question};
use looks::Worn;
use preferences::{Change, Form, Page};

/// How often others are told that the user is writing.
const TELL_TYPING: Duration = Duration::from_secs(3);
/// How long after a pause something goes out that has waited for its end. Clocks differ a bit.
const JUST_AFTER: Duration = Duration::from_millis(120);
/// How long a toast stays.
const TOAST: Duration = Duration::from_secs(4);
/// How long nobody has to write anything in the settings before it is saved.
const SETTLES: Duration = Duration::from_millis(900);
/// Toasts on screen at once.
const TOASTS: usize = 4;
/// Longest search that is accepted, in characters.
const MAX_QUERY: usize = 100;
/// The window when it is opened for the first time.
pub(crate) const SIZE: Size = Size::new(1100.0, 720.0);
/// Wait this long before taking the picture for `--screenshot`.
const PICTURE_AFTER: Duration = Duration::from_secs(4);

/// The text fields of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldName {
    /// Where messages are written.
    Composer,
    /// Above the list of conversations.
    Search,
    /// The one field a dialog can have.
    Dialog,
    /// Above what is in a folder.
    Inside,
    /// Above the emoji.
    Emoji,
    /// Above the list of plugins.
    Market,
    /// Above the pages of the settings.
    Settings,
    Name,
    About,
    Address,
    Port,
    DiscoveryPort,
    /// Something that a plugin has drawn, by its number.
    Line(u32),
}

impl FieldName {
    /// Its identity among the widgets.
    pub(crate) fn id(self) -> Id {
        Id::new(match self {
            Self::Line(number) => return Id::from(format!("line {number}")),
            Self::Composer => "composer",
            Self::Search => "search",
            Self::Dialog => "dialog",
            Self::Inside => "inside",
            Self::Emoji => "emoji",
            Self::Market => "market",
            Self::Settings => "settings",
            Self::Name => "name",
            Self::About => "about",
            Self::Address => "address",
            Self::Port => "port",
            Self::DiscoveryPort => "discovery port",
        })
    }
}

/// What a menu is about.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Menu {
    Message(OpId),
    Person(PeerId),
    Conversation(ConversationId),
    /// A group, or somebody at an address.
    New,
    Availability,
    Field(FieldName),
    Link(String),
    Emoji(EmojiFor),
    /// How many columns and rows a table gets.
    Table,
    /// Files or a whole folder.
    Attach,
    /// Something that was sent.
    File(AttachmentId),
    /// A file in the folder that the user looks into, by its place.
    Inside(u32),
    Pinned,
    /// What a message has said until now.
    Versions(OpId),
    /// Where a message comes from.
    Origin(OpId),
    /// Who hands over what a conversation lacks.
    Givers(ConversationId),
    /// Who has voted on a proposal, and when.
    Votes(OpId),
    /// What holds a conversation together.
    Chain(ConversationId),
    /// For how long messages of a conversation are kept.
    Keep(ConversationId),
    /// The same for all of them, on the first page.
    KeepAll,
    /// How long members of a group have to wait between two messages.
    Slow(ConversationId),
    /// What the user wants to be told about a conversation.
    Interest(ConversationId),
    /// What the files of a conversation have to do with this computer.
    Files(ConversationId),
    Backend,
    /// How the connections to everybody in the voice of the user are doing.
    Connections,
    /// How the connection to somebody is doing.
    Connection(PeerId),
    /// How what somebody shows is made, or how it arrives.
    Show(PeerId),
    /// Who watches that.
    Watchers(PeerId),
    /// How good what the user shows is, and everything else about it.
    Sharing,
    /// Which microphone is used and how, and the same for the speakers.
    Microphone,
    Speakers,
    /// Which noise is removed, and what else is done to the voice of the user.
    Noise,
    /// Which role somebody has in a group, and which others they could get.
    Role(ConversationId, PeerId),
    /// What the user would like to do in the voice of a group.
    Wish(ConversationId),
    /// Everybody who raises a hand in a group.
    Hands(ConversationId),
    /// In which conversations a plugin may do something.
    Extent(PluginId, Need),
    /// A panel of a plugin.
    Panel(PluginId, String),
}

/// What an emoji is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EmojiFor {
    Writing,
    Reaction(OpId),
    Emblem,
}

/// What can be done with the text of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Editing {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// A part of the list of conversations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Groups,
    People,
}

/// Something about the open conversation.
#[derive(Clone, Debug)]
pub(crate) enum Talk {
    Send,
    /// Does not send it by itself after all.
    Hold,
    Answer(OpId),
    Correct(OpId),
    CorrectLatest,
    JustSay,
    React(OpId, String, bool),
    /// Ticks a task of a message, or not any more. Says where its mark is in the text.
    Tick(OpId, usize, bool),
    Pin(OpId, bool),
    See(Sight),
    GoToNewest,
    GoTo(OpId, Timestamp),
    ToggleDetails,
    /// Gives the selected text another format, or takes that away.
    Format(Format),
    /// Shows the controls for that.
    Controls(bool),
    /// Takes all the room there is for writing, or gives it back.
    Enlarge(bool),
}

/// A key combination that works everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shortcut {
    Escape,
    Search,
    Settings,
    Larger,
    Smaller,
    NormalSize,
    /// More room for writing, or less.
    Enlarge,
    Quit,
    /// The next picture at one side.
    Turn {
        to_the_right: bool,
    },
    /// The conversation above or below in the list.
    Neighbour {
        below: bool,
    },
}

/// Something that happened to a window.
#[derive(Clone, Copy, Debug)]
pub(crate) enum WindowEvent {
    Opened(Size),
    Resized(Size),
    /// How many pixels a unit has.
    Rescaled(f32),
    Focused(bool),
    CloseRequested,
}

/// Everything that can happen.
#[derive(Clone, Debug)]
pub(crate) enum Message {
    /// The engine has news, and plugins have changed how some messages look.
    Engine(Vec<Event>, Vec<(OpId, String)>),
    /// The project has answered which version is the newest one. The number is that of the
    /// question.
    Released(u64, Option<Version>),
    /// It is time to ask the project once more, unless somebody has done that already.
    AskForRelease(u64),
    /// Newer versions, and what is new in all of them.
    News(news::Action),
    Window(window::Id, WindowEvent),
    /// Somebody has started LANlah once more to see its window.
    Knocked(Knock),
    /// Somebody has done something with the icon next to the clock.
    Touched(Touch),
    /// Something has arrived in a conversation that the user should know about.
    Announce(ConversationId),
    /// They have done something with a notice.
    Answered(Answer),
    SystemTheme(Mode),
    /// Another picture of colours that change.
    Faded(time::Instant),
    Tick,
    Shortcut(window::Id, Shortcut),

    Open(ConversationId),
    OpenAt(ConversationId, OpId, Timestamp),
    /// Goes back to the list, where there is no room for both.
    Leave,
    /// Shows the conversation with somebody, starting it if necessary.
    Meet(PeerId),
    /// Folds a part of the list up, or unfolds it.
    FoldUp(Section),
    Talk(Talk),
    /// Something about two people who can only reach each other through this computer.
    Bridge(bridges::Action),
    /// The user may write again in a conversation, where something may be waiting for that.
    SendArmed(ConversationId),
    SetAvailability(Availability),
    SetInterest(ConversationId, Interest),
    SetFavorite(PeerId, bool),
    Unblock(PeerId),
    /// Removes somebody from the list who is not there.
    Remove(PeerId),

    /// Text that no field was interested in.
    Typed(window::Id, String),
    Edited(FieldName),
    /// The caret is somewhere else.
    Moved,
    /// Texts look different, because of the fonts of the system.
    Lettered(Lettering),
    /// Somebody listens for files above the window now, if that is needed here.
    Watched(Option<Arc<Watch>>),
    Submitted(FieldName),
    /// The user goes on somewhere else.
    Left(FieldName),
    Editing(FieldName, Editing),
    Pasted(FieldName, Option<String>),

    OpenMenu(Menu, Place),
    CloseMenu,
    PickEmoji(EmojiFor, String),
    ShowEmoji(usize),
    Dialog(dialog::Action),
    Preferences(preferences::Action),
    Voice(voice::Action),
    Keys(keys::Action),
    /// A key went down or up in the window, where nobody else can say that.
    TalkKey(KeyName, bool),
    Show(show::Action),
    Film(films::Action),
    Cut(cutting::Action),
    Keeping(keeping::Action),
    Files(files::Action),
    Inside(inside::Action),
    Rights(rights::Action),
    Plugins(plugins::Action),
    /// Something about plugins that others have shared.
    Market(market::Action),
    Moving(moving::Action),
    /// Looks for a place for a conversation as a file, and writes it there.
    WriteDown(ConversationId, Option<PathBuf>),
    /// Something was opened outside of LANlah, or could not be.
    Opened(bool),
    /// There is something new that could be shown.
    Offers(Vec<Offer>),

    Copy(String),
    OpenLink(String),
    OpenDataFolder,
    OpenDownloads,
    /// Shows a short note.
    Say(Tone, String),
    DismissToast(u64),
    /// Goes to what a toast is about.
    FollowToast(u64),
    /// Deletes a message, unless the user changes their mind within a moment.
    Delete(ConversationId, OpId),
    /// They have not.
    DeleteNow(OpId),
    /// They have.
    Undelete(OpId),
    /// Shows all members of a group, or only the first ones again.
    AllMembers,
    Restart,
    TakePicture(window::Id, PathBuf),
    Picture(PathBuf, Screenshot),
    #[cfg(feature = "remote")]
    Remote(window::Id, crate::remote::Order),
    /// Something may have to be done while there is no window.
    #[cfg(feature = "remote")]
    RemoteOutside,
}

/// Whether a toast is about something good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Good,
    Bad,
}

/// A short note in the corner.
#[derive(Debug)]
pub(crate) struct Toast {
    pub(crate) id: u64,
    pub(crate) tone: Tone,
    pub(crate) text: String,
    /// What it leads to.
    pub(crate) target: Option<Message>,
}

/// What the emoji menu shows.
#[derive(Debug)]
pub(crate) struct Picker {
    pub(crate) query: Draft,
    /// What it finds, the best first.
    pub(crate) found: Vec<&'static Emoji>,
    /// Position of the group on screen.
    pub(crate) group: usize,
}

impl Picker {
    fn new() -> Self {
        Self {
            query: Draft::new(MAX_QUERY),
            found: Vec::new(),
            group: 0,
        }
    }
}

/// Everything the application needs to begin.
pub(crate) struct Start {
    pub(crate) options: Options,
    /// Whether there is no window at first.
    pub(crate) is_hidden: bool,
    pub(crate) paths: Paths,
    pub(crate) lock: Lock,
    pub(crate) settings: Settings,
    pub(crate) worn: Worn,
    pub(crate) engine: Engine,
    pub(crate) events: UnboundedReceiver<Event>,
    /// Hears when it is time to go, and says so with the next one.
    pub(crate) curfew: Option<Curfew>,
    pub(crate) farewells: UnboundedReceiver<()>,
    pub(crate) ready: Ready,
}

/// The application.
pub(crate) struct App {
    pub(crate) ui: Ui,
    pub(crate) settings: Settings,
    /// How the window is being drawn, which only changes with a restart.
    drawn_with: Graphics,
    options: Options,
    pub(crate) paths: Paths,
    /// Given up before a restart.
    lock: Option<Lock>,
    engine: Option<Engine>,

    pub(crate) me: PeerId,
    pub(crate) port: u16,
    pub(crate) availability: Availability,
    pub(crate) people: HashMap<PeerId, Person>,
    pub(crate) chats: HashMap<ConversationId, Chat>,
    pub(crate) networks: Vec<Network>,
    pub(crate) adapters: Option<Vec<Gpu>>,
    pub(crate) voice: voice::State,
    pub(crate) show: show::State,
    pub(crate) film: films::State,
    pub(crate) cutting: Option<cutting::Cutting>,
    pub(crate) keeping: keeping::State,
    pub(crate) files: files::State,
    pub(crate) desktop: desktop::State,
    pub(crate) load: load::Gauge,
    pub(crate) news: news::State,
    pub(crate) notices: notices::State,
    pub(crate) keys: keys::State,
    pub(crate) plugins: plugins::State,
    pub(crate) bridges: bridges::Bridges,

    pub(crate) open: Option<ConversationId>,
    pub(crate) shows_details: bool,
    /// Whether all members are shown there, and not only the first ones.
    pub(crate) all_members: bool,
    /// Messages that are about to be deleted, and where they are.
    pub(crate) removing: HashMap<OpId, ConversationId>,
    /// Messages the user has sent since the start.
    pub(crate) sent: u64,
    /// What tells people apart who are called the same.
    twins: twins::Twins,
    /// Who stands on the line of a large call.
    front: front::Front,
    pub(crate) search: Draft,
    /// Messages that match the search.
    pub(crate) found: Vec<Entry>,
    pub(crate) form: Option<Form>,
    /// The folder that the user looks into.
    pub(crate) inside: Option<inside::Inside>,
    /// Who may do what in a group, while the user looks at that.
    pub(crate) rights: Option<rights::Page>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) menu: Option<(Menu, Place)>,
    pub(crate) picker: Picker,
    pub(crate) toasts: Vec<Toast>,
    next_toast: u64,
    /// The field of the first start.
    pub(crate) introduction: Draft,

    /// The main window. Shows can have others, see [`show::OwnWindow`].
    pub(crate) window: window::Id,
    /// Size of the window as if the size of everything were 100%.
    full_size: Size,
    /// Pixels per unit, if the size of everything were 100%.
    full_density: f32,
    is_focused: bool,
    /// Whether the system is dark, as soon as it has said so.
    system_is_dark: Option<bool>,
    /// What of all that comes from plugins.
    pub(crate) worn: Worn,
    /// Plugins that others have shared.
    pub(crate) market: market::State,
    /// Colours that change while one watches.
    fade: Fade,
}

/// The size of everything as a factor.
fn scale(settings: &Settings) -> f32 {
    f32::from(settings.appearance.scale) / 100.0
}

/// What the user has chosen for the colours.
fn colors(settings: &Settings, worn: &Worn, system_is_dark: Option<bool>) -> Colors {
    let look = &settings.appearance;
    let is_dark = match look.theme {
        Theme::System => system_is_dark.unwrap_or(true),
        Theme::Light => false,
        Theme::Dark => true,
    };
    worn.colors(is_dark, look)
}

fn style(settings: &Settings, worn: &Worn, fade: &Fade, time: &Clock) -> Ui {
    let look = &settings.appearance;
    Ui {
        colors: fade.colors(),
        wire: fade.line(),
        lang: worn.lang(look),
        clock: look.clock,
        time: time.clone(),
        compact: look.density == Density::Compact,
    }
}

/// Takes a picture of a window as soon as there is something in it, and then it is over.
fn picture_of(window: window::Id, path: Option<PathBuf>) -> Task<Message> {
    path.map_or_else(Task::none, |path| {
        let pause = tokio::time::sleep(PICTURE_AFTER);
        Task::perform(pause, move |()| Message::TakePicture(window, path.clone()))
    })
}

/// Leads to what the user can decide about clocks.
const fn about_the_clock() -> Message {
    Message::Preferences(preferences::Action::Open(Page::Network))
}

/// The window that is there from the start, unless nobody wants to see it yet.
fn first_window(
    is_hidden: bool,
    paths: &Paths,
    settings: &Settings,
) -> (window::Id, Task<Message>) {
    if is_hidden {
        (window::Id::unique(), Task::none())
    } else {
        let (id, opened) = desktop::open_window(paths, settings);
        // Until then, some desktops show with the pointer that something is on its way.
        let there = desktop::show_token(id, lanlah_desktop::token());
        (id, opened.chain(there))
    }
}

/// A conversation with its identity.
fn keyed(info: Conversation) -> (ConversationId, Chat) {
    (info.id, Chat::new(info))
}

/// The adapter that draws the window also encodes what the user shows.
fn choose_card(settings: &Settings) {
    let adapter = settings.graphics.adapter.as_ref();
    lanlah_engine::encode_on(adapter.map(|adapter| lanlah_engine::Card {
        vendor: adapter.vendor,
        device: adapter.device,
    }));
}

impl App {
    /// The application as it is when the window opens.
    #[expect(
        clippy::too_many_lines,
        reason = "everything begins here, one thing after the other"
    )]
    pub(crate) fn boot(start: Start) -> (Self, Task<Message>) {
        let Start {
            mut options,
            is_hidden,
            paths,
            lock,
            settings,
            worn,
            engine,
            events,
            ready,
            curfew,
            farewells,
        } = start;
        let ears = Arc::<voice::Ears>::default();
        let system = Task::batch([
            system_theme(),
            Task::run(knocks(paths.data().to_owned()), Message::Knocked),
            Task::run(desktop::arrivals(farewells), |()| {
                Message::Touched(Touch::Quit)
            }),
        ]);
        let (window, open) = first_window(is_hidden, &paths, &settings);
        let (desktop, list) = desktop::State::new(!is_hidden, curfew);
        let touches = Task::run(desktop::arrivals(list), Message::Touched);
        let (notices, list) = notices::State::new();
        let answers = Task::run(desktop::arrivals(list), Message::Answered);
        let letters = Task::run(desktop::arrivals(fonts::news()), Message::Lettered);
        let (keys, list) = keys::State::new();
        let presses = Task::run(desktop::arrivals(list), Message::Keys);
        let picture = picture_of(window, options.screenshot.clone());
        let (house, wishes) = plugins::open(&ready, engine.commander(), &paths, &settings);
        let plugins = plugins::State::new(house.clone(), options.file.take());
        let batches = batches(events, Arc::clone(&ears), house, ready.me);
        let arrivals = Task::run(batches, |(events, altered)| {
            Message::Engine(events, altered)
        });
        let news = news::State::new(desktop::told_version(&paths), desktop::is_updated(&paths));
        motion::allow(settings.appearance.motion);
        // Where nobody can say that at once, the answer arrives a moment later.
        let system_is_dark = desktop::is_dark();
        let fade = Fade::at(&colors(&settings, &worn, system_is_dark));
        let mut app = Self {
            ui: style(&settings, &worn, &fade, &ready.clock),
            drawn_with: settings.graphics.clone(),
            options,
            paths,
            lock: Some(lock),
            engine: Some(engine),
            me: ready.me,
            port: ready.port,
            availability: Availability::Online,
            people: ready.people.into_iter().map(|one| (one.id, one)).collect(),
            chats: ready.conversations.into_iter().map(keyed).collect(),
            networks: Vec::new(),
            adapters: None,
            voice: voice::State::new(ears),
            show: show::State::default(),
            film: films::State::default(),
            cutting: None,
            keeping: keeping::State::default(),
            files: files::State::default(),
            desktop,
            load: load::Gauge::default(),
            news,
            notices,
            keys,
            plugins,
            bridges: bridges::Bridges::default(),
            open: None,
            shows_details: false,
            all_members: false,
            removing: HashMap::new(),
            sent: 0,
            twins: twins::Twins::default(),
            front: front::Front::default(),
            search: Draft::new(MAX_QUERY),
            found: Vec::new(),
            form: None,
            inside: None,
            rights: None,
            dialog: None,
            menu: None,
            picker: Picker::new(),
            toasts: Vec::new(),
            next_toast: 0,
            introduction: Draft::with(MAX_NAME, &user_name()),
            window,
            full_size: SIZE,
            full_density: 1.0,
            is_focused: !is_hidden,
            system_is_dark,
            worn,
            market: market::State::default(),
            fade,
            settings,
        };
        app.wake_up();
        choose_card(&app.settings);
        app.enter();
        let asked = Task::batch([app.ask_for_release(), app.open_market()]);
        let tasks = [
            open, arrivals, system, touches, answers, letters, presses, picture, asked, wishes,
        ];
        tracing::info!(after = ?crate::logging::uptime(), "everything is open");
        (app, Task::batch(tasks))
    }

    // --- For the views --------------------------------------------------------

    /// The title of a window. The main one says how many messages are unread, which version this
    /// is, and whether there is a newer one.
    pub(crate) fn title(&self, window: window::Id) -> String {
        if let Some(own) = self.show.own_window(window) {
            return match own.sight {
                show::Screened::Show(peer) => self.name_in(self.voice.place(), peer),
                show::Screened::Film => self.film_name(),
            };
        }
        let mut title = format!("LANlah {}", lanlah_engine::VERSION);
        if let Some(news) = self.news().filter(|news| !self.skips(news.version)) {
            let newer = news.version.to_string();
            title += " · ";
            title += &i18n::tell(self.ui.lang, Phrase::NewerIsOut, &newer, "");
        }
        match self.unread() {
            0 => title,
            unread => format!("({unread}) {title}"),
        }
    }

    /// Says whether a window is dark. A Mac only tells about changes of its own theme as long
    /// as nobody has said anything about the one of the window.
    pub(crate) fn theme(&self) -> Option<iced::Theme> {
        let is_usual = self.settings.appearance.theme == Theme::System;
        (!is_usual || cfg!(not(target_os = "macos"))).then(|| self.ui.colors.theme())
    }

    /// What is behind everything in a window.
    pub(crate) fn ground(&self) -> iced::theme::Style {
        iced::theme::Style {
            background_color: self.ui.colors.sheet,
            text_color: self.ui.colors.ink,
        }
    }

    pub(crate) fn scale(&self) -> f32 {
        scale(&self.settings)
    }

    /// The width of the window in the units of the interface.
    pub(crate) fn width(&self) -> f32 {
        self.full_size.width / self.scale()
    }

    /// Height of the window.
    pub(crate) fn height(&self) -> f32 {
        self.full_size.height / self.scale()
    }

    /// Pixels of the screen per unit of the interface.
    pub(crate) fn density(&self) -> f32 {
        self.full_density * self.scale()
    }

    /// Whether the user still has to introduce themselves.
    pub(crate) fn is_new(&self) -> bool {
        self.settings.profile.name.is_empty()
    }

    pub(crate) fn current(&self) -> Option<&Chat> {
        self.chats.get(&self.open?)
    }

    /// Whether the user can only write the next message in a moment.
    fn has_to_wait(&self) -> bool {
        let until = self.current().and_then(|chat| chat.info.waits_until);
        until.is_some_and(|until| until > self.ui.time.now())
    }

    fn current_mut(&mut self) -> Option<&mut Chat> {
        self.chats.get_mut(&self.open?)
    }

    fn unread(&self) -> u32 {
        let counted = self.chats.values().filter(|chat| chat.is_wanted());
        counted.map(|chat| chat.info.unread).sum()
    }

    /// What to call somebody, possibly the user.
    fn plain_name(&self, peer: PeerId) -> String {
        if peer == self.me {
            return self.settings.profile.name.clone();
        }
        self.people
            .get(&peer)
            .map_or_else(|| peer.short(), Person::name)
    }

    /// How somebody is connected. Nobody hears that about those who appear to be away, unless they
    /// talk to the user.
    pub(crate) fn connection_of(&self, peer: PeerId) -> Option<&Connection> {
        let person = self.people.get(&peer)?;
        let is_seen = person.availability().is_some() || self.voice.is_with(peer);
        person.connection.as_ref().filter(|_| is_seen)
    }

    /// What has happened lately on the connection to somebody, while there is one.
    pub(crate) fn record(&self, peer: PeerId) -> Option<&Arc<Record>> {
        Some(&self.connection_of(peer)?.record)
    }

    /// Whether somebody wants to be reached, or `None` if they are not there.
    pub(crate) fn availability_of(&self, peer: PeerId) -> Option<Availability> {
        if peer == self.me {
            return Some(self.availability);
        }
        self.people.get(&peer).and_then(Person::availability)
    }

    pub(crate) fn is_blocked(&self, peer: PeerId) -> bool {
        self.people
            .get(&peer)
            .is_some_and(|person| person.preferences.blocked)
    }

    /// The name of a conversation.
    pub(crate) fn conversation_name(&self, conversation: &Conversation) -> String {
        match &conversation.kind {
            Kind::Direct(peer) => self.name(*peer),
            Kind::Group { name, .. } => name.clone(),
        }
    }

    /// Whether the graphics settings only take effect after a restart.
    pub(crate) fn needs_restart(&self) -> bool {
        self.settings.graphics != self.drawn_with
    }

    /// The text of a field.
    pub(crate) fn draft(&self, field: FieldName) -> Option<&Draft> {
        match field {
            FieldName::Composer => self.current().map(|chat| &chat.draft),
            FieldName::Search => Some(&self.search),
            FieldName::Dialog => self.dialog.as_ref().and_then(Dialog::draft),
            FieldName::Inside => self.inside.as_ref().map(|inside| &inside.query),
            FieldName::Emoji => Some(&self.picker.query),
            FieldName::Market => Some(&self.market.query),
            FieldName::Settings => self.form.as_ref().map(|form| &form.query),
            FieldName::Name if self.is_new() => Some(&self.introduction),
            FieldName::Name => self.form.as_ref().map(|form| &form.name),
            FieldName::About => self.form.as_ref().map(|form| &form.about),
            FieldName::Address => self.form.as_ref().map(|form| &form.address),
            FieldName::Port => self.form.as_ref().map(|form| &form.port),
            FieldName::DiscoveryPort => self.form.as_ref().map(|form| &form.discovery_port),
            FieldName::Line(number) => self.plugins.draft(number),
        }
    }

    // --- Changes --------------------------------------------------------------

    pub(crate) fn subscription(&self) -> Subscription<Message> {
        let is_somebody_writing = self
            .current()
            .is_some_and(|chat| !chat.writers().is_empty());
        let menu = self.menu.as_ref().map(|(menu, _)| menu);
        let shows_connection = matches!(menu, Some(Menu::Connection(_) | Menu::Show(_)));
        let shows_seconds = self.voice.voices.own.is_some()
            || self.shows_details
            || self.bridges.shown.is_some()
            || shows_connection
            || self.watches_storage()
            || self.has_to_wait()
            || self.sees_load()
            || matches!(self.news.update, update::Update::Coming(_));
        let pause = if is_somebody_writing || shows_seconds {
            1
        } else {
            30
        };
        // Without a window, nobody sees how time goes by.
        let ticks = if self.desktop.has_window {
            time::every(Duration::from_secs(pause)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        #[cfg(feature = "remote")]
        let orders = if self.desktop.has_window {
            Subscription::none()
        } else {
            time::every(Duration::from_millis(20)).map(|_| Message::RemoteOutside)
        };
        // The time of a film is written next to it.
        let is_cutting = self
            .cutting
            .as_ref()
            .is_some_and(cutting::Cutting::is_playing);
        let seconds = if self.film.is_playing() || is_cutting {
            time::every(Duration::from_millis(250)).map(|_| Message::Film(films::Action::Tick))
        } else {
            Subscription::none()
        };
        let fades = if self.fade.is_moving() {
            window::frames().map(Message::Faded)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            fades,
            system::theme_changes().map(Message::SystemTheme),
            event::listen_with(listen),
            self.key_subscription(),
            ticks,
            seconds,
            #[cfg(feature = "remote")]
            orders,
        ])
    }

    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.mark_read();
        self.arrange_front();
        self.follow_details();
        self.show_icon();
        self.follow_window();
        self.follow_notices();
        self.follow_keys();
        let opened = self.follow_plugins();
        let dyed = self.follow_shade();
        #[cfg(feature = "remote")]
        {
            crate::remote::count_pictures(self.pictures().len());
            crate::remote::note_files(self.sent_files());
            let shows = &self.show.shows;
            let watched = shows.watched.iter().map(|(_, viewer)| Arc::clone(viewer));
            crate::remote::note_shows(shows.others.len(), watched.collect());
            crate::remote::catch_keys(self.keys.catching.is_some());
        }
        Task::batch([task, opened, dyed])
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per message is easiest to follow"
    )]
    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Engine(events, altered) => {
                let events = events.into_iter().map(|event| self.hear(event));
                let tasks = events.collect::<Vec<_>>();
                for (message, text) in &altered {
                    for chat in self.chats.values_mut() {
                        chat.alter(*message, text);
                    }
                }
                Task::batch(tasks)
            }
            Message::Released(round, version) => self.hear_release(round, version),
            Message::AskForRelease(round) => self.ask_again(round),
            Message::News(action) => self.handle_news(action),
            Message::Window(id, event) => {
                let dyed = match event {
                    WindowEvent::Opened(_) => {
                        Task::batch([self.dye(id), desktop::hear_of_files(id)])
                    }
                    _ => Task::none(),
                };
                Task::batch([self.handle_window(id, event), dyed])
            }
            Message::Knocked(Knock::Show(token)) => self.raise(token),
            Message::Knocked(Knock::Open(what)) => {
                self.open_from_outside(what);
                Task::none()
            }
            Message::Knocked(Knock::Quit) => {
                tracing::info!("somebody needs the data");
                self.make_way()
            }
            Message::Touched(touch) => self.handle_touch(touch),
            Message::Announce(conversation) => {
                self.announce_news(conversation);
                Task::none()
            }
            Message::Answered(answer) => self.handle_answer(answer),
            Message::SystemTheme(mode) => {
                let is_news = self.system_is_dark.replace(mode != Mode::Light).is_some();
                self.dress(is_news);
                Task::none()
            }
            Message::Faded(now) => {
                self.fade.go_on(now);
                self.ui.colors = self.fade.colors();
                Task::none()
            }
            Message::Tick => {
                let now = time::Instant::now();
                self.chats
                    .values_mut()
                    .for_each(|chat| chat.expire_typing(now));
                self.keep_inspecting();
                self.follow_load();
                Task::none()
            }
            // Whoever chooses keys does not want to use them.
            Message::Shortcut(_, shortcut)
                if self.keys.catching.is_some() && shortcut != Shortcut::Escape =>
            {
                Task::none()
            }
            Message::Shortcut(id, shortcut) if id == self.window => self.handle_shortcut(shortcut),
            Message::Shortcut(id, shortcut) => self.handle_own_shortcut(id, shortcut),

            Message::Open(conversation) => self.show(conversation),
            Message::OpenAt(conversation, message, time) => {
                let shown = self.show(conversation);
                Task::batch([shown, self.talk(Talk::GoTo(message, time))])
            }
            Message::Leave => self.go_home(),
            Message::Meet(peer) => {
                self.menu = None;
                let conversation = ConversationId::direct(self.me, peer);
                if self.chats.contains_key(&conversation) {
                    return self.show(conversation);
                }
                self.send(Command::OpenDirect(peer));
                Task::none()
            }
            Message::Talk(talk) => self.talk(talk),
            Message::Bridge(action) => self.cross(action),
            Message::SendArmed(conversation) => {
                let chat = self.chats.get_mut(&conversation);
                // They may have thought better of it.
                if chat.is_some_and(|chat| std::mem::take(&mut chat.is_armed)) {
                    return self.say(conversation);
                }
                Task::none()
            }
            Message::SetAvailability(availability) => {
                self.menu = None;
                self.availability = availability;
                self.send(Command::SetPresence(Presence {
                    availability,
                    note: String::new(),
                }));
                Task::none()
            }
            Message::SetInterest(conversation, interest) => {
                self.menu = None;
                self.send(Command::SetInterest(conversation, interest));
                Task::none()
            }
            Message::FoldUp(section) => {
                let is_folded = self.is_folded(section);
                self.configure(|settings| {
                    let known = match section {
                        Section::Groups => &mut settings.chat.groups_folded,
                        Section::People => &mut settings.chat.people_folded,
                    };
                    *known = !is_folded;
                });
                Task::none()
            }
            Message::SetFavorite(peer, favorite) => {
                self.prefer(peer, |preferences| preferences.favorite = favorite);
                Task::none()
            }
            Message::Remove(peer) => self.remove_person(peer),
            Message::Unblock(peer) => {
                self.prefer(peer, |preferences| preferences.blocked = false);
                Task::none()
            }

            Message::Typed(id, text) if id == self.window => self.type_anywhere(&text),
            // There is nothing to write in the others.
            Message::Typed(..) => Task::none(),
            Message::Edited(field) => self.edited(field),
            Message::Moved | Message::Lettered(Lettering::Changed) => Task::none(),
            Message::Watched(watch) => {
                self.desktop.watch = watch;
                Task::none()
            }
            Message::Lettered(Lettering::Refused(why)) => {
                tracing::warn!(why, "these fonts cannot be used");
                self.configure(|settings| settings.appearance.fonts = None);
                let text = i18n::tell(
                    self.ui.lang,
                    Phrase::FontsUnusable,
                    &i18n::isolate(&why),
                    "",
                );
                self.toast(Tone::Bad, text)
            }
            Message::Submitted(field) => self.submitted(field),
            Message::Left(FieldName::Line(number)) => self.leave_line(number),
            Message::Left(_) => Task::none(),
            Message::Editing(field, editing) => self.edit(field, editing),
            Message::Pasted(field, text) => {
                if let (Some(draft), Some(text)) = (self.draft(field), text) {
                    if field == FieldName::Composer {
                        draft.paste(&text);
                    } else {
                        draft.insert(&text);
                    }
                }
                self.edited(field)
            }

            Message::OpenMenu(menu, place) => self.open_menu(menu, place),
            Message::CloseMenu => {
                self.menu = None;
                self.refocus()
            }
            Message::PickEmoji(purpose, emoji) => self.pick_emoji(purpose, &emoji),
            Message::ShowEmoji(group) => {
                self.picker.group = group;
                Task::none()
            }
            Message::Dialog(action) => self.handle_dialog(action),
            Message::Moving(action) => self.handle_moving(action),
            Message::WriteDown(conversation, place) => self.write_down(conversation, place),
            Message::Preferences(action) => self.handle_preferences(action),
            Message::Voice(action) => self.handle_voice(action),
            Message::Keys(action) => self.handle_keys(action),
            Message::TalkKey(key, is_down) => {
                if key == self.settings.voice.key.key {
                    self.send(Command::PressToTalk(is_down));
                }
                Task::none()
            }
            Message::Show(action) => self.handle_show(action),
            Message::Film(action) => self.handle_film(action),
            Message::Cut(action) => self.handle_cutting(action),
            Message::Keeping(action) => self.handle_keeping(action),
            Message::Files(action) => self.handle_files(action),
            Message::Inside(action) => self.handle_inside(action),
            Message::Rights(action) => self.handle_rights(action),
            Message::Plugins(action) => self.handle_plugins(action),
            Message::Market(action) => self.handle_market(action),
            Message::Opened(true) => Task::none(),
            Message::Opened(false) => self.toast(Tone::Bad, self.ui.say(Phrase::CannotOpen)),
            Message::Offers(list) => {
                if let Some(Dialog::Show { offers, .. }) = &mut self.dialog {
                    *offers = list;
                }
                Task::none()
            }

            Message::Copy(text) => {
                self.menu = None;
                let copied = self.toast(Tone::Good, self.ui.say(Phrase::Copied));
                Task::batch([clipboard::write(text), copied])
            }
            Message::OpenLink(link) => {
                self.menu = None;
                files::open_outside(link)
            }
            Message::OpenDataFolder => files::open_outside(self.paths.data().to_owned()),
            Message::OpenDownloads => files::open_outside(self.downloads()),
            Message::Say(tone, text) => self.toast(tone, text),
            Message::DismissToast(id) => {
                self.toasts.retain(|toast| toast.id != id);
                Task::none()
            }
            Message::FollowToast(id) => {
                let place = self.toasts.iter().position(|toast| toast.id == id);
                let toast = place.map(|place| self.toasts.remove(place));
                let target = toast.and_then(|toast| toast.target);
                target.map_or_else(Task::none, |target| self.handle(target))
            }
            Message::Delete(conversation, message) => self.delete(conversation, message),
            Message::DeleteNow(message) => {
                if let Some(conversation) = self.removing.remove(&message) {
                    self.send(Command::Delete(conversation, message));
                }
                Task::none()
            }
            Message::Undelete(message) => {
                self.removing.remove(&message);
                Task::none()
            }
            Message::AllMembers => {
                self.all_members = !self.all_members;
                Task::none()
            }
            Message::Restart => self.restart(),
            Message::TakePicture(window, path) => window::screenshot(window)
                .map(move |picture| Message::Picture(path.clone(), picture)),
            Message::Picture(path, picture) => {
                if let Err(error) = save_picture(&path, &picture) {
                    tracing::error!(%error, "the picture could not be saved");
                }
                if self.options.screenshot.is_some() {
                    self.quit()
                } else {
                    Task::none()
                }
            }
            #[cfg(feature = "remote")]
            Message::RemoteOutside => {
                if self.desktop.has_window {
                    return Task::none();
                }
                let order = crate::remote::next_order();
                let order = order.map(|order| Message::Remote(self.window, order));
                order.map_or_else(Task::none, |order| self.handle(order))
            }
            #[cfg(feature = "remote")]
            Message::Remote(id, order) => match order {
                crate::remote::Order::Touch(choice) => self.choose_outside(choice, None),
                crate::remote::Order::Night(is_dark) => {
                    let mode = if is_dark { Mode::Dark } else { Mode::Light };
                    self.handle(Message::SystemTheme(mode))
                }
                crate::remote::Order::Notice(what) => self.answer_latest(&what),
                crate::remote::Order::Shot(path) => self.handle(Message::TakePicture(id, path)),
                crate::remote::Order::Open(name) => {
                    // Only what it is called. The rest is nobody's business.
                    let name_of = |what: String| {
                        let end = what.find(|c: char| !c.is_alphanumeric());
                        what[..end.unwrap_or(what.len())].to_owned()
                    };
                    let menu = self.menu.as_ref().map(|(menu, _)| format!("{menu:?}"));
                    let dialog = self.dialog.as_ref().map(|dialog| format!("{dialog:?}"));
                    let open: Vec<_> = menu.into_iter().chain(dialog).map(name_of).collect();
                    if !open.contains(&name) {
                        tracing::error!(name, ?open, "that is not open");
                    }
                    Task::none()
                }
                crate::remote::Order::Resize(size) => window::resize(id, size),
                crate::remote::Order::Paste(path) => {
                    let picture = lanlah_engine::pictures::unpack(&path);
                    let (Some(open), Ok(picture)) = (self.open, picture) else {
                        return Task::none();
                    };
                    self.handle_files(files::Action::Paste(open, Arc::new(picture)))
                }
                crate::remote::Order::List(file) => self.imagine_market(&file),
                crate::remote::Order::Release(file) => self.imagine_release(&file),
                crate::remote::Order::Weather => {
                    let mut people: Vec<_> = self.people.values_mut().collect();
                    people.sort_by_cached_key(|person| person.profile.name.clone());
                    let connections = people
                        .into_iter()
                        .filter_map(|person| Some((person.id, person.connection.as_mut()?)));
                    for (number, (peer, connection)) in connections.enumerate() {
                        connection.record = Arc::new(crate::remote::weather(number));
                        let serving = self.voice.servings.get_mut(&peer);
                        if let Some(serving) = serving.filter(|_| [1, 2].contains(&(number % 4))) {
                            *serving = crate::remote::weak(number % 4 == 2);
                        }
                    }
                    Task::none()
                }
                crate::remote::Order::Apart(what) => self.imagine_apart(&what),
                crate::remote::Order::Clock(ahead) => {
                    self.ui.time.imagine(ahead);
                    // The engine looks at the clock whenever it hears something.
                    self.send(Command::ListDevices);
                    Task::none()
                }
                crate::remote::Order::Away(percent) => {
                    let mut from: Vec<_> = self.people.values().collect();
                    from.sort_by_cached_key(|person| person.profile.name.clone());
                    let from = from.into_iter().rev().take(2);
                    let from = from.zip(1..).map(|(person, number)| lanlah_engine::Giver {
                        peer: person.id,
                        count: 400 * number,
                        bytes: 92_000 * number,
                        speed: 310_000 * number,
                    });
                    let progress = percent.map(|percent| lanlah_engine::Progress {
                        done: 1204 * percent / 100,
                        total: 1204,
                        from: from.collect(),
                    });
                    let conversation = self.open;
                    let event = conversation.map(|open| Event::CatchingUp(open, progress));
                    event.map_or_else(Task::none, |event| self.hear(event))
                }
                crate::remote::Order::Quit => self.quit(),
            },
        }
    }

    fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    fn load(&self, conversation: ConversationId, part: Option<Part>) {
        if let Some(part) = part {
            self.send(Command::Load(conversation, part));
        }
    }

    /// Lets the user type where they most likely want to, and nowhere else: a
    /// field below a dialog must not react to what is typed.
    fn refocus(&self) -> Task<Message> {
        if self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.draft().is_some())
        {
            operation::focus(FieldName::Dialog.id())
        } else if self.dialog.is_none() && self.searches_inside() {
            operation::focus(FieldName::Inside.id())
        } else if self.is_talking() {
            operation::focus(FieldName::Composer.id())
        } else {
            release_focus()
        }
    }

    /// Whether a conversation is in front of everything else.
    pub(crate) fn is_talking(&self) -> bool {
        self.open.is_some()
            && self.dialog.is_none()
            && self.inside.is_none()
            && self.rights.is_none()
            && self.form.is_none()
            && self.menu.is_none()
            && self.files.viewed.is_none()
            && self.cutting.is_none()
    }

    /// Whether something else lies in front of the conversation that looks like it, so that nobody
    /// has to see what goes on there.
    pub(crate) fn is_behind(&self) -> bool {
        self.form.is_some() || self.viewed().is_some() || self.cutting.is_some()
    }

    fn go_home(&mut self) -> Task<Message> {
        self.leave_film();
        if let Some(chat) = self.current_mut() {
            chat.leave();
        }
        self.open = None;
        self.refocus()
    }

    /// Removes somebody from the list, together with the conversation with them.
    fn remove_person(&mut self, peer: PeerId) -> Task<Message> {
        self.menu = None;
        self.send(Command::Forget(peer));
        if self.open == Some(ConversationId::direct(self.me, peer)) {
            return self.go_home();
        }
        Task::none()
    }

    /// Clears conversations. What is not in the list any more after that does not stay open either.
    fn clear(&mut self, conversations: Vec<ConversationId>) -> Task<Message> {
        let goes = self.current().is_some_and(|chat| {
            let is_listed = chat.info.joined && matches!(chat.info.kind, Kind::Group { .. });
            conversations.contains(&chat.info.id) && !is_listed
        });
        for conversation in conversations {
            self.send(Command::Clear(conversation));
        }
        if goes { self.go_home() } else { Task::none() }
    }

    fn show(&mut self, conversation: ConversationId) -> Task<Message> {
        self.menu = None;
        self.end_trial();
        self.form = None;
        self.leave_inside();
        self.rights = None;
        self.files.viewed = None;
        self.end_cutting();
        if self.open != Some(conversation) && self.chats.contains_key(&conversation) {
            self.leave_film();
            if let Some(previous) = self.current_mut() {
                previous.leave();
            }
            self.open = Some(conversation);
            let part = self.current_mut().and_then(Chat::enter);
            self.load(conversation, part);
            self.inspect();
        }
        self.refocus()
    }

    /// The user has read what is in sight, provided that they are looking.
    fn mark_read(&mut self) {
        if !self.is_focused || self.form.is_some() {
            return;
        }
        let Some(chat) = self.current_mut() else {
            return;
        };
        if let Some(time) = chat.newly_read() {
            chat.info.read_up_to = time;
            let conversation = chat.info.id;
            self.send(Command::MarkRead(conversation, time));
        }
    }

    fn prefer(&mut self, peer: PeerId, change: impl FnOnce(&mut PeerPreferences)) {
        self.menu = None;
        if let Some(person) = self.people.get(&peer) {
            let mut preferences = person.preferences.clone();
            change(&mut preferences);
            self.send(Command::SetPreferences(peer, preferences));
        }
    }

    fn configure(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.twins.forget();
        motion::allow(self.settings.appearance.motion);
        self.wear();
        self.dress(true);
        choose_card(&self.settings);
        self.send(Command::Configure(Box::new(self.settings.clone())));
        if let Some(house) = &self.plugins.house {
            house.configure(&self.settings);
        }
    }

    /// Lets everything look as the user has chosen. If somebody can see it, colours change from
    /// one picture to the next.
    fn dress(&mut self, slowly: bool) {
        let colors = colors(&self.settings, &self.worn, self.system_is_dark);
        if slowly && self.desktop.has_window {
            self.fade.aim(&colors);
        } else {
            self.fade = Fade::at(&colors);
        }
        self.ui = style(&self.settings, &self.worn, &self.fade, &self.ui.time);
    }

    fn toast(&mut self, tone: Tone, text: impl Into<String>) -> Task<Message> {
        self.toast_about(tone, text, None)
    }

    /// The same for something that the user can have a look at.
    fn toast_about(
        &mut self,
        tone: Tone,
        text: impl Into<String>,
        target: Option<Message>,
    ) -> Task<Message> {
        let text = text.into();
        self.tell_aside(text.clone(), target.clone());
        let id = self.next_toast;
        self.next_toast += 1;
        // Whoever is asked something needs a moment longer.
        let time = if target.is_some() { TOAST * 2 } else { TOAST };
        self.toasts.push(Toast {
            id,
            tone,
            text,
            target,
        });
        if self.toasts.len() > TOASTS {
            self.toasts.remove(0);
        }
        Task::perform(tokio::time::sleep(time), move |()| {
            Message::DismissToast(id)
        })
    }

    // --- The window -----------------------------------------------------------

    fn handle_window(&mut self, id: window::Id, event: WindowEvent) -> Task<Message> {
        if id != self.window {
            return self.handle_own_window(id, event);
        }
        match event {
            WindowEvent::Opened(size) => {
                self.full_size = size * self.scale();
                let density = window::scale_factor(id)
                    .map(move |factor| Message::Window(id, WindowEvent::Rescaled(factor)));
                let focus = if self.is_new() {
                    // Typing replaces the suggestion.
                    self.introduction.select_all();
                    operation::focus(FieldName::Name.id())
                } else {
                    self.refocus()
                };
                Task::batch([density, focus, self.tell_update(), self.tell_news()])
            }
            WindowEvent::Resized(size) => {
                self.full_size = size * self.scale();
                Task::none()
            }
            WindowEvent::Rescaled(factor) => {
                self.full_density = factor;
                Task::none()
            }
            WindowEvent::Focused(is_focused) => {
                self.is_focused = is_focused;
                motion::step_aside(!is_focused);
                if is_focused {
                    window::request_user_attention(id, None)
                } else {
                    // The system may end LANlah without asking.
                    self.remember_window()
                }
            }
            WindowEvent::CloseRequested if self.stays() => self.hide(),
            WindowEvent::CloseRequested => self.quit(),
        }
    }

    fn handle_shortcut(&mut self, shortcut: Shortcut) -> Task<Message> {
        match shortcut {
            Shortcut::Escape => {
                if let Some(task) = self.leave_full_screen() {
                    return task;
                }
                if self.files.viewed.is_some() {
                    return self.handle_files(files::Action::Look(None));
                }
                if self.cutting.is_some() {
                    return self.leave_cutting();
                }
                if self.keys.catching.take().is_some() {
                    return Task::none();
                }
                if self.form.is_some() {
                    return self.handle_preferences(preferences::Action::Close);
                }
                if self.current().is_some_and(|chat| chat.preview.is_some()) {
                    return self.talk(Talk::Enlarge(false));
                }
                if !self.search.is_blank() {
                    self.search.set("");
                    self.found.clear();
                } else if self.shows_details {
                    return self.talk(Talk::ToggleDetails);
                } else if self.open.is_some() {
                    // What is being written stays in the conversation.
                    return self.handle(Message::Leave);
                }
                self.refocus()
            }
            Shortcut::Search | Shortcut::Settings | Shortcut::Neighbour { .. }
                if self.is_new()
                    || self.dialog.is_some()
                    || self.inside.is_some()
                    || self.rights.is_some() =>
            {
                Task::none()
            }
            Shortcut::Search => {
                self.form = None;
                self.search.select_all();
                operation::focus(FieldName::Search.id())
            }
            Shortcut::Settings => self.handle_preferences(preferences::Action::Open(Page::Profile)),
            Shortcut::Larger | Shortcut::Smaller => {
                let larger = shortcut == Shortcut::Larger;
                if let Some(scale) = preferences::next_scale(self.settings.appearance.scale, larger)
                {
                    self.configure(|settings| settings.appearance.scale = scale);
                }
                Task::none()
            }
            Shortcut::NormalSize => {
                self.configure(|settings| settings.appearance.scale = 100);
                Task::none()
            }
            Shortcut::Enlarge => {
                let is_large = self.current().is_some_and(|chat| chat.preview.is_some());
                if self.is_talking() && self.can_write() {
                    return self.talk(Talk::Enlarge(!is_large));
                }
                Task::none()
            }
            Shortcut::Turn { to_the_right } => {
                if self.files.viewed.is_some() {
                    self.turn(to_the_right != self.ui.rtl());
                }
                Task::none()
            }
            Shortcut::Quit => self.quit(),
            Shortcut::Neighbour { below } => {
                let list = self.conversations();
                let current = list.iter().position(|chat| Some(chat.info.id) == self.open);
                let next = match current {
                    None => Some(0),
                    Some(position) if below => Some(position + 1),
                    Some(position) => position.checked_sub(1),
                };
                let next = next
                    .and_then(|position| list.get(position))
                    .map(|chat| chat.info.id);
                next.map_or_else(Task::none, |conversation| self.show(conversation))
            }
        }
    }

    /// Says goodbye and closes the window.
    fn quit(&mut self) -> Task<Message> {
        // The user sees that first. Everything else may take a moment.
        splash::end();
        render::put_away();
        self.settle();
        self.delete_now();
        // It has to end before the connection of the window does.
        self.desktop.watch = None;
        self.close_house();
        if let Some(engine) = self.engine.take() {
            engine.quit();
        }
        self.lock = None;
        self.remember_window().chain(iced::exit())
    }

    /// Quits because somebody else is waiting for the data. Nothing is written any more, and the
    /// lock is only given up at the very end.
    fn make_way(&mut self) -> Task<Message> {
        splash::end();
        render::put_away();
        self.desktop.watch = None;
        self.close_house();
        if let Some(engine) = self.engine.take() {
            engine.quit();
        }
        iced::exit()
    }

    /// The user leaves for good. Another copy of this program removes everything, because this
    /// one still uses it.
    fn leave_for_good(&mut self) -> Task<Message> {
        let started = std::env::current_exe().and_then(|program| {
            std::process::Command::new(program)
                .args(self.options.afterwards())
                .spawn()
        });
        if let Err(error) = started {
            tracing::error!(%error, "nobody is there to remove everything");
            return self.toast(Tone::Bad, self.ui.say(Phrase::NotAllRemoved));
        }
        self.make_way()
    }

    fn restart(&mut self) -> Task<Message> {
        let quit = self.quit();
        let started = crate::swap::reopen(self.options.again().into_iter());
        if let Err(error) = started {
            tracing::error!(%error, "could not start again");
        }
        quit
    }

    // --- News from the engine -------------------------------------------------

    fn hear(&mut self, event: Event) -> Task<Message> {
        if let Some(house) = &self.plugins.house {
            house.hear(&event);
        }
        let event = match self.hear_voice(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        let event = match self.hear_show(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        let event = match self.hear_film(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        let event = match self.hear_keeping(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        let event = match self.hear_files(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        let event = match self.hear_hands(event) {
            Ok(task) => return task,
            Err(event) => event,
        };
        match event {
            Event::Person(person) => {
                self.twins.forget();
                self.people.insert(person.id, *person);
                return self.tell_news();
            }
            Event::Forgotten(peer) => self.forget_person(peer),
            Event::Bridges(bridges) => return self.hear_bridges(bridges),
            Event::Conversation(info) => return self.hear_conversation(*info),
            Event::Opened(conversation) => return self.show(conversation),
            Event::History {
                conversation,
                entries,
                part,
                older,
                newer,
            } => {
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    chat.take_page(part, entries, older, newer);
                }
            }
            Event::Entries {
                conversation,
                added,
                changed,
            } => return self.hear_entries(conversation, added, changed),
            Event::Reload(conversation) => {
                let is_open = self.open == Some(conversation);
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    if is_open {
                        let part = chat.reload();
                        self.load(conversation, part);
                    } else {
                        chat.is_loaded = false;
                        chat.posts.clear();
                    }
                }
                self.inspect_soon();
            }
            Event::Pinned(conversation, entries) => {
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    chat.take_pinned(entries);
                }
            }
            Event::Found { query, entries, .. } => {
                if query == self.search.text().trim() {
                    self.found = entries;
                }
            }
            Event::Typing(conversation, peer) => {
                if !self.is_blocked(peer)
                    && let Some(chat) = self.chats.get_mut(&conversation)
                {
                    chat.hear_typing(peer, time::Instant::now());
                }
            }
            Event::Seen(conversation, peer, up_to) => {
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    let seen = chat.seen.entry(peer).or_default();
                    *seen = up_to.max(*seen);
                }
            }
            Event::Networks(networks) => self.networks = networks,
            Event::Catalogue(_, content) => return self.take_market(content),
            Event::Notice(notice) => return self.hear_notice(&notice),
            _ => {}
        }
        Task::none()
    }

    /// Something that the user should know in passing.
    fn hear_notice(&mut self, notice: &Notice) -> Task<Message> {
        let lang = self.ui.lang;
        let about = |phrase, peer| i18n::tell(lang, phrase, &self.name(peer), "");
        let text = match *notice {
            Notice::ClockWrong(ahead) => {
                let phrase = if ahead > 0 {
                    Phrase::NoticeClockAhead
                } else {
                    Phrase::NoticeClockBehind
                };
                let span = i18n::span(lang, ahead.unsigned_abs());
                let text = i18n::tell(lang, phrase, &span, "");
                return self.toast_about(Tone::Bad, text, Some(about_the_clock()));
            }
            Notice::ClocksDiffer(peer, ahead) => {
                let span = i18n::span(lang, ahead.unsigned_abs());
                let text = i18n::tell(lang, Phrase::NoticeClocksDiffer, &self.name(peer), &span);
                return self.toast_about(Tone::Bad, text, Some(about_the_clock()));
            }
            Notice::Twin(address) => {
                let address = i18n::isolate(&address.to_string());
                i18n::tell(lang, Phrase::NoticeTwin, &address, "")
            }
            Notice::NotMember => self.ui.say(Phrase::NoticeNotMember).to_owned(),
            Notice::Refused(refusal) => orders::refusal(lang, refusal),
            Notice::Rights { gained, lost, .. } => return self.hear_rights(gained, lost),
            Notice::NotNow(_, peer) => about(Phrase::SaysNotNow, peer),
            Notice::OutOfLimits => self.ui.say(Phrase::NoticeLimits).to_owned(),
            Notice::SettingsFailed(_) => self.ui.say(Phrase::NoticeSettings).to_owned(),
            Notice::Declined(peer) => about(Phrase::CallDeclined, peer),
            Notice::NoAnswer(peer) => about(Phrase::NoAnswer, peer),
            Notice::NoVoice(peer) => about(Phrase::NoVoice, peer),
            Notice::ShowFailed(_) => self.ui.say(Phrase::ShowFailed).to_owned(),
            Notice::ShowSilent(_) => self.ui.say(Phrase::ShowIsSilent).to_owned(),
            _ => self.ui.say(Phrase::NoticeStorage).to_owned(),
        };
        self.toast(Tone::Bad, text)
    }

    /// Somebody is not known any more, and neither is what was said with them.
    fn forget_person(&mut self, peer: PeerId) {
        let conversation = ConversationId::direct(self.me, peer);
        self.twins.forget();
        self.people.remove(&peer);
        self.chats.remove(&conversation);
        self.open = self.open.filter(|open| *open != conversation);
    }

    fn hear_conversation(&mut self, info: Conversation) -> Task<Message> {
        self.inspect_soon();
        self.twins.forget();
        let name = self.conversation_name(&info);
        let Some(chat) = self.chats.get_mut(&info.id) else {
            self.chats.insert(info.id, Chat::new(info));
            return Task::none();
        };
        let has_new_flaw = info.flaws > chat.info.flaws;
        let (id, has_news) = (info.id, info.unread > chat.info.unread);
        chat.update(info, self.me);
        let news = if has_news {
            self.expect_notice(id)
        } else {
            Task::none()
        };
        if !has_new_flaw {
            return news;
        }
        let text = i18n::tell(self.ui.lang, Phrase::ChainDoubt, &name, "");
        Task::batch([news, self.toast(Tone::Bad, text)])
    }

    fn hear_entries(
        &mut self,
        conversation: ConversationId,
        added: Vec<Entry>,
        changed: Vec<Entry>,
    ) -> Task<Message> {
        let me = self.me;
        let is_news = added.iter().any(|entry| {
            entry.author != me
                && !self.is_blocked(entry.author)
                && matches!(
                    entry.content,
                    Content::Message { .. } | Content::Proposal(_)
                )
        });
        let decisions = self.announce_decisions(&changed);
        self.note_entries(conversation, &added, &changed);
        self.note_cards(&changed);
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return decisions;
        };
        chat.take(added, changed, me);
        let is_quiet = !chat.is_wanted() || self.availability == Availability::Busy;
        if is_news && !is_quiet && !self.is_focused {
            let attention = Some(UserAttention::Informational);
            let attention = window::request_user_attention(self.window, attention);
            Task::batch([decisions, attention])
        } else {
            decisions
        }
    }

    // --- The open conversation ------------------------------------------------

    fn talk(&mut self, talk: Talk) -> Task<Message> {
        let Some(conversation) = self.open else {
            return Task::none();
        };
        let me = self.me;
        let is_sight = matches!(talk, Talk::See(_));
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return Task::none();
        };
        let mut wanted = None;
        match talk {
            Talk::Send => return self.say(conversation),
            Talk::Hold => chat.is_armed = false,
            Talk::Answer(message) => {
                chat.just_say();
                chat.purpose = Purpose::Answer(message);
            }
            Talk::Correct(message) => chat.correct(message),
            Talk::CorrectLatest => {
                if let Some(message) = chat.latest_by(me) {
                    chat.correct(message);
                }
            }
            Talk::JustSay => chat.just_say(),
            Talk::React(message, emoji, on) => self.send(Command::React {
                conversation,
                message,
                emoji,
                on,
            }),
            Talk::Tick(message, at, is_done) => {
                let text = chat.post(message).and_then(chat::Post::text);
                if let Some(text) = text.and_then(|text| tick(text, at, is_done)) {
                    self.send(Command::Edit(conversation, message, text));
                }
                return Task::none();
            }
            Talk::Pin(message, on) => self.send(Command::Pin(conversation, message, on)),
            Talk::See(sight) => wanted = chat.look_at(sight),
            Talk::GoToNewest => wanted = chat.go_to_newest(),
            Talk::GoTo(message, time) => wanted = chat.go_to(message, time),
            Talk::ToggleDetails => {
                self.shows_details = !self.shows_details;
                self.inspect();
            }
            Talk::Format(format) => {
                let title = self.ui.say(Phrase::Column);
                chat.draft.format(format, title);
                let edited = self.edited(FieldName::Composer);
                self.menu = None;
                return Task::batch([edited, self.refocus()]);
            }
            Talk::Controls(on) => self.configure(|settings| settings.chat.controls = on),
            Talk::Enlarge(is_large) => chat.enlarge(is_large),
        }
        if let Some(chat) = self.chats.get_mut(&conversation) {
            chat.refresh();
        }
        self.load(conversation, wanted);
        if is_sight {
            return Task::none();
        }
        self.menu = None;
        self.refocus()
    }

    /// Hides a message at once, and deletes it for everyone if the user does not change their mind.
    fn delete(&mut self, conversation: ConversationId, message: OpId) -> Task<Message> {
        self.menu = None;
        if let Some(chat) = self.chats.get_mut(&conversation)
            && chat.purpose == Purpose::Correct(message)
        {
            chat.just_say();
        }
        self.removing.insert(message, conversation);
        let late = Task::perform(tokio::time::sleep(TOAST * 2), move |()| {
            Message::DeleteNow(message)
        });
        Task::batch([late, self.refocus()])
    }

    /// Whoever leaves has not changed their mind.
    fn delete_now(&mut self) {
        for (message, conversation) in std::mem::take(&mut self.removing) {
            self.send(Command::Delete(conversation, message));
        }
    }

    /// Sends what has been written.
    fn say(&mut self, conversation: ConversationId) -> Task<Message> {
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return Task::none();
        };
        let text = chat.draft.text().trim().to_owned();
        let purpose = chat.purpose;
        let is_correction = matches!(purpose, Purpose::Correct(_));
        let waits_until = chat.info.waits_until.filter(|_| !is_correction);
        if text.is_empty() && (is_correction || chat.files.is_empty()) {
            if let Purpose::Correct(message) = purpose {
                return self.delete(conversation, message);
            }
            return Task::none();
        }
        let now = self.ui.time.now();
        if let Some(until) = waits_until.filter(|until| *until > now) {
            // It goes out by itself as soon as that is possible. Whoever changes it until then
            // decides anew.
            if std::mem::replace(&mut chat.is_armed, true) {
                return Task::none();
            }
            let pause = tokio::time::sleep(until.since(now) + JUST_AFTER);
            return Task::perform(pause, move |()| Message::SendArmed(conversation));
        }
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return Task::none();
        };
        let is_unchanged = match purpose {
            Purpose::Correct(id) => chat.post(id).and_then(chat::Post::text) == Some(&text),
            _ => false,
        };
        let is_command = purpose == Purpose::Say && self.give_command(conversation, &text);
        let number = self.sent;
        let check = match purpose {
            Purpose::Correct(message) if !is_unchanged => {
                self.check(conversation, &text, move |checked| {
                    plugins::Action::CheckedEdit(conversation, message, checked)
                })
            }
            Purpose::Correct(_) => None,
            _ if is_command => None,
            _ => self.check(conversation, &text, move |checked| {
                plugins::Action::Checked(conversation, number, checked)
            }),
        };
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return Task::none();
        };
        if !is_correction {
            chat.draft.set("");
        }
        chat.enlarge(false);
        chat.just_say();
        chat.told_typing = None;
        let mut newest = None;
        match purpose {
            Purpose::Correct(_) if is_unchanged => {}
            // They have to look at it first.
            Purpose::Correct(_) if check.is_some() => {}
            Purpose::Correct(message) => self.send(Command::Edit(conversation, message, text)),
            // A plugin does something about it.
            Purpose::Say if is_command => {}
            Purpose::Say | Purpose::Answer(_) => {
                self.sent += 1;
                newest = chat.go_to_newest();
                // Usually that means at once, but a large file may still have to be read.
                chat.outgoing.push(files::Outgoing {
                    number,
                    is_checked: check.is_none(),
                    text,
                    reply_to: match purpose {
                        Purpose::Answer(message) => Some(message),
                        _ => None,
                    },
                    files: std::mem::take(&mut chat.files),
                });
                self.dispatch(conversation);
            }
        }
        self.load(conversation, newest);
        let check = check.unwrap_or_else(Task::none);
        Task::batch([check, self.refocus()])
    }

    // --- Text fields ----------------------------------------------------------

    /// Starts a message without having to click into the field first.
    fn type_anywhere(&mut self, text: &str) -> Task<Message> {
        if self.is_new() && self.dialog.is_none() {
            // There is only one field.
            self.introduction.insert(text);
            let focus = operation::focus(FieldName::Name.id());
            return Task::batch([self.edited(FieldName::Name), focus]);
        }
        if let Some(inside) = &self.inside
            && self.dialog.is_none()
            && self.searches_inside()
        {
            inside.query.insert(text);
            return Task::batch([self.edited(FieldName::Inside), self.refocus()]);
        }
        if !self.is_talking() || !self.can_write() {
            return Task::none();
        }
        if let Some(chat) = self.current_mut() {
            chat.draft.insert(text);
        }
        Task::batch([self.edited(FieldName::Composer), self.refocus()])
    }

    fn edited(&mut self, field: FieldName) -> Task<Message> {
        match field {
            FieldName::Composer => {
                // Other commands fit to it now.
                self.plugins.marked = 0;
                let tells = self.settings.chat.typing_notices;
                let now = time::Instant::now();
                if let Some(chat) = self.current_mut() {
                    chat.refresh();
                    chat.is_armed = false;
                }
                if let Some(chat) = self.current_mut()
                    && tells
                    && !chat.draft.is_blank()
                    && !matches!(chat.purpose, Purpose::Correct(_))
                    && chat.told_typing.is_none_or(|told| now - told > TELL_TYPING)
                {
                    chat.told_typing = Some(now);
                    let conversation = chat.info.id;
                    self.send(Command::Typing(conversation));
                }
            }
            FieldName::Search => {
                let query = self.search.text().trim().to_owned();
                if query.is_empty() {
                    self.found.clear();
                } else {
                    self.send(Command::Search(query, None));
                }
            }
            FieldName::Inside => return self.search_inside(),
            FieldName::Name if self.is_new() => {}
            FieldName::Name | FieldName::About | FieldName::Port | FieldName::DiscoveryPort => {
                return self.written(field);
            }
            FieldName::Emoji => self.picker.found = emoji::find(&self.picker.query.text()),
            FieldName::Dialog => {
                if let Some(Dialog::MoveIn { step, .. }) = &mut self.dialog
                    && matches!(step, moving::Step::Asking(Some(_)))
                {
                    // Now it is another password.
                    *step = moving::Step::Asking(None);
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn submitted(&mut self, field: FieldName) -> Task<Message> {
        match field {
            FieldName::Composer => self.talk(Talk::Send),
            FieldName::Dialog => self.handle_dialog(dialog::Action::Submit),
            FieldName::Name if self.is_new() => {
                let name = clean(&self.introduction.text(), MAX_NAME);
                if !name.is_empty() {
                    self.configure(|settings| settings.profile.name = name);
                    // Now they see for the first time what LANlah is.
                    self.open_slowly();
                }
                Task::none()
            }
            FieldName::Name | FieldName::About | FieldName::Port | FieldName::DiscoveryPort => {
                self.settle();
                Task::none()
            }
            FieldName::Settings => {
                let query = self.draft(field).map_or_default(Draft::text);
                let found = finding::find(&query, self.ui.lang);
                found.first().map_or_else(Task::none, |(page, title, _)| {
                    self.handle_preferences(preferences::Action::Find(*page, *title))
                })
            }
            FieldName::Address => self.handle_preferences(preferences::Action::AddAddress),
            FieldName::Emoji => {
                let best = self.picker.found.first().map(|emoji| emoji.as_str());
                match (best, &self.menu) {
                    (Some(emoji), Some((Menu::Emoji(purpose), _))) => {
                        self.pick_emoji(*purpose, emoji)
                    }
                    _ => Task::none(),
                }
            }
            FieldName::Search | FieldName::Inside | FieldName::Market => Task::none(),
            FieldName::Line(number) => self.submit_line(number),
        }
    }

    fn edit(&mut self, field: FieldName, editing: Editing) -> Task<Message> {
        self.menu = None;
        let focus = operation::focus(field.id());
        let Some(draft) = self.draft(field) else {
            return Task::none();
        };
        let task = match editing {
            Editing::Cut => {
                let text = draft.cut();
                let edited = self.edited(field);
                text.map_or_else(Task::none, clipboard::write).chain(edited)
            }
            Editing::Copy => draft.selected().map_or_else(Task::none, clipboard::write),
            Editing::Paste => {
                let open = self.open.filter(|_| field == FieldName::Composer);
                if let Some(action) = open.and_then(files::pasted) {
                    return self.handle_files(action);
                }
                clipboard::read().map(move |text| Message::Pasted(field, text))
            }
            Editing::SelectAll => {
                draft.select_all();
                Task::none()
            }
        };
        Task::batch([focus, task])
    }

    // --- Menus and dialogs ----------------------------------------------------

    fn open_menu(&mut self, menu: Menu, place: Place) -> Task<Message> {
        let focus = match menu {
            Menu::Emoji(_) => {
                self.picker.query.set("");
                operation::focus(FieldName::Emoji.id())
            }
            Menu::Pinned => {
                if let Some(conversation) = self.open {
                    self.send(Command::LoadPinned(conversation));
                }
                release_focus()
            }
            Menu::Versions(message) => {
                self.send(Command::LoadVersions(message));
                release_focus()
            }
            Menu::Origin(message) => {
                self.send(Command::LoadOrigin(message));
                release_focus()
            }
            Menu::Microphone | Menu::Speakers => {
                self.send(Command::ListDevices);
                release_focus()
            }
            // The selection that the menu is about has to stay visible.
            Menu::Field(_) => Task::none(),
            _ => release_focus(),
        };
        let is_about_storage = matches!(menu, Menu::Chain(_) | Menu::Keep(_) | Menu::Files(_));
        self.menu = Some((menu, place));
        if is_about_storage {
            self.inspect();
        }
        focus
    }

    fn pick_emoji(&mut self, purpose: EmojiFor, emoji: &str) -> Task<Message> {
        self.menu = None;
        match purpose {
            EmojiFor::Writing => {
                if let Some(chat) = self.current_mut() {
                    chat.draft.insert(emoji);
                }
                let edited = self.edited(FieldName::Composer);
                Task::batch([edited, self.refocus()])
            }
            EmojiFor::Reaction(message) => self.talk(Talk::React(message, emoji.to_owned(), true)),
            EmojiFor::Emblem => self.handle_dialog(dialog::Action::Emblem(emoji.to_owned())),
        }
    }

    fn handle_dialog(&mut self, action: dialog::Action) -> Task<Message> {
        use dialog::Action;

        self.menu = None;
        match action {
            Action::NewGroup => self.dialog = Some(Dialog::new_group()),
            Action::EditGroup(group) => {
                if let Some(chat) = self.chats.get(&group)
                    && let Kind::Group { name, emblem, .. } = &chat.info.kind
                {
                    self.dialog = Some(Dialog::edit_group(group, name, emblem));
                }
            }
            Action::AddPeople(group) => self.dialog = Some(Dialog::add_people(group)),
            Action::AddAddress => self.dialog = Some(Dialog::add_address()),
            Action::Nickname(peer) => {
                let current = self
                    .people
                    .get(&peer)
                    .and_then(|p| p.preferences.nickname.clone());
                self.dialog = Some(Dialog::nickname(peer, &current.unwrap_or_default()));
            }
            Action::Propose(group, topic) => {
                let current = self.current_rules(group, topic);
                self.dialog = Some(Dialog::Propose {
                    group,
                    topic,
                    rule: None,
                    current,
                });
            }
            Action::Choose(chosen) => {
                if let Some(Dialog::Propose { rule, .. }) = &mut self.dialog {
                    *rule = Some(chosen);
                }
                return Task::none();
            }
            Action::NewRole(group) => self.dialog = Some(Dialog::name_role(group, None, "")),
            Action::RenameRole(group, role) => {
                let charter = self.charter(group);
                let name = charter.and_then(|(charter, _)| charter.role(role));
                let name = name.map_or_default(|role| role.name.clone());
                self.dialog = Some(Dialog::name_role(group, Some(role), &name));
            }
            Action::RemovePlugin(plugin) => self.dialog = Some(Dialog::RemovePlugin(plugin)),
            Action::Kind(chosen) => {
                if let Some(Dialog::NewGroup { kind, .. }) = &mut self.dialog {
                    *kind = chosen;
                }
                return Task::none();
            }
            Action::Ask(question) => self.dialog = Some(Dialog::Confirm(question)),
            Action::Toggle(peer) => {
                if let Some(members) = self.dialog.as_mut().and_then(Dialog::members_mut)
                    && !members.remove(&peer)
                {
                    members.insert(peer);
                }
                return Task::none();
            }
            Action::ToggleAll(peers) => {
                if let Some(members) = self.dialog.as_mut().and_then(Dialog::members_mut) {
                    if peers.iter().all(|peer| members.contains(peer)) {
                        members.retain(|peer| !peers.contains(peer));
                    } else {
                        members.extend(peers);
                    }
                }
                return Task::none();
            }
            Action::Emblem(emoji) => {
                if let Some(emblem) = self.dialog.as_mut().and_then(Dialog::emblem_mut) {
                    *emblem = emoji;
                }
            }
            Action::Submit => return self.finish_dialog(),
            Action::Close => match self.dialog.take() {
                Some(Dialog::MoveIn { .. }) => self.stay(),
                Some(Dialog::LetIn { request, .. }) => self.answer_program(&request, None),
                _ => {}
            },
        }
        self.refocus()
    }

    fn finish_dialog(&mut self) -> Task<Message> {
        if !self.dialog.as_ref().is_some_and(Dialog::is_ready) {
            return Task::none();
        }
        if let Some(task) = self.go_on_moving() {
            // It is not over yet.
            return task;
        }
        let mut task = Task::none();
        match self.dialog.take() {
            Some(Dialog::NewGroup {
                name,
                emblem,
                members,
                kind,
            }) => self.send(Command::CreateGroup {
                name: clean(&name.text(), MAX_NAME),
                emblem,
                members: members.into_iter().collect(),
                kind,
            }),
            Some(Dialog::EditGroup {
                group,
                name,
                emblem,
            }) => {
                let name = clean(&name.text(), MAX_NAME);
                let current = self.chats.get(&group).map(|chat| chat.info.kind.clone());
                if let Some(Kind::Group {
                    name: old_name,
                    emblem: old_emblem,
                    ..
                }) = current
                    && (name != old_name || emblem != old_emblem)
                {
                    let name = (name != old_name).then_some(name);
                    let emblem = (emblem != old_emblem).then_some(emblem);
                    task = self.change_look(group, name, emblem);
                }
            }
            Some(Dialog::AddPeople { group, members }) => {
                task = self.add_people(group, members.into_iter().collect());
            }
            Some(Dialog::AddAddress { address }) => {
                task = self.look_for(address.text().trim().to_owned());
            }
            Some(Dialog::RoleName { group, role, name }) => {
                task = self.name_role(group, role, clean(&name.text(), MAX_NAME));
            }
            Some(Dialog::Nickname { peer, name }) => {
                let name = clean(&name.text(), MAX_NAME);
                self.prefer(peer, |preferences| {
                    preferences.nickname = Some(name).filter(|name| !name.is_empty());
                });
            }
            Some(Dialog::Propose {
                group,
                rule: Some(rule),
                ..
            }) => {
                self.send(Command::Propose(group, rule));
                if self.open == Some(group) {
                    // The vote begins at the end.
                    task = self.talk(Talk::GoToNewest);
                }
            }
            Some(Dialog::AddPlugin { candidate, grants }) => self.add_plugin(candidate, grants),
            Some(Dialog::LetIn { request, grants }) => {
                self.answer_program(&request, Some(grants));
            }
            Some(Dialog::RemovePlugin(plugin)) => {
                task = self.handle_plugins(plugins::Action::Remove(plugin));
            }
            Some(Dialog::Confirm(Question::RemoveEverything)) => return self.leave_for_good(),
            Some(Dialog::Confirm(question)) => task = self.go_ahead(question),
            // Something to show is chosen without a button at the end.
            Some(
                Dialog::Show { .. }
                | Dialog::Changes
                | Dialog::Propose { .. }
                | Dialog::TakeAlong { .. }
                | Dialog::MoveIn { .. },
            )
            | None => {}
        }
        Task::batch([task, self.refocus()])
    }

    /// Does what the user was asked about, because they agree.
    fn go_ahead(&mut self, question: Question) -> Task<Message> {
        match question {
            Question::Block(peer) => self.prefer(peer, |p| p.blocked = true),
            Question::OpenProgram(of) => {
                return self.handle_files(files::Action::OpenProgram(of));
            }
            Question::OpenProgramInside(place) => {
                return self.handle_inside(inside::Action::OpenProgram(place));
            }
            Question::FetchAnyway { of, .. } => self.fetch_anyway(of),
            Question::RemoveMember(group, peer, span) => {
                return self.remove_somebody(group, peer, span);
            }
            Question::EndRole(group, role) => return self.end_role(group, role),
            Question::HandOver(group, peer) => return self.hand_over(group, peer),
            Question::ForgetEverywhere(storage) => self.keep_all(storage),
            Question::Remove(peer) => return self.remove_person(peer),
            Question::Clear(conversation) | Question::Discard(conversation) => {
                return self.clear(vec![conversation]);
            }
            Question::ClearEverything => {
                let task = self.clear(self.chats.keys().copied().collect());
                self.dialog = None;
                self.inspect();
                let done = self.toast(Tone::Good, self.ui.say(Phrase::HasCleared));
                return Task::batch([task, done]);
            }
            other => {
                if let Some(command) = other.command(self.me) {
                    self.send(command);
                }
            }
        }
        Task::none()
    }

    /// Adds an address where people are looked for.
    fn look_for(&mut self, address: String) -> Task<Message> {
        if !self.settings.network.manual.contains(&address) {
            self.configure(|settings| settings.network.manual.push(address));
        }
        self.toast(Tone::Good, self.ui.say(Phrase::AddressAdded))
    }

    // --- Settings -------------------------------------------------------------

    /// Something was written in the settings. It is saved as soon as nobody goes on with it.
    fn written(&mut self, field: FieldName) -> Task<Message> {
        let Some(form) = &mut self.form else {
            return Task::none();
        };
        let count = form.written.0 + 1;
        (form.written, form.saved) = ((count, Some(field)), None);
        // The beginning of a port looks like another port.
        let is_port = matches!(field, FieldName::Port | FieldName::DiscoveryPort);
        let pause = if is_port { SETTLES * 3 } else { SETTLES };
        Task::perform(tokio::time::sleep(pause), move |()| {
            Message::Preferences(preferences::Action::Settle(count))
        })
    }

    /// Saves what was written in the settings, if it makes sense.
    fn settle(&mut self) {
        let Some(form) = &mut self.form else {
            return;
        };
        let profile = form
            .has_new_profile(&self.settings)
            .then(|| (form.name.text(), form.about.text()));
        let ports = form.new_ports(&self.settings);
        if profile.is_none() && ports.is_none() {
            return;
        }
        form.saved = form.written.1;
        self.configure(|settings| {
            if let Some((name, about)) = profile {
                settings.profile.name = clean(&name, MAX_NAME);
                about.trim().clone_into(&mut settings.profile.about);
            }
            if let Some((port, discovery)) = ports {
                settings.network.port = port;
                settings.network.discovery_port = discovery;
            }
        });
    }

    fn open_page(&mut self, page: Page) -> Task<Message> {
        self.settle();
        if page == Page::Voice {
            self.send(Command::ListDevices);
        } else {
            self.end_trial();
        }
        match &mut self.form {
            Some(form) => {
                form.page = page;
                form.is_inside = true;
            }
            None => self.form = Some(Form::new(page, &self.settings)),
        }
        if page == Page::Storage {
            self.inspect();
        }
        if page == Page::Desktop {
            self.ask_autostart();
        }
        self.follow_load();
        if page == Page::Graphics && self.adapters.is_none() {
            let search = tokio::task::spawn_blocking(render::adapters);
            let search = Task::perform(search, |found| {
                let found = found.unwrap_or_default();
                Message::Preferences(preferences::Action::AdaptersFound(found))
            });
            return Task::batch([search, release_focus()]);
        }
        release_focus()
    }

    fn handle_preferences(&mut self, action: preferences::Action) -> Task<Message> {
        use preferences::Action;

        // Where there is more than one thing to choose, the menu stays.
        let stays = matches!(
            self.menu,
            Some((
                Menu::Sharing | Menu::Microphone | Menu::Speakers | Menu::Noise,
                _
            ))
        );
        if !stays || !matches!(action, Action::Change(_)) {
            self.menu = None;
        }
        match action {
            Action::About(plugin) => {
                self.plugins.unfolded = Some(plugin);
                return self.open_page(Page::Plugins);
            }
            Action::Open(page) => return self.open_page(page),
            Action::Leave => {
                self.end_trial();
                self.settle();
                if let Some(form) = &mut self.form {
                    form.is_inside = false;
                }
                return release_focus();
            }
            Action::Close => {
                self.end_trial();
                self.settle();
                self.form = None;
                return self.refocus();
            }
            Action::Find(page, title) => {
                let opened = self.open_page(page);
                return opened.chain(crate::ui::steer::reveal(key_of(title)));
            }
            Action::Settle(count) => {
                if self
                    .form
                    .as_ref()
                    .is_some_and(|form| form.written.0 == count)
                {
                    self.settle();
                }
            }
            Action::Change(Change::Autostart(is_on)) => return self.set_autostart(is_on),
            Action::Change(change) => {
                self.worn.expect(&change);
                let is_about_start = matches!(change, Change::StartHidden(_));
                let is_about_releases = matches!(change, Change::VersionsOnline(_));
                self.configure(|settings| change.apply(settings));
                if is_about_start {
                    return self.update_autostart();
                }
                if is_about_releases {
                    return self.ask_for_release();
                }
            }
            Action::TryNotice => self.try_notice(),
            Action::AdaptersFound(found) => self.adapters = Some(found),
            Action::AddAddress => {
                if let Some(form) = &self.form
                    && let Some(address) = form.new_address()
                {
                    form.address.set("");
                    return self.look_for(address);
                }
            }
        }
        Task::none()
    }

    // --- Lists ----------------------------------------------------------------

    /// Whether a part of the list is folded up.
    pub(crate) const fn is_folded(&self, section: Section) -> bool {
        match section {
            Section::Groups => self.settings.chat.groups_folded,
            Section::People => self.settings.chat.people_folded,
        }
    }

    /// Conversations as they are listed, the most recent one first.
    pub(crate) fn conversations(&self) -> Vec<&Chat> {
        let mut chats: Vec<&Chat> = self
            .chats
            .values()
            .filter(|chat| {
                let is_forgotten =
                    matches!(chat.info.kind, Kind::Direct(peer) if self.is_blocked(peer));
                !chat.info.hidden && (!is_forgotten || self.open == Some(chat.info.id))
            })
            .collect();
        chats.sort_by_key(|chat| std::cmp::Reverse((chat.info.latest, chat.info.id)));
        chats
    }

    /// How many conversations stand above one in the list. Groups come before people.
    pub(crate) fn place_in_list(&self, chat: &Chat) -> usize {
        let place = |chat: &Chat| {
            let is_direct = matches!(chat.info.kind, Kind::Direct(_));
            (
                is_direct,
                std::cmp::Reverse((chat.info.latest, chat.info.id)),
            )
        };
        let own = place(chat);
        let others = self.chats.values();
        others.filter(|other| place(other) < own).count()
    }

    /// Everybody who is around and not blocked, by name.
    pub(crate) fn nearby(&self) -> Vec<&Person> {
        let around =
            |person: &&Person| person.availability().is_some() && !person.preferences.blocked;
        let mut people: Vec<&Person> = self.people.values().filter(around).collect();
        people.sort_by_cached_key(|person| {
            (
                !person.preferences.favorite,
                person.name().to_lowercase(),
                person.id,
            )
        });
        people
    }

    /// Everybody who can be brought into a group.
    pub(crate) fn acquaintances(&self) -> Vec<&Person> {
        let known = |person: &&Person| {
            let choices = &person.preferences;
            let is_listed = !choices.removed || person.availability().is_some();
            is_listed && !choices.blocked && !person.profile.name.is_empty()
        };
        let mut people: Vec<&Person> = self.people.values().filter(known).collect();
        people.sort_by_cached_key(|person| {
            (
                person.availability().is_none(),
                person.name().to_lowercase(),
                person.id,
            )
        });
        people
    }
}

/// Turns the events of the engine into a stream that hands over everything that
/// is waiting at once. How loud everybody is goes to the ears.
fn batches(
    events: UnboundedReceiver<Event>,
    ears: Arc<voice::Ears>,
    house: Option<Arc<House>>,
    me: PeerId,
) -> impl stream::Stream<Item = (Vec<Event>, Vec<(OpId, String)>)> {
    stream::unfold(
        (events, ears, house),
        move |(mut events, ears, house)| async move {
            let mut batch = Vec::new();
            loop {
                if events.recv_many(&mut batch, 256).await == 0 {
                    return None;
                }
                batch.retain(|event| !ears.hear(event));
                if !batch.is_empty() {
                    let altered = match &house {
                        Some(house) => plugins::alter(house, &batch, me).await,
                        None => Vec::new(),
                    };
                    return Some(((batch, altered), (events, ears, house)));
                }
            }
        },
    )
}

/// Everybody who knocks, because they want to see the window or need the data.
fn knocks(folder: PathBuf) -> impl stream::Stream<Item = Knock> {
    stream::unfold(None, move |door| {
        let folder = folder.clone();
        async move {
            let mut known = door;
            loop {
                let mut door = match known.take() {
                    Some(door) => door,
                    None => Door::open_soon(&folder).await,
                };
                match door.knocked().await {
                    Ok(knock) => return Some((knock, Some(door))),
                    // The next round begins with another one.
                    Err(error) => tracing::warn!(%error, "the door has to be opened anew"),
                }
            }
        }
    })
}

/// Whether everything else on the desktop is dark.
#[cfg(not(target_os = "linux"))]
fn system_theme() -> Task<Message> {
    system::theme().map(Message::SystemTheme)
}

/// Whether everything else on the desktop is dark, now and whenever that changes.
#[cfg(target_os = "linux")]
fn system_theme() -> Task<Message> {
    Task::run(lanlah_desktop::daylight(), |is_dark| {
        Message::SystemTheme(match is_dark {
            Some(true) => Mode::Dark,
            Some(false) => Mode::Light,
            None => Mode::None,
        })
    })
}

/// Ticks a task in a text, or not any more. Its mark is between two brackets.
fn tick(text: &str, at: usize, is_done: bool) -> Option<String> {
    let (before, rest) = text.split_at_checked(at)?;
    let after = rest.strip_prefix([' ', 'x', 'X'])?;
    let mark = if is_done { 'x' } else { ' ' };
    (before.ends_with('[') && after.starts_with(']')).then(|| format!("{before}{mark}{after}"))
}

/// The name the user has on this computer, as a first suggestion.
fn user_name() -> String {
    let name = std::env::var("USERNAME").or_else(|_missing| std::env::var("USER"));
    name.unwrap_or_default()
}

/// Picks the events the application cares about.
pub(crate) fn listen(input: Input, status: event::Status, window: window::Id) -> Option<Message> {
    let about_window = |event| Some(Message::Window(window, event));
    match input {
        Input::Window(window::Event::Opened { size, .. }) => {
            about_window(WindowEvent::Opened(size))
        }
        Input::Window(window::Event::Resized(size)) => about_window(WindowEvent::Resized(size)),
        Input::Window(window::Event::Rescaled(factor)) => {
            about_window(WindowEvent::Rescaled(factor))
        }
        Input::Window(window::Event::Focused) => about_window(WindowEvent::Focused(true)),
        Input::Window(window::Event::Unfocused) => about_window(WindowEvent::Focused(false)),
        Input::Window(window::Event::CloseRequested) => about_window(WindowEvent::CloseRequested),
        Input::Window(window::Event::FileHovered(_)) => {
            Some(Message::Files(files::Action::Hover(true)))
        }
        Input::Window(window::Event::FilesHoveredLeft) => {
            Some(Message::Files(files::Action::Hover(false)))
        }
        Input::Window(window::Event::FileDropped(path)) => {
            Some(Message::Files(files::Action::Drop(path)))
        }
        Input::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            text,
            ..
        }) if status == event::Status::Ignored => {
            let key = meant(&key, &modified_key);
            let shortcut = shortcut(key, key.to_latin(physical_key), modifiers);
            let shortcut = shortcut.map(|shortcut| Message::Shortcut(window, shortcut));
            shortcut.or_else(|| {
                // Right Alt arrives as Control and Alt and does produce text.
                let writes = !modifiers.command() || modifiers.alt();
                let text = text.filter(|text| writes && !text.chars().any(char::is_control))?;
                Some(Message::Typed(window, text.into()))
            })
        }
        _ => None,
    }
}

/// Takes the keyboard away from all fields.
fn release_focus() -> Task<Message> {
    operation::focus(Id::new("nothing"))
}

fn shortcut(key: &Key, latin: Option<char>, modifiers: Modifiers) -> Option<Shortcut> {
    match key {
        Key::Named(Named::Escape) => return Some(Shortcut::Escape),
        Key::Named(arrow @ (Named::ArrowLeft | Named::ArrowRight)) if modifiers.is_empty() => {
            let to_the_right = *arrow == Named::ArrowRight;
            return Some(Shortcut::Turn { to_the_right });
        }
        Key::Named(Named::ArrowDown) if modifiers.alt() => {
            return Some(Shortcut::Neighbour { below: true });
        }
        Key::Named(Named::ArrowUp) if modifiers.alt() => {
            return Some(Shortcut::Neighbour { below: false });
        }
        _ => {}
    }
    if !modifiers.command() {
        return None;
    }
    match latin? {
        'k' | 'f' => Some(Shortcut::Search),
        ',' => Some(Shortcut::Settings),
        '+' | '=' => Some(Shortcut::Larger),
        '-' => Some(Shortcut::Smaller),
        '0' => Some(Shortcut::NormalSize),
        'e' | 'E' if modifiers.shift() => Some(Shortcut::Enlarge),
        // Windows has Alt+F4 instead.
        'q' if !cfg!(windows) => Some(Shortcut::Quit),
        _ => None,
    }
}

/// Writes a picture in the simplest format there is.
fn save_picture(path: &std::path::Path, picture: &Screenshot) -> std::io::Result<()> {
    let mut content =
        format!("P6 {} {} 255\n", picture.size.width, picture.size.height).into_bytes();
    let (pixels, _) = picture.rgba.as_chunks::<4>();
    content.extend(pixels.iter().flat_map(|pixel| &pixel[..3]));
    std::fs::write(path, content)
}

#[cfg(test)]
mod tests {
    use iced::keyboard::Location;
    use iced::keyboard::key::{Code, Physical};

    use super::*;

    /// What comes of a key of the number pad.
    fn number_pad(arrow: Named, digit: &str, code: Code, is_locked: bool) -> Option<Message> {
        let key = Key::Named(arrow);
        let digit = is_locked.then_some(digit);
        let input = Input::Keyboard(keyboard::Event::KeyPressed {
            modified_key: digit.map_or_else(|| key.clone(), |digit| Key::Character(digit.into())),
            key,
            physical_key: Physical::Code(code),
            location: Location::Numpad,
            modifiers: Modifiers::empty(),
            text: digit.map(Into::into),
            repeat: false,
        });
        listen(input, event::Status::Ignored, window::Id::unique())
    }

    #[test]
    fn the_number_pad_writes_numbers() {
        let four = |is_locked| number_pad(Named::ArrowLeft, "4", Code::Numpad4, is_locked);
        let typed = four(true);
        assert!(
            matches!(&typed, Some(Message::Typed(_, text)) if text == "4"),
            "{typed:?}"
        );
        let turned = four(false);
        assert!(
            matches!(
                turned,
                Some(Message::Shortcut(
                    _,
                    Shortcut::Turn {
                        to_the_right: false
                    }
                ))
            ),
            "{turned:?}"
        );
    }

    #[test]
    fn only_marks_are_ticked() {
        let text = "- [ ] مرحبا\n- [x] b";
        assert_eq!(tick(text, 3, true).as_deref(), Some("- [x] مرحبا\n- [x] b"));
        let second = text.rfind('x').unwrap();
        assert_eq!(
            tick(text, second, false).as_deref(),
            Some("- [ ] مرحبا\n- [ ] b")
        );
        // The message has changed in the meantime.
        for at in [0, 4, 7, 100] {
            assert_eq!(tick(text, at, true), None, "{at}");
        }
    }
}
