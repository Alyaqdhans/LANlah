//! Ways between people in different networks, through somebody who is in both.
//!
//! Whoever is reached through somebody else has a mark next to their name, and so does whoever
//! somebody else reaches through the user. Pressing the second one says more about it, right below
//! their letter.

use iced::widget::Column;
use lanlah_engine::Bridge;
use lanlah_engine::wire::id::PeerId;

use super::COLUMN;
use crate::app::bridges::{Action, Pair, STAYS, Shown};
use crate::app::{App, Message};
use crate::ui::bubble::Bubble;
use crate::ui::controls::{Side, button, tip, word};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, gap, icons};

/// Distance of the middle of a letter from the side where reading begins, that of the names from
/// there, and the room on the other side of a row.
const ROOM: (f32, f32, f32) = (18.0 + COLUMN / 2.0, COLUMN / 2.0 + 14.0, 22.0);

const fn act(action: Action) -> Message {
    Message::Bridge(action)
}

/// Says something about two people.
pub(super) fn say(app: &App, phrase: Phrase, (a, b): Pair) -> String {
    i18n::tell(app.ui.lang, phrase, &app.name(a), &app.name(b))
}

/// Through whom somebody is reached, if they are not in the same network.
pub(super) fn through(app: &App, peer: PeerId) -> Option<String> {
    let connection = app.people.get(&peer)?.connection.as_ref()?;
    let name = app.name(connection.through?);
    Some(i18n::tell(app.ui.lang, Phrase::Through, &name, ""))
}

/// The mark of somebody who is reached through somebody else.
pub(super) fn passed_on<'a>(app: &App, peer: PeerId, side: Side) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let mark = icons::WAYPOINTS.view(15.0, ui.colors.muted);
    through(app, peer).map(|through| tip(ui, mark, through, side))
}

/// The mark of somebody whom somebody else reaches through the user, or would like to.
pub(super) fn mark<'a>(app: &App, peer: PeerId) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let bridge = app.bridges.of(peer)?;
    let is_open = bridge.record.is_some();
    let (phrase, color) = if is_open {
        (Phrase::BridgeOpen, ui.colors.muted)
    } else {
        // There is something to decide.
        (Phrase::BridgeTitle, ui.colors.line)
    };
    let icon = icons::WAYPOINTS.view(17.0, color);
    let button = Tile::new(icon, Look::ghost(&ui.colors))
        .width(32.0)
        .height(32.0)
        .centered()
        .on_press(act(Action::Show(bridge.between)));
    Some(tip(ui, button, say(app, phrase, bridge.between), Side::Top))
}

/// What there is to say about two people, below the letter of one of them.
pub(super) fn bubble<'a>(app: &App, shown: Shown) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let bridge = app.bridges.get(shown.between)?;
    let content = bridge.record.as_ref().map_or_else(
        || question(app, bridge),
        |record| {
            let summary = record.read().summary(5);
            let both = summary.up.sum() + summary.down.sum();
            let speed = super::connections::speed(both);
            going_on(app, bridge, speed)
        },
    );
    let bubble = Bubble::new(ui, content, ROOM);
    let bubble = if shown.passes {
        bubble.stays(STAYS, act(Action::Fold))
    } else {
        bubble
    };
    Some(bubble.into())
}

fn question<'a>(app: &App, bridge: &Bridge) -> Element<'a, Message> {
    let (ui, between) = (&app.ui, bridge.between);
    let title = say(app, Phrase::BridgeTitle, between);
    let title = ui.paragraph(title, size::BODY, ui.colors.ink).font(NAME);
    let hint = ui.paragraph(
        ui.say(Phrase::BridgeHint),
        size::SMALL + 0.5,
        ui.colors.muted,
    );
    let connect = button(
        ui,
        ui.say(Phrase::BridgeConnect),
        Some(act(Action::Allow(between))),
    );
    let once = word(
        ui,
        ui.say(Phrase::BridgeOnce),
        Some(act(Action::AllowOnce(between))),
    );
    let refuse = word(
        ui,
        ui.say(Phrase::BridgeNo),
        Some(act(Action::Refuse(between))),
    );
    let once = tip(ui, once, ui.say(Phrase::BridgeOnceHint), Side::Top);
    let choices = ui.row([once, refuse.into(), gap(), connect.into()]);
    Column::new()
        .push(title)
        .push(hint)
        .push(choices.spacing(16.0))
        .spacing(6.0)
        .align_x(ui.start())
        .into()
}

fn going_on<'a>(app: &App, bridge: &Bridge, speed: String) -> Element<'a, Message> {
    let (ui, between) = (&app.ui, bridge.between);
    let title = say(app, Phrase::BridgeOpen, between);
    let title = ui.paragraph(title, size::BODY, ui.colors.ink);
    let speed = Line::new(speed).size(size::SMALL + 0.5);
    let stop = word(
        ui,
        ui.say(Phrase::BridgeStop),
        Some(act(Action::Refuse(between))),
    );
    let row = ui.row([speed.color(ui.colors.muted).into(), gap(), stop.into()]);
    Column::new()
        .push(title)
        .push(row)
        .spacing(2.0)
        .align_x(ui.start())
        .into()
}
