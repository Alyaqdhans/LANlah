//! What is on screen.
//!
//! Every function in here turns a part of the [`App`] into widgets. Nothing in
//! here changes anything.

mod bridge;
mod changes;
mod connections;
mod conversation;
mod cutting;
mod desktop;
mod details;
mod dialogs;
mod drawn;
mod file;
mod filing;
mod film;
mod home;
mod inside;
mod keeping;
mod keys;
mod market;
mod menus;
mod origin;
mod passing;
mod picture;
mod plugins;
mod post;
mod proposal;
mod rights;
mod settings;
mod show;
mod showing;
mod sidebar;
mod slow;
mod sound;
mod spread;
mod text;
mod voice;
mod watchers;
mod welcome;

pub(crate) use post::describe;
pub(crate) use voice::line_width;

use iced::widget::{Column, Space, Stack, container, keyed, mouse_area, opaque};
use iced::{Color, Fill, window};
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::{Conversation, Kind, NetworkKind, Person};

use crate::app::chat::{Chat, Post, gist};
use crate::app::show::Screened;
use crate::app::{App, FieldName, Menu, Message, Talk, Toast, Tone};
use crate::ui::beads::{Beads, REACH};
use crate::ui::controls::{Side, explained, tip};
use crate::ui::easel::Easel;
use crate::ui::field::Field;
use crate::ui::floating::Place;
use crate::ui::ghosts::Ghosts;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list;
use crate::ui::note::Note;
use crate::ui::opening::Thread;
use crate::ui::scene::{Act, Scene};
use crate::ui::steer::Steer;
use crate::ui::switchboard::{Connection, Contact, EDGE, FOOT, LIST, Socket, Switchboard, WAITING};
use crate::ui::theme::{DISPLAY, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::twin::Twin;
use crate::ui::wire::WIDTH;
use crate::ui::{Element, Ui, icons};

/// Below this width, the list and the page take turns.
const NARROW: f32 = 680.0;
/// A page that is narrower has less next to each other.
const TIGHT: f32 = 560.0;
/// Height of the row of the conversation that is open.
const HEAD: f32 = 84.0;
/// Size of a button that has a menu. Its icon has the same room on all sides.
const SWITCH: f32 = 32.0;
/// Width of the column letters stand in.
const COLUMN: f32 = 44.0;
/// Distance between the line and the text on the page.
const INDENT: f32 = 36.0;

/// Everything in a window.
pub(crate) fn root(app: &App, window: window::Id) -> Element<'_, Message> {
    let content = if window == app.window {
        everything(app)
    } else {
        // It is closed in a moment if there is nothing to be seen any more.
        let own = app.show.own_window(window);
        let content = own.and_then(|own| match own.sight {
            Screened::Show(peer) => show::own_window(app, own, peer),
            Screened::Film => film::own_window(app, own),
        });
        content.unwrap_or_else(|| Space::new().into())
    };
    let is_catching = app.keys.catching.is_some();
    let content: Element<'_, Message> = Steer::new(&app.ui, content).rests(is_catching).into();
    #[cfg(feature = "remote")]
    crate::remote::note_language(app.ui.lang);
    #[cfg(feature = "remote")]
    let content = Element::new(crate::remote::Puppet::new(
        content,
        window,
        window == app.window,
    ));
    Easel::new(content, window == app.window).into()
}

