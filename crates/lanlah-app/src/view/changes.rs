//! What is new in every version, one below the other, and the newest one on top.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Shrink};

use super::text;
use crate::app::changes::Release;
use crate::app::dialog::Action;
use crate::app::news::{self, Newer};
use crate::app::{App, Message};
use crate::releases::{self, Version};
use crate::ui::controls::{button, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{List, key_of};
use crate::ui::theme::{DISPLAY, size};
use crate::ui::{Element, Ui, gap};

/// Width of the text, where the window has room for it, and the room at its sides.
const WIDTH: f32 = 600.0;
const SIDE: f32 = 28.0;
/// Between two versions.
const APART: f32 = 30.0;
/// What is there besides the list, and how high that is at least and at most.
const REST: f32 = 200.0;
const ROOM: (f32, f32) = (180.0, 560.0);

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let title = Line::new(ui.say(Phrase::WhatsNew))
        .size(size::LARGE)
        .font(DISPLAY);
    let news = app.news();
    let mut rows = Vec::new();
    match (&app.news.newer, news) {
        (Newer::Known(newer), Some(_)) => rows.extend(newer.iter()),
        (_, Some(news)) => {
            let row = container(unread(app, news.version)).padding([0.0, SIDE]);
            rows.reserve(app.news.changes.len());
            return shown(app, title, Some(row.into()), app.news.changes.iter());
        }
        (_, None) => {}
    }
    let all = rows.into_iter().chain(&app.news.changes);
    shown(app, title, None, all)
}

fn shown<'a>(
    app: &'a App,
    title: Line,
    first: Option<Element<'a, Message>>,
    releases: impl Iterator<Item = &'a Release>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let first = first.map(|row| (key_of("unread"), row));
    let releases = releases.map(|one| (key_of(one.version), release(ui, one)));
    let rows = first.into_iter().chain(releases).collect();
    let list = List::new(ui, rows)
        .on(ui.colors.raised)
        .scope(key_of("changes"))
        .pages();
    let room = (app.height() - REST).clamp(ROOM.0, ROOM.1);

    let close = Message::Dialog(Action::Close);
    let mut foot = vec![gap()];
    if app.news().is_some() {
        let get = Message::OpenLink(releases::PLACE.to_owned());
        foot.push(word(ui, ui.say(Phrase::Close), Some(close.clone())).into());
        foot.push(button(ui, ui.say(Phrase::Download), Some(get)).into());
    } else {
        foot.push(button(ui, ui.say(Phrase::Close), Some(close.clone())).into());
    }
    let content = Column::new()
        .push(Space::new().height(24.0))
        .push(container(title.fill(ui.start())).padding([0.0, SIDE]))
        .push(Space::new().height(16.0))
        .push(container(list).height(room))
        .push(Space::new().height(18.0))
        .push(ui.row(foot).spacing(26.0))
        .width(WIDTH.min(app.width() - 40.0))
        .height(Shrink);
    Floating::new(content, Place::Pointer, ui.rtl(), &ui.colors)
        .key("changes")
        .veil(ui.colors.veil)
        .on_dismiss(close)
        .into()
}

/// The number of a version, and something about it next to that.
fn head<'a>(ui: &Ui, version: Version, about: &str) -> Element<'a, Message> {
    let is_newer = Version::own().is_some_and(|own| version > own);
    let number = Line::new(i18n::isolate(&version.to_string()))
        .size(size::TITLE)
        .font(DISPLAY)
        .color(if is_newer {
            ui.colors.line
        } else {
            ui.colors.ink
        });
    let about = Line::new(i18n::in_order(ui.lang, about))
        .size(size::SMALL)
        .color(ui.colors.muted);
    // Both stand on the same line.
    let about = container(about).padding(ui.pad(0.0, 0.0, 4.0, 0.0));
    ui.row([number.into(), about.into(), gap()])
        .spacing(12.0)
        .align_y(Bottom)
        .into()
}

fn release<'a>(ui: &Ui, release: &'a Release) -> Element<'a, Message> {
    let own = Version::own();
    let day = release.day.map(|day| i18n::date(ui.lang, day));
    let kind = if own == Some(release.version) {
        Some(Phrase::OwnVersion)
    } else {
        let is_newer = own.is_some_and(|own| release.version > own);
        is_newer.then_some(Phrase::NewerVersion)
    };
    let kind = kind.map(|kind| ui.say(kind).to_owned());
    let about: Vec<_> = kind.into_iter().chain(day).collect();
    let content = Column::new()
        .push(head(ui, release.version, &about.join(" · ")))
        .push(Space::new().height(6.0))
        .push(text::preview(ui, &release.blocks));
    container(content)
        .padding([0.0, SIDE])
        .padding(ui.pad(0.0, SIDE, APART, SIDE))
        .width(Fill)
        .into()
}

/// There is a newer version, but what is new in it is not here.
fn unread(app: &App, version: Version) -> Element<'_, Message> {
    let ui = &app.ui;
    let (phrase, fetch) = match app.news.newer {
        Newer::Asking => (Phrase::Looking, None),
        Newer::Silence => (Phrase::GithubIsSilent, Some(Phrase::TryAgain)),
        _ => (Phrase::ChangesOutside, Some(Phrase::FetchChanges)),
    };
    let text = ui.paragraph(ui.say(phrase), size::BODY, ui.colors.muted);
    let fetch = fetch.map(|label| {
        let fetch = Message::News(news::Action::Fetch);
        container(word(ui, ui.say(label), Some(fetch)))
            .width(Fill)
            .align_x(ui.start())
    });
    Column::new()
        .push(head(ui, version, ui.say(Phrase::NewerVersion)))
        .push(Space::new().height(6.0))
        .push(text)
        .push(fetch)
        .push(Space::new().height(APART))
        .into()
}
