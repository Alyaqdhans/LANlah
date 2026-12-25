//! Buttons, switches and other small controls.

use std::time::Duration;

use iced::widget::{Space, container, tooltip};
use iced::{Border, Center, Fill, Shrink};

use super::field::{Field, Frame};
use super::icon::Icon;
use super::line::Line;
use super::theme::{MEDIUM, SEMIBOLD, radius, size};
use super::tile::{Look, Tile};
use super::{Element, Ui, filled};

/// What a button is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    /// The thing most people want.
    Primary,
    /// Anything else.
    Plain,
    /// Destroys something.
    Danger,
}

/// Height of buttons and inputs.
pub(crate) const HEIGHT: f32 = 36.0;

/// A button with a label. It is inactive without a message.
pub(crate) fn button<'a, Message: Clone + 'a>(
    ui: &Ui,
    tone: Tone,
    label: impl Into<String>,
    on_press: Option<Message>,
) -> Tile<'a, Message> {
    let colors = ui.colors;
    let look = match tone {
        _ if on_press.is_none() => Look {
            idle: Some(colors.active),
            text: Some(colors.faint),
            radius: radius::MEDIUM,
            ..Look::default()
        },
        Tone::Primary => Look::solid(colors.accent, colors.on_accent, colors.dark),
        Tone::Plain => Look::outlined(&colors),
        Tone::Danger => Look::solid(
            colors.danger,
            super::theme::readable_on(colors.danger),
            colors.dark,
        ),
    };
    Tile::new(Line::new(label).font(MEDIUM), look)
        .height(HEIGHT)
        .padding([0.0, 16.0])
        .centered()
        .on_press_maybe(on_press)
}

/// A square button with an icon. Wrap it with [`tip`] to say what it does.
pub(crate) fn icon_button<'a, Message: Clone + 'a>(
    ui: &Ui,
    icon: Icon,
    size: f32,
) -> Tile<'a, Message> {
    Tile::new(icon.inherit((size * 0.55).round()), Look::ghost(&ui.colors))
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
    let bubble = container(
        Line::new(explanation)
            .size(size::SMALL)
            .color(ui.colors.window),
    )
    .padding([5.0, 9.0])
    .style(filled(ui.colors.text, radius::SMALL, None));
    tooltip(content, bubble, side)
        .gap(6.0)
        .padding(0.0)
        .delay(Duration::from_millis(350))
        .into()
}

/// Turns something on and off.
pub(crate) fn switch<'a, Message: Clone + 'a>(
    ui: &Ui,
    on: bool,
    message: Message,
) -> Element<'a, Message> {
    let colors = ui.colors;
    let fill = if on {
        colors.accent
    } else {
        colors.switch_off()
    };
    let knob = container(Space::new().width(16.0).height(16.0)).style(filled(
        if on {
            colors.on_accent
        } else {
            iced::Color::WHITE
        },
        8.0,
        None,
    ));
    let (near, far) = (3.0, 19.0);
    let padding = if on {
        ui.pad(3.0, near, 3.0, far)
    } else {
        ui.pad(3.0, far, 3.0, near)
    };
    let look = Look {
        idle: Some(fill),
        radius: 11.0,
        ..Look::default()
    };
    Tile::new(knob, look)
        .padding(padding)
        .on_press(message)
        .into()
}

/// Offers a few choices next to each other.
pub(crate) fn segmented<'a, Message: Clone + 'a>(
    ui: &Ui,
    choices: impl IntoIterator<Item = (&'a str, bool, Message)>,
) -> Element<'a, Message> {
    let colors = ui.colors;
    let segments = choices.into_iter().map(|(label, selected, message)| {
        let look = Look {
            pressed: Some(if colors.dark {
                colors.active
            } else {
                colors.surface
            }),
            hovered: Some(colors.hover),
            text: Some(colors.muted),
            text_hovered: Some(colors.text),
            border: selected.then_some(colors.border),
            radius: radius::SMALL,
            ..Look::default()
        };
        Tile::new(Line::new(label).size(size::SMALL + 0.5).font(MEDIUM), look)
            .height(HEIGHT - 8.0)
            .padding([0.0, 14.0])
            .centered()
            .selected(selected)
            .on_press(message)
            .into()
    });
    container(ui.row(segments).spacing(2.0))
        .padding(4.0)
        .style(filled(colors.raised, radius::MEDIUM, None))
        .into()
}

/// A number that wants attention.
pub(crate) fn badge<'a, Message: 'a>(ui: &Ui, count: u32, quiet: bool) -> Element<'a, Message> {
    let colors = ui.colors;
    let label = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let (fill, text) = if quiet {
        (colors.active, colors.muted)
    } else {
        (colors.accent, colors.on_accent)
    };
    container(Line::new(label).size(11.0).font(SEMIBOLD).color(text))
        .center_y(18.0)
        .align_x(Center)
        .width(Shrink)
        .padding([0.0, 6.0])
        .style(filled(fill, 9.0, None))
        .into()
}

/// Puts a text field into a box that lights up while it is being used.
pub(crate) fn boxed<'a, Message: Clone + 'a>(
    ui: &Ui,
    field: Field<'a, Message>,
) -> Field<'a, Message> {
    let colors = ui.colors;
    field.framed(Frame {
        padding: [8.0, 12.0].into(),
        radius: radius::MEDIUM,
        fill: colors.raised,
        border: colors.border,
        focused: colors.accent,
    })
}

/// A box around related things.
pub(crate) fn card<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message, iced::Theme, crate::render::Renderer> {
    let colors = ui.colors;
    container(content)
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(colors.raised.scale_alpha(0.55).into()),
            border: Border {
                color: colors.border,
                width: 1.0,
                radius: radius::LARGE.into(),
            },
            ..container::Style::default()
        })
}

/// The box menus and dialogs are in.
pub(crate) fn sheet<'a, Message: 'a>(
    ui: &Ui,
    content: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message, iced::Theme, crate::render::Renderer> {
    let colors = ui.colors;
    container(content).style(move |_| container::Style {
        background: Some(colors.floating.into()),
        border: Border {
            color: colors.border,
            width: 1.0,
            radius: radius::LARGE.into(),
        },
        shadow: colors.shadow(),
        ..container::Style::default()
    })
}