/// Everything in the main window.
fn everything(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let main = if app.is_new() {
        welcome::view(app)
    } else {
        main(app)
    };
    // Each of them has its own place, also while it is not there. So none of them begins anew
    // when another one comes or goes.
    let viewed = app.viewed();
    let calls = (!app.voice.voices.calls.is_empty()).then(|| voice::calls(app));
    let inside = app.inside.as_ref();
    let menu = app.menu.as_ref();
    let filled = app.show.filled.and_then(|sight| match sight {
        Screened::Show(peer) => show::filled_screen(app, peer),
        Screened::Film => film::filled_screen(app),
    });
    let layers = if let Some(cinema) = filled {
        vec![Some(cinema), Some(toasts(app))]
    } else {
        vec![
            Some(main),
            viewed.map(|shown| opaque(picture::viewer(app, &shown))),
            app.cutting
                .as_ref()
                .map(|cutting| opaque(cutting::page(app, cutting))),
            app.form.as_ref().map(|form| settings::view(app, form)),
            inside.and_then(|inside| inside::view(app, inside)),
            app.rights.as_ref().and_then(|page| rights::view(app, page)),
            calls,
            // Whatever has just gone lies below what has come instead.
            Some(Ghosts.into()),
            app.dialog.as_ref().map(|dialog| dialogs::view(app, dialog)),
            menu.map(|(menu, place)| menus::view(app, menu, *place)),
            Some(toasts(app)),
        ]
    };
    let layers = layers
        .into_iter()
        .map(|layer| layer.unwrap_or_else(|| Space::new().into()));

    let colors = ui.colors;
    container(Stack::with_children(layers))
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(colors.sheet.into()),
            text_color: Some(colors.ink),
            ..container::Style::default()
        })
        .into()
}

fn is_narrow(app: &App) -> bool {
    app.width() < NARROW
}

/// How wide the page is, which may have the list next to it.
fn page_width(app: &App) -> f32 {
    app.width() - if is_narrow(app) { 0.0 } else { LIST }
}

/// Whether two things that belong together do not fit next to each other on the page.
fn is_tight(app: &App) -> bool {
    page_width(app) < TIGHT
}

fn main(app: &App) -> Element<'_, Message> {
    let socket = Socket::default();
    let sides = sides(app, socket.clone());
    let waiting = app.current().map(|chat| waiting(app, chat));
    let beads = beads(app, &waiting.unwrap_or_default());
    // It is always there, so that nothing below starts anew when the first one comes.
    Stack::with_children([sides, Beads::new(&app.ui, beads, socket).into()]).into()
}

/// The list, and what was picked there.
fn sides(app: &App, socket: Socket) -> Element<'_, Message> {
    let ui = &app.ui;
    if is_narrow(app) {
        let Some(chat) = app.current() else {
            let line = Thread::passing(ui.colors.line, ui.rtl());
            return Stack::with_children([sidebar::view(app, socket), line.into()]).into();
        };
        socket.set(Contact::Title(HEAD));
        let page = conversation::with_title(app, chat, socket.clone());
        let page = Scene::new(Act::Chat, page, socket.clone());
        let switchboard = Switchboard::new(ui, None, page.into(), socket);
        return switchboard.connection(connection(app, chat)).into();
    }
    let list = sidebar::view(app, socket.clone());
    let Some(chat) = app.current() else {
        let page = Scene::new(Act::Home, home::view(app, &socket), socket.clone());
        return Switchboard::new(ui, Some(list), page.into(), socket).into();
    };
    let page = conversation::page(app, chat, socket.clone());
    let page = Scene::new(Act::Chat, page, socket.clone());
    Switchboard::new(ui, Some(list), page.into(), socket)
        .connection(connection(app, chat))
        .into()
}

/// Whether anybody hears what the user writes.
fn connection(app: &App, chat: &Chat) -> Connection {
    let mut others = chat.info.members.iter().filter(|peer| **peer != app.me);
    let is_somebody_there = others.any(|peer| app.availability_of(*peer).is_some());
    // Whoever hands something over does not have to say that they are there.
    let arrived = chat.catching_up.as_ref();
    let arrived = arrived.map(|progress| progress.done as f32 / progress.total.max(1) as f32);
    let is_cut = arrived.is_none() && (!is_somebody_there || !chat.info.joined);
    Connection {
        key: list::key(chat.info.id.as_bytes()),
        arrived,
        is_cut,
        waiting: if is_cut { waiting(app, chat).len() } else { 0 },
        sent: app.sent,
    }
}

