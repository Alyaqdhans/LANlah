//! How a file gets around, for whoever wants to know exactly.
//!
//! Everybody has a line that stands for the whole file. It says which parts they have, and
//! which ones move between them and this computer right now.

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use lanlah_engine::wire::file::{AttachmentId, Held};
use lanlah_engine::wire::op::Attachment;
use lanlah_engine::{FileDetails, Handover, Partner};

use crate::app::files::Action;
use crate::app::{App, Message};
use crate::ui::controls::{Side, tip};
use crate::ui::flow::Flow;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::parts::{Parts, share};
use crate::ui::theme::{MEDIUM, MONO, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, icons};

/// The widest it becomes.
const WIDTH: f32 = 420.0;
/// Everybody up to this number has a line.
const LINES: usize = 8;
/// Height of a number with its name.
const ROW: f32 = 22.0;
/// Letters at both ends of a hash that are shown.
const ENDS: usize = 8;

type Content<'a> = Column<'a, Message, iced::Theme, crate::render::Renderer>;

/// Bytes per second.
fn speed(bytes: u64) -> String {
    let bytes = i18n::bytes(bytes);
    i18n::isolate(&format!("{}/s", bytes.trim_end_matches('\u{2069}')))
}

fn percent(share: f32) -> String {
    // Nothing is complete before it is.
    let percent = if share >= 1.0 {
        100
    } else {
        ((share * 100.0) as u32).min(99)
    };
    i18n::isolate(&format!("{percent} %"))
}

/// The small arrow that opens and closes the details, with the size in front of it.
pub(super) fn handle<'a>(
    app: &App,
    of: AttachmentId,
    amount: Line,
    is_picture: bool,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_open = app.shows_details(of, is_picture);
    let arrow: Icon = if is_open {
        icons::CHEVRON_UP
    } else {
        icons::CHEVRON_DOWN
    };
    let arrow = arrow.view(14.0, ui.colors.muted);
    let content = ui.row([amount.into(), arrow.into()]).spacing(3.0);
    let tile = Tile::new(content, Look::row(&ui.colors))
        .padding([3.0, 4.0])
        .on_press(Message::Files(Action::Details(of)));
    let hint = if is_open {
        Phrase::HideDetails
    } else {
        Phrase::Details
    };
    tip(ui, tile, ui.say(hint), Side::Top)
}

/// Everything about a file, below it.
pub(super) fn view<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    side: Horizontal,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let Some(details) = app.files.details(of) else {
        // It comes in a moment.
        return Space::new().into();
    };
    let author = app.attachment(of).map(|(_, author)| author);
    let mut people: Vec<&Partner> = details.people.iter().collect();
    if people.len() > LINES {
        // There is nothing to see any more with whoever has everything.
        people.sort_by_key(|one| one.held == Held::Everything && Some(one.peer) != author);
    }
    let rest = people.split_off(people.len().min(LINES));
    // Nobody changes places with somebody else only because they are faster.
    people.sort_by_cached_key(|one| {
        let name = app.name(one.peer).to_lowercase();
        (Some(one.peer) != author, name, one.peer)
    });
    let own = Parts::new(ui, &details.held, &coming(details), details.parts).own();
    let mut content = Column::new().push(person(
        ui,
        ui.say(Phrase::You).to_owned(),
        share(&details.held, details.parts),
        own,
        None,
    ));
    for one in people {
        let moving: Vec<_> = [&one.gives.rows[..], &one.takes.rows[..]].concat();
        let parts = Parts::new(ui, &one.held, &moving, details.parts);
        let has = share(&one.held, details.parts);
        let name = i18n::embed(&app.name(one.peer));
        content = content.push(person(ui, name, has, parts, traffic(ui, one)));
    }
    if !rest.is_empty() {
        let text = Counted::Others.say(ui.lang, rest.len());
        let text = Line::new(text).size(size::SMALL).color(ui.colors.muted);
        content = content.push(container(text).padding([6.0, 0.0]));
    }
    let content = content
        .push(Space::new().height(8.0))
        .push(facts(ui, details, file));
    let content = container(content.width(WIDTH)).padding(ui.pad(6.0, 0.0, 4.0, 0.0));
    // It reads like everything else, no matter at which side the message hangs.
    container(content).align_x(side).into()
}

/// What comes from anybody at the moment.
fn coming(details: &FileDetails) -> Vec<(u64, u64)> {
    let people = details.people.iter();
    people.flat_map(|one| one.gives.rows.clone()).collect()
}

/// Somebody, how much they have, and which parts that are.
fn person<'a>(
    ui: &Ui,
    name: String,
    has: f32,
    parts: Parts,
    traffic: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = Line::new(name).size(size::SMALL).font(MEDIUM);
    let has = Line::new(percent(has))
        .size(size::TINY)
        .color(ui.colors.muted);
    let head = ui
        .row([name.fill(ui.start()).into(), has.into()])
        .spacing(10.0);
    let parts = tip(ui, parts, ui.say(Phrase::PartsHint), Side::Top);
    let content = Column::new().push(head).push(parts).spacing(3.0);
    let content = content.extend(traffic).padding([5.0, 0.0]);
    content.align_x(ui.start()).into()
}

