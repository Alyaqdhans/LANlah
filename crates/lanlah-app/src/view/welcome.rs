//! The first start: a letter, a name and a line.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill};
use lanlah_engine::settings::Language;

use super::settings::toggle;
use super::{field, keeping};
use crate::app::preferences::{Action, Change};
use crate::app::{App, FieldName, Message, moving};
use crate::ui::Element;
use crate::ui::controls::{button, link, segmented};
use crate::ui::farewell::Farewell;
use crate::ui::field::Frame;
use crate::ui::i18n::{Lang, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::opening::{Emerge, Thread, Way};
use crate::ui::theme::{DISPLAY, size};

/// Distance from the sides of the window.
const SIDE: f32 = 72.0;

/// Asks for a name before anything else. The first letter of what is written
/// appears on the line at once.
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
    let top = ui.row([crate::ui::gap(), segmented(ui, languages)]);

    let is_small = super::is_narrow(app);
    let side = if is_small { 24.0 } else { SIDE };
    let (letter, title) = if is_small {
        (92.0, size::LARGE)
    } else {
        (190.0, 58.0)
    };
    let title = Line::new(ui.say(Phrase::WelcomeTitle))
        .size(title)
        .font(DISPLAY)
        .fill(ui.start());
    let text = ui.paragraph(ui.say(Phrase::WelcomeText), 17.0, colors.muted);
    let look = Message::Moving(moving::Action::Look);
    let elsewhere = link(ui, ui.say(Phrase::IAmElsewhere), Some(look));

    let shown = if is_ready { name.trim() } else { "?" };
    let letter = Letter::person(ui, shown, letter).grounded().hug();
    let letter = letter.color(if is_ready { colors.line } else { colors.faint });
    let input = field(app, FieldName::Name).map(|input| {
        // It reaches down to the line, so that nobody misses it.
        let frame = Frame {
            padding: [14.0, 0.0].into(),
            resting: None,
            focused: None,
        };
        input
            .placeholder(ui.say(Phrase::YourNameHint))
            .size(26.0)
            .framed(frame)
    });
    let start = button(ui, ui.say(Phrase::GetStarted), submit);
    let on_the_line = ui
        .row(
            [Emerge::new(Way::Steps, letter).into()]
                .into_iter()
                .chain(input.map(Into::into))
                .chain([start.into()]),
        )
        .spacing(if is_small { 18.0 } else { 34.0 })
        .align_y(Bottom)
        .padding(ui.pad(0.0, side, 0.0, side));
    // It comes from outside: everybody else is already on it.
    let line = Thread::inlet(colors.line, ui.rtl());
    let line = container(line).padding(ui.pad(0.0, side, 0.0, 0.0));

    // Asked here, because nobody looks for it later.
    let starts = app.desktop.starts;
    let starts =
        starts.map(|starts| toggle(ui, Phrase::Autostart, None, starts, Change::Autostart));
    let wishes = Column::new().push(starts).push(keeping::first(app));
    let wishes = container(container(wishes).max_width(340.0));
    let wishes = wishes.width(Fill).align_x(ui.start()).padding([18.0, side]);

    // Whatever is above it comes out of it, when it is seen for the first time.
    let inset = |part: Element<'static, Message>| rises(container(part).padding([0.0, side]));
    let everything = Column::new()
        .push(rises(container(top).padding(ui.pad(26.0, side, 0.0, side))))
        .push(Space::new().height(Fill))
        .push(inset(title.into()))
        .push(Space::new().height(12.0))
        .push(inset(text.into()))
        .push(Space::new().height(14.0))
        .push(inset(ui.row([elsewhere.into(), crate::ui::gap()]).into()))
        .push(Space::new().height(Fill))
        .push(rises(on_the_line))
        .push(line)
        .push(wishes)
        .push(Space::new().height(Fill));
    let everything = everything.width(Fill).height(Fill);
    Farewell::new(everything, colors.line, ui.rtl()).into()
}

/// Lets something come out of the line below it.
fn rises<'a>(part: impl Into<Element<'a, Message>>) -> Emerge<'a, Message> {
    Emerge::new(Way::Rises, part)
}