/// What the user has written since anybody else was there, beginning with the oldest.
fn waiting<'a>(app: &App, chat: &'a Chat) -> Vec<&'a Post> {
    let others = chat.info.members.iter().filter(|peer| **peer != app.me);
    let last_heard = others
        .filter_map(|peer| app.people.get(peer))
        .map(|person| person.last_seen)
        .max()
        .unwrap_or_default();
    let unheard = |post: &&Post| {
        post.entry.author == app.me && post.text().is_some() && post.entry.time > last_heard
    };
    let mut waiting: Vec<_> = chat.posts.iter().rev().take(20).filter(unheard).collect();
    waiting.reverse();
    waiting
}

/// Says what waits on the line, and leads to it in the conversation.
fn beads<'a>(app: &'a App, waiting: &[&'a Post]) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    // It stands on the side of the page, where there is always room.
    let side = if ui.rtl() { Side::Left } else { Side::Right };
    let bead = |(index, post): (usize, &&'a Post)| {
        // The last one stands for all that have no place anymore.
        let rest = waiting.len() - index;
        let text = if index + 1 == WAITING && rest > 1 {
            Counted::Messages.say(ui.lang, rest)
        } else {
            let files = post.attachments().iter().map(|file| file.name.clone());
            let files: Vec<_> = files.collect();
            gist(ui.lang, post.text().unwrap_or_default(), &files)
        };
        let small = |text: String| Line::new(text).size(size::SMALL).soft();
        let words = Column::with_children([
            Line::new(text).size(size::SMALL).font(MEDIUM).into(),
            small(post::whole_time(ui, &post.at)).into(),
            small(ui.say(Phrase::WillBeDelivered).to_owned()).into(),
        ]);
        let words = words.spacing(1.0).align_x(ui.start());
        let area = mouse_area(Space::new().width(REACH).height(REACH))
            .on_press(Message::Talk(Talk::GoTo(post.entry.id, post.entry.place)));
        explained(ui, area, container(words).max_width(300.0), side)
    };
    waiting.iter().take(WAITING).enumerate().map(bead).collect()
}

/// What has just happened stands below the line for a while, where nothing else is. Whatever is
/// there otherwise makes room for it.
fn news_below(app: &App) -> Option<&Toast> {
    let is_covered = app.is_new() || app.is_behind() || app.show.filled.is_some();
    app.toasts.last().filter(|_| !is_covered)
}

/// The icon and the colour of a note.
const fn tone(ui: &Ui, toast: &Toast) -> (Icon, Color) {
    match toast.tone {
        Tone::Good => (icons::CIRCLE_CHECK, ui.colors.good),
        Tone::Bad => (icons::CIRCLE_ALERT, ui.colors.bad),
    }
}

/// What a press on a note does.
const fn follow(toast: &Toast) -> Message {
    if toast.target.is_some() {
        Message::FollowToast(toast.id)
    } else {
        Message::DismissToast(toast.id)
    }
}

/// A note as a row, for a place that has nothing else in it. Its icon stands in the middle of a
/// column, with so much room before and behind it.
fn news_row<'a>(ui: &Ui, toast: &'a Toast, [edge, column, room]: [f32; 3]) -> Tile<'a, Message> {
    let (icon, color) = tone(ui, toast);
    // Some of them need two rows in a small window.
    let text = ui.paragraph(&*toast.text, size::SMALL, ui.colors.ink);
    let icon = container(icon.view(17.0, color)).center_x(column);
    let content = ui.row([icon.into(), text.font(MEDIUM).into()]);
    Tile::new(content.spacing(room), Look::row(&ui.colors))
        .height(FOOT - WIDTH / 2.0)
        .padding([0.0, edge])
        .on_press(follow(toast))
}

/// The same in a small window without a conversation. There, the list makes room for it above the
/// user, who would be covered otherwise.
fn news_in_list(app: &App) -> Option<Element<'_, Message>> {
    let toast = news_below(app).filter(|_| is_narrow(app) && app.current().is_none())?;
    // Its words begin where all names do.
    let row = news_row(&app.ui, toast, [18.0, COLUMN, 14.0]);
    let row = container(row.width(Fill));
    Some(row.align_x(app.ui.start()).into())
}

