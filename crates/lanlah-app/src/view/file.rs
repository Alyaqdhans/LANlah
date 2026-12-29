//! Files that were sent with a message, and those that are about to be.
//!
//! What is here stands on a line, like everybody who can be reached. While something is on
//! its way, its line shows how far it has come.

use std::path::Path;
use std::time::Duration;

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Center, Color, Fill, Size};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{OpId, PeerId};
use lanlah_engine::wire::op::{Attachment, Media, Timestamp};
use lanlah_engine::{Draft, FileInfo, FileState, Kind, Portion, Standing, Way};

use super::{Deed, picture, spread};
use crate::app::chat::{Chat, Post};
use crate::app::files::{self, Action, Attached};
use crate::app::plugins::is_plugin;
use crate::app::{App, Menu, Message, inside};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::flow::Flow;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::pair::Pair;
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::track::{Footing, Track};
use crate::ui::{Element, Ui, filled, icons};

/// Size of names.
const TITLE: f32 = 17.0;
/// Height of what can be done with a file.
const WORD: f32 = 28.0;
/// The widest file above the text that is being written.
const DRAFT: f32 = 280.0;
/// For how long a message is new.
const NEW: Duration = Duration::from_secs(10);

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
    let side = if author == app.me {
        ui.end()
    } else {
        ui.start()
    };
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
    let is_alone = pictures.len() == 1;
    let opened = pictures
        .iter()
        .filter(|(of, _)| app.shows_details(*of, true));
    let opened: Vec<_> = opened.copied().collect();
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
    let mut words: Vec<_> = words
        .map(|(of, file)| remarks(app, *of, file, author, side))
        .collect();
    if !away.is_empty() {
        let fetch = Message::Files(Action::FetchAll(away));
        words.push(word(ui, Phrase::Download, fetch));
    }
    let pictures = pictures.into_iter();
    let pictures: Vec<_> = pictures
        .filter_map(|(of, file)| picture::among_messages(app, of, file, is_alone, side))
        .collect();
    let mut content = Column::new().spacing(10.0).align_x(side);
    if !pictures.is_empty() {
        content = content.push(Flow::new(ui, pictures, Size::new(12.0, 12.0)));
    }
    // There is no room next to a picture, so it says once more which one it is.
    let opened = opened.into_iter().map(|(of, file)| {
        let name = Line::new(i18n::embed(&file.name)).font(MEDIUM).middle();
        let handle = spread::handle(app, of, small(ui, file), true);
        Column::new()
            .push(Pair::new(ui, name.size(size::SMALL), handle, 8.0))
            .push(spread::view(app, of, file, side))
            .align_x(side)
            .into()
    });
    let others = others.into_iter().map(|(of, file)| {
        let track = view(app, of, file, side);
        let mut content = Column::new().push(track).align_x(side);
        if !is_quiet(of) {
            content = content.push(remarks(app, of, file, author, side));
        }
        if app.shows_details(of, false) {
            content = content.push(spread::view(app, of, file, side));
        }
        content.into()
    });
    content.extend(words).extend(opened).extend(others).into()
}

/// How much something is, in small letters.
fn small(ui: &Ui, file: &Attachment) -> Line {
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

/// Something that was sent, on its line.
fn view<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    side: Horizontal,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let info = app.files.info(of);
    let state = info.map_or(&FileState::Away, |info| &info.state);
    let footing = footing(state);
    let is_there = footing != Footing::Nowhere;
    let (name_color, mark_color) = if is_there {
        (colors.ink, colors.muted)
    } else {
        (colors.muted, colors.faint)
    };
    let name = Line::new(i18n::embed(&file.name))
        .size(TITLE)
        .font(NAME)
        .color(name_color)
        .middle();
    let mark = icon(&file.name, Some(&file.media)).view(18.0, mark_color);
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
    Track::new(ui, title, footing, side == ui.end()).into()
}

