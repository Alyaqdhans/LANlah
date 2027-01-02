//! Files that were sent with a message, and those that are about to be.
//!
//! What is here stands on a line, like everybody who can be reached. While something is on
//! its way, its line shows how far it has come. What can be done about it stands at the end of
//! that line.

use std::path::Path;
use std::time::Duration;

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Center, Color, Fill, Size};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{OpId, PeerId};
use lanlah_engine::wire::op::{Attachment, Media, Timestamp};
use lanlah_engine::{Draft, FileInfo, FileState, Kind, Portion, Standing, Way};

use super::{Deed, film, is_tight, picture, spread};
use crate::app::chat::{Chat, Post};
use crate::app::files::{self, Action, Attached};
use crate::app::plugins::is_plugin;
use crate::app::{App, Menu, Message, cutting, films, inside};
use crate::ui::controls::{SMALL, Side, icon_button, icon_in, tip, verdict};
use crate::ui::floating::Place;
use crate::ui::flow::Flow;
use crate::ui::fold::{Fold, named};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::pair::Pair;
use crate::ui::pile::Pile;
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::track::{Footing, Track};
use crate::ui::{Element, Ui, filled, icons};

/// Size of names.
const TITLE: f32 = 17.0;
/// Height of what can be done with a file.
const WORD: f32 = SMALL;
/// The widest file above the text that is being written.
const DRAFT: f32 = 280.0;
/// Room between files of the same message.
const SPACING: f32 = 10.0;
/// For how long a message is new.
const NEW: Duration = Duration::from_secs(10);
/// Stands between two things that are said about a file.
pub(super) const DOT: &str = " · ";

type Items<'a> = Vec<Element<'a, Message>>;

/// The picture for a kind of file.
pub(super) fn icon(file: &str, media: Option<&Media>) -> Icon {
    if let Some(Media::Folder { .. }) = media {
        return icons::FOLDER;
    }
    let (_, ending) = file.rsplit_once('.').unwrap_or_default();
    match ending.to_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "jxl" | "heic" | "bmp" | "svg"
        | "tif" | "tiff" | "psd" | "ico" | "raw" => icons::FILE_IMAGE,
        "mp3" | "flac" | "wav" | "ogg" | "opus" | "m4a" | "aac" | "wma" | "mid" => {
            icons::FILE_HEADPHONE
        }
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "wmv" | "m4v" | "mpg" | "mpeg" => icons::FILE_PLAY,
        "zip" | "7z" | "rar" | "gz" | "xz" | "zst" | "bz2" | "tar" | "iso" | "cab" | "br" => {
            icons::FILE_ARCHIVE
        }
        "rs" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "go" | "lua"
        | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "xml" | "sh" | "ps1" | "sql" => {
            icons::FILE_CODE
        }
        "txt" | "md" | "pdf" | "doc" | "docx" | "odt" | "rtf" | "tex" | "csv" | "xls" | "xlsx"
        | "ods" | "ppt" | "pptx" | "odp" | "epub" => icons::FILE_TEXT,
        "lanlah" => icons::PUZZLE,
        _ => icons::FILE,
    }
}

/// How much something is: its size, and for a folder how many files that are.
pub(super) fn amount(ui: &Ui, file: &Attachment) -> String {
    let bytes = i18n::bytes(file.size);
    match file.media {
        Media::Folder { files } => {
            format!("{} · {bytes}", Counted::Files.say(ui.lang, files as usize))
        }
        _ => bytes,
    }
}

