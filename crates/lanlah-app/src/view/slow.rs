//! Slow mode: how much time has to pass between two messages of the same person in a group.
//!
//! It is the same limit that the page about rights has for every role. Here, it is one choice for
//! everybody who does not look after the group.

use iced::Fill;
use iced::widget::container;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::wire::order::GroupKind;

use super::keeping::{self, value};
use super::menus::title;
use super::rights::offers;
use crate::app::chat::Chat;
use crate::app::rights::{Action, Way};
use crate::app::{App, Menu, Message};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::size;
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, icons};

/// What can be chosen, in seconds.
const PAUSES: [u32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];

fn say(ui: &Ui, seconds: u32) -> String {
    match seconds {
        0 => ui.say(Phrase::SlowModeOff).to_owned(),
        _ => i18n::seconds(ui.lang, seconds),
    }
}

/// How it is in a group, as a row of its details.
pub(super) fn row<'a>(app: &'a App, chat: &Chat) -> Option<Element<'a, Message>> {
    let id = chat.info.id;
    let pause = app.slowness(id)?;
    let value = value(&app.ui, say(&app.ui, pause));
    let menu = Menu::Slow(id);
    Some(keeping::row(
        app,
        icons::TIMER,
        Phrase::SlowMode,
        Some(value),
        menu,
    ))
}

/// Everything that can be chosen, and whom it is about.
pub(super) fn menu(app: &App, id: ConversationId) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let Some((now, (charter, _))) = app.slowness(id).zip(app.charter(id)) else {
        return Vec::new();
    };
    let hint = if charter.kind == GroupKind::Equals {
        Phrase::SlowModeForAll
    } else {
        Phrase::SlowModeHint
    };
    let hint = ui.paragraph(ui.say(hint), size::SMALL, ui.colors.muted);
    let mut items = vec![
        title(ui, Phrase::SlowMode),
        container(hint).padding(ui.pad(0.0, 18.0, 8.0, 18.0)).into(),
    ];
    for seconds in offers(&PAUSES, now) {
        let is_now = seconds == now;
        let way = app.way_to_slow(id, seconds);
        if !is_now && way.is_none() {
            continue;
        }
        let mark = if is_now {
            ui.colors.line
        } else {
            iced::Color::TRANSPARENT
        };
        let mark = container(icons::CHECK.view(18.0, mark)).center_x(22.0);
        let label = Line::new(say(ui, seconds)).fill(ui.start());
        let vote = (way == Some(Way::Vote)).then(|| {
            let vote = Line::new(ui.say(Phrase::FromVote)).size(size::SMALL);
            vote.color(ui.colors.muted).into()
        });
        let parts = [mark.into(), label.into()].into_iter().chain(vote);
        let choose = Message::Rights(Action::Slow(id, seconds));
        let tile = Tile::new(ui.row(parts).spacing(12.0), Look::row(&ui.colors))
            .height(38.0)
            .padding([0.0, 18.0])
            .width(Fill)
            .on_press_maybe(way.map(|_| choose));
        items.push(tile.into());
    }
    items
}
