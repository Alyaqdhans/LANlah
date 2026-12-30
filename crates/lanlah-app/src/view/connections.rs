//! How the connections to others are doing.
//!
//! Everybody in the voice of the user has a line, and how high it runs says how long packets
//! take. A press on it shows everything about this one connection.

use std::sync::Arc;
use std::time::Duration;

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Rectangle};
use lanlah_engine::wire::clock::DRIFT;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Connection, Past, Record, Serving, Shape, Summary, Traffic};

use super::details::milliseconds;
use super::{bridge, network_label, standing};
use crate::app::{App, Menu, Message};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::theme::{DISPLAY, LOUD, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::trace::{self, Trace};
use crate::ui::wire::THIN;
use crate::ui::{Element, Ui, filled, gap, icons};

/// Width of both menus.
const WIDTH: f32 = 468.0;
/// Height of the name above the small curve. The menu must not cover it.
const ABOVE: f32 = 30.0;
/// Height of a number with its name.
const ROW: f32 = 24.0;
/// Seconds on the lines of everybody.
const SPAN: usize = 60;
/// Seconds that are judged. Older ones are over.
const JUDGED: usize = 30;
/// Longest key exchange and cipher that every connection has.
const ENCRYPTION: &str = "TLS 1.3, X25519MLKEM768";

/// How a connection is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Good,
    /// Far away, but fine.
    Far,
    /// Something else fills the network.
    Busy,
    /// Now this long, now that long.
    Restless,
    Lossy,
}

impl Verdict {
    /// Judges the last seconds. `best` is the shortest time in a while.
    fn of(summary: &Summary, best: Duration) -> Self {
        const FAR: Duration = Duration::from_millis(180);
        const QUEUE: Duration = Duration::from_millis(60);
        const RESTLESS: Duration = Duration::from_millis(25);

        if summary.loss > 0.03 {
            Self::Lossy
        } else if summary.average > best + QUEUE && summary.average > 2 * best {
            Self::Busy
        } else if summary.variation > RESTLESS {
            Self::Restless
        } else if summary.average > FAR {
            Self::Far
        } else {
            Self::Good
        }
    }

    /// Whether somebody can hear it.
    const fn is_trouble(self) -> bool {
        matches!(self, Self::Busy | Self::Restless | Self::Lossy)
    }

    const fn phrase(self) -> Phrase {
        match self {
            Self::Good => Phrase::LinkGood,
            Self::Far => Phrase::LinkFar,
            Self::Busy => Phrase::LinkBusy,
            Self::Restless => Phrase::LinkRestless,
            Self::Lossy => Phrase::LinkLossy,
        }
    }
}

fn judge(past: &Past) -> Verdict {
    let best = past.summary(usize::MAX).best;
    Verdict::of(&past.summary(JUDGED), best)
}

/// Bytes per second as people read them.
pub(super) fn speed(bytes: u64) -> String {
    let bits = bytes as f64 * 8.0;
    i18n::isolate(&if bits >= 99.5e6 {
        format!("{:.0} Mbit/s", bits / 1e6)
    } else if bits >= 1e6 {
        format!("{:.1} Mbit/s", bits / 1e6)
    } else {
        format!("{:.0} kbit/s", bits / 1e3)
    })
}

fn time(time: Duration) -> String {
    i18n::isolate(&milliseconds(time))
}

fn share(share: f64) -> String {
    i18n::isolate(&format!("{:.1} %", share * 100.0))
}

/// How well somebody's voice arrives, in a few numbers with their names.
pub(super) fn numbers(app: &App, peer: PeerId) -> Option<[(Phrase, String); 4]> {
    let reception = app.voice.receptions.get(&peer)?;
    let summary = app.record(peer)?.read().summary(SPAN);
    Some([
        (Phrase::ThereAndBack, ping(&summary)),
        (Phrase::LostPackets, share(summary.loss)),
        (Phrase::HeldBack, time(reception.buffer)),
        (Phrase::MadeUp, share(reception.invented.into())),
    ])
}

