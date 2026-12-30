//! Choosing what to show, and how good it is.

use std::hash::{DefaultHasher, Hash, Hasher};

use iced::widget::{Column, Space, container};
use iced::{Fill, Shrink};
use lanlah_engine::settings::{EncodedBy, Focus, Show, Style};
use lanlah_engine::{Offer, Target};

use super::settings::{Sections, change, heading, setting, toggle};
use crate::app::preferences::Change;
use crate::app::show::Action;
use crate::app::{App, Message, dialog};
use crate::ui::controls::{button, segmented};
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::rack::{Piece, Rack};
use crate::ui::theme::{DISPLAY, size};
use crate::ui::toggle::Toggle;
use crate::ui::{Element, Ui, gap};

/// Width of the dialog, where the window has room for it.
const WIDTH: f32 = 672.0;
/// Room at the sides.
const SIDE: f32 = 28.0;
/// What the dialog needs apart from the pictures, and in a narrow window, where
/// the choices are below their titles.
const REST: f32 = 296.0;
const NARROW_REST: f32 = 410.0;

/// Everything that could be shown, or the way to the dialog of the system.
pub(super) fn picker<'a>(app: &'a App, offers: Option<&'a [Offer]>) -> Element<'a, Message> {
    let ui = &app.ui;
    let title = ui
        .paragraph(ui.say(Phrase::WhatToShow), size::LARGE, ui.colors.ink)
        .font(DISPLAY)
        .leading(1.25);
    let body: Element<'a, Message> = match offers {
        None => {
            let ask = Some(Message::Show(Action::Ask));
            let button = button(ui, ui.say(Phrase::ChooseThere), ask);
            let button = container(button).align_x(ui.start()).width(Fill);
            inset(button.padding([6.0, 0.0]))
        }
        Some([]) => {
            let text = Line::new(ui.say(Phrase::NothingToShow)).color(ui.colors.muted);
            inset(container(text.fill(ui.start())).height(170.0))
        }
        Some(offers) => {
            let pieces = offers.iter().map(|offer| piece(app, offer)).collect();
            let rack = Rack::new(ui, pieces);
            let rest = if super::is_narrow(app) {
                NARROW_REST
            } else {
                REST
            };
            let room = (app.height() - rest).clamp(170.0, 360.0);
            container(
                List::new(ui, vec![(0, rack.into())])
                    .on(ui.colors.raised)
                    .shrink(),
            )
            .max_height(room)
            .into()
        }
    };
    let sound = {
        let on = app.settings.show.sound;
        let bead = Toggle::new(ui, on, change(Change::ShowSound(!on)));
        let title = Line::new(ui.say(Phrase::WithSound)).color(ui.colors.muted);
        let row = ui.row([title.into(), gap(), bead.into()]);
        container(row).padding([4.0, 0.0])
    };
    let options = choices(app).map(|(title, control)| {
        let title = Line::new(ui.say(title)).color(ui.colors.muted);
        if super::is_narrow(app) {
            let content = Column::new().push(title).push(control).align_x(ui.start());
            return container(content.width(Fill)).padding([4.0, 0.0]).into();
        }
        ui.row([title.into(), gap(), control]).into()
    });
    let content = Column::new()
        .push(Space::new().height(24.0))
        .push(inset(title))
        .push(Space::new().height(20.0))
        .push(body)
        .push(Space::new().height(10.0))
        .push(inset(Column::with_children(options).push(sound)))
        .push(Space::new().height(18.0))
        .width(WIDTH.min(app.width() - 40.0))
        .height(Shrink);
    Floating::new(content, Place::Pointer, ui.rtl(), &ui.colors)
        .key("showing")
        .veil(ui.colors.veil)
        .on_dismiss(Message::Dialog(dialog::Action::Close))
        .into()
}

fn inset<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).padding([0.0, SIDE]).width(Fill).into()
}

fn piece(app: &App, offer: &Offer) -> Piece<Message> {
    let mut hasher = DefaultHasher::new();
    offer.target.hash(&mut hasher);
    let is_numbered = offer.name.chars().all(|c| c.is_ascii_digit());
    let name = if is_numbered {
        i18n::tell(app.ui.lang, Phrase::ScreenNumber, &offer.name, "")
    } else {
        i18n::embed(&offer.name)
    };
    Piece {
        key: hasher.finish(),
        name,
        size: offer.size,
        picture: offer.preview.clone(),
        is_shown: app.show.shows.own.is_some() && app.show.target.as_ref() == Some(&offer.target),
        message: Message::Show(Action::Start(Target::clone(&offer.target))),
    }
}

