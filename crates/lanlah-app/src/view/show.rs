//! What others show.
//!
//! It is let down from the line that people stand on, like a projection screen.

use std::sync::Arc;

use iced::Fill;
use iced::widget::{Column, container};
use lanlah_engine::wire::control::Subject;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Format, Viewer};

use super::INDENT;
use crate::app::chat::Chat;
use crate::app::show::Action;
use crate::app::{App, Message};
use crate::ui::cinema::Cinema;
use crate::ui::controls::{Side, icon_button, raised, tip};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::screens::{Hung, Screens};
use crate::ui::slider::Slider;
use crate::ui::switchboard::{EDGE, Socket};
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::THIN;
use crate::ui::{Element, filled, icons, list};

/// What has to be left for what is said and for writing.
const REST: f32 = 230.0;

const fn act(action: Action) -> Message {
    Message::Show(action)
}

/// Everything the user watches, if this is where it is shown.
pub(super) fn screens<'a>(
    app: &'a App,
    chat: &Chat,
    socket: Socket,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    if app.voice.place() != Some(chat.info.id) {
        return None;
    }
    let watched = app.show.watched();
    if watched.is_empty() {
        return None;
    }
    let hung = watched
        .into_iter()
        .enumerate()
        .map(|(position, (peer, viewer))| Hung {
            key: list::key(peer.as_bytes()),
            // Only the first one is large enough for the figures.
            caption: caption(app, peer, (position == 0).then_some(&viewer)),
            tools: tools(app, peer),
            viewer,
        })
        .collect();
    let screens = Screens::new(ui, hung, REST, socket, |touch| act(Action::Touch(touch)))
        .wish(app.show.height)
        .density(app.density());
    let screens = container(screens).padding(ui.pad(0.0, EDGE + 8.0, 0.0, INDENT + 4.0));
    Some(screens.width(Fill).into())
}

/// Lets the user show something, or ends it.
pub(super) fn switch(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let is_showing = app.show.shows.own.is_some();
    let (icon, color, phrase, action) = if is_showing {
        let icon = icons::SCREEN_SHARE_OFF;
        (icon, ui.colors.line, Phrase::StopShowing, Action::End)
    } else {
        let icon = icons::SCREEN_SHARE;
        (icon, ui.colors.ink, Phrase::ShowSomething, Action::Choose)
    };
    let look = Look {
        text: Some(color),
        ..Look::ghost(&ui.colors)
    };
    let button = Tile::new(icon.inherit(19.0), look)
        .width(38.0)
        .height(38.0)
        .centered()
        .on_press(act(action));
    tip(ui, button, ui.say(phrase), Side::Top)
}

/// Who shows it, and how well it arrives if somebody wants to know.
fn caption<'a>(app: &'a App, peer: PeerId, viewer: Option<&Arc<Viewer>>) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = Line::new(app.name(peer)).size(size::SMALL + 0.5).font(NAME);
    let viewer = viewer.filter(|_| app.show.has_numbers);
    let numbers = viewer.map(|viewer| {
        Line::new(numbers(app, peer, viewer))
            .size(size::SMALL)
            .color(ui.colors.muted)
            .into()
    });
    ui.row([name.into()].into_iter().chain(numbers))
        .spacing(12.0)
        .into()
}

/// Size, pictures and bits per second, the format, and how far behind it is.
fn numbers(app: &App, peer: PeerId, viewer: &Viewer) -> String {
    let figures = viewer.figures();
    let way = app
        .quality
        .get(&peer)
        .map_or_else(Default::default, |quality| quality.round_trip / 2);
    let behind = way + figures.delay + figures.decoding;
    let rate = i18n::tell(
        app.ui.lang,
        Phrase::PerSecond,
        &format!("{:.0}", figures.rate),
        "",
    );
    [
        i18n::isolate(&format!("{} × {}", figures.size.width, figures.size.height)),
        rate,
        i18n::isolate(&format!("{:.1} Mbit/s", f64::from(figures.bits) / 1e6)),
        i18n::isolate(figures.format.map_or("", Format::name)),
        i18n::isolate(&super::details::milliseconds(behind)),
    ]
    .join("  ")
}

/// Something that can be done with a picture.
fn tool(app: &App, size: f32, icon: Icon, phrase: Phrase, action: Action) -> Element<'_, Message> {
    let button = icon_button(&app.ui, icon, size).on_press(act(action));
    tip(&app.ui, button, app.ui.say(phrase), Side::Top)
}

/// Everything that can be done with a picture.
fn tools(app: &App, peer: PeerId) -> Element<'_, Message> {
    const SIZE: f32 = 36.0;

    let ui = &app.ui;
    let numbers = tool(
        app,
        SIZE,
        icons::GAUGE,
        Phrase::ShowNumbers,
        Action::Numbers,
    );
    let action = Action::Fill(Some(peer));
    let fill = tool(app, SIZE, icons::MAXIMIZE, Phrase::FillScreen, action);
    let action = Action::RollUp(peer);
    let end = tool(app, SIZE, icons::CHEVRON_UP, Phrase::StopWatching, action);
    let sound = sound(app, peer, SIZE);
    let row = ui.row(sound.into_iter().chain([numbers, fill, end]));
    raised(ui, row).into()
}

