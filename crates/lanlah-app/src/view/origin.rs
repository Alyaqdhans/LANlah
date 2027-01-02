//! Where messages come from: everything there is to know about them besides what they say.

use std::time::Duration;

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill};
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::{Entry, Giver, Origin, Progress, Tie};

use super::connections::{self, fact};
use super::{letter_of, standing};
use crate::app::{App, Menu, Message, Talk};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::markup;
use crate::ui::theme::{DISPLAY, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, gap, icons};

/// Width of the menus.
const WIDTH: f32 = 468.0;
/// Pairs of bytes in one line of a fingerprint.
const LINE: usize = 8;
/// Whatever takes longer is not worth any milliseconds.
const LONG: Duration = Duration::from_secs(10);

/// Bytes as groups of digits.
fn digits(bytes: &[u8]) -> Vec<String> {
    let group = |pair: &[u8]| match pair {
        [first, second] => format!("{first:02x}{second:02x}"),
        [last] => format!("{last:02x}"),
        _ => String::new(),
    };
    bytes.chunks(2).map(group).collect()
}

pub(super) fn title<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let title = Line::new(ui.say(phrase)).size(size::TITLE).font(DISPLAY);
    container(title.fill(ui.start()))
        .padding([8.0, 20.0])
        .into()
}

/// How long something has taken from whoever wrote it.
fn delay(ui: &Ui, time: Duration) -> String {
    if time.is_zero() {
        // Or the clocks of both do not agree.
        return ui.say(Phrase::AtOnce).to_owned();
    }
    let time = if time < LONG {
        i18n::isolate(&format!("{} ms", time.as_millis()))
    } else {
        i18n::span(ui.lang, time.as_millis() as u64)
    };
    i18n::tell(ui.lang, Phrase::Later, &time, "")
}

// --- A single message ---------------------------------------------------------------

/// Everything about a message.
pub(super) fn page(app: &App, id: OpId) -> Element<'_, Message> {
    let ui = &app.ui;
    let content = Column::new()
        .push(title(ui, Phrase::OriginTitle))
        .width(WIDTH);
    let origin = app.keeping.origin.as_ref();
    let Some(origin) = origin.filter(|origin| origin.id == id) else {
        // It arrives in a moment.
        return content.push(Space::new().height(320.0)).into();
    };
    let number = Line::new(i18n::number(origin.before + 1)).size(40.0);
    let all = i18n::number(origin.before + 1 + origin.after);
    let what = Line::new(i18n::tell(ui.lang, Phrase::OriginNumber, &all, ""))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let what = container(what).padding(ui.pad(0.0, 0.0, 7.0, 0.0));
    let number = ui
        .row([number.font(DISPLAY).into(), what.into(), gap()])
        .spacing(10.0)
        .align_y(Bottom);
    let head = Column::new().push(number).push(verdict(app, origin));
    let facts = facts(app, origin).into_iter();
    let facts = facts.map(|(name, value)| fact(ui, name, value));
    let mut page = Column::new()
        .push(container(head).padding([0.0, 20.0]))
        .push(Space::new().height(12.0))
        .extend(facts);
    if !origin.names.is_empty() {
        page = page
            .push(Space::new().height(12.0))
            .push(small(ui, Phrase::BuildsOn))
            .extend(origin.names.iter().map(|named| tie(app, named)));
    }
    page = page.push(Space::new().height(12.0)).push(print(
        ui,
        Phrase::Fingerprint,
        origin.id.as_bytes(),
    ));
    if let Some(signature) = &origin.signature {
        page = page.push(print(ui, Phrase::Signature, signature.as_bytes()));
    }
    let page = List::page(ui, 0, page).on(ui.colors.raised).shrink();
    let room = (app.height() - 96.0).max(200.0);
    content.push(container(page).max_height(room)).into()
}

/// Whether it is what its author has written.
fn verdict<'a>(app: &App, origin: &Origin) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (icon, phrase, color) = match (origin.is_genuine, origin.signature) {
        (true, _) => {
            let icon = icons::SHIELD_CHECK.view(18.0, colors.good);
            (icon, Phrase::OriginGenuine, colors.muted)
        }
        (false, None) => {
            let icon = icons::BAN.view(18.0, colors.muted);
            (icon, Phrase::OriginDeleted, colors.muted)
        }
        (false, Some(_)) => {
            let icon = icons::TRIANGLE_ALERT.view(18.0, colors.bad);
            (icon, Phrase::OriginForged, colors.bad)
        }
    };
    let name = app.name_in(app.open, origin.author);
    let text = i18n::tell(ui.lang, phrase, &name, "");
    let text = ui.paragraph(text, size::SMALL, color);
    ui.row([icon.into(), text.into()]).spacing(10.0).into()
}