/// Everything that was sent with a message. Pictures stand next to each other, and all other
/// files below them.
pub(super) fn all<'a>(app: &'a App, post: &'a Post) -> Element<'a, Message> {
    let ui = &app.ui;
    let author = post.entry.author;
    let side = ui.start();
    let files = post.attachments().iter().enumerate();
    let files = files.map(|(position, file)| {
        let of = AttachmentId {
            message: post.entry.id,
            position: position as u8,
        };
        (of, file)
    });
    let (pictures, others): (Vec<_>, Vec<_>) =
        files.partition(|(_, file)| matches!(file.media, Media::Image { .. }));
    let (films, others): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|(_, file)| films::is_film(file));
    let is_alone = pictures.len() == 1;
    let shown = pictures.clone();
    let is_new = ui.time.now().since(post.entry.time) < NEW;
    let is_quiet = |of: AttachmentId| is_new && app.files.has_just_begun(of);
    let is_fine = |of: &AttachmentId| {
        let info = app.files.info(*of);
        let is_fine = matches!(
            info.map(|info| &info.state),
            Some(FileState::Here { .. } | FileState::Arriving(_)) | None
        );
        is_fine || is_quiet(*of)
    };
    let is_away = |of: AttachmentId| {
        let info = app.files.info(of);
        author != app.me && info.is_some_and(|info| info.state == FileState::Away)
    };
    // Nobody wants to get several pictures one by one.
    let away = pictures.iter().map(|(of, _)| *of).filter(|of| is_away(*of));
    let away: Vec<_> = away.filter(|_| !is_alone).collect();
    // Whatever has to be said about one of them would be lost among several.
    let words = pictures
        .iter()
        .filter(|(of, _)| !is_fine(of) && !away.contains(of));
    let mut words: Items<'a> = words
        .map(|(of, file)| {
            // What stands on the line of a picture is the picture.
            let end = end(app, *of, file, author);
            let remarks = remarks(app, *of, file, author, side);
            Column::new().push(remarks).push(end).align_x(side).into()
        })
        .collect();
    if !away.is_empty() {
        let fetch = Message::Files(Action::FetchAll(away));
        words.push(step(ui, icons::DOWNLOAD, ui.say(Phrase::Download), fetch));
    }
    let pictures = pictures.into_iter();
    let pictures: Vec<_> = pictures
        .filter_map(|(of, file)| picture::among_messages(app, of, file, is_alone, side))
        .collect();
    // There is no room next to a picture, so it says once more which one it is.
    let has_pictures = !shown.is_empty();
    let below = iced::Padding::ZERO.top(SPACING);
    let opened = shown.into_iter().map(|(of, file)| {
        let details = app.shows_details(of, true).then(|| {
            let name = Line::new(i18n::embed(&file.name)).font(MEDIUM).middle();
            let handle = spread::handle(app, of, small(ui, file), true);
            Column::new()
                .push(Pair::new(ui, name.size(size::SMALL), handle, 8.0))
                .push(spread::view(app, of, file, side))
                .padding(below)
                .align_x(side)
        });
        Fold::new(details).into()
    });
    let mut content = Column::new().spacing(SPACING).align_x(side);
    if has_pictures {
        // What is folded up takes no room, so everything else brings its own.
        let words = words.into_iter();
        let words = words.map(|word| container(word).padding(below).into());
        let flow = Flow::new(ui, pictures, Size::new(12.0, 12.0));
        let pictures = Column::new().push(flow).extend(words).extend(opened);
        content = content.push(pictures.align_x(side));
    }
    let films = films.into_iter();
    content = content.extend(films.map(|(of, file)| {
        let remarks = (!is_quiet(of)).then(|| remarks(app, of, file, author, side));
        film(app, of, file, author, side, remarks)
    }));
    let others = others.into_iter().map(|(of, file)| {
        let end = (!is_quiet(of))
            .then(|| end(app, of, file, author))
            .flatten();
        // The name should not have to give way until nothing is left of it.
        let (beside, below) = if is_tight(app) {
            (None, end)
        } else {
            (end, None)
        };
        let track = view(app, of, file, side, beside);
        // Both of them keep their places, so that they can unfold and fold up again.
        let remarks = (!is_quiet(of)).then(|| remarks(app, of, file, author, side));
        let details = app.shows_details(of, false);
        let details = details.then(|| spread::view(app, of, file, side));
        let content = Column::new().push(track).align_x(side);
        let content = content.push(Fold::new(remarks)).push(Fold::new(below));
        content.push(Fold::new(details)).into()
    });
    content.extend(others).into()
}

