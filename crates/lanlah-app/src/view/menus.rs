//! Menus that open next to what they are about.

use emojis::{Emoji, Group};
use iced::widget::{Column, Space, container};
use iced::{Center, Fill, Shrink};
use jiff::ZonedDateTime;
use lanlah_engine::Kind;
use lanlah_engine::settings::Backend;
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};

use super::{
    action, availability_phrase, availability_text, avatar, avatar_with_status, choice,
    dangerous_action, details, field, nothing, status_color,
};
use crate::app::chat::Post;
use crate::app::dialog::{self, Dialog, Question};
use crate::app::preferences::{self, Change, Page};
use crate::app::{App, Editing, EmojiFor, FieldName, Menu, Message, Talk};
use crate::ui::controls::{Side, boxed, icon_button, sheet, tip};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::markup;
use crate::ui::theme::{EMOJI, MEDIUM, SEMIBOLD, radius, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, filled, fonts, icons};

/// Width of ordinary menus.
const WIDTH: f32 = 216.0;
/// Reactions at the top of the menu of a message.
const REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🔥"];
/// Emoji next to each other.
const COLUMNS: usize = 8;
/// Room for one emoji.
const CELL: f32 = 40.0;
/// Results of a search for emoji.
const MATCHES: usize = 160;

type Items<'a> = Vec<Element<'a, Message>>;

pub(super) fn view<'a>(app: &'a App, menu: &'a Menu, place: Place) -> Element<'a, Message> {
    let ui = &app.ui;
    let items = match menu {
        Menu::Message(id) => message(app, *id),
        Menu::Person(peer) => person(app, *peer),
        Menu::Conversation(id) => conversation(app, *id),
        Menu::Availability => availability(app),
        Menu::Field(name) => editing(app, *name),
        Menu::Link(link) => vec![
            action(
                ui,
                icons::EXTERNAL_LINK,
                Phrase::OpenLink,
                Message::OpenLink(link.clone()),
            )
            .into(),
            action(
                ui,
                icons::COPY,
                Phrase::CopyLink,
                Message::Copy(link.clone()),
            )
            .into(),
        ],
        Menu::Emoji(purpose) => vec![emoji(app, *purpose)],
        Menu::Pinned => vec![pinned(app)],
        Menu::Backend => backends(app),
    };
    let width = match menu {
        Menu::Emoji(_) | Menu::Pinned => Shrink,
        _ => WIDTH.into(),
    };
    let content = Column::with_children(items).spacing(1.0).width(width);
    let menu = sheet(ui, content).padding(6.0);
    Floating::new(menu, place, ui.rtl())
        .on_dismiss(Message::CloseMenu)
        .into()
}

fn separator<'a>(ui: &Ui) -> Element<'a, Message> {
    container(ui.divider()).padding([5.0, 4.0]).into()
}

fn message(app: &App, id: OpId) -> Items<'_> {
    let ui = &app.ui;
    let Some((chat, post)) = app.current().and_then(|chat| Some((chat, chat.post(id)?))) else {
        return Vec::new();
    };
    let entry = &post.entry;
    let is_mine = entry.author == app.me;
    let may_delete =
        is_mine || matches!(chat.info.kind, Kind::Group { owner, .. } if owner == app.me);
    let talk = Message::Talk;

    let mut items = Vec::new();
    if chat.info.joined {
        let quick = REACTIONS.map(|emoji| {
            let mut reactions = entry.reactions.iter();
            let is_chosen = reactions.any(|r| r.emoji == emoji && r.peers.contains(&app.me));
            let react = Talk::React(id, emoji.to_owned(), !is_chosen);
            cell(ui, emoji, 32.0, talk(react))
                .selected(is_chosen)
                .into()
        });
        items.push(ui.row(quick).spacing(2.0).into());
        items.push(separator(ui));
        let reply = if ui.rtl() {
            icons::UNDO_2
        } else {
            icons::REPLY
        };
        items.push(action(ui, reply, Phrase::Reply, talk(Talk::Answer(id))).into());
        if is_mine {
            items.push(action(ui, icons::PENCIL, Phrase::Edit, talk(Talk::Correct(id))).into());
        }
        let (pin, phrase) = if entry.pinned {
            (icons::PIN_OFF, Phrase::Unpin)
        } else {
            (icons::PIN, Phrase::Pin)
        };
        items.push(action(ui, pin, phrase, talk(Talk::Pin(id, !entry.pinned))).into());
    }
    let text = post.text().unwrap_or_default().to_owned();
    items.push(action(ui, icons::COPY, Phrase::CopyText, Message::Copy(text)).into());
    if may_delete && chat.info.joined {
        items.push(separator(ui));
        let ask = dialog::Action::Ask(Question::DeleteMessage(chat.info.id, id));
        let delete = dangerous_action(ui, icons::TRASH_2, Phrase::Delete, Message::Dialog(ask));
        items.push(delete.into());
    }
    items
}

