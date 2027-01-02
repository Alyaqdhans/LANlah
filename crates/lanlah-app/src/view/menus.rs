//! Menus that open next to what they are about.

use emojis::{Emoji, Group};
use iced::widget::{Column, Space, container};
use iced::{Fill, Shrink};
use jiff::ZonedDateTime;
use lanlah_engine::settings::Backend;
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::order::{Right, Rights};
use lanlah_engine::{Content, Interest, Kind, Person, Side as End};
use lanlah_plugins::manifest::Where;
use lanlah_plugins::types::Spot;

use super::{
    Deed, availability_phrase, availability_text, connections, details, entry, field, file, filing,
    inside, keeping, letter_of, nothing, origin, plugins, proposal, rights, show, showing, slow,
    sound, standing, watchers,
};
use crate::app::chat::{Chat, Post};
use crate::app::dialog::{self, Dialog};
use crate::app::preferences::{self, Change, Page};
use crate::app::{App, Editing, EmojiFor, FieldName, Menu, Message, Talk, cutting, files};
use crate::ui::choices::Choices;
use crate::ui::controls::{SMALL, Side, icon_button, lined, tip};
use crate::ui::floating::{Floating, Place};
use crate::ui::format::Format;
use crate::ui::grid::Grid;
use crate::ui::i18n::{self, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::markup;
use crate::ui::slider::Slider;
use crate::ui::theme::{DISPLAY, EMBLEM, EMOJI, LOUD, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, fonts, icons};

/// Width of ordinary menus.
const WIDTH: f32 = 250.0;
/// The same for one with longer texts, and for one with choices next to each other.
const WISH: f32 = 290.0;
const SHARING: f32 = 330.0;
/// Reactions at the top of the menu of a message.
const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🔥"];
/// Emoji next to each other.
const COLUMNS: usize = 8;
/// Room for one emoji.
const CELL: f32 = 42.0;

type Items<'a> = Vec<Element<'a, Message>>;

/// What stands in a menu.
fn items<'a>(app: &'a App, menu: &'a Menu) -> Items<'a> {
    let ui = &app.ui;
    match menu {
        Menu::Message(id) => message(app, *id),
        Menu::Person(peer) => person(app, *peer),
        Menu::Conversation(id) => conversation(app, *id),
        Menu::New => vec![
            Deed::new(
                icons::USERS,
                Phrase::NewGroup,
                Message::Dialog(dialog::Action::NewGroup),
            )
            .in_menu(ui),
            Deed::new(
                icons::USER_PLUS,
                Phrase::AddByAddress,
                Message::Dialog(dialog::Action::AddAddress),
            )
            .in_menu(ui),
        ],
        Menu::Availability => availability(app),
        Menu::Field(name) => editing(app, *name),
        Menu::Link(link) => vec![
            Deed::new(
                icons::EXTERNAL_LINK,
                Phrase::OpenLink,
                Message::OpenLink(link.clone()),
            )
            .in_menu(ui),
            Deed::new(icons::COPY, Phrase::CopyLink, Message::Copy(link.clone())).in_menu(ui),
        ],
        Menu::Emoji(purpose) => vec![emoji(app, *purpose)],
        Menu::Table => {
            let table = |columns, rows| Message::Talk(Talk::Format(Format::Table(columns, rows)));
            vec![container(Grid::new(ui, table)).padding([6.0, 18.0]).into()]
        }
        Menu::Attach => attach(app),
        Menu::File(of) => file::deeds(app, *of),
        Menu::Inside(place) => inside::deeds(app, *place),
        Menu::Pinned => vec![pinned(app)],
        Menu::Versions(message) => vec![keeping::versions(app, *message)],
        Menu::Origin(message) => vec![origin::page(app, *message)],
        Menu::Givers(conversation) => vec![origin::givers(app, *conversation)],
        Menu::Votes(proposal) => vec![proposal::votes(app, *proposal)],
        Menu::Chain(conversation) => vec![keeping::chain(app, *conversation)],
        Menu::Keep(conversation) => keeping::times(app, *conversation),
        Menu::KeepAll => keeping::first_times(app),
        Menu::Slow(conversation) => slow::menu(app, *conversation),
        Menu::Interest(conversation) => interest(app, *conversation),
        Menu::Files(conversation) => filing::menu(app, *conversation),
        Menu::Backend => backends(app),
        Menu::Connections => vec![connections::all(app)],
        Menu::Connection(peer) => vec![connections::one(app, *peer)],
        Menu::Show(peer) => vec![show::details(app, *peer)],
        Menu::Watchers(owner) => vec![watchers::view(app, *owner)],
        Menu::Sharing => sharing(app),
        Menu::Microphone => sound::menu(app, End::Microphone),
        Menu::Speakers => sound::menu(app, End::Speakers),
        Menu::Noise => sound::noise(app),
        Menu::Role(group, peer) => rights::roles(app, *group, *peer),
        Menu::Wish(group) => rights::wishes(app, *group),
        Menu::Hands(group) => vec![rights::hands(app, *group)],
        Menu::Extent(plugin, need) => plugins::extents(app, plugin, *need),
        Menu::Panel(plugin, name) => vec![plugins::panel(app, plugin, name)],
    }
}

pub(super) fn view<'a>(app: &'a App, menu: &'a Menu, place: Place) -> Element<'a, Message> {
    let ui = &app.ui;
    let width = match menu {
        Menu::Emoji(_)
        | Menu::Table
        | Menu::Pinned
        | Menu::Versions(_)
        | Menu::Origin(_)
        | Menu::Givers(_)
        | Menu::Votes(_)
        | Menu::Chain(_)
        | Menu::Connections
        | Menu::Connection(_)
        | Menu::Show(_)
        | Menu::Watchers(_)
        | Menu::Hands(_) => None,
        Menu::Wish(_) => Some(WISH),
        Menu::Panel(..) => Some(plugins::PANEL.min(app.width() - 40.0)),
        Menu::Sharing | Menu::Microphone | Menu::Speakers | Menu::Noise => {
            Some(SHARING.min(app.width() - 40.0))
        }
        _ => Some(WIDTH),
    };
    let padding = iced::Padding::ZERO.top(8.0).bottom(14.0);
    let content = Column::with_children(items(app, menu));
    let content: Element<'a, Message> = if let Some(width) = width {
        // There may be more to do than a small window has room for.
        let page = container(content.width(Fill)).padding(padding);
        let scope = list::key_of(format!("{menu:?}"));
        let list = List::page(ui, scope, page).on(ui.colors.raised).shrink();
        container(list).width(width).into()
    } else {
        container(content.width(Shrink)).padding(padding).into()
    };
    // Most of the time, attaching is about files.
    let files = Message::Files(files::Action::Search { folder: false });
    let again = match menu {
        Menu::Attach => Some(files),
        // The own letter among those who talk leads to what can be shared.
        Menu::Person(peer) if *peer == app.me => {
            let place = app.voice.place();
            let may = place.is_some_and(|place| app.may(place, app.me, Right::Show));
            may.then_some(Message::Show(crate::app::show::Action::Choose))
        }
        _ => None,
    };
    Floating::new(content, place, ui.rtl(), &ui.colors)
        .key(format!("{menu:?}"))
        .on_again(again)
        .on_dismiss(Message::CloseMenu)
        .into()
}

