//! Forms and questions that open where the pointer is.
//!
//! Like the whole window, a dialog stands on the line, and what happens next is
//! at the end of it.

use std::collections::BTreeSet;

use iced::widget::{Column, Space, container};
use iced::{Color, Fill, Padding, Size};
use lanlah_engine::Person;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{GroupKind, Right};

use super::{availability_text, changes, field, keeping, nothing, plugins, showing, standing};
use crate::app::dialog::{Action, Dialog, Question, Topic};
use crate::app::moving::{self, Step};
use crate::app::rights::{Span, Way};
use crate::app::{App, EmojiFor, FieldName, Menu, Message};
use crate::ui::choices::Choices;
use crate::ui::controls::{Side, button, icon_button, lined, segmented, tip, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::flow::Flow;
use crate::ui::i18n::{self, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::orders;
use crate::ui::pair::Pair;
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, gap, icons};

/// Height of the list of people before it scrolls, and of somebody in it.
const PEOPLE: f32 = 288.0;
const ONE: f32 = 58.0;
/// From so many people on, all of them can be picked at once.
const CROWD: usize = 6;
/// The row for that.
const ALL: u64 = u64::MAX;
/// What a dialog with that list needs besides it, together with some room around it.
const AROUND: f32 = 250.0;
/// Room for the kinds of groups, and for two lines about one of them.
const KINDS: f32 = 128.0;
const HINT: f32 = 48.0;
/// Room at the sides.
const SIDE: f32 = 28.0;

#[expect(
    clippy::too_many_lines,
    reason = "one short arm per dialog reads best in one place"
)]
pub(super) fn view<'a>(app: &'a App, dialog: &'a Dialog) -> Element<'a, Message> {
    match dialog {
        Dialog::Show { catalogue, offers } => {
            return showing::picker(app, catalogue.as_ref().map(|_| offers.as_slice()));
        }
        Dialog::Changes => return changes::view(app),
        _ => {}
    }
    let ui = &app.ui;
    let body = Column::new();
    let (title, body, submit) = match dialog {
        Dialog::NewGroup {
            emblem,
            members,
            kind,
            ..
        } => {
            let body = body
                .push(inset(identity(app, emblem)))
                .push(Space::new().height(18.0))
                .push(inset(kinds(ui, *kind)))
                .push(Space::new().height(12.0))
                .push(people(app, members, &[], KINDS));
            (Phrase::NewGroup, body, Phrase::Create)
        }
        Dialog::EditGroup { group, emblem, .. } => {
            let body = body.push(inset(identity(app, emblem)));
            let submit = way(app, *group, Right::Look, Phrase::Save);
            (Phrase::EditGroup, body, submit)
        }
        Dialog::AddPeople { group, members } => {
            let chat = app.chats.get(group);
            let already = chat.map_or(&[][..], |chat| &chat.info.members);
            let body = body.push(people(app, members, already, 0.0));
            let submit = way(app, *group, Right::Add, Phrase::Add);
            (Phrase::AddPeople, body, submit)
        }
        Dialog::RoleName { group, role, .. } => {
            let (title, submit) = match role {
                Some(_) => (Phrase::NameOfRole, Phrase::Save),
                None => (Phrase::NewRole, Phrase::Create),
            };
            let body = body.push(inset(input(app, ui.say(Phrase::NewRoleHint).to_owned())));
            (title, body, way(app, *group, Right::Roles, submit))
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
            let choices = Column::new()
                .push(inset(text))
                .push(Space::new().height(12.0))
                .push(keeping::proposals(ui, *topic, *rule, current));
            (title, body.push(tall(app, choices)), Phrase::Propose)
        }
        // It has no foot, because choosing is all there is to do.
        Dialog::Show { .. } => (Phrase::WhatToShow, body, Phrase::ShowSomething),
        Dialog::Changes => (Phrase::WhatsNew, body, Phrase::Close),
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
        Dialog::AddPlugin { candidate, grants } => {
            let warning = plugins::judged(app, candidate);
            let body = body
                .push(tall(app, inset(plugins::candidate(app, candidate, grants))))
                .push(Space::new().height(12.0))
                .push(inset(warning));
            (Phrase::AddPlugin, body, Phrase::Add)
        }
        Dialog::LetIn { request, grants } => {
            let warning = plugins::warning(ui, Phrase::OnlyKnownPrograms);
            let body = body
                .push(tall(app, inset(plugins::request(app, request, grants))))
                .push(Space::new().height(12.0))
                .push(inset(warning));
            (Phrase::ProgramAsks, body, Phrase::LetProgram)
        }
        Dialog::RemovePlugin(_) => {
            let text = ui.say(Phrase::RemovePluginText);
            let body = body.push(inset(ui.paragraph(text, size::BODY, ui.colors.muted)));
            (Phrase::RemovePluginTitle, body, Phrase::Remove)
        }
        Dialog::Confirm(question) => {
            let (title, text, submit) = question.phrases();
            let text = match question {
                Question::FetchAnyway { taken, most, .. } => {
                    let (taken, most) = (i18n::bytes(*taken), i18n::bytes(*most));
                    i18n::tell(ui.lang, text, &taken, &most)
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
            let submit = match *question {
                Question::RemoveMember(group, peer, span) => {
                    let choice = coming_back(app, group, peer, span);
                    body = body.push(Space::new().height(14.0)).push(choice);
                    let right = if span.is_some() {
                        Right::Restrict
                    } else {
                        Right::Remove
                    };
                    way(app, group, right, submit)
                }
                Question::EndRole(group, _) => way(app, group, Right::Roles, submit),
                _ => submit,
            };
            (title, body, submit)
        }
    };

    // A question is small and stays close to what it is about.
    let is_question = matches!(dialog, Dialog::Confirm(_) | Dialog::RemovePlugin(_));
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
        Dialog::AddPlugin { candidate, .. } => {
            candidate.manifest.name.say(ui.lang.code()).to_owned()
        }
        Dialog::LetIn { request, .. } => {
            i18n::tell(ui.lang, title, &i18n::embed(&request.name), "")
        }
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
    let foot = foot.padding(Padding::ZERO.top(26.0));
    let content = Column::new()
        .push(Space::new().height(24.0))
        .push(inset(title))
        .push(Space::new().height(if is_question { 8.0 } else { 14.0 }))
        .push(body)
        .width(Fill);
    let content = container(Pair::above(content, foot)).width(width);
    let key = std::mem::discriminant(dialog);
    Floating::new(content, Place::Pointer, ui.rtl(), &ui.colors)
        .key(key)
        .veil(ui.colors.veil)
        .on_dismiss(close)
        .into()
}

/// What the button at the end says. If something needs a vote, that is a proposal.
fn way(app: &App, group: ConversationId, right: Right, usual: Phrase) -> Phrase {
    match app.way_to(group, right) {
        Some(Way::Vote) => Phrase::Propose,
        _ => usual,
    }
}

/// Lets the user say what kind of group it becomes, with a line about what that means.
fn kinds<'a>(ui: &Ui, chosen: GroupKind) -> Element<'a, Message> {
    let choices = GroupKind::ALL.map(|kind| {
        let choose = Message::Dialog(Action::Kind(kind));
        (ui.say(orders::kind(kind).1), kind == chosen, choose)
    });
    let title = Line::new(ui.say(Phrase::KindOfGroup))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let (_, _, hint) = orders::kind(chosen);
    // The text always has the same room, so that nothing below it jumps.
    let hint = container(ui.hint(hint)).height(HINT).padding([6.0, 0.0]);
    Column::new()
        .push(container(title.fill(ui.start())).padding(Padding::ZERO.bottom(6.0)))
        .push(segmented(ui, choices))
        .push(hint)
        .align_x(ui.start())
        .into()
}

/// Lets the user say when somebody can come back who has to leave now, as far as they can
/// decide that.
fn coming_back<'a>(
    app: &'a App,
    group: ConversationId,
    peer: PeerId,
    chosen: Option<Span>,
) -> Option<Element<'a, Message>> {
    app.way_with(group, peer, Right::Restrict)?;
    let ui = &app.ui;
    let can_remove = app.way_with(group, peer, Right::Remove).is_some();
    let spans = [Span::Hour, Span::Day, Span::Week, Span::Good].map(Some);
    let spans = can_remove.then_some(None).into_iter().chain(spans);
    let mut at = None;
    let words = spans.enumerate().map(|(number, span)| {
        let label = match span {
            None => ui.say(Phrase::AnyTime).to_owned(),
            Some(Span::Good) => ui.say(Phrase::Never).to_owned(),
            Some(span) => ui.say(Phrase::AfterTime).replace("{a}", &span.say(ui.lang)),
        };
        if span == chosen {
            at = Some(number);
        }
        let ask = Action::Ask(Question::RemoveMember(group, peer, span));
        let label = Line::new(label).size(size::SMALL + 0.5).font(MEDIUM);
        Tile::new(label, Look::word(&ui.colors))
            .height(32.0)
            .centered()
            .selected(span == chosen)
            .on_press(Message::Dialog(ask))
            .into()
    });
    let words: Vec<Element<'a, Message>> = words.collect();
    let title = Line::new(ui.say(Phrase::ComeBackTitle))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let words = Flow::new(ui, words, Size::new(18.0, 0.0));
    let content = Column::new()
        .push(title.fill(ui.start()))
        .push(Choices::new(words, at, ui.colors.line))
        .align_x(ui.start());
    Some(inset(content))
}

