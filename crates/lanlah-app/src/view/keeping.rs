//! How conversations are kept: what holds them together, for how long, and how much room
//! they take.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Color, Fill, FillPortion, Length, Shrink};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::Rule;
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Chain, Doubt, Insight, Keep, Kind, LAST, Matter, Usage, Version};

use super::connections::fact;
use super::{
    COLUMN, Deed, details, entry, filing, is_menu, is_tight, letter_of, menus, settings, unfolds,
};
use crate::app::chat::{Chat, Check};
use crate::app::dialog::{self, Question, Topic};
use crate::app::keeping::{self, Action};
use crate::app::preferences::{self, Page};
use crate::app::{App, Menu, Message};
use crate::ui::braid::{self, Braid};
use crate::ui::controls::{Side, choices_apart, danger, icon_button, link, tip, word};
use crate::ui::floating::Place;
use crate::ui::fold::named;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::markup;
use crate::ui::theme::{DISPLAY, MEDIUM, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::wire::THIN;
use crate::ui::{Element, Ui, filled, gap, icons};

/// Width of the menu about a chain.
const WIDTH: f32 = 468.0;
/// Width of the letter of a conversation in the settings.
const LETTER: f32 = 36.0;
/// People whose latest knots are shown.
const ROWS: usize = 7;
/// What can be chosen for a single conversation.
const TIMES: [Keep; 6] = [
    Keep::Days(30),
    Keep::Days(90),
    Keep::Days(180),
    Keep::Days(365),
    Keep::Days(730),
    Keep::Forever,
];
/// What can be chosen for all of them at once. There is less room for it.
const FEW_TIMES: [Keep; 4] = [
    Keep::Days(30),
    Keep::Days(180),
    Keep::Days(365),
    Keep::Forever,
];

type Items<'a> = Vec<Element<'a, Message>>;

// --- The details of a conversation ----------------------------------------------

/// What there is to know about how a conversation is kept, as rows of the list.
pub(super) fn rows<'a>(app: &'a App, chat: &Chat) -> [Element<'a, Message>; 3] {
    let ui = &app.ui;
    let colors = &ui.colors;
    let id = chat.info.id;
    let insight = chat.insight.as_ref();
    let is_broken = insight.is_some_and(|insight| !insight.chain.flaws.is_empty());
    let length = insight.map(|insight| i18n::number(insight.chain.length));
    let length: Option<Element<'a, Message>> = if is_broken {
        Some(icons::TRIANGLE_ALERT.view(16.0, colors.bad).into())
    } else {
        length.map(|length| value(ui, length))
    };
    let time = insight.map(|insight| value(ui, keeping::keep(ui.lang, insight.keep)));
    let files = insight.and_then(|insight| insight.usage.as_ref());
    let files = files.map(|usage| value(ui, i18n::bytes(usage.files)));
    [
        row(app, icons::LINK, Phrase::Chain, length, Menu::Chain(id)),
        row(
            app,
            icons::CLOCK_FADING,
            Phrase::KeepMessages,
            time,
            Menu::Keep(id),
        ),
        row(
            app,
            icons::FILES,
            Phrase::TrafficFiles,
            files,
            Menu::Files(id),
        ),
    ]
}

/// What applies at the moment, at the end of a row.
pub(super) fn value<'a>(ui: &Ui, text: String) -> Element<'a, Message> {
    let line = Line::new(text).size(size::SMALL + 0.5);
    line.color(ui.colors.muted).into()
}

/// A row that leads to a menu and says the most important thing in it.
pub(super) fn row<'a>(
    app: &'a App,
    icon: Icon,
    phrase: Phrase,
    value: Option<Element<'a, Message>>,
    menu: Menu,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let icon = container(icon.view(18.0, ui.colors.muted)).center_x(COLUMN);
    let label = Line::new(ui.say(phrase)).fill(ui.start());
    let parts = [icon.into(), label.into()];
    let row = ui.row(parts.into_iter().chain(value)).spacing(14.0);
    let is_open = app.menu.as_ref().is_some_and(|(open, _)| *open == menu);
    let tile = Tile::new(row, Look::row(&ui.colors))
        .height(38.0)
        .padding(ui.pad(0.0, 22.0, 0.0, 18.0))
        .width(Fill)
        .selected(is_open)
        .on_press_at(move |area| Message::OpenMenu(menu.clone(), Place::Beside(area)));
    named(phrase, tile)
}