/// How good it is what the user shows, and what can be done about it. All of that works at once.
fn sharing(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let inset = |content| {
        container(content)
            .padding(ui.pad(0.0, 18.0, 4.0, 18.0))
            .into()
    };
    let choices = showing::choices(app).into_iter();
    let mut items: Items<'_> = choices
        .flat_map(|(phrase, control)| [title(ui, phrase), inset(control)])
        .collect();
    items.push(inset(showing::sound(app)));
    items.push(space());
    let place = app.menu.as_ref();
    let place = place.map_or(Place::Pointer, |(_, place)| *place);
    let choose = Message::Show(crate::app::show::Action::Choose);
    if app.show.shows.own.is_some() {
        let details = Message::OpenMenu(Menu::Show(app.me), place);
        items.push(Deed::new(icons::SCREEN_SHARE, Phrase::ShareAnother, choose).in_menu(ui));
        items.push(Deed::new(icons::GAUGE, Phrase::ShowDetails, details).in_menu(ui));
    } else {
        items.push(Deed::new(icons::SCREEN_SHARE, Phrase::ShowSomething, choose).in_menu(ui));
    }
    let all = Message::Preferences(preferences::Action::Open(Page::Show));
    items.push(Deed::new(icons::SETTINGS, Phrase::MoreSettings, all).in_menu(ui));
    if app.show.shows.own.is_some() {
        let end = Message::Show(crate::app::show::Action::End);
        items.push(Deed::bad(icons::SCREEN_SHARE_OFF, Phrase::StopShowing, end).in_menu(ui));
    }
    items
}