/// How loud somebody wants to hear a show, from 0 to 200 percent, if there is
/// anything to hear.
pub(super) fn loudness(app: &App, peer: PeerId) -> Option<f32> {
    let is_audible = app.show.of(peer).is_some_and(|show| show.has_sound);
    let preferences = &app.people.get(&peer)?.preferences;
    is_audible.then(|| (preferences.show() * 100.0).round())
}

/// Lets a show be heard or not, if there is anything to hear.
fn sound(app: &App, peer: PeerId, size: f32) -> Option<Element<'_, Message>> {
    let is_silent = loudness(app, peer)? == 0.0;
    let (icon, phrase) = if is_silent {
        (icons::VOLUME_X, Phrase::HearShow)
    } else {
        (icons::VOLUME_2, Phrase::SilenceShow)
    };
    Some(if app.people.get(&peer)?.preferences.show_volume > 0.0 {
        tool(app, size, icon, phrase, Action::Silence(peer, !is_silent))
    } else {
        tool(app, size, icon, phrase, Action::Volume(peer, 100))
    })
}

/// Changes how loud a show is.
pub(super) fn volume<'a>(app: &App, peer: PeerId) -> Option<Slider<'a, Message>> {
    let percent = loudness(app, peer)?;
    let slider = Slider::new(&app.ui, 0.0..=200.0, 5.0, percent, move |percent| {
        act(Action::Volume(peer, percent as u16))
    });
    Some(slider.usual(100.0))
}

/// The show that fills the screen.
pub(super) fn filled_screen(app: &App) -> Option<Element<'_, Message>> {
    const SIZE: f32 = 40.0;

    let ui = &app.ui;
    let peer = app.show.filled?;
    let watched = app.show.watched();
    let (_, viewer) = watched.into_iter().find(|(who, _)| *who == peer)?;
    let name = container(caption(app, peer, Some(&viewer))).padding([8.0, 14.0]);
    let numbers = tool(
        app,
        SIZE,
        icons::GAUGE,
        Phrase::ShowNumbers,
        Action::Numbers,
    );
    let action = Action::Fill(None);
    let end = tool(app, SIZE, icons::MINIMIZE, Phrase::LeaveFullScreen, action);
    let volume = volume(app, peer).map(|slider| {
        let slider = slider.width(140.0);
        container(slider)
            .padding(ui.pad(0.0, 10.0, 0.0, 2.0))
            .into()
    });
    let sound = sound(app, peer, SIZE).into_iter().chain(volume);
    let row = ui.row(sound.chain([numbers, end]));
    let controls = [raised(ui, name).into(), raised(ui, row).into()];
    let key = list::key(peer.as_bytes());
    let cinema = Cinema::new(ui, key, viewer, controls, app.density(), |touch| {
        act(Action::Touch(touch))
    });
    Some(cinema.into())
}

/// Says below the name of somebody that they show something: a screen that is
/// still rolled up.
pub(super) fn rolled_up(app: &App, peer: PeerId) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    if peer == app.me {
        app.show.shows.own?;
        let count = app.show.shows.audience.len();
        let text = if count == 0 {
            ui.say(Phrase::NobodyWatches).to_owned()
        } else {
            Counted::Viewers.say(ui.lang, count)
        };
        let rod = rod(app, text, Some(act(Action::Choose)));
        let phrase = ui.say(Phrase::ShowSomethingElse);
        return Some(tip(ui, rod, phrase, Side::Bottom));
    }
    let show = app.show.of(peer)?;
    let is_with = app.voice.is_with(peer);
    if app.show.is_watched(peer) {
        return None;
    }
    let phrase = match (is_with, show.subject) {
        (true, _) => Phrase::Watch,
        (false, Subject::Screen) => Phrase::ShowsScreen,
        (false, Subject::Window) => Phrase::ShowsWindow,
    };
    let action = is_with.then_some(act(Action::Watch(peer)));
    Some(rod(app, ui.say(phrase).to_owned(), action))
}

/// A few words with a rod below them.
fn rod(app: &App, text: String, on_press: Option<Message>) -> Element<'_, Message> {
    let ui = &app.ui;
    let color = if on_press.is_some() {
        ui.colors.line
    } else {
        ui.colors.muted
    };
    let text = Line::new(text).size(size::SMALL + 0.5).color(color);
    let line = container(iced::widget::Space::new().width(Fill).height(THIN));
    let content = Column::new()
        .push(text)
        .push(line.style(filled(color)))
        .spacing(2.0)
        .width(iced::Shrink);
    match on_press {
        Some(message) => Tile::new(content, Look::letter(&ui.colors))
            .on_press(message)
            .into(),
        None => content.into(),
    }
}