// --- The chain -------------------------------------------------------------------

/// Everything about what holds a conversation together.
pub(super) fn chain(app: &App, id: ConversationId) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::Chain))
        .size(size::TITLE)
        .font(DISPLAY)
        .fill(ui.start());
    let content = Column::new()
        .push(container(title).padding([8.0, 20.0]))
        .width(WIDTH);
    let chat = app.chats.get(&id);
    let Some((chat, insight)) = chat.and_then(|chat| Some((chat, chat.insight.as_ref()?))) else {
        // It arrives in a moment.
        return content.push(Space::new().height(320.0)).into();
    };
    let chain = &insight.chain;
    let length = Line::new(i18n::number(chain.length))
        .size(40.0)
        .font(DISPLAY);
    let what = Line::new(ui.say(Phrase::ChainLength))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let what = container(what).padding(ui.pad(0.0, 0.0, 7.0, 0.0));
    let length = ui
        .row([length.into(), what.into(), gap()])
        .spacing(10.0)
        .align_y(Bottom);
    let (text, is_bad) = verdict(app, id, chain);
    let color = if is_bad {
        ui.colors.bad
    } else {
        ui.colors.muted
    };
    let head = Column::new()
        .push(length)
        .push(ui.paragraph(text, size::SMALL, color))
        .push(Space::new().height(14.0))
        .push(weave(app, id, chain))
        .push(Space::new().height(10.0));
    let facts = facts(ui, insight).into_iter();
    let facts = facts.map(|(name, value)| fact(ui, name, value));
    let page = Column::new()
        .push(container(head).padding([0.0, 20.0]))
        .extend(facts)
        .push(Space::new().height(10.0))
        .push(container(code(ui, chain)).padding(ui.pad(0.0, 14.0, 0.0, 20.0)))
        .push(
            container(check(app, id, chat.check))
                .width(Fill)
                .align_x(ui.start())
                .padding([8.0, 20.0]),
        );
    let page = List::page(ui, 0, page).on(ui.colors.raised).shrink();
    let room = (app.height() - 96.0).max(200.0);
    content.push(container(page).max_height(room)).into()
}

/// Whether the chain holds, and whether that is bad news.
fn verdict(app: &App, place: ConversationId, chain: &Chain) -> (String, bool) {
    let ui = &app.ui;
    if let Some(flaw) = chain.flaws.first() {
        let phrase = match flaw.doubt {
            Doubt::Split => Phrase::ChainSplit,
            Doubt::Backdated => Phrase::ChainBackdated,
        };
        let number = i18n::number(flaw.seq);
        let author = app.name_in(place, flaw.author);
        let text = i18n::tell(ui.lang, phrase, &author, &number);
        return (text, true);
    }
    let phrase = if chain.expected > 0 {
        Phrase::ChainWaits
    } else if chain.unlinked > 0 {
        Phrase::ChainPartly
    } else {
        Phrase::ChainWhole
    };
    (ui.say(phrase).to_owned(), false)
}

/// Everybody who has written lately, and where that begins. There is only room for so many
/// people.
fn latest(chain: &Chain) -> (Vec<PeerId>, usize) {
    let mut people: Vec<PeerId> = Vec::new();
    let mut first = chain.newest.len();
    for (position, knot) in chain.newest.iter().enumerate().rev() {
        if !people.contains(&knot.author) {
            if people.len() == ROWS {
                break;
            }
            people.push(knot.author);
        }
        first = position;
    }
    (people, first)
}

/// The knots from `first` on, in the rows of these people.
fn knots(chain: &Chain, first: usize, people: &[PeerId]) -> Vec<braid::Knot> {
    let knots = chain.newest[first..].iter().map(|knot| {
        let row = people.iter().position(|peer| *peer == knot.author);
        let names = knot.names.iter();
        braid::Knot {
            row: row.unwrap_or_default(),
            names: names.filter_map(|name| name.checked_sub(first)).collect(),
        }
    });
    knots.collect()
}

