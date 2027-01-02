//! The open conversation: what was said and what comes next.

use std::collections::HashMap;

use iced::widget::{Column, Space, Stack, container};
use iced::{Bottom, Center, Color, Fill, Padding, Top};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::order::{GroupKind, Right, Rights, Until};
use lanlah_engine::{Content, Exception, Forgotten, Keep, Kind, Progress, Reason};
use lanlah_plugins::{Resident, manifest};

use super::{
    INDENT, conversation_letter, details, field, file, is_tight, news_below, origin, post, show,
    sidebar, text, voice,
};
use crate::app::chat::{Chat, Post, Preview, Purpose, Row, gist};
use crate::app::{App, EmojiFor, FieldName, Menu, Message, Talk, files, keeping, plugins, rights};
use crate::ui::block::Block;
use crate::ui::controls::{Side, decision, icon_button, tip};
use crate::ui::desk::Desk;
use crate::ui::field::{Choosing, Enter, Frame};
use crate::ui::floating::Place;
use crate::ui::fold::{Fold, named};
use crate::ui::format::Format;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list::{self, Key, List};
use crate::ui::note::Note;
use crate::ui::opening::{Emerge, Way};
use crate::ui::pile::Pile;
use crate::ui::switchboard::{BUTTON, EDGE, FOOT, Socket};
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::turn::Turn;
use crate::ui::wire::{THIN, WIDTH};
use crate::ui::{Element, Ui, filled, gap, icons};

/// The row above everything ever said.
const BEGINNING: Key = Key::MAX - 1;
/// The page with what a long message is going to look like.
const RESULT: Key = Key::MAX - 2;
/// Lines the field grows to before it scrolls.
const LINES: u16 = 9;
/// Size of the block that sends.
const SEND: (f32, f32) = (BUTTON, 56.0);
/// Height of what is below the line.
const BELOW: f32 = FOOT - WIDTH / 2.0;
/// Size of a control above the text.
const CONTROL: f32 = 32.0;
/// Height of a command above the text.
const COMMAND: f32 = 38.0;
/// What sends a text with many lines.
const SEND_KEYS: &str = if cfg!(target_os = "macos") {
    "⌘↩"
} else {
    "Ctrl+Enter"
};
/// What takes all the room there is.
const ENLARGE_KEYS: &str = if cfg!(target_os = "macos") {
    "⇧⌘E"
} else {
    "Ctrl+Shift+E"
};

/// What lies next to the list.
pub(super) fn page<'a>(app: &'a App, chat: &'a Chat, socket: Socket) -> Element<'a, Message> {
    let activity = activity(app, chat, &socket);
    let standing = Column::new()
        .push(Fold::new(voice::stage(app, chat, socket.clone())))
        .push(Fold::new(show::screens(app, chat, socket)).hanging())
        .push(timeline(app, chat))
        .push(footer(app, chat))
        .width(Fill)
        .height(Fill);
    Column::new()
        .push(Emerge::new(Way::Stands, standing))
        .push(Emerge::new(Way::Hangs, activity))
        .width(Fill)
        .height(Fill)
        .into()
}

/// The same with the name above it, where there is no room for the list.
pub(super) fn with_title<'a>(app: &'a App, chat: &'a Chat, socket: Socket) -> Element<'a, Message> {
    let title = sidebar::head(app, chat, true);
    let content = if app.shows_details {
        let details = details::view(app, chat);
        let scope = list::key(chat.info.id.as_bytes());
        let page = container(details).padding(app.ui.pad(12.0, 0.0, 12.0, 10.0));
        // It ends above the line, instead of going on below it.
        let list = List::page(&app.ui, scope, page);
        let page = container(list).padding(Padding::ZERO.bottom(FOOT));
        Emerge::new(Way::Stands, page).into()
    } else {
        page(app, chat, socket)
    };
    Column::new()
        .push(Emerge::new(Way::Stands, title))
        .push(content)
        .width(Fill)
        .height(Fill)
        .into()
}

// --- What was said ------------------------------------------------------------

