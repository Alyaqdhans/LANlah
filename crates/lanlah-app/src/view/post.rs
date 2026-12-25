//! A single message, or something that happened in a group.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Center, Fill, Padding, Shrink, Top};
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::op::Body;
use lanlah_engine::{Content, Quote, Reaction};

use super::avatar;
use crate::app::chat::{Chat, Post};
use crate::app::{App, EmojiFor, Menu, Message, Talk};
use crate::ui::controls::{Side, icon_button, sheet, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::markup::{self, Block};
use crate::ui::prose::Prose;
use crate::ui::theme::{EMOJI, MEDIUM, SEMIBOLD, radius, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, filled, icons};

/// Reactions offered right away.
pub(super) const QUICK: [&str; 3] = ["👍", "❤️", "😂"];
/// Size of messages that are nothing but emoji.
const JUMBO: f32 = 38.0;
/// Longest line of text.
const COLUMN: f32 = 860.0;
/// People whose picture is shown below what they have read.
const READERS: usize = 6;

/// Shows an entry of the timeline.
pub(super) fn view<'a>(
    app: &'a App,
    post: &'a Post,
    is_head: bool,
    readers: &[PeerId],
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let entry = &post.entry;
    let author = entry.author;
    let mut body = Column::new()
        .spacing(4.0)
        .align_x(ui.start())
        .max_width(COLUMN);
    match &entry.content {
        Content::Event(event) => return happening(app, event, author),
        Content::Deleted => body = body.push(aside(app, Phrase::MessageDeleted)),
        Content::Message { .. } if app.is_blocked(author) => {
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

    let picture = if ui.compact { 30.0 } else { 40.0 };
    let gutter: Element<'a, Message> = if is_head {
        let look = Look {
            radius: picture / 2.0,
            ..Look::default()
        };
        Tile::new(avatar(app, author, picture), look)
            .on_press_at(move |area| Message::OpenMenu(Menu::Person(author), Place::Beside(area)))
            .into()
    } else {
        Space::new().width(picture).into()
    };
    let mut content = Column::new().width(Fill).align_x(ui.start());
    if is_head {
        let name = Line::new(app.name(author))
            .font(SEMIBOLD)
            .color(colors.person(app.hue(author)));
        let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
        let mut parts = vec![
            name.into(),
            Line::new(time).size(size::TINY).color(colors.faint).into(),
        ];
        if entry.pinned {
            parts.push(icons::PIN.view(12.0, colors.faint).into());
        }
        content = content.push(ui.row(parts).spacing(8.0));
    }
    content = content.push(body);

    let mut parts = vec![gutter, content.into()];
    if !readers.is_empty() {
        parts.push(
            container(seen_by(app, readers))
                .align_y(Bottom)
                .height(Fill)
                .into(),
        );
    }
    let above = match (is_head, ui.compact) {
        (true, false) => 9.0,
        (true, true) => 5.0,
        (false, _) => 1.5,
    };
    ui.row(parts)
        .spacing(13.0)
        .align_y(Top)
        .height(Shrink)
        .padding(Padding::from([1.5, 18.0]).top(above))
        .into()
}

/// The text of a message, block by block.
fn text<'a>(app: &'a App, post: &'a Post, edited: bool) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let text_size = if post.is_jumbo {
        JUMBO
    } else {
        size::BODY + 0.5
    };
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
                let bar = container(Space::new().width(3.0).height(Fill)).style(filled(
                    colors.faint,
                    1.5,
                    None,
                ));
                ui.row([bar.into(), words.into()])
                    .spacing(10.0)
                    .height(Shrink)
                    .into()
            }
            Block::Code(code) => {
                container(Prose::code(code, size::BODY - 0.5, colors).suffix(suffix))
                    .padding([9.0, 13.0])
                    .style(filled(colors.raised, radius::MEDIUM, Some(colors.border)))
                    .into()
            }
        }
    });
    blocks.collect()
}

fn link_menu(link: String, at: iced::Point) -> Message {
    Message::OpenMenu(Menu::Link(link), Place::At(at))
}

/// Something that takes the place of a message.
fn aside(app: &App, phrase: Phrase) -> Element<'_, Message> {
    let ui = &app.ui;
    ui.row([
        icons::BAN.view(14.0, ui.colors.faint).into(),
        Line::new(ui.say(phrase)).color(ui.colors.faint).into(),
    ])
    .spacing(7.0)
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
            .color(colors.faint);
        return ui
            .row([icon.view(14.0, colors.faint).into(), missing.into()])
            .spacing(7.0)
            .into();
    };
    let color = colors.person(app.hue(original.author));
    let content = ui
        .row([
            icon.view(14.0, colors.faint).into(),
            Line::new(app.name(original.author))
                .size(small)
                .font(MEDIUM)
                .color(color)
                .into(),
            Line::new(markup::plain(&original.text))
                .size(small)
                .color(colors.muted)
                .into(),
        ])
        .spacing(7.0);
    let look = Look {
        hovered: Some(colors.hover),
        radius: radius::SMALL,
        ..Look::default()
    };
    Tile::new(content, look)
        .padding([1.0, 4.0])
        .on_press(Message::Talk(Talk::GoTo(quote.id, original.time)))
        .into()
}

