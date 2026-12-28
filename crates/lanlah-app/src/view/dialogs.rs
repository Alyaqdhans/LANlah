//! Forms and questions that open where the pointer is.
//!
//! Like the whole window, a dialog stands on the line, and what happens next is
//! at the end of it.

use std::collections::BTreeSet;

use iced::widget::{Column, Space, container};
use iced::{Fill, Shrink};
use lanlah_engine::Person;
use lanlah_engine::wire::id::PeerId;

use super::{availability_text, field, keeping, nothing, showing, standing};
use crate::app::dialog::{Action, Dialog, Question, Topic};
use crate::app::moving::{self, Step};
use crate::app::{App, EmojiFor, FieldName, Menu, Message};
use crate::ui::controls::{Side, button, icon_button, lined, tip, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::theme::{DISPLAY, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, gap, icons};

/// Height of the list of people before it scrolls.
const PEOPLE: f32 = 288.0;
/// Room at the sides.
const SIDE: f32 = 28.0;

#[expect(
    clippy::too_many_lines,
    reason = "one short arm per dialog reads best in one place"
)]
pub(super) fn view<'a>(app: &'a App, dialog: &'a Dialog) -> Element<'a, Message> {
    if let Dialog::Show { catalogue, offers } = dialog {
        return showing::picker(app, catalogue.as_ref().map(|_| offers.as_slice()));
    }
    let ui = &app.ui;
    let body = Column::new();
    let (title, body, submit) = match dialog {
        Dialog::NewGroup {
            name,
            emblem,
            members,
        } => {
            let body = body
                .push(inset(identity(app, &name.text(), emblem)))
                .push(Space::new().height(16.0))
                .push(people(app, members, &[]));
            (Phrase::NewGroup, body, Phrase::Create)
        }
        Dialog::EditGroup { name, emblem, .. } => {
            let body = body.push(inset(identity(app, &name.text(), emblem)));
            (Phrase::EditGroup, body, Phrase::Save)
        }
        Dialog::AddPeople { group, members } => {
            let chat = app.chats.get(group);
            let already = chat.map_or(&[][..], |chat| &chat.info.members);
            let body = body.push(people(app, members, already));
            (Phrase::AddPeople, body, Phrase::Add)
        }
        Dialog::AddAddress { .. } => {
            let text = ui.paragraph(ui.say(Phrase::AddressText), size::BODY, ui.colors.muted);
            let body = body
                .push(inset(text))
                .push(Space::new().height(12.0))
                .push(inset(input(app, ui.say(Phrase::AddressHint).to_owned())));
            (Phrase::AddByAddress, body, Phrase::Add)
        }
        Dialog::Nickname { peer, .. } => {
            let own_name = app
                .people
                .get(peer)
                .map(|person| person.profile.name.clone());
            let body = body
                .push(inset(input(app, own_name.unwrap_or_default())))
                .push(Space::new().height(8.0))
                .push(inset(ui.hint(Phrase::NicknameHint)));
            (Phrase::Nickname, body, Phrase::Save)
        }
        Dialog::Propose {
            topic,
            rule,
            current,
            ..
        } => {
            let (title, text) = match topic {
                Topic::Keep => (Phrase::ProposeTitle, Phrase::ProposeHint),
                Topic::Room => (Phrase::ProposeRoomTitle, Phrase::ProposeRoomHint),
                Topic::Large => (Phrase::ProposeLargeTitle, Phrase::ProposeLargeHint),
            };
            let text = ui.paragraph(ui.say(text), size::BODY, ui.colors.muted);
            let body = body
                .push(inset(text))
                .push(Space::new().height(12.0))
                .push(keeping::proposals(ui, *topic, *rule, *current));
            (title, body, Phrase::Propose)
        }
        // It has no foot, because choosing is all there is to do.
        Dialog::Show { .. } => (Phrase::WhatToShow, body, Phrase::ShowSomething),
        Dialog::TakeAlong { is_shown, .. } => {
            let text = ui.paragraph(ui.say(Phrase::TakeAlongText), size::BODY, ui.colors.muted);
            let body = body
                .push(inset(text))
                .push(Space::new().height(14.0))
                .push(inset(password(app, Phrase::NewPassword, *is_shown)));
            (Phrase::TakeAlongTitle, body, Phrase::Save)
        }
        Dialog::MoveIn {
            file,
            is_shown,
            step,
            ..
        } => match step {
            Step::Asking(_) | Step::Opening => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let text = i18n::tell(ui.lang, Phrase::MoveInText, &i18n::embed(&name), "");
                let text = ui.paragraph(text, size::BODY, ui.colors.muted);
                let mut body = body
                    .push(inset(text))
                    .push(Space::new().height(14.0))
                    .push(inset(password(app, Phrase::Password, *is_shown)));
                if let Step::Asking(Some(mistake)) = step {
                    let mistake = ui.paragraph(ui.say(*mistake), size::SMALL + 0.5, ui.colors.bad);
                    body = body.push(Space::new().height(8.0)).push(inset(mistake));
                }
                let submit = if *step == Step::Opening {
                    Phrase::OpeningFile
                } else {
                    Phrase::OpenFolder
                };
                (Phrase::MoveInTitle, body, submit)
            }
            Step::Ready(guest) => {
                let count = |count| i18n::number(count);
                let (conversations, messages) = (
                    count(guest.brought.conversations),
                    count(guest.brought.messages),
                );
                let text = i18n::tell(ui.lang, Phrase::Brought, &conversations, &messages);
                let mut body = body.push(inset(ui.paragraph(text, size::BODY, ui.colors.muted)));
                if !app.is_new() {
                    let text = ui.say(Phrase::BroughtInstead);
                    let text = ui.paragraph(text, size::BODY, ui.colors.muted);
                    body = body.push(Space::new().height(10.0)).push(inset(text));
                }
                (Phrase::GoesOnHere, body, Phrase::RestartNow)
            }
        },
        Dialog::Confirm(question) => {
            let (title, text, submit) = question.phrases();
            let text = match question {
                Question::FetchAnyway { taken, most, .. } => {
                    let (taken, most) = (i18n::bytes(*taken), i18n::bytes(*most));
                    i18n::tell(ui.lang, text, &taken, &most)
                }
                Question::RemoveEverything => {
                    let folder = app.downloads().display().to_string();
                    i18n::tell(ui.lang, text, &folder, "")
                }
                _ => ui.say(text).to_owned(),
            };
            let text = ui.paragraph(text, size::BODY, ui.colors.muted);
            let mut body = body.push(inset(text));
            if *question == Question::RemoveEverything {
                let save = Message::Moving(moving::Action::Pack);
                let save = word(ui, ui.say(Phrase::TakeAlong), Some(save));
                let save = container(save).width(Fill).align_x(ui.start());
                body = body.push(Space::new().height(6.0)).push(inset(save));
            }
            (title, body, submit)
        }
    };

    // A question is small and stays close to what it is about.
    let is_question = matches!(dialog, Dialog::Confirm(_));
    let (title_size, width) = if is_question {
        (size::TITLE, 340.0)
    } else {
        (size::LARGE, 440.0)
    };
    let title = match dialog {
        Dialog::MoveIn {
            step: Step::Ready(guest),
            ..
        } => i18n::tell(ui.lang, title, &i18n::embed(&guest.name), ""),
        _ => ui.say(title).to_owned(),
    };
    let title = ui
        .paragraph(title, title_size, ui.colors.ink)
        .font(DISPLAY)
        .leading(1.25);

    let close = Message::Dialog(Action::Close);
    let submission = dialog.is_ready().then_some(Message::Dialog(Action::Submit));
    let mut submit = button(ui, ui.say(submit), submission);
    if is_question {
        submit = submit.fill(ui.colors.bad);
    }
    let cancel = word(ui, ui.say(Phrase::Cancel), Some(close.clone()));
    let foot = ui.row([gap(), cancel.into(), submit.into()]).spacing(26.0);
    let content = Column::new()
        .push(Space::new().height(24.0))
        .push(inset(title))
        .push(Space::new().height(if is_question { 8.0 } else { 14.0 }))
        .push(body)
        .push(Space::new().height(26.0))
        .push(foot)
        .width(width)
        .height(Shrink);
    let key = std::mem::discriminant(dialog);
    Floating::new(content, Place::Pointer, ui.rtl(), &ui.colors)
        .key(key)
        .veil(ui.colors.veil)
        .on_dismiss(close)
        .into()
}

