//! The open conversation: who it is with, what was said and what comes next.

use std::collections::HashMap;

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, Stack, container};
use iced::{Bottom, Center, Fill, Shrink};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Content, Kind, Person};

use super::{
    HEADER, availability_text, conversation_avatar, field, is_narrow, nothing, post, status_color,
};
use crate::app::chat::{Chat, Post, Purpose, Row};
use crate::app::{App, EmojiFor, FieldName, Menu, Message, Talk};
use crate::ui::controls::{Side, Tone, button, icon_button, sheet, tip};
use crate::ui::field::Enter;
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, Key, List};
use crate::ui::markup;
use crate::ui::theme::{MEDIUM, SANS, SEMIBOLD, radius, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, filled, icons};

/// The row above everything ever said.
const BEGINNING: Key = Key::MAX - 1;
/// Lines the field grows to before it scrolls.
const LINES: u16 = 9;

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let Some(chat) = app.current() else {
        let hint = Some(Phrase::PickChatHint);
        let invitation = nothing(ui, icons::MESSAGE_CIRCLE, Phrase::PickChat, hint);
        return container(invitation).center(Fill).into();
    };
    Column::new()
        .push(header(app, chat))
        .push(ui.divider())
        .push(timeline(app, chat))
        .push(footer(app, chat))
        .width(Fill)
        .height(Fill)
        .into()
}

fn header<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let info = &chat.info;
    let name = Line::new(app.conversation_name(info))
        .size(size::TITLE)
        .font(SEMIBOLD)
        .fill(ui.start());
    let (subtitle, color) = match &info.kind {
        Kind::Direct(peer) => {
            let person = app.people.get(peer);
            let availability = person.and_then(Person::availability);
            let color = availability.map_or(colors.muted, |_| status_color(ui, availability));
            (availability_text(ui, person), color)
        }
        Kind::Group { .. } => {
            let members = Counted::Members.say(ui.lang, info.members.len());
            let is_around = |peer: &&PeerId| {
                app.people
                    .get(*peer)
                    .and_then(Person::availability)
                    .is_some()
            };
            let around = info.members.iter().filter(is_around).count() + usize::from(info.joined);
            let around = Counted::Online.say(ui.lang, around);
            (format!("{members} · {around}"), colors.muted)
        }
    };
    let subtitle = Line::new(subtitle)
        .size(size::SMALL)
        .color(color)
        .fill(ui.start());
    let who = ui
        .row([
            conversation_avatar(app, info, 36.0, colors.surface).into(),
            Column::new().push(name).push(subtitle).into(),
        ])
        .spacing(12.0);
    let who = Tile::new(who, Look::row(colors))
        .padding([5.0, 8.0])
        .width(Fill)
        .on_press(Message::Talk(Talk::ToggleDetails));

    let is_pinned_open = matches!(app.menu, Some((Menu::Pinned, _)));
    let pinned = icon_button(ui, icons::PIN, 36.0)
        .selected(is_pinned_open)
        .on_press_at(|area| Message::OpenMenu(Menu::Pinned, Place::Beside(area)));
    let panel = if ui.rtl() {
        icons::PANEL_LEFT
    } else {
        icons::PANEL_RIGHT
    };
    let details = icon_button(ui, panel, 36.0)
        .selected(app.shows_details)
        .on_press(Message::Talk(Talk::ToggleDetails));
    let mut parts = Vec::new();
    if is_narrow(app) {
        let icon = if ui.rtl() {
            icons::ARROW_RIGHT
        } else {
            icons::ARROW_LEFT
        };
        let back = icon_button(ui, icon, 36.0).on_press(Message::Leave);
        parts.push(tip(ui, back, ui.say(Phrase::Back), Side::Bottom));
    }
    parts.extend([
        who.into(),
        tip(ui, pinned, ui.say(Phrase::PinnedMessages), Side::Bottom),
        tip(ui, details, ui.say(Phrase::Details), Side::Bottom),
    ]);
    ui.row(parts)
        .spacing(4.0)
        .height(HEADER)
        .padding(ui.pad(0.0, 12.0, 0.0, 10.0))
        .into()
}

// --- What was said ------------------------------------------------------------

