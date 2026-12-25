//! The list of conversations and people.

use iced::widget::{Column, Space, container};
use iced::{Fill, Length, Padding};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Content, Entry, Kind, Person};

use super::{
    availability_phrase, avatar_with_status, conversation_avatar, field, nothing, status_color,
};
use crate::app::chat::{self, Chat};
use crate::app::preferences::{Action, Page};
use crate::app::{App, FieldName, Menu, Message, dialog};
use crate::ui::controls::{Side, badge, boxed, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, Key, List};
use crate::ui::markup;
use crate::ui::theme::{MEDIUM, SANS, SEMIBOLD, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, icons};

pub(super) const WIDTH: Length = Length::Fixed(292.0);

type Row<'a> = (Key, Element<'a, Message>);

pub(super) fn view(app: &App, width: Length) -> Element<'_, Message> {
    let ui = &app.ui;
    let query = app.search.text();
    let query = query.trim();
    let rows = if query.is_empty() {
        everything(app)
    } else {
        results(app, query)
    };
    let scope = u64::from(!query.is_empty());

    let content = Column::new()
        .push(top(app))
        .push(List::new(ui, rows).scope(scope).margin(6.0).spacing(1.0))
        .push(ui.divider())
        .push(own_card(app));
    let window = ui.colors.window;
    container(content)
        .width(width)
        .height(Fill)
        .style(move |_| container::background(window))
        .into()
}

fn top(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let action = |icon, phrase, action| {
        let button = icon_button(ui, icon, 36.0).on_press(Message::Dialog(action));
        tip(ui, button, ui.say(phrase), Side::Bottom)
    };
    let search = field(app, FieldName::Search).map(|field| {
        let field = field.placeholder(ui.say(Phrase::Search));
        Element::from(boxed(ui, field))
    });
    ui.row([
        search.unwrap_or_else(crate::ui::gap),
        action(icons::USERS, Phrase::NewGroup, dialog::Action::NewGroup),
        action(
            icons::USER_PLUS,
            Phrase::AddByAddress,
            dialog::Action::AddAddress,
        ),
    ])
    .spacing(3.0)
    .padding(ui.pad(12.0, 8.0, 6.0, 12.0))
    .into()
}

/// The user, their availability and the way to the settings.
fn own_card(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let availability = Some(app.availability);
    let name = Line::new(app.name(app.me)).font(MEDIUM).fill(ui.start());
    let status = Line::new(ui.say(availability_phrase(availability)))
        .size(size::SMALL)
        .color(colors.muted)
        .fill(ui.start());
    let who = ui
        .row([
            avatar_with_status(app, app.me, 36.0, colors.window).into(),
            Column::new().push(name).push(status).into(),
        ])
        .spacing(10.0);
    let card = Tile::new(who, Look::row(colors))
        .padding([6.0, 8.0])
        .width(Fill)
        .selected(matches!(app.menu, Some((Menu::Availability, _))))
        .on_press_at(|area| Message::OpenMenu(Menu::Availability, Place::Beside(area)));
    let open = Message::Preferences(Action::Open(Page::Profile));
    let gear = icon_button(ui, icons::SETTINGS, 36.0).on_press(open);
    ui.row([
        card.into(),
        tip(ui, gear, ui.say(Phrase::Settings), Side::Top),
    ])
    .spacing(4.0)
    .padding(8.0)
    .into()
}

fn heading(app: &App, phrase: Phrase) -> Element<'_, Message> {
    let ui = &app.ui;
    let line = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted);
    container(line.fill(ui.start()))
        .padding(ui.pad(10.0, 18.0, 4.0, 18.0))
        .into()
}

