//! Who may do what in a group.
//!
//! It is a list like that of the files in a folder: whatever is allowed is ticked, and a press
//! turns it around. Nothing changes before the block at the end of the line is pressed, and then
//! all of it does.

use iced::widget::{Column, Space, container};
use iced::{Fill, Size};
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{Order, Right, Rights, RoleId};
use lanlah_engine::{Charter, Decree, Effect, Moment, Reason};

use super::{Deed, describe, letter_of, nothing, unfolds};
use crate::app::chat::Chat;
use crate::app::dialog::{self, Question};
use crate::app::rights::{self, About, Action, Change, Page, SECTIONS, Span, Standing, Way};
use crate::app::{App, Message};
use crate::ui::choices::Choices;
use crate::ui::controls::{button, verdict, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::flow::Flow;
use crate::ui::fold::{Fold, named};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::orders;
use crate::ui::pair::Pair;
use crate::ui::pile::Pile;
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::turn::Turn;
use crate::ui::{Element, Ui, icons};

type Items<'a> = Vec<Element<'a, Message>>;

/// Width of the page, where the window has room for it.
const WIDTH: f32 = 600.0;
/// Room at the sides.
const SIDE: f32 = 28.0;
/// Height of a row.
const ROW: f32 = 38.0;
/// How far the rights of a section are moved to the side.
const STEP: f32 = 24.0;
/// What is there besides the list.
const REST: f32 = 262.0;
/// Room for the question for how long something holds.
const SPANS: f32 = 70.0;
/// Room for a mark at the end of a row.
const MARK: f32 = 34.0;
/// Seconds that can be chosen for the time between two messages.
const PAUSES: [u32; 6] = [0, 10, 30, 60, 300, 3600];
/// The same for the mebibytes that a file may have.
const SIZES: [u32; 5] = [0, 10, 100, 1 << 10, 10 << 10];

const fn act(action: Action) -> Message {
    Message::Rights(action)
}

/// The page, as long as there is such a group.
pub(super) fn view<'a>(app: &'a App, page: &'a Page) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let chat = app.chats.get(&page.group)?;
    let (charter, moment) = app.charter(page.group)?;
    let title = match page.about {
        About::Person(peer) => {
            let name = app.name_in(page.group, peer);
            i18n::tell(ui.lang, Phrase::RightsOf, &name, "")
        }
        About::Role(_) | About::Votes => ui.say(Phrase::RightsTitle).to_owned(),
    };
    let title = Line::new(title).size(size::LARGE).font(DISPLAY).middle();
    let about = Line::new(about(app, chat, charter, page))
        .size(size::SMALL)
        .color(colors.muted);
    let mut content = Column::new()
        .push(Space::new().height(24.0))
        .push(inset(title.fill(ui.start())))
        .push(inset(about.fill(ui.start())));
    if !matches!(page.about, About::Person(_)) {
        content = content.push(Space::new().height(8.0)).push(inset(
            container(tabs(app, charter, page))
                .width(Fill)
                .align_x(ui.start()),
        ));
    }
    let rows = rows(app, chat, charter, page, moment);
    let scope = list::key_of(page.about);
    let list = List::page(ui, scope, rows).on(ui.colors.raised).shrink();
    // The words above it stand in the same order.
    let place = match page.about {
        About::Person(_) => 0,
        About::Role(id) => charter.role(id).map_or(0, |role| role.rank as usize),
        About::Votes => usize::MAX,
    };
    let list = Turn::new(ui, list, page.about, place).on(ui.colors.raised);
    let spans = asks_how_long(page).then(|| container(inset(spans(ui, page))).height(SPANS));
    // What unfolds below the list takes its room from there, so that nothing moves away while
    // somebody goes through it.
    let room = (app.height() - REST).clamp(190.0, 560.0);
    let middle = Column::new()
        .push(container(list).height(Fill))
        .push(Space::new().height(12.0))
        .push(Fold::new(spans))
        .height(room + 12.0);
    let content = content
        .push(Space::new().height(10.0))
        .push(middle)
        .width(Fill);
    let content = Pair::above(content, foot(app, charter, page, moment));
    let content = container(content).width(WIDTH.min(app.width() - 40.0));
    let floating = Floating::new(content, Place::Pointer, ui.rtl(), colors)
        .key("rights")
        .veil(colors.veil)
        .on_dismiss(act(Action::Close));
    Some(floating.into())
}

