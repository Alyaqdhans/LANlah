//! The open conversation: what was said and what comes next.

use std::collections::HashMap;

use iced::widget::{Column, Space, Stack, container};
use iced::{Bottom, Fill, Shrink};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Content, Kind};

use super::{INDENT, conversation_letter, details, field, post, show, sidebar, voice};
use crate::app::chat::{Chat, Post, Purpose, Row};
use crate::app::{App, EmojiFor, FieldName, Menu, Message, Talk};
use crate::ui::block::Block;
use crate::ui::controls::{Side, icon_button, raised, tip, word};
use crate::ui::field::{Enter, Frame};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, Key, List};
use crate::ui::markup;
use crate::ui::switchboard::{EDGE, FOOT, Socket};
use crate::ui::theme::{DISPLAY, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::WIDTH;
use crate::ui::{Element, icons};

/// The row above everything ever said.
const BEGINNING: Key = Key::MAX - 1;
/// Lines the field grows to before it scrolls.
const LINES: u16 = 9;
/// Size of the block that sends.
const SEND: (f32, f32) = (64.0, 56.0);

/// What lies next to the list.
pub(super) fn page<'a>(app: &'a App, chat: &'a Chat, socket: Socket) -> Element<'a, Message> {
    Column::new()
        .push(voice::stage(app, chat, socket.clone()))
        .push(show::screens(app, chat, socket))
        .push(timeline(app, chat))
        .push(footer(app, chat))
        .width(Fill)
        .height(Fill)
        .into()
}

/// The same with the name above it, where there is no room for the list.
pub(super) fn with_title<'a>(app: &'a App, chat: &'a Chat, socket: Socket) -> Element<'a, Message> {
    let title = sidebar::head(app, chat, true);
    let content = if app.shows_details {
        let details = details::view(app, chat);
        let scope = list::key(chat.info.id.as_bytes());
        let page = container(details).padding(app.ui.pad(12.0, 0.0, FOOT + 8.0, 10.0));
        List::page(&app.ui, scope, page).into()
    } else {
        page(app, chat, socket)
    };
    Column::new()
        .push(title)
        .push(content)
        .width(Fill)
        .height(Fill)
        .into()
}

// --- What was said ------------------------------------------------------------

fn timeline<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let readers = readers(app, chat);
    let mut rows: Vec<(Key, Element<'a, Message>)> = Vec::new();
    // For every row, the post it shows.
    let mut shown: Vec<Option<usize>> = Vec::new();
    if chat.is_loaded && !chat.has_older {
        rows.push((BEGINNING, beginning(app, chat)));
        shown.push(None);
    }
    let now = ZonedDateTime::now();
    for (key, row) in chat.rows(app.me) {
        let (element, post) = match row {
            Row::Day(index) => {
                let day = i18n::day(ui.lang, &chat.posts[index].at, &now);
                (marker(app, day, false), None)
            }
            Row::New => (
                marker(app, ui.say(Phrase::NewMessages).to_owned(), true),
                None,
            ),
            Row::Post {
                index,
                is_head,
                is_tail,
            } => {
                let place = post::Place {
                    is_head,
                    is_tail,
                    is_group: matches!(chat.info.kind, Kind::Group { .. }),
                };
                let readers = readers.get(&index).map_or(&[][..], Vec::as_slice);
                let element = post::view(app, &chat.posts[index], place, readers);
                (element, Some(index))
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
    let menus = shown.clone();
    let post_at = |row: Option<&Option<usize>>| -> Option<&'a Post> {
        chat.posts
            .get((*row?)?)
            .filter(|post| post.text().is_some())
    };
    let (serial, target) = chat.steer;
    let list = List::new(ui, rows)
        .history(!chat.has_newer)
        .scope(list::key(chat.info.id.as_bytes()))
        .margin(14.0)
        .go(serial, target)
        .hold(held)
        .toolbar(move |row| post::toolbar(app, chat, chat.posts.get((*shown.get(row)?)?)?))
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

/// Says that a new day begins, or that everything below is new.
fn marker(app: &App, label: String, is_new: bool) -> Element<'_, Message> {
    let ui = &app.ui;
    let color = if is_new {
        ui.colors.line
    } else {
        ui.colors.muted
    };
    let label = Line::new(label)
        .size(25.0)
        .font(DISPLAY)
        .color(color)
        .fill(ui.start());
    container(label)
        .padding(ui.pad(26.0, EDGE, 0.0, INDENT))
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
    let letter = match &chat.info.kind {
        Kind::Direct(peer) => super::standing(app, *peer, 112.0),
        Kind::Group { .. } => conversation_letter(app, &chat.info, 96.0),
    };
    let mut content = Column::new()
        .push(letter.hug())
        .push(Space::new().height(18.0))
        .push(ui.paragraph(text, size::BODY, colors.muted))
        .align_x(ui.start());
    if !chat.posts.iter().any(|post| post.text().is_some()) {
        content = content.push(ui.paragraph(ui.say(Phrase::EmptyChat), size::BODY, colors.muted));
    }
    container(content)
        .padding(ui.pad(34.0, EDGE, 8.0, INDENT))
        .into()
}

/// Leads back to the newest message.
fn way_down<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let has_news = chat.missed > 0;
    let label = if has_news {
        Counted::NewMessages.say(ui.lang, chat.missed as usize)
    } else {
        ui.say(Phrase::JumpToLatest).to_owned()
    };
    let content = ui
        .row([
            Line::new(label).font(MEDIUM).into(),
            icons::ARROW_DOWN.inherit(17.0).into(),
        ])
        .spacing(9.0);
    let look = Look {
        text: Some(if has_news { colors.line } else { colors.ink }),
        ..Look::row(colors)
    };
    let tile = Tile::new(content, look)
        .height(40.0)
        .padding([0.0, 16.0])
        .centered()
        .on_press(Message::Talk(Talk::GoToNewest));
    container(raised(ui, tile))
        .width(Fill)
        .height(Fill)
        .align_x(ui.end())
        .align_y(Bottom)
        .padding(ui.pad(0.0, EDGE, 10.0, 0.0))
        .into()
}

// --- What comes next ----------------------------------------------------------

/// Stands on the lower part of the line.
fn footer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let blocked = match chat.info.kind {
        Kind::Direct(peer) => Some(peer).filter(|peer| app.is_blocked(*peer)),
        Kind::Group { .. } => None,
    };
    let content: Element<'a, Message> = if let Some(peer) = blocked {
        let text = Line::new(ui.say(Phrase::YouBlocked)).color(colors.muted);
        let unblock = word(ui, ui.say(Phrase::Unblock), Some(Message::Unblock(peer)));
        ui.row([text.into(), unblock.into()])
            .spacing(18.0)
            .height(SEND.1)
            .into()
    } else if chat.info.joined {
        composer(app, chat)
    } else {
        let text = Line::new(ui.say(Phrase::NotMember))
            .color(colors.muted)
            .fill(ui.start());
        container(text).center_y(SEND.1).into()
    };
    let content = container(content).padding(ui.pad(0.0, EDGE, 0.0, INDENT));
    // The line is drawn over the last pixels of what stands on it.
    Column::new().push(content).push(activity(app, chat)).into()
}