/// What can be sent along with a message.
fn attach(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let look = |folder| Message::Files(files::Action::Search { folder });
    let part = Message::Cut(cutting::Action::Search);
    let mut items = vec![
        Deed::new(icons::FILES, Phrase::AttachFiles, look(false)).in_menu(ui),
        Deed::new(icons::FOLDER, Phrase::AttachFolder, look(true)).in_menu(ui),
        Deed::new(icons::SCISSORS, Phrase::AttachPart, part).in_menu(ui),
    ];
    let spot = app.open.map(|open| Spot::Chat(open.to_string()));
    items.extend(added(app, Where::Writing, spot));
    items
}

/// What plugins have added to a menu, apart from everything else.
fn added<'a>(app: &App, at: Where, spot: Option<Spot>) -> Items<'a> {
    let buttons = app.plugins.buttons(at);
    let Some(spot) = spot.filter(|_| !buttons.is_empty()) else {
        return Vec::new();
    };
    let buttons = buttons.into_iter();
    let deeds = buttons.map(|(plugin, button)| plugins::deed(app, plugin, button, spot.clone()));
    [space()].into_iter().chain(deeds).collect()
}

/// Room between things that do not belong together.
pub(super) fn space<'a>() -> Element<'a, Message> {
    Space::new().height(10.0).into()
}

fn message(app: &App, id: OpId) -> Items<'_> {
    let ui = &app.ui;
    let Some((chat, post)) = app.current().and_then(|chat| Some((chat, chat.post(id)?))) else {
        return Vec::new();
    };
    let message = &post.entry;
    let is_mine = message.author == app.me;
    let group = chat.info.id;
    let may = |right| chat.info.joined && app.may(group, app.me, right);
    let may_delete = is_mine
        || may(Right::DeleteOthers)
            && app
                .charter(group)
                .is_some_and(|(charter, _)| charter.is_above(app.me, message.author));
    let talk = Message::Talk;

    let mut items = Vec::new();
    if may(Right::React) {
        let quick = REACTIONS.map(|emoji| {
            let mut reactions = message.reactions.iter();
            let is_chosen = reactions.any(|r| r.emoji == emoji && r.peers.contains(&app.me));
            let react = Talk::React(id, emoji.to_owned(), !is_chosen);
            cell(ui, emoji, 38.0, talk(react))
                .selected(is_chosen)
                .into()
        });
        items.push(ui.row(quick).padding([0.0, 11.0]).into());
        items.push(space());
    }
    if may(Right::Write) {
        let reply = if ui.rtl() {
            icons::UNDO_2
        } else {
            icons::REPLY
        };
        items.push(Deed::new(reply, Phrase::Reply, talk(Talk::Answer(id))).in_menu(ui));
        if is_mine && post.can_be_corrected() {
            let edit = Deed::new(icons::PENCIL, Phrase::Edit, talk(Talk::Correct(id)));
            items.push(edit.in_menu(ui));
        }
    }
    if may(Right::Pin) {
        let (icon, phrase) = if message.pinned {
            (icons::PIN_FILLED, Phrase::Unpin)
        } else {
            (icons::PIN, Phrase::Pin)
        };
        let pin = Deed::new(icon, phrase, talk(Talk::Pin(id, !message.pinned)));
        items.push(pin.marked(message.pinned).in_menu(ui));
    }
    let text = post.text().unwrap_or_default().to_owned();
    if !text.is_empty() {
        items.push(Deed::new(icons::COPY, Phrase::CopyText, Message::Copy(text)).in_menu(ui));
    }
    let place = app
        .menu
        .as_ref()
        .map_or(Place::Pointer, |(_, place)| *place);
    if matches!(message.content, Content::Message { edited: true, .. }) {
        let versions = Message::OpenMenu(Menu::Versions(id), place);
        let versions = Deed::new(icons::HISTORY, Phrase::EarlierVersions, versions);
        items.push(versions.in_menu(ui));
    }
    let origin = Message::OpenMenu(Menu::Origin(id), place);
    items.push(Deed::new(icons::INFO, Phrase::Details, origin).in_menu(ui));
    let spot = Spot::Message((group.to_string(), id.to_string()));
    items.extend(added(app, Where::Message, Some(spot)));
    if may_delete && chat.info.joined {
        let delete = Message::Delete(chat.info.id, id);
        let delete = Deed::bad(icons::TRASH_2, Phrase::Delete, delete);
        items.push(delete.in_menu(ui));
    }
    items
}