/// How long packets take at the moment.
fn ping(summary: &Summary) -> String {
    summary.now.map_or_else(|| "…".to_owned(), time)
}

/// The same for somebody who is connected.
pub(super) fn ping_of(app: &App, peer: PeerId) -> Option<String> {
    Some(ping(&app.record(peer)?.read().summary(SPAN)))
}

/// Everybody in the voice of the user, with what has happened lately.
fn everybody(app: &App) -> Vec<(PeerId, &Arc<Record>, Past)> {
    let place = app.voice.place();
    let people = place.map(|place| app.participants(place));
    let people = people.into_iter().flatten().map(|one| one.peer);
    people
        .filter(|peer| *peer != app.me)
        .filter_map(|peer| Some((peer, app.record(peer)?, app.record(peer)?.read())))
        .collect()
}

/// The connection that has the most trouble, in small. A press shows all of them.
pub(super) fn pulse(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let (_, record, past) = everybody(app)
        .into_iter()
        .max_by_key(|(_, _, past)| past.summary(SPAN).average)?;
    let summary = past.summary(SPAN);
    let curve = Trace::new(ui, record, SPAN, trace::top(&past, SPAN))
        .height(14.0)
        .width(34.0)
        .thickness(1.6);
    let color = if judge(&past).is_trouble() {
        ui.colors.bad
    } else {
        ui.colors.muted
    };
    let number = Line::new(ping(&summary)).size(size::SMALL).color(color);
    let content = ui.row([curve.into(), number.into()]).spacing(6.0);
    let is_open = matches!(app.menu, Some((Menu::Connections | Menu::Connection(_), _)));
    let button = Tile::new(content, Look::row(&ui.colors))
        .height(20.0)
        .padding([0.0, 5.0])
        .selected(is_open)
        .on_press_at(|area| {
            let area = Rectangle {
                y: area.y - ABOVE,
                height: area.height + ABOVE,
                ..area
            };
            Message::OpenMenu(Menu::Connections, Place::Beside(area))
        });
    let button = container(button).padding(ui.pad(0.0, 0.0, 0.0, 3.0));
    Some(tip(ui, button, ui.say(Phrase::SeeConnections), Side::Top))
}

/// Where the menu is that is open now, so that the next one opens there as well.
fn here(app: &App) -> Place {
    let place = app.menu.as_ref().map(|(_, place)| *place);
    place.unwrap_or(Place::Pointer)
}

// --- Everybody ----------------------------------------------------------------

/// A line for everybody in the voice of the user.
pub(super) fn all(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::Connections))
        .size(size::TITLE)
        .font(DISPLAY)
        .fill(ui.start());
    let mut content = Column::new()
        .push(container(title).padding([8.0, 20.0]))
        .width(WIDTH);
    let people = everybody(app);
    if people.is_empty() {
        let text = ui.say(Phrase::NobodyConnected);
        let text = ui.paragraph(text, size::BODY, ui.colors.muted);
        return content.push(container(text).padding([2.0, 20.0])).into();
    }
    // The same height means the same time for all of them.
    let tops = people.iter().map(|(_, _, past)| trace::top(past, SPAN));
    let top = tops.fold(0.0, f32::max);
    let mut verdicts = Vec::new();
    let place = here(app);
    let rows = people.iter().zip(0..).map(|((peer, record, past), key)| {
        verdicts.push((*peer, judge(past)));
        (key, person(app, *peer, record, past, top, place))
    });
    let rows: Vec<_> = rows.collect();
    content = content
        .push(container(List::new(ui, rows).on(ui.colors.raised).shrink()).max_height(360.0));
    content.push(verdict(app, &verdicts)).into()
}