/// Shows how the latest entries are woven together.
fn weave<'a>(app: &'a App, place: ConversationId, chain: &Chain) -> Element<'a, Message> {
    let ui = &app.ui;
    let (mut people, first) = latest(chain);
    // Nobody changes their place when somebody writes.
    people.sort_by_cached_key(|peer| (app.name_in(place, *peer).to_lowercase(), *peer));
    let knots = knots(chain, first, &people);
    let rows = people.len();
    let letters = people.into_iter().map(|peer| {
        let letter = letter_of(app, place, peer, 17.0).width(20.0).grounded();
        let letter = container(letter).center_y(braid::ROW);
        tip(ui, letter, app.name_in(place, peer), Side::Top)
    });
    let braid = Braid::new(ui, knots, rows, ui.colors.raised);
    ui.row([Column::with_children(letters).into(), braid.into()])
        .spacing(12.0)
        .into()
}

fn facts(ui: &Ui, insight: &Insight) -> Vec<(Phrase, String)> {
    let chain = &insight.chain;
    let number = |count| i18n::number(count);
    let mut facts = vec![(Phrase::ChainHere, number(chain.kept))];
    let others = [
        (Phrase::ChainGone, chain.length.saturating_sub(chain.kept)),
        (Phrase::ChainExpected, chain.expected),
        (Phrase::ChainUnlinked, chain.unlinked),
    ];
    let others = others.into_iter().filter(|(_, count)| *count > 0);
    facts.extend(others.map(|(name, count)| (name, number(count))));
    if let Some(usage) = &insight.usage {
        if let Some(since) = usage.since {
            let day = i18n::day(ui.lang, &i18n::local(since), &ui.now());
            facts.push((Phrase::OldestMessage, day));
        }
        facts.push((Phrase::RoomOnDisk, i18n::bytes(usage.bytes)));
    }
    facts
}

/// What two people can compare to know that they have the same.
fn code<'a>(ui: &Ui, chain: &Chain) -> Element<'a, Message> {
    let (pairs, _) = chain.code.as_chunks::<2>();
    let groups = pairs.iter().map(|[a, b]| format!("{a:02x}{b:02x}"));
    let groups: Vec<_> = groups.collect();
    let code = groups.join(" ");
    let hint = Line::new(ui.say(Phrase::ChainCode))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let shown = Line::new(i18n::isolate(&code)).font(MONO);
    let copy = icon_button(ui, icons::COPY, 32.0).on_press(Message::Copy(code));
    let texts = Column::new()
        .push(hint.fill(ui.start()))
        .push(shown.fill(ui.start()));
    ui.row([texts.into(), tip(ui, copy, ui.say(Phrase::Copy), Side::Top)])
        .spacing(10.0)
        .into()
}

/// Goes through everything again, and says what has come of it.
fn check<'a>(app: &App, id: ConversationId, check: Option<Check>) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let ask = word(
        ui,
        ui.say(Phrase::CheckAll),
        Some(Message::Keeping(Action::Check(id))),
    );
    let (icon, text) = match check {
        None => return ask.into(),
        Some(Check::Running) => {
            let text = Line::new(ui.say(Phrase::Checking)).color(colors.muted);
            return container(text.fill(ui.start())).center_y(36.0).into();
        }
        Some(Check::Done(audit)) if audit.is_whole() => {
            let count = i18n::number(audit.checked);
            let text = i18n::tell(ui.lang, Phrase::AuditWhole, &count, "");
            (icons::SHIELD_CHECK.view(18.0, colors.good), text)
        }
        Some(Check::Done(audit)) => {
            let count = i18n::number(audit.forged + audit.missing + audit.broken);
            let text = i18n::tell(ui.lang, Phrase::AuditBroken, &count, "");
            (icons::TRIANGLE_ALERT.view(18.0, colors.bad), text)
        }
    };
    let text = ui.paragraph(text, size::SMALL + 0.5, colors.ink);
    container(ui.row([icon.into(), text.into()]).spacing(12.0))
        .center_y(Shrink)
        .padding([8.0, 0.0])
        .into()
}