/// What has come from somebody and gone to them, and how fast that is at the moment.
fn traffic<'a>(ui: &Ui, one: &Partner) -> Option<Element<'a, Message>> {
    let way = |mark: &str, phrase: Phrase, handover: &Handover| {
        if handover.bytes == 0 && handover.rows.is_empty() {
            return None;
        }
        let mut text = format!("{mark} {}", i18n::bytes(handover.bytes));
        if handover.speed > 0 {
            text = format!("{text} · {}", speed(handover.speed));
        }
        let color = if handover.rows.is_empty() {
            ui.colors.muted
        } else {
            ui.colors.ink
        };
        let text = i18n::in_order(ui.lang, &text);
        let text = Line::new(text).size(size::TINY).color(color);
        Some(tip(ui, text, ui.say(phrase), Side::Bottom))
    };
    let ways = [
        way("↓", Phrase::FromThem, &one.gives),
        way("↑", Phrase::ToThem, &one.takes),
    ];
    let ways: Vec<_> = ways.into_iter().flatten().collect();
    (!ways.is_empty()).then(|| Flow::new(ui, ways, iced::Size::new(16.0, 2.0)).into())
}

/// A number with its name.
fn fact<'a>(ui: &Ui, name: Phrase, value: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let name = Line::new(ui.say(name))
        .size(size::SMALL)
        .color(ui.colors.muted);
    ui.row([name.fill(ui.start()).into(), value.into()])
        .spacing(16.0)
        .height(ROW)
        .into()
}

/// The numbers about a file.
fn facts<'a>(ui: &Ui, details: &FileDetails, file: &Attachment) -> Content<'a> {
    let small = |text: String| Line::new(text).size(size::SMALL);
    let mut content = Column::new();
    if let Some(parts) = details.parts {
        let has = (share(&details.held, Some(parts)) * parts as f32).round() as u64;
        let (has, all) = (i18n::number(has.min(parts)), i18n::number(parts));
        let mut text = i18n::tell(ui.lang, Phrase::Of, &has, &all);
        if parts > 1 {
            let each = i18n::tell(ui.lang, Phrase::Each, &i18n::bytes(details.part), "");
            text = i18n::in_order(ui.lang, &format!("{text} · {each}"));
        }
        content = content.push(fact(ui, Phrase::FileParts, small(text)));
    }
    let sum = |way: fn(&Partner) -> &Handover| {
        let handovers = details.people.iter().map(way);
        handovers.fold((0, 0), |(bytes, rows), handover| {
            let moving: u64 = handover.rows.iter().map(|(_, count)| count).sum();
            (bytes + handover.bytes, rows + moving)
        })
    };
    let (received, coming) = sum(|one| &one.gives);
    let (sent, going) = sum(|one| &one.takes);
    if coming + going > 0 {
        let text = small(i18n::number(coming + going));
        content = content.push(fact(ui, Phrase::PartsMoving, text));
    }
    if received > 0 {
        let text = small(i18n::bytes(received));
        content = content.push(fact(ui, Phrase::FileReceived, text));
    }
    if sent > 0 {
        // It is seldom more than one, no matter how many people there are.
        let copies = sent as f64 / file.size.max(1) as f64;
        let copies = i18n::isolate(&format!("{copies:.2}"));
        let copies = ui.say(Phrase::Copies).replace("{a}", &copies);
        let text = format!("{} · {copies}", i18n::bytes(sent));
        let text = small(i18n::in_order(ui.lang, &text));
        content = content.push(fact(ui, Phrase::FileSent, text));
    }
    let seconds = details.time.as_secs_f64();
    if received > 0 && seconds >= 0.1 {
        let average = speed((received as f64 / seconds) as u64);
        let took = if seconds < 60.0 {
            i18n::isolate(&format!("{seconds:.1} s"))
        } else {
            i18n::duration(details.time.as_secs())
        };
        let text = i18n::in_order(ui.lang, &format!("{took} · {average}"));
        content = content.push(fact(ui, Phrase::FileTook, small(text)));
    }
    let hash = file.hash.digits();
    let ends = hash.split_at(hash.len() - ENDS);
    let short = format!("{}…{}", &ends.0[..ENDS], ends.1);
    let short = Line::new(i18n::isolate(&short)).size(size::TINY).font(MONO);
    let copy = Tile::new(short, Look::row(&ui.colors))
        .padding([1.0, 4.0])
        .on_press(Message::Copy(hash));
    let copy = tip(ui, copy, ui.say(Phrase::CopyHash), Side::Top);
    content.push(fact(ui, Phrase::FileHash, copy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_complete_before_it_is() {
        let plain = |share| percent(share).replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(plain(0.0), "0 %");
        assert_eq!(plain(0.9999), "99 %");
        assert_eq!(plain(1.0), "100 %");
    }

    #[test]
    fn speeds_are_one_word() {
        assert_eq!(speed(3 << 20), "\u{2066}\u{2066}3 MB/s\u{2069}");
    }
}