/// What has to be said about something that was sent, and what can be done about it.
fn remarks<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    author: PeerId,
    side: Horizontal,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let info = app.files.info(of);
    let state = info.map_or(&FileState::Away, |info| &info.state);
    let mut content = Column::new().align_x(side);
    let picked = info.and_then(|info| info.picked);
    let (text, color) = about(app, of, file, state, picked, author);
    if !text.is_empty() {
        let text = ui.paragraph(text, size::SMALL, color);
        content = content.push(container(text).padding(iced::Padding::ZERO.top(5.0)));
    }
    if author == app.me
        && let Some(info) = info.filter(|_| file.is_once)
    {
        content = content.extend(audience(app, of, info, side));
    }
    let words = words(app, of, file, info, author);
    if !words.is_empty() {
        content = content.push(ui.row(words).spacing(20.0));
    }
    content.into()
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
        parts.push(from.replace("{a}", &i18n::embed(&app.name(author))));
    }
    i18n::in_order(ui.lang, &parts.join(" · "))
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
    state: &FileState,
    picked: Option<Portion>,
    author: PeerId,
) -> (String, Color) {
    let ui = &app.ui;
    let muted = ui.colors.muted;
    let is_own = author == app.me;
    let tell = |phrase| i18n::tell(ui.lang, phrase, &app.name(author), "");
    let text = match state {
        FileState::Here { .. } if picked.is_some() => {
            // Nobody should think that the rest is still to come.
            let size = picked.map_or(0, |picked| picked.size);
            format!("{} · {}", i18n::bytes(size), ui.say(Phrase::RestNotPicked))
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
    let text = format!("{} · {text}", portion(ui, file, picked));
    (i18n::in_order(ui.lang, &text), muted)
}

/// Who has got something of the user that is only sent once, who still can, and who asks.
fn audience<'a>(app: &'a App, of: AttachmentId, info: &FileInfo, side: Horizontal) -> Items<'a> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let names = |wanted: Standing| {
        let people = info.standings.iter();
        let people = people.filter(|(_, standing)| *standing == wanted);
        let names: Vec<String> = people.map(|(peer, _)| app.name(*peer)).collect();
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
        let text = i18n::tell(ui.lang, Phrase::AsksForIt, &app.name(*peer), "");
        let text = Line::new(text).size(size::SMALL).color(colors.ink);
        let words = [
            word(ui, Phrase::SendIt, files::give(of, *peer, true)),
            word(ui, Phrase::DoNotSendIt, files::give(of, *peer, false)),
        ];
        let row = ui.row([text.into()].into_iter().chain(words)).spacing(20.0);
        container(row).align_x(side).into()
    }));
    items
}

fn word<'a>(ui: &Ui, phrase: Phrase, message: Message) -> Element<'a, Message> {
    let text = Line::new(ui.say(phrase))
        .size(size::SMALL + 0.5)
        .font(MEDIUM);
    Tile::new(text, Look::word(&ui.colors))
        .height(WORD)
        .centered()
        .on_press(message)
        .into()
}

/// Looks into a folder.
const fn look(of: AttachmentId) -> Message {
    Message::Inside(inside::Action::Look(of))
}