fn inset<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0.0, SIDE]).width(Fill).into()
}

/// Which group it is, and what somebody is there.
fn about(app: &App, chat: &Chat, charter: &Charter, page: &Page) -> String {
    let ui = &app.ui;
    let name = i18n::embed(&app.conversation_name(&chat.info));
    let kind = ui.say(orders::kind(charter.kind).1);
    let role = match page.about {
        About::Person(peer) => orders::role(ui.lang, charter, charter.role_of(peer)),
        About::Role(_) | About::Votes => kind.to_owned(),
    };
    i18n::in_order(ui.lang, &format!("{name} · {}", i18n::embed(&role)))
}

/// All roles that something can be changed about, and at the end what needs a vote.
fn tabs<'a>(app: &'a App, charter: &Charter, page: &Page) -> Element<'a, Message> {
    let ui = &app.ui;
    let word = |content: Element<'a, Message>, about: About| {
        Tile::new(content, Look::word(&ui.colors))
            .height(36.0)
            .centered()
            .selected(about == page.about)
            .on_press(act(Action::Turn(about)))
            .into()
    };
    let roles = charter.roles().into_iter().rev();
    let roles: Vec<RoleId> = roles
        .map(|role| role.id)
        .filter(|role| *role != RoleId::OWNER)
        .collect();
    let mut chosen = roles
        .iter()
        .position(|role| page.about == About::Role(*role));
    let mut words: Items<'a> = Vec::with_capacity(roles.len() + 2);
    for role in roles {
        let name = Line::new(orders::role(ui.lang, charter, role)).font(MEDIUM);
        words.push(word(name.into(), About::Role(role)));
    }
    if app.way_to(page.group, Right::Roles).is_some() {
        let new = Message::Dialog(dialog::Action::NewRole(page.group));
        let plus = ui
            .row([
                icons::PLUS.inherit(15.0).into(),
                Line::new(ui.say(Phrase::NewRole)).into(),
            ])
            .spacing(5.0);
        let look = Look {
            text: Some(ui.colors.muted),
            ..Look::word(&ui.colors)
        };
        let new = Tile::new(plus, look).height(36.0).centered().on_press(new);
        words.push(new.into());
    }
    if page.about == About::Votes {
        chosen = Some(words.len());
    }
    let votes = ui
        .row([
            icons::SCALE.inherit(15.0).into(),
            Line::new(ui.say(Phrase::VotesTab)).font(MEDIUM).into(),
        ])
        .spacing(6.0);
    words.push(word(votes.into(), About::Votes));
    let words = Flow::new(ui, words, Size::new(22.0, 2.0));
    Choices::new(words, chosen, ui.colors.line).into()
}

fn rows<'a>(
    app: &'a App,
    chat: &'a Chat,
    charter: &'a Charter,
    page: &'a Page,
    moment: Moment,
) -> Pile<'a, Message> {
    let ui = &app.ui;
    let mut content = Pile::new();
    if page.about == About::Votes {
        content = content
            .push(inset(ui.hint(Phrase::VoteHint)))
            .push(Space::new().height(8.0));
    }
    for (number, (title, rights)) in SECTIONS.iter().enumerate() {
        let shown: Vec<(Right, Standing)> = rights
            .iter()
            .filter(|right| page.about != About::Votes || Rights::VOTABLE.has(**right))
            .map(|right| (*right, page.standing(charter, *right, app.me, moment)))
            .collect();
        if shown.is_empty() {
            continue;
        }
        content = content.push(named(title, section(ui, number, *title, &shown)));
        let shown = shown.into_iter();
        content = content.extend(shown.map(|(right, standing)| {
            let row = row(app, charter, right, standing, page.about == About::Votes);
            named(right, row)
        }));
        content = content.push(Space::new().height(8.0));
    }
    if let About::Role(role) = page.about {
        content = content.extend(more(app, chat, charter, page, role, moment));
    }
    content.extend(decrees(app, chat, page))
}