// --- For how long ------------------------------------------------------------------

/// What holds for a conversation if the user decides nothing about it, and why.
fn usual(app: &App, insight: &Insight) -> (Phrase, Keep) {
    match (app.settings.storage.keep, insight.rules.keep) {
        (Some(keep), _) => (Phrase::AsInSettings, keep),
        (None, Some(keep)) => (Phrase::AsAgreedShort, keep),
        (None, None) => (Phrase::AsUsual, Keep::USUAL),
    }
}

/// For how long messages of a conversation are kept on this computer, and what the group
/// thinks about that.
pub(super) fn times(app: &App, id: ConversationId) -> Items<'_> {
    let ui = &app.ui;
    let Some(chat) = app.chats.get(&id) else {
        return Vec::new();
    };
    let Some(insight) = &chat.insight else {
        return Vec::new();
    };
    let own = insight.own_keep;
    let choice = |label: &str, value: Option<String>, keep: Option<Keep>| {
        let color = if keep == own {
            ui.colors.line
        } else {
            Color::TRANSPARENT
        };
        let mark = container(icons::CHECK.view(18.0, color)).center_x(22.0);
        let label = Line::new(label).fill(ui.start());
        let value = value.map(|text| self::value(ui, text));
        let row = [mark.into(), label.into()].into_iter().chain(value);
        Tile::new(ui.row(row).spacing(12.0), Look::row(&ui.colors))
            .height(38.0)
            .padding([0.0, 18.0])
            .width(Fill)
            .on_press(Message::Keeping(Action::Keep(id, keep)))
            .into()
    };
    let (reason, keep) = usual(app, insight);
    let title = Line::new(ui.say(Phrase::KeepMessages))
        .size(size::SMALL)
        .color(ui.colors.muted)
        .fill(ui.start());
    let usual = keeping::keep(ui.lang, keep);
    let mut items: Items<'_> = vec![
        container(title).padding([6.0, 18.0]).into(),
        choice(ui.say(reason), Some(usual), None),
    ];
    let mut times = TIMES.to_vec();
    // Somebody may have written something else into the settings.
    times.extend(own.filter(|own| !TIMES.contains(own)));
    items.extend(times.into_iter().map(|time| {
        let label = keeping::keep(ui.lang, time);
        choice(&label, None, Some(time))
    }));
    let is_group = matches!(chat.info.kind, Kind::Group { .. });
    if is_group && chat.info.joined && app.may(id, app.me, Right::Propose) {
        items.push(Space::new().height(10.0).into());
        items.push(suggestion(ui, insight, Topic::Keep));
    }
    if app.form.is_some() {
        items.push(Space::new().height(10.0).into());
        items.push(details::clear(&chat.info).in_menu(ui));
    }
    items
}

/// Leads to the vote that is going on, or to a new proposal.
pub(super) fn suggestion<'a>(ui: &Ui, insight: &Insight, topic: Topic) -> Element<'a, Message> {
    let open = insight.open.iter().rev();
    let mut open = open.filter_map(|open| match open.matter {
        Matter::Rule(rule) if topic.covers(rule) => Some((open, rule)),
        _ => None,
    });
    if let Some((open, rule)) = open.next() {
        let about = match rule {
            Rule::Keep(_) => value_of(ui, rule).to_lowercase(),
            Rule::Last(_) => ui.say(Phrase::LastMessages).to_owned(),
            _ => value_of(ui, rule),
        };
        let label = ui.say(Phrase::VoteOn).replace("{a}", &about);
        let icon = icons::VOTE.view(18.0, ui.colors.line);
        return entry(ui, icon, &label, ui.colors.ink)
            .on_press(Message::OpenAt(insight.conversation, open.id, open.place))
            .into();
    }
    let ask = dialog::Action::Propose(insight.conversation, topic);
    let phrase = match topic {
        Topic::Keep => Phrase::ProposeRule,
        Topic::Room => Phrase::ProposeRoom,
        Topic::Large => Phrase::ProposeLarge,
    };
    Deed::new(icons::VOTE, phrase, Message::Dialog(ask)).in_menu(ui)
}