/// Somebody with their line.
fn person<'a>(
    app: &'a App,
    peer: PeerId,
    record: &Arc<Record>,
    past: &Past,
    top: f32,
    place: Place,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = Line::new(app.name(peer)).font(NAME).fill(ui.start());
    let is_bad = judge(past).is_trouble();
    let color = if is_bad { ui.colors.bad } else { ui.colors.ink };
    let time = Line::new(ping(&past.summary(SPAN)))
        .color(color)
        .fill(ui.end());
    let content = ui
        .row([
            standing(app, peer, 27.0).width(32.0).into(),
            container(name).width(122.0).into(),
            Trace::new(ui, record, SPAN, top).height(30.0).live().into(),
            container(time).width(64.0).into(),
        ])
        .spacing(12.0);
    let entry = |content, height| {
        Tile::new(content, Look::row(&ui.colors))
            .height(height)
            .padding([0.0, 20.0])
            .width(Fill)
            .on_press(Message::OpenMenu(Menu::Connection(peer), place))
            .into()
    };
    let voice = voice(app, peer, past).filter(|_| app.settings.appearance.details);
    let Some(voice) = voice else {
        return entry(Element::from(content), 50.0);
    };
    let voice = Line::new(voice).size(size::TINY).color(ui.colors.muted);
    let voice = container(voice.fill(ui.start())).padding(ui.pad(0.0, 0.0, 6.0, 44.0));
    let content = Column::new().push(content.height(44.0)).push(voice);
    entry(content.into(), 66.0)
}

/// How well somebody's voice arrives, in one line.
fn voice(app: &App, peer: PeerId, past: &Past) -> Option<String> {
    let ui = &app.ui;
    let reception = app.voice.receptions.get(&peer)?;
    let summary = past.summary(SPAN);
    let named = |phrase, value: String| format!("{} {value}", ui.say(phrase));
    let parts = [
        speed(summary.down.sound),
        named(Phrase::HeldBack, time(reception.buffer)),
        named(Phrase::LostPackets, share(summary.loss)),
        named(Phrase::MadeUp, share(reception.invented.into())),
    ];
    Some(i18n::in_order(ui.lang, &parts.join(" · ")))
}

/// What the lines of everybody mean together.
fn verdict<'a>(app: &App, verdicts: &[(PeerId, Verdict)]) -> Element<'a, Message> {
    let ui = &app.ui;
    let bad: Vec<_> = verdicts.iter().filter(|(_, v)| v.is_trouble()).collect();
    let is_worth_a_word = |(_, verdict): &&(PeerId, Verdict)| *verdict != Verdict::Good;
    let worst = bad.first().copied();
    let worst = worst.or_else(|| verdicts.iter().find(is_worth_a_word));
    let phrase = worst.map_or(Phrase::LinkGood, |(_, verdict)| verdict.phrase());
    let mut text = ui.say(phrase).to_owned();
    if !bad.is_empty() && verdicts.len() > 1 {
        text.push(' ');
        if bad.len() == verdicts.len() {
            text.push_str(ui.say(Phrase::EverybodyAffected));
        } else {
            let names: Vec<_> = bad.iter().map(|(peer, _)| app.name(*peer)).collect();
            let names = i18n::everybody(ui.lang, &names);
            text.push_str(&i18n::tell(ui.lang, Phrase::SomebodyAffected, &names, ""));
        }
    }
    let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
    container(text).padding([10.0, 20.0]).into()
}

// --- One person ---------------------------------------------------------------