fn person(app: &App, peer: PeerId) -> Items<'_> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let person = app.people.get(&peer);
    let is_me = peer == app.me;
    let mut status = if is_me {
        ui.say(availability_phrase(Some(app.availability)))
            .to_owned()
    } else {
        availability_text(ui, person)
    };
    let group = app.current().filter(|chat| {
        let is_group = matches!(chat.info.kind, Kind::Group { .. });
        is_group && chat.info.joined && chat.info.members.contains(&peer)
    });
    if let Some(role) = group.and_then(|chat| app.special_role(chat, peer)) {
        status = i18n::in_order(ui.lang, &format!("{status} · {}", i18n::embed(&role)));
    }
    // Within a group, they have the same number for everybody.
    let place = group.map(|chat| chat.info.id);
    let texts = Column::new()
        .push(
            Line::new(app.name_in(place, peer))
                .size(size::LOUD)
                .font(LOUD)
                .fill(ui.start()),
        )
        .push(
            Line::new(status)
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        );
    let head = ui
        .row([standing(app, place, peer, 44.0).into(), texts.into()])
        .spacing(14.0)
        .padding([8.0, 18.0]);
    let mut items: Items<'_> = vec![head.into()];
    let about = if is_me {
        app.settings.profile.about.as_str()
    } else {
        person.map_or("", |person| &person.profile.about)
    };
    if !about.is_empty() {
        let text = ui.paragraph(about, size::SMALL, colors.muted);
        items.push(container(text).padding([2.0, 18.0]).into());
    }
    items.push(space());
    let shows = if is_me {
        app.show.shows.own.is_some()
    } else {
        app.show.of(peer).is_some() && app.voice.is_with(peer)
    };
    if shows {
        let place = app.menu.as_ref();
        let place = place.map_or(Place::Pointer, |(_, place)| *place);
        let numbers = Message::OpenMenu(Menu::Show(peer), place);
        items.push(Deed::new(icons::GAUGE, Phrase::ShowDetails, numbers).in_menu(ui));
    }
    if is_me {
        let open = Message::Preferences(preferences::Action::Open(Page::Profile));
        items.push(Deed::new(icons::PENCIL, Phrase::Edit, open).in_menu(ui));
        items.extend(group.into_iter().flat_map(|chat| in_group(app, chat, peer)));
        return items;
    }

    if let Some(person) = person
        && app.voice.is_with(peer)
    {
        items.extend(loudness(app, person));
        items.push(space());
    }
    let meet = Message::Meet(peer);
    items.push(Deed::new(icons::MESSAGE_CIRCLE, Phrase::SendMessage, meet).in_menu(ui));
    items.extend(connection(app, peer));
    if let Some(person) = person {
        let nickname = Message::Dialog(dialog::Action::Nickname(peer));
        items.push(Deed::new(icons::PENCIL, Phrase::Nickname, nickname).in_menu(ui));
        items.push(details::favorite(person).in_menu(ui));
    }
    let copy = Message::Copy(peer.to_string());
    items.push(Deed::new(icons::KEY_ROUND, Phrase::CopyId, copy).in_menu(ui));
    items.extend(group.into_iter().flat_map(|chat| in_group(app, chat, peer)));
    let open = app.open.map(|open| open.to_string());
    let spot = Spot::Person((peer.to_string(), open));
    items.extend(added(app, Where::Person, Some(spot)));
    items.push(space());
    if let Some(ask) = group.and_then(|chat| app.ask_to_remove(chat.info.id, peer)) {
        let remove = Deed::bad(icons::USER_MINUS, Phrase::RemoveFromGroup, ask);
        items.push(remove.in_menu(ui));
    }
    items.extend(details::remove(app, peer).map(|deed| deed.in_menu(ui)));
    items.push(details::block(app, peer).in_menu(ui));
    items
}