/// Short notes about what has just happened.
fn toasts(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    if let Some(toast) = news_below(app) {
        let is_home = app.current().is_none();
        if is_home && is_narrow(app) {
            return Space::new().into();
        }
        let note = Note::hanging(news_row(ui, toast, [12.0, 17.0, 9.0]).centered());
        // Below a conversation there is room for it. At home, it lies on the names of others.
        let note = if is_home {
            note.veiled(colors.sheet, ui.rtl())
        } else {
            note
        };
        let note = keyed::Column::with_children([(toast.id, note.into())]);
        let list = app.width() - page_width(app);
        let end = conversation::room_for_way_down(app) + EDGE;
        return container(note)
            .width(Fill)
            .height(Fill)
            .align_x(ui.start())
            .align_y(iced::Bottom)
            .padding(ui.pad(0.0, end, 0.0, list + INDENT - 12.0))
            .into();
    }
    // Where there is no such place, they have a line of their own at the end.
    let toasts = app.toasts.iter().map(|toast| {
        let (icon, color) = tone(ui, toast);
        let content = ui
            .row([
                icon.view(19.0, color).into(),
                Line::new(&*toast.text).font(MEDIUM).into(),
            ])
            .spacing(12.0);
        let tile = Tile::new(content, Look::row(colors))
            .padding([12.0, 18.0])
            .on_press(follow(toast));
        let note = Note::new(tile, colors.raised, color, ui.rtl());
        (toast.id, note.into())
    });
    let toasts = keyed::Column::with_children(toasts)
        .spacing(8.0)
        .align_items(ui.end().into());
    container(toasts)
        .width(Fill)
        .height(Fill)
        .align_x(ui.end())
        .align_y(iced::Bottom)
        .padding(ui.pad(20.0, 28.0, FOOT + 72.0, 20.0))
        .into()
}

/// A text field with what all of them have in common. Without a draft there is
/// nothing to edit and nothing is shown.
fn field(app: &App, name: FieldName) -> Option<Field<'_, Message>> {
    let field = Field::new(app.draft(name)?, app.ui.rtl(), app.ui.field())
        .id(name.id())
        .on_edit(Message::Edited(name))
        .on_submit(Message::Submitted(name))
        .on_menu(move |at| Message::OpenMenu(Menu::Field(name), Place::At(at)));
    Some(field)
}

/// The name of an availability.
const fn availability_phrase(availability: Option<Availability>) -> Phrase {
    match availability {
        Some(Availability::Online) => Phrase::Online,
        Some(Availability::Idle) => Phrase::Idle,
        Some(Availability::Busy) => Phrase::Busy,
        Some(Availability::Hidden) => Phrase::Hidden,
        None => Phrase::Offline,
    }
}

/// Whether somebody can be reached, or when that was last the case.
fn availability_text(ui: &Ui, person: Option<&Person>) -> String {
    let availability = person.and_then(Person::availability);
    match person {
        Some(person) if availability.is_none() && person.last_seen.as_millis() > 0 => {
            format!(
                "{} {}",
                ui.say(Phrase::LastSeen),
                i18n::ago(ui.lang, person.last_seen, ui.time.now())
            )
        }
        _ => ui.say(availability_phrase(availability)).to_owned(),
    }
}

/// What a kind of network is called.
fn network_label(ui: &Ui, kind: NetworkKind) -> &'static str {
    match kind {
        NetworkKind::Loopback => ui.say(Phrase::KindLoopback),
        NetworkKind::Local => ui.say(Phrase::KindLocal),
        NetworkKind::Tailscale => "Tailscale",
        NetworkKind::NetBird => "NetBird",
        NetworkKind::ZeroTier => "ZeroTier",
        NetworkKind::Tunnel => ui.say(Phrase::KindTunnel),
        NetworkKind::Radmin => "Radmin VPN",
        NetworkKind::Hamachi => "Hamachi",
        NetworkKind::Virtual => ui.say(Phrase::KindVirtual),
        // Whoever that is stands next to it.
        NetworkKind::Detour => "",
    }
}