fn person(app: &App, peer: PeerId) -> Items<'_> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let person = app.people.get(&peer);
    let is_me = peer == app.me;
    let status = if is_me {
        ui.say(availability_phrase(Some(app.availability)))
            .to_owned()
    } else {
        availability_text(ui, person)
    };
    let texts = Column::new()
        .push(Line::new(app.name(peer)).font(SEMIBOLD).fill(ui.start()))
        .push(
            Line::new(status)
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        );
    let picture = avatar_with_status(app, peer, 42.0, colors.floating);
    let head = ui
        .row([picture.into(), texts.into()])
        .spacing(11.0)
        .padding([6.0, 8.0]);
    let mut items: Items<'_> = vec![head.into()];
    let about = if is_me {
        app.settings.profile.about.as_str()
    } else {
        person.map_or("", |person| &person.profile.about)
    };
    if !about.is_empty() {
        let text = ui.paragraph(about, size::SMALL, colors.muted);
        items.push(container(text).padding([2.0, 8.0]).into());
    }
    items.push(separator(ui));
    if is_me {
        let open = Message::Preferences(preferences::Action::Open(Page::Profile));
        items.push(action(ui, icons::PENCIL, Phrase::PageProfile, open).into());
        return items;
    }

    let meet = Message::Meet(peer);
    items.push(action(ui, icons::MESSAGE_CIRCLE, Phrase::SendMessage, meet).into());
    if let Some(person) = person {
        let nickname = Message::Dialog(dialog::Action::Nickname(peer));
        items.push(action(ui, icons::PENCIL, Phrase::Nickname, nickname).into());
        items.push(details::favorite(ui, person).into());
    }
    let copy = Message::Copy(peer.to_string());
    items.push(action(ui, icons::KEY_ROUND, Phrase::CopyId, copy).into());
    items.push(separator(ui));
    if let Some(chat) = app.current()
        && matches!(chat.info.kind, Kind::Group { owner, .. } if owner == app.me)
        && chat.info.members.contains(&peer)
    {
        let ask = Message::Dialog(dialog::Action::Ask(Question::RemoveMember(
            chat.info.id,
            peer,
        )));
        let remove = dangerous_action(ui, icons::USER_MINUS, Phrase::RemoveFromGroup, ask);
        items.push(remove.into());
    }
    items.push(details::block(app, peer).into());
    items
}