/// Keeps rows away from the edges of the sidebar.
fn inset(row: Tile<'_, Message>) -> Element<'_, Message> {
    container(row.width(Fill)).padding([0.0, 8.0]).into()
}

fn everything(app: &App) -> Vec<Row<'_>> {
    let ui = &app.ui;
    let now = ZonedDateTime::now();
    let chats = app.conversations();
    let mut rows: Vec<Row<'_>> = Vec::new();

    if !chats.is_empty() {
        rows.push((1, heading(app, Phrase::Chats)));
    }
    rows.extend(chats.iter().map(|chat| {
        (
            list::key(chat.info.id.as_bytes()),
            conversation(app, chat, &now),
        )
    }));

    let is_listed = |peer: PeerId| {
        chats
            .iter()
            .any(|chat| matches!(chat.info.kind, Kind::Direct(other) if other == peer))
    };
    let everybody = app.nearby();
    let is_alone = everybody.is_empty();
    let others: Vec<&Person> = everybody
        .into_iter()
        .filter(|person| !is_listed(person.id))
        .collect();
    if !others.is_empty() {
        rows.push((2, heading(app, Phrase::Nearby)));
        rows.extend(
            others
                .into_iter()
                .map(|person| (list::key(person.id.as_bytes()), nearby(app, person))),
        );
    } else if is_alone {
        rows.push((2, heading(app, Phrase::Nearby)));
        let hint = chats.is_empty().then_some(Phrase::NoChatsHint);
        rows.push((3, nothing(ui, icons::RADIO, Phrase::NobodyNearby, hint)));
    }
    rows
}

fn conversation<'a>(app: &'a App, chat: &Chat, now: &ZonedDateTime) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let info = &chat.info;
    let is_open = app.open == Some(info.id);
    let is_unread = info.unread > 0 && !info.muted;

    let name = Line::new(app.conversation_name(info))
        .font(if is_unread { SEMIBOLD } else { MEDIUM })
        .fill(ui.start());
    let mut first = vec![name.into()];
    if let Some(preview) = &info.preview {
        let time = i18n::short_time(ui.lang, ui.clock, &i18n::local(preview.time), now);
        first.push(Line::new(time).size(size::TINY).color(colors.faint).into());
    }

    let is_somebody_writing = !chat.writers().is_empty();
    let summary = Line::new(if is_somebody_writing {
        ui.say(Phrase::Writing).to_owned()
    } else {
        summary(app, chat)
    });
    let color = if is_somebody_writing {
        colors.accent_text
    } else if is_unread {
        colors.text
    } else {
        colors.muted
    };
    let mut second = vec![
        summary
            .size(size::SMALL + 0.5)
            .color(color)
            .fill(ui.start())
            .into(),
    ];
    if info.muted {
        second.push(icons::BELL_OFF.view(13.0, colors.faint).into());
    }
    if info.unread > 0 && !is_open {
        second.push(badge(ui, info.unread, info.muted));
    }

    let texts = Column::new()
        .push(ui.row(first).spacing(8.0))
        .push(ui.row(second).spacing(6.0).height(20.0));
    let picture = conversation_avatar(app, info, 40.0, colors.window);
    let id = info.id;
    let row = Tile::new(
        ui.row([picture.into(), texts.into()]).spacing(11.0),
        Look::row(colors),
    )
    .padding([7.0, 10.0])
    .selected(is_open)
    .on_press(Message::Open(id))
    .on_menu(move |at| Message::OpenMenu(Menu::Conversation(id), Place::At(at)));
    inset(row)
}

/// The newest message in a few words.
fn summary(app: &App, chat: &Chat) -> String {
    let ui = &app.ui;
    let info = &chat.info;
    let Some(preview) = &info.preview else {
        return match &info.kind {
            Kind::Direct(peer) => {
                let person = app.people.get(peer);
                ui.say(availability_phrase(person.and_then(Person::availability)))
                    .to_owned()
            }
            Kind::Group { .. } => i18n::Counted::Members.say(ui.lang, info.members.len()),
        };
    };
    let text = if preview.text.trim().is_empty() && preview.attachments > 0 {
        ui.say(Phrase::Attachment).to_owned()
    } else {
        markup::plain(&preview.text)
    };
    if preview.author == app.me {
        i18n::attribute(ui.lang, ui.say(Phrase::You), &text)
    } else if app.is_blocked(preview.author) {
        ui.say(Phrase::BlockedMessage).to_owned()
    } else if matches!(info.kind, Kind::Group { .. }) {
        i18n::attribute(ui.lang, &app.name(preview.author), &text)
    } else {
        text
    }
}