/// Something that can be done. If it turns something on and off, the icon shows how that is now,
/// and the words say what a press does.
struct Deed {
    icon: Icon,
    phrase: Phrase,
    message: Message,
    /// Whether it destroys something.
    is_bad: bool,
    /// Whether it is about something that the user has marked.
    is_marked: bool,
}

impl Deed {
    const fn new(icon: Icon, phrase: Phrase, message: Message) -> Self {
        Self {
            icon,
            phrase,
            message,
            is_bad: false,
            is_marked: false,
        }
    }

    /// The same for something that is marked right now, such as a favourite.
    const fn marked(mut self, is_marked: bool) -> Self {
        self.is_marked = is_marked;
        self
    }

    const fn bad(icon: Icon, phrase: Phrase, message: Message) -> Self {
        Self {
            icon,
            phrase,
            message,
            is_bad: true,
            is_marked: false,
        }
    }

    /// As a row of a menu.
    fn in_menu<'a>(self, ui: &Ui) -> Element<'a, Message> {
        let (mark, text) = self.colors(ui);
        let icon = self.icon.view(18.0, mark);
        entry(ui, icon, ui.say(self.phrase), text)
            .on_press(self.message)
            .into()
    }

    /// As a row of the list, where the icon takes the place of a letter.
    fn in_list<'a>(self, ui: &Ui) -> Element<'a, Message> {
        let (mark, text) = self.colors(ui);
        listed(ui, self.icon, ui.say(self.phrase), mark, text)
            .on_press(self.message)
            .into()
    }

    fn colors(&self, ui: &Ui) -> (Color, Color) {
        if self.is_bad {
            (ui.colors.bad, ui.colors.bad)
        } else {
            let mark = self.is_marked.then_some(ui.colors.alert);
            let mark = mark.or_else(|| ui.colors.ending(self.icon));
            (mark.unwrap_or(ui.colors.muted), ui.colors.ink)
        }
    }
}

/// A row of a menu with something in front of its label.
fn entry<'a>(
    ui: &Ui,
    front: impl Into<Element<'a, Message>>,
    label: &str,
    color: Color,
) -> Tile<'a, Message> {
    let label = Line::new(label).color(color).fill(ui.start());
    let front = container(front).center_x(22.0);
    let row = ui.row([front.into(), label.into()]).spacing(12.0);
    Tile::new(row, Look::row(&ui.colors))
        .height(38.0)
        .padding([0.0, 18.0])
        .width(Fill)
}

/// A button that has a menu as well. A right-click opens it, and so does the small arrow next to the
/// button, or nobody would know that it is there.
fn with_menu<'a>(
    app: &App,
    (icon, color): (Icon, Color),
    hint: Phrase,
    press: Message,
    menu: Menu,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let is_open = is_menu(app, &menu);
    // Both stand on one surface, so the one under the pointer has to be brighter than that.
    let look = |text| Look {
        hovered: Some(colors.hover),
        pressed: Some(colors.pressed),
        text: Some(text),
        text_hovered: None,
        ..Look::default()
    };
    let clicked = menu.clone();
    let button = Tile::new(icon.inherit(19.0), look(color))
        .width(SWITCH)
        .height(SWITCH)
        .centered()
        .on_press(press)
        .on_menu(move |at| Message::OpenMenu(clicked.clone(), Place::At(at)));
    let clicked = menu.clone();
    let arrow = Tile::new(unfolds(is_open).inherit(13.0), look(colors.muted))
        .width(SWITCH / 2.0)
        .height(SWITCH)
        .centered()
        .selected(is_open)
        .on_press_at(move |area| Message::OpenMenu(menu.clone(), Place::Beside(area)))
        .on_menu(move |at| Message::OpenMenu(clicked.clone(), Place::At(at)));
    let both = ui.row([
        tip(ui, button, ui.say(hint), Side::Top),
        tip(ui, arrow, ui.say(Phrase::Options), Side::Top),
    ]);
    Twin::new(both, colors.hover).lit(is_open).into()
}