/// A film, and below it what there is to say about it.
fn film<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &'a Attachment,
    author: PeerId,
    side: Horizontal,
    remarks: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let details = app.shows_details(of, false);
    let details = details.then(|| spread::view(app, of, file, side));
    // Next to what can be done with the film itself, nobody would know which pause is which.
    let end = || is_under_way(app, of).then(|| end(app, of, file, author));
    let remarks = remarks.map(|remarks| match end().flatten() {
        Some(end) => film::below(&app.ui, file, remarks, end),
        None => remarks,
    });
    Column::new()
        .push(film::among_messages(app, of, file, author, side))
        .push(Fold::new(remarks))
        .push(Fold::new(details))
        .align_x(side)
        .into()
}

/// How much something is, in small letters.
pub(super) fn small(ui: &Ui, file: &Attachment) -> Line {
    let line = Line::new(amount(ui, file));
    line.size(size::TINY).color(ui.colors.muted)
}

/// How something stands that was sent.
pub(super) fn footing(state: &FileState) -> Footing {
    match state {
        FileState::Here { .. } => Footing::Firm,
        FileState::Arriving(way) | FileState::Waiting(way) | FileState::Paused(way) => {
            Footing::Partly(way.done as f32 / way.total.max(1) as f32)
        }
        _ => Footing::Nowhere,
    }
}

/// Something that was sent, on its line, and what can be done about it at the end of that.
fn view<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    side: Horizontal,
    end: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let info = app.files.info(of);
    let state = info.map_or(&FileState::Away, |info| &info.state);
    let footing = footing(state);
    let is_there = footing != Footing::Nowhere;
    let (name_color, plain) = if is_there {
        (colors.ink, colors.muted)
    } else {
        (colors.muted, colors.faint)
    };
    let name = Line::new(i18n::embed(&file.name))
        .size(TITLE)
        .font(NAME)
        .color(name_color)
        .middle();
    let kind = icon(&file.name, Some(&file.media));
    let mark_color = colors.meaning(kind).filter(|_| is_there);
    let mark = kind.view(18.0, mark_color.unwrap_or(plain));
    let name = ui.row([mark.into(), name.into()]).spacing(9.0);
    let look = Look {
        hovered: Some(colors.hover),
        pressed: Some(colors.pressed),
        ..Look::default()
    };
    let is_open = matches!(app.menu, Some((Menu::File(open), _)) if open == of);
    let title = Tile::new(name, look)
        .padding([3.0, 0.0])
        .selected(is_open)
        .on_press_maybe(usual(of, state))
        .on_menu(move |at| Message::OpenMenu(Menu::File(of), Place::At(at)));
    let handle = spread::handle(app, of, small(ui, file), false);
    let title = Pair::new(ui, title, handle, 6.0);
    Track::new(ui, title, footing, side == ui.end())
        .ending(end)
        .into()
}

/// What has to be said about something that was sent.
fn remarks<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    author: PeerId,
    side: Horizontal,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let info = app.files.info(of);
    let mut content = Column::new().align_x(side);
    let (text, color) = about(app, of, file, info, author);
    if !text.is_empty() {
        let text = parts(ui, &text, color);
        content = content.push(container(text).padding(iced::Padding::ZERO.top(5.0)));
    }
    if author == app.me
        && let Some(info) = info.filter(|_| file.is_once)
    {
        content = content.extend(audience(app, of, info, side));
    }
    content.into()
}

/// Shows several things with dots between them. If they need more than one line, each of them
/// stays in one piece, and no line begins with a dot.
fn parts<'a>(ui: &Ui, text: &str, color: Color) -> Element<'a, Message> {
    let mut parts = text.split(DOT).peekable();
    let mut texts = Vec::new();
    while let Some(part) = parts.next() {
        let dot = if parts.peek().is_some() { " ·" } else { "" };
        let part = i18n::in_order(ui.lang, &format!("{part}{dot}"));
        texts.push(ui.paragraph(part, size::SMALL, color).snug().into());
    }
    Flow::new(ui, texts, Size::new(4.0, 0.0)).into()
}

/// What happens when a file is pressed.
fn usual(of: AttachmentId, state: &FileState) -> Option<Message> {
    match state {
        FileState::Here { .. } => Some(Message::Files(Action::Open(of))),
        FileState::Away | FileState::Failed(_) => Some(Message::Files(Action::Fetch(of))),
        FileState::Paused(_) => Some(files::go_on(of)),
        _ => None,
    }
}

