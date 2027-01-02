//! Pictures: among messages, and one of them with as much room as there is.
//!
//! Like everything that is here, they stand on a line.

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Bottom, Center, Fill, Size};
use lanlah_engine::FileState;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::op::{Attachment, Glimpse, Media};

use super::file;
use crate::app::files::{self, Action, Shown};
use crate::app::{App, Menu, Message};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::print::Print;
use crate::ui::showcase::Showcase;
use crate::ui::switchboard::EDGE;
use crate::ui::theme::{DISPLAY, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::track::{Footing, Track};
use crate::ui::wire::WIDTH;
use crate::ui::{Element, filled, icons};

/// The largest picture among messages.
const LARGEST: Size = Size::new(420.0, 320.0);
/// The same if there are several next to each other.
const ONE_OF_MANY: Size = Size::new(300.0, 150.0);
/// The smallest side of something that has to be pressed.
const SMALLEST: f32 = 24.0;
/// Height of the other pictures of a conversation, and of the one that is open.
const SMALL: f32 = 40.0;
const CURRENT: f32 = 58.0;
/// How many of them there are at most on each side of it.
const NEIGHBOURS: usize = 12;

/// How large a picture is shown within some room.
fn fit(width: u32, height: u32, room: Size) -> Size {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (room.width / width).min(room.height / height).min(1.0);
    Size::new(
        (width * scale).max(SMALLEST),
        (height * scale).max(SMALLEST),
    )
}

/// The blur of something, and its full size, if it is a picture.
pub(super) fn glimpse(file: &Attachment) -> Option<(Glimpse, u32, u32)> {
    match &file.media {
        Media::Image {
            width,
            height,
            preview,
        } => Some((Glimpse::decode(preview), *width, *height)),
        _ => None,
    }
}

/// A picture that was sent with a message, or nothing if it is something else.
pub(super) fn among_messages<'a>(
    app: &'a App,
    of: AttachmentId,
    file: &Attachment,
    is_alone: bool,
    side: Horizontal,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let (glimpse, width, height) = glimpse(file)?;
    let room = if is_alone { LARGEST } else { ONE_OF_MANY };
    let state = app.files.info(of).map(|info| &info.state);
    let path = app.files.path(of).map(ToOwned::to_owned);
    let press = match state {
        Some(FileState::Here { .. }) => Message::Files(Action::Look(Some(of))),
        Some(FileState::Paused(_)) => files::go_on(of),
        // It opens as soon as it is here. To ask for it again would change nothing.
        Some(FileState::Arriving(_) | FileState::Waiting(_)) => Message::Files(Action::Await(of)),
        _ => Message::Files(Action::Fetch(of)),
    };
    let shown = fit(width, height, room);
    let print = Print::new(ui, path, &glimpse.blur, shown, app.density());
    let is_open = matches!(app.menu, Some((Menu::File(open), _)) if open == of);
    let look = Look {
        pressed: Some(ui.colors.pressed),
        ..Look::default()
    };
    let tile = Tile::new(print, look)
        .selected(is_open)
        .on_press(press)
        .on_menu(move |at| Message::OpenMenu(Menu::File(of), Place::At(at)));
    let footing = state.map_or(Footing::Nowhere, file::footing);
    let track = Track::new(ui, tile, footing, side == ui.end()).within(shown.width);
    Some(track.into())
}

/// A small picture of something that is about to be sent.
pub(super) fn small<'a>(app: &App, shown: &Shown, height: f32) -> Element<'a, Message> {
    let room = Size::new(height * 2.4, height);
    let size = fit(shown.width, shown.height, room);
    Print::new(
        &app.ui,
        Some(shown.path.clone()),
        &shown.blur,
        size,
        app.density(),
    )
    .into()
}

// --- As much room as there is -----------------------------------------------------------

