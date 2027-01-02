//! Everything about the open conversation besides its messages. It unrolls below
//! its name.

use std::cmp::Reverse;
use std::time::Duration;

use iced::Fill;
use iced::widget::{Column, Space, container};
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{Right, RoleId};
use lanlah_engine::{Conversation, Interest, Kind, Person};

use super::{COLUMN, Deed, bridge, connections, keeping, listed, plain_letter, slow, standing};
use crate::app::chat::Chat;
use crate::app::dialog::{self, Question};
use crate::app::rights::{self, About};
use crate::app::{App, Menu, Message};
use crate::ui::controls::{SMALL, Side, icon_button, link, tip};
use crate::ui::floating::Place;
use crate::ui::fold::named;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::pile::Pile;
use crate::ui::theme::{MEDIUM, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, filled, icons};

type Content<'a> = Pile<'a, Message>;

pub(super) fn view<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let info = &chat.info;
    let content = match info.kind {
        Kind::Direct(peer) => person(app, chat, peer),
        Kind::Group { .. } => group(app, chat),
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
    let content = container(content).padding(ui.pad(5.0, 22.0, 5.0, 18.0 + COLUMN + 14.0));
    named(phrase, content)
}

fn person<'a>(app: &'a App, chat: &Chat, peer: PeerId) -> Content<'a> {
    let ui = &app.ui;
    let info = &chat.info;
    let person = app.people.get(&peer);
    let mut content = Pile::new();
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
        if let Some(connection) = app.connection_of(peer) {
            let mut parts = vec![connections::network(app, peer, connection)];
            parts.extend(connections::ping_of(app, peer));
            let line = ui.paragraph(parts.join(" · "), size::BODY, ui.colors.ink);
            let line = labelled(ui, Phrase::Connection, line);
            let tile = Tile::new(line, Look::row(&ui.colors))
                .width(Fill)
                .selected(matches!(app.menu, Some((Menu::Connection(_), _))))
                .on_press_at(move |area| {
                    Message::OpenMenu(Menu::Connection(peer), Place::Beside(area))
                });
            content = content.push(named(Phrase::Connection, tile));
        }
    }
    let id = peer.to_string();
    let copy = icon_button(ui, icons::COPY, SMALL).on_press(Message::Copy(id.clone()));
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
            .push(entry(
                ui,
                Phrase::Nickname,
                Deed::new(icons::PENCIL, Phrase::Nickname, nickname),
            ))
            .push(entry(ui, Phrase::AddFavorite, favorite(person)));
    }
    content
        .push(pinned(app))
        .push(entry(ui, Phrase::Mute, mute(info)))
        .extend(keeping::rows(app, chat))
        .push(named("apart", apart(ui)))
        .push(entry(ui, Phrase::ClearHistory, clear(info)))
        .push(entry(ui, Phrase::Block, block(app, peer)))
}

/// Something that can be done. It keeps its name when it becomes the opposite of itself.
fn entry<'a>(ui: &Ui, name: Phrase, deed: Deed) -> Element<'a, Message> {
    named(name, deed.in_list(ui))
}

/// Opens the messages that were pinned.
fn pinned<'a>(app: &App) -> Element<'a, Message> {
    let ui = &app.ui;
    let label = ui.say(Phrase::PinnedMessages);
    let row = listed(ui, icons::PIN, label, ui.colors.muted, ui.colors.ink)
        .selected(matches!(app.menu, Some((Menu::Pinned, _))))
        .on_press_at(|area| Message::OpenMenu(Menu::Pinned, Place::Beside(area)));
    named(Phrase::PinnedMessages, row)
}

/// Keeps somebody at the top of the lists, or not any more.
pub(super) fn favorite(person: &Person) -> Deed {
    let is_favorite = person.preferences.favorite;
    let (icon, phrase) = if is_favorite {
        (icons::STAR_FILLED, Phrase::RemoveFavorite)
    } else {
        (icons::STAR, Phrase::AddFavorite)
    };
    let change = Message::SetFavorite(person.id, !is_favorite);
    Deed::new(icon, phrase, change).marked(is_favorite)
}

