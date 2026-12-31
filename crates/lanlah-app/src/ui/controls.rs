//! Buttons, switches and other small controls.

use iced::widget::container;
use iced::{Color, Size};

use super::block::Block;
use super::choices::Choices;
use super::field::{Field, Frame};
use super::flow::Flow;
use super::hint::Hint;
pub(crate) use super::hint::Side;
use super::icon::Icon;
use super::line::Line;
use super::theme::{Colors, MEDIUM, size};
use super::tile::{Look, Tile};
use super::{Element, Ui, filled, icons};

/// Height of words that can be pressed.
const WORD: f32 = 36.0;
/// Room between a word and the sides of its box.
const INSIDE: f32 = 14.0;
/// The least height and width of something small that can be pressed.
pub(crate) const SMALL: f32 = 34.0;

/// The one thing to do next. It becomes a solid block once it can be pressed.
pub(crate) fn button<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Block<'a, Message> {
    Block::new(ui, Line::new(label).font(MEDIUM).whole(), on_press)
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
    let icon = icon.map(|icon| (icon, ui.colors.ending(icon)));
    decided(ui, icon, label, is_chosen, on_press)
}

/// A yes or a no to a question. Everywhere, a yes has a green tick and a no has a red cross. The
/// cross alone only closes something, so it has no colour of its own.
pub(crate) fn verdict<'a, Message: Clone + 'a>(
    ui: &Ui,
    is_yes: bool,
    label: impl Into<String>,
    is_chosen: bool,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let (icon, color) = if is_yes {
        (icons::CHECK, ui.colors.good)
    } else {
        (icons::X, ui.colors.bad)
    };
    decided(ui, Some((icon, Some(color))), label, is_chosen, on_press)
}

fn decided<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Option<(Icon, Option<Color>)>,
    label: impl Into<String>,
    is_chosen: bool,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let look = if is_chosen {
        solid(&ui.colors)
    } else {
        quiet(&ui.colors, ui.colors.ink, on_press.is_some())
    };
    let icon = icon.map(|(icon, color)| match color {
        Some(color) if !is_chosen && on_press.is_some() => icon.view(16.0, color),
        _ => icon.inherit(16.0),
    });
    labelled(ui, icon.map(Into::into), label, look, on_press)
}

/// Something that ends or removes what may be missed later.
pub(crate) fn danger<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let mut look = quiet(&ui.colors, ui.colors.bad, on_press.is_some());
    if on_press.is_some() {
        look.edge = Some(ui.colors.bad.scale_alpha(0.7));
    }
    labelled(ui, None, label, look, on_press)
}

/// Something else that can be done, usually next to a button.
pub(crate) fn word<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    decision(ui, None, label, false, on_press)
}

fn labelled<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Option<Element<'a, Message>>,
    label: impl Into<String>,
    look: Look,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let label = Line::new(label).font(MEDIUM).whole().into();
    Tile::new(ui.row(icon.into_iter().chain([label])).spacing(8.0), look)
        .height(WORD)
        .padding([0.0, INSIDE])
        .centered()
        .on_press_maybe(on_press)
}

/// What was chosen.
fn solid(colors: &Colors) -> Look {
    Look {
        idle: Some(colors.line),
        hovered: Some(colors.line),
        pressed: Some(colors.line),
        edge: Some(colors.line),
        text: Some(colors.on_line),
        text_hovered: Some(colors.on_line),
        radius: 0.0,
    }
}

/// What can be pressed, but does not call for it.
fn quiet(colors: &Colors, text: Color, is_active: bool) -> Look {
    let veil = |opacity| Some(text.scale_alpha(opacity));
    if !is_active {
        return Look {
            idle: veil(0.03),
            edge: Some(colors.faint.scale_alpha(0.5)),
            text: Some(colors.faint),
            ..Look::default()
        };
    }
    Look {
        idle: veil(0.08),
        hovered: veil(0.16),
        pressed: veil(0.22),
        edge: Some(colors.faint),
        text: Some(text),
        text_hovered: Some(text),
        radius: 0.0,
    }
}

