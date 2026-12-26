//! Everything about the open conversation besides its messages. It unrolls below
//! its name.

use std::time::Duration;

use iced::Fill;
use iced::widget::{Column, Space, container};
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Conversation, Interest, Kind, Person};

use super::{COLUMN, Deed, connections, keeping, listed, network_label, standing};
use crate::app::chat::Chat;
use crate::app::dialog::{self, Question};
use crate::app::{App, Menu, Message};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::{MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, icons};

type Content<'a> = Column<'a, Message, iced::Theme, crate::render::Renderer>;

pub(super) fn view<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let info = &chat.info;
    let content = match info.kind {
        Kind::Direct(peer) => person(app, chat, peer),
        Kind::Group { owner, .. } => group(app, chat, owner),
    };
    content.push(Space::new().height(10.0)).width(Fill).into()
}

/// A value with its name above it, below the name of the conversation.
fn labelled<'a>(
    ui: &Ui,
    phrase: Phrase,
    value: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let label = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let content = Column::new().push(label.fill(ui.start())).push(value);
    container(content)
        .padding(ui.pad(5.0, 22.0, 5.0, 18.0 + COLUMN + 14.0))
        .into()
}

fn person<'a>(app: &'a App, chat: &Chat, peer: PeerId) -> Content<'a> {
    let ui = &app.ui;
    let info = &chat.info;
    let person = app.people.get(&peer);
    let mut content = Column::new();
    if let Some(person) = person {
        let own_name = &person.profile.name;
        if !own_name.is_empty() && *own_name != person.name() {
            let line = Line::new(own_name.as_str()).fill(ui.start());
            content = content.push(labelled(ui, Phrase::Name, line));
        }
        if !person.profile.about.is_empty() {
            let text = person.profile.about.as_str();
            let about = ui.paragraph(text, size::BODY, ui.colors.ink);
            content = content.push(labelled(ui, Phrase::About, about));
        }
        if let Some(connection) = &person.connection {
            let mut parts = vec![network_label(ui, connection.kind).to_owned()];
            let address = connection.address.ip().to_canonical().to_string();
            parts.push(i18n::isolate(&address));
            parts.extend(connections::ping_of(app, peer));
            let line = ui.paragraph(parts.join(" · "), size::BODY, ui.colors.ink);
            let line = labelled(ui, Phrase::Connection, line);
            let tile = Tile::new(line, Look::row(&ui.colors))
                .width(Fill)
                .selected(matches!(app.menu, Some((Menu::Connection(_), _))))
                .on_press_at(move |area| {
                    Message::OpenMenu(Menu::Connection(peer), Place::Beside(area))
                });
            content = content.push(tile);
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
        .push(Space::new().height(6.0));

    if let Some(person) = person {
        let nickname = Message::Dialog(dialog::Action::Nickname(peer));
        content = content
            .push(Deed::new(icons::PENCIL, Phrase::Nickname, nickname).in_list(ui))
            .push(favorite(person).in_list(ui));
    }
    content
        .push(pinned(app))
        .push(mute(info).in_list(ui))
        .extend(keeping::rows(app, chat))
        .push(clear(info).in_list(ui))
        .push(block(app, peer).in_list(ui))
}

/// Opens the messages that were pinned.
fn pinned<'a>(app: &App) -> Element<'a, Message> {
    let ui = &app.ui;
    let label = ui.say(Phrase::PinnedMessages);
    listed(ui, icons::PIN, label, ui.colors.muted, ui.colors.ink)
        .selected(matches!(app.menu, Some((Menu::Pinned, _))))
        .on_press_at(|area| Message::OpenMenu(Menu::Pinned, Place::Beside(area)))
        .into()
}

/// Keeps somebody at the top of the lists, or not any more.
pub(super) fn favorite(person: &Person) -> Deed {
    let is_favorite = person.preferences.favorite;
    let (icon, phrase) = if is_favorite {
        (icons::STAR_OFF, Phrase::RemoveFavorite)
    } else {
        (icons::STAR, Phrase::AddFavorite)
    };
    Deed::new(icon, phrase, Message::SetFavorite(person.id, !is_favorite))
}

/// Silences a conversation, or not any more.
pub(super) fn mute(info: &Conversation) -> Deed {
    let (icon, phrase, interest) = if info.interest == Interest::Nothing {
        (icons::BELL, Phrase::Unmute, Interest::Everything)
    } else {
        (icons::BELL_OFF, Phrase::Mute, Interest::Nothing)
    };
    Deed::new(icon, phrase, Message::SetInterest(info.id, interest))
}

/// What the user wants to be told about a group.
fn interest<'a>(app: &'a App, info: &Conversation) -> Element<'a, Message> {
    let icon = if info.interest == Interest::Nothing {
        icons::BELL_OFF
    } else {
        icons::BELL
    };
    let value = keeping::value(
        &app.ui,
        app.ui.say(interest_phrase(info.interest)).to_owned(),
    );
    let menu = Menu::Interest(info.id);
    keeping::row(app, icon, Phrase::PageNotices, Some(value), menu)
}

