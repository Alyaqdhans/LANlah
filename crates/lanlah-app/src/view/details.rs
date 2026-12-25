//! Everything about the open conversation besides its messages.

use std::time::Duration;

use iced::widget::{Column, Space, container};
use iced::{Center, Fill, Padding};
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Conversation, Kind, Person};

use super::{
    HEADER, action, availability_text, avatar_with_status, conversation_avatar, dangerous_action,
    network_label,
};
use crate::app::dialog::{self, Question};
use crate::app::{App, Menu, Message, Talk};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::theme::{MEDIUM, MONO, SEMIBOLD, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, icons};

const WIDTH: f32 = 300.0;

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let Some(chat) = app.current() else {
        return crate::ui::gap();
    };
    let info = &chat.info;
    let content = match info.kind {
        Kind::Direct(peer) => person(app, info, peer),
        Kind::Group { owner, .. } => group(app, info, owner),
    };
    let title = Line::new(ui.say(Phrase::Details))
        .font(SEMIBOLD)
        .fill(ui.start());
    let close = icon_button(ui, icons::X, 32.0).on_press(Message::Talk(Talk::ToggleDetails));
    let header = ui
        .row([
            title.into(),
            tip(ui, close, ui.say(Phrase::Close), Side::Bottom),
        ])
        .height(HEADER)
        .padding(ui.pad(0.0, 12.0, 0.0, 20.0));
    let page = List::page(
        ui,
        list::key(info.id.as_bytes()),
        content.padding([18.0, 0.0]),
    );
    let window = ui.colors.window;
    container(Column::new().push(header).push(ui.divider()).push(page))
        .width(WIDTH)
        .height(Fill)
        .style(move |_| container::background(window))
        .into()
}

type Content<'a> = Column<'a, Message, iced::Theme, crate::render::Renderer>;

/// The picture, name and a line about it.
fn head<'a>(app: &'a App, info: &Conversation, about: String) -> Content<'a> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.conversation_name(info);
    Column::new()
        .push(conversation_avatar(app, info, 84.0, colors.window))
        .push(Space::new().height(12.0))
        .push(ui.centered(name, size::TITLE + 1.0, SEMIBOLD, colors.text))
        .push(ui.centered(about, size::SMALL, crate::ui::theme::SANS, colors.muted))
        .push(Space::new().height(12.0))
        .align_x(Center)
        .width(Fill)
}

/// A value with its name above it.
fn labelled<'a>(
    ui: &Ui,
    phrase: Phrase,
    value: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let label = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted);
    let content = Column::new()
        .push(label.fill(ui.start()))
        .push(value)
        .spacing(2.0);
    container(content).padding([8.0, 20.0]).into()
}

fn separator<'a>(ui: &Ui) -> Element<'a, Message> {
    container(ui.divider()).padding([10.0, 20.0]).into()
}

fn inset(row: Tile<'_, Message>) -> Element<'_, Message> {
    container(row.width(Fill)).padding([0.0, 10.0]).into()
}

fn person<'a>(app: &'a App, info: &Conversation, peer: PeerId) -> Content<'a> {
    let ui = &app.ui;
    let person = app.people.get(&peer);
    let mut content = head(app, info, availability_text(ui, person));

    if let Some(person) = person {
        let own_name = &person.profile.name;
        if !own_name.is_empty() && *own_name != person.name() {
            let line = Line::new(own_name.as_str()).fill(ui.start());
            content = content.push(labelled(ui, Phrase::Name, line));
        }
        if !person.profile.about.is_empty() {
            let text = person.profile.about.as_str();
            let about = ui.paragraph(text, size::BODY, ui.colors.text);
            content = content.push(labelled(ui, Phrase::About, about));
        }
        if let Some(connection) = person.connection {
            let mut parts = vec![network_label(ui, connection.kind).to_owned()];
            let address = connection.address.ip().to_canonical().to_string();
            parts.push(i18n::isolate(&address));
            if let Some(quality) = app.quality.get(&peer) {
                parts.push(i18n::isolate(&milliseconds(quality.round_trip)));
            }
            let line = ui.paragraph(parts.join(" · "), size::BODY, ui.colors.text);
            content = content.push(labelled(ui, Phrase::Connection, line));
        }
    }
    let id = peer.to_string();
    let copy = icon_button(ui, icons::COPY, 28.0).on_press(Message::Copy(id.clone()));
    let value = ui
        .row([
            Line::new(id)
                .font(MONO)
                .size(size::SMALL)
                .fill(ui.start())
                .into(),
            tip(ui, copy, ui.say(Phrase::CopyId), Side::Top),
        ])
        .spacing(6.0);
    content = content
        .push(labelled(ui, Phrase::Identity, value))
        .push(separator(ui));

    if let Some(person) = person {
        let nickname = Message::Dialog(dialog::Action::Nickname(peer));
        content = content.push(inset(action(ui, icons::PENCIL, Phrase::Nickname, nickname)));
        content = content.push(inset(favorite(ui, person)));
    }
    content = content.push(inset(mute(ui, info)));
    let clear = Message::Dialog(dialog::Action::Ask(Question::Clear(info.id)));
    content = content.push(inset(action(
        ui,
        icons::TRASH_2,
        Phrase::ClearHistory,
        clear,
    )));
    content.push(inset(block(app, peer)))
}