/// Something else that can be done and stands on its own, not next to a button. Nobody may take it
/// for a remark, so it is written like everything else and underlined.
pub(crate) fn link<'a, Message: Clone + 'a>(
    ui: &Ui,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let colors = &ui.colors;
    let look = Look {
        text: Some(if on_press.is_some() {
            colors.ink
        } else {
            colors.faint
        }),
        text_hovered: Some(colors.line),
        ..Look::default()
    };
    let label = Line::new(label).font(MEDIUM).whole().underlined();
    Tile::new(label, look)
        .height(WORD)
        .centered()
        .on_press_maybe(on_press)
}

/// A square button with an icon. Wrap it with [`tip`] to say what it does. An icon that ends or
/// removes something is red here as well.
pub(crate) fn icon_button<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Icon,
    size: f32,
) -> Tile<'a, Message> {
    icon_in(ui, icon, size, ui.colors.ending(icon).is_some())
}

/// The same for an icon that only removes something here, such as a cross.
pub(crate) fn icon_in<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Icon,
    size: f32,
    removes: bool,
) -> Tile<'a, Message> {
    let mut look = Look::ghost(&ui.colors);
    if removes {
        look.text = Some(ui.colors.bad);
        look.text_hovered = look.text;
    }
    let icon = icon.inherit((size * 0.5).round().min(21.0));
    Tile::new(icon, look).width(size).height(size).centered()
}

/// Explains something while the pointer rests on it. Without an explanation, nothing appears.
pub(crate) fn tip<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
    explanation: impl Into<String>,
    side: Side,
) -> Element<'a, Message> {
    let explanation = explanation.into();
    let is_on = !explanation.is_empty();
    #[cfg(feature = "remote")]
    let content = crate::remote::Called::new(content.into(), &explanation);
    let words = Line::new(explanation).size(size::SMALL);
    Hint::new(&ui.colors, content, words, side)
        .when(is_on)
        .into()
}

/// The same with anything as the explanation. It should inherit its colour.
pub(crate) fn explained<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
    words: impl Into<Element<'a, Message>>,
    side: Side,
) -> Element<'a, Message> {
    Hint::new(&ui.colors, content, words, side).into()
}

/// Offers a few choices next to each other, in one box. The chosen one is solid.
pub(crate) fn segmented<'a, Message: Clone + 'a>(
    ui: &Ui,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    choices_apart(ui, INSIDE, choices)
}

/// The same with a certain room around every word.
pub(crate) fn choices_apart<'a, Message: Clone + 'a>(
    ui: &Ui,
    room: f32,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    let (words, chosen) = options(ui, room, None, choices);
    // They stand on one line, unless there is no room for that.
    let words = Flow::new(ui, words, Size::ZERO);
    Choices::new(words, chosen, ui.colors.line)
        .solid(&ui.colors, true)
        .into()
}

/// The same on as many lines as they need. Every one of them has a box of its own.
pub(crate) fn many<'a, Message: Clone + 'a>(
    ui: &Ui,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> Element<'a, Message> {
    let (words, chosen) = options(ui, INSIDE, Some(ui.colors.faint), choices);
    let words = Flow::new(ui, words, Size::new(8.0, 8.0));
    Choices::new(words, chosen, ui.colors.line)
        .solid(&ui.colors, false)
        .into()
}

/// The words to choose from, and which of them is chosen.
fn options<'a, Message: Clone + 'a>(
    ui: &Ui,
    room: f32,
    edge: Option<Color>,
    choices: impl IntoIterator<Item = (impl Into<String>, bool, Message)>,
) -> (Vec<Element<'a, Message>>, Option<usize>) {
    let mut chosen = None;
    let words = choices.into_iter().enumerate();
    let words = words.map(|(index, (label, is_chosen, message))| {
        if is_chosen {
            chosen = Some(index);
        }
        let look = Look {
            hovered: Some(ui.colors.hover),
            edge,
            ..Look::default()
        };
        // The weight stays the same, or everything would shift.
        Tile::new(Line::new(label).font(MEDIUM).whole(), look)
            .height(WORD)
            .padding([0.0, room])
            .centered()
            .on_press(message)
            .into()
    });
    let words = words.collect();
    (words, chosen)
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