/// Keeps something away from the sides.
fn inset<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0.0, SIDE]).into()
}

/// Something that may be too tall for a small window.
fn tall<'a>(app: &App, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let list = List::page(&app.ui, 0, content)
        .on(app.ui.colors.raised)
        .shrink();
    container(list)
        .max_height((app.height() - AROUND).max(ONE * 3.0))
        .into()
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
        (icons::EYE, Phrase::PasswordIsShown)
    } else {
        (icons::EYE_OFF, Phrase::PasswordIsHidden)
    };
    let eye = icon_button(ui, icon, 38.0).on_press(Message::Moving(moving::Action::Reveal));
    let eye = tip(ui, eye, ui.say(phrase), Side::Top);
    ui.row([input, eye]).spacing(10.0).into()
}

/// The emblem and name of a group.
fn identity<'a>(app: &'a App, emblem: &str) -> Element<'a, Message> {
    let ui = &app.ui;
    let picture = if emblem.is_empty() {
        Element::from(icons::SMILE_PLUS.inherit(24.0))
    } else {
        let letter = Letter::group(ui, emblem, 36.0);
        letter.grounded().color(ui.colors.ink).into()
    };
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Emblem), _)));
    let picture = Tile::new(picture, Look::ghost(&ui.colors))
        .width(48.0)
        .height(48.0)
        .centered()
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Emblem), Place::Beside(area)));
    let picture = tip(ui, picture, ui.say(Phrase::PickGroupPicture), Side::Top);
    let input = input(app, ui.say(Phrase::GroupNameHint).to_owned());
    ui.row([picture, input]).spacing(12.0).into()
}