fn timeline<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let readers = readers(app, chat);
    let mut rows: Vec<(Key, Element<'a, Message>)> = Vec::new();
    // For every row, the post it shows.
    let mut shown: Vec<Option<usize>> = Vec::new();
    if chat.is_loaded && !chat.has_older {
        rows.push((BEGINNING, beginning(app, chat)));
        shown.push(None);
    }
    let now = ui.now();
    for (key, row) in chat.rows(app.me) {
        let (element, post) = match row {
            Row::Day(index) => {
                let day = i18n::day(ui.lang, &chat.posts[index].at, &now);
                (marker(app, day, false), None)
            }
            Row::New => (marker(app, news(app, chat, &now), true), None),
            Row::Post { index, is_head } => {
                let place = post::Place { is_head };
                let readers = readers.get(&index).map_or(&[][..], Vec::as_slice);
                let element = post::view(app, &chat.posts[index], place, readers);
                (element, Some(index))
            }
        };
        rows.push((key, element));
        shown.push(post);
    }

    let held = match &app.menu {
        Some((Menu::Message(id) | Menu::Emoji(EmojiFor::Reaction(id)), _)) => {
            Some(crate::app::chat::key(*id))
        }
        _ => None,
    };
    let menus = shown.clone();
    let post_at = |row: Option<&Option<usize>>| -> Option<&'a Post> {
        chat.posts
            .get((*row?)?)
            .filter(|post| post.text().is_some())
    };
    let (serial, target) = chat.steer;
    let unfolded = app.files.unfolded;
    let list = List::new(ui, rows)
        .history(!chat.has_newer)
        .scope(list::key(chat.info.id.as_bytes()))
        .margin(14.0)
        .go(serial, target)
        .steady(unfolded.0, unfolded.1)
        .hold(held)
        .toolbar(move |row| post::toolbar(app, chat, chat.posts.get((*shown.get(row)?)?)?))
        .on_menu(move |row, at| {
            let post = post_at(menus.get(row))?;
            Some(Message::OpenMenu(
                Menu::Message(post.entry.id),
                Place::At(at),
            ))
        })
        .on_sight(|sight| Message::Talk(Talk::See(sight)));
    let place = app.place_in_list(chat);
    let list = Turn::new(ui, list, chat.info.id, place).arriving();

    let mut layers = vec![list.into()];
    if is_target(app, chat) {
        let veil = container(Space::new().width(Fill).height(Fill));
        layers.push(veil.style(filled(ui.colors.veil)).into());
    }
    Stack::with_children(layers).width(Fill).height(Fill).into()
}

/// Whether something is held above the window that can be sent here.
fn is_target(app: &App, chat: &Chat) -> bool {
    let can_send = chat.info.joined && app.can_send_files(chat.info.id);
    app.files.is_hovered && app.is_talking() && can_send
}

/// For every post, who has read up to there and no further.
fn readers(app: &App, chat: &Chat) -> HashMap<usize, Vec<PeerId>> {
    let mut readers: HashMap<usize, Vec<PeerId>> = HashMap::new();
    let mut seen: Vec<_> = chat
        .seen
        .iter()
        .map(|(peer, time)| (*time, *peer))
        .collect();
    seen.sort_unstable();
    for (time, peer) in seen {
        let after = chat.posts.partition_point(|post| post.entry.place <= time);
        let is_member = chat.info.members.contains(&peer) && peer != app.me;
        let Some(index) = after.checked_sub(1).filter(|_| is_member) else {
            continue;
        };
        // It is no news that people have read what they wrote.
        let post = &chat.posts[index];
        let is_event = matches!(post.entry.content, Content::Event(_) | Content::Proposal(_));
        if post.entry.author != peer && !is_event && !app.is_blocked(peer) {
            readers.entry(index).or_default().push(peer);
        }
    }
    readers
}

/// How much is new, and since when.
fn news(app: &App, chat: &Chat, now: &ZonedDateTime) -> String {
    let ui = &app.ui;
    let count = chat.news(app.me);
    let what = if count > 0 {
        Counted::NewMessages.say(ui.lang, count as usize)
    } else {
        ui.say(Phrase::NewThings).to_owned()
    };
    // Whoever has just been brought into a group has not left off anywhere.
    let since = chat.unread_since().filter(|since| since.as_millis() > 0);
    let Some(since) = since.and_then(|since| chat.time_of(since, ui.time.now())) else {
        return what;
    };
    let since = i18n::moment(ui.lang, ui.clock, &since, now);
    i18n::tell(ui.lang, Phrase::NewSince, &what, &since)
}

/// Says that a new day begins, or that everything below is new.
fn marker(app: &App, label: String, is_new: bool) -> Element<'_, Message> {
    let ui = &app.ui;
    let color = if is_new {
        ui.colors.line
    } else {
        ui.colors.muted
    };
    let label = Line::new(label)
        .size(25.0)
        .font(DISPLAY)
        .color(color)
        .fill(ui.start());
    container(label)
        .padding(ui.pad(26.0, EDGE, 0.0, INDENT))
        .into()
}