fn conversation(app: &App, id: ConversationId) -> Items<'_> {
    let ui = &app.ui;
    let Some(chat) = app.chats.get(&id) else {
        return Vec::new();
    };
    let info = &chat.info;
    let ask = |question| Message::Dialog(dialog::Action::Ask(question));
    let mut items: Items<'_> = Vec::new();
    match info.kind {
        Kind::Direct(peer) => {
            if let Some(person) = app.people.get(&peer) {
                let nickname = Message::Dialog(dialog::Action::Nickname(peer));
                items.push(action(ui, icons::PENCIL, Phrase::Nickname, nickname).into());
                items.push(details::favorite(ui, person).into());
            }
        }
        Kind::Group { .. } if info.joined => {
            let edit = Message::Dialog(dialog::Action::EditGroup(id));
            let add = Message::Dialog(dialog::Action::AddPeople(id));
            items.push(action(ui, icons::PENCIL, Phrase::EditGroup, edit).into());
            items.push(action(ui, icons::USER_PLUS, Phrase::AddPeople, add).into());
        }
        Kind::Group { .. } => {}
    }
    items.push(details::mute(ui, info).into());
    items.push(separator(ui));
    let clear = ask(Question::Clear(id));
    items.push(action(ui, icons::TRASH_2, Phrase::ClearHistory, clear).into());
    match info.kind {
        Kind::Direct(peer) => items.push(details::block(app, peer).into()),
        Kind::Group { .. } if info.joined => {
            let leave = ask(Question::Leave(id));
            items.push(dangerous_action(ui, icons::LOG_OUT, Phrase::LeaveGroup, leave).into());
        }
        Kind::Group { .. } => {}
    }
    items
}

/// A row that shows whether it is the one that applies.
fn option<'a>(ui: &Ui, label: &str, is_chosen: bool, message: Message) -> Tile<'a, Message> {
    let colors = &ui.colors;
    let mark = if is_chosen {
        colors.accent_text
    } else {
        iced::Color::TRANSPARENT
    };
    choice(ui, icons::CHECK.view(17.0, mark), label, colors.text).on_press(message)
}

fn availability(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let offered = [
        Availability::Online,
        Availability::Idle,
        Availability::Busy,
        Availability::Hidden,
    ];
    let rows = offered.map(|availability| {
        let dot = container(Space::new().width(10.0).height(10.0)).style(filled(
            status_color(ui, Some(availability)),
            5.0,
            None,
        ));
        let label = ui.say(availability_phrase(Some(availability)));
        choice(ui, container(dot).center(17.0), label, ui.colors.text)
            .selected(app.availability == availability)
            .on_press(Message::SetAvailability(availability))
            .into()
    });
    rows.into()
}

fn editing(app: &App, name: FieldName) -> Items<'_> {
    let ui = &app.ui;
    let edit =
        |icon, phrase, editing| action(ui, icon, phrase, Message::Editing(name, editing)).into();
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
        option(ui, label, backend == current, Message::Preferences(change)).into()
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

pub(super) const fn backend_label(ui: &Ui, backend: Backend) -> &'static str {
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
    let look = Look {
        hovered: Some(ui.colors.active),
        pressed: Some(ui.colors.accent_soft),
        radius: radius::SMALL,
        ..Look::default()
    };
    Tile::new(
        Line::new(emoji).font(EMOJI).size((size * 0.56).round()),
        look,
    )
    .width(size)
    .height(size)
    .centered()
    .on_press(message)
}

fn emoji(app: &App, purpose: EmojiFor) -> Element<'_, Message> {
    let ui = &app.ui;
    let query = app.picker.query.text().trim().to_lowercase();
    let group = Group::iter().nth(app.picker.group);
    let found: Vec<&'static Emoji> = if query.is_empty() {
        let emojis = group.into_iter().flat_map(|group| group.emojis());
        emojis.filter(|emoji| fonts::draws(emoji)).collect()
    } else {
        let emojis = emojis::iter().filter(|emoji| fonts::draws(emoji));
        emojis
            .filter(|emoji| matches(emoji, &query))
            .take(MATCHES)
            .collect()
    };

    let pick = |emoji: &str| Message::PickEmoji(purpose, emoji.to_owned());
    let rows: Vec<_> = found
        .chunks(COLUMNS)
        .zip(0..)
        .map(|(emojis, key)| {
            let cells = emojis.iter().map(|emoji| {
                let cell = cell(ui, emoji.as_str(), CELL, pick(emoji.as_str()));
                Element::from(cell)
            });
            (key, ui.row(cells).into())
        })
        .collect();
    let width = CELL * COLUMNS as f32 + 14.0;
    let list: Element<'_, Message> = if rows.is_empty() {
        nothing(ui, icons::SEARCH, Phrase::NoResults, None)
    } else {
        let scope = if query.is_empty() {
            app.picker.group as u64
        } else {
            u64::MAX
        };
        List::new(ui, rows).scope(scope).into()
    };

    let tabs = Group::iter().enumerate().map(|(index, group)| {
        let sample = group.emojis().next().map_or("", Emoji::as_str);
        cell(ui, sample, (width - 8.0) / 9.0, Message::ShowEmoji(index))
            .height(34.0)
            .selected(query.is_empty() && index == app.picker.group)
            .into()
    });
    let mut content = Column::new().spacing(6.0).width(width);
    if let Some(search) = field(app, FieldName::Emoji) {
        content = content.push(boxed(ui, search.placeholder(ui.say(Phrase::Search))));
    }
    let emblem = app.dialog.as_ref().map(|dialog| match dialog {
        Dialog::NewGroup { emblem, .. } | Dialog::EditGroup { emblem, .. } => emblem.as_str(),
        _ => "",
    });
    if purpose == EmojiFor::Emblem && emblem.is_some_and(|emblem| !emblem.is_empty()) {
        content = content.push(action(ui, icons::X, Phrase::Remove, pick("")));
    }
    content
        .push(ui.row(tabs).spacing(1.0))
        .push(container(list).height(264.0))
        .into()
}

