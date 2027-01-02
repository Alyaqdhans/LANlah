//! Who is there, while no conversation is open.
//!
//! Everybody who is around stands on the line that begins with the user. Whoever
//! has left is listed below it.

use std::time::Duration;

use iced::Fill;
use iced::widget::{Column, Space, container};
use lanlah_engine::{NetworkKind, Person};

use super::{INDENT, availability_phrase, availability_text, live_letter, network_label, standing};
use crate::app::{App, Menu, Message, dialog};
use crate::ui::controls::{SMALL, Side, button, icon_button, tip};
use crate::ui::crowd::Crowd;
use crate::ui::floating::Place;
use crate::ui::fold::Fold;
use crate::ui::i18n::{self, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::opening::{Emerge, Way};
use crate::ui::switchboard::{Contact, FOOT, LIST, Socket};
use crate::ui::theme::{DISPLAY, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::turn::Turn;
use crate::ui::wire::{BEND, WIDTH};
use crate::ui::{Element, Ui, icons};

/// Size of the number.
const NUMBER: f32 = 148.0;
/// People who are not there that are listed.
const ABSENT: usize = 12;
/// Whoever has come so recently steps onto the line while one watches.
const RECENT: Duration = Duration::from_millis(1500);

pub(super) fn view<'a>(app: &'a App, socket: &Socket) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let around = app.nearby();
    let above = Column::new().width(Fill).align_x(ui.start());
    let above = if around.is_empty() {
        // The line goes on, even if nobody stands there yet.
        let (rows, count) = (vec![150.0], 0);
        socket.set(Contact::Everybody { rows, count });
        let title = Line::new(ui.say(Phrase::NobodyNearby))
            .size(size::LARGE)
            .font(DISPLAY)
            .fill(ui.start());
        let add = Message::Dialog(dialog::Action::AddAddress);
        let remark = Column::new()
            .width(Fill)
            .align_x(ui.start())
            .push(title)
            .push(Space::new().height(8.0))
            .extend(networks(app))
            .push(Space::new().height(16.0))
            .push(button(ui, ui.say(Phrase::AddByAddress), Some(add)));
        above
            .push(Space::new().height(178.0))
            .push(Emerge::new(Way::Hangs, remark).uncovered(socket))
    } else {
        let number = Letter::text(ui, around.len().to_string(), NUMBER).hug();
        let caption = Line::new(ui.say(Phrase::OnTheLineNow))
            .size(24.0)
            .font(DISPLAY)
            .color(colors.muted);
        above
            .push(Space::new().height(48.0))
            .push(Emerge::new(Way::Stands, number).uncovered(socket))
            .push(Space::new().height(12.0))
            .push(Emerge::new(Way::Stands, caption).uncovered(socket))
            .push(Space::new().height(56.0))
            .push(crowd(app, &around, socket.clone()))
    };

    let absent: Vec<&Person> = app
        .acquaintances()
        .into_iter()
        .filter(|person| person.availability().is_none())
        .take(ABSENT)
        .collect();
    let title = (!absent.is_empty()).then(|| {
        let title = Line::new(ui.say(Phrase::NotNow))
            .size(size::LOUD)
            .font(DISPLAY)
            .color(colors.muted);
        let title = Emerge::new(Way::Beside, title).uncovered(socket);
        container(title).padding(ui.pad(48.0, 0.0, 8.0, 0.0))
    });
    let rows = absent.into_iter().map(|person| {
        let row = Emerge::new(Way::Beside, missing(app, person)).uncovered(socket);
        let key = list::key(person.id.as_bytes());
        (key, Fold::new(Some(row)).into())
    });
    // All of them keep their place, also while there is nothing in it. So whatever goes folds up.
    let content = Column::new()
        .width(Fill)
        .align_x(ui.start())
        .push(above)
        .push(Fold::new(title))
        .push(List::new(ui, rows.collect()).glides().shrink());
    // The first bend of the line lies between the list and the text.
    let page = container(content).padding(ui.pad(0.0, 28.0, FOOT + 20.0, INDENT + BEND));
    let page = List::page(ui, 0, page);
    Turn::new(ui, page, "home", 0).arriving().still().into()
}