fn timeline<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let readers = readers(app, chat);
    let mut rows: Vec<(Key, Element<'a, Message>)> = Vec::new();
    // For every row, the post it shows and whether it shows its author.
    let mut shown: Vec<Option<(usize, bool)>> = Vec::new();
    if chat.is_loaded && !chat.has_older {
        rows.push((BEGINNING, beginning(app, chat)));
        shown.push(None);
    }
    let now = ZonedDateTime::now();
    for (key, row) in chat.rows(app.me) {
        let (element, post) = match row {
            Row::Day(index) => {
                let day = i18n::day(ui.lang, &chat.posts[index].at, &now);
                (separator(app, day, false), None)
            }
            Row::New => (
                separator(app, ui.say(Phrase::NewMessages).to_owned(), true),
                None,
            ),
            Row::Post { index, is_head } => {
                let post = &chat.posts[index];
                let readers = readers.get(&index).map_or(&[][..], Vec::as_slice);
                (
                    post::view(app, post, is_head, readers),
                    Some((index, is_head)),
                )
            }
        };
        rows.push((key, element));
        shown.push(post);
    }

    let held = match &app.menu {
        Some((Menu::Message(id) | Menu::Emoji(EmojiFor::Reaction(id)), _)) => {
            Some(crate::app::chat::key(*id))
        }
        _ => None,
    };
    let menus: Vec<Option<usize>> = shown
        .iter()
        .map(|row| row.map(|(index, _)| index))
        .collect();
    let post_at = |row: Option<&Option<usize>>| -> Option<&'a Post> {
        chat.posts
            .get((*row?)?)
            .filter(|post| post.text().is_some())
    };
    let (serial, target) = chat.steer;
    let list = List::new(ui, rows)
        .history(!chat.has_newer)
        .scope(list::key(chat.info.id.as_bytes()))
        .margin(10.0)
        .go(serial, target)
        .hold(held)
        .toolbar(move |row| {
            let (index, is_head) = (*shown.get(row)?)?;
            post::toolbar(app, chat, chat.posts.get(index)?, is_head)
        })
        .on_menu(move |row, at| {
            let post = post_at(menus.get(row))?;
            Some(Message::OpenMenu(
                Menu::Message(post.entry.id),
                Place::At(at),
            ))
        })
        .on_sight(|sight| Message::Talk(Talk::See(sight)));

    let mut layers = vec![list.into()];
    if chat.is_loaded
        && (chat.has_newer || !chat.sight.at_end)
        && chat.sight != list::Sight::default()
    {
        layers.push(way_down(app, chat));
    }
    Stack::with_children(layers).width(Fill).height(Fill).into()
}

/// For every post, who has read up to there and no further.
fn readers(app: &App, chat: &Chat) -> HashMap<usize, Vec<PeerId>> {
    let mut readers: HashMap<usize, Vec<PeerId>> = HashMap::new();
    let mut seen: Vec<_> = chat
        .seen
        .iter()
        .map(|(peer, time)| (*time, *peer))
        .collect();
    seen.sort_unstable();
    for (time, peer) in seen {
        let after = chat.posts.partition_point(|post| post.entry.time <= time);
        let is_member = chat.info.members.contains(&peer) && peer != app.me;
        let Some(index) = after.checked_sub(1).filter(|_| is_member) else {
            continue;
        };
        // It is no news that people have read what they wrote.
        let post = &chat.posts[index];
        let is_event = matches!(post.entry.content, Content::Event(_));
        if post.entry.author != peer && !is_event && !app.is_blocked(peer) {
            readers.entry(index).or_default().push(peer);
        }
    }
    readers
}

fn separator(app: &App, label: String, is_new: bool) -> Element<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (line_color, text_color) = if is_new {
        (colors.accent, colors.accent_text)
    } else {
        (colors.border, colors.muted)
    };
    let line = || -> Element<'_, Message> {
        container(Space::new().width(Fill).height(1.0))
            .style(move |_| container::background(line_color))
            .into()
    };
    let label = Line::new(label)
        .size(size::SMALL)
        .font(MEDIUM)
        .color(text_color);
    ui.row([line(), label.into(), line()])
        .spacing(12.0)
        .padding([10.0, 18.0])
        .into()
}

