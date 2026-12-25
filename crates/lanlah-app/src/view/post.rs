//! A single message, or something that happened in a group.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Shrink, Top};
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::op::Body;
use lanlah_engine::{Content, Quote, Reaction};

use super::INDENT;
use crate::app::chat::{Chat, Post};
use crate::app::{App, EmojiFor, Menu, Message, Talk};
use crate::ui::controls::{Side, icon_button, raised, tip};
use crate::ui::floating::Place as Spot;
use crate::ui::hook::Hook;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::markup::{self, Block};
use crate::ui::prose::Prose;
use crate::ui::switchboard::EDGE;
use crate::ui::theme::{EMOJI, LOUD, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::THIN;
use crate::ui::{Element, filled, icons};

/// Reactions offered right away.
pub(super) const QUICK: [&str; 3] = ["👍", "❤️", "😂"];
/// Size of messages that are nothing but emoji.
const JUMBO: f32 = 38.0;
/// Longest line of text.
const MEASURE: f32 = 640.0;
/// People whose letter is shown at the message they have read last.
const READERS: usize = 6;
/// Size of buttons in the toolbar.
const TOOL: f32 = 34.0;

/// Where a post is among its neighbours.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// Whether it is the first one by its author in a row.
    pub(super) is_head: bool,
    /// Whether it is the last one.
    pub(super) is_tail: bool,
    /// Whether more than two people talk here.
    pub(super) is_group: bool,
}

/// Shows an entry of the timeline.
pub(super) fn view<'a>(
    app: &'a App,
    post: &'a Post,
    place: Place,
    readers: &[PeerId],
) -> Element<'a, Message> {
    let author = post.entry.author;
    if let Content::Event(event) = &post.entry.content {
        return happening(app, event, author);
    }
    let above = match (place.is_head, app.ui.compact) {
        (true, false) => 20.0,
        (true, true) => 10.0,
        (false, false) => 7.0,
        (false, true) => 3.0,
    };
    let body = body(app, post);
    if author == app.me {
        own(app, body, place, above, readers)
    } else {
        others(app, post, body, place, above, readers)
    }
}

/// What was written, and what others think of it.
fn body<'a>(
    app: &'a App,
    post: &'a Post,
) -> Column<'a, Message, iced::Theme, crate::render::Renderer> {
    let ui = &app.ui;
    let entry = &post.entry;
    let is_mine = entry.author == app.me;
    let side = if is_mine { ui.end() } else { ui.start() };
    let mut body = Column::new().spacing(4.0).align_x(side).max_width(MEASURE);
    match &entry.content {
        Content::Event(_) => {}
        Content::Deleted => body = body.push(aside(app, Phrase::MessageDeleted)),
        Content::Message { .. } if app.is_blocked(entry.author) => {
            body = body.push(aside(app, Phrase::BlockedMessage));
        }
        Content::Message { reply, edited, .. } => {
            if let Some(reply) = reply {
                body = body.push(quote(app, reply));
            }
            body = body.extend(text(app, post, *edited));
            if !entry.reactions.is_empty() {
                body = body.push(reactions(app, post));
            }
        }
    }
    body
}

/// Something the user has said. It hangs on a small line of its own.
fn own<'a>(
    app: &'a App,
    body: impl Into<Element<'a, Message>>,
    place: Place,
    above: f32,
    readers: &[PeerId],
) -> Element<'a, Message> {
    let ui = &app.ui;
    let mut parts = Vec::new();
    if !readers.is_empty() {
        parts.push(seen_by(app, readers));
    }
    parts.push(body.into());
    let content = ui
        .row(parts)
        .spacing(14.0)
        .align_y(Bottom)
        .height(Shrink)
        // Long messages do not begin at the letters of the others.
        .padding(ui.pad(0.0, 0.0, 0.0, 60.0));
    let hook = Hook::new(ui, content, above, place.is_head, place.is_tail);
    container(hook)
        .padding(ui.pad(0.0, EDGE, 0.0, INDENT))
        .into()
}