/// What a rule changes, as something to choose.
fn value_of(ui: &Ui, rule: Rule) -> String {
    match rule {
        Rule::Keep(days) => keeping::keep(ui.lang, days.map_or(Keep::Forever, Keep::Days)),
        Rule::Room(mebibytes) | Rule::Large(mebibytes) => filing::amount(mebibytes),
        Rule::Last(stay) => last(ui, stay),
        // Newer versions may know others, but nobody can propose them here.
        _ => String::new(),
    }
}

/// What happens to the last messages, as something to choose.
fn last(ui: &Ui, stay: bool) -> String {
    let phrase = if stay {
        Phrase::LastStay
    } else {
        Phrase::LastGo
    };
    let count = i18n::number(LAST as u64);
    i18n::tell(ui.lang, phrase, &count, "")
}

/// Everything that can be proposed about how long messages are kept.
pub(super) fn offers() -> Vec<Rule> {
    let days = TIMES.map(|time| match time {
        Keep::Days(days) => Some(days),
        Keep::Forever => None,
    });
    let last = [true, false].map(Rule::Last);
    days.map(Rule::Keep).into_iter().chain(last).collect()
}

/// Lets the user pick what to propose to a group. `current` is what holds now.
pub(super) fn proposals<'a>(
    ui: &Ui,
    topic: Topic,
    chosen: Option<Rule>,
    current: &[Rule],
) -> Element<'a, Message> {
    let colors = &ui.colors;
    let mut before = None;
    let rows = filing::offers(topic).into_iter().map(|rule| {
        // The last messages are another question.
        let kind = std::mem::discriminant(&rule);
        let is_other = before.replace(kind).is_some_and(|before| before != kind);
        let label = Line::new(value_of(ui, rule)).font(NAME).fill(ui.start());
        if current.contains(&rule) {
            // Nobody has to vote on what holds already.
            let now = value(ui, ui.say(Phrase::Now).to_owned());
            let row = ui.row([label.color(colors.muted).into(), now]);
            return apart(is_other, row.height(44.0).padding([0.0, 28.0]));
        }
        let (mark, color) = if chosen == Some(rule) {
            (colors.line, colors.line)
        } else {
            (Color::TRANSPARENT, colors.ink)
        };
        let mark = icons::CHECK.view(21.0, mark);
        let parts = [label.color(color).into(), mark.into()];
        let tile = Tile::new(ui.row(parts).spacing(12.0), Look::row(colors))
            .height(44.0)
            .padding([0.0, 28.0])
            .width(Fill)
            .on_press(Message::Dialog(dialog::Action::Choose(rule)));
        apart(is_other, tile)
    });
    Column::with_children(rows).into()
}

/// Leaves room above something that begins anew.
fn apart<'a>(is_new: bool, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let room = is_new.then(|| Space::new().height(18.0));
    Column::new().push(room).push(content).into()
}

// --- What it said before -------------------------------------------------------------

/// What a message has said until now, the newest text first.
pub(super) fn versions(app: &App, message: OpId) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::EarlierVersions))
        .size(size::TITLE)
        .font(DISPLAY)
        .fill(ui.start());
    let content = Column::new()
        .push(container(title).padding([8.0, 20.0]))
        .width(380.0);
    let known = app.keeping.versions.as_ref();
    let Some((_, versions)) = known.filter(|(id, _)| *id == message) else {
        return content.push(Space::new().height(60.0)).into();
    };
    let now = app.ui.now();
    // The last one is what it says today, which is there to be seen already.
    let earlier = versions.iter().rev().skip(1).zip(0..);
    let rows: Vec<_> = earlier
        .map(|(version, key)| (key, version_row(app, version, &now)))
        .collect();
    let list = List::new(ui, rows).on(ui.colors.raised).shrink();
    content.push(container(list).max_height(380.0)).into()
}

