//! What is new in every version, one below the other, and the newest one on top.

use std::borrow::Cow;
use std::sync::atomic::Ordering;

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Size};

use super::text;
use crate::app::changes::Release;
use crate::app::dialog::Action;
use crate::app::news::{self, Newer};
use crate::app::update::Update;
use crate::app::{App, Message};
use crate::releases::Version;
use crate::ui::controls::{button, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::flow::Flow;
use crate::ui::fold::named;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{List, key_of};
use crate::ui::pair::Pair;
use crate::ui::theme::{DISPLAY, size};
use crate::ui::{Element, Ui, gap};

/// Width of the text, where the window has room for it, and the room at its sides.
const WIDTH: f32 = 600.0;
const SIDE: f32 = 28.0;
/// Between two versions.
const APART: f32 = 34.0;
/// How large the text is that says what a version is about.
const WHAT: f32 = 20.5;
/// What is there besides the list, and how high that is at least and at most.
const REST: f32 = 200.0;
const ROOM: (f32, f32) = (180.0, 560.0);

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let news = app.news();
    let title = news.map_or_else(
        || ui.say(Phrase::WhatsNew).to_owned(),
        |news| i18n::tell(ui.lang, Phrase::VersionIsOut, &news.version.to_string(), ""),
    );
    let title = Line::new(title).size(size::LARGE).font(DISPLAY);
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
    let mut foot = Vec::with_capacity(2);
    let mut trouble = None;
    if let Some(news) = app.news() {
        let skip = (!app.skips(news.version)).then(|| {
            let skip = Message::News(news::Action::Skip);
            named(
                Phrase::UpdateSkip,
                word(ui, ui.say(Phrase::UpdateSkip), Some(skip)),
            )
        });
        let later = word(ui, ui.say(Phrase::UpdateLater), Some(close.clone()));
        let (label, update) = step(app, Message::News(news::Action::Update));
        let update = named(Phrase::UpdateNow, button(ui, label, update));
        let next = ui.row([later.into(), update]).spacing(26.0);
        foot.extend(skip.into_iter().chain([next.into()]));
        let remark = match app.news.update {
            Update::Failed => Some(Phrase::UpdateFailed),
            Update::Installing if cfg!(target_os = "linux") => Some(Phrase::UpdateAsks),
            Update::Ready => Some(Phrase::UpdateReady),
            Update::Waits => Some(Phrase::UpdateWaits),
            _ => None,
        };
        trouble = remark.map(|remark| {
            let text = ui.paragraph(ui.say(remark), size::SMALL, ui.colors.muted);
            container(text).padding(ui.pad(12.0, SIDE, 0.0, SIDE))
        });
    } else {
        foot.push(button(ui, ui.say(Phrase::Close), Some(close.clone())).into());
    }
    // What leads away from it stands at the other end.
    let foot = Flow::new(ui, foot, Size::new(26.0, 2.0)).middle().far(1);
    let foot = Column::new()
        .push(trouble)
        .push(Space::new().height(18.0))
        .push(container(foot).padding(ui.pad(0.0, 0.0, 0.0, SIDE)));
    let content = Column::new()
        .push(Space::new().height(24.0))
        .push(container(title.fill(ui.start())).padding([0.0, SIDE]))
        .push(Space::new().height(16.0))
        .push(container(list).height(room))
        .width(Fill);
    let content = container(Pair::above(content, foot)).width(WIDTH.min(app.width() - 40.0));
    Floating::new(content, Place::Pointer, ui.rtl(), &ui.colors)
        .key("changes")
        .veil(ui.colors.veil)
        .on_dismiss(close)
        .into()
}

/// What a button for an update says and does at the moment.
pub(super) fn step(app: &App, update: Message) -> (Cow<'static, str>, Option<Message>) {
    let ui = &app.ui;
    match &app.news.update {
        Update::None => (ui.say(Phrase::UpdateNow).to_owned().into(), Some(update)),
        Update::Failed => (ui.say(Phrase::Download).to_owned().into(), Some(update)),
        Update::Installing => (ui.say(Phrase::UpdateInstalls).to_owned().into(), None),
        Update::Ready => (ui.say(Phrase::UpdateReopen).to_owned().into(), Some(update)),
        Update::Waits => (ui.say(Phrase::UpdateInstalled).to_owned().into(), None),
        Update::Coming(share) => {
            let share = i18n::isolate(&format!("{} %", share.load(Ordering::Relaxed) / 10));
            let text = i18n::tell(ui.lang, Phrase::UpdateComes, &share, "");
            (text.into(), None)
        }
    }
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
    let title = (!release.title.is_empty()).then(|| {
        let title = ui.paragraph(&release.title, WHAT, ui.colors.ink);
        container(title.font(DISPLAY).leading(1.25)).padding(ui.pad(2.0, 0.0, 4.0, 0.0))
    });
    let content = Column::new()
        .push(head(ui, release.version, &about.join(" · ")))
        .push(title)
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