/// What the user can decide about somebody in the group that is open, or see about them.
fn in_group<'a>(app: &'a App, chat: &Chat, peer: PeerId) -> Items<'a> {
    use crate::app::rights::{About, Action};

    let ui = &app.ui;
    let group = chat.info.id;
    let mut items: Items<'a> = vec![space()];
    let hand = app.hands(group).into_iter().find(|(who, _)| *who == peer);
    let wants = hand.map_or(Rights::NONE, |(_, hand)| hand.wants);
    let mut voices = app.participants(group).into_iter();
    let is_there = voices.any(|one| one.peer == peer);
    let is_showing = app.show.shows.others.iter().any(|(who, _)| *who == peer);
    // Only what is possible right now and makes sense. Everything else is on the page.
    let live = [
        (
            Right::Speak,
            is_there,
            icons::MIC,
            Phrase::LetSpeak,
            icons::MIC_OFF,
            Phrase::StopSpeaking,
        ),
        (
            Right::Show,
            is_there && (is_showing || !app.may(group, peer, Right::Show)),
            icons::SCREEN_SHARE,
            Phrase::LetShow,
            icons::SCREEN_SHARE_OFF,
            Phrase::LetShowNothing,
        ),
        (
            Right::Hear,
            is_there && !app.may(group, peer, Right::Hear),
            icons::HEADPHONES,
            Phrase::LetHear,
            icons::HEADPHONE_OFF,
            Phrase::StopHearing,
        ),
    ];
    for (right, is_wanted, on, let_them, off, stop) in live {
        let Some((is_allowed, turn)) = app.turned(group, peer, right).filter(|_| is_wanted) else {
            continue;
        };
        let (icon, phrase) = if is_allowed {
            (on, stop)
        } else {
            (off, let_them)
        };
        let has_asked = wants.has(right);
        let color = if has_asked {
            ui.colors.line
        } else {
            ui.colors.muted
        };
        let icon = if has_asked { icons::HAND } else { icon };
        let item = entry(ui, icon.view(18.0, color), ui.say(phrase), ui.colors.ink);
        items.push(item.on_press(turn).into());
    }
    let rest = wants.without(Rights::of(&[Right::Speak, Right::Show, Right::Hear]));
    if !rest.is_empty() {
        let span = rights::span(rest);
        let allow = Message::Rights(Action::Let(group, peer, rest, Some(true), span));
        let icon = icons::HAND.view(18.0, ui.colors.line);
        let label = ui.say(rights::grant(rest));
        items.push(entry(ui, icon, label, ui.colors.ink).on_press(allow).into());
    }
    if rights::has_choice(app, group, peer) {
        let place = app
            .menu
            .as_ref()
            .map_or(Place::Pointer, |(_, place)| *place);
        let open = Message::OpenMenu(Menu::Role(group, peer), place);
        items.push(Deed::new(icons::USER_COG, Phrase::Role, open).in_menu(ui));
    }
    let open = Message::Rights(Action::Open(group, About::Person(peer)));
    items.push(Deed::new(icons::USER_LOCK, Phrase::RightsTitle, open).in_menu(ui));
    items
}

/// How long packets to somebody take. Leads to everything else about the connection.
fn connection(app: &App, peer: PeerId) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let time = connections::ping_of(app, peer)?;
    let time = Line::new(time).size(size::SMALL).color(ui.colors.muted);
    let label = Line::new(ui.say(Phrase::Connection)).fill(ui.start());
    let icon = container(icons::ACTIVITY.view(18.0, ui.colors.muted)).center_x(22.0);
    let row = ui
        .row([icon.into(), label.into(), time.into()])
        .spacing(12.0);
    let place = app
        .menu
        .as_ref()
        .map_or(Place::Pointer, |(_, place)| *place);
    let item = Tile::new(row, Look::row(&ui.colors))
        .height(38.0)
        .padding([0.0, 18.0])
        .width(Fill)
        .on_press(Message::OpenMenu(Menu::Connection(peer), place));
    Some(item.into())
}

/// What a slider below this changes, and how much of it there is, in percent.
pub(super) fn share<'a>(ui: &Ui, phrase: Phrase, percent: f32) -> Element<'a, Message> {
    let line = |text: String| Line::new(text).size(size::SMALL).color(ui.colors.muted);
    let name = line(ui.say(phrase).to_owned()).fill(ui.start());
    let value = line(i18n::isolate(&format!("{percent:.0} %")));
    ui.row([name.into(), value.into()]).into()
}