fn facts(app: &App, origin: &Origin) -> Vec<(Phrase, String)> {
    let ui = &app.ui;
    let time = i18n::exactly(ui.lang, &i18n::local(origin.time), &ui.now());
    let mut facts = vec![(Phrase::WrittenAt, time)];
    if let Some(arrival) = origin.arrival {
        let time = arrival.time.since(origin.time);
        facts.push((Phrase::ArrivedAt, delay(ui, time)));
        facts.push((
            Phrase::HandedOverBy,
            i18n::isolate(&app.name_in(app.open, arrival.via)),
        ));
    }
    facts.push((Phrase::OwnNumber, i18n::number(origin.seq)));
    facts.push((Phrase::EntriesSince, i18n::number(origin.after)));
    if let Some(size) = origin.size {
        let size = i18n::isolate(&format!("{} B", i18n::number(size)));
        facts.push((Phrase::SizeOnTheWay, size));
    }
    facts
}

fn small<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let line = Line::new(ui.say(phrase)).size(size::SMALL);
    let line = line.color(ui.colors.muted).fill(ui.start());
    container(line).padding([2.0, 20.0]).into()
}

/// Something that its author had seen. Leads there if it can be seen here as well.
fn tie<'a>(app: &'a App, tie: &Tie) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let muted = |text: String| Line::new(text).size(size::SMALL + 0.5).color(colors.muted);
    let Some(known) = &tie.known else {
        let digits = digits(&tie.id.as_bytes()[..4]).join(" ");
        let row = ui.row([
            muted(ui.say(Phrase::NotHereAnyMore).to_owned())
                .fill(ui.start())
                .into(),
            muted(i18n::isolate(&digits)).font(MONO).into(),
        ]);
        return row.height(34.0).padding([0.0, 20.0]).into();
    };
    let name = app.name_in(app.open, known.author);
    let letter = letter_of(app, app.open, known.author, 17.0);
    let letter = letter.width(20.0).grounded();
    let number = muted(i18n::isolate(&format!("#{}", known.seq)));
    let text = match &known.text {
        Some(text) => Line::new(markup::plain(text)).size(size::SMALL + 0.5),
        None => muted(ui.say(Phrase::OnlyAChange).to_owned()),
    };
    let row = ui
        .row([
            letter.into(),
            Line::new(name).size(size::SMALL + 0.5).font(NAME).into(),
            text.fill(ui.start()).into(),
            number.into(),
        ])
        .spacing(10.0);
    if known.text.is_none() {
        return row.height(34.0).padding([0.0, 20.0]).into();
    }
    Tile::new(row, Look::row(colors))
        .height(34.0)
        .padding([0.0, 20.0])
        .width(Fill)
        .on_press(Message::Talk(Talk::GoTo(tie.id, known.place)))
        .into()
}

/// Bytes that nobody reads, but that somebody may want to compare.
fn print<'a>(ui: &Ui, name: Phrase, bytes: &[u8]) -> Element<'a, Message> {
    let groups = digits(bytes);
    let lines = groups.chunks(LINE).map(|groups| {
        let line = Line::new(i18n::isolate(&groups.join(" "))).font(MONO);
        line.size(size::SMALL + 0.5).fill(ui.start()).into()
    });
    let name = Line::new(ui.say(name)).size(size::SMALL);
    let texts = Column::new()
        .push(name.color(ui.colors.muted).fill(ui.start()))
        .extend(lines);
    let copy = icon_button(ui, icons::COPY, 32.0).on_press(Message::Copy(groups.concat()));
    let copy = tip(ui, copy, ui.say(Phrase::Copy), Side::Top);
    let row = ui.row([texts.into(), copy]).spacing(10.0);
    container(row).padding(ui.pad(3.0, 14.0, 3.0, 20.0)).into()
}