/// Everything about the connection to somebody.
pub(super) fn one(app: &App, peer: PeerId) -> Element<'_, Message> {
    let ui = &app.ui;
    let head = head(app, peer);
    let mut content = Column::new().push(head).width(WIDTH);
    let connection = app.people.get(&peer).and_then(|p| p.connection.as_ref());
    let Some(connection) = connection else {
        let text = ui.paragraph(ui.say(Phrase::Offline), size::BODY, ui.colors.muted);
        return content.push(container(text).padding([2.0, 20.0])).into();
    };
    let past = connection.record.read();
    let summary = past.summary(SPAN);
    let time = Line::new(ping(&summary)).size(40.0).font(DISPLAY);
    let what = Line::new(ui.say(Phrase::ThereAndBack))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let what = container(what).padding(ui.pad(0.0, 0.0, 7.0, 0.0));
    let now = ui
        .row([time.into(), what.into(), gap()])
        .spacing(10.0)
        .align_y(Bottom);
    let verdict = judge(&past);
    let color = if verdict.is_trouble() {
        ui.colors.bad
    } else {
        ui.colors.muted
    };
    let phrase = if summary.now.is_none() {
        Phrase::NothingMeasured
    } else {
        verdict.phrase()
    };
    let mut judgement = Column::new().push(ui.paragraph(ui.say(phrase), size::SMALL, color));
    let serving = app.voice.servings.get(&peer);
    if serving.is_some_and(|serving| serving.is_lighter) {
        let text = ui.say(Phrase::LinkTooWeak);
        judgement = judgement.push(ui.paragraph(text, size::SMALL, ui.colors.muted));
    }
    if let Some(through) = connection.through {
        let text = i18n::tell(ui.lang, Phrase::ThroughHint, &app.name(through), "");
        judgement = judgement.push(ui.paragraph(text, size::SMALL, ui.colors.muted));
    }
    let facts = facts(app, peer, &past)
        .into_iter()
        .zip(0..)
        .map(|((name, value), key)| (key, fact(ui, name, value)));
    let facts = List::new(ui, facts.collect()).on(ui.colors.raised).shrink();
    // What matters most stays in sight in a small window.
    let room = (app.height() - 330.0).max(4.0 * ROW);
    content = content.push(
        Column::new()
            .push(now)
            .push(judgement)
            .push(Space::new().height(14.0))
            .push(curve(ui, &connection.record, &past))
            .push(Space::new().height(14.0))
            .padding([0.0, 20.0]),
    );
    content.push(container(facts).max_height(room)).into()
}

/// Whose connection it is, and the way back to all of them.
fn head(app: &App, peer: PeerId) -> Element<'_, Message> {
    let ui = &app.ui;
    let name = Line::new(app.name(peer)).size(size::LOUD).font(LOUD);
    let mut parts: Vec<Element<'_, Message>> = Vec::new();
    if app.voice.is_with(peer) {
        let arrow = if ui.rtl() {
            icons::ARROW_RIGHT
        } else {
            icons::ARROW_LEFT
        };
        let back = Message::OpenMenu(Menu::Connections, here(app));
        let back = icon_button(ui, arrow, 32.0).on_press(back);
        parts.push(tip(ui, back, ui.say(Phrase::Connections), Side::Top));
    }
    parts.push(standing(app, peer, 27.0).width(32.0).into());
    parts.push(name.fill(ui.start()).into());
    let copy = Message::Copy(report(app, peer));
    let copy = icon_button(ui, icons::COPY, 32.0).on_press(copy);
    parts.push(tip(ui, copy, ui.say(Phrase::CopyNumbers), Side::Top));
    let start = if parts.len() > 3 { 12.0 } else { 20.0 };
    ui.row(parts)
        .spacing(10.0)
        .padding(ui.pad(6.0, 14.0, 6.0, start))
        .into()
}

/// The last minutes as a curve, with what its edges mean.
fn curve<'a>(ui: &Ui, record: &Arc<Record>, past: &Past) -> Element<'a, Message> {
    let muted = |text: String| Line::new(text).size(size::TINY).color(ui.colors.muted);
    let rule = || {
        let rule = container(Space::new().width(Fill).height(1.0));
        Element::from(rule.style(filled(ui.colors.faint)))
    };
    // A young connection fills the whole width as well.
    let minutes = past.seconds.len().div_ceil(60).clamp(1, 5);
    let span = 60 * minutes;
    let top = trace::top(past, span);
    let trace = Trace::new(ui, record, span, top)
        .height(96.0)
        .thickness(THIN + 0.4)
        .live();
    let highest = muted(i18n::isolate(&format!("{top:.0} ms")));
    let below = ui.row([
        muted(Counted::Minutes.say(ui.lang, minutes))
            .fill(ui.start())
            .into(),
        muted(ui.say(Phrase::Now).to_owned()).into(),
    ]);
    Column::new()
        .push(highest.fill(ui.start()))
        .push(Space::new().height(3.0))
        .push(rule())
        .push(trace)
        .push(rule())
        .push(Space::new().height(3.0))
        .push(below)
        .into()
}