/// How loud somebody is for the user.
fn loudness<'a>(app: &'a App, person: &Person) -> Items<'a> {
    use crate::app::voice::Action;

    let ui = &app.ui;
    let peer = person.id;
    let preferences = &person.preferences;
    let title = |phrase, percent| share(ui, phrase, percent);
    let percent = (preferences.voice() * 100.0).round();
    let slider = Slider::new(ui, 0.0..=200.0, 5.0, percent, move |percent| {
        Message::Voice(Action::Volume(peer, percent as u16))
    })
    .usual(100.0)
    .width(Fill);
    let mut content = Column::new()
        .push(title(Phrase::VolumeOf, percent))
        .push(slider);
    if app.show.is_watched(peer)
        && let Some(percent) = show::loudness(app, peer)
    {
        let slider = show::volume(app, peer).map(|slider| slider.width(Fill));
        content = content
            .push(title(Phrase::VolumeOfShow, percent))
            .push(slider);
    }
    content = content.push(space());
    let (icon, phrase) = if preferences.muted {
        (icons::VOLUME_X, Phrase::HearSomebody)
    } else {
        (icons::VOLUME_2, Phrase::SilenceSomebody)
    };
    let silence = Message::Voice(Action::Silence(peer, !preferences.muted));
    vec![
        container(content).padding([2.0, 18.0]).into(),
        Deed::new(icon, phrase, silence).in_menu(ui),
    ]
}

fn conversation(app: &App, id: ConversationId) -> Items<'_> {
    let ui = &app.ui;
    let Some(chat) = app.chats.get(&id) else {
        return Vec::new();
    };
    let info = &chat.info;
    let mut items: Items<'_> = Vec::new();
    match info.kind {
        Kind::Direct(peer) => {
            if let Some(person) = app.people.get(&peer) {
                let nickname = Message::Dialog(dialog::Action::Nickname(peer));
                items.push(Deed::new(icons::PENCIL, Phrase::Nickname, nickname).in_menu(ui));
                items.push(details::favorite(person).in_menu(ui));
            }
        }
        Kind::Group { .. } => {
            let deeds = details::change(app, info).into_iter();
            let deeds = deeds.chain([details::rights(info)]);
            let place = app.menu.as_ref();
            let place = place.map_or(Place::Pointer, |(_, place)| *place);
            let slow = app.slowness(id).map(|_| {
                let open = Message::OpenMenu(Menu::Slow(id), place);
                Deed::new(icons::TIMER, Phrase::SlowMode, open)
            });
            items.extend(deeds.chain(slow).map(|deed| deed.in_menu(ui)));
        }
    }
    items.push(details::mute(info).in_menu(ui));
    let write = Message::WriteDown(id, None);
    items.push(Deed::new(icons::SAVE, Phrase::SaveConversation, write).in_menu(ui));
    let spot = Spot::Chat(id.to_string());
    items.extend(added(app, Where::Chat, Some(spot)));
    items.push(space());
    items.push(details::clear(info).in_menu(ui));
    match info.kind {
        Kind::Direct(peer) => items.push(details::block(app, peer).in_menu(ui)),
        Kind::Group { .. } if info.joined => items.push(details::leave(app, info).in_menu(ui)),
        Kind::Group { .. } => {}
    }
    items
}

/// What the user wants to be told about a group.
fn interest(app: &App, id: ConversationId) -> Items<'_> {
    let ui = &app.ui;
    let now = app.chats.get(&id).map(|chat| chat.info.interest);
    let choices = [Interest::Everything, Interest::Personal, Interest::Nothing];
    let mut items: Items<'_> = choices
        .into_iter()
        .map(|interest| {
            let label = ui.say(details::interest_phrase(interest));
            let message = Message::SetInterest(id, interest);
            option(ui, label, now == Some(interest), message)
        })
        .collect();
    let hint = ui.paragraph(
        ui.say(Phrase::InterestPersonalHint),
        size::SMALL,
        ui.colors.muted,
    );
    items.insert(
        2,
        container(hint).padding(ui.pad(0.0, 16.0, 8.0, 50.0)).into(),
    );
    items
}

/// What all of the choices below are about.
pub(super) fn title<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let title = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .color(ui.colors.muted)
        .fill(ui.start());
    container(title).padding([6.0, 18.0]).into()
}

/// A row that shows whether it is the one that applies.
pub(super) fn option<'a>(
    ui: &Ui,
    label: &str,
    is_chosen: bool,
    message: Message,
) -> Element<'a, Message> {
    let colors = &ui.colors;
    let mark = if is_chosen {
        colors.line
    } else {
        iced::Color::TRANSPARENT
    };
    entry(ui, icons::CHECK.view(18.0, mark), label, colors.ink)
        .on_press(message)
        .into()
}

/// The user's own letter in every state it can be in.
fn availability(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let offered = [
        Availability::Online,
        Availability::Idle,
        Availability::Busy,
        Availability::Hidden,
    ];
    let rows = offered.map(|availability| {
        let letter = Letter::person(ui, &app.settings.profile.name, 21.0)
            .color(ui.colors.line)
            .width(24.0)
            .standing(ui, Some(availability));
        let label = ui.say(availability_phrase(Some(availability)));
        entry(ui, letter, label, ui.colors.ink)
            .height(42.0)
            .selected(app.availability == availability)
            .on_press(Message::SetAvailability(availability))
            .into()
    });
    rows.into()
}