/// Something somebody else has said. In a group it begins with their letter.
fn others<'a>(
    app: &'a App,
    post: &'a Post,
    body: impl Into<Element<'a, Message>>,
    place: Place,
    above: f32,
    readers: &[PeerId],
) -> Element<'a, Message> {
    let ui = &app.ui;
    let author = post.entry.author;
    let mut content = Column::new().width(Fill).align_x(ui.start());
    if place.is_head && place.is_group {
        let name = Line::new(app.name(author)).font(LOUD);
        let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
        let mut parts = vec![
            name.into(),
            Line::new(time)
                .size(size::TINY)
                .color(ui.colors.muted)
                .into(),
        ];
        if post.entry.pinned {
            parts.push(icons::PIN.view(13.0, ui.colors.muted).into());
        }
        content = content.push(ui.row(parts).spacing(10.0));
    }
    content = content.push(body);

    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if place.is_group {
        let (letter, column) = if ui.compact {
            (24.0, 34.0)
        } else {
            (46.0, 48.0)
        };
        parts.push(if place.is_head {
            let letter = Letter::person(ui, &app.name(author), letter).width(column);
            let tile = Tile::new(letter, Look::letter(&ui.colors)).on_press_at(move |area| {
                Message::OpenMenu(Menu::Person(author), Spot::Beside(area))
            });
            // It begins where the name does.
            container(tile).padding(ui.pad(4.0, 0.0, 0.0, 0.0)).into()
        } else {
            Space::new().width(column).into()
        });
    }
    parts.push(content.into());
    if !readers.is_empty() {
        parts.push(
            container(seen_by(app, readers))
                .align_y(Bottom)
                .height(Fill)
                .into(),
        );
    }
    ui.row(parts)
        .spacing(14.0)
        .align_y(Top)
        .height(Shrink)
        .padding(ui.pad(above, EDGE, 0.0, INDENT))
        .into()
}

/// The text of a message, block by block.
fn text<'a>(app: &'a App, post: &'a Post, edited: bool) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let text_size = if post.is_jumbo { JUMBO } else { size::BODY };
    let last = post.blocks.len().saturating_sub(1);
    let blocks = post.blocks.iter().enumerate().map(|(index, block)| {
        let suffix = (edited && index == last).then(|| ui.say(Phrase::Edited));
        match block {
            Block::Text(spans) => Prose::new(spans, text_size, colors)
                .suffix(suffix)
                .on_link(Message::OpenLink)
                .on_link_menu(link_menu)
                .into(),
            Block::Quote(spans) => {
                let words = Prose::new(spans, text_size, colors)
                    .suffix(suffix)
                    .color(colors.muted)
                    .on_link(Message::OpenLink)
                    .on_link_menu(link_menu);
                let bar =
                    container(Space::new().width(THIN).height(Fill)).style(filled(colors.faint));
                ui.row([bar.into(), words.into()])
                    .spacing(12.0)
                    .height(Shrink)
                    .into()
            }
            Block::Code(code) => raised(
                ui,
                Prose::code(code, size::SMALL + 0.5, colors).suffix(suffix),
            )
            .padding([12.0, 16.0])
            .into(),
        }
    });
    blocks.collect()
}

fn link_menu(link: String, at: iced::Point) -> Message {
    Message::OpenMenu(Menu::Link(link), Spot::At(at))
}

/// Something that takes the place of a message.
fn aside(app: &App, phrase: Phrase) -> Element<'_, Message> {
    let ui = &app.ui;
    ui.row([
        icons::BAN.view(15.0, ui.colors.muted).into(),
        Line::new(ui.say(phrase)).color(ui.colors.muted).into(),
    ])
    .spacing(8.0)
    .into()
}

/// The message this one answers.
fn quote<'a>(app: &'a App, quote: &Quote) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let icon = if ui.rtl() {
        icons::UNDO_2
    } else {
        icons::REPLY
    };
    let small = size::SMALL + 0.5;
    let known = quote
        .original
        .as_ref()
        .filter(|original| !app.is_blocked(original.author));
    let Some(original) = known else {
        let missing = Line::new(ui.say(Phrase::MessageMissing))
            .size(small)
            .color(colors.muted);
        return ui
            .row([icon.view(15.0, colors.muted).into(), missing.into()])
            .spacing(8.0)
            .into();
    };
    let content = ui
        .row([
            icon.view(15.0, colors.muted).into(),
            Line::new(app.name(original.author))
                .size(small)
                .font(MEDIUM)
                .color(colors.muted)
                .into(),
            Line::new(markup::plain(&original.text))
                .size(small)
                .color(colors.muted)
                .into(),
        ])
        .spacing(8.0);
    let look = Look {
        hovered: Some(colors.hover),
        ..Look::default()
    };
    Tile::new(content, look)
        .padding([2.0, 0.0])
        .on_press(Message::Talk(Talk::GoTo(quote.id, original.time)))
        .into()
}

