//! How files are sent, received and kept: a page of the settings, and what a group thinks
//! about it.

use iced::widget::{Column, Space, container};
use iced::{Fill, FillPortion};
use lanlah_engine::settings::{Fetch, Files};
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::wire::op::Rule;
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Kind, Stored};

use super::connections::fact;
use super::keeping;
use super::settings::{Sections, change, heading, spaced, texts, toggle};
use crate::app::dialog::Topic;
use crate::app::files::Action;
use crate::app::preferences::Change;
use crate::app::{App, Message};
use crate::ui::controls::{many, word};
use crate::ui::fold::named;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::{MEDIUM, size};
use crate::ui::wire::THIN;
use crate::ui::{Element, filled};

/// So many mebibytes as people read them.
pub(super) fn amount(mebibytes: u32) -> String {
    i18n::bytes(u64::from(mebibytes) << 20)
}

/// A setting with many values, which stand below its name.
fn choice<'a>(
    app: &App,
    title: Phrase,
    hint: Option<Phrase>,
    choices: impl IntoIterator<Item = (String, bool, Message)>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let texts = texts(ui, ui.say(title), hint.map(|hint| ui.say(hint)));
    let content = Column::new()
        .push(texts)
        .push(many(ui, choices))
        .spacing(4.0)
        .align_x(ui.start());
    named(title, spaced(content))
}

/// Offers some values, and the current one if somebody has written another one into the
/// settings.
fn values<T: Copy + PartialEq>(
    offered: &[T],
    current: T,
    name: impl Fn(T) -> String,
    changed: fn(T) -> Change,
) -> Vec<(String, bool, Message)> {
    let other = Some(current).filter(|current| !offered.contains(current));
    let all = offered.iter().copied().chain(other);
    all.map(|value| (name(value), value == current, change(changed(value))))
        .collect()
}

/// The page of the settings.
pub(super) fn page(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let files = &app.settings.files;
    let fetches = [
        (Phrase::FetchEverything, Fetch::Everything),
        (Phrase::FetchPictures, Fetch::Pictures),
        (Phrase::FetchNothing, Fetch::Nothing),
    ];
    let fetches = fetches.map(|(phrase, fetch)| {
        let message = change(Change::Fetch(fetch));
        (ui.say(phrase).to_owned(), files.fetch == fetch, message)
    });
    let speed = |megabits: u16| match megabits {
        0 => ui.say(Phrase::NoLimit).to_owned(),
        megabits => megabits.to_string(),
    };
    let mut sections = vec![
        heading(ui, Phrase::SmallFiles, Some(Phrase::SmallFilesHint)),
        choice(app, Phrase::FetchTitle, None, fetches),
        choice(
            app,
            Phrase::RoomTitle,
            Some(Phrase::RoomHint),
            values(&Files::ROOMS, files.room, amount, Change::FileRoom),
        ),
        heading(ui, Phrase::LargeFiles, Some(Phrase::LargeFilesHint)),
        choice(
            app,
            Phrase::LargeFrom,
            Some(Phrase::LargeFromHint),
            values(&Files::LARGE, files.large, amount, Change::Large),
        ),
        choice(
            app,
            Phrase::RoomTitle,
            Some(Phrase::LargeRoomHint),
            values(
                &Files::LARGE_ROOMS,
                files.large_room,
                amount,
                Change::LargeRoom,
            ),
        ),
        toggle(
            ui,
            Phrase::FetchLarge,
            Some(Phrase::FetchLargeHint),
            files.fetch_large,
            Change::FetchLarge,
        ),
        toggle(
            ui,
            Phrase::GiveAgain,
            Some(Phrase::GiveAgainHint),
            files.give,
            Change::Give,
        ),
    ];
    sections.extend(films(app));
    sections.extend([
        heading(ui, Phrase::Downloads, None),
        folder(app),
        toggle(
            ui,
            Phrase::ChoosePlace,
            None,
            files.choose,
            Change::ChoosePlace,
        ),
        heading(ui, Phrase::Speed, Some(Phrase::SpeedHint)),
        choice(
            app,
            Phrase::UploadLimit,
            None,
            values(&Files::SPEEDS, files.upload, speed, Change::Upload),
        ),
        choice(
            app,
            Phrase::DownloadLimit,
            None,
            values(&Files::SPEEDS, files.download, speed, Change::Download),
        ),
        heading(ui, Phrase::Details, None),
        toggle(
            ui,
            Phrase::DetailsTitle,
            Some(Phrase::DetailsHint),
            files.details,
            Change::Details,
        ),
    ]);
    sections
}

/// What happens with films, which nobody has to fetch.
fn films(app: &App) -> [Element<'_, Message>; 3] {
    let ui = &app.ui;
    let files = &app.settings.files;
    let rooms = values(
        &Files::FILM_ROOMS,
        files.film_room,
        amount,
        Change::FilmRoom,
    );
    [
        heading(ui, Phrase::Films, Some(Phrase::FilmsHint)),
        toggle(
            ui,
            Phrase::FetchFilms,
            Some(Phrase::FetchFilmsHint),
            files.fetch_films,
            Change::FetchFilms,
        ),
        choice(app, Phrase::FilmRoom, Some(Phrase::FilmRoomHint), rooms),
    ]
}