/// What can be done about a file as long as it is not here, or not all of it.
fn words<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    info: Option<&FileInfo>,
    author: PeerId,
) -> Items<'a> {
    let ui = &app.ui;
    let is_own = author == app.me;
    let state = info.map_or(&FileState::Away, |info| &info.state);
    match state {
        FileState::Away if !is_own => {
            let fetch = Message::Files(Action::Fetch(of));
            let is_folder = matches!(file.media, Media::Folder { .. });
            let look = is_folder.then(|| word(ui, Phrase::LookInside, look(of)));
            let fetch = word(ui, Phrase::Download, fetch);
            [fetch].into_iter().chain(look).collect()
        }
        FileState::Here { .. } if info.is_some_and(|info| info.picked.is_some()) => {
            vec![word(ui, Phrase::PickMore, look(of))]
        }
        FileState::Missed => {
            let text = i18n::tell(ui.lang, Phrase::AskForIt, &app.name(author), "");
            let text = Line::new(text).size(size::SMALL + 0.5).font(MEDIUM);
            let ask = Tile::new(text, Look::word(&ui.colors))
                .height(WORD)
                .centered()
                .on_press(files::ask_for(of));
            vec![ask.into()]
        }
        FileState::Refused => vec![word(ui, Phrase::AskAgain, files::ask_for(of))],
        FileState::Waiting(_) => vec![word(ui, Phrase::Cancel, files::cancel(of))],
        FileState::Arriving(way) if way.done < way.total => vec![
            word(ui, Phrase::Pause, files::pause(of)),
            word(ui, Phrase::Cancel, files::cancel(of)),
        ],
        FileState::Paused(_) => vec![
            word(ui, Phrase::GoOn, files::go_on(of)),
            word(ui, Phrase::Cancel, files::cancel(of)),
        ],
        FileState::Failed(_) => vec![word(ui, Phrase::TryAgain, files::go_on(of))],
        _ => Vec::new(),
    }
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
    let mut items = match &info.state {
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
            Deed::new(icons::PAUSE, Phrase::Pause, files::pause(of)).in_menu(ui),
            Deed::new(icons::X, Phrase::Cancel, files::cancel(of)).in_menu(ui),
        ],
        FileState::Paused(_) => vec![
            Deed::new(icons::PLAY, Phrase::GoOn, files::go_on(of)).in_menu(ui),
            Deed::new(icons::X, Phrase::Cancel, files::cancel(of)).in_menu(ui),
        ],
        FileState::Missed | FileState::Refused => {
            let ask = files::ask_for(of);
            vec![Deed::new(icons::MESSAGE_CIRCLE, Phrase::AskAgain, ask).in_menu(ui)]
        }
        FileState::Failed(_) => {
            vec![Deed::new(icons::ROTATE_CCW, Phrase::TryAgain, files::go_on(of)).in_menu(ui)]
        }
        FileState::Asked => Vec::new(),
    };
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
    let mut content = Column::new().width(Fill).align_x(ui.start());
    for message in &chat.outgoing {
        let waits = Line::new(ui.say(Phrase::WaitsForFiles))
            .size(size::SMALL)
            .color(ui.colors.muted);
        let files = message.files.iter();
        let files = files.map(|file| draft(app, chat, file)).collect();
        content = content
            .push(Flow::new(ui, files, Size::new(26.0, 12.0)))
            .push(container(waits.fill(ui.start())).padding(iced::Padding::ZERO.top(4.0)))
            .push(Space::new().height(12.0));
    }
    if !chat.files.is_empty() {
        let files = chat.files.iter();
        let files = files.map(|file| draft(app, chat, file)).collect();
        content = content.push(Flow::new(ui, files, Size::new(26.0, 12.0)));
        if let Some(text) = reach(app, chat) {
            let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
            content = content.push(container(text).padding(iced::Padding::ZERO.top(6.0)));
        }
    }
    Some(content.padding(ui.pad(14.0, 16.0, 0.0, 0.0)).into())
}

/// Who is going to get something that is only sent once.
fn reach(app: &App, chat: &Chat) -> Option<String> {
    let ui = &app.ui;
    let is_once = |file: &Attached| matches!(&file.draft, Draft::Ready(file, _) if file.is_once);
    if !chat.files.iter().any(is_once) {
        return None;
    }
    let members = chat.info.members.iter();
    let there = members.filter(|peer| {
        **peer != app.me && app.people.get(peer).is_some_and(|p| p.connection.is_some())
    });
    let names: Vec<String> = there.map(|peer| app.name(*peer)).collect();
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
    let take_back = icon_button(ui, icons::X, 24.0).on_press(take_back);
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
    let rest = ui.row([about.into(), take_back]).spacing(6.0);
    let row = Pair::new(ui, name, rest, 10.0);
    let row = container(row).max_width(DRAFT);
    Track::new(ui, row, footing, false).within(DRAFT).into()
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