/// A number with its name.
pub(super) fn fact<'a>(ui: &Ui, name: Phrase, value: String) -> Element<'a, Message> {
    let name = Line::new(ui.say(name))
        .size(size::SMALL)
        .color(ui.colors.muted);
    let value = Line::new(value).size(size::SMALL + 0.5);
    ui.row([name.fill(ui.start()).into(), value.into()])
        .spacing(16.0)
        .height(ROW)
        .padding([0.0, 20.0])
        .into()
}

/// What traffic consists of, the largest part first.
fn parts(ui: &Ui, traffic: Traffic) -> String {
    let mut parts = [
        (traffic.sound, Phrase::TrafficSound),
        (traffic.pictures, Phrase::TrafficPictures),
        (traffic.messages, Phrase::TrafficMessages),
        (traffic.files, Phrase::TrafficFiles),
        (traffic.passed, Phrase::TrafficPassed),
    ];
    parts.sort_by_key(|(bytes, _)| std::cmp::Reverse(*bytes));
    let named = parts
        .iter()
        // Less than a kilobit per second is nothing.
        .filter(|(bytes, _)| *bytes >= 125)
        .map(|(_, phrase)| ui.say(*phrase).to_owned());
    let named: Vec<_> = named.collect();
    let sum = speed(traffic.sum());
    if named.is_empty() {
        sum
    } else {
        i18n::in_order(ui.lang, &format!("{} · {sum}", i18n::list(ui.lang, &named)))
    }
}

/// What a sound looks like that is sent to somebody.
fn sound(ui: &Ui, serving: &Serving, shape: Shape, is_lighter: bool) -> String {
    let format = format!(
        "{} kbit/s · {} ms",
        shape.bitrate / 1000,
        shape.packet.as_millis()
    );
    let mut parts = vec![i18n::isolate(&format)];
    if is_lighter {
        parts.push(ui.say(Phrase::IsLighter).to_owned());
    }
    if serving.is_twice {
        parts.push(ui.say(Phrase::IsTwice).to_owned());
    }
    i18n::in_order(ui.lang, &parts.join(" · "))
}

/// What there is to say about a clock that is so many milliseconds ahead.
fn clock(ui: &Ui, ahead: i64) -> String {
    let phrase = match ahead {
        _ if u128::from(ahead.unsigned_abs()) <= DRIFT.as_millis() => Phrase::IsRight,
        1.. => Phrase::IsAhead,
        _ => Phrase::IsBehind,
    };
    let span = i18n::span(ui.lang, ahead.unsigned_abs());
    i18n::tell(ui.lang, phrase, &span, "")
}

/// Everything that is known about a connection, by name.
fn facts(app: &App, peer: PeerId, past: &Past) -> Vec<(Phrase, String)> {
    let ui = &app.ui;
    let person = app.people.get(&peer);
    let Some(connection) = person.and_then(|person| person.connection.as_ref()) else {
        return Vec::new();
    };
    let summary = past.summary(usize::MAX);
    let variation = i18n::isolate(&format!("± {}", milliseconds(summary.variation)));
    let mut facts = vec![
        (Phrase::Average, time(summary.average)),
        (Phrase::VariesBy, variation),
        (Phrase::SlowestPacket, time(summary.worst)),
        (Phrase::LostPackets, share(summary.loss)),
        (Phrase::YouSend, parts(ui, summary.up)),
        (Phrase::YouReceive, parts(ui, summary.down)),
    ];
    if let Some(reception) = app.voice.receptions.get(&peer) {
        let bytes = past.summary(SPAN).down.sound;
        let format = format!("Opus · 48 kHz · {}", speed(bytes));
        facts.push((Phrase::VoiceFormat, i18n::isolate(&format)));
        facts.push((Phrase::VoiceHeldBack, time(reception.buffer)));
        facts.push((Phrase::VoiceMadeUp, share(reception.invented.into())));
    }
    if let Some(serving) = app.voice.servings.get(&peer) {
        let best = u32::from(app.settings.voice.bitrate) * 1000;
        let is_lighter = serving.voice.bitrate < best;
        let voice = sound(ui, serving, serving.voice, is_lighter);
        facts.push((Phrase::VoiceForThem, voice));
        if let Some(show) = serving.show {
            let best = u32::from(app.settings.show.sound_bitrate) * 1000;
            let show = sound(ui, serving, show, show.bitrate < best);
            facts.push((Phrase::ShowForThem, show));
        }
    }
    facts.push((Phrase::Connection, network(app, peer, connection)));
    facts.push((Phrase::Encryption, i18n::isolate(ENCRYPTION)));
    let seconds = connection.since.elapsed().as_secs();
    facts.push((Phrase::ConnectedFor, i18n::duration(seconds)));
    if let Some(ahead) = person.and_then(|person| person.ahead) {
        facts.push((Phrase::TheirClock, clock(ui, ahead)));
    }
    if let Some(version) = person.and_then(|person| person.version.as_deref()) {
        let version = i18n::isolate(&format!("LANlah {version}"));
        facts.push((Phrase::Version, version));
    }
    facts
}