/// The most important of it in one line below a message, for whoever wants to see everything.
pub(super) fn trace<'a>(app: &'a App, entry: &Entry) -> Option<Element<'a, Message>> {
    if !app.settings.appearance.details {
        return None;
    }
    let ui = &app.ui;
    let id = entry.id;
    let mut parts = vec![
        format!("#{}", entry.seq),
        digits(&id.as_bytes()[..4]).concat(),
        i18n::to_the_millisecond(&i18n::local(entry.time)),
    ];
    if let Some(arrival) = entry.arrival {
        let time = arrival.time.since(entry.time);
        parts.push(if time < LONG {
            format!("+{} ms", time.as_millis())
        } else {
            format!("+{}", i18n::duration(time.as_secs()))
        });
        if arrival.via != entry.author {
            parts.push(app.name_in(entry.conversation, arrival.via));
        }
    }
    let line = Line::new(i18n::isolate(&parts.join(" · ")))
        .size(size::TINY)
        .font(MONO)
        .color(ui.colors.muted);
    let tile = Tile::new(line, Look::word(&ui.colors))
        .on_press_at(move |area| Message::OpenMenu(Menu::Origin(id), Place::Beside(area)));
    Some(tile.into())
}

// --- Catching up ----------------------------------------------------------------------

/// Whoever hands something over and does not want to appear offline, which would be their
/// secret.
fn known_givers<'a>(app: &'a App, progress: &'a Progress) -> impl Iterator<Item = &'a Giver> {
    let is_known = |peer: PeerId| app.availability_of(peer).is_some();
    progress
        .from
        .iter()
        .filter(move |giver| is_known(giver.peer))
}

/// Who hands over what is missing, in a few words.
pub(super) fn names(app: &App, place: Option<ConversationId>, progress: &Progress) -> Vec<String> {
    let givers = known_givers(app, progress).map(|giver| {
        let name = app.name_in(place, giver.peer);
        if !app.settings.appearance.details || giver.speed == 0 {
            return name;
        }
        format!("{name} ({})", connections::speed(giver.speed))
    });
    givers.collect()
}

/// What comes from whom while a conversation catches up, and how fast.
pub(super) fn givers(app: &App, conversation: ConversationId) -> Element<'_, Message> {
    let ui = &app.ui;
    let content = Column::new()
        .push(title(ui, Phrase::GiversTitle))
        .width(WIDTH);
    let chat = app.chats.get(&conversation);
    let Some(progress) = chat.and_then(|chat| chat.catching_up.as_ref()) else {
        let text = ui.paragraph(ui.say(Phrase::GiversDone), size::BODY, ui.colors.muted);
        return content.push(container(text).padding([2.0, 20.0])).into();
    };
    let share = progress.done * 100 / progress.total.max(1);
    let share = Line::new(i18n::isolate(&format!("{share} %")));
    let (done, total) = (i18n::number(progress.done), i18n::number(progress.total));
    let count = i18n::tell(ui.lang, Phrase::Of, &done, &total);
    let count = Line::new(count).size(size::SMALL).color(ui.colors.muted);
    let count = container(count).padding(ui.pad(0.0, 0.0, 7.0, 0.0));
    let head = ui
        .row([share.size(40.0).font(DISPLAY).into(), count.into(), gap()])
        .spacing(10.0)
        .align_y(Bottom);
    let rows = known_givers(app, progress).map(|giver| {
        let count = Counted::Entries.say(ui.lang, giver.count as usize);
        let about = format!("{count} · {}", i18n::bytes(giver.bytes));
        let about = Line::new(i18n::in_order(ui.lang, &about))
            .size(size::SMALL)
            .color(ui.colors.muted);
        let name = Line::new(app.name_in(conversation, giver.peer));
        let name = name.font(NAME).fill(ui.start());
        let speed = Line::new(connections::speed(giver.speed)).fill(ui.end());
        ui.row([
            standing(app, conversation, giver.peer, 27.0)
                .width(32.0)
                .into(),
            name.into(),
            about.into(),
            container(speed).width(96.0).into(),
        ])
        .spacing(12.0)
        .height(46.0)
        .padding([0.0, 20.0])
        .into()
    });
    content
        .push(container(head).padding([0.0, 20.0]))
        .push(Space::new().height(8.0))
        .extend(rows)
        .into()
}

#[cfg(test)]
mod tests {
    use lanlah_engine::wire::op::Timestamp;

    use super::*;

    #[test]
    fn fingerprints_are_read_in_groups() {
        assert_eq!(digits(&[0, 1, 0xab, 0xcd]).join(" "), "0001 abcd");
        assert_eq!(digits(&[7]).join(" "), "07");
        let zero = Timestamp::from_millis(0);
        let id = i18n::to_the_millisecond(&i18n::local(zero));
        assert!(id.ends_with(".000"), "{id}");
    }
}