fn editing(app: &App, name: FieldName) -> Items<'_> {
    let ui = &app.ui;
    let edit = |icon, phrase, editing| {
        Deed::new(icon, phrase, Message::Editing(name, editing)).in_menu(ui)
    };
    let mut items: Items<'_> = Vec::new();
    if app
        .draft(name)
        .is_some_and(|draft| draft.selected().is_some())
    {
        items.push(edit(icons::SCISSORS, Phrase::Cut, Editing::Cut));
        items.push(edit(icons::COPY, Phrase::Copy, Editing::Copy));
    }
    items.push(edit(icons::CLIPBOARD, Phrase::Paste, Editing::Paste));
    items.push(edit(icons::TYPE, Phrase::SelectAll, Editing::SelectAll));
    items
}

/// The interfaces that can draw the window on this system.
fn backends(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let current = app.settings.graphics.backend;
    let offered = available_backends().into_iter().map(|backend| {
        let change = preferences::Action::Change(Change::Backend(backend));
        let label = backend_label(ui, backend);
        option(ui, label, backend == current, Message::Preferences(change))
    });
    offered.collect()
}

fn available_backends() -> Vec<Backend> {
    if cfg!(windows) {
        vec![
            Backend::Automatic,
            Backend::Direct3D,
            Backend::Vulkan,
            Backend::OpenGl,
        ]
    } else if cfg!(target_os = "macos") {
        vec![Backend::Automatic, Backend::Metal]
    } else {
        vec![Backend::Automatic, Backend::Vulkan, Backend::OpenGl]
    }
}

pub(super) fn backend_label(ui: &Ui, backend: Backend) -> &'static str {
    match backend {
        Backend::Automatic => ui.say(Phrase::Automatic),
        Backend::Vulkan => "Vulkan",
        Backend::Direct3D => "Direct3D 12",
        Backend::Metal => "Metal",
        Backend::OpenGl => "OpenGL",
    }
}

// --- Emoji --------------------------------------------------------------------

/// One emoji to pick.
fn cell<'a>(ui: &Ui, emoji: &str, size: f32, message: Message) -> Tile<'a, Message> {
    let picture = Line::new(emoji).font(EMOJI).size((size * 0.56).round());
    Tile::new(picture, Look::row(&ui.colors))
        .width(size)
        .height(size)
        .centered()
        .on_press(message)
}

fn emoji(app: &App, purpose: EmojiFor) -> Element<'_, Message> {
    let ui = &app.ui;
    let query = app.picker.query.text().trim().to_owned();
    let group = Group::iter().nth(app.picker.group);
    let found: Vec<&'static Emoji> = if query.is_empty() {
        let emojis = group.into_iter().flat_map(|group| group.emojis());
        emojis.filter(|emoji| fonts::draws(emoji)).collect()
    } else {
        app.picker.found.clone()
    };

    let pick = |emoji: &str| Message::PickEmoji(purpose, emoji.to_owned());
    // Emblems are drawn with the ink of the interface, and shown like that.
    let font = |emoji: &str| {
        if purpose == EmojiFor::Emblem && fonts::has_emblem(emoji) {
            EMBLEM
        } else {
            EMOJI
        }
    };
    let rows: Vec<_> = found
        .chunks(COLUMNS)
        .zip(0..)
        .map(|(emojis, key)| {
            let cells = emojis.iter().map(|emoji| {
                let picture = Line::new(emoji.as_str())
                    .font(font(emoji.as_str()))
                    .size(24.0);
                Tile::new(picture, Look::row(&ui.colors))
                    .width(CELL)
                    .height(CELL)
                    .centered()
                    .on_press(pick(emoji.as_str()))
                    .into()
            });
            (key, ui.row(cells).padding([0.0, 12.0]).into())
        })
        .collect();
    let width = CELL * COLUMNS as f32 + 24.0;
    let list: Element<'_, Message> = if rows.is_empty() {
        nothing(ui, Phrase::NoResults, None)
    } else {
        let scope = if query.is_empty() {
            app.picker.group as u64
        } else {
            u64::MAX
        };
        List::new(ui, rows).on(ui.colors.raised).scope(scope).into()
    };

    let tabs = Group::iter().enumerate().map(|(index, group)| {
        let sample = group.emojis().next().map_or("", Emoji::as_str);
        let picture = Line::new(sample).font(EMBLEM).size(19.0);
        Tile::new(picture, Look::word(&ui.colors))
            .width((width - 40.0) / 9.0 - 6.0)
            .height(36.0)
            .centered()
            .selected(query.is_empty() && index == app.picker.group)
            .on_press(Message::ShowEmoji(index))
            .into()
    });
    let chosen = query.is_empty().then_some(app.picker.group);
    let tabs = Choices::new(ui.row(tabs).spacing(6.0), chosen, ui.colors.line);
    let mut content = Column::new().width(width);
    if let Some(search) = field(app, FieldName::Emoji) {
        let search = lined(ui, search.placeholder(ui.say(Phrase::Search)));
        content = content.push(container(search).padding([0.0, 20.0]));
    }
    let emblem = app.dialog.as_ref().map(|dialog| match dialog {
        Dialog::NewGroup { emblem, .. } | Dialog::EditGroup { emblem, .. } => emblem.as_str(),
        _ => "",
    });
    if purpose == EmojiFor::Emblem && emblem.is_some_and(|emblem| !emblem.is_empty()) {
        content = content.push(Deed::new(icons::X, Phrase::Remove, pick("")).in_menu(ui));
    }
    content
        .push(container(tabs).padding([6.0, 20.0]))
        .push(container(list).height(268.0))
        .into()
}