/// The name of a section, and whether everything in it is allowed.
fn section<'a>(
    ui: &Ui,
    number: usize,
    title: Phrase,
    shown: &[(Right, Standing)],
) -> Element<'a, Message> {
    let is_on = |on: bool| shown.iter().any(|(_, standing)| standing.is_on == on);
    let mark = match (is_on(true), is_on(false)) {
        (true, false) => Some((icons::CHECK, ui.colors.line)),
        (true, true) => Some((icons::MINUS, ui.colors.line)),
        _ => None,
    };
    let is_free = shown.iter().any(|(_, standing)| standing.is_free);
    let mark = mark.or_else(|| is_free.then_some((icons::PLUS, ui.colors.faint)));
    let label = Line::new(ui.say(title)).font(MEDIUM).fill(ui.start());
    line(
        ui,
        0.0,
        label,
        None,
        mark,
        is_free.then_some(Action::ToggleAll(number)),
    )
}

/// Something that can be allowed or not.
fn row<'a>(
    app: &App,
    charter: &Charter,
    right: Right,
    standing: Standing,
    about_votes: bool,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let mark = match (standing.is_on, standing.is_free) {
        (true, _) => Some((icons::CHECK, colors.line)),
        (false, true) => Some((icons::PLUS, colors.faint)),
        (false, false) => None,
    };
    // What is going to be different has the colour of the line until it is.
    let color = if standing.change != Change::Nothing {
        colors.line
    } else if standing.is_on {
        colors.ink
    } else {
        colors.muted
    };
    let label = Line::new(ui.say(orders::right(right)))
        .color(color)
        .fill(ui.start());
    // Whoever decides what needs a vote sees that already.
    let source = source(app, charter, right, standing).filter(|_| !about_votes);
    let press = standing.is_free.then_some(Action::Toggle(right));
    line(ui, STEP, label, source, mark, press)
}

/// Where it comes from that somebody may do something, if that is not obvious.
fn source(app: &App, charter: &Charter, right: Right, standing: Standing) -> Option<String> {
    let ui = &app.ui;
    let Some(verdict) = standing.verdict else {
        // Roles can have it, but nobody can use it alone.
        return charter
            .by_vote
            .has(right)
            .then(|| ui.say(Phrase::FromVote).to_owned());
    };
    match standing.change {
        Change::Nothing => {}
        Change::Decided => return None,
        Change::Usual => return Some(ui.say(Phrase::AsTheirRole).to_owned()),
    }
    match verdict.reason {
        Reason::Exception(exception) => {
            let group = app.rights.as_ref()?.group;
            let by = exception.by.map(|by| app.name_in(group, by));
            let by = by.map(|by| i18n::tell(ui.lang, Phrase::FromPerson, &by, ""));
            let until = app.tell_orders(group, |teller| teller.until(exception.until));
            let parts: Vec<String> = by.into_iter().chain(until).collect();
            Some(i18n::in_order(ui.lang, &parts.join(" · ")))
        }
        Reason::Vote => Some(ui.say(Phrase::FromVote).to_owned()),
        Reason::Role(_) | Reason::Outside => None,
    }
}

fn line<'a>(
    ui: &Ui,
    step: f32,
    label: Line,
    source: Option<String>,
    mark: Option<(Icon, iced::Color)>,
    action: Option<Action>,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = match mark {
        Some((icon, color)) => container(icon.view(18.0, color)).center_x(MARK).into(),
        None => Space::new().width(MARK).into(),
    };
    let source = source.map(|source| {
        let line = Line::new(source).size(size::TINY);
        line.color(ui.colors.muted).into()
    });
    let parts = [Space::new().width(step).into(), label.into()];
    let parts = parts.into_iter().chain(source).chain([mark]);
    Tile::new(ui.row(parts).spacing(8.0), Look::row(&ui.colors))
        .height(ROW)
        .padding(ui.pad(0.0, SIDE - 8.0, 0.0, SIDE))
        .width(Fill)
        .on_press_maybe(action.map(act))
        .into()
}