/// Where downloads go.
fn folder(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let path = app.downloads().display().to_string();
    let title = texts(
        ui,
        ui.say(Phrase::DownloadFolder),
        Some(&i18n::isolate(&path)),
    );
    let look = Message::Files(Action::LookForFolder);
    let mut words = vec![
        word(ui, ui.say(Phrase::OpenFolder), Some(Message::OpenDownloads)).into(),
        word(ui, ui.say(Phrase::ChangeFolder), Some(look)).into(),
    ];
    if app.settings.files.folder.is_some() {
        let usual = change(Change::Downloads(None));
        words.push(word(ui, ui.say(Phrase::UsualFolder), Some(usual)).into());
    }
    let words = ui.row(words).spacing(24.0);
    let folder = Column::new()
        .push(title)
        .push(words)
        .spacing(2.0)
        .align_x(ui.start());
    named(Phrase::DownloadFolder, spaced(folder))
}

// --- How much room files take --------------------------------------------------------------

/// What files take on this computer, as parts of what they may take.
pub(super) fn usage<'a>(app: &App, stored: &Stored) -> Vec<Element<'a, Message>> {
    let files = &app.settings.files;
    let films = (Phrase::FilmsWatched, stored.watched, files.film_room);
    let parts = [
        Some((Phrase::SmallFiles, stored.kept, files.room)),
        Some((Phrase::LargeFiles, stored.saved, files.large_room)),
        // Most of the time, nothing is left of them.
        (stored.watched > 0).then_some(films),
    ];
    let parts = parts.into_iter().flatten();
    parts
        .map(|(name, taken, most)| part(app, name, taken, u64::from(most) << 20))
        .collect()
}

fn part<'a>(app: &App, name: Phrase, taken: u64, most: u64) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (used, all) = (i18n::bytes(taken), i18n::bytes(most));
    let text = i18n::tell(ui.lang, Phrase::Of, &used, &all);
    let row = ui.row([
        Line::new(ui.say(name)).font(MEDIUM).fill(ui.start()).into(),
        Line::new(text).size(size::SMALL).color(colors.muted).into(),
    ]);
    // Large files that were fetched anyway can take more than they may.
    let share = (taken.min(most) as f64 / most.max(1) as f64 * 1000.0) as u16;
    // Whatever is there can be seen.
    let share = if taken > 0 { share.max(8) } else { 0 };
    let line = |share: u16, color| {
        let line = container(Space::new().width(Fill).height(THIN)).style(filled(color));
        Element::from(line.width(FillPortion(share)))
    };
    let parts = [(share, colors.line), (1000 - share, colors.faint)];
    let parts = parts.into_iter().filter(|(share, _)| *share > 0);
    let line = ui.row(parts.map(|(share, color)| line(share, color)));
    let part = Column::new().push(row).push(line).spacing(6.0).width(Fill);
    named(name, spaced(part))
}

/// What there is to know about the files of a conversation, and what a group can change
/// about it.
pub(super) fn menu(app: &App, id: ConversationId) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let chat = app.chats.get(&id);
    let Some((chat, insight)) = chat.and_then(|chat| Some((chat, chat.insight.as_ref()?))) else {
        // It arrives in a moment.
        return Vec::new();
    };
    let is_group = matches!(chat.info.kind, Kind::Group { .. });
    let title = Line::new(ui.say(Phrase::TrafficFiles))
        .size(size::SMALL)
        .color(ui.colors.muted)
        .fill(ui.start());
    let mut items: Vec<Element<'_, Message>> = vec![container(title).padding([6.0, 18.0]).into()];
    let here = insight.usage.as_ref().map_or(0, |usage| usage.files);
    items.push(fact(ui, Phrase::ChainHere, i18n::bytes(here)));
    if is_group {
        let room = insight.rules.room.unwrap_or(Files::default().room);
        items.push(fact(ui, Phrase::RoomAtMost, amount(room)));
    }
    let large = insight.rules.large.unwrap_or(app.settings.files.large);
    items.push(fact(ui, Phrase::OnceFrom, amount(large)));
    if is_group && chat.info.joined && app.may(id, app.me, Right::Propose) {
        items.push(Space::new().height(10.0).into());
        items.extend(
            [Topic::Room, Topic::Large].map(|topic| keeping::suggestion(ui, insight, topic)),
        );
    }
    items
}

/// The values that can be proposed to a group.
pub(super) fn offers(topic: Topic) -> Vec<Rule> {
    match topic {
        Topic::Keep => keeping::offers(),
        Topic::Room => Files::ROOMS.map(Rule::Room).to_vec(),
        Topic::Large => Files::LARGE.map(Rule::Large).to_vec(),
    }
}
