//! Choosing a part of a film. It looks like the large view of a picture: the film is above, and all
//! of it stands on the line in small.

use std::sync::Arc;

use iced::widget::{Column, container};
use iced::{Center, Fill};

use super::is_narrow;
use crate::app::cutting::{Action, Cutting};
use crate::app::{App, Message, films};
use crate::ui::controls::{Side, button, icon_button, tip, word};
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list;
use crate::ui::shears::{Shears, exactly};
use crate::ui::theme::{DISPLAY, size};
use crate::ui::wall::Wall;
use crate::ui::{Element, filled, icons};

/// Room at both sides.
const EDGE: f32 = 28.0;
/// Size of the buttons.
const LARGE: f32 = 40.0;

const fn act(action: Action) -> Message {
    Message::Cut(action)
}

/// What is known about the part.
fn facts(app: &App, cutting: &Cutting) -> String {
    let ui = &app.ui;
    let Some(screening) = cutting.screening.as_ref().filter(|_| cutting.length() > 0) else {
        return ui.say(Phrase::FilmOpens).to_owned();
    };
    if cutting.is_whole() {
        // Not every film can begin anywhere else.
        let is_stiff = screening.keys().len() == 1;
        let hint = if is_stiff {
            Phrase::CutStiff
        } else {
            Phrase::CutHint
        };
        return ui.say(hint).to_owned();
    }
    let (from, to) = cutting.part();
    let size = i18n::tell(ui.lang, Phrase::Roughly, &i18n::bytes(cutting.size()), "");
    let times = i18n::isolate(&format!("{} – {}", exactly(from), exactly(to)));
    i18n::in_order(ui.lang, &[times, exactly(to - from), size].join(" · "))
}

/// The whole page.
pub(super) fn page<'a>(app: &'a App, cutting: &'a Cutting) -> Element<'a, Message> {
    let ui = &app.ui;
    let key = list::key(cutting.name.as_bytes());
    let screening = || cutting.screening.as_ref().map(Arc::clone);
    let preview = || cutting.preview.as_ref().map(Arc::clone);
    let wall = Wall::new(
        key,
        screening(),
        preview(),
        app.density(),
        act(Action::Toggle),
    );
    let wall = container(wall).padding(iced::Padding::ZERO.top(24.0).bottom(10.0));

    let on_mark = |from, to| act(Action::Mark(from, to));
    let shears = Shears::new(ui, key, cutting.length(), cutting.part(), on_mark);
    let shears = shears.screening(screening()).preview(preview());
    // The ends of the line have some room around them, which nobody sees.
    let shears = container(shears).padding([0.0, EDGE - 12.0]);

    let name = Line::new(i18n::embed(&cutting.name));
    let name = name.size(size::TITLE - 3.0).font(DISPLAY).middle();
    let facts = Line::new(facts(app, cutting)).size(size::SMALL);
    let facts = facts.color(ui.colors.muted).fill(ui.start());
    let texts = Column::new()
        .push(name.fill(ui.start()))
        .push(facts)
        .spacing(1.0)
        .width(Fill);

    let film = cutting
        .screening
        .as_ref()
        .map(|screening| screening.state());
    let is_playing = film.as_ref().is_some_and(|film| film.is_playing);
    let tool = |icon: Icon, phrase, message: Message| {
        let message = film.is_some().then_some(message);
        let button = icon_button(ui, icon, LARGE).on_press_maybe(message);
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let (icon, phrase) = if is_playing {
        (icons::PAUSE, Phrase::Pause)
    } else {
        (icons::PLAY, Phrase::PlayFilm)
    };
    let play = tool(icon, phrase, act(Action::Toggle));
    let is_silent = app.film.is_silent;
    let (icon, phrase) = if is_silent {
        (icons::VOLUME_X, Phrase::SoundIsOff)
    } else {
        (icons::VOLUME_2, Phrase::SoundIsOn)
    };
    let sound = tool(
        icon,
        phrase,
        Message::Film(films::Action::Silence(!is_silent)),
    );
    let take = if cutting.is_whole() {
        Phrase::TakeWhole
    } else {
        Phrase::TakePart
    };
    let is_ready = cutting.length() > 0;
    let take = button(ui, ui.say(take), is_ready.then(|| act(Action::Take)));
    let leave = word(ui, ui.say(Phrase::Cancel), Some(act(Action::Leave)));
    let tools = ui.row([play, sound]).spacing(4.0);
    let answers = ui
        .row([leave.into(), take.into()])
        .spacing(12.0)
        .align_y(Center);
    let foot: Element<'a, Message> = if is_narrow(app) {
        let tools = container(tools).width(Fill).align_x(ui.start());
        let row = ui.row([tools.into(), answers.into()]);
        Column::new()
            .push(texts)
            .push(row.align_y(Center))
            .spacing(8.0)
            .into()
    } else {
        let row = ui.row([texts.into(), tools.into(), answers.into()]);
        row.spacing(20.0).align_y(Center).height(68.0).into()
    };
    let foot = container(foot).padding(ui.pad(0.0, EDGE, 10.0, EDGE));
    let content = Column::new()
        .push(wall.width(Fill).height(Fill))
        .push(shears)
        .push(foot);
    container(content)
        .width(Fill)
        .height(Fill)
        .style(filled(ui.colors.sheet))
        .into()
}