fn reactions<'a>(app: &'a App, post: &'a Post) -> Element<'a, Message> {
    let ui = &app.ui;
    let id = post.entry.id;
    let mut chips: Vec<Element<'a, Message>> = post
        .entry
        .reactions
        .iter()
        .map(|reaction| chip(app, post, reaction))
        .collect();
    let more = icon_button(ui, icons::SMILE_PLUS, 26.0).on_press_at(move |area| {
        Message::OpenMenu(Menu::Emoji(EmojiFor::Reaction(id)), Place::Beside(area))
    });
    chips.push(tip(ui, more, ui.say(Phrase::React), Side::Top));
    container(ui.row(chips).spacing(5.0))
        .padding([2.0, 0.0])
        .into()
}

fn chip<'a>(app: &'a App, post: &Post, reaction: &'a Reaction) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let is_mine = reaction.peers.contains(&app.me);
    let count = reaction.peers.len().to_string();
    let color = if is_mine {
        colors.accent_text
    } else {
        colors.muted
    };
    let content = ui
        .row([
            Line::new(&*reaction.emoji)
                .font(EMOJI)
                .size(size::BODY)
                .into(),
            Line::new(count)
                .size(size::SMALL)
                .font(MEDIUM)
                .color(color)
                .into(),
        ])
        .spacing(5.0);
    let look = Look {
        idle: Some(if is_mine {
            colors.accent_soft
        } else {
            colors.raised
        }),
        hovered: Some(if is_mine {
            colors.accent_soft
        } else {
            colors.active
        }),
        border: Some(if is_mine {
            colors.accent
        } else {
            colors.border
        }),
        radius: 13.0,
        ..Look::default()
    };
    let message = Talk::React(post.entry.id, reaction.emoji.clone(), !is_mine);
    let tile = Tile::new(content, look)
        .height(26.0)
        .padding([0.0, 9.0])
        .centered()
        .on_press(Message::Talk(message));
    tip(ui, tile, names(app, &reaction.peers), Side::Top)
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

/// Small pictures of everybody who has read this far.
fn seen_by<'a>(app: &'a App, readers: &[PeerId]) -> Element<'a, Message> {
    let ui = &app.ui;
    let pictures = readers
        .iter()
        .take(READERS)
        .map(|peer| avatar(app, *peer, 15.0).into());
    let text = i18n::tell(ui.lang, Phrase::SeenBy, "", "")
        .trim()
        .to_owned();
    // The phrase protects a single name; here it is a list of protected names.
    let names = names(app, readers);
    let label = format!(
        "{} {names}",
        text.replace(['\u{2068}', '\u{2069}'], "").trim()
    );
    tip(ui, ui.row(pictures).spacing(2.0), label, Side::Top)
}

/// The buttons at the message under the pointer.
pub(super) fn toolbar<'a>(
    app: &'a App,
    chat: &'a Chat,
    post: &'a Post,
    is_head: bool,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let id = post.entry.id;
    if post.text().is_none() || app.is_blocked(post.entry.author) {
        return None;
    }
    let act = |icon: Icon, phrase, message| {
        let button = icon_button(ui, icon, 28.0).on_press(message);
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    if !is_head {
        let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
        let time = Line::new(time).size(size::TINY).color(colors.faint);
        buttons.push(container(time).padding([0.0, 7.0]).into());
    }
    if chat.info.joined {
        for emoji in QUICK {
            let is_mine = post
                .entry
                .reactions
                .iter()
                .any(|known| known.emoji == emoji && known.peers.contains(&app.me));
            let look = Look {
                hovered: Some(colors.active),
                pressed: Some(colors.accent_soft),
                radius: radius::SMALL,
                ..Look::default()
            };
            let react = Talk::React(id, emoji.to_owned(), !is_mine);
            let tile = Tile::new(Line::new(emoji).font(EMOJI).size(size::BODY + 1.0), look)
                .width(28.0)
                .height(28.0)
                .centered()
                .selected(is_mine)
                .on_press(Message::Talk(react));
            buttons.push(tile.into());
        }
        let more = icon_button(ui, icons::SMILE_PLUS, 28.0)
            .selected(
                app.menu
                    .as_ref()
                    .is_some_and(|(menu, _)| *menu == Menu::Emoji(EmojiFor::Reaction(id))),
            )
            .on_press_at(move |area| {
                Message::OpenMenu(Menu::Emoji(EmojiFor::Reaction(id)), Place::Beside(area))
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
    let more = icon_button(ui, icons::ELLIPSIS, 28.0)
        .selected(
            app.menu
                .as_ref()
                .is_some_and(|(menu, _)| *menu == Menu::Message(id)),
        )
        .on_press_at(move |area| Message::OpenMenu(Menu::Message(id), Place::Beside(area)));
    buttons.push(tip(ui, more, ui.say(Phrase::More), Side::Top));
    Some(sheet(ui, ui.row(buttons).spacing(1.0)).padding(2.0).into())
}

/// Something that happened to the group.
fn happening<'a>(app: &'a App, event: &Body, author: PeerId) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (icon, text) = describe(app, event, author);
    let line = Line::new(text).size(size::SMALL + 0.5).color(colors.muted);
    let content = ui
        .row([icon.view(14.0, colors.faint).into(), line.into()])
        .spacing(8.0);
    container(content)
        .width(Fill)
        .align_x(Center)
        .padding([5.0, 18.0])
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
        _ => (icons::INFO, String::new()),
    }
}
