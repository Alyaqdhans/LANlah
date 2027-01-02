//! A single message, or something that happened in a group.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Shrink, Top};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::op::Body;
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Content, Dealt, Quote, Reaction};

use super::drawn::Drawn;
use super::text::Hand;
use super::{INDENT, file, letter_of, live_letter, origin, proposal};
use crate::app::chat::{Chat, Post, gist};
use crate::app::plugins::Stage;
use crate::app::{App, EmojiFor, Menu, Message, Talk};
use crate::ui::controls::{SMALL, Side, icon_button, link, raised, tip};
use crate::ui::floating::Place as Spot;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::orders::Teller;
use crate::ui::switchboard::EDGE;
use crate::ui::theme::{EMOJI, LOUD, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::whisper::Whisper;
use crate::ui::wire::THIN;
use crate::ui::{Element, Ui, filled, icons};

/// Reactions offered right away.
pub(super) const QUICK: [&str; 3] = ["👍", "❤️", "😂"];
/// Size of messages that are nothing but emoji.
const JUMBO: f32 = 38.0;
/// Longest line of text.
const MEASURE: f32 = 640.0;
/// The widest card of a plugin.
const CARD: f32 = 440.0;
/// People whose letter is shown at the message they have read last.
const READERS: usize = 6;
/// Size of buttons in the toolbar.
const TOOL: f32 = 34.0;

/// Where a post is among its neighbours.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// Whether it is the first one by its author in a row.
    pub(super) is_head: bool,
}

/// Shows an entry of the timeline.
pub(super) fn view<'a>(
    app: &'a App,
    post: &'a Post,
    place: Place,
    readers: &[PeerId],
) -> Element<'a, Message> {
    match &post.entry.content {
        Content::Event(event) => return happening(app, post, event),
        Content::Proposal(rule) => return proposal::view(app, post, rule),
        Content::Message { .. } | Content::Deleted => {}
    }
    let above = match (place.is_head, app.ui.compact) {
        (true, false) => 20.0,
        (true, true) => 10.0,
        (false, false) => 7.0,
        (false, true) => 3.0,
    };
    said(app, post, body(app, post, place), place, above, readers)
}

/// What was written, and what others think of it.
fn body<'a>(
    app: &'a App,
    post: &'a Post,
    place: Place,
) -> Column<'a, Message, iced::Theme, crate::render::Renderer> {
    let ui = &app.ui;
    let entry = &post.entry;
    let body = Column::new().spacing(4.0).align_x(ui.start());
    let mut body = body.max_width(MEASURE);
    // The first one says when it was anyway.
    let at = (!place.is_head).then_some(&post.at);
    match &entry.content {
        Content::Event(_) | Content::Proposal(_) => {}
        Content::Deleted => body = body.push(aside(app, Phrase::MessageDeleted, at)),
        Content::Message { .. } if app.removing.contains_key(&entry.id) => {
            let undo = Message::Undelete(entry.id);
            let row = [
                aside(app, Phrase::MessageDeleted, at),
                link(ui, ui.say(Phrase::Undo), Some(undo)).into(),
            ];
            body = body.push(ui.row(row).spacing(14.0));
        }
        Content::Message { .. } if app.is_blocked(entry.author) => {
            body = body.push(aside(app, Phrase::BlockedMessage, at));
        }
        Content::Message { reply, edited, .. } => {
            if let Some(reply) = reply {
                body = body.push(quote(app, entry.conversation, reply));
            }
            if let Some(card) = post.card() {
                body = body.push(self::card(app, post, card));
            } else if !post.blocks.is_empty() || *edited {
                body = body.push(words(app, post, *edited));
            }
            if !post.attachments().is_empty() {
                body = body.push(file::all(app, post));
            }
            if !entry.reactions.is_empty() {
                body = body.push(reactions(app, post));
            }
        }
    }
    body.extend(origin::trace(app, entry))
}

/// The size of a letter in front of a message, and the column it stands in.
const fn column(ui: &Ui) -> (f32, f32) {
    if ui.compact {
        (24.0, 34.0)
    } else {
        (46.0, 48.0)
    }
}

/// The day and the time.
pub(super) fn whole_time(ui: &Ui, at: &ZonedDateTime) -> String {
    format!(
        "{}{} {}",
        i18n::full_day(ui.lang, at),
        ui.lang.comma(),
        i18n::embed(&i18n::time_of_day(ui.lang, ui.clock, at))
    )
}