fn nearby<'a>(app: &'a App, person: &Person) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let availability = person.availability();
    let status = Line::new(ui.say(availability_phrase(availability)))
        .size(size::SMALL)
        .color(status_color(ui, availability))
        .fill(ui.start());
    let mut parts = vec![
        avatar_with_status(app, person.id, 36.0, colors.window).into(),
        Column::new()
            .push(Line::new(person.name()).font(MEDIUM).fill(ui.start()))
            .push(status)
            .into(),
    ];
    if person.preferences.favorite {
        parts.push(icons::STAR.view(14.0, colors.warning).into());
    }
    let id = person.id;
    let row = Tile::new(ui.row(parts).spacing(11.0), Look::row(colors))
        .padding([6.0, 10.0])
        .on_press(Message::Meet(id))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(id), Place::At(at)));
    inset(row)
}

fn results<'a>(app: &'a App, query: &str) -> Vec<Row<'a>> {
    let ui = &app.ui;
    let now = ZonedDateTime::now();
    let query = query.to_lowercase();
    let matches = |name: &str| name.to_lowercase().contains(&query);

    let mut rows: Vec<Row<'a>> = Vec::new();
    let chats = app.conversations();
    let mut listed = Vec::new();
    for chat in chats
        .iter()
        .filter(|chat| matches(&app.conversation_name(&chat.info)))
    {
        if let Kind::Direct(peer) = chat.info.kind {
            listed.push(peer);
        }
        rows.push((
            list::key(chat.info.id.as_bytes()),
            conversation(app, chat, &now),
        ));
    }
    let people = app.acquaintances();
    let people = people
        .iter()
        .filter(|p| matches(&p.name()) && !listed.contains(&p.id));
    rows.extend(people.map(|person| (list::key(person.id.as_bytes()), nearby(app, person))));
    if !rows.is_empty() {
        rows.insert(0, (1, heading(app, Phrase::PeopleAndGroups)));
    }

    let visible: Vec<&Entry> = app
        .found
        .iter()
        .filter(|entry| !app.is_blocked(entry.author))
        .collect();
    if !visible.is_empty() {
        rows.push((2, heading(app, Phrase::Messages)));
        rows.extend(
            visible
                .into_iter()
                .filter_map(|entry| Some((chat::key(entry.id), hit(app, entry, &now)?))),
        );
    }
    if rows.is_empty() {
        rows.push((3, nothing(ui, icons::SEARCH, Phrase::NoResults, None)));
    }
    rows
}

/// A message that matches the search.
fn hit<'a>(app: &'a App, entry: &Entry, now: &ZonedDateTime) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let chat = app.chats.get(&entry.conversation)?;
    let Content::Message { text, .. } = &entry.content else {
        return None;
    };
    let time = i18n::short_time(ui.lang, ui.clock, &i18n::local(entry.time), now);
    let first = ui
        .row([
            Line::new(app.conversation_name(&chat.info))
                .font(MEDIUM)
                .fill(ui.start())
                .into(),
            Line::new(time).size(size::TINY).color(colors.faint).into(),
        ])
        .spacing(8.0);
    let author = if entry.author == app.me {
        ui.say(Phrase::You).to_owned()
    } else {
        app.name(entry.author)
    };
    let second = Line::new(i18n::attribute(ui.lang, &author, &markup::plain(text)))
        .size(size::SMALL + 0.5)
        .font(SANS)
        .color(colors.muted)
        .fill(ui.start());
    let content = Column::new()
        .push(first)
        .push(Space::new().height(1.0))
        .push(second);
    let row = Tile::new(content, Look::row(colors))
        .padding(Padding::from([7.0, 10.0]))
        .on_press(Message::OpenAt(entry.conversation, entry.id, entry.time));
    Some(inset(row))
}