/// Which way leads to somebody.
pub(super) fn network(app: &App, peer: PeerId, connection: &Connection) -> String {
    let ui = &app.ui;
    bridge::through(app, peer).unwrap_or_else(|| {
        let address = connection.address.ip().to_canonical().to_string();
        let network = network_label(ui, connection.kind);
        let network = format!("{network} · {}", i18n::isolate(&address));
        i18n::in_order(ui.lang, &network)
    })
}

/// Everything as text, for somebody who is asked for help.
fn report(app: &App, peer: PeerId) -> String {
    let past = app.record(peer).map(|record| record.read());
    let past = past.unwrap_or_default();
    let summary = past.summary(SPAN);
    let now = [(Phrase::ThereAndBack, ping(&summary))];
    let lines = now.into_iter().chain(facts(app, peer, &past));
    let lines = lines.map(|(name, value)| format!("{}: {value}", app.ui.say(name)));
    let lines: Vec<_> = lines.collect();
    // Marks for the direction of text only get in the way elsewhere.
    lines.join("\n").replace(
        ['\u{200e}', '\u{200f}', '\u{2066}', '\u{2068}', '\u{2069}'],
        "",
    )
}

#[cfg(test)]
mod tests {
    use lanlah_engine::Second;

    use super::*;

    /// Seconds with these milliseconds there and back, of which some bytes got lost.
    fn past(trips: impl IntoIterator<Item = (u64, u64)>) -> Past {
        let second = |(trip, lost)| {
            let trip = Duration::from_millis(trip);
            Second::measured(trip, trip, 100 - lost, lost)
        };
        Past {
            seconds: trips.into_iter().map(second).collect(),
            passed: 0.5,
        }
    }

    #[test]
    fn the_verdict_says_what_the_reason_is() {
        let steady = |trip| past((0..60).map(|_| (trip, 0)));
        assert_eq!(judge(&steady(1)), Verdict::Good);
        assert_eq!(judge(&steady(90)), Verdict::Good);
        assert_eq!(judge(&steady(240)), Verdict::Far);
        // It used to be fast.
        let busy = (0..200).map(|second| if second < 100 { (20, 0) } else { (150, 0) });
        assert_eq!(judge(&past(busy)), Verdict::Busy);
        let restless = (0..60).map(|second| (20 + 70 * (second % 2), 0));
        assert_eq!(judge(&past(restless)), Verdict::Restless);
        assert_eq!(judge(&past((0..60).map(|_| (20, 5)))), Verdict::Lossy);
        // What is over does not count any more.
        let over = (0..200).map(|second| (20, if second < 100 { 50 } else { 0 }));
        assert_eq!(judge(&past(over)), Verdict::Good);
        assert_eq!(judge(&Past::default()), Verdict::Good);
    }

    #[test]
    fn speeds_are_short() {
        let plain = |bytes| speed(bytes).replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(plain(0), "0 kbit/s");
        assert_eq!(plain(11_250), "90 kbit/s");
        assert_eq!(plain(525_000), "4.2 Mbit/s");
        assert_eq!(plain(118_000_000), "944 Mbit/s");
    }
}