/// How something is doing that is on its way.
fn progress(app: &App, of: AttachmentId, way: &Way) -> String {
    let ui = &app.ui;
    if way.done >= way.total {
        // The system may want to look at all of it before anybody else does.
        return ui.say(Phrase::AlmostThere).to_owned();
    }
    let (done, total) = (i18n::bytes(way.done), i18n::bytes(way.total));
    let mut parts = vec![i18n::tell(ui.lang, Phrase::Of, &done, &total)];
    if way.speed > 0 {
        let speed = i18n::bytes(way.speed);
        parts.push(i18n::tell(ui.lang, Phrase::PerSecond, &speed, ""));
        let seconds = (way.total - way.done) / way.speed;
        if way.done > 0 && seconds > 0 {
            let left = i18n::duration(seconds);
            parts.push(i18n::tell(ui.lang, Phrase::TimeLeft, &left, ""));
        }
    }
    if way.sources > 1 {
        parts.push(Counted::Sources.say(ui.lang, way.sources));
    } else if let Some((_, author)) = app.attachment(of) {
        let from = ui.say(Phrase::CatchingUpFrom);
        parts.push(from.replace("{a}", &i18n::embed(&app.name_at(of, author))));
    }
    parts.join(DOT)
}

/// How many files the user has picked out of a folder.
fn portion(ui: &Ui, file: &Attachment, picked: Portion) -> String {
    let Media::Folder { files } = file.media else {
        return String::new();
    };
    let all = Counted::Files.say(ui.lang, files as usize);
    i18n::tell(ui.lang, Phrase::Of, &i18n::number(picked.files), &all)
}

/// What has to be said about a file besides its name, and in which colour.
fn about(
    app: &App,
    of: AttachmentId,
    file: &Attachment,
    info: Option<&FileInfo>,
    author: PeerId,
) -> (String, Color) {
    let ui = &app.ui;
    let state = info.map_or(&FileState::Away, |info| &info.state);
    let picked = info.and_then(|info| info.picked);
    let muted = ui.colors.muted;
    let is_own = author == app.me;
    let tell = |phrase| i18n::tell(ui.lang, phrase, &app.name_at(of, author), "");
    let text = match state {
        FileState::Here { .. } if picked.is_some() => {
            // Nobody should think that the rest is still to come.
            let size = picked.map_or(0, |picked| picked.size);
            [&i18n::bytes(size), ui.say(Phrase::RestNotPicked)].join(DOT)
        }
        // The message has stayed, and nobody should wonder where its file is.
        FileState::Away if info.is_some_and(|info| info.made_room) => {
            ui.say(Phrase::FileMadeRoom).to_owned()
        }
        FileState::Here { .. } | FileState::Away => String::new(),
        FileState::Missed => ui.say(Phrase::FileMissed).to_owned(),
        FileState::Asked => tell(Phrase::FileAsked),
        FileState::Refused => tell(Phrase::FileNotAgain),
        FileState::Waiting(_) if file.is_once => tell(Phrase::FileWaitsFor),
        FileState::Waiting(_) => ui.say(Phrase::FileWaits).to_owned(),
        FileState::Arriving(way) => progress(app, of, way),
        FileState::Paused(way) => {
            let (done, total) = (i18n::bytes(way.done), i18n::bytes(way.total));
            i18n::tell(ui.lang, Phrase::FilePaused, &done, &total)
        }
        FileState::Failed(trouble) => {
            let text = ui.say(files::trouble(trouble, is_own));
            return (text.to_owned(), ui.colors.bad);
        }
    };
    let Some(picked) = picked else {
        return (text, muted);
    };
    ([portion(ui, file, picked), text].join(DOT), muted)
}