/// What somebody wants to be told, in a few words.
pub(super) const fn interest_phrase(interest: Interest) -> Phrase {
    match interest {
        Interest::Everything => Phrase::FetchEverything,
        Interest::Personal => Phrase::InterestPersonal,
        Interest::Nothing => Phrase::FetchNothing,
    }
}

/// Asks whether to forget all messages.
pub(super) fn clear(info: &Conversation) -> Deed {
    let ask = Message::Dialog(dialog::Action::Ask(Question::Clear(info.id)));
    Deed::new(icons::TRASH_2, Phrase::ClearHistory, ask)
}

/// Blocks somebody, or not any more.
pub(super) fn block(app: &App, peer: PeerId) -> Deed {
    if app.is_blocked(peer) {
        Deed::new(icons::BAN, Phrase::Unblock, Message::Unblock(peer))
    } else {
        let ask = Message::Dialog(dialog::Action::Ask(Question::Block(peer)));
        Deed::bad(icons::BAN, Phrase::Block, ask)
    }
}

/// Asks whether to leave a group.
pub(super) fn leave(info: &Conversation) -> Deed {
    let ask = Message::Dialog(dialog::Action::Ask(Question::Leave(info.id)));
    Deed::bad(icons::LOG_OUT, Phrase::LeaveGroup, ask)
}

/// What the members of a group can change about it.
pub(super) fn change(info: &Conversation) -> [Deed; 2] {
    let edit = Message::Dialog(dialog::Action::EditGroup(info.id));
    let add = Message::Dialog(dialog::Action::AddPeople(info.id));
    [
        Deed::new(icons::PENCIL, Phrase::EditGroup, edit),
        Deed::new(icons::USER_PLUS, Phrase::AddPeople, add),
    ]
}

fn group<'a>(app: &'a App, chat: &Chat, owner: PeerId) -> Content<'a> {
    let ui = &app.ui;
    let info = &chat.info;
    let mut content = Column::new();
    if info.joined {
        content = content.extend(change(info).map(|deed| deed.in_list(ui)));
    }
    content = content
        .push(pinned(app))
        .push(interest(app, info))
        .push(Space::new().height(8.0));

    let mut members: Vec<PeerId> = info.members.clone();
    members.sort_by_cached_key(|peer| {
        let is_away = app.availability_of(*peer).is_none();
        (is_away, app.name(*peer).to_lowercase(), *peer)
    });
    content = content
        .extend(
            members
                .into_iter()
                .map(|peer| member(app, peer, peer == owner).into()),
        )
        .push(Space::new().height(8.0))
        .extend(keeping::rows(app, chat))
        .push(clear(info).in_list(ui));
    if info.joined {
        content = content.push(leave(info).in_list(ui));
    }
    content
}

fn member(app: &App, peer: PeerId, is_owner: bool) -> Tile<'_, Message> {
    let ui = &app.ui;
    let name = if peer == app.me {
        format!("{} ({})", i18n::embed(&app.name(peer)), ui.say(Phrase::You))
    } else {
        app.name(peer)
    };
    let mut parts = vec![
        standing(app, peer, 23.0).width(COLUMN).into(),
        Line::new(name).font(NAME).fill(ui.start()).into(),
    ];
    if is_owner {
        let crown = icons::CROWN.view(16.0, ui.colors.muted);
        parts.push(tip(ui, crown, ui.say(Phrase::Owner), Side::Top));
    }
    if let Some(time) = connections::ping_of(app, peer) {
        let time = Line::new(time).size(size::SMALL).color(ui.colors.muted);
        parts.push(time.into());
    }
    Tile::new(ui.row(parts).spacing(14.0), Look::row(&ui.colors))
        .height(42.0)
        .padding(ui.pad(0.0, 22.0, 0.0, 18.0))
        .width(Fill)
        .selected(matches!(&app.menu, Some((Menu::Person(open), _)) if *open == peer))
        .on_press_at(move |area| Message::OpenMenu(Menu::Person(peer), Place::Beside(area)))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(peer), Place::At(at)))
}

/// A delay as people read it.
pub(super) fn milliseconds(delay: Duration) -> String {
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