/// The time of day. Whoever points at it gets to know the whole date.
fn time<'a>(ui: &Ui, at: &ZonedDateTime, size: f32) -> Element<'a, Message> {
    let time = i18n::time_of_day(ui.lang, ui.clock, at);
    let all = whole_time(ui, at);
    let time = Line::new(time).size(size).color(ui.colors.muted);
    tip(ui, time, all, Side::Top)
}

/// Room between that column and everything that was said.
const APART: f32 = 14.0;

/// Something that was said. Everybody stands at the same side, so one can read from top to bottom.
/// The first of several messages says who it is from, and when. The user has the colour of the
/// line.
fn said<'a>(
    app: &'a App,
    post: &'a Post,
    body: impl Into<Element<'a, Message>>,
    place: Place,
    above: f32,
    readers: &[PeerId],
) -> Element<'a, Message> {
    let ui = &app.ui;
    let author = post.entry.author;
    let is_mine = author == app.me;
    let mut content = Column::new().width(Fill).align_x(ui.start());
    if place.is_head {
        let small = |text: String| {
            let line = Line::new(text).size(size::TINY);
            line.color(ui.colors.muted).into()
        };
        let name = if is_mine {
            ui.say(Phrase::You).to_owned()
        } else {
            app.name_in(post.entry.conversation, author)
        };
        let mut parts = vec![Line::new(name).font(LOUD).into()];
        // Among friends, nobody has to be reminded of who started the group.
        let chat = app.chats.get(&post.entry.conversation);
        let role = chat.filter(|chat| chat.has_roles());
        let role = role.and_then(|chat| app.special_role(chat, author));
        parts.extend(role.map(small));
        parts.push(time(ui, &post.at, size::TINY));
        if post.entry.pinned {
            parts.push(icons::PIN_FILLED.view(13.0, ui.colors.alert).into());
        }
        content = content.push(ui.row(parts).spacing(10.0));
    }
    content = content.push(body);

    let (letter, column) = column(ui);
    let front: Element<'a, Message> = if place.is_head {
        let (letter, look) = live_letter(app, post.entry.conversation, author, letter);
        let tile = Tile::new(letter.width(column), look)
            .on_press_at(move |area| Message::OpenMenu(Menu::Person(author), Spot::Beside(area)));
        // It begins where the name does.
        container(tile).padding(ui.pad(4.0, 0.0, 0.0, 0.0)).into()
    } else {
        Space::new().width(column).into()
    };
    let mut parts = vec![front, content.into()];
    if !readers.is_empty() {
        parts.push(
            container(seen_by(app, post.entry.conversation, readers))
                .align_y(Bottom)
                .height(Fill)
                .into(),
        );
    }
    let row = ui
        .row(parts)
        .spacing(APART)
        .align_y(Top)
        .height(Shrink)
        .padding(ui.pad(above, EDGE, 0.0, INDENT));
    if place.is_head {
        return row.into();
    }
    // It is not worth a line of its own, but whoever points at a message wants to know.
    let time = time(ui, &post.at, size::TINY - 1.0);
    Whisper::new(row, time, INDENT + column, above + 4.0, ui.rtl()).into()
}

/// What a message says.
fn words<'a>(app: &App, post: &'a Post, edited: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_mine = post.entry.author == app.me;
    let hand = Hand {
        text_size: if post.is_jumbo { JUMBO } else { size::BODY },
        remark: if post.is_altered {
            Some(ui.say(Phrase::ChangedByPlugin))
        } else {
            edited.then(|| ui.say(Phrase::Edited))
        },
        ticks: is_mine.then_some(post.entry.id),
        ..Hand::new(ui)
    };
    hand.write(&post.blocks)
}