fn beginning<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.conversation_name(&chat.info);
    let phrase = match chat.info.kind {
        Kind::Direct(_) => Phrase::BeginningDirect,
        Kind::Group { .. } => Phrase::BeginningGroup,
    };
    // Whoever looks for something older finds out why it is not there.
    let text = match chat.info.forgotten {
        None => i18n::tell(ui.lang, phrase, &name, ""),
        Some(Forgotten::Old(keep @ Keep::Days(_))) => {
            let time = keeping::keep(ui.lang, keep);
            i18n::tell(ui.lang, Phrase::ForgottenAfter, &time, "")
        }
        Some(Forgotten::Cleared) => ui.say(Phrase::ForgottenCleared).to_owned(),
        Some(_) => ui.say(Phrase::Forgotten).to_owned(),
    };
    let letter = match &chat.info.kind {
        Kind::Direct(peer) => super::standing(app, None, *peer, 112.0),
        Kind::Group { .. } => conversation_letter(app, &chat.info, 96.0),
    };
    let mut content = Column::new()
        .push(letter.hug())
        .push(Space::new().height(18.0))
        .push(ui.paragraph(text, size::BODY, colors.muted))
        .align_x(ui.start());
    if !chat.posts.iter().any(|post| post.text().is_some()) {
        content = content.push(ui.paragraph(ui.say(Phrase::EmptyChat), size::BODY, colors.muted));
    }
    container(content)
        .padding(ui.pad(34.0, EDGE, 8.0, INDENT))
        .into()
}

/// Whether the newest message is somewhere below.
fn leads_down(chat: &Chat) -> bool {
    let is_somewhere = chat.is_loaded && chat.preview.is_none() && chat.sight.is_some();
    is_somewhere && (chat.has_newer || !chat.sees_end())
}

/// How much room the way to the newest message takes at the end of the line.
pub(super) fn room_for_way_down(app: &App) -> f32 {
    let is_there = app.is_talking() && app.current().is_some_and(leads_down);
    if is_there { 170.0 } else { 0.0 }
}

/// Leads back to the newest message, unless it is in sight. It hangs below the end of the line,
/// where it covers nothing.
fn way_down<'a>(app: &'a App, chat: &Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    if !leads_down(chat) {
        return None;
    }
    // Until the user has reached the end, everything since they left off counts.
    let missed = if chat.info.unread > 0 {
        chat.missed.max(chat.news(app.me))
    } else {
        chat.missed
    };
    let has_news = missed > 0;
    let label = if has_news {
        Counted::NewMessages.say(ui.lang, missed as usize)
    } else {
        ui.say(Phrase::JumpToLatest).to_owned()
    };
    let content = ui
        .row([
            Line::new(label).size(size::SMALL).font(MEDIUM).into(),
            icons::ARROW_DOWN.inherit(15.0).into(),
        ])
        .spacing(7.0);
    let look = Look {
        text: Some(if has_news { colors.line } else { colors.ink }),
        ..Look::row(colors)
    };
    let tile = Tile::new(content, look)
        .height(BELOW)
        .padding([0.0, 12.0])
        .centered()
        .on_press(Message::Talk(Talk::GoToNewest));
    Some(Note::hanging(tile).into())
}

// --- What comes next ----------------------------------------------------------

/// Stands on the lower part of the line.
fn footer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let blocked = match chat.info.kind {
        Kind::Direct(peer) => Some(peer).filter(|peer| app.is_blocked(*peer)),
        Kind::Group { .. } => None,
    };
    let content: Element<'a, Message> = if let Some(peer) = blocked {
        let text = Line::new(ui.say(Phrase::YouBlocked)).color(colors.muted);
        let unblock = decision(
            ui,
            None,
            ui.say(Phrase::Unblock),
            false,
            Some(Message::Unblock(peer)),
        );
        ui.row([text.into(), unblock.into()])
            .spacing(18.0)
            .height(SEND.1)
            .into()
    } else if chat.info.joined && !app.may(chat.info.id, app.me, Right::Write) {
        silence(app, chat)
    } else if chat.info.joined {
        // What is being written stays where it is below that.
        let mut layers = vec![composer(app, chat)];
        layers.extend(is_target(app, chat).then(|| file::target(app, chat)));
        Stack::with_children(layers).width(Fill).into()
    } else {
        let text = Line::new(ui.say(Phrase::NotMember))
            .color(colors.muted)
            .fill(ui.start());
        container(text).center_y(SEND.1).into()
    };
    let content = container(content).width(Fill).align_x(ui.start());
    // The line is drawn over the last pixels of what stands on it.
    content.padding(ui.pad(0.0, EDGE, 0.0, INDENT)).into()
}