/// Who has got something of the user that is only sent once, who still can, and who asks.
fn audience<'a>(app: &'a App, of: AttachmentId, info: &FileInfo, side: Horizontal) -> Items<'a> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let names = |wanted: Standing| {
        let people = info.standings.iter();
        let people = people.filter(|(_, standing)| *standing == wanted);
        let names: Vec<String> = people.map(|(peer, _)| app.name_at(of, *peer)).collect();
        (!names.is_empty()).then(|| i18n::list(ui.lang, &names))
    };
    let small = |text: String| {
        let line = Line::new(text).size(size::SMALL).color(colors.muted);
        Element::from(container(line).padding(iced::Padding::ZERO.top(3.0)))
    };
    let mut items: Items<'a> = Vec::new();
    let (served, allowed) = (names(Standing::Served), names(Standing::Allowed));
    if served.is_none() && allowed.is_none() {
        items.push(small(ui.say(Phrase::NobodyGotIt).to_owned()));
    }
    let lines = [(Phrase::GotIt, served), (Phrase::CanGetIt, allowed)];
    items.extend(lines.into_iter().filter_map(|(phrase, names)| {
        let text = ui.say(phrase).replace("{a}", &names?);
        Some(small(i18n::in_order(ui.lang, &text)))
    }));
    let asking = info.standings.iter();
    let asking = asking.filter(|(_, standing)| *standing == Standing::Asks);
    items.extend(asking.map(|(peer, _)| {
        let text = i18n::tell(ui.lang, Phrase::AsksForIt, &app.name_at(of, *peer), "");
        let text = Line::new(text).size(size::SMALL).color(colors.ink);
        let send = ui.say(Phrase::SendIt);
        let refuse = ui.say(Phrase::DoNotSendIt);
        let answer = |is_yes, label| {
            let give = Some(files::give(of, *peer, is_yes));
            verdict(ui, is_yes, label, false, give).into()
        };
        let words = vec![text.into(), answer(true, send), answer(false, refuse)];
        let row = Flow::new(ui, words, Size::new(6.0, 4.0)).middle();
        container(row).align_x(side).into()
    }));
    items
}

/// What somebody most likely wants to do next about something. It has the colour of the line.
fn step<'a>(
    ui: &Ui,
    icon: Icon,
    label: impl Into<String>,
    message: Message,
) -> Element<'a, Message> {
    let look = Look {
        text: Some(ui.colors.line),
        text_hovered: Some(ui.colors.line),
        ..Look::ghost(&ui.colors)
    };
    word(ui, icon, label, look, message)
}

/// What else can be done.
fn aside<'a>(
    ui: &Ui,
    icon: Icon,
    label: impl Into<String>,
    message: Message,
) -> Element<'a, Message> {
    word(ui, icon, label, Look::ghost(&ui.colors), message)
}

fn word<'a>(
    ui: &Ui,
    icon: Icon,
    label: impl Into<String>,
    look: Look,
    message: Message,
) -> Element<'a, Message> {
    let label = Line::new(label).size(size::SMALL + 0.5).font(MEDIUM);
    let content = ui.row([icon.inherit(16.0).into(), label.into()]);
    Tile::new(content.spacing(6.0), look)
        .height(WORD)
        .padding([0.0, 8.0])
        .centered()
        .on_press(message)
        .into()
}

/// Something that everybody knows by its icon.
fn sign<'a>(ui: &Ui, icon: Icon, phrase: Phrase, message: Message) -> Element<'a, Message> {
    let button = icon_button(ui, icon, WORD).on_press(message);
    tip(ui, button, ui.say(phrase), Side::Top)
}

/// Stops a download. If that deletes what is here already, it is red.
fn cancel_sign<'a>(ui: &Ui, phrase: Phrase, message: Message) -> Element<'a, Message> {
    let deletes = phrase == Phrase::CancelDeletes;
    let button = icon_in(ui, icons::X, WORD, deletes).on_press(message);
    tip(ui, button, ui.say(phrase), Side::Top)
}

/// Looks into a folder.
const fn look(of: AttachmentId) -> Message {
    Message::Inside(inside::Action::Look(of))
}

/// Whether a file is on its way, or got stuck there.
pub(super) fn is_under_way(app: &App, of: AttachmentId) -> bool {
    matches!(
        app.files.info(of).map(|info| &info.state),
        Some(
            FileState::Arriving(_)
                | FileState::Waiting(_)
                | FileState::Paused(_)
                | FileState::Failed(_)
        )
    )
}