/// What else there is to a role: its limits, who has it, and what can be done with it.
fn more<'a>(
    app: &'a App,
    chat: &'a Chat,
    charter: &Charter,
    page: &Page,
    id: RoleId,
    moment: Moment,
) -> Items<'a> {
    let ui = &app.ui;
    let Some(role) = charter.role(id) else {
        return Vec::new();
    };
    let is_free = page.standing(charter, Right::Write, app.me, moment).is_free;
    let mut items: Items<'a> = Vec::new();
    if is_free || role.pause > 0 || role.size > 0 {
        let pause = page.pause.unwrap_or(role.pause);
        let pauses = offers(&PAUSES, pause).into_iter().map(|seconds| {
            let label = match seconds {
                0 => ui.say(Phrase::NoLimit).to_owned(),
                _ => i18n::seconds(ui.lang, seconds),
            };
            (label, seconds == pause, Action::Pause(seconds))
        });
        let largest = page.size.unwrap_or(role.size);
        let sizes = offers(&SIZES, largest).into_iter().map(|mebibytes| {
            let label = match mebibytes {
                0 => ui.say(Phrase::NoLimit).to_owned(),
                _ => i18n::bytes(u64::from(mebibytes) << 20),
            };
            (label, mebibytes == largest, Action::Size(mebibytes))
        });
        items.push(inset(heading(ui, Phrase::Limits)));
        items.push(inset(choice(ui, Phrase::PauseTitle, pauses, is_free)));
        items.push(inset(choice(ui, Phrase::SizeTitle, sizes, is_free)));
        items.push(Space::new().height(8.0).into());
    }
    let mut holders: Vec<String> = chat
        .info
        .members
        .iter()
        .filter(|peer| charter.role_of(**peer) == id)
        .map(|peer| app.name_in(chat.info.id, *peer))
        .collect();
    holders.sort_by_cached_key(|name| name.to_lowercase());
    let holders = if holders.is_empty() {
        ui.say(Phrase::Nobody).to_owned()
    } else {
        i18n::in_order(ui.lang, &i18n::list(ui.lang, &holders))
    };
    items.push(inset(heading(ui, Phrase::WhoHasIt)));
    items.push(inset(ui.paragraph(
        holders,
        size::SMALL + 0.5,
        ui.colors.muted,
    )));
    if is_free {
        let rename = dialog::Action::RenameRole(page.group, id);
        let rename = Deed::new(icons::PENCIL, Phrase::RenameRole, Message::Dialog(rename));
        let moves = [
            (true, icons::ARROW_UP, Phrase::RoleHigher),
            (false, icons::ARROW_DOWN, Phrase::RoleLower),
        ];
        let moves = moves.into_iter().filter(|(is_up, ..)| {
            let rank = rights::new_rank(charter, id, *is_up);
            let orders = rank.map(|rank| [Order::Rank { role: id, rank }]);
            orders.is_some_and(|orders| app.way_for(page.group, &orders).is_some())
        });
        let moves = moves
            .map(|(is_up, icon, phrase)| Deed::new(icon, phrase, act(Action::Move(id, is_up))));
        let ask = Question::EndRole(page.group, id);
        let ask = Message::Dialog(dialog::Action::Ask(ask));
        let remove = Deed::bad(icons::TRASH_2, Phrase::RemoveRole, ask);
        let remove = (!id.is_built_in()).then_some(remove);
        let deeds = [rename].into_iter().chain(moves).chain(remove);
        items.push(Space::new().height(8.0).into());
        items.extend(deeds.map(|deed| {
            container(deed.in_menu(ui))
                .padding(ui.pad(0.0, 0.0, 0.0, 8.0))
                .into()
        }));
    }
    items.push(Space::new().height(10.0).into());
    items
}

/// What can be chosen, with what holds already if that is something else.
pub(super) fn offers(usual: &[u32], now: u32) -> Vec<u32> {
    let mut all = usual.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_unstable();
    }
    all
}

fn heading(ui: &Ui, phrase: Phrase) -> Line {
    let line = Line::new(ui.say(phrase)).font(MEDIUM);
    line.fill(ui.start())
}