/// What matters, how large, and how often. Works at once, also during a show.
fn choices(app: &App) -> [(Phrase, Element<'_, Message>); 3] {
    let ui = &app.ui;
    let show = &app.settings.show;
    [
        (Phrase::ShowFocus, focus(ui, show)),
        (Phrase::ShowHeight, height(ui, show)),
        (Phrase::ShowRate, rate(ui, show)),
    ]
}

fn focus<'a>(ui: &Ui, show: &Show) -> Element<'a, Message> {
    let choices = [
        (Phrase::Automatic, Focus::Automatic),
        (Phrase::FocusText, Focus::Text),
        (Phrase::FocusMotion, Focus::Motion),
    ];
    let choices = choices.map(|(phrase, focus)| {
        let message = change(Change::ShowFocus(focus));
        (ui.say(phrase), show.focus == focus, message)
    });
    segmented(ui, choices)
}

fn height<'a>(ui: &Ui, show: &Show) -> Element<'a, Message> {
    let choices = Show::HEIGHTS.map(|height| {
        let name = if height == 0 {
            ui.say(Phrase::AsItIs).to_owned()
        } else {
            height.to_string()
        };
        let message = change(Change::ShowHeight(height));
        (name, show.height == height, message)
    });
    segmented(ui, choices)
}

fn rate<'a>(ui: &Ui, show: &Show) -> Element<'a, Message> {
    let choices = Show::RATES.map(|rate| {
        let message = change(Change::ShowRate(rate));
        (rate.to_string(), show.rate == rate, message)
    });
    segmented(ui, choices)
}

fn encoded_by<'a>(ui: &Ui, show: &Show) -> Element<'a, Message> {
    let choices = [
        (Phrase::Automatic, EncodedBy::Automatic),
        (Phrase::TakesProcessor, EncodedBy::Processor),
        (Phrase::GraphicsAdapter, EncodedBy::Adapter),
    ];
    let choices = choices.map(|(phrase, maker)| {
        let message = change(Change::ShowEncodedBy(maker));
        (ui.say(phrase), show.encoded_by == maker, message)
    });
    segmented(ui, choices)
}

/// How soon a show is seen. There is nothing else to choose, no matter whose show it is.
pub(super) fn styles<'a>(
    ui: &Ui,
    chosen: Style,
    message: impl Fn(Style) -> Message,
) -> Element<'a, Message> {
    let choices = [Style::Automatic, Style::Quick, Style::Clear];
    let choices = choices.map(|style| (ui.say(style_name(style)), chosen == style, message(style)));
    segmented(ui, choices)
}

pub(super) const fn style_name(style: Style) -> Phrase {
    match style {
        Style::Automatic => Phrase::Automatic,
        Style::Quick => Phrase::StyleQuick,
        Style::Clear => Phrase::StyleClear,
    }
}

/// The page of the settings.
pub(super) fn page(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let show = &app.settings.show;
    let bitrates = Show::BITRATES.map(|megabits| {
        let name = if megabits == 0 {
            ui.say(Phrase::Automatic).to_owned()
        } else {
            megabits.to_string()
        };
        let message = change(Change::ShowBitrate(megabits));
        (name, show.bitrate == megabits, message)
    });
    let sound_bitrates = Show::SOUND_BITRATES.map(|kilobits| {
        let message = change(Change::ShowSoundBitrate(kilobits));
        let is_chosen = show.sound_bitrate == kilobits;
        (kilobits.to_string(), is_chosen, message)
    });
    // Elsewhere, only the processor does it.
    let encoded_by = cfg!(any(windows, target_os = "macos")).then(|| {
        setting(
            app,
            Phrase::ShowEncodedBy,
            Some(Phrase::ShowEncodedByHint),
            encoded_by(ui, show),
        )
    });
    let mut sections = vec![
        heading(ui, Phrase::ShowFocus, Some(Phrase::ShowFocusHint)),
        ui.row([focus(ui, show), gap()]).into(),
        setting(
            app,
            Phrase::ShowHeight,
            Some(Phrase::ShowHeightHint),
            height(ui, show),
        ),
        setting(app, Phrase::ShowRate, None, rate(ui, show)),
        setting(
            app,
            Phrase::ShowBitrate,
            Some(Phrase::ShowBitrateHint),
            segmented(ui, bitrates),
        ),
        setting(
            app,
            Phrase::ShowStyle,
            Some(Phrase::ShowStyleHint),
            styles(ui, show.style, |style| change(Change::ShowStyle(style))),
        ),
    ];
    sections.extend(encoded_by);
    sections.extend([
        toggle(
            ui,
            Phrase::ShowPointer,
            None,
            show.pointer,
            Change::ShowPointer,
        ),
        toggle(
            ui,
            Phrase::ShowSound,
            Some(Phrase::ShowSoundHint),
            show.sound,
            Change::ShowSound,
        ),
        setting(
            app,
            Phrase::ShowSoundBitrate,
            None,
            segmented(ui, sound_bitrates),
        ),
        toggle(
            ui,
            Phrase::PauseUnseen,
            Some(Phrase::PauseUnseenHint),
            show.pause_unseen,
            Change::PauseUnseen,
        ),
        toggle(
            ui,
            Phrase::HandOn,
            Some(Phrase::HandOnHint),
            show.hand_on,
            Change::HandOn,
        ),
    ]);
    sections
}
