//! Who watches what somebody shows.

use iced::Fill;
use iced::widget::{Column, container};
use lanlah_engine::wire::id::PeerId;

use super::{COLUMN, nothing, origin, standing};
use crate::app::{App, Menu, Message};
use crate::ui::Element;
use crate::ui::floating::Place;
use crate::ui::fold::Fold;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{self, List};
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};

const WIDTH: f32 = 300.0;
/// Height of a row.
const ROW: f32 = 42.0;
/// So many of them are in sight. Half of one says that there are more.
const ROWS: f32 = 8.5;

/// Everybody who watches what somebody shows, as far as that is known.
pub(super) fn view(app: &App, owner: PeerId) -> Element<'_, Message> {
    let ui = &app.ui;
    let known = app.watchers(owner);
    let mut watchers = known.map_or_else(Vec::new, <[PeerId]>::to_vec);
    // It takes a moment until others have heard of that, and older versions do not say it at all.
    if app.show.is_watched(owner) && !watchers.contains(&app.me) {
        watchers.push(app.me);
    }
    // The user comes first, and everybody else by their name.
    let name = |peer: PeerId| app.name_in(app.voice.place(), peer);
    watchers.sort_by_cached_key(|peer| (*peer != app.me, name(*peer).to_lowercase(), *peer));
    let note: Option<Element<'_, Message>> = if known.is_none() {
        let text = i18n::tell(
            ui.lang,
            Phrase::WatchersUnknown,
            &i18n::embed(&name(owner)),
            "",
        );
        let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
        Some(container(text).padding([6.0, 20.0]).into())
    } else if watchers.is_empty() {
        let hint = Some(Phrase::NobodyWatchesHint);
        Some(nothing(ui, Phrase::NobodyWatches, hint))
    } else {
        None
    };
    let rows = watchers.into_iter().map(|peer| {
        let row = Fold::new(Some(watcher(app, peer)));
        (list::key(peer.as_bytes()), row.into())
    });
    let list = List::new(ui, rows.collect()).on(ui.colors.raised);
    Column::new()
        .push(origin::title(ui, Phrase::WhoWatches))
        .push(container(list.glides().shrink()).max_height(ROWS * ROW))
        .push(note)
        .width(WIDTH)
        .into()
}

/// Somebody who watches. Everything that can be done with them is one press away, as everywhere.
fn watcher(app: &App, peer: PeerId) -> Tile<'_, Message> {
    let ui = &app.ui;
    let place = app.voice.place();
    let name = app.name_in(place, peer);
    let name = if peer == app.me {
        format!("{} ({})", i18n::embed(&name), ui.say(Phrase::You))
    } else {
        name
    };
    let name = Line::new(name).font(NAME).fill(ui.start());
    let letter = standing(app, place, peer, 23.0).width(COLUMN);
    let row = ui.row([letter.into(), name.into()]).spacing(12.0);
    // Their menu takes the place of this one.
    let place = app.menu.as_ref();
    let place = place.map_or(Place::Pointer, |(_, place)| *place);
    Tile::new(row, Look::row(&ui.colors))
        .height(ROW)
        .padding([0.0, 14.0])
        .width(Fill)
        .on_press(Message::OpenMenu(Menu::Person(peer), place))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(peer), Place::At(at)))
}
