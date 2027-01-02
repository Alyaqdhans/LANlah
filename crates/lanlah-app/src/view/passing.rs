//! How a show gets around, for whoever wants to know exactly.
//!
//! Everybody has a line that stands for all of its pictures. It says which share of them they
//! hand on, so together these lines are one whole.

use iced::widget::{Column, container};
use lanlah_engine::wire::file::Held;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Flow, Share};

use super::connections::fact;
use super::show::{megabits, percent, time};
use crate::app::{App, Message};
use crate::ui::controls::{Side, tip};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::parts::Parts;
use crate::ui::theme::{MEDIUM, NAME, size};
use crate::ui::{Element, Ui};

/// Everybody up to this number has a line.
const LINES: usize = 8;
/// Into how many parts a line is divided.
const PARTS: u64 = 1000;

/// How the show of somebody gets around, if there is anything to say about that.
pub(super) fn view(app: &App, owner: PeerId) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let flow = app.show.passing(owner)?.read();
    let is_own = owner == app.me;
    let facts = facts(app, &flow, is_own);
    let mut people = flow.shares.clone();
    // What the user hands on stands below, among the numbers.
    people.retain(|share| share.peer != app.me);
    if is_own {
        // Some of those who watch get everything from the others.
        let audience = app.show.shows.audience.iter();
        let is_new = |peer: &&PeerId| flow.shares.iter().all(|share| share.peer != **peer);
        people.extend(audience.filter(is_new).map(|peer| Share::nothing(*peer)));
    } else {
        people.retain(|share| share.bits > 0);
    }
    // A single person has a single way.
    if people.len() < 2 && !flow.is_shared && facts.is_empty() {
        return None;
    }
    let title = if is_own {
        Phrase::PassingOn
    } else {
        Phrase::PassingFrom
    };
    let title = Line::new(ui.say(title)).size(size::SMALL + 0.5).font(NAME);
    let title = container(title.fill(ui.start())).padding(ui.pad(12.0, 20.0, 4.0, 20.0));
    let mut content = Column::new().push(title);

    // Whoever does the most comes first.
    let weight = |share: &Share| {
        if is_own && flow.is_shared {
            share.handed
        } else {
            share.bits
        }
    };
    people.sort_by_key(|share| (std::cmp::Reverse(weight(share)), share.peer));
    let all: u64 = people.iter().map(&weight).sum();
    let rest = people.split_off(people.len().min(LINES));
    let mut first = 0;
    // What the line of everybody stands for.
    let hint = match (is_own, flow.is_shared) {
        (false, _) => Phrase::PassingFromHint,
        (true, true) => Phrase::PassingOnHint,
        (true, false) => Phrase::PassingToHint,
    };
    for share in &people {
        let count = weight(share) * PARTS / all.max(1);
        let does_nothing = is_own && flow.is_shared && share.handed == 0;
        let rows = if does_nothing {
            Vec::new()
        } else {
            vec![(first, count)]
        };
        first += count;
        content = content.push(person(app, share, rows, count, hint));
    }
    if !rest.is_empty() {
        let text = Counted::Others.say(ui.lang, rest.len());
        let text = Line::new(text).size(size::SMALL).color(ui.colors.muted);
        content = content.push(container(text).padding([6.0, 20.0]));
    }
    let facts = facts.into_iter();
    let facts = facts.map(|(name, value)| fact(ui, name, value));
    Some(content.extend(facts).into())
}

/// Somebody, and which share of the pictures comes from them or goes through their hands.
fn person<'a>(
    app: &App,
    share: &Share,
    rows: Vec<(u64, u64)>,
    count: u64,
    hint: Phrase,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = Line::new(i18n::embed(&app.name_in(app.voice.place(), share.peer)));
    let name = name.size(size::SMALL).font(MEDIUM);
    let percent = i18n::isolate(&format!("{:.0} %", count as f64 * 100.0 / PARTS as f64));
    let speed = megabits(share.bits as u32);
    let value = if share.bits == 0 {
        ui.say(Phrase::GetsFromOthers).to_owned()
    } else if rows.is_empty() {
        speed
    } else {
        i18n::in_order(ui.lang, &format!("{percent} · {speed}"))
    };
    let value = Line::new(value).size(size::TINY).color(ui.colors.muted);
    let head = ui.row([name.fill(ui.start()).into(), value.into()]);
    let parts = Parts::new(ui, &Held::Rows(rows), &[], Some(PARTS)).own();
    let parts = tip(ui, parts, ui.say(hint), Side::Top);
    let content = Column::new().push(head.spacing(10.0)).push(parts);
    let content = content.extend(helps(ui, share));
    let content = content.extend(does_without(ui, share));
    let content = content.extend(sees_later(ui, share));
    let content = content.spacing(3.0).padding([5.0, 20.0]);
    content.align_x(ui.start()).into()
}

/// How much somebody hands on, and how much they could.
fn helps<'a>(ui: &Ui, share: &Share) -> Option<Element<'a, Message>> {
    if share.handed == 0 {
        return None;
    }
    let mut text = megabits(share.handed as u32);
    if let Some(free) = share.free {
        text = i18n::tell(ui.lang, Phrase::Of, &text, &megabits(free as u32));
    }
    let text = i18n::tell(ui.lang, Phrase::HandsOn, &text, "");
    let text = Line::new(text).size(size::TINY).color(ui.colors.muted);
    Some(text.into())
}

/// Which part of the pictures somebody has no room for.
fn does_without<'a>(ui: &Ui, share: &Share) -> Option<Element<'a, Message>> {
    (share.left_out > 0.005).then(|| {
        let part = percent(share.left_out);
        let text = i18n::tell(ui.lang, Phrase::DoesWithout, &part, "");
        let text = Line::new(text).size(size::TINY).color(ui.colors.muted);
        text.into()
    })
}

/// How much later than possible somebody sees everything.
fn sees_later<'a>(ui: &Ui, share: &Share) -> Option<Element<'a, Message>> {
    (!share.hold.is_zero()).then(|| {
        let text = i18n::tell(ui.lang, Phrase::SeesLater, &time(share.hold), "");
        let text = Line::new(text).size(size::TINY).color(ui.colors.muted);
        text.into()
    })
}

/// The numbers about it.
fn facts(app: &App, flow: &Flow, is_own: bool) -> Vec<(Phrase, String)> {
    let sum = |what: fn(&Share) -> u64| -> u64 { flow.shares.iter().map(what).sum() };
    let mut facts = Vec::new();
    if is_own && flow.is_shared {
        let (own, others) = (sum(|share| share.bits), sum(|share| share.handed));
        facts.push((Phrase::YouSend, megabits(own as u32)));
        facts.push((Phrase::OthersSend, megabits(others as u32)));
    }
    let mut own = flow.shares.iter().filter(|share| share.peer == app.me);
    if let Some(own) = own.next().filter(|own| own.handed > 0) {
        facts.push((Phrase::YouHandOn, megabits(own.handed as u32)));
    }
    if let Some(line) = flow.line {
        facts.push((Phrase::YourLine, megabits(line as u32)));
    }
    facts
}