/// What can be done about a file as long as it is not here, or not all of it. What somebody most
/// likely wants comes last, at the very end of the line.
pub(super) fn end<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    author: PeerId,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let is_own = author == app.me;
    let info = app.files.info(of);
    let state = info.map_or(&FileState::Away, |info| &info.state);
    // Whoever cancels something should know what becomes of the part that is here.
    let cancel = |way: &Way| {
        let phrase = if way.done > 0 {
            Phrase::CancelDeletes
        } else {
            Phrase::Cancel
        };
        cancel_sign(ui, phrase, files::cancel(of))
    };
    let ask = |label: String| step(ui, icons::MESSAGE_CIRCLE, label, files::ask_for(of));
    let items: Items<'a> = match state {
        FileState::Away if !is_own => {
            let fetch = Message::Files(Action::Fetch(of));
            let fetch = step(ui, icons::DOWNLOAD, ui.say(Phrase::Download), fetch);
            let is_folder = matches!(file.media, Media::Folder { .. });
            let label = ui.say(Phrase::LookInside);
            let look = is_folder.then(|| aside(ui, icons::LIST, label, look(of)));
            look.into_iter().chain([fetch]).collect()
        }
        FileState::Here { .. } if info.is_some_and(|info| info.picked.is_some()) => {
            vec![aside(ui, icons::LIST, ui.say(Phrase::PickMore), look(of))]
        }
        FileState::Missed => {
            let author = app.name_at(of, author);
            vec![ask(i18n::tell(ui.lang, Phrase::AskForIt, &author, ""))]
        }
        FileState::Refused => vec![ask(ui.say(Phrase::AskAgain).to_owned())],
        FileState::Waiting(way) => vec![cancel(way)],
        FileState::Arriving(way) if way.done < way.total => vec![
            sign(ui, icons::PAUSE, Phrase::PauseKeeps, files::pause(of)),
            cancel(way),
        ],
        FileState::Paused(way) => {
            let label = ui.say(Phrase::GoOn);
            vec![cancel(way), step(ui, icons::PLAY, label, files::go_on(of))]
        }
        FileState::Failed(_) => {
            let label = ui.say(Phrase::TryAgain);
            let again = step(ui, icons::ROTATE_CCW, label, files::go_on(of));
            let phrase = Phrase::CancelDeletes;
            let cancel = (!is_own).then(|| cancel_sign(ui, phrase, files::cancel(of)));
            cancel.into_iter().chain([again]).collect()
        }
        _ => Vec::new(),
    };
    (!items.is_empty()).then(|| ui.row(items).into())
}

