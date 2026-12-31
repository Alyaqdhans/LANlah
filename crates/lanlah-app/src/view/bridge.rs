//! Ways between people in different networks, through somebody who is in both.
//!
//! Whoever is reached through somebody else has a mark next to their name, and so does whoever
//! somebody else reaches through the user. Pressing the second one says more about it, right below
//! their letter.

use iced::widget::{Column, container};
use iced::{Padding, Size};
use lanlah_engine::Bridge;
use lanlah_engine::wire::id::PeerId;

use super::{COLUMN, settings};
use crate::app::bridges::{Action, Pair, Reply, STAYS, Shown};
use crate::app::{App, Message};
use crate::ui::bubble::Bubble;
use crate::ui::controls::{Side, button, decision, tip, verdict, word};
use crate::ui::flow::Flow;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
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
        || question(app),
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

/// Asks once for everybody who is waiting. From the second time on, or if there are several of
/// them, the answer can hold for everybody.
fn question<'a>(app: &App) -> Element<'a, Message> {
    let ui = &app.ui;
    let waiting = app.bridges.waiting();
    let title = app.tell_apart(&waiting);
    let title = ui.paragraph(title, size::BODY, ui.colors.ink).font(NAME);
    let hint = if waiting.len() > 1 {
        Phrase::BridgeSeveralHint
    } else {
        Phrase::BridgeHint
    };
    let hint = ui.paragraph(ui.say(hint), size::SMALL + 0.5, ui.colors.muted);
    let can_settle = waiting.len() > 1 || app.settings.network.bridging_asked;
    let is_last = can_settle && app.bridges.is_last;
    let settle = can_settle.then(|| {
        let (title, hint) = (Phrase::BridgeSettle, Phrase::BridgeSettleHint);
        let texts = settings::texts(ui, ui.say(title), Some(ui.say(hint)));
        let toggle = Toggle::new(ui, is_last, act(Action::Settle(!is_last)));
        toggle.beside(texts).room(4.0)
    });
    // The words are the same as in the settings then.
    let (connect, refuse) = if is_last {
        (Phrase::Always, Phrase::Never)
    } else {
        (Phrase::BridgeConnect, Phrase::BridgeNo)
    };
    let reply = |reply| Some(act(Action::Reply(reply)));
    let connect = button(ui, ui.say(connect), reply(Reply::Connect));
    let refuse = verdict(ui, false, ui.say(refuse), false, reply(Reply::Refuse));
    let once = (!is_last).then(|| {
        let once = decision(
            ui,
            None,
            ui.say(Phrase::BridgeOnce),
            false,
            reply(Reply::Once),
        );
        tip(ui, once, ui.say(Phrase::BridgeOnceHint), Side::Top)
    });
    // The list is narrow. What does not fit next to the others gets a line of its own.
    let choices = once.into_iter().chain([refuse.into(), connect.into()]);
    let choices = Flow::new(ui, choices.collect(), Size::new(8.0, 6.0));
    Column::new()
        .push(title)
        .push(hint)
        .push(settle)
        .push(container(choices.middle().far(1)).padding(Padding::ZERO.top(4)))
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
        Some(act(Action::Stop(between))),
    );
    let row = ui.row([speed.color(ui.colors.muted).into(), gap(), stop.into()]);
    Column::new()
        .push(title)
        .push(row)
        .spacing(2.0)
        .align_x(ui.start())
        .into()
}