/// A few things to choose from, below what they are about.
fn choice<'a>(
    ui: &Ui,
    title: Phrase,
    choices: impl Iterator<Item = (String, bool, Action)>,
    is_free: bool,
) -> Element<'a, Message> {
    let mut chosen = None;
    let words = choices.enumerate().map(|(at, (label, is_chosen, action))| {
        if is_chosen {
            chosen = Some(at);
        }
        let label = Line::new(label).size(size::SMALL + 0.5).font(MEDIUM);
        Tile::new(label, Look::word(&ui.colors))
            .height(32.0)
            .centered()
            .selected(is_chosen)
            .on_press_maybe(is_free.then(|| act(action)))
            .into()
    });
    let words: Items<'a> = words.collect();
    let title = Line::new(ui.say(title))
        .size(size::SMALL)
        .color(ui.colors.muted);
    Column::new()
        .push(Space::new().height(4.0))
        .push(title.fill(ui.start()))
        .push(Choices::new(
            Flow::new(ui, words, Size::new(18.0, 0.0)),
            chosen,
            ui.colors.line,
        ))
        .align_x(ui.start())
        .into()
}

/// Everything that was ever decided, closed at first. What does not hold because of the user
/// comes before that.
fn decrees<'a>(app: &'a App, chat: &'a Chat, page: &Page) -> Items<'a> {
    let ui = &app.ui;
    let Some(insight) = &chat.insight else {
        return Vec::new();
    };
    let mut items: Items<'a> = Vec::new();
    let undone = insight.overruled.iter();
    items.extend(undone.map(|decree| overruled(app, page.group, decree)));
    let count = insight.decrees.len();
    let count = Line::new(i18n::number(count as u64))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let fold = unfolds(page.shows_decrees);
    let fold = container(fold.view(17.0, ui.colors.muted)).center_x(MARK);
    let parts = [
        heading(ui, Phrase::DecidedTitle).into(),
        count.into(),
        fold.into(),
    ];
    let head = Tile::new(ui.row(parts).spacing(8.0), Look::row(&ui.colors))
        .height(ROW)
        .padding(ui.pad(0.0, SIDE - 8.0, 0.0, SIDE))
        .width(Fill)
        .on_press(act(Action::ShowDecrees(!page.shows_decrees)));
    items.push(named(Phrase::DecidedTitle, head));
    if !page.shows_decrees {
        return items;
    }
    if insight.decrees.is_empty() {
        items.push(nothing(ui, Phrase::NothingDecided, None));
    }
    items.extend(
        insight
            .decrees
            .iter()
            .map(|decree| entry(app, page.group, decree)),
    );
    items
}

/// Something that was decided, by whom and when.
fn entry<'a>(app: &'a App, group: ConversationId, decree: &Decree) -> Element<'a, Message> {
    let ui = &app.ui;
    let holds = decree.effect == Effect::Counts;
    let color = if holds {
        ui.colors.ink
    } else {
        ui.colors.muted
    };
    let time = i18n::exactly(ui.lang, &i18n::local(decree.time), &ui.now());
    let time = if holds {
        time
    } else {
        let time = format!("{time} · {}", ui.say(Phrase::WithoutEffect));
        i18n::in_order(ui.lang, &time)
    };
    let time = Line::new(time).size(size::TINY).color(ui.colors.muted);
    let content = Column::new()
        .push(time.fill(ui.start()))
        .push(ui.paragraph(told(app, group, decree), size::SMALL + 0.5, color))
        .align_x(ui.start());
    let content = container(content).padding([6.0, SIDE]).width(Fill);
    named((decree.author, decree.seq), content)
}

/// Something that does not hold because the user did not know about it yet.
fn overruled<'a>(app: &'a App, group: ConversationId, decree: &Decree) -> Element<'a, Message> {
    let ui = &app.ui;
    let author = app.name_in(group, decree.author);
    let why = i18n::tell(ui.lang, Phrase::OverruledText, &author, "");
    let hold = act(Action::Hold(group, decree.author, decree.seq));
    let content = Column::new()
        .push(heading(ui, Phrase::OverruledTitle))
        .push(ui.paragraph(told(app, group, decree), size::SMALL + 0.5, ui.colors.ink))
        .push(ui.paragraph(why, size::SMALL, ui.colors.muted))
        .push(word(ui, ui.say(Phrase::LetHold), Some(hold)))
        .align_x(ui.start());
    let content = container(content).padding([6.0, SIDE]).width(Fill);
    named((Phrase::OverruledTitle, decree.author, decree.seq), content)
}

/// A decision in words, line by line.
fn told(app: &App, group: ConversationId, decree: &Decree) -> String {
    let lines = app.tell_orders(group, |teller| {
        describe(teller, &decree.body, decree.author)
    });
    let lines: Vec<String> = lines.into_iter().map(|(_, text)| text).collect();
    lines.join("\n")
}

