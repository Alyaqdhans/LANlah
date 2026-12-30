//! The settings for notices, and for how LANlah gets along with the rest of the desktop.

use iced::widget::Space;
use lanlah_engine::settings::Wording;

use super::settings::{Sections, change, heading, setting, spaced, toggle};
use crate::app::preferences::{Action, Change};
use crate::app::{App, Message};
use crate::ui::controls::{button, segmented};
use crate::ui::i18n::Phrase;
use crate::ui::theme::size;

/// What the user is told about.
pub(super) fn notices(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let notices = &app.settings.notices;
    let wordings = [
        (Phrase::WordingEverything, Wording::Everything),
        (Phrase::WordingSender, Wording::Sender),
        (Phrase::WordingNothing, Wording::Nothing),
    ]
    .map(|(phrase, wording)| {
        (
            ui.say(phrase),
            notices.wording == wording,
            change(Change::Wording(wording)),
        )
    });
    let switch =
        |title, hint, on, changed: fn(bool) -> Change| toggle(ui, title, Some(hint), on, changed);
    let hint = ui.paragraph(ui.say(Phrase::NoticesHint), size::BODY, ui.colors.muted);
    let trial = button(
        ui,
        ui.say(Phrase::ShowNotice),
        Some(Message::Preferences(Action::TryNotice)),
    );
    vec![
        spaced(hint),
        switch(
            Phrase::Messages,
            Phrase::NoticeMessagesHint,
            notices.messages,
            Change::NoticeMessages,
        ),
        setting(app, Phrase::NoticeWording, None, segmented(ui, wordings)),
        switch(
            Phrase::NoticeCalls,
            Phrase::NoticeCallsHint,
            notices.calls,
            Change::NoticeCalls,
        ),
        switch(
            Phrase::NoticeVoices,
            Phrase::NoticeVoicesHint,
            notices.voices,
            Change::NoticeVoices,
        ),
        switch(
            Phrase::NoticeOthers,
            Phrase::NoticeOthersHint,
            notices.others,
            Change::NoticeOthers,
        ),
        switch(
            Phrase::NoticeSound,
            Phrase::NoticeSoundHint,
            notices.sound,
            Change::NoticeSound,
        ),
        Space::new().height(14.0).into(),
        setting(
            app,
            Phrase::NoticeTrialTitle,
            Some(Phrase::NoticeTrialHint),
            trial,
        ),
    ]
}

/// What happens besides the window.
pub(super) fn desktop(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let desktop = &app.settings.desktop;
    let closing = [(Phrase::GoesOn, true), (Phrase::QuitsToo, false)].map(|(phrase, stays)| {
        (
            ui.say(phrase),
            app.stays() == stays,
            change(Change::Stays(stays)),
        )
    });
    let is_mac = cfg!(target_os = "macos");
    let icon = if is_mac {
        Phrase::IconInBar
    } else {
        Phrase::IconAtClock
    };
    let icon_hint = if desktop.icon && !app.desktop.has_place {
        Phrase::IconHasNoPlace
    } else {
        Phrase::IconHint
    };
    let mut sections = Vec::new();
    if let Some(starts) = app.desktop.starts {
        sections.push(heading(ui, Phrase::StartTitle, None));
        sections.push(toggle(
            ui,
            Phrase::Autostart,
            Some(Phrase::AutostartHint),
            starts,
            Change::Autostart,
        ));
    }
    if app.desktop.starts == Some(true) {
        sections.push(toggle(
            ui,
            Phrase::StartHidden,
            Some(Phrase::StartHiddenHint),
            desktop.hidden,
            Change::StartHidden,
        ));
    }
    sections.extend([
        heading(ui, Phrase::WindowTitle, None),
        setting(
            app,
            Phrase::WhenClosed,
            Some(Phrase::WhenClosedHint),
            segmented(ui, closing),
        ),
        toggle(ui, icon, Some(icon_hint), desktop.icon, Change::Icon),
    ]);
    sections
}