/// What a plugin has drawn instead of a text, and where it comes from. Whoever does not have
/// that plugin sees the text.
fn card<'a>(app: &'a App, post: &'a Post, dealt: &'a Dealt) -> Element<'a, Message> {
    let ui = &app.ui;
    let plugin = &dealt.card.plugin;
    let name = app.plugin_name(plugin);
    let small = |text: String| {
        let icon = icons::PUZZLE.view(13.0, ui.colors.muted);
        let text = ui.paragraph(text, size::TINY + 0.5, ui.colors.muted);
        ui.row([icon.into(), text.into()]).spacing(7.0)
    };
    if !app.plugins.can_draw(plugin) {
        let text = i18n::tell(ui.lang, Phrase::CardOf, &i18n::embed(&name), "");
        return Column::new()
            .push(words(app, post, false))
            .push(small(text))
            .spacing(5.0)
            .align_x(ui.start())
            .into();
    }
    let group = post.entry.conversation;
    let is_open = app.may(group, app.me, Right::React)
        && app.chats.get(&group).is_some_and(|chat| chat.info.joined);
    let stage = Stage::Card(plugin.clone(), post.entry.id);
    let drawn = app.plugins.stage(&stage).and_then(|(stage, canvas)| {
        let drawn = Drawn {
            app,
            stage,
            canvas,
            is_open,
        };
        drawn.show()
    });
    // A plugin answers within a moment.
    let drawn = drawn.unwrap_or_else(|| Space::new().height(60.0).into());
    let content = Column::new()
        .push(drawn)
        .push(small(name))
        .spacing(12.0)
        .align_x(ui.start());
    let card = raised(ui, content).padding([14.0, 18.0]);
    card.max_width(CARD).into()
}

/// Something that takes the place of a message.
fn aside<'a>(app: &App, phrase: Phrase, at: Option<&ZonedDateTime>) -> Element<'a, Message> {
    let ui = &app.ui;
    let time = at.map(|at| time(ui, at, size::TINY));
    let parts = [
        icons::BAN.view(15.0, ui.colors.muted).into(),
        Line::new(ui.say(phrase)).color(ui.colors.muted).into(),
    ];
    ui.row(parts.into_iter().chain(time)).spacing(8.0).into()
}

/// The message this one answers.
fn quote<'a>(app: &'a App, place: ConversationId, quote: &Quote) -> Element<'a, Message> {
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
            Line::new(app.name_in(place, original.author))
                .size(small)
                .font(MEDIUM)
                .color(colors.muted)
                .into(),
            Line::new(gist(ui.lang, &original.text, &original.files))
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
        .on_press(Message::Talk(Talk::GoTo(quote.id, original.place)))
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
    if app.may(post.entry.conversation, app.me, Right::React) {
        let more = icon_button(ui, icons::SMILE_PLUS, SMALL).on_press_at(move |area| {
            Message::OpenMenu(Menu::Emoji(EmojiFor::Reaction(id)), Spot::Beside(area))
        });
        chips.push(tip(ui, more, ui.say(Phrase::React), Side::Top));
    }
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
    let names = names(app, post.entry.conversation, &reaction.peers);
    tip(ui, chip, names, Side::Top)
}

/// The names of some people, the user first.
fn names(app: &App, place: ConversationId, peers: &[PeerId]) -> String {
    let own = peers
        .contains(&app.me)
        .then(|| app.ui.say(Phrase::You).to_owned());
    let others = peers
        .iter()
        .filter(|peer| **peer != app.me)
        .map(|peer| app.name_in(place, *peer));
    i18n::list(
        app.ui.lang,
        &own.into_iter().chain(others).collect::<Vec<_>>(),
    )
}