/// Everything that can be done with a file, as rows of a menu.
pub(super) fn deeds(app: &App, of: AttachmentId) -> Items<'_> {
    let ui = &app.ui;
    let act = |icon, phrase, action| Deed::new(icon, phrase, Message::Files(action)).in_menu(ui);
    let Some(info) = app.files.info(of) else {
        return Vec::new();
    };
    let is_own = app
        .attachment(of)
        .is_some_and(|(_, author)| author == app.me);
    let is_film = app
        .attachment(of)
        .is_some_and(|(file, _)| films::is_film(file));
    // A film can stand still as well, and go on.
    let [pause, go_on, cancel] = if is_film {
        [
            (icons::PAUSE, Phrase::PauseDownload),
            (icons::DOWNLOAD, Phrase::GoOnDownload),
            (icons::X, Phrase::CancelDownload),
        ]
    } else {
        [
            (icons::PAUSE, Phrase::Pause),
            (icons::PLAY, Phrase::GoOn),
            (icons::X, Phrase::Cancel),
        ]
    };
    let tell = |(icon, phrase), message| Deed::new(icon, phrase, message).in_menu(ui);
    let files = match &info.state {
        FileState::Here { .. } => {
            let attachment = app.attachment(of);
            let is_picture =
                attachment.is_some_and(|(file, _)| matches!(file.media, Media::Image { .. }));
            let copy = || act(icons::COPY, Phrase::CopyPicture, Action::CopyPicture(of));
            let is_plugin = attachment.is_some_and(|(file, _)| is_plugin(Path::new(&file.name)));
            let (icon, phrase) = if is_plugin {
                (icons::PUZZLE, Phrase::AddPlugin)
            } else {
                (icons::EXTERNAL_LINK, Phrase::OpenFolder)
            };
            let mut items = vec![act(icon, phrase, Action::Open(of))];
            items.extend(is_picture.then(copy));
            items.extend([
                act(icons::FOLDER_OPEN, Phrase::ShowInFolder, Action::Reveal(of)),
                act(icons::SAVE, Phrase::SaveAs, Action::SaveAs(of)),
            ]);
            if app.files.is_kept(of) || !is_own {
                let remove = Action::Tell(lanlah_engine::Command::RemoveFile(of));
                let remove = Message::Files(remove);
                let remove = Deed::new(icons::TRASH_2, Phrase::RemoveFile, remove);
                items.push(remove.in_menu(ui));
            }
            items
        }
        FileState::Away => vec![act(icons::DOWNLOAD, Phrase::Download, Action::Fetch(of))],
        FileState::Arriving(_) | FileState::Waiting(_) => vec![
            tell(pause, files::pause(of)),
            tell(cancel, files::cancel(of)),
        ],
        FileState::Paused(_) => vec![
            tell(go_on, files::go_on(of)),
            tell(cancel, files::cancel(of)),
        ],
        FileState::Missed | FileState::Refused => {
            let ask = files::ask_for(of);
            vec![Deed::new(icons::MESSAGE_CIRCLE, Phrase::AskAgain, ask).in_menu(ui)]
        }
        FileState::Failed(_) => {
            let again = tell((icons::ROTATE_CCW, Phrase::TryAgain), files::go_on(of));
            let cancel = (!is_own).then(|| tell(cancel, files::cancel(of)));
            [again].into_iter().chain(cancel).collect()
        }
        FileState::Asked => Vec::new(),
    };
    let mut items = if is_film {
        film::deeds(app, of)
    } else {
        Vec::new()
    };
    items.extend(files);
    let media = app.attachment(of).map(|(file, _)| &file.media);
    let is_secret = matches!(
        info.state,
        FileState::Missed | FileState::Asked | FileState::Refused
    );
    if matches!(media, Some(Media::Folder { .. })) && !is_secret {
        let look = Deed::new(icons::LIST, Phrase::LookInside, look(of));
        items.push(look.in_menu(ui));
    }
    let is_picture = matches!(media, Some(Media::Image { .. }));
    let phrase = if app.shows_details(of, is_picture) {
        Phrase::HideDetails
    } else {
        Phrase::Details
    };
    items.push(act(icons::INFO, phrase, Action::Details(of)));
    items
}

// --- What is about to be sent -----------------------------------------------------------

/// Files above the text that is being written.
pub(super) fn drafts<'a>(app: &'a App, chat: &'a Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    if chat.files.is_empty() && chat.outgoing.is_empty() {
        return None;
    }
    let mut content = Pile::new().width(Fill).align_x(ui.start());
    for message in &chat.outgoing {
        let waits = Line::new(ui.say(Phrase::WaitsForFiles))
            .size(size::SMALL)
            .color(ui.colors.muted);
        let files = message.files.iter();
        let files = files.map(|file| draft(app, chat, file)).collect();
        let waits = container(waits.fill(ui.start())).padding(iced::Padding::ZERO.top(4.0));
        let message_with_files = Column::new()
            .push(Flow::new(ui, files, Size::new(26.0, 12.0)))
            .push(waits)
            .push(Space::new().height(12.0))
            .align_x(ui.start());
        content = content.push(named(message.number, message_with_files));
    }
    if !chat.files.is_empty() {
        let files = chat.files.iter();
        let files = files.map(|file| draft(app, chat, file)).collect();
        let files = Flow::new(ui, files, Size::new(26.0, 12.0));
        content = content.push(named("files", files));
        if let Some(text) = reach(app, chat) {
            let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
            let text = container(text).padding(iced::Padding::ZERO.top(6.0));
            content = content.push(named("reach", text));
        }
    }
    let content = container(content).padding(ui.pad(14.0, 16.0, 0.0, 0.0));
    Some(content.into())
}

