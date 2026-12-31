//! What is in a folder that was sent.
//!
//! It is a list like that of any program for files. What is here stands on a line, like
//! everywhere else, and a press opens it. A press on anything else picks it.

use iced::widget::{Column, Space, container};
use iced::{Fill, Padding};
use lanlah_engine::wire::op::Attachment;

use super::file::{amount, icon};
use super::{Deed, field, nothing};
use crate::app::inside::{Action, Inside, Mark, Row};
use crate::app::{App, FieldName, Menu, Message};
use crate::ui::controls::{Side, button, lined, tip, word};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::line::Line;
use crate::ui::list::{Key, List};
use crate::ui::pair::Pair;
use crate::ui::rows::Rows;
use crate::ui::theme::{DISPLAY, MEDIUM, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::track::{Footing, Track, UNDER};
use crate::ui::{Element, Ui, gap, icons};

/// Width of the list, where the window has room for it.
const WIDTH: f32 = 600.0;
/// Room at the sides.
const SIDE: f32 = 28.0;
/// Height of a row.
const ROW: f32 = 34.0;
/// How far everything in a folder is moved to the side.
const STEP: f32 = 20.0;
/// Folders in each other that are told apart that way. Further ones would leave no room.
const DEEP: usize = 6;
/// What is there besides the list.
const REST: f32 = 268.0;
/// Room for a mark at the end of a row.
const MARK: f32 = 34.0;

fn act(action: Action) -> Message {
    Message::Inside(action)
}

/// A folder that the user looks into, as soon as there is anything to see.
pub(super) fn view<'a>(app: &'a App, inside: &'a Inside) -> Option<Element<'a, Message>> {
    if !inside.is_visible() {
        return None;
    }
    let ui = &app.ui;
    let colors = &ui.colors;
    let title = Line::new(i18n::embed(&inside.name_of_folder()))
        .size(size::LARGE)
        .font(DISPLAY)
        .middle();
    let mut content = Column::new()
        .push(Space::new().height(24.0))
        .push(inset(title.fill(ui.start())));
    if let Some((file, _)) = app.attachment(inside.of) {
        let about = Line::new(about(ui, inside, file));
        let about = about.size(size::SMALL).color(colors.muted);
        content = content.push(inset(about.fill(ui.start())));
    }
    if inside.has_many()
        && let Some(search) = field(app, FieldName::Inside)
    {
        let search = search.placeholder(ui.say(Phrase::SearchInside));
        content = content
            .push(Space::new().height(8.0))
            .push(inset(lined(ui, search)));
    }
    content = content.push(Space::new().height(12.0));
    // Whoever searches or opens folders does not want everything to move all the time.
    let room = ((app.height() - REST) / ROW).floor().clamp(4.0, 14.0) * ROW;
    let steady = |list: Element<'a, Message>| {
        let list = container(list);
        if inside.has_many() {
            list.height(room)
        } else {
            list.max_height(room)
        }
    };
    if inside.tree.is_none() {
        let phrase = if inside.is_coming() {
            Phrase::AskingInside
        } else {
            Phrase::NobodyKnowsInside
        };
        let text = ui.paragraph(ui.say(phrase), size::BODY, colors.muted);
        content = content.push(inset(text));
    } else if inside.row_count() == 0 {
        let phrase = if inside.is_searching() {
            Phrase::NoResults
        } else {
            Phrase::NothingInside
        };
        let nothing = container(nothing(ui, phrase, None)).padding([0.0, SIDE - 20.0]);
        content = content.push(steady(nothing.into()));
    } else {
        let rows = Rows::new(inside.row_count(), ROW, move |index| {
            let (of, depth) = inside.row(index);
            (key(of), row(app, inside, of, depth))
        });
        let list = List::page(ui, inside.list, rows)
            .on(ui.colors.raised)
            .shrink()
            .pages();
        content = content.push(steady(list.into()));
    }
    let foot = container(foot(ui, inside)).padding(Padding::ZERO.top(18.0));
    let content = container(Pair::above(content.width(Fill), foot));
    let content = content.width(WIDTH.min(app.width() - 40.0));
    let floating = Floating::new(content, Place::Pointer, ui.rtl(), colors)
        .key("inside")
        .veil(colors.veil)
        .on_dismiss(act(Action::Close));
    Some(floating.into())
}