/// Says why the user cannot write here, and lets them ask for it.
fn silence<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let id = chat.info.id;
    let charter = app.charter(id);
    let verdict = charter.map(|(charter, moment)| charter.verdict(app.me, Right::Write, moment));
    let text = match verdict.map(|verdict| verdict.reason) {
        Some(Reason::Exception(Exception {
            until: Until::Time(end),
            ..
        })) => {
            let end = i18n::moment(ui.lang, ui.clock, &i18n::local(end), &ui.now());
            ui.say(Phrase::MayNotWriteUntil).replace("{a}", &end)
        }
        Some(Reason::Exception(_)) => ui.say(Phrase::MayNotWrite).to_owned(),
        _ => ui.say(Phrase::OnlySomeWrite).to_owned(),
    };
    let text = Line::new(text).color(ui.colors.muted);
    // Whoever reads the news does not have to say anything about them.
    let is_news = charter.is_some_and(|(charter, _)| charter.kind == GroupKind::News);
    let wish = app.own_wish(id);
    let ask = (!is_news).then(|| {
        let (phrase, wants) = if wish.has(Right::Write) {
            (Phrase::HandDown, Rights::NONE)
        } else {
            (Phrase::HandToWrite, Rights::from(Right::Write))
        };
        let raise = Message::Rights(rights::Action::Raise(id, wants));
        decision(ui, Some(icons::HAND), ui.say(phrase), false, Some(raise)).into()
    });
    ui.row([text.into()].into_iter().chain(ask))
        .spacing(18.0)
        .height(SEND.1)
        .into()
}

/// Says how many people raise a hand, if the user can do something about it.
fn hands<'a>(app: &App, chat: &Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let id = chat.info.id;
    let count = app.hands(id).len();
    if count == 0 {
        return None;
    }
    let label = Line::new(Counted::Hands.say(ui.lang, count));
    let label = label.size(size::SMALL).font(MEDIUM);
    let content = ui.row([icons::HAND.inherit(15.0).into(), label.into()]);
    let look = Look {
        text: Some(ui.colors.line),
        ..Look::row(&ui.colors)
    };
    let tile = Tile::new(content.spacing(7.0), look)
        .height(BELOW)
        .padding([0.0, 12.0])
        .centered()
        .on_press_at(move |area| Message::OpenMenu(Menu::Hands(id), Place::Beside(area)));
    Some(Note::hanging(tile).into())
}

/// How much of what the user has missed is here, and who hands it over.
fn progress(app: &App, progress: &Progress) -> String {
    let ui = &app.ui;
    let (done, total) = (i18n::number(progress.done), i18n::number(progress.total));
    let count = i18n::tell(ui.lang, Phrase::CatchingUp, &done, &total);
    let names = origin::names(app, app.open, progress);
    if names.is_empty() {
        return count;
    }
    let names = i18n::everybody(ui.lang, &names);
    let from = ui.say(Phrase::CatchingUpFrom).replace("{a}", &names);
    format!("{count}{} {from}", ui.lang.comma())
}