/// Whether a menu is open.
fn is_menu(app: &App, menu: &Menu) -> bool {
    app.menu.as_ref().is_some_and(|(open, _)| open == menu)
}

/// The arrow of something that unfolds, such as a menu. It says how that is, and not what a press
/// would do.
const fn unfolds(is_open: bool) -> Icon {
    if is_open {
        icons::CHEVRON_UP
    } else {
        icons::CHEVRON_DOWN
    }
}

/// A row of the list with an icon in the column of the letters.
fn listed<'a>(ui: &Ui, icon: Icon, label: &str, mark: Color, text: Color) -> Tile<'a, Message> {
    let label = Line::new(label).color(text).fill(ui.start());
    let icon = container(icon.view(18.0, mark)).center_x(COLUMN);
    let row = ui.row([icon.into(), label.into()]).spacing(14.0);
    Tile::new(row, Look::row(&ui.colors))
        .height(38.0)
        .padding([0.0, 18.0])
        .width(Fill)
}

/// The colour that somebody has chosen for their line. Whoever has never said which one it is has
/// that of the text.
fn color_of(app: &App, peer: PeerId) -> Color {
    let colors = &app.ui.colors;
    if peer == app.me {
        return colors.line;
    }
    let wire = app.people.get(&peer).and_then(|person| person.wire);
    wire.map_or(colors.ink, |wire| colors.letter(wire))
}

/// Somebody's letter. If somebody else in the conversation has the same one, there is a mark next to
/// it. Without a conversation, that is only so for people who are called the same.
fn plain_letter(
    app: &App,
    place: impl Into<Option<ConversationId>>,
    peer: PeerId,
    size: f32,
) -> Letter {
    let mark = app.mark(place, peer).map(|mark| mark.sign());
    Letter::person(&app.ui, &app.name(peer), size).mark(mark)
}

/// The same in the colour of their line, so that one finds them before reading anything.
fn letter_of(
    app: &App,
    place: impl Into<Option<ConversationId>>,
    peer: PeerId,
    size: f32,
) -> Letter {
    plain_letter(app, place, peer, size).color(color_of(app, peer))
}

/// The same for a letter that can be pressed, and what it looks like then.
fn live_letter(
    app: &App,
    place: impl Into<Option<ConversationId>>,
    peer: PeerId,
    size: f32,
) -> (Letter, Look) {
    let color = color_of(app, peer);
    let letter = plain_letter(app, place, peer, size).around(color);
    (letter, Look::letter(&app.ui.colors, color))
}

/// Somebody's letter. On the line if they are around.
fn standing(
    app: &App,
    place: impl Into<Option<ConversationId>>,
    peer: PeerId,
    size: f32,
) -> Letter {
    let letter = letter_of(app, place, peer, size);
    letter.standing(&app.ui, app.availability_of(peer))
}

/// The letter of a conversation, or its emblem.
fn conversation_letter(app: &App, conversation: &Conversation, size: f32) -> Letter {
    match &conversation.kind {
        Kind::Direct(peer) => standing(app, None, *peer, size),
        Kind::Group { emblem, .. } => Letter::group(&app.ui, emblem, size).level(),
    }
}

/// Says that there is nothing to see, and what to do about it.
fn nothing<'a>(ui: &Ui, title: Phrase, hint: Option<Phrase>) -> Element<'a, Message> {
    let colors = &ui.colors;
    let title = Line::new(ui.say(title))
        .size(size::LOUD)
        .font(DISPLAY)
        .color(colors.muted)
        .fill(ui.start());
    let mut content = Column::new().push(title).spacing(4.0);
    if let Some(hint) = hint {
        content = content.push(ui.hint(hint));
    }
    container(content).padding([16.0, 20.0]).into()
}