fn beginning<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.conversation_name(&chat.info);
    let phrase = match chat.info.kind {
        Kind::Direct(_) => Phrase::BeginningDirect,
        Kind::Group { .. } => Phrase::BeginningGroup,
    };
    let text = i18n::tell(ui.lang, phrase, &name, "");
    let heading = Line::new(name)
        .size(size::HEADING)
        .font(SEMIBOLD)
        .fill(ui.start());
    let mut content = Column::new()
        .push(conversation_avatar(app, &chat.info, 72.0, colors.surface))
        .push(Space::new().height(12.0))
        .push(heading)
        .push(ui.paragraph(text, size::BODY, colors.muted))
        .align_x(ui.start());
    if !chat.posts.iter().any(|post| post.text().is_some()) {
        content = content.push(ui.paragraph(ui.say(Phrase::EmptyChat), size::BODY, colors.muted));
    }
    container(content).padding([24.0, 18.0]).into()
}

/// Leads back to the newest message.
fn way_down<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let label = if chat.missed > 0 {
        Counted::NewMessages.say(ui.lang, chat.missed as usize)
    } else {
        ui.say(Phrase::JumpToLatest).to_owned()
    };
    let content = ui
        .row([
            Line::new(label).size(size::SMALL + 0.5).font(MEDIUM).into(),
            icons::ARROW_DOWN.inherit(15.0).into(),
        ])
        .spacing(7.0);
    let look = if chat.missed > 0 {
        Look::solid(colors.accent, colors.on_accent, colors.dark)
    } else {
        Look::row(colors)
    };
    let look = Look {
        radius: radius::LARGE,
        ..look
    };
    let pill = Tile::new(content, look)
        .padding([7.0, 14.0])
        .on_press(Message::Talk(Talk::GoToNewest));
    container(sheet(ui, pill))
        .width(Fill)
        .height(Fill)
        .align_x(Center)
        .align_y(Bottom)
        .padding(12.0)
        .into()
}

// --- What comes next ----------------------------------------------------------

fn footer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let blocked = match chat.info.kind {
        Kind::Direct(peer) => Some(peer).filter(|peer| app.is_blocked(*peer)),
        Kind::Group { .. } => None,
    };
    let content: Element<'a, Message> = if let Some(peer) = blocked {
        let text = Line::new(ui.say(Phrase::YouBlocked))
            .color(colors.muted)
            .fill(ui.start());
        let unblock = button(
            ui,
            Tone::Plain,
            ui.say(Phrase::Unblock),
            Some(Message::Unblock(peer)),
        );
        notice(app, ui.row([text.into(), unblock.into()]).spacing(12.0))
    } else if chat.info.joined {
        composer(app, chat)
    } else {
        let text = Line::new(ui.say(Phrase::NotMember))
            .color(colors.muted)
            .fill(Horizontal::Center);
        notice(app, container(text).padding([8.0, 0.0]))
    };
    Column::new()
        .push(content)
        .push(activity(app, chat))
        .padding([0.0, 16.0])
        .into()
}

fn notice<'a>(app: &App, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let fill = app.ui.colors.raised;
    container(content)
        .width(Fill)
        .padding([8.0, 14.0])
        .style(filled(fill, radius::LARGE, None))
        .into()
}

/// Who is writing, or why nobody answers.
fn activity<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let writers = chat.writers();
    let name = |position: usize| app.name(writers[position]);
    let text = match writers.len() {
        1 => i18n::tell(ui.lang, Phrase::IsWriting, &name(0), ""),
        2 => i18n::tell(ui.lang, Phrase::TwoWriting, &name(0), &name(1)),
        3.. => ui.say(Phrase::ManyWriting).to_owned(),
        0 => match chat.info.kind {
            Kind::Direct(peer)
                if !app.is_blocked(peer)
                    && app
                        .people
                        .get(&peer)
                        .is_none_or(|p| p.availability().is_none()) =>
            {
                ui.say(Phrase::WillBeDelivered).to_owned()
            }
            _ => String::new(),
        },
    };
    let line = Line::new(text)
        .size(size::TINY)
        .color(ui.colors.muted)
        .fill(ui.start());
    container(line).height(24.0).padding([3.0, 14.0]).into()
}