/// Who is writing, or why nobody answers, and the way back to the newest message. Below the
/// line.
fn activity<'a>(app: &'a App, chat: &Chat, socket: &Socket) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_gone = match chat.info.kind {
        Kind::Direct(peer) => !app.is_blocked(peer) && app.availability_of(peer).is_none(),
        Kind::Group { .. } => false,
    };
    // What has just happened stands here for a moment.
    let has_news = news_below(app).is_some();
    let writers = chat.writers();
    let name = |position: usize| app.name_in(chat.info.id, writers[position]);
    let wait = wait(app, chat).filter(|_| chat.is_armed);
    let text = match writers.len() {
        _ if has_news => String::new(),
        _ if let Some(wait) = &wait => {
            let left = i18n::seconds(ui.lang, wait.seconds);
            i18n::tell(ui.lang, Phrase::SendsSoon, &left, "")
        }
        _ if chat.catching_up.is_some() => {
            let text = chat.catching_up.as_ref();
            text.map_or_else(String::new, |known| progress(app, known))
        }
        1 => i18n::tell(ui.lang, Phrase::IsWriting, &name(0), ""),
        2 => i18n::tell(ui.lang, Phrase::TwoWriting, &name(0), &name(1)),
        3.. => ui.say(Phrase::ManyWriting).to_owned(),
        0 if is_gone => ui.say(Phrase::WillBeDelivered).to_owned(),
        0 => app
            .own_pause(chat.info.id)
            .map_or_else(String::new, |pause| {
                let pause = i18n::seconds(ui.lang, pause);
                i18n::tell(ui.lang, Phrase::SlowModeOf, &pause, "")
            }),
    };
    let color = if chat.catching_up.is_some() || wait.is_some() {
        ui.colors.ink
    } else {
        ui.colors.muted
    };
    let line = Line::new(text)
        .size(size::TINY + 0.5)
        .color(color)
        .fill(ui.start());
    let line: Element<'a, Message> = if chat.catching_up.is_some() {
        let menu = Menu::Givers(chat.info.id);
        let open = move |area| Message::OpenMenu(menu.clone(), Place::Beside(area));
        let line = Tile::new(line, Look::word(&ui.colors)).on_press_at(open);
        tip(ui, line, ui.say(Phrase::GiversTitle), Side::Top)
    } else {
        line.into()
    };
    let hands = hands(app, chat).filter(|_| !has_news);
    let start = if hands.is_some() { 6.0 } else { INDENT };
    let hands = hands.unwrap_or_else(|| Space::new().into());
    let hands = container(hands).padding(ui.pad(0.0, 0.0, 0.0, INDENT - 12.0));
    let line = container(line).align_x(ui.start()).width(Fill);
    let line = line.padding(ui.pad(8.0, 12.0, 0.0, start));
    let line = if is_gone {
        // It says what becomes of messages now, so it comes and goes with the gap.
        container(Note::hanging(line).about_gap(socket.clone())).width(Fill)
    } else {
        line
    };
    let way_down = way_down(app, chat).unwrap_or_else(|| Space::new().into());
    // Each of them has its own place, also while it is not there.
    let first = if start < INDENT {
        hands.into()
    } else {
        Element::from(Space::new())
    };
    let row = ui.row([first, line.into(), way_down]).align_y(Top);
    container(row)
        .width(Fill)
        .height(BELOW)
        .padding(ui.pad(0.0, EDGE - 12.0, 0.0, 0.0))
        .into()
}

fn composer<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = app.conversation_name(&chat.info);
    let id = chat.info.id;
    let is_large = chat.preview.is_some();
    // Whoever writes something long needs many lines.
    let enter = if app.settings.chat.enter_sends && !is_large {
        Enter::SubmitsAndShiftBreaks
    } else {
        Enter::Breaks
    };
    let input = field(app, FieldName::Composer).map(|field| {
        let mut field = field
            .placeholder(format!(
                "{} {}",
                ui.say(Phrase::WriteTo),
                i18n::embed(&name)
            ))
            .lines(enter, LINES)
            .markup(&ui.colors, ui.say(Phrase::Column))
            .on_move(Message::Moved)
            .on_paste(move || files::pasted(id).map(Message::Files))
            .framed(Frame {
                padding: [17.0, 0.0].into(),
                resting: None,
                focused: None,
            });
        let marked = app.plugins.marked;
        if !app.offered_commands().is_empty() {
            field = field.on_choose(move |choosing| {
                Message::Plugins(match choosing {
                    Choosing::Above => plugins::Action::Mark(-1),
                    Choosing::Below => plugins::Action::Mark(1),
                    Choosing::Take => plugins::Action::Take(marked, false),
                    Choosing::Submit => plugins::Action::Take(marked, true),
                    Choosing::Leave => plugins::Action::Forget,
                })
            });
        }
        if is_large {
            field = field.on_escape(Message::Talk(Talk::Enlarge(false)));
        } else {
            field = field.on_up(Message::Talk(Talk::CorrectLatest));
            if chat.purpose != Purpose::Say {
                field = field.on_escape(Message::Talk(Talk::JustSay));
            }
        }
        Element::from(field)
    });
    let has_controls = app.settings.chat.controls;
    let preview = chat.preview.as_ref();
    Desk::new(
        input.unwrap_or_else(gap),
        buttons(app, chat, is_large),
        ui.rtl(),
        &ui.colors,
    )
    .key(list::key(id.as_bytes()))
    .note(notes(app, chat))
    .controls(controls(app, chat, has_controls || is_large), has_controls)
    .large(preview.map(|preview| result(ui, preview)), BELOW)
    .into()
}