/// Who is writing, or why nobody answers. Below the line.
fn activity<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let writers = chat.writers();
    let name = |position: usize| app.name(writers[position]);
    let text = match writers.len() {
        1 => i18n::tell(ui.lang, Phrase::IsWriting, &name(0), ""),
        2 => i18n::tell(ui.lang, Phrase::TwoWriting, &name(0), &name(1)),
        3.. => ui.say(Phrase::ManyWriting).to_owned(),
        0 => match chat.info.kind {
            Kind::Direct(peer) if !app.is_blocked(peer) && app.availability_of(peer).is_none() => {
                ui.say(Phrase::WillBeDelivered).to_owned()
            }
            _ => String::new(),
        },
    };
    let line = Line::new(text)
        .size(size::TINY + 0.5)
        .color(ui.colors.muted)
        .fill(ui.start());
    container(line)
        .height(FOOT - WIDTH / 2.0)
        .padding(ui.pad(8.0, EDGE, 0.0, INDENT))
        .into()
}

fn composer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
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
            .framed(Frame {
                padding: [17.0, 0.0].into(),
                resting: None,
                focused: None,
            })
            .on_up(Message::Talk(Talk::CorrectLatest));
        if chat.purpose != Purpose::Say {
            field = field.on_escape(Message::Talk(Talk::JustSay));
        }
        Element::from(field)
    });
    let is_correcting = matches!(chat.purpose, Purpose::Correct(_));
    let can_send = !chat.draft.is_blank() || is_correcting;
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Writing), _)));
    let emoji = icon_button(ui, icons::SMILE, 40.0)
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Writing), Place::Beside(area)));
    let arrow = if ui.rtl() {
        icons::ARROW_LEFT
    } else {
        icons::ARROW_RIGHT
    };
    let icon = if is_correcting { icons::CHECK } else { arrow };
    let send = can_send.then_some(Message::Talk(Talk::Send));
    let send = Block::new(ui, icon.inherit(23.0), send).sized(SEND.0, SEND.1);

    let emoji = container(tip(ui, emoji, ui.say(Phrase::Emoji), Side::Top)).padding([8.0, 0.0]);
    let line = ui
        .row([
            input.unwrap_or_else(crate::ui::gap),
            emoji.into(),
            tip(ui, send, ui.say(Phrase::Send), Side::Top),
        ])
        .spacing(8.0)
        .align_y(Bottom);
    Column::new()
        .push(banner(app, chat))
        .push(line)
        .width(Fill)
        .height(Shrink)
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
    let cancel = icon_button(ui, icons::X, 32.0).on_press(Message::Talk(Talk::JustSay));
    let row = ui
        .row([
            icon.view(17.0, colors.line).into(),
            Line::new(title).size(size::SMALL + 0.5).font(MEDIUM).into(),
            Line::new(excerpt)
                .size(size::SMALL + 0.5)
                .color(colors.muted)
                .fill(ui.start())
                .into(),
            tip(ui, cancel, ui.say(Phrase::Cancel), Side::Top),
        ])
        .spacing(10.0)
        .padding(ui.pad(6.0, 16.0, 0.0, 0.0));
    Some(row.into())
}