/// One picture, and all others of the conversation on the line below it.
pub(super) fn viewer<'a>(app: &'a App, current: &Shown) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let leave = Message::Files(Action::Look(None));
    let showcase = Showcase::new(
        current.path.clone(),
        (current.width, current.height),
        app.density(),
        leave.clone(),
    );
    let all = app.pictures();
    let place = all.iter().position(|shown| shown.of == current.of);
    let place = place.unwrap_or_default();
    let near = place.saturating_sub(NEIGHBOURS)..(place + NEIGHBOURS + 1).min(all.len());
    let is_alone = all.len() < 2;
    let others = all[near].iter().filter(|_| !is_alone).map(|shown| {
        let is_current = shown.of == current.of;
        let height = if is_current { CURRENT } else { SMALL };
        let tile = Tile::new(small(app, shown, height), Look::default())
            .on_press(Message::Files(Action::Look(Some(shown.of))));
        container(tile).align_y(Bottom).height(CURRENT).into()
    });
    let others = container(ui.row(others).spacing(10.0).align_y(Bottom))
        .width(Fill)
        .align_x(ui.start())
        .clip(true)
        .padding(ui.pad(0.0, EDGE, 5.0, EDGE));
    let line = container(Space::new().width(Fill).height(WIDTH)).style(filled(colors.line));
    let line = container(line).padding(ui.pad(0.0, EDGE, 0.0, EDGE));

    let name = Line::new(i18n::embed(&current.name))
        .size(size::TITLE - 3.0)
        .font(DISPLAY)
        .middle()
        .fill(ui.start());
    let facts = [
        app.name_at(current.of, current.author),
        i18n::moment(ui.lang, ui.clock, &i18n::local(current.time), &ui.now()),
        i18n::isolate(&format!("{} × {}", current.width, current.height)),
        i18n::bytes(current.bytes),
    ];
    let facts = Line::new(i18n::in_order(
        ui.lang,
        &facts.map(|fact| i18n::embed(&fact)).join(" · "),
    ))
    .size(size::SMALL)
    .color(colors.muted)
    .fill(ui.start());
    let act = |icon: Icon, phrase, message| {
        let button = icon_button(ui, icon, 40.0).on_press(message);
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let of = current.of;
    let act_on = |icon, phrase, action| act(icon, phrase, Message::Files(action));
    let mut buttons = Vec::new();
    if !is_alone {
        let (before, after) = if ui.rtl() {
            (icons::ARROW_RIGHT, icons::ARROW_LEFT)
        } else {
            (icons::ARROW_LEFT, icons::ARROW_RIGHT)
        };
        buttons.push(act_on(before, Phrase::PictureBefore, Action::Turn(false)));
        buttons.push(act_on(after, Phrase::PictureAfter, Action::Turn(true)));
    }
    buttons.extend([
        act_on(icons::COPY, Phrase::CopyPicture, Action::CopyPicture(of)),
        act_on(icons::SAVE, Phrase::SaveAs, Action::SaveAs(of)),
        act_on(icons::FOLDER_OPEN, Phrase::ShowInFolder, Action::Reveal(of)),
        act(icons::X, Phrase::Close, leave),
    ]);
    let texts = Column::new()
        .push(name)
        .push(facts)
        .spacing(1.0)
        .width(Fill);
    let foot = ui
        .row([texts.into(), ui.row(buttons).spacing(4.0).into()])
        .spacing(20.0)
        .align_y(Center)
        .height(68.0)
        .padding(ui.pad(0.0, EDGE - 8.0, 0.0, EDGE));
    let stage = container(showcase).padding(iced::Padding::ZERO.top(24.0).bottom(16.0));
    let mut content = Column::new().push(stage.width(Fill).height(Fill));
    if !is_alone {
        content = content.push(others);
    }
    let content = content.push(line).push(foot);
    container(content)
        .width(Fill)
        .height(Fill)
        .style(filled(colors.sheet))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape_and_can_always_be_pressed() {
        assert_eq!(fit(4000, 3000, LARGEST), Size::new(420.0, 315.0));
        assert_eq!(fit(200, 100, LARGEST), Size::new(200.0, 100.0));
        assert_eq!(fit(3000, 2, LARGEST), Size::new(420.0, SMALLEST));
        assert_eq!(fit(0, 0, LARGEST), Size::new(SMALLEST, SMALLEST));
    }
}