/// What stands next to the text: formatting, emoji, and what sends it.
fn buttons<'a>(app: &'a App, chat: &'a Chat, is_large: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let has_controls = app.settings.chat.controls;
    let is_correcting = matches!(chat.purpose, Purpose::Correct(_));
    let has_something = !chat.draft.is_blank() || !chat.files.is_empty();
    let is_picking = matches!(app.menu, Some((Menu::Emoji(EmojiFor::Writing), _)));
    let formatting = icon_button(ui, icons::A_LARGE_SMALL, 40.0)
        .selected(has_controls)
        .on_press(Message::Talk(Talk::Controls(!has_controls)));
    let formatting = tip(ui, formatting, ui.say(Phrase::Formatting), Side::Top);
    let emoji = icon_button(ui, icons::SMILE, 40.0)
        .selected(is_picking)
        .on_press_at(|area| Message::OpenMenu(Menu::Emoji(EmojiFor::Writing), Place::Beside(area)));
    let emoji = tip(ui, emoji, ui.say(Phrase::Emoji), Side::Top);
    let is_attaching = matches!(app.menu, Some((Menu::Attach, _)));
    let attach = icon_button(ui, icons::PAPERCLIP, 40.0)
        .selected(is_attaching)
        .on_press_at(|area| Message::OpenMenu(Menu::Attach, Place::Beside(area)));
    let attach = tip(ui, attach, ui.say(Phrase::Attach), Side::Top);
    // What has been sent already keeps its files.
    let can_attach = !is_correcting && app.can_send_files(chat.info.id);
    let attach = can_attach.then_some(attach);
    let arrow = if ui.rtl() {
        icons::ARROW_LEFT
    } else {
        icons::ARROW_RIGHT
    };
    let icon = if is_correcting { icons::CHECK } else { arrow };
    let wait = wait(app, chat).filter(|_| !is_correcting);
    let send = Message::Talk(Talk::Send);
    let (send, label) = if let Some(wait) = wait {
        // The seconds stand where the arrow is otherwise. While they pass, the button grows out of
        // the line, and when all of it is there, it can be pressed.
        let left = Line::new(countdown(wait.seconds)).size(17.0).font(NAME);
        let (message, phrase) = if chat.is_armed {
            (Some(Message::Talk(Talk::Hold)), Phrase::HoldBack)
        } else if has_something {
            (Some(send), Phrase::SendWhenOver)
        } else {
            (None, Phrase::SlowMode)
        };
        let block = Block::new(ui, left, message).grown(wait.passed);
        (block, ui.say(phrase).to_owned())
    } else {
        let send = (is_correcting || has_something).then_some(send);
        let label = if is_large || !app.settings.chat.enter_sends {
            with_keys(ui.say(Phrase::Send), Some(SEND_KEYS))
        } else {
            ui.say(Phrase::Send).to_owned()
        };
        (Block::new(ui, icon.inherit(23.0), send), label)
    };
    let send = send.sized(SEND.0, SEND.1);
    // While the text is large, the controls are there anyway.
    let formatting = (!is_large).then_some(formatting);
    let small = formatting.into_iter().chain(attach).chain([emoji]);
    let small = small.map(|button| container(button).padding([8.0, 0.0]).into());
    ui.row(small.chain([tip(ui, send, label, Side::Top)]))
        .spacing(8.0)
        .align_y(Bottom)
        .into()
}