/// Keeps somebody at the top of the lists, or not any more.
pub(super) fn favorite<'a>(ui: &Ui, person: &Person) -> Tile<'a, Message> {
    let is_favorite = person.preferences.favorite;
    let (icon, phrase) = if is_favorite {
        (icons::STAR_OFF, Phrase::RemoveFavorite)
    } else {
        (icons::STAR, Phrase::AddFavorite)
    };
    action(
        ui,
        icon,
        phrase,
        Message::SetFavorite(person.id, !is_favorite),
    )
}

/// Silences a conversation, or not any more.
pub(super) fn mute<'a>(ui: &Ui, info: &Conversation) -> Tile<'a, Message> {
    let (icon, phrase) = if info.muted {
        (icons::BELL, Phrase::Unmute)
    } else {
        (icons::BELL_OFF, Phrase::Mute)
    };
    action(ui, icon, phrase, Message::SetMuted(info.id, !info.muted))
}

/// Blocks somebody, or not any more.
pub(super) fn block<'a>(app: &App, peer: PeerId) -> Tile<'a, Message> {
    let ui = &app.ui;
    if app.is_blocked(peer) {
        action(ui, icons::BAN, Phrase::Unblock, Message::Unblock(peer))
    } else {
        let ask = Message::Dialog(dialog::Action::Ask(Question::Block(peer)));
        dangerous_action(ui, icons::BAN, Phrase::Block, ask)
    }
}

fn group<'a>(app: &'a App, info: &Conversation, owner: PeerId) -> Content<'a> {
    let ui = &app.ui;
    let about = Counted::Members.say(ui.lang, info.members.len());
    let mut content = head(app, info, about);
    if info.joined {
        let edit = Message::Dialog(dialog::Action::EditGroup(info.id));
        let add = Message::Dialog(dialog::Action::AddPeople(info.id));
        content = content
            .push(inset(action(ui, icons::PENCIL, Phrase::EditGroup, edit)))
            .push(inset(action(ui, icons::USER_PLUS, Phrase::AddPeople, add)));
    }
    content = content.push(inset(mute(ui, info))).push(separator(ui));

    let mut members: Vec<PeerId> = info.members.clone();
    members.sort_by_cached_key(|peer| {
        let is_away = *peer != app.me
            && app
                .people
                .get(peer)
                .and_then(Person::availability)
                .is_none();
        (is_away, app.name(*peer).to_lowercase(), *peer)
    });
    let label = Line::new(ui.say(Phrase::Members))
        .size(size::SMALL)
        .font(MEDIUM);
    let label = label.color(ui.colors.muted).fill(ui.start());
    content = content
        .push(container(label).padding(Padding::from([0.0, 20.0]).bottom(4.0)))
        .extend(
            members
                .into_iter()
                .map(|peer| inset(member(app, peer, peer == owner))),
        )
        .push(separator(ui));

    let clear = Message::Dialog(dialog::Action::Ask(Question::Clear(info.id)));
    content = content.push(inset(action(
        ui,
        icons::TRASH_2,
        Phrase::ClearHistory,
        clear,
    )));
    if info.joined {
        let leave = Message::Dialog(dialog::Action::Ask(Question::Leave(info.id)));
        let leave = dangerous_action(ui, icons::LOG_OUT, Phrase::LeaveGroup, leave);
        content = content.push(inset(leave));
    }
    content
}

fn member(app: &App, peer: PeerId, is_owner: bool) -> Tile<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = if peer == app.me {
        format!("{} ({})", i18n::embed(&app.name(peer)), ui.say(Phrase::You))
    } else {
        app.name(peer)
    };
    let mut parts = vec![
        avatar_with_status(app, peer, 32.0, colors.window).into(),
        Line::new(name).font(MEDIUM).fill(ui.start()).into(),
    ];
    if is_owner {
        let crown = icons::CROWN.view(15.0, colors.warning);
        parts.push(tip(ui, crown, ui.say(Phrase::Owner), Side::Top));
    }
    Tile::new(ui.row(parts).spacing(10.0), Look::row(colors))
        .padding([5.0, 10.0])
        .selected(matches!(&app.menu, Some((Menu::Person(open), _)) if *open == peer))
        .on_press_at(move |area| Message::OpenMenu(Menu::Person(peer), Place::Beside(area)))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(peer), Place::At(at)))
}

/// A delay as people read it.
fn milliseconds(delay: Duration) -> String {
    let milliseconds = delay.as_secs_f32() * 1000.0;
    if milliseconds < 9.95 {
        format!("{milliseconds:.1} ms")
    } else {
        format!("{milliseconds:.0} ms")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_are_short() {
        assert_eq!(milliseconds(Duration::from_micros(870)), "0.9 ms");
        assert_eq!(milliseconds(Duration::from_micros(12_400)), "12 ms");
        assert_eq!(milliseconds(Duration::from_millis(230)), "230 ms");
    }
}
