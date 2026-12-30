//! Buttons, switches and other small controls.

use std::time::Duration;

use iced::widget::{container, tooltip};

use super::block::Block;
use super::choices::Choices;
use super::field::{Field, Frame};
use super::icon::Icon;
use super::line::Line;
use super::theme::{MEDIUM, size};
use super::tile::{Look, Tile};
use super::{Element, Ui, filled};

/// Height of words that can be pressed.
const WORD: f32 = 36.0;

/// The one thing to do next. It becomes a solid block once it can be pressed.
pub(crate) fn button<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Block<'a, Message> {
    Block::new(ui, Line::new(label).font(MEDIUM), on_press)
}

/// Something that decides about what is above it. Nobody may miss that it can be pressed, but it
/// is not the one thing to do next. If it is what somebody has chosen, it is solid.
pub(crate) fn decision<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Option<Icon>,
    label: impl Into<String>,
    is_chosen: bool,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let colors = &ui.colors;
    let veil = |opacity| Some(colors.ink.scale_alpha(opacity));
    let look = match (is_chosen, on_press.is_some()) {
        (true, _) => Look {
            idle: Some(colors.line),
            hovered: Some(colors.line),
            pressed: Some(colors.line),
            text: Some(colors.on_line),
            text_hovered: Some(colors.on_line),
        },
        (false, true) => Look {
            idle: veil(0.09),
            hovered: veil(0.16),
            pressed: veil(0.22),
            text: Some(colors.ink),
            text_hovered: Some(colors.ink),
        },
        (false, false) => Look {
            idle: veil(0.05),
            text: Some(colors.faint),
            ..Look::default()
        },
    };
    let icon = icon.map(|icon| icon.inherit(16.0).into());
    let label = Line::new(label).font(MEDIUM).into();
    Tile::new(ui.row(icon.into_iter().chain([label])).spacing(8.0), look)
        .height(WORD)
        .padding([0.0, 14.0])
        .centered()
        .on_press_maybe(on_press)
}

/// Something else that can be done.
pub(crate) fn word<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let look = if on_press.is_some() {
        Look::word(&ui.colors)
    } else {
        Look {
            text: Some(ui.colors.faint),
            ..Look::default()
        }
    };
    Tile::new(Line::new(label).font(MEDIUM), look)
        .height(WORD)
        .centered()
        .on_press_maybe(on_press)
}

/// A square button with an icon. Wrap it with [`tip`] to say what it does.
pub(crate) fn icon_button<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Icon,
    size: f32,
) -> Tile<'a, Message> {
    let icon = icon.inherit((size * 0.5).round().min(21.0));
    Tile::new(icon, Look::ghost(&ui.colors))
        .width(size)
        .height(size)
        .centered()
}

/// Which side of something its explanation appears at.
pub(crate) type Side = tooltip::Position;

/// Explains something while the pointer rests on it.
pub(crate) fn tip<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
    explanation: impl Into<String>,
    side: Side,
) -> Element<'a, Message> {
    let explanation = explanation.into();
    #[cfg(feature = "remote")]
    let content = crate::remote::Called::new(content.into(), &explanation);
    let text = Line::new(explanation)
        .size(size::SMALL)
        .color(ui.colors.sheet);
    let bubble = container(text)
        .padding([5.0, 10.0])
        .style(filled(ui.colors.ink));
    tooltip(content, bubble, side)
        .gap(6.0)
        .padding(0.0)
        .delay(Duration::from_millis(350))
        .into()
}

/// Offers a few choices next to each other.
pub(crate) fn segmented<'a, Message: Clone + 'a>(
    ui: &Ui,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    choices_apart(ui, 24.0, choices)
}

/// The same with a certain distance between them.
pub(crate) fn choices_apart<'a, Message: Clone + 'a>(
    ui: &Ui,
    spacing: f32,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    let mut chosen = None;
    let words: Vec<Element<'a, Message>> = choices
        .into_iter()
        .enumerate()
        .map(|(index, (label, is_chosen, message))| {
            if is_chosen {
                chosen = Some(index);
            }
            // The weight stays the same, or everything would shift.
            Tile::new(Line::new(label).font(MEDIUM), Look::word(&ui.colors))
                .height(WORD)
                .centered()
                .selected(is_chosen)
                .on_press(message)
                .into()
        })
        .collect();
    Choices::new(ui.row(words).spacing(spacing), chosen, ui.colors.line).into()
}

/// Puts a text field on a line that becomes stronger while it is being used.
pub(crate) fn lined<'a, Message: Clone + 'a>(
    ui: &Ui,
    field: Field<'a, Message>,
) -> Field<'a, Message> {
    field.framed(Frame {
        padding: [9.0, 0.0].into(),
        resting: Some(ui.colors.faint),
        focused: Some(ui.colors.line),
    })
}

/// The surface of small things that lie on the sheet.
pub(crate) fn raised<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message, iced::Theme, crate::render::Renderer> {
    container(content).style(filled(ui.colors.raised))
}