/// Everything Markdown can do, as far as it can be pressed.
fn controls<'a>(app: &'a App, chat: &'a Chat, is_shown: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_large = chat.preview.is_some();
    let current = if is_shown {
        chat.draft.formats()
    } else {
        Vec::new()
    };
    let control = |icon: Icon, phrase, format: Format| {
        let message = Message::Talk(Talk::Format(format));
        let tile = control(ui, icon, current.contains(&format)).on_press(message);
        let label = with_keys(ui.say(phrase), format.keys());
        stands(
            ui,
            tip(ui, tile, label, Side::Top),
            current.contains(&format),
        )
    };
    let sided = |ltr, rtl| if ui.rtl() { rtl } else { ltr };
    let bullets = sided(icons::LIST, icons::LIST_RTL);
    let numbers = sided(icons::LIST_ORDERED, icons::LIST_ORDERED_RTL);
    let tasks = sided(icons::LIST_TODO, icons::LIST_TODO_RTL);
    let table = control_menu(ui, icons::TABLE, Phrase::Table, Menu::Table);
    let styles = vec![
        control(icons::BOLD, Phrase::Bold, Format::Bold),
        control(icons::ITALIC, Phrase::Italic, Format::Italic),
        control(icons::STRIKETHROUGH, Phrase::Struck, Format::Struck),
        control(icons::LINK, Phrase::LinkTo, Format::Link),
    ];
    let lines = vec![
        control(icons::HEADING, Phrase::Title, Format::Heading),
        control(bullets, Phrase::Bullets, Format::Bullets),
        control(numbers, Phrase::Numbers, Format::Numbers),
        control(tasks, Phrase::Tasks, Format::Tasks),
    ];
    let blocks = vec![
        control(icons::QUOTE, Phrase::Quote, Format::Quote),
        control(icons::CODE, Phrase::Code, Format::Code),
        control(icons::SQUARE_CODE, Phrase::CodeBlock, Format::CodeBlock),
        table,
        control(icons::MINUS, Phrase::Rule, Format::Rule),
    ];
    let (icon, phrase) = if is_large {
        (icons::MINIMIZE_2, Phrase::LessRoom)
    } else {
        (icons::MAXIMIZE_2, Phrase::MoreRoom)
    };
    let enlarge = self::control(ui, icon, false).on_press(Message::Talk(Talk::Enlarge(!is_large)));
    let label = with_keys(ui.say(phrase), Some(ENLARGE_KEYS));
    let enlarge = stands(ui, tip(ui, enlarge, label, Side::Top), false);

    let group = |items: Vec<Element<'a, Message>>| ui.row(items).into();
    if is_tight(app) {
        // One below the other, so that nothing has to be left out.
        let first = ui
            .row([group(styles), group(lines), gap(), enlarge])
            .spacing(6.0);
        return Column::new()
            .push(first)
            .push(ui.row(blocks))
            .align_x(ui.start())
            .into();
    }
    ui.row([group(styles), group(lines), group(blocks), gap(), enlarge])
        .spacing(14.0)
        .into()
}

/// A small button above the text.
fn control<'a>(ui: &Ui, icon: Icon, is_on: bool) -> Tile<'a, Message> {
    let mut look = Look::ghost(&ui.colors);
    if is_on {
        look.text = Some(ui.colors.ink);
    }
    Tile::new(icon.inherit(17.0), look)
        .width(CONTROL)
        .height(CONTROL)
        .centered()
}

/// The same, but it opens a menu.
fn control_menu<'a>(ui: &Ui, icon: Icon, phrase: Phrase, menu: Menu) -> Element<'a, Message> {
    let tile = control(ui, icon, false)
        .on_press_at(move |area| Message::OpenMenu(menu.clone(), Place::Beside(area)));
    stands(ui, tip(ui, tile, ui.say(phrase), Side::Top), false)
}

/// Puts a control on a piece of the line while it is on.
fn stands<'a>(ui: &Ui, control: Element<'a, Message>, is_on: bool) -> Element<'a, Message> {
    let color = if is_on {
        ui.colors.line
    } else {
        Color::TRANSPARENT
    };
    let piece = container(Space::new().width(16.0).height(THIN)).style(filled(color));
    Column::new()
        .push(control)
        .push(piece)
        .align_x(Center)
        .into()
}

/// What something does, and the keys for it.
pub(super) fn with_keys(label: &str, keys: Option<&str>) -> String {
    match keys {
        Some(keys) => format!("{label}  {}", i18n::isolate(keys)),
        None => label.to_owned(),
    }
}

/// What the text is going to look like.
fn result<'a>(ui: &Ui, preview: &'a Preview) -> Element<'a, Message> {
    let caption = Line::new(ui.say(Phrase::Preview))
        .size(size::TINY)
        .color(ui.colors.muted)
        .fill(ui.start());
    let content = Column::new()
        .push(caption)
        .push(text::preview(ui, &preview.blocks))
        .spacing(10.0)
        .padding(ui.pad(18.0, 16.0, 14.0, 0.0));
    List::page(ui, RESULT, content)
        .go(preview.ends, list::Target::End)
        .into()
}

/// What has to be said above the text: what it is going to be, and what is sent along.
fn notes<'a>(app: &'a App, chat: &'a Chat) -> Element<'a, Message> {
    let commands = commands(app).map(|commands| named("commands", commands));
    let banner = banner(app, chat).map(|banner| named("banner", banner));
    let files = file::drafts(app, chat).map(|files| named("files", files));
    let notes = [commands, banner, files].into_iter().flatten();
    Pile::new().extend(notes).width(Fill).into()
}

