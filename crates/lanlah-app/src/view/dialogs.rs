//! Forms and questions in the middle of the window.

use std::collections::BTreeSet;

use iced::widget::{Column, Space, container};
use iced::{Fill, Shrink};
use lanlah_engine::Person;
use lanlah_engine::wire::id::PeerId;

use super::{availability_text, avatar_with_status, field, nothing};
use crate::app::dialog::{Action, Dialog};
use crate::app::{App, EmojiFor, FieldName, Menu, Message};
use crate::ui::avatar::Avatar;
use crate::ui::controls::{Tone, boxed, button, sheet};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::Phrase;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::theme::{MEDIUM, SEMIBOLD, radius, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, gap, icons};

/// Height of the list of people before it scrolls.
const PEOPLE: f32 = 268.0;

pub(super) fn view<'a>(app: &'a App, dialog: &'a Dialog) -> Element<'a, Message> {
    let ui = &app.ui;
    let (title, body, submit, tone) = match dialog {
        Dialog::NewGroup {
            name,
            emblem,
            members,
        } => {
            let body = Column::new()
                .push(identity(app, &name.text(), emblem))
                .push(Space::new().height(18.0))
                .push(label(ui, Phrase::ChooseMembers))
                .push(people(app, members, &[]));
            (Phrase::NewGroup, body, Phrase::Create, Tone::Primary)
        }
        Dialog::EditGroup { name, emblem, .. } => {
            let body = Column::new().push(identity(app, &name.text(), emblem));
            (Phrase::EditGroup, body, Phrase::Save, Tone::Primary)
        }
        Dialog::AddPeople { group, members } => {
            let chat = app.chats.get(group);
            let already = chat.map_or(&[][..], |chat| &chat.info.members);
            let body = Column::new().push(people(app, members, already));
            (Phrase::AddPeople, body, Phrase::Add, Tone::Primary)
        }
        Dialog::AddAddress { .. } => {
            let text = ui.paragraph(ui.say(Phrase::AddressText), size::BODY, ui.colors.muted);
            let body = Column::new()
                .push(text)
                .push(Space::new().height(14.0))
                .push(input(app, ui.say(Phrase::AddressHint).to_owned()));
            (Phrase::AddByAddress, body, Phrase::Add, Tone::Primary)
        }
        Dialog::Nickname { peer, .. } => {
            let own_name = app
                .people
                .get(peer)
                .map(|person| person.profile.name.clone());
            let body = Column::new()
                .push(input(app, own_name.unwrap_or_default()))
                .push(Space::new().height(8.0))
                .push(ui.hint(Phrase::NicknameHint));
            (Phrase::Nickname, body, Phrase::Save, Tone::Primary)
        }
        Dialog::Confirm(question) => {
            let (title, text, submit) = question.phrases();
            let text = ui.paragraph(ui.say(text), size::BODY, ui.colors.muted);
            (title, Column::new().push(text), submit, Tone::Danger)
        }
    };

    let close = Message::Dialog(Action::Close);
    let submission = dialog.is_ready().then_some(Message::Dialog(Action::Submit));
    let buttons = ui.row([
        gap(),
        button(ui, Tone::Plain, ui.say(Phrase::Cancel), Some(close.clone())).into(),
        button(ui, tone, ui.say(submit), submission).into(),
    ]);
    let heading = Line::new(ui.say(title))
        .size(size::TITLE + 1.0)
        .font(SEMIBOLD);
    let content = Column::new()
        .push(heading.fill(ui.start()))
        .push(Space::new().height(10.0))
        .push(body)
        .push(Space::new().height(20.0))
        .push(buttons.spacing(8.0));
    let card = sheet(ui, content).width(430.0).height(Shrink).padding(22.0);
    Floating::new(card, Place::Center, ui.rtl())
        .scrim(ui.colors.scrim)
        .on_dismiss(close)
        .into()
}

fn label<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let line = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted);
    container(line.fill(ui.start()))
        .padding(iced::Padding::ZERO.bottom(6.0))
        .into()
}

/// The text field of the dialog.
fn input(app: &App, placeholder: String) -> Element<'_, Message> {
    field(app, FieldName::Dialog).map_or_else(gap, |field| {
        boxed(&app.ui, field.placeholder(placeholder)).into()
    })
}

/// The picture and name of a group.
fn identity<'a>(app: &'a App, name: &str, emblem: &str) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let picture = if emblem.is_empty() && name.trim().is_empty() {
        Element::from(icons::SMILE_PLUS.inherit(24.0))
    } else {
        Avatar::group(colors, name, emblem, 222, 56.0).into()
    };
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Emblem), _)));
    let look = Look {
        border: Some(colors.border),
        radius: 56.0 * 0.32,
        ..Look::ghost(colors)
    };
    let picture = Tile::new(picture, look)
        .width(56.0)
        .height(56.0)
        .centered()
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Emblem), Place::Beside(area)));
    let input = input(app, ui.say(Phrase::GroupNameHint).to_owned());
    let name = Column::new().push(label(ui, Phrase::GroupName)).push(input);
    ui.row([picture.into(), name.into()]).spacing(14.0).into()
}

/// Lets the user pick among everybody they know.
fn people<'a>(
    app: &'a App,
    chosen: &BTreeSet<PeerId>,
    leave_out: &[PeerId],
) -> Element<'a, Message> {
    let ui = &app.ui;
    let people = app.acquaintances();
    let rows: Vec<_> = people
        .into_iter()
        .filter(|person| !leave_out.contains(&person.id))
        .map(|person| {
            let is_chosen = chosen.contains(&person.id);
            (
                list::key(person.id.as_bytes()),
                candidate(app, person, is_chosen),
            )
        })
        .collect();
    if rows.is_empty() {
        return nothing(ui, icons::USERS, Phrase::NobodyToAdd, None);
    }
    container(List::new(ui, rows).shrink().spacing(1.0))
        .max_height(PEOPLE)
        .into()
}

fn candidate<'a>(app: &'a App, person: &Person, is_chosen: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let mark = if is_chosen {
        colors.on_accent
    } else {
        iced::Color::TRANSPARENT
    };
    let fill = if is_chosen {
        colors.accent
    } else {
        iced::Color::TRANSPARENT
    };
    let edge = if is_chosen {
        colors.accent
    } else {
        colors.faint
    };
    let mark = container(icons::CHECK.view(14.0, mark))
        .center(20.0)
        .style(crate::ui::filled(fill, radius::SMALL, Some(edge)));
    let texts = Column::new()
        .push(Line::new(person.name()).font(MEDIUM).fill(ui.start()))
        .push(
            Line::new(availability_text(ui, Some(person)))
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        );
    let row = ui.row([
        avatar_with_status(app, person.id, 34.0, colors.floating).into(),
        texts.into(),
        mark.into(),
    ]);
    Tile::new(row.spacing(11.0), Look::row(colors))
        .padding([5.0, 10.0])
        .width(Fill)
        .on_press(Message::Dialog(Action::Toggle(person.id)))
        .into()
}