fn version_row<'a>(app: &App, version: &Version, now: &ZonedDateTime) -> Element<'a, Message> {
    let ui = &app.ui;
    let time = i18n::moment(ui.lang, ui.clock, &i18n::local(version.time), now);
    let time = Line::new(time).size(size::TINY).color(ui.colors.muted);
    let text = markup::plain(&version.text);
    let content = Column::new().push(time.fill(ui.start())).push(ui.paragraph(
        text,
        size::BODY,
        ui.colors.ink,
    ));
    container(content).padding([7.0, 20.0]).width(Fill).into()
}

// --- The first page ------------------------------------------------------------------------

/// Lets somebody who is new decide how long messages are kept. It is the same as in the settings.
pub(super) fn first(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let keep = app.settings.storage.keep.unwrap_or(Keep::USUAL);
    let chosen = Line::new(keeping::keep(ui.lang, keep)).font(MEDIUM);
    let is_open = is_menu(app, &Menu::KeepAll);
    let chosen = ui.row([chosen.into(), unfolds(is_open).inherit(17.0).into()]);
    let chosen = Tile::new(chosen.spacing(8.0), Look::word(&ui.colors))
        .height(36.0)
        .centered()
        .selected(is_open)
        .on_press_at(|area| Message::OpenMenu(Menu::KeepAll, Place::Beside(area)));
    let label = Line::new(ui.say(Phrase::KeepMessages)).fill(ui.start());
    ui.row([label.into(), chosen.into()]).spacing(24.0).into()
}

/// What can be chosen there.
pub(super) fn first_times(app: &App) -> Items<'_> {
    let ui = &app.ui;
    let own = app.settings.storage.keep.unwrap_or(Keep::USUAL);
    let times = FEW_TIMES.into_iter().map(|time| {
        let label = keeping::keep(ui.lang, time);
        // Whoever leaves it as it is also goes by what a group decides.
        let choice = (time != Keep::USUAL).then_some(time);
        let choose = Message::Keeping(Action::KeepAll(choice));
        menus::option(ui, &label, time == own, choose)
    });
    times.collect()
}

// --- The settings ------------------------------------------------------------------------