/// Whether every word of a search is part of what an emoji is called.
fn matches(emoji: &Emoji, query: &str) -> bool {
    let is_known = |word: &str| {
        emoji.name().to_lowercase().contains(word)
            || emoji.shortcodes().any(|shortcode| shortcode.contains(word))
    };
    emoji.as_str() == query || query.split_whitespace().all(is_known)
}

// --- Pinned messages ----------------------------------------------------------

fn pinned(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::PinnedMessages))
        .font(SEMIBOLD)
        .fill(ui.start());
    let mut content = Column::new()
        .push(container(title).padding([6.0, 8.0]))
        .push(Space::new().height(2.0))
        .width(360.0)
        .align_x(Center);
    let Some(chat) = app.current() else {
        return content.into();
    };
    // Until they have arrived, saying that there are none would be wrong.
    let Some(posts) = &chat.pinned else {
        return content.push(Space::new().height(60.0)).into();
    };
    let now = ZonedDateTime::now();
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
        nothing(ui, icons::PIN, Phrase::NothingPinned, None)
    } else {
        container(List::new(ui, rows).shrink().spacing(2.0))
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
    let time = i18n::short_time(ui.lang, ui.clock, &post.at, now);
    let mut first = vec![
        Line::new(app.name(author))
            .font(MEDIUM)
            .color(colors.person(app.hue(author)))
            .into(),
        Line::new(time)
            .size(size::TINY)
            .color(colors.faint)
            .fill(ui.start())
            .into(),
    ];
    if may_unpin {
        let unpin =
            icon_button(ui, icons::PIN_OFF, 26.0).on_press(Message::Talk(Talk::Pin(id, false)));
        first.push(tip(ui, unpin, ui.say(Phrase::Unpin), Side::Top));
    }
    let text = markup::plain(post.text().unwrap_or_default());
    let text: String = text.chars().take(280).collect();
    let texts = Column::new()
        .push(ui.row(first).spacing(8.0).height(26.0))
        .push(ui.paragraph(text, size::BODY, colors.text))
        .width(Fill);
    let content = ui
        .row([avatar(app, author, 32.0).into(), texts.into()])
        .spacing(11.0)
        .align_y(iced::Top);
    Tile::new(content, Look::row(colors))
        .padding([7.0, 10.0])
        .width(Fill)
        .on_press(Message::Talk(Talk::GoTo(id, post.entry.time)))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_are_found_by_name() {
        let found = |query| {
            emojis::iter()
                .filter(|emoji| matches(emoji, query))
                .collect::<Vec<_>>()
        };
        assert!(
            found("thumbs up")
                .iter()
                .any(|emoji| emoji.as_str() == "👍")
        );
        assert!(found("+1").iter().any(|emoji| emoji.as_str() == "👍"));
        assert_eq!(found("😂").len(), 1);
        assert_eq!(found("no such emoji").len(), 0);
    }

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