/// What plugins can do with what the user is writing, as soon as it begins with a `/`.
fn commands(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let lang = ui.lang.code();
    let row = |resident: &Resident, command: &manifest::Command| {
        let name = Line::new(i18n::isolate(&format!("/{}", command.name)));
        let takes = command.takes.as_ref().map(|takes| {
            let takes = Line::new(takes.say(lang)).size(size::SMALL + 0.5);
            takes.color(ui.colors.muted).into()
        });
        let about = Line::new(command.about.say(lang)).size(size::SMALL + 0.5);
        let about = about.color(ui.colors.muted).fill(ui.start());
        let from = resident.manifest.name.say(lang);
        let from = Line::new(from).size(size::TINY).color(ui.colors.muted);
        let parts = [name.font(MEDIUM).into()].into_iter().chain(takes);
        ui.row(parts.chain([about.into(), from.into()]))
            .spacing(12.0)
    };
    if let Some((resident, command)) = app.begun_command() {
        // This one is chosen already. What stands behind it is still missing.
        let row = row(resident, command).height(COMMAND - 4.0);
        return Some(row.padding(ui.pad(6.0, 16.0, 0.0, 0.0)).into());
    }
    let offered = app.offered_commands();
    if offered.is_empty() {
        return None;
    }
    let rows = offered.into_iter().enumerate();
    let rows = rows.map(|(place, (resident, command))| {
        Tile::new(row(resident, command), Look::row(&ui.colors))
            .height(COMMAND)
            .padding([0.0, 12.0])
            .width(Fill)
            .selected(place == app.plugins.marked)
            .on_press(Message::Plugins(plugins::Action::Take(place, false)))
            .into()
    });
    let rows = Column::with_children(rows);
    Some(container(rows).padding(ui.pad(8.0, 16.0, 0.0, 0.0)).into())
}

/// Until the user may write the next message.
struct Wait {
    seconds: u32,
    /// How much of the pause is over, from 0 to 1.
    passed: f32,
}

fn wait(app: &App, chat: &Chat) -> Option<Wait> {
    let now = app.ui.time.now();
    let until = chat.info.waits_until.filter(|until| *until > now)?;
    let left = until.since(now).as_secs_f32();
    let pause = app.own_pause(chat.info.id).unwrap_or_default() as f32;
    Some(Wait {
        seconds: left.ceil() as u32,
        passed: 1.0 - left / pause.max(left),
    })
}

/// The same as on a clock, as short as possible.
fn countdown(seconds: u32) -> String {
    if seconds < 60 {
        i18n::number(seconds.into())
    } else {
        i18n::duration(seconds.into())
    }
}

/// Says what the text is going to be if it is not simply a new message.
fn banner<'a>(app: &'a App, chat: &'a Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let (icon, title, id) = match chat.purpose {
        Purpose::Say => return None,
        Purpose::Answer(id) => {
            let author = chat.post(id).map(|post| post.entry.author);
            let author = author.map(|author| app.name_in(chat.info.id, author));
            let author = i18n::embed(&author.unwrap_or_default());
            let icon = if ui.rtl() {
                icons::UNDO_2
            } else {
                icons::REPLY
            };
            (icon, format!("{} {author}", ui.say(Phrase::ReplyingTo)), id)
        }
        Purpose::Correct(id) => (icons::PENCIL, ui.say(Phrase::EditingMessage).to_owned(), id),
    };
    let excerpt = chat.post(id).map(|post| {
        let files = post.attachments().iter();
        let files: Vec<String> = files.map(|file| file.name.clone()).collect();
        gist(ui.lang, post.text().unwrap_or_default(), &files)
    });
    let cancel = icon_button(ui, icons::X, 32.0).on_press(Message::Talk(Talk::JustSay));
    let row = ui
        .row([
            icon.view(17.0, colors.line).into(),
            Line::new(title).size(size::SMALL + 0.5).font(MEDIUM).into(),
            Line::new(excerpt.unwrap_or_default())
                .size(size::SMALL + 0.5)
                .color(colors.muted)
                .fill(ui.start())
                .into(),
            tip(ui, cancel, ui.say(Phrase::Cancel), Side::Top),
        ])
        .spacing(10.0)
        .padding(ui.pad(6.0, 16.0, 0.0, 0.0));
    Some(row.into())
}