/// Emoji others have answered with. The user's own ones stand on the line.
fn reactions<'a>(app: &'a App, post: &'a Post) -> Element<'a, Message> {
    let ui = &app.ui;
    let id = post.entry.id;
    let mut chips: Vec<Element<'a, Message>> = post
        .entry
        .reactions
        .iter()
        .map(|reaction| chip(app, post, reaction))
        .collect();
    let more = icon_button(ui, icons::SMILE_PLUS, 28.0).on_press_at(move |area| {
        Message::OpenMenu(Menu::Emoji(EmojiFor::Reaction(id)), Spot::Beside(area))
    });
    chips.push(tip(ui, more, ui.say(Phrase::React), Side::Top));
    ui.row(chips).spacing(6.0).into()
}

fn chip<'a>(app: &'a App, post: &Post, reaction: &'a Reaction) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let is_mine = reaction.peers.contains(&app.me);
    let count = Line::new(reaction.peers.len().to_string())
        .size(size::SMALL)
        .font(MEDIUM)
        .color(if is_mine { colors.ink } else { colors.muted });
    let content = ui
        .row([
            Line::new(&*reaction.emoji)
                .font(EMOJI)
                .size(size::BODY)
                .into(),
            count.into(),
        ])
        .spacing(6.0);
    let message = Talk::React(post.entry.id, reaction.emoji.clone(), !is_mine);
    let tile = Tile::new(content, Look::row(colors))
        .height(26.0)
        .padding([0.0, 6.0])
        .centered()
        .on_press(Message::Talk(message));
    let line = if is_mine {
        colors.line
    } else {
        iced::Color::TRANSPARENT
    };
    let line = container(Space::new().width(Fill).height(THIN)).style(filled(line));
    let chip = Column::new().push(tile).push(line).width(Shrink);
    tip(ui, chip, names(app, &reaction.peers), Side::Top)
}

/// The names of some people, the user first.
fn names(app: &App, peers: &[PeerId]) -> String {
    let own = peers
        .contains(&app.me)
        .then(|| app.ui.say(Phrase::You).to_owned());
    let others = peers
        .iter()
        .filter(|peer| **peer != app.me)
        .map(|peer| app.name(*peer));
    i18n::list(
        app.ui.lang,
        &own.into_iter().chain(others).collect::<Vec<_>>(),
    )
}

/// Small letters of everybody who has read this far.
fn seen_by<'a>(app: &'a App, readers: &[PeerId]) -> Element<'a, Message> {
    let ui = &app.ui;
    let letters = readers.iter().take(READERS).map(|peer| {
        Letter::person(ui, &app.name(*peer), 14.0)
            .grounded()
            .color(ui.colors.muted)
            .into()
    });
    let text = i18n::tell(ui.lang, Phrase::SeenBy, "", "")
        .trim()
        .to_owned();
    // The phrase protects a single name; here it is a list of protected names.
    let names = names(app, readers);
    let label = format!(
        "{} {names}",
        text.replace(['\u{2068}', '\u{2069}'], "").trim()
    );
    let letters = container(ui.row(letters).spacing(4.0)).padding([5.0, 0.0]);
    tip(ui, letters, label, Side::Top)
}