/// Silences a conversation, or not any more.
pub(super) fn mute(info: &Conversation) -> Deed {
    let (icon, phrase, interest) = if info.interest == Interest::Nothing {
        (icons::BELL_OFF, Phrase::Unmute, Interest::Everything)
    } else {
        (icons::BELL, Phrase::Mute, Interest::Nothing)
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
    // Nothing is left of a group that the user has left.
    let (phrase, question) = if matches!(info.kind, Kind::Group { .. }) && !info.joined {
        (Phrase::RemoveGroup, Question::Discard(info.id))
    } else {
        (Phrase::ClearHistory, Question::Clear(info.id))
    };
    let ask = Message::Dialog(dialog::Action::Ask(question));
    Deed::bad(icons::TRASH_2, phrase, ask)
}

/// Removes somebody from the list who is not there. It asks first if there is a conversation to lose.
pub(super) fn remove(app: &App, peer: PeerId) -> Option<Deed> {
    let person = app.people.get(&peer)?;
    if person.availability().is_some() || app.is_blocked(peer) {
        return None;
    }
    let chat = app.chats.get(&ConversationId::direct(app.me, peer));
    let message = if chat.is_some_and(|chat| chat.info.preview.is_some()) {
        Message::Dialog(dialog::Action::Ask(Question::Remove(peer)))
    } else {
        Message::Remove(peer)
    };
    Some(Deed::bad(icons::USER_X, Phrase::RemovePerson, message))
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

/// Asks whether to leave a group. Whoever looks after it alone should know what that means.
pub(super) fn leave(app: &App, info: &Conversation) -> Deed {
    let question = if app.is_last_owner(info.id) {
        Question::LeaveAlone(info.id)
    } else {
        Question::Leave(info.id)
    };
    let ask = Message::Dialog(dialog::Action::Ask(question));
    Deed::bad(icons::LOG_OUT, Phrase::LeaveGroup, ask)
}

/// What the user can change about a group, alone or with a vote.
pub(super) fn change(app: &App, info: &Conversation) -> Vec<Deed> {
    let group = info.id;
    let can = |right| info.joined && app.way_to(group, right).is_some();
    let edit = Message::Dialog(dialog::Action::EditGroup(group));
    let edit = Deed::new(icons::PENCIL, Phrase::EditGroup, edit);
    let add = Message::Dialog(dialog::Action::AddPeople(group));
    let add = Deed::new(icons::USER_PLUS, Phrase::AddPeople, add);
    let edit = can(Right::Look).then_some(edit);
    let add = can(Right::Add).then_some(add);
    edit.into_iter().chain(add).collect()
}

/// Shows who may do what.
pub(super) const fn rights(info: &Conversation) -> Deed {
    let about = About::Role(RoleId::MEMBER);
    let open = Message::Rights(rights::Action::Open(info.id, about));
    Deed::new(icons::USER_LOCK, Phrase::RightsTitle, open)
}

/// The name of a part of the details, and what belongs to all of it.
fn caption<'a>(ui: &Ui, text: String, end: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let text = Line::new(text)
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted)
        .fill(ui.start());
    let row = ui.row([text.into()].into_iter().chain(end));
    row.height(38.0)
        .padding(ui.pad(6.0, 22.0, 0.0, 24.0))
        .into()
}

/// A thin line. What is below it removes something.
fn apart<'a>(ui: &Ui) -> Element<'a, Message> {
    let line = Space::new().width(Fill).height(1.0);
    let line = container(line).style(filled(ui.colors.faint.scale_alpha(0.6)));
    container(line).padding([8.0, 24.0]).into()
}

/// Members that are shown at first.
const FIRST: usize = 5;

/// Everybody in a group. Those who are there come first, and among them whoever looks after it.
fn members(app: &App, chat: &Chat) -> Vec<PeerId> {
    let info = &chat.info;
    let charter = info.kind.charter();
    let rank = |peer: PeerId| {
        let role = charter.and_then(|charter| charter.role(charter.role_of(peer)));
        role.map_or(0, |role| role.rank)
    };
    let mut members: Vec<PeerId> = info.members.clone();
    members.sort_by_cached_key(|peer| {
        let is_away = app.availability_of(*peer).is_none();
        let name = app.name_in(info.id, *peer).to_lowercase();
        (is_away, Reverse(rank(*peer)), name, *peer)
    });
    members
}

fn group<'a>(app: &'a App, chat: &Chat) -> Content<'a> {
    let ui = &app.ui;
    let info = &chat.info;
    let can = |right| info.joined && app.way_to(info.id, right).is_some();
    let edit = can(Right::Look).then(|| {
        let edit = Message::Dialog(dialog::Action::EditGroup(info.id));
        entry(
            ui,
            Phrase::EditGroup,
            Deed::new(icons::PENCIL, Phrase::EditGroup, edit),
        )
    });
    let all = members(app, chat);
    let count = all.len();
    // One more would take no more room than to say that there is one.
    let is_short = count > FIRST + 1 && !app.all_members;
    let outdated = if chat.has_roles() {
        app.outdated(chat)
    } else {
        Vec::new()
    };
    let shown = all.into_iter().take(if is_short { FIRST } else { count });
    let shown = shown.map(|peer| {
        let is_outdated = outdated.contains(&peer);
        named(peer, member(app, chat, peer, is_outdated))
    });
    let add = can(Right::Add).then(|| {
        let add = Message::Dialog(dialog::Action::AddPeople(info.id));
        link(ui, ui.say(Phrase::Add), Some(add)).into()
    });
    let more = (count > FIRST + 1).then(|| {
        let (label, icon) = if is_short {
            let rest = Counted::Others.say(ui.lang, count - FIRST);
            (rest, icons::CHEVRON_DOWN)
        } else {
            (ui.say(Phrase::HideDetails).to_owned(), icons::CHEVRON_UP)
        };
        let row = listed(ui, icon, &label, ui.colors.muted, ui.colors.muted);
        named("more", row.on_press(Message::AllMembers))
    });
    let part = |phrase| named(phrase, caption(ui, ui.say(phrase).to_owned(), None));
    let content = Pile::new()
        .on(ui.colors.sheet)
        .push(part(Phrase::GroupPart))
        .push(edit)
        .push(interest(app, info))
        .push(pinned(app))
        .push(named(
            "members",
            caption(ui, Counted::Members.say(ui.lang, count), add),
        ))
        .extend(shown)
        .push(more)
        .push(orphans(app, chat).map(|text| named(Phrase::ElectHint, text)))
        .extend(exiles(app, chat))
        .push(part(Phrase::RulesPart))
        .push(entry(ui, Phrase::RightsTitle, rights(info)))
        .push(slow::row(app, chat))
        .extend(keeping::rows(app, chat))
        .push(named("apart", apart(ui)))
        .push(entry(ui, Phrase::ClearHistory, clear(info)));
    let leave = info
        .joined
        .then(|| entry(ui, Phrase::LeaveGroup, leave(app, info)));
    content.push(leave)
}