/// Keeps something away from the sides.
fn inset<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0.0, SIDE]).into()
}

/// The text field of the dialog.
fn input(app: &App, placeholder: String) -> Element<'_, Message> {
    field(app, FieldName::Dialog).map_or_else(gap, |field| {
        lined(&app.ui, field.placeholder(placeholder).size(size::LOUD)).into()
    })
}

/// The same for a password, which somebody else may see on the screen.
fn password(app: &App, placeholder: Phrase, is_shown: bool) -> Element<'_, Message> {
    let ui = &app.ui;
    let input = field(app, FieldName::Dialog).map_or_else(gap, |field| {
        let field = field.masked(!is_shown).placeholder(ui.say(placeholder));
        lined(ui, field.size(size::LOUD)).into()
    });
    let (icon, phrase) = if is_shown {
        (icons::EYE_OFF, Phrase::HidePassword)
    } else {
        (icons::EYE, Phrase::ShowPassword)
    };
    let eye = icon_button(ui, icon, 38.0).on_press(Message::Moving(moving::Action::Reveal));
    let eye = tip(ui, eye, ui.say(phrase), Side::Top);
    ui.row([input, eye]).spacing(10.0).into()
}

/// The emblem and name of a group.
fn identity<'a>(app: &'a App, name: &str, emblem: &str) -> Element<'a, Message> {
    let ui = &app.ui;
    let picture = if emblem.is_empty() && name.trim().is_empty() {
        Element::from(icons::SMILE_PLUS.inherit(24.0))
    } else {
        let letter = Letter::group(ui, name, emblem, 36.0);
        letter.grounded().color(ui.colors.ink).into()
    };
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Emblem), _)));
    let picture = Tile::new(picture, Look::ghost(&ui.colors))
        .width(48.0)
        .height(48.0)
        .centered()
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Emblem), Place::Beside(area)));
    let input = input(app, ui.say(Phrase::GroupNameHint).to_owned());
    ui.row([picture.into(), input]).spacing(12.0).into()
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
        return container(nothing(ui, Phrase::NobodyToAdd, None))
            .padding([0.0, SIDE - 20.0])
            .into();
    }
    container(List::new(ui, rows).shrink())
        .max_height(PEOPLE)
        .into()
}

fn candidate<'a>(app: &'a App, person: &Person, is_chosen: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let texts = Column::new().push(name(ui, person, is_chosen)).push(
        Line::new(availability_text(ui, Some(person)))
            .size(size::SMALL)
            .color(colors.muted)
            .fill(ui.start()),
    );
    let mark = if is_chosen {
        icons::CHECK.view(21.0, colors.line)
    } else {
        icons::PLUS.view(19.0, colors.faint)
    };
    let row = ui.row([
        standing(app, person.id, 34.0).width(48.0).into(),
        texts.into(),
        container(mark).center_x(24.0).into(),
    ]);
    Tile::new(row.spacing(12.0), Look::row(colors))
        .height(58.0)
        .padding([0.0, SIDE])
        .width(Fill)
        .on_press(Message::Dialog(Action::Toggle(person.id)))
        .into()
}

fn name(ui: &Ui, person: &Person, is_chosen: bool) -> Line {
    let color = if is_chosen {
        ui.colors.line
    } else {
        ui.colors.ink
    };
    Line::new(person.name())
        .font(NAME)
        .color(color)
        .fill(ui.start())
}