/// The buttons at the message under the pointer.
pub(super) fn toolbar<'a>(
    app: &'a App,
    chat: &'a Chat,
    post: &'a Post,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let id = post.entry.id;
    if post.text().is_none() || app.is_blocked(post.entry.author) {
        return None;
    }
    let act = |icon: Icon, phrase, message| {
        let button = icon_button(ui, icon, TOOL).on_press(message);
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
    let time = Line::new(time).size(size::TINY).color(colors.muted);
    let mut buttons: Vec<Element<'a, Message>> = vec![container(time).padding([0.0, 12.0]).into()];
    if chat.info.joined {
        for emoji in QUICK {
            let is_mine = post
                .entry
                .reactions
                .iter()
                .any(|known| known.emoji == emoji && known.peers.contains(&app.me));
            let reaction = Talk::React(id, emoji.to_owned(), !is_mine);
            let picture = Line::new(emoji).font(EMOJI).size(size::BODY + 2.0);
            let quick = Tile::new(picture, Look::row(colors))
                .width(TOOL)
                .height(TOOL)
                .centered()
                .selected(is_mine)
                .on_press(Message::Talk(reaction));
            buttons.push(quick.into());
        }
        let is_picking = app
            .menu
            .as_ref()
            .is_some_and(|(menu, _)| *menu == Menu::Emoji(EmojiFor::Reaction(id)));
        let more = icon_button(ui, icons::SMILE_PLUS, TOOL)
            .selected(is_picking)
            .on_press_at(move |area| {
                Message::OpenMenu(Menu::Emoji(EmojiFor::Reaction(id)), Spot::Beside(area))
            });
        buttons.push(tip(ui, more, ui.say(Phrase::React), Side::Top));
        if post.entry.author == app.me {
            let correct = Message::Talk(Talk::Correct(id));
            buttons.push(act(icons::PENCIL, Phrase::Edit, correct));
        }
        let reply = if ui.rtl() {
            icons::UNDO_2
        } else {
            icons::REPLY
        };
        buttons.push(act(reply, Phrase::Reply, Message::Talk(Talk::Answer(id))));
    }
    let is_open = app
        .menu
        .as_ref()
        .is_some_and(|(menu, _)| *menu == Menu::Message(id));
    let more = icon_button(ui, icons::ELLIPSIS, TOOL)
        .selected(is_open)
        .on_press_at(move |area| Message::OpenMenu(Menu::Message(id), Spot::Beside(area)));
    buttons.push(tip(ui, more, ui.say(Phrase::More), Side::Top));
    Some(raised(ui, ui.row(buttons)).into())
}

/// Something that happened to the group.
fn happening<'a>(app: &'a App, event: &Body, author: PeerId) -> Element<'a, Message> {
    let ui = &app.ui;
    let (icon, text) = describe(app, event, author);
    let line = Line::new(text)
        .size(size::SMALL + 0.5)
        .color(ui.colors.muted)
        .fill(ui.start());
    let icon = container(icon.view(16.0, ui.colors.muted)).center_x(48.0);
    ui.row([icon.into(), line.into()])
        .spacing(14.0)
        .padding(ui.pad(16.0, EDGE, 0.0, INDENT))
        .into()
}

fn describe(app: &App, event: &Body, author: PeerId) -> (Icon, String) {
    let is_mine = author == app.me;
    let by = app.name(author);
    let tell = |phrase, about: &str| i18n::tell(app.ui.lang, phrase, &by, about);
    let pick = |mine, others| if is_mine { mine } else { others };
    match event {
        Body::GroupCreated { .. } => (
            icons::SPARKLES,
            tell(pick(Phrase::CreatedByYou, Phrase::CreatedBy), ""),
        ),
        Body::GroupChanged {
            name: Some(name), ..
        } => (
            icons::PENCIL,
            tell(pick(Phrase::NamedByYou, Phrase::Named), name),
        ),
        Body::GroupChanged { .. } => (
            icons::IMAGE,
            tell(pick(Phrase::NewEmblemByYou, Phrase::NewEmblem), ""),
        ),
        Body::MembersAdded { peers } if peers.contains(&app.me) && !is_mine => {
            (icons::USER_PLUS, tell(Phrase::AddedYou, ""))
        }
        Body::MembersAdded { peers } => {
            let names: Vec<String> = peers.iter().map(|peer| app.name(*peer)).collect();
            let names = i18n::list(app.ui.lang, &names);
            (
                icons::USER_PLUS,
                tell(pick(Phrase::AddedByYou, Phrase::Added), &names),
            )
        }
        Body::MemberRemoved { peer } if *peer == author => (
            icons::LOG_OUT,
            tell(pick(Phrase::YouLeft, Phrase::Left), ""),
        ),
        Body::MemberRemoved { peer } if *peer == app.me => {
            (icons::USER_MINUS, tell(Phrase::RemovedYou, ""))
        }
        Body::MemberRemoved { peer } => {
            let about = app.name(*peer);
            (
                icons::USER_MINUS,
                tell(pick(Phrase::RemovedByYou, Phrase::Removed), &about),
            )
        }
        Body::Called {
            seconds: Some(seconds),
        } => {
            let time = i18n::duration((*seconds).into());
            (
                icons::PHONE,
                tell(pick(Phrase::TalkedByYou, Phrase::Talked), &time),
            )
        }
        Body::Called { seconds: None } => (
            icons::PHONE_OFF,
            tell(pick(Phrase::UnansweredByYou, Phrase::MissedCall), ""),
        ),
        _ => (icons::INFO, String::new()),
    }
}