/// Small letters of everybody who has read this far.
fn seen_by<'a>(app: &'a App, place: ConversationId, readers: &[PeerId]) -> Element<'a, Message> {
    let ui = &app.ui;
    let letters = readers
        .iter()
        .take(READERS)
        .map(|peer| letter_of(app, place, *peer, 14.0).grounded().into());
    let text = i18n::tell(ui.lang, Phrase::SeenBy, "", "")
        .trim()
        .to_owned();
    // The phrase protects a single name; here it is a list of protected names.
    let names = names(app, place, readers);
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
    let is_gone = app.removing.contains_key(&id);
    if post.text().is_none() || is_gone || app.is_blocked(post.entry.author) {
        return None;
    }
    let act = |icon: Icon, phrase, message| {
        let button = icon_button(ui, icon, TOOL).on_press(message);
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    let may = |right| chat.info.joined && app.may(chat.info.id, app.me, right);
    if may(Right::React) {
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
    }
    if may(Right::Write) {
        if post.entry.author == app.me && post.can_be_corrected() {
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

/// Something that happened to the group. Whoever decides several things at once gets a line for
/// each of them.
fn happening<'a>(app: &'a App, post: &Post, event: &Body) -> Element<'a, Message> {
    let ui = &app.ui;
    let author = post.entry.author;
    let lines = app.tell_orders(post.entry.conversation, |teller| {
        describe(teller, event, author)
    });
    let count = lines.len();
    let time = i18n::time_of_day(ui.lang, ui.clock, &post.at);
    let lines = lines.into_iter().enumerate().map(|(index, (icon, text))| {
        // All of them happened at the same time.
        let text = if index + 1 == count {
            i18n::in_order(ui.lang, &format!("{text} · {time}"))
        } else {
            text
        };
        let text = ui.paragraph(text, size::SMALL + 0.5, ui.colors.muted);
        let color = ui.colors.meaning(icon).unwrap_or(ui.colors.muted);
        let icon = icon.view(16.0, color);
        // It belongs to the first line of the text.
        let icon = container(icon).padding(iced::Padding::ZERO.top(2.0));
        let text = container(text).width(Fill).align_x(ui.start());
        let row = ui.row([icon.into(), text.into()]);
        row.spacing(9.0).align_y(Top).height(Shrink).into()
    });
    // It begins where everything begins that people say.
    let before = INDENT + column(ui).1 + APART;
    container(Column::with_children(lines).spacing(5.0))
        .padding(ui.pad(16.0, EDGE, 0.0, before))
        .into()
}

/// Puts something that has happened into words, line by line.
pub(crate) fn describe(teller: &Teller<'_>, event: &Body, author: PeerId) -> Vec<(Icon, String)> {
    let (lang, me, name) = (teller.lang, teller.me, teller.name);
    let is_mine = author == me;
    let by = name(author);
    let tell = |phrase, about: &str| i18n::tell(lang, phrase, &by, about);
    let pick = |mine, others| if is_mine { mine } else { others };
    let line = match event {
        Body::Ordered { orders } => return teller.deeds(author, orders),
        Body::GroupCreated { .. } => (
            icons::SPARKLES,
            tell(pick(Phrase::CreatedByYou, Phrase::CreatedBy), ""),
        ),
        Body::GroupChanged {
            name: Some(title), ..
        } => (
            icons::PENCIL,
            tell(pick(Phrase::NamedByYou, Phrase::Named), title),
        ),
        Body::GroupChanged { .. } => (
            icons::IMAGE,
            tell(pick(Phrase::NewEmblemByYou, Phrase::NewEmblem), ""),
        ),
        Body::MembersAdded { peers } if peers.contains(&me) && !is_mine => {
            (icons::USER_PLUS, tell(Phrase::AddedYou, ""))
        }
        Body::MembersAdded { peers } => {
            let names: Vec<String> = peers.iter().map(|peer| name(*peer)).collect();
            let names = i18n::everybody(lang, &names);
            (
                icons::USER_PLUS,
                tell(pick(Phrase::AddedByYou, Phrase::Added), &names),
            )
        }
        Body::MemberRemoved { peer } if *peer == author => (
            icons::LOG_OUT,
            tell(pick(Phrase::YouLeft, Phrase::Left), ""),
        ),
        Body::MemberRemoved { peer } if *peer == me => {
            (icons::USER_MINUS, tell(Phrase::RemovedYou, ""))
        }
        Body::MemberRemoved { peer } => {
            let about = name(*peer);
            (
                icons::USER_MINUS,
                tell(pick(Phrase::RemovedByYou, Phrase::Removed), &about),
            )
        }
        Body::Called {
            seconds: Some(seconds),
        } => {
            let time = i18n::duration((*seconds).into());
            if teller.charter.is_some() {
                // Nobody has called anybody there.
                let text = i18n::tell(lang, Phrase::GroupTalked, &time, "");
                return vec![(icons::PHONE_TWO, text)];
            }
            (
                icons::PHONE,
                tell(pick(Phrase::TalkedByYou, Phrase::Talked), &time),
            )
        }
        Body::Called { seconds: None } => (
            icons::PHONE_OFF,
            tell(pick(Phrase::UnansweredByYou, Phrase::MissedCall), ""),
        ),
        _ => return Vec::new(),
    };
    vec![line]
}