/// Lets the user pick among everybody they know. Something else takes that much room above the
/// list, so there is less of it in a small window.
fn people<'a>(
    app: &'a App,
    chosen: &BTreeSet<PeerId>,
    leave_out: &[PeerId],
    above: f32,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let mut people = app.acquaintances();
    people.retain(|person| !leave_out.contains(&person.id));
    let there = people.iter().filter(|one| one.availability().is_some());
    let there: Vec<PeerId> = there.map(|person| person.id).collect();
    // Nobody wants to pick a whole class one by one.
    let all = (there.len() >= CROWD).then(|| (ALL, everybody(app, there, chosen)));
    let rows = people.into_iter().map(|person| {
        let is_chosen = chosen.contains(&person.id);
        let key = list::key(person.id.as_bytes());
        (key, candidate(app, person, is_chosen))
    });
    let rows: Vec<_> = all.into_iter().chain(rows).collect();
    if rows.is_empty() {
        return container(nothing(ui, Phrase::NobodyToAdd, None))
            .padding([0.0, SIDE - 20.0])
            .into();
    }
    container(List::new(ui, rows).on(ui.colors.raised).shrink())
        .max_height((app.height() - AROUND - above).clamp(ONE * 2.0, PEOPLE))
        .into()
}

/// Picks everybody at once who is there.
fn everybody<'a>(
    app: &'a App,
    there: Vec<PeerId>,
    chosen: &BTreeSet<PeerId>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_chosen = there.iter().all(|peer| chosen.contains(peer));
    let count = Letter::text(ui, there.len().to_string(), 26.0);
    let count = count.grounded().color(ui.colors.muted).width(48.0);
    let words = Line::new(ui.say(Phrase::EverybodyThere)).font(NAME);
    let words = words.color(picked(ui, is_chosen)).fill(ui.start());
    let row = ui.row([count.into(), words.into(), mark(ui, is_chosen)]);
    Tile::new(row.spacing(12.0), Look::row(&ui.colors))
        .height(ONE)
        .padding([0.0, SIDE])
        .width(Fill)
        .on_press(Message::Dialog(Action::ToggleAll(there)))
        .into()
}

const fn picked(ui: &Ui, is_chosen: bool) -> Color {
    if is_chosen {
        ui.colors.line
    } else {
        ui.colors.ink
    }
}

/// Says whether somebody is picked, at the end of their row.
fn mark<'a>(ui: &Ui, is_chosen: bool) -> Element<'a, Message> {
    let mark = if is_chosen {
        icons::CHECK.view(21.0, ui.colors.line)
    } else {
        icons::PLUS.view(19.0, ui.colors.faint)
    };
    container(mark).center_x(24.0).into()
}

fn candidate<'a>(app: &'a App, person: &Person, is_chosen: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = Line::new(app.name(person.id)).font(NAME);
    let name = name.color(picked(ui, is_chosen)).fill(ui.start());
    let texts = Column::new().push(name).push(
        Line::new(availability_text(ui, Some(person)))
            .size(size::SMALL)
            .color(colors.muted)
            .fill(ui.start()),
    );
    let row = ui.row([
        standing(app, None, person.id, 34.0).width(48.0).into(),
        texts.into(),
        mark(ui, is_chosen),
    ]);
    Tile::new(row.spacing(12.0), Look::row(colors))
        .height(ONE)
        .padding([0.0, SIDE])
        .width(Fill)
        .on_press(Message::Dialog(Action::Toggle(person.id)))
        .into()
}