// --- Pinned messages ----------------------------------------------------------

fn pinned(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::PinnedMessages))
        .size(size::TITLE)
        .font(DISPLAY)
        .fill(ui.start());
    let mut content = Column::new()
        .push(container(title).padding([8.0, 20.0]))
        .width(380.0);
    let Some(chat) = app.current() else {
        return content.into();
    };
    // Until they have arrived, saying that there are none would be wrong.
    let Some(posts) = &chat.pinned else {
        return content.push(Space::new().height(60.0)).into();
    };
    let now = ui.now();
    let rows: Vec<_> = posts
        .iter()
        .filter(|post| post.text().is_some() && !app.is_blocked(post.entry.author))
        .map(|post| {
            (
                list::key(post.entry.id.as_bytes()),
                excerpt(app, post, chat.info.joined, &now),
            )
        })
        .collect();
    content = content.push(if rows.is_empty() {
        let text = ui.paragraph(ui.say(Phrase::NothingPinned), size::BODY, ui.colors.muted);
        Element::from(container(text).padding([2.0, 20.0]))
    } else {
        container(List::new(ui, rows).on(ui.colors.raised).shrink())
            .max_height(380.0)
            .into()
    });
    content.into()
}

fn excerpt<'a>(
    app: &'a App,
    post: &'a Post,
    may_unpin: bool,
    now: &ZonedDateTime,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (id, author) = (post.entry.id, post.entry.author);
    let place = post.entry.conversation;
    let time = i18n::short_time(ui.lang, ui.clock, &post.at, now);
    let mut first = vec![
        Line::new(app.name_in(place, author)).font(NAME).into(),
        Line::new(time)
            .size(size::TINY)
            .color(colors.muted)
            .fill(ui.start())
            .into(),
    ];
    if may_unpin {
        let unpin =
            icon_button(ui, icons::PIN_OFF, SMALL).on_press(Message::Talk(Talk::Pin(id, false)));
        first.push(tip(ui, unpin, ui.say(Phrase::Unpin), Side::Top));
    }
    let text = markup::plain(post.text().unwrap_or_default());
    let text: String = text.chars().take(280).collect();
    let texts = Column::new()
        .push(ui.row(first).spacing(10.0).height(28.0))
        .push(ui.paragraph(text, size::BODY, colors.ink))
        .width(Fill);
    let letter = letter_of(app, place, author, 34.0).width(36.0);
    let letter = container(letter).padding([7.0, 0.0]);
    let content = ui
        .row([letter.into(), texts.into()])
        .spacing(14.0)
        .align_y(iced::Top);
    Tile::new(content, Look::row(colors))
        .padding([8.0, 20.0])
        .width(Fill)
        .on_press(Message::Talk(Talk::GoTo(id, post.entry.place)))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reactions_exist() {
        for emoji in REACTIONS.into_iter().chain(crate::view::post::QUICK) {
            assert!(
                emojis::get(emoji).is_some_and(|known| known.as_str() == emoji),
                "{emoji}"
            );
        }
    }
}