/// What is about to change, for how long, and what makes it so.
fn foot<'a>(app: &'a App, charter: &Charter, page: &Page, moment: Moment) -> Element<'a, Message> {
    let ui = &app.ui;
    let close = word(ui, ui.say(Phrase::Close), Some(act(Action::Close)));
    let mut all = SECTIONS.iter().flat_map(|(_, rights)| *rights);
    let is_free = all.any(|right| page.standing(charter, *right, app.me, moment).is_free);
    let count = page.count();
    let text = if count > 0 {
        Counted::Changes.say(ui.lang, count)
    } else if is_free {
        String::new()
    } else if charter.may(app.me, Right::Roles, moment) {
        ui.say(Phrase::OnlyAbove).to_owned()
    } else {
        ui.say(Phrase::OnlyLook).to_owned()
    };
    let color = if count > 0 {
        ui.colors.ink
    } else {
        ui.colors.muted
    };
    let text = Line::new(text).size(size::SMALL + 0.5).color(color);
    let text = text.fill(ui.start());
    if !is_free {
        let row = ui.row([text.into(), close.into(), Space::new().width(SIDE).into()]);
        return row.padding(ui.pad(0.0, 0.0, 14.0, SIDE)).into();
    }
    let needs_vote = charter.by_vote.has(Right::Roles) && !matches!(page.about, About::Person(_));
    let label = if needs_vote {
        Phrase::Propose
    } else {
        Phrase::Save
    };
    let save = button(ui, ui.say(label), (count > 0).then(|| act(Action::Save)));
    let row = ui
        .row([text.into(), close.into(), save.into()])
        .spacing(22.0)
        .padding(ui.pad(0.0, 0.0, 0.0, SIDE));
    row.into()
}

/// Whether the user can say for how long something is going to hold.
fn asks_how_long(page: &Page) -> bool {
    matches!(page.about, About::Person(_)) && page.count() > 0
}

/// For how long an exception is going to hold.
fn spans<'a>(ui: &Ui, page: &Page) -> Element<'a, Message> {
    let voice = page.is_live().then_some(Span::Voice);
    let spans = [Span::Good, Span::Hour, Span::Day, Span::Week];
    let spans = voice.into_iter().chain(spans).map(|span| {
        let is_chosen = span == page.span;
        (span.say(ui.lang), is_chosen, Action::Span(span))
    });
    choice(ui, Phrase::HowLong, spans, true)
}

// --- Menus --------------------------------------------------------------------------------

/// What the user can do so that somebody gets a role, and whether that needs a vote.
fn promotion(
    app: &App,
    group: ConversationId,
    peer: PeerId,
    role: RoleId,
) -> Option<(Message, Way)> {
    let give = |role| Order::Give { peer, role };
    if role == RoleId::OWNER {
        let chat = app.chats.get(&group)?;
        if app.orphaned_since(chat).is_some() {
            return Some((act(Action::Elect(group, peer)), Way::Vote));
        }
        let way = app.way_for(group, &[give(role)])?;
        // Nobody gives everything away by accident.
        let ask = dialog::Action::Ask(Question::HandOver(group, peer));
        let is_own = peer != app.me && way == Way::Alone;
        let give = act(Action::Give(group, peer, role));
        return Some((if is_own { Message::Dialog(ask) } else { give }, way));
    }
    let way = app.way_for(group, &[give(role)])?;
    Some((act(Action::Give(group, peer, role)), way))
}

/// Whether there is any other role that the user could give to somebody.
pub(super) fn has_choice(app: &App, group: ConversationId, peer: PeerId) -> bool {
    app.charter(group).is_some_and(|(charter, _)| {
        let now = charter.role_of(peer);
        let mut others = charter.roles().into_iter().filter(|role| role.id != now);
        others.any(|role| promotion(app, group, peer, role.id).is_some())
    })
}

