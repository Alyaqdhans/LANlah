//! What is on screen.
//!
//! Every function in here turns a part of the [`App`] into widgets. Nothing in
//! here changes anything.

mod conversation;
mod details;
mod dialogs;
mod menus;
mod post;
mod settings;
mod sidebar;
mod welcome;

use iced::widget::{Column, Space, Stack, container};
use iced::{Color, Fill, Shrink};
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Conversation, Kind, NetworkKind, Person};

use crate::app::{App, FieldName, Menu, Message, Tone};
use crate::ui::avatar::Avatar;
use crate::ui::controls::sheet;
use crate::ui::field::Field;
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::theme::{MEDIUM, radius, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, icons};

/// Below this width, the details of a conversation lie above it.
const WIDE: f32 = 1020.0;
/// Below this width, the list and the conversation take turns.
const NARROW: f32 = 640.0;
/// Height of the bar above a conversation.
const HEADER: f32 = 60.0;

/// The whole window.
pub(crate) fn root(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let main = if app.is_new() {
        welcome::view(app)
    } else {
        main(app)
    };
    let mut layers = vec![main];

    if app.shows_details && app.width() < WIDE && app.current().is_some() {
        layers.push(
            Floating::new(details::view(app), Place::Edge, ui.rtl())
                .scrim(ui.colors.scrim)
                .on_dismiss(Message::Talk(crate::app::Talk::ToggleDetails))
                .into(),
        );
    }
    if let Some(form) = &app.form {
        layers.push(settings::view(app, form));
    }
    if let Some(dialog) = &app.dialog {
        layers.push(dialogs::view(app, dialog));
    }
    if let Some((menu, place)) = &app.menu {
        layers.push(menus::view(app, menu, *place));
    }
    if !app.toasts.is_empty() {
        layers.push(toasts(app));
    }

    let colors = ui.colors;
    let everything = container(Stack::with_children(layers))
        .width(Fill)
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(colors.surface.into()),
            text_color: Some(colors.text),
            ..container::Style::default()
        });
    #[cfg(feature = "remote")]
    let everything = Element::new(crate::remote::Puppet::new(everything.into(), app.window));
    everything.into()
}

fn is_narrow(app: &App) -> bool {
    app.width() < NARROW
}

fn main(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    if is_narrow(app) {
        let is_talking = app.current().is_some();
        return if is_talking {
            conversation::view(app)
        } else {
            sidebar::view(app, Fill)
        };
    }
    let mut parts = vec![sidebar::view(app, sidebar::WIDTH), conversation::view(app)];
    if app.shows_details && app.width() >= WIDE && app.current().is_some() {
        parts.push(ui.vertical_divider());
        parts.push(details::view(app));
    }
    ui.row(parts).height(Fill).into()
}

/// Short notes in the corner where reading ends.
fn toasts(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let toasts = app.toasts.iter().map(|toast| {
        let (icon, color) = match toast.tone {
            Tone::Good => (icons::CIRCLE_CHECK, colors.success),
            Tone::Bad => (icons::CIRCLE_ALERT, colors.danger),
        };
        let content = ui
            .row([
                icon.view(18.0, color).into(),
                Line::new(&*toast.text).font(MEDIUM).into(),
            ])
            .spacing(10.0);
        let look = Look {
            radius: radius::LARGE,
            ..Look::default()
        };
        let tile = Tile::new(content, look)
            .padding([11.0, 16.0])
            .on_press(Message::DismissToast(toast.id));
        sheet(ui, tile).into()
    });
    container(Column::with_children(toasts).spacing(8.0).align_x(ui.end()))
        .width(Fill)
        .height(Fill)
        .align_x(ui.end())
        .align_y(iced::Bottom)
        .padding(18.0)
        .into()
}

/// A text field with what all of them have in common. Without a draft there is
/// nothing to edit and nothing is shown.
fn field(app: &App, name: FieldName) -> Option<Field<'_, Message>> {
    let field = Field::new(app.draft(name)?, app.ui.rtl(), app.ui.field())
        .id(name.id())
        .on_edit(Message::Edited(name))
        .on_submit(Message::Submitted(name))
        .on_menu(move |at| Message::OpenMenu(Menu::Field(name), Place::At(at)));
    Some(field)
}

/// The colour that stands for an availability.
fn status_color(ui: &Ui, availability: Option<Availability>) -> Color {
    match availability {
        Some(Availability::Online) => ui.colors.success,
        Some(Availability::Idle) => ui.colors.warning,
        Some(Availability::Busy) => ui.colors.danger,
        Some(Availability::Hidden) | None => ui.colors.faint,
    }
}