/// Who is going to get something that is only sent once.
fn reach(app: &App, chat: &Chat) -> Option<String> {
    let ui = &app.ui;
    let is_once = |file: &Attached| matches!(&file.draft, Draft::Ready(file, _) if file.is_once);
    if !chat.files.iter().any(is_once) {
        return None;
    }
    let members = chat.info.members.iter();
    let there = members.filter(|peer| **peer != app.me && app.connection_of(**peer).is_some());
    let names = there.map(|peer| app.name_in(chat.info.id, *peer));
    let names: Vec<String> = names.collect();
    if names.is_empty() {
        let phrase = match chat.info.kind {
            Kind::Direct(peer) => i18n::tell(ui.lang, Phrase::OnceAwayDirect, &app.name(peer), ""),
            Kind::Group { .. } => ui.say(Phrase::OnceAway).to_owned(),
        };
        return Some(phrase);
    }
    let names = i18n::list(ui.lang, &names);
    let text = ui.say(Phrase::OnceFor).replace("{a}", &names);
    Some(i18n::in_order(ui.lang, &text))
}

fn draft<'a>(app: &'a App, chat: &Chat, file: &'a Attached) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (name, media) = match &file.draft {
        Draft::Ready(ready, _) => (ready.name.as_str(), Some(&ready.media)),
        _ => (file.name.as_str(), None),
    };
    let (about, footing) = match &file.draft {
        Draft::Ready(ready, _) => (amount(ui, ready), Footing::Firm),
        Draft::Packing(way) if way.total > 0 => {
            let share = way.done as f32 / way.total as f32;
            (
                i18n::isolate(&format!("{:.0} %", share * 100.0)),
                Footing::Partly(share),
            )
        }
        _ => ("…".to_owned(), Footing::Partly(0.0)),
    };
    let name = Line::new(i18n::embed(name)).font(NAME).middle();
    let about = Line::new(about).size(size::TINY).color(colors.muted);
    let take_back = Message::Files(Action::TakeBack(chat.info.id, file.number));
    let take_back = icon_button(ui, icons::X, SMALL).on_press(take_back);
    let nothing = AttachmentId {
        message: OpId::from_bytes([0; 16]),
        position: 0,
    };
    let shown = match &file.draft {
        Draft::Ready(ready, path) => {
            let time = Timestamp::default();
            files::shown(nothing, ready, path.clone(), app.me, time)
        }
        _ => None,
    };
    // Whoever has copied something wants to see whether it is the right one.
    let mark = shown.map_or_else(
        || icon(&file.name, media).view(17.0, colors.muted).into(),
        |shown| picture::small(app, &shown, 44.0),
    );
    let name = ui.row([mark, name.into()]).spacing(8.0);
    let take_back = tip(ui, take_back, ui.say(Phrase::Remove), Side::Top);
    let cut = file.film.is_some().then(|| {
        let again = cutting::Action::Again(chat.info.id, file.number);
        let cut = icon_button(ui, icons::SCISSORS, SMALL).on_press(Message::Cut(again));
        tip(ui, cut, ui.say(Phrase::CutFilm), Side::Top)
    });
    let signs = ui.row(cut.into_iter().chain([take_back]));
    let rest = ui.row([about.into(), signs.into()]).spacing(6.0);
    let row = Pair::new(ui, name, rest, 10.0);
    // The scissors should not take their room from the name.
    let room = DRAFT + if file.film.is_some() { SMALL } else { 0.0 };
    let row = container(row).max_width(room);
    let track = Track::new(ui, row, footing, false).within(room);
    named(file.number, track)
}

/// Says that whatever is held above the window can be let go. It stands where it would go.
pub(super) fn target<'a>(app: &App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = app.conversation_name(&chat.info);
    let text = i18n::tell(ui.lang, Phrase::LetGo, &name, "");
    let text = Line::new(text)
        .size(size::TITLE)
        .font(DISPLAY)
        .color(ui.colors.line);
    container(text.fill(ui.start()))
        .width(Fill)
        .height(Fill)
        .align_y(Center)
        .style(filled(ui.colors.sheet))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_has_a_picture() {
        let is_same = |a: Icon, b: Icon| format!("{a:?}") == format!("{b:?}");
        assert!(is_same(icon("a.tar.GZ", None), icons::FILE_ARCHIVE));
        assert!(is_same(icon("no ending", None), icons::FILE));
        assert!(is_same(icon(".png", None), icons::FILE_IMAGE));
        let folder = Media::Folder { files: 2 };
        assert!(is_same(icon("x.zip", Some(&folder)), icons::FOLDER));
    }
}