fn composer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.conversation_name(&chat.info);
    let enter = if app.settings.chat.enter_sends {
        Enter::SubmitsAndShiftBreaks
    } else {
        Enter::Breaks
    };
    let input = field(app, FieldName::Composer).map(|field| {
        let mut field = field
            .placeholder(format!(
                "{} {}",
                ui.say(Phrase::WriteTo),
                i18n::embed(&name)
            ))
            .lines(enter, LINES)
            .on_up(Message::Talk(Talk::CorrectLatest));
        if chat.purpose != Purpose::Say {
            field = field.on_escape(Message::Talk(Talk::JustSay));
        }
        Element::from(field)
    });
    let can_send = !chat.draft.is_blank() || matches!(chat.purpose, Purpose::Correct(_));
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Writing), _)));
    let emoji = icon_button(ui, icons::SMILE, 34.0)
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Writing), Place::Beside(area)));
    let send_look = if can_send {
        Look::solid(colors.accent, colors.on_accent, colors.dark)
    } else {
        Look {
            text: Some(colors.faint),
            ..Look::default()
        }
    };
    let send_look = Look {
        radius: radius::MEDIUM,
        ..send_look
    };
    let arrow = if ui.rtl() {
        icons::ARROW_LEFT
    } else {
        icons::ARROW_RIGHT
    };
    let send_icon = if matches!(chat.purpose, Purpose::Correct(_)) {
        icons::CHECK
    } else {
        arrow
    };
    let send = Tile::new(send_icon.inherit(18.0), send_look)
        .width(34.0)
        .height(34.0)
        .centered()
        .on_press_maybe(can_send.then_some(Message::Talk(Talk::Send)));
    let text = container(input.unwrap_or_else(crate::ui::gap))
        .padding([7.0, 0.0])
        .width(Fill);
    let line = ui
        .row([
            text.into(),
            tip(ui, emoji, ui.say(Phrase::Emoji), Side::Top),
            tip(ui, send, ui.say(Phrase::Send), Side::Top),
        ])
        .spacing(6.0)
        .align_y(Bottom)
        .padding(ui.pad(6.0, 6.0, 6.0, 14.0));

    let mut content = Column::new();
    if let Some(banner) = banner(app, chat) {
        content = content.push(banner).push(ui.divider());
    }
    container(content.push(line))
        .width(Fill)
        .height(Shrink)
        .style(filled(colors.raised, radius::LARGE, Some(colors.border)))
        .into()
}

/// Says what the text is going to be if it is not simply a new message.
fn banner<'a>(app: &'a App, chat: &'a Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (icon, title, id) = match chat.purpose {
        Purpose::Say => return None,
        Purpose::Answer(id) => {
            let author = chat.post(id).map(|post| app.name(post.entry.author));
            let author = i18n::embed(&author.unwrap_or_default());
            let icon = if ui.rtl() {
                icons::UNDO_2
            } else {
                icons::REPLY
            };
            (icon, format!("{} {author}", ui.say(Phrase::ReplyingTo)), id)
        }
        Purpose::Correct(id) => (icons::PENCIL, ui.say(Phrase::EditingMessage).to_owned(), id),
    };
    let excerpt = chat
        .post(id)
        .and_then(Post::text)
        .map(markup::plain)
        .unwrap_or_default();
    let cancel = icon_button(ui, icons::X, 26.0).on_press(Message::Talk(Talk::JustSay));
    let texts = ui
        .row([
            icon.view(15.0, colors.accent_text).into(),
            Line::new(title)
                .size(size::SMALL)
                .font(MEDIUM)
                .color(colors.accent_text)
                .into(),
            Line::new(excerpt)
                .size(size::SMALL)
                .font(SANS)
                .color(colors.muted)
                .fill(ui.start())
                .into(),
            tip(ui, cancel, ui.say(Phrase::Cancel), Side::Top),
        ])
        .spacing(8.0)
        .padding(ui.pad(5.0, 8.0, 5.0, 14.0));
    Some(texts.into())
}