/// The name of an availability.
const fn availability_phrase(availability: Option<Availability>) -> Phrase {
    match availability {
        Some(Availability::Online) => Phrase::Online,
        Some(Availability::Idle) => Phrase::Idle,
        Some(Availability::Busy) => Phrase::Busy,
        Some(Availability::Hidden) => Phrase::Hidden,
        None => Phrase::Offline,
    }
}

/// Whether somebody can be reached, or when that was last the case.
fn availability_text(ui: &Ui, person: Option<&Person>) -> String {
    let availability = person.and_then(Person::availability);
    match person {
        Some(person) if availability.is_none() && person.last_seen.as_millis() > 0 => {
            format!(
                "{} {}",
                ui.say(Phrase::LastSeen),
                i18n::ago(ui.lang, person.last_seen)
            )
        }
        _ => ui.say(availability_phrase(availability)).to_owned(),
    }
}

/// What a kind of network is called.
const fn network_label(ui: &Ui, kind: NetworkKind) -> &'static str {
    match kind {
        NetworkKind::Loopback => ui.say(Phrase::KindLoopback),
        NetworkKind::Local => ui.say(Phrase::KindLocal),
        NetworkKind::Tailscale => "Tailscale",
        NetworkKind::ZeroTier => "ZeroTier",
        NetworkKind::Tunnel => ui.say(Phrase::KindTunnel),
        NetworkKind::Radmin => "Radmin VPN",
        NetworkKind::Hamachi => "Hamachi",
        NetworkKind::Virtual => ui.say(Phrase::KindVirtual),
    }
}

/// Something to do, as a row in a menu or panel.
fn action<'a>(ui: &Ui, icon: Icon, phrase: Phrase, message: Message) -> Tile<'a, Message> {
    let colors = &ui.colors;
    choice(
        ui,
        icon.view(17.0, colors.muted),
        ui.say(phrase),
        colors.text,
    )
    .on_press(message)
}

/// Something to do that destroys something.
fn dangerous_action<'a>(
    ui: &Ui,
    icon: Icon,
    phrase: Phrase,
    message: Message,
) -> Tile<'a, Message> {
    let danger = ui.colors.danger;
    choice(ui, icon.view(17.0, danger), ui.say(phrase), danger).on_press(message)
}

/// A row with something in front of its label.
fn choice<'a>(
    ui: &Ui,
    front: impl Into<Element<'a, Message>>,
    label: &str,
    color: Color,
) -> Tile<'a, Message> {
    let label = Line::new(label).font(MEDIUM).color(color).fill(ui.start());
    Tile::new(
        ui.row([front.into(), label.into()]).spacing(11.0),
        Look::row(&ui.colors),
    )
    .height(34.0)
    .padding([0.0, 10.0])
    .width(Fill)
}

/// Somebody's picture.
fn avatar(app: &App, peer: PeerId, size: f32) -> Avatar {
    Avatar::person(&app.ui.colors, &app.name(peer), app.hue(peer), size)
}

/// Somebody's picture with a dot that says whether they are around. `behind` is
/// the colour of the surface it lies on.
fn avatar_with_status(app: &App, peer: PeerId, size: f32, behind: Color) -> Avatar {
    let availability = if peer == app.me {
        Some(app.availability)
    } else {
        app.people.get(&peer).and_then(Person::availability)
    };
    let dot = availability.map(|_| status_color(&app.ui, availability));
    avatar(app, peer, size).status(dot, behind, app.ui.rtl())
}

/// The picture of a conversation.
fn conversation_avatar(app: &App, conversation: &Conversation, size: f32, behind: Color) -> Avatar {
    match &conversation.kind {
        Kind::Direct(peer) => avatar_with_status(app, *peer, size, behind),
        Kind::Group { name, emblem, .. } => {
            let hue = group_hue(conversation);
            Avatar::group(&app.ui.colors, name, emblem, hue, size)
        }
    }
}

/// A hue that stays the same for a group.
fn group_hue(conversation: &Conversation) -> u16 {
    let bytes = conversation.id.as_bytes();
    u16::from_le_bytes([bytes[0], bytes[1]]) % 360
}

/// Says that there is nothing to see, and what to do about it.
fn nothing<'a>(ui: &Ui, icon: Icon, title: Phrase, hint: Option<Phrase>) -> Element<'a, Message> {
    let colors = &ui.colors;
    let mut content = Column::new()
        .push(icon.view(30.0, colors.faint))
        .push(Space::new().height(6.0))
        .push(ui.centered(ui.say(title), size::BODY, MEDIUM, colors.muted))
        .align_x(iced::Center)
        .spacing(4.0);
    if let Some(hint) = hint {
        let font = crate::ui::theme::SANS;
        content = content.push(ui.centered(ui.say(hint), size::SMALL, font, colors.faint));
    }
    container(content)
        .center_x(Fill)
        .height(Shrink)
        .padding([28.0, 20.0])
        .into()
}