/// How much room everything takes, and for how long it is kept.
pub(super) fn page(app: &App) -> settings::Sections<'_> {
    let ui = &app.ui;
    let stored = app.keeping.stored.as_ref();
    let sum =
        stored.map(|stored| i18n::bytes(stored.size + stored.kept + stored.saved + stored.watched));
    let sum = sum.unwrap_or_else(|| "…".to_owned());
    let sum = Line::new(sum).size(54.0).font(DISPLAY).fill(ui.start());

    let own = app.settings.storage.keep;
    let choice = |label: String, keep: Option<Keep>| {
        let message = Message::Keeping(Action::KeepAll(keep));
        (label, own == keep, message)
    };
    let mut times = FEW_TIMES.to_vec();
    times.extend(own.filter(|own| !FEW_TIMES.contains(own)));
    let times = times.into_iter().map(|time| {
        let label = keeping::keep(ui.lang, time);
        choice(label, Some(time))
    });
    let agreed = choice(ui.say(Phrase::AsAgreedShort).to_owned(), None);
    // In a small window, they stand closer so that they still fit on one line.
    let spacing = if is_tight(app) { 15.0 } else { 24.0 };
    let times = choices_apart(ui, spacing, [agreed].into_iter().chain(times));
    let hint = if own.is_none() {
        Phrase::AsAgreedHint
    } else {
        Phrase::KeepMessagesHint
    };
    let title = settings::texts(ui, ui.say(Phrase::KeepMessages), Some(ui.say(hint)));
    let times = Column::new()
        .push(title)
        .push(times)
        .spacing(6.0)
        .align_x(ui.start());

    let folder = app.paths.data().display().to_string();
    let open = word(
        ui,
        ui.say(Phrase::OpenFolder),
        Some(Message::OpenDataFolder),
    );
    let folder = settings::texts(
        ui,
        ui.say(Phrase::DataFolder),
        Some(&i18n::isolate(&folder)),
    );
    let mut sections: settings::Sections<'_> = vec![
        sum.into(),
        ui.hint(Phrase::StorageText).into(),
        Space::new().height(16.0).into(),
    ];
    if let Some(stored) = stored {
        sections.extend(filing::usage(app, stored));
        let more = Message::Preferences(preferences::Action::Open(Page::Files));
        let more = link(ui, ui.say(Phrase::FileSettings), Some(more));
        let ask = Message::Dialog(dialog::Action::Ask(Question::RemoveFiles));
        let clear = danger(ui, ui.say(Phrase::RemoveFiles), Some(ask));
        let clear = (stored.kept + stored.watched > 0).then(|| clear.into());
        let words = [more.into()].into_iter().chain(clear).chain([gap()]);
        let words = ui.row(words).spacing(24.0);
        sections.push(named(Phrase::FileSettings, words));
        sections.push(Space::new().height(12.0).into());
    }
    let folder = settings::spaced(ui.row([folder, open.into()]).spacing(24.0));
    sections.extend([
        named(Phrase::KeepMessages, settings::spaced(times)),
        named(Phrase::KeepLast, last_ones(app)),
        named(Phrase::DataFolder, folder),
    ]);
    let usage = stored.map_or(&[][..], |stored| &stored.usage);
    if !usage.is_empty() {
        let hint = Some(Phrase::EveryConversationHint);
        sections.push(settings::heading(ui, Phrase::EveryConversation, hint));
        let most = usage.iter().map(|usage| usage.bytes + usage.files);
        let most = most.max().unwrap_or(1);
        let known = usage
            .iter()
            // What is left of a chat that was cleared are the last links of its chain.
            .filter(|usage| usage.messages > 0 || usage.files > 0)
            .filter_map(|usage| Some((usage, app.chats.get(&usage.conversation)?)))
            .collect::<Vec<_>>();
        if known.is_empty() {
            let nothing = ui.say(Phrase::NothingStored);
            sections.push(ui.paragraph(nothing, size::BODY, ui.colors.muted).into());
        }
        sections.extend(
            known
                .into_iter()
                .map(|(usage, chat)| conversation(app, chat, usage, most)),
        );
        let (title, hint) = (Phrase::ClearEverything, Phrase::ClearEverythingHint);
        let ask = dialog::Action::Ask(Question::ClearEverything);
        let clear = danger(ui, ui.say(Phrase::Delete), Some(Message::Dialog(ask)));
        let texts = settings::texts(ui, ui.say(title), Some(ui.say(hint)));
        sections.push(named(hint, Space::new().height(18.0)));
        let row = settings::spaced(ui.row([texts, clear.into()]).spacing(24.0));
        sections.push(named(title, row));
    }
    let ask = dialog::Action::Ask(Question::RemoveEverything);
    let remove = danger(ui, ui.say(Phrase::Delete), Some(Message::Dialog(ask)));
    let hint = Some(ui.say(Phrase::RemoveAllHint));
    let texts = settings::texts(ui, ui.say(Phrase::RemoveAll), hint);
    let row = settings::spaced(ui.row([texts, remove.into()]).spacing(24.0));
    sections.push(named(Phrase::RemoveAll, row));
    sections
}

/// Whether the last messages of everything stay, however old they are.
fn last_ones(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let stay = app.settings.storage.keep_last;
    let count = i18n::number(LAST as u64);
    let hint = i18n::tell(ui.lang, Phrase::KeepLastHint, &count, "");
    let texts = settings::texts(ui, ui.say(Phrase::KeepLast), Some(&hint));
    let change = Message::Keeping(Action::KeepLast(!stay));
    Toggle::new(ui, stay, change).beside(texts).into()
}