/// The roles that somebody can get.
pub(super) fn roles(app: &App, group: ConversationId, peer: PeerId) -> Items<'_> {
    let ui = &app.ui;
    let Some((charter, _)) = app.charter(group) else {
        return Vec::new();
    };
    let now = charter.role_of(peer);
    let mut items: Items<'_> = vec![super::menus::title(ui, Phrase::Role)];
    for role in charter.roles() {
        let is_now = role.id == now;
        let way = promotion(app, group, peer, role.id).filter(|_| !is_now);
        if !is_now && way.is_none() {
            continue;
        }
        let mark = if is_now {
            ui.colors.line
        } else {
            iced::Color::TRANSPARENT
        };
        let mark = container(icons::CHECK.view(18.0, mark)).center_x(22.0);
        let name = Line::new(orders::role(ui.lang, charter, role.id));
        let needs_vote = matches!(way, Some((_, Way::Vote)));
        let vote = needs_vote.then(|| {
            let vote = Line::new(ui.say(Phrase::FromVote)).size(size::SMALL);
            vote.color(ui.colors.muted).into()
        });
        let parts = [mark.into(), name.fill(ui.start()).into()];
        let row = ui.row(parts.into_iter().chain(vote)).spacing(12.0);
        let tile = Tile::new(row, Look::row(&ui.colors))
            .height(38.0)
            .padding([0.0, 18.0])
            .width(Fill)
            .on_press_maybe(way.map(|(message, _)| message));
        items.push(tile.into());
    }
    items
}

/// What the user can ask for in the voice of a group.
pub(super) fn wishes(app: &App, group: ConversationId) -> Items<'_> {
    let ui = &app.ui;
    let wishes = [
        (Right::Speak, icons::MIC, Phrase::HandToSpeak),
        (Right::Show, icons::SCREEN_SHARE, Phrase::HandToShow),
    ];
    let wishes = wishes
        .into_iter()
        .filter(|(right, ..)| !app.may(group, app.me, *right));
    let deeds = wishes.map(|(right, icon, phrase)| {
        Deed::new(icon, phrase, act(Action::Raise(group, right.into()))).in_menu(ui)
    });
    deeds.collect()
}

/// Everybody who raises a hand, whoever has done so first at the beginning.
pub(super) fn hands(app: &App, group: ConversationId) -> Element<'_, Message> {
    let ui = &app.ui;
    let rows = app.hands(group).into_iter().map(|(peer, hand)| {
        let name = app.name_in(group, peer);
        let since = i18n::time_of_day(ui.lang, ui.clock, &i18n::local(hand.since));
        let wants = format!("{} · {since}", ui.say(orders::wish(hand.wants)));
        let texts = Column::new()
            .push(Line::new(name.as_str()).font(NAME).fill(ui.start()))
            .push(
                Line::new(i18n::in_order(ui.lang, &wants))
                    .size(size::SMALL)
                    .color(ui.colors.muted)
                    .fill(ui.start()),
            );
        let not_now = act(Action::Lower(group, peer));
        let allow = Action::Let(group, peer, hand.wants, Some(true), span(hand.wants));
        let row = ui.row([
            letter_of(app, group, peer, 28.0)
                .width(34.0)
                .grounded()
                .into(),
            texts.into(),
            verdict(
                ui,
                false,
                ui.say(Phrase::NotAtTheMoment),
                false,
                Some(not_now),
            )
            .into(),
            verdict(ui, true, ui.say(Phrase::AllowIt), false, Some(act(allow))).into(),
        ]);
        let row = row.spacing(10.0).height(56.0).padding([0.0, 20.0]);
        (list::key(peer.as_bytes()), row.into())
    });
    let rows: Vec<_> = rows.collect();
    let is_empty = rows.is_empty();
    let content = Column::new()
        .push(super::origin::title(ui, Phrase::HandsTitle))
        .width(440.0);
    if is_empty {
        return content.push(nothing(ui, Phrase::NoHands, None)).into();
    }
    content
        .push(container(List::new(ui, rows).on(ui.colors.raised).shrink()).max_height(380.0))
        .into()
}

/// For how long somebody may do something who has raised a hand: in a voice as long as that goes
/// on, and otherwise for a day.
pub(super) const fn span(wants: Rights) -> Span {
    if Rights::LIVE.covers(wants) {
        Span::Voice
    } else {
        Span::Day
    }
}

/// Lets somebody do what they ask for.
pub(super) const fn grant(wants: Rights) -> Phrase {
    if wants.has(Right::Write) {
        Phrase::LetWrite
    } else {
        Phrase::LetMore
    }
}