/// Where people are looked for, and at which address they find the user there.
fn networks(app: &App) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let known = app.networks.iter();
    let known: Vec<_> = known
        .filter(|network| network.kind != NetworkKind::Loopback)
        .collect();
    if known.is_empty() {
        let text = ui.paragraph(ui.say(Phrase::NoNetworks), size::BODY, colors.muted);
        return vec![text.into()];
    }
    let mut rows: Vec<Element<'_, Message>> = vec![
        ui.paragraph(ui.say(Phrase::LookingOn), size::BODY, colors.muted)
            .into(),
        Space::new().height(8.0).into(),
    ];
    rows.extend(known.into_iter().map(|network| {
        let is_used = !app.settings.network.ignored.contains(&network.name);
        let (icon, color) = if is_used {
            (icons::CHECK, colors.good)
        } else {
            (icons::X, colors.bad)
        };
        let label = match network.kind {
            NetworkKind::Local | NetworkKind::Tunnel | NetworkKind::Virtual => {
                i18n::embed(&network.name)
            }
            kind => network_label(ui, kind).to_owned(),
        };
        let address = network.address.to_string();
        let about = if is_used {
            i18n::isolate(&address)
        } else {
            ui.say(Phrase::NetworkUnused).to_owned()
        };
        let about = Line::new(about).size(size::SMALL).color(colors.muted);
        let copy = is_used.then(|| {
            let copy = icon_button(ui, icons::COPY, SMALL).on_press(Message::Copy(address));
            tip(ui, copy, ui.say(Phrase::CopyAddress), Side::Top)
        });
        let parts = [
            icon.view(17.0, color).into(),
            Line::new(label).into(),
            about.into(),
        ];
        let row = ui.row(parts.into_iter().chain(copy)).spacing(12.0);
        row.height(SMALL + 2.0).into()
    }));
    rows.push(Space::new().height(8.0).into());
    let hint = ui.paragraph(ui.say(Phrase::SameNetwork), size::BODY, colors.muted);
    rows.push(container(hint).max_width(520.0).into());
    rows
}

fn crowd<'a>(app: &'a App, people: &[&Person], socket: Socket) -> Element<'a, Message> {
    // A few people share one row, a crowd stands closer together.
    let width = app.width() - LIST - INDENT - BEND - 28.0;
    let count = people.len();
    let columns = match count {
        0..=5 => count.max(3),
        6..=10 => 5,
        _ => 7,
    };
    let cell = (width / columns as f32 - 0.5).clamp(96.0, 200.0);
    let letter = (cell / 1.45).min(128.0);
    let tiles = people.iter().map(|person| {
        let now = std::time::Instant::now();
        let link = person.connection.as_ref();
        let is_new = link.is_some_and(|link| now.saturating_duration_since(link.since) < RECENT);
        let key = list::key(person.id.as_bytes());
        (key, is_new, member(app, person, letter, cell))
    });
    let stand = Letter::person(&app.ui, "", letter).grounded().height();
    Crowd::new(&app.ui, tiles, cell, stand, socket).into()
}

/// Somebody on the line, with their name below it.
fn member<'a>(app: &'a App, person: &Person, letter: f32, cell: f32) -> Element<'a, Message> {
    let ui = &app.ui;
    // The letter answers the pointer for both.
    let name = Line::new(app.name(person.id)).font(NAME);
    let name = name.color(ui.colors.ink);
    let availability = person.availability();
    let (picture, look) = live_letter(app, None, person.id, letter);
    let mut content = Column::new()
        .push(picture.grounded().hug())
        .push(Space::new().height(WIDTH + 13.0))
        .push(name.fill(ui.start()))
        .width(Fill)
        .align_x(ui.start());
    if availability != Some(lanlah_engine::wire::control::Availability::Online) {
        content = content.push(note(ui, ui.say(availability_phrase(availability))));
    }
    let id = person.id;
    Tile::new(content, look)
        .width(cell)
        .padding(ui.pad(0.0, 12.0, 6.0, 0.0))
        .on_press(Message::Meet(id))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(id), Place::At(at)))
        .into()
}

fn note(ui: &Ui, text: &str) -> Line {
    Line::new(text)
        .size(size::SMALL)
        .color(ui.colors.muted)
        .fill(ui.start())
}

/// Somebody who is not there.
fn missing<'a>(app: &'a App, person: &Person) -> Element<'a, Message> {
    let ui = &app.ui;
    let texts = Column::new()
        .push(Line::new(app.name(person.id)).font(NAME).fill(ui.start()))
        .push(note(ui, &availability_text(ui, Some(person))));
    let letter = standing(app, None, person.id, 34.0).width(40.0);
    let id = person.id;
    Tile::new(
        ui.row([letter.into(), texts.into()]).spacing(16.0),
        Look::row(&ui.colors),
    )
    .width(Fill)
    .padding(ui.pad(8.0, 12.0, 8.0, 0.0))
    .on_press(Message::Meet(id))
    .on_menu(move |at| Message::OpenMenu(Menu::Person(id), Place::At(at)))
    .into()
}