/// A conversation on a line that is as long as the room it takes.
fn conversation<'a>(app: &'a App, chat: &Chat, usage: &Usage, most: u64) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let id = chat.info.id;
    let count = Counted::Messages.say(ui.lang, usage.messages as usize);
    let count = match usage.since {
        Some(since) => {
            let since = i18n::day_within(ui.lang, &i18n::local(since), &ui.now());
            i18n::tell(ui.lang, Phrase::NewSince, &count, &since)
        }
        None => count,
    };
    let kept = keeping::keep_for(ui.lang, usage.keep);
    let count = ui.say(Phrase::KeptFor).replace("{a}", &count);
    let count = count.replace("{b}", &kept);
    let name = Line::new(app.conversation_name(&chat.info)).font(NAME);
    let about = Line::new(count).size(size::SMALL).color(colors.muted);
    let texts = Column::new()
        .push(name.fill(ui.start()))
        .push(about.fill(ui.start()));
    // It always stands on that line, whether or not anybody is there.
    let letter = match &chat.info.kind {
        Kind::Direct(peer) => letter_of(app, None, *peer, 30.0),
        Kind::Group { emblem, .. } => Letter::group(ui, emblem, 30.0),
    };
    let letter = container(letter.width(LETTER).grounded())
        .height(Fill)
        .align_y(Bottom)
        .padding(iced::Padding::ZERO.bottom(4.0));
    let taken = usage.bytes + usage.files;
    let bytes = Line::new(i18n::bytes(taken)).color(colors.muted);
    let vote = usage.has_vote.then(|| {
        let icon = icons::VOTE.view(17.0, colors.line);
        tip(ui, icon, ui.say(Phrase::VoteBegan), Side::Top)
    });
    let first = [letter.into(), texts.into()].into_iter().chain(vote);
    let row = ui
        .row(first.chain([bytes.into()]))
        .spacing(14.0)
        .height(Fill);
    let share = (taken as f64 / most.max(1) as f64 * 1000.0).clamp(1.0, 999.0) as u16;
    let line = |width: Length| {
        let line = container(Space::new().width(Fill).height(THIN));
        Element::from(line.style(filled(colors.line)).width(width))
    };
    let rest = Space::new().width(FillPortion(1000 - share));
    let line = ui.row([line(LETTER.into()), line(FillPortion(share)), rest.into()]);
    let is_open = matches!(app.menu, Some((Menu::Keep(open), _)) if open == id);
    let tile = Tile::new(row, Look::row(colors))
        .height(54.0)
        .width(Fill)
        .selected(is_open)
        .on_press_at(move |area| Message::OpenMenu(Menu::Keep(id), Place::Beside(area)));
    named(id, Column::new().push(tile).push(line).width(Fill))
}

#[cfg(test)]
mod tests {
    use lanlah_engine::Knot;
    use lanlah_engine::wire::op::Timestamp;

    use super::*;

    fn knot(author: u8, names: &[usize]) -> Knot {
        Knot {
            author: PeerId::from_bytes([author; 32]),
            time: Timestamp::default(),
            names: names.to_vec(),
        }
    }

    #[test]
    fn only_as_many_people_are_woven_together_as_fit() {
        let chain = |newest| Chain {
            length: 0,
            kept: 0,
            unlinked: 0,
            expected: 0,
            flaws: Vec::new(),
            code: [0; 8],
            newest,
        };
        let two = chain(vec![knot(1, &[]), knot(2, &[0]), knot(1, &[0, 1])]);
        let (people, first) = latest(&two);
        assert_eq!((people.len(), first), (2, 0));
        let woven = knots(&two, first, &[1, 2].map(|n| PeerId::from_bytes([n; 32])));
        let rows: Vec<_> = woven.iter().map(|knot| knot.row).collect();
        assert_eq!(rows, [0, 1, 0]);
        assert_eq!(woven[2].names, [0, 1]);

        // Everybody has written once, each of them after the one before.
        let many = (0..20_u8).map(|n| knot(n, &[usize::from(n).saturating_sub(1)]));
        let many = chain(many.collect());
        let (people, first) = latest(&many);
        assert_eq!((people.len(), first), (ROWS, 20 - ROWS));
        let woven = knots(&many, first, &people);
        assert_eq!(woven[0].names, [0_usize; 0], "the one before is not shown");
        assert_eq!(woven[1].names, [0]);
        assert_eq!(latest(&chain(Vec::new())), (Vec::new(), 0));
    }
}