/// Says that nobody looks after the group any more, and what can be done about it.
fn orphans<'a>(app: &App, chat: &Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let since = app.orphaned_since(chat)?;
    let since = i18n::day_within(ui.lang, &i18n::local(since), &ui.now());
    let has_owners = chat.info.kind.charter()?.owners().is_empty();
    let text = if has_owners {
        ui.say(Phrase::NoOwner).to_owned()
    } else {
        ui.say(Phrase::OwnerSilent).replace("{a}", &since)
    };
    let text = format!("{text} {}", ui.say(Phrase::ElectHint));
    let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
    let padding = ui.pad(6.0, 22.0, 6.0, 18.0 + COLUMN + 14.0);
    Some(container(text).padding(padding).into())
}

/// Everybody who is kept out of a group, and until when.
fn exiles<'a>(app: &App, chat: &Chat) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    let group = chat.info.id;
    let Some((charter, moment)) = app.charter(group) else {
        return Vec::new();
    };
    let exiled = charter
        .offices()
        .filter(|(_, office)| office.is_exiled(moment));
    let mut exiled: Vec<_> = exiled
        .filter_map(|(peer, office)| Some((app.name_in(group, peer), peer, office.exile?)))
        .collect();
    exiled.sort_by_cached_key(|(name, peer, _)| (name.to_lowercase(), *peer));
    let rows = exiled.into_iter().map(|(name, peer, exile)| {
        let until = app.tell_orders(group, |teller| teller.until(exile.until));
        let until = until.unwrap_or_else(|| ui.say(Phrase::KeptOut).to_owned());
        let until = Line::new(until).size(size::SMALL).color(ui.colors.muted);
        let letter = plain_letter(app, group, peer, 23.0).width(COLUMN);
        let name = Line::new(name).font(NAME).color(ui.colors.muted);
        let back = app.way_with(group, peer, Right::Restrict).map(|_| {
            let action = rights::Action::LetIn(group, peer);
            let back = icon_button(ui, icons::USER_PLUS, 32.0).on_press(Message::Rights(action));
            tip(ui, back, ui.say(Phrase::LetIn), Side::Top)
        });
        let parts = [
            letter.color(ui.colors.faint).into(),
            name.fill(ui.start()).into(),
            until.into(),
        ];
        let row = ui.row(parts.into_iter().chain(back)).spacing(14.0);
        let row = row.height(42.0).padding(ui.pad(0.0, 22.0, 0.0, 18.0));
        named((Phrase::KeptOut, peer), row)
    });
    rows.collect()
}

fn member<'a>(app: &'a App, chat: &Chat, peer: PeerId, is_outdated: bool) -> Tile<'a, Message> {
    let ui = &app.ui;
    let name = if peer == app.me {
        let own = app.name_in(chat.info.id, peer);
        format!("{} ({})", i18n::embed(&own), ui.say(Phrase::You))
    } else {
        app.name_in(chat.info.id, peer)
    };
    // What somebody is stands below their name, so that a long one still fits.
    let role = app.special_role(chat, peer).map(|role| {
        let role = Line::new(role).size(size::TINY).color(ui.colors.muted);
        role.fill(ui.start())
    });
    let name = Line::new(name).font(NAME).fill(ui.start());
    let mut parts = vec![
        standing(app, chat.info.id, peer, 23.0).width(COLUMN).into(),
        Column::new().push(name).push(role).into(),
    ];
    if is_outdated {
        let mark = icons::SHIELD_ALERT.view(16.0, ui.colors.muted);
        let text = i18n::tell(
            ui.lang,
            Phrase::OlderVersion,
            &app.name_in(chat.info.id, peer),
            "",
        );
        parts.push(tip(ui, mark, text, Side::Top));
    }
    parts.extend(bridge::passed_on(app, peer, Side::Top));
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