fn inset<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0.0, SIDE]).width(Fill).into()
}

/// How much is in it, and how much of that is here.
fn about(ui: &Ui, inside: &Inside, file: &Attachment) -> String {
    let all = amount(ui, file);
    let here = inside.count_here();
    let is_everything = inside.mark(Row::All) == Mark::Here;
    if here == 0 || is_everything {
        return all;
    }
    let here = i18n::tell(ui.lang, Phrase::AreHere, &i18n::number(here), "");
    i18n::in_order(ui.lang, &format!("{all} · {here}"))
}

/// So many files, and how many bytes they have.
fn sum(ui: &Ui, files: usize, bytes: u64) -> String {
    let files = Counted::Files.say(ui.lang, files);
    i18n::in_order(ui.lang, &format!("{files} · {}", i18n::bytes(bytes)))
}

/// Recognises a row while others come and go.
const fn key(row: Row) -> Key {
    match row {
        Row::All => 0,
        Row::Folder(folder) => 1 + folder as Key,
        Row::File(place) => (1 << 32) + place as Key,
    }
}

fn row<'a>(app: &App, inside: &Inside, of: Row, depth: usize) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let mark = inside.mark(of);
    let is_here = mark == Mark::Here;
    let is_picked = matches!(mark, Mark::Picked | Mark::Partly);
    let ink = if is_here || is_picked {
        colors.ink
    } else {
        colors.muted
    };
    let name = inside.name_of(of);
    let (icon, name) = match of {
        Row::All if inside.is_searching() => (icons::SEARCH, ui.say(Phrase::AllFound).to_owned()),
        Row::All => (icons::FOLDER_OPEN, ui.say(Phrase::AllInside).to_owned()),
        Row::Folder(folder) if inside.is_open(folder) => (icons::FOLDER_OPEN, name),
        Row::Folder(_) => (icons::FOLDER, name),
        Row::File(_) => (icon(&name, None), name),
    };
    let icon = icon.view(17.0, if is_here { colors.muted } else { colors.faint });
    let name = Line::new(i18n::embed(&name)).color(ink).middle();
    let name = if matches!(of, Row::File(_)) {
        name
    } else {
        name.font(MEDIUM)
    };
    // What is here stands on its line, and what is not completely here on a part of it.
    let footing = if is_here {
        Footing::Firm
    } else {
        inside.share(of).map_or(Footing::Nowhere, Footing::Partly)
    };
    // The line has its place below the name in any case, so there is as much room above it.
    let name = Track::new(ui, name, footing, false).within(0.0);
    let name = container(name).padding(ui.pad(UNDER, 0.0, 0.0, 0.0));
    let mut parts = vec![
        Space::new().width(STEP * depth.min(DEEP) as f32).into(),
        icon.into(),
        Space::new().width(10.0).into(),
    ];
    let small = |text: String| Line::new(text).size(size::TINY).color(colors.muted);
    match of {
        Row::File(place) if inside.is_searching() => {
            // There are no folders around it that say where it is.
            let path = inside.path_of(place).join(" / ");
            let path = small(i18n::embed(&path)).middle().fill(ui.start());
            parts.extend([name.into(), Space::new().width(12.0).into(), path.into()]);
        }
        _ => parts.push(name.width(Fill).align_x(ui.start()).into()),
    }
    let (files, bytes) = inside.amount(of);
    let amount = if matches!(of, Row::File(_)) {
        i18n::bytes(bytes)
    } else {
        sum(ui, files, bytes)
    };
    parts.extend([
        Space::new().width(12.0).into(),
        small(amount).into(),
        sign(ui, of, mark),
    ]);
    let content = ui.row(parts);
    let is_menu_open = matches!((&app.menu, of), (Some((Menu::Inside(open), _)), Row::File(place)) if *open == place);
    let mut tile = Tile::new(content, Look::row(colors))
        .height(ROW)
        .padding(ui.pad(0.0, SIDE - 8.0, 0.0, SIDE))
        .width(Fill)
        .selected(is_menu_open)
        .on_press_maybe(usual(of, is_here));
    if let Row::File(place) = of
        && is_here
    {
        tile = tile.on_menu(move |at| Message::OpenMenu(Menu::Inside(place), Place::At(at)));
    }
    tile.into()
}

