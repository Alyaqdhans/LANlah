//! The first start.

use iced::widget::{Column, Space, container};
use iced::{Center, Fill, Shrink};
use lanlah_engine::settings::Language;

use super::field;
use crate::app::preferences::{Action, Change};
use crate::app::{App, FieldName, Message};
use crate::ui::controls::{HEIGHT, Tone, boxed, button, segmented, sheet};
use crate::ui::i18n::{Lang, Phrase};
use crate::ui::theme::{MEDIUM, SANS, SEMIBOLD, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, avatar::Avatar, line::Line};

/// Hues that are offered for the avatar.
pub(super) const HUES: [u16; 12] = [0, 22, 42, 85, 140, 172, 200, 222, 248, 275, 305, 335];

/// Asks for a name before anything else.
pub(super) fn view(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.introduction.text();
    let is_ready = !name.trim().is_empty();
    let submit = is_ready.then_some(Message::Submitted(FieldName::Name));

    let languages = [
        ("English", Lang::En, Language::English),
        ("العربية", Lang::Ar, Language::Arabic),
    ]
    .map(|(label, lang, language)| {
        let change = Change::Language(language);
        (
            label,
            ui.lang == lang,
            Message::Preferences(Action::Change(change)),
        )
    });
    let mut form = Column::new()
        .push(Avatar::person(colors, &name, app.hue(app.me), 76.0))
        .push(Space::new().height(16.0))
        .push(ui.centered(
            ui.say(Phrase::WelcomeTitle),
            size::HEADING,
            SEMIBOLD,
            colors.text,
        ))
        .push(Space::new().height(4.0))
        .push(ui.centered(ui.say(Phrase::WelcomeText), size::BODY, SANS, colors.muted))
        .push(Space::new().height(24.0))
        .push(label(ui, Phrase::YourName))
        .align_x(Center);
    if let Some(input) = field(app, FieldName::Name) {
        let input = input.placeholder(ui.say(Phrase::YourNameHint));
        form = form.push(boxed(ui, input));
    }
    let form = form
        .push(Space::new().height(16.0))
        .push(label(ui, Phrase::YourColor))
        .push(hues(app, 24.0))
        .push(Space::new().height(24.0))
        .push(button(ui, Tone::Primary, ui.say(Phrase::GetStarted), submit).width(Fill))
        .push(Space::new().height(18.0))
        .push(segmented(ui, languages));

    let card = sheet(ui, form).width(400.0).height(Shrink).padding(32.0);
    let window = colors.window;
    container(card)
        .center(Fill)
        .style(move |_| container::background(window))
        .into()
}

fn label<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let line = Line::new(ui.say(phrase))
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted);
    container(line.fill(ui.start()))
        .padding(iced::Padding::ZERO.bottom(6.0))
        .into()
}

/// Lets the user pick the colour of their avatar and name.
pub(super) fn hues(app: &App, dot: f32) -> Element<'_, Message> {
    let ui = &app.ui;
    let own = app.hue(app.me);
    let nearest = HUES.into_iter().min_by_key(|hue| {
        let distance = hue.abs_diff(own);
        distance.min(360 - distance)
    });
    let dots = HUES.map(|hue| {
        let is_chosen = nearest == Some(hue);
        let look = Look {
            idle: Some(ui.colors.avatar(hue)),
            radius: dot / 2.0,
            ..Look::default()
        };
        let mark = crate::ui::icons::CHECK;
        let color = if is_chosen {
            iced::Color::WHITE
        } else {
            iced::Color::TRANSPARENT
        };
        let change = Change::Hue(hue);
        Tile::new(mark.view(dot * 0.6, color), look)
            .width(dot)
            .height(dot)
            .centered()
            .on_press(Message::Preferences(Action::Change(change)))
            .into()
    });
    container(ui.row(dots).spacing(4.0))
        .height(HEIGHT)
        .align_y(Center)
        .into()
}