/// What happens when a row is pressed.
fn usual(of: Row, is_here: bool) -> Option<Message> {
    match of {
        Row::Folder(folder) => Some(act(Action::Unfold(folder))),
        Row::File(place) if is_here => Some(act(Action::Open(place))),
        Row::All if is_here => None,
        _ => Some(act(Action::Toggle(of))),
    }
}

/// Says at the end of a row whether it is picked. That of a folder can be pressed by itself.
fn sign<'a>(ui: &Ui, of: Row, mark: Mark) -> Element<'a, Message> {
    let colors = &ui.colors;
    let (icon, color) = match mark {
        Mark::Here => return Space::new().width(MARK).into(),
        Mark::Free => (icons::PLUS, colors.faint),
        Mark::Partly => (icons::MINUS, colors.line),
        Mark::Picked => (icons::CHECK, colors.line),
    };
    let icon = icon.view(18.0, color);
    if !matches!(of, Row::Folder(_)) {
        return container(icon).center_x(MARK).into();
    }
    let phrase = if mark == Mark::Picked {
        Phrase::DropFolder
    } else {
        Phrase::PickFolder
    };
    let sign = Tile::new(icon, Look::row(colors))
        .width(MARK)
        .height(ROW)
        .centered()
        .on_press(act(Action::Toggle(of)));
    tip(ui, sign, ui.say(phrase), Side::Top)
}

/// How much is picked altogether, and what can be done with it.
fn foot<'a>(ui: &Ui, inside: &Inside) -> Element<'a, Message> {
    let is_everything = inside.tree.is_some() && inside.mark(Row::All) == Mark::Here;
    let close = word(ui, ui.say(Phrase::Close), Some(act(Action::Close)));
    if inside.tree.is_none() || is_everything {
        let row = ui.row([gap(), close.into(), Space::new().width(SIDE).into()]);
        return row.padding(ui.pad(0.0, 0.0, 14.0, 0.0)).into();
    }
    let (files, bytes) = inside.sum();
    let text = if files == 0 {
        ui.say(Phrase::PickHint).to_owned()
    } else {
        sum(ui, files, bytes)
    };
    let color = if files == 0 {
        ui.colors.muted
    } else {
        ui.colors.ink
    };
    let text = Line::new(text).size(size::SMALL + 0.5).color(color);
    let fetch = inside.is_new().then_some(act(Action::Fetch));
    let fetch = button(ui, ui.say(Phrase::Download), fetch);
    let text = text.fill(ui.start());
    let row = ui.row([text.into(), close.into(), fetch.into()]);
    row.spacing(22.0)
        .padding(ui.pad(0.0, 0.0, 0.0, SIDE))
        .into()
}

/// What can be done with a single file that is here.
pub(super) fn deeds(app: &App, place: u32) -> Vec<Element<'_, Message>> {
    let ui = &app.ui;
    let Some(inside) = &app.inside else {
        return Vec::new();
    };
    let deed = |icon, phrase, action| Deed::new(icon, phrase, act(action)).in_menu(ui);
    let mut items = vec![
        deed(
            icons::EXTERNAL_LINK,
            Phrase::OpenFolder,
            Action::Open(place),
        ),
        deed(
            icons::FOLDER_OPEN,
            Phrase::ShowInFolder,
            Action::Reveal(place),
        ),
        deed(icons::SAVE, Phrase::SaveAs, Action::SaveAs(place)),
    ];
    let hash = inside.hash(place).map(|hash| {
        let copy = Message::Copy(hash);
        Deed::new(icons::HASH, Phrase::CopyFingerprint, copy).in_menu(ui)
    });
    items.extend(hash);
    items
}
