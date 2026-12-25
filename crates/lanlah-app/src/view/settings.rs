//! The settings.

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Center, Color, Fill, Shrink};
use lanlah_engine::settings::{Accent, Clock, Density, Language, Theme};
use lanlah_engine::{Network, VERSION};

use super::welcome::hues;
use super::{action, field, is_narrow, menus, network_label};
use crate::app::preferences::{Action, Change, Form, Page, next_scale};
use crate::app::{App, FieldName, Menu, Message};
use crate::render::{self, Gpu, GpuKind};
use crate::ui::avatar::Avatar;
use crate::ui::controls::{
    HEIGHT, Side, Tone, boxed, button, card, icon_button, segmented, switch, tip,
};
use crate::ui::field::Enter;
use crate::ui::floating::{Floating, Place};
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::theme::{MEDIUM, MONO, SEMIBOLD, accent_colors, radius, readable_on, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, Ui, filled, gap, icons};

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub(super) fn view<'a>(app: &'a App, form: &'a Form) -> Element<'a, Message> {
    let ui = &app.ui;
    let close = Message::Preferences(Action::Close);
    let title = Line::new(ui.say(form.page.title()))
        .size(size::HEADING)
        .font(SEMIBOLD);
    let button = icon_button(ui, icons::X, 36.0).on_press(close.clone());
    let header = ui
        .row([
            title.fill(ui.start()).into(),
            tip(ui, button, ui.say(Phrase::Close), Side::Bottom),
        ])
        .padding(ui.pad(20.0, 20.0, 12.0, 28.0));

    let sections = match form.page {
        Page::Profile => profile(app, form),
        Page::Appearance => appearance(app),
        Page::Chat => chat(app),
        Page::Graphics => graphics(app),
        Page::Network => network(app, form),
        Page::About => about(app),
    };
    let sections = Column::with_children(sections)
        .spacing(14.0)
        .max_width(660.0);
    let page = container(sections)
        .width(Fill)
        .align_x(ui.start())
        .padding([8.0, 28.0]);
    let list = List::page(ui, form.page as u64, page).margin(6.0);
    let content = Column::new()
        .push(header)
        .push(list)
        .width(Fill)
        .height(Fill);

    let surface = ui.colors.surface;
    let everything = container(ui.row([navigation(app, form.page), content.into()]))
        .width(Fill)
        .height(Fill)
        .style(move |_| container::background(surface));
    Floating::new(everything, Place::Cover, ui.rtl())
        .on_dismiss(close)
        .into()
}

const fn page_icon(page: Page) -> Icon {
    match page {
        Page::Profile => icons::USER,
        Page::Appearance => icons::PALETTE,
        Page::Chat => icons::MESSAGE_CIRCLE,
        Page::Graphics => icons::GPU,
        Page::Network => icons::NETWORK,
        Page::About => icons::INFO,
    }
}

fn navigation(app: &App, current: Page) -> Element<'_, Message> {
    let ui = &app.ui;
    let window = ui.colors.window;
    let is_small = is_narrow(app);
    let entries = Page::ALL.into_iter().map(|page| {
        let open = Message::Preferences(Action::Open(page));
        if is_small {
            let button = icon_button(ui, page_icon(page), 38.0);
            let button = button.selected(page == current).on_press(open);
            let side = if ui.rtl() { Side::Left } else { Side::Right };
            return tip(ui, button, ui.say(page.title()), side);
        }
        action(ui, page_icon(page), page.title(), open)
            .selected(page == current)
            .into()
    });
    let mut content = Column::new().spacing(2.0);
    if !is_small {
        let title = Line::new(ui.say(Phrase::Settings))
            .font(SEMIBOLD)
            .color(ui.colors.muted);
        content = content.push(container(title.fill(ui.start())).padding([10.0, 10.0]));
    }
    container(content.extend(entries))
        .width(if is_small { 58.0 } else { 220.0 })
        .height(Fill)
        .padding([14.0, 10.0])
        .style(move |_| container::background(window))
        .into()
}

// --- Building blocks ----------------------------------------------------------

type Sections<'a> = Vec<Element<'a, Message>>;

/// Related settings in a box, with a line between them.
fn section<'a>(
    ui: &Ui,
    rows: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut content = Column::new();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            content = content.push(ui.divider());
        }
        content = content.push(container(row).padding([13.0, 16.0]));
    }
    card(ui, content).into()
}

/// A title above a box.
fn heading<'a>(ui: &Ui, title: Phrase, hint: Option<Phrase>) -> Element<'a, Message> {
    let line = Line::new(ui.say(title))
        .size(size::TITLE - 1.0)
        .font(SEMIBOLD)
        .fill(ui.start());
    let mut content = Column::new().push(line);
    if let Some(hint) = hint {
        content = content.push(ui.hint(hint));
    }
    container(content)
        .padding(iced::Padding::from([0.0, 2.0]).top(8.0))
        .into()
}

/// What a setting is called and does.
fn texts<'a>(ui: &Ui, title: &str, hint: Option<&str>) -> Element<'a, Message> {
    let mut texts = Column::new()
        .push(Line::new(title).font(MEDIUM).fill(ui.start()))
        .width(Fill);
    if let Some(hint) = hint {
        texts = texts.push(ui.paragraph(hint.to_owned(), size::SMALL, ui.colors.muted));
    }
    texts.into()
}

/// A setting with the control that changes it.
fn setting<'a>(
    app: &App,
    title: Phrase,
    hint: Option<Phrase>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let texts = texts(ui, ui.say(title), hint.map(|hint| ui.say(hint)));
    if is_narrow(app) {
        return Column::new()
            .push(texts)
            .push(control)
            .spacing(8.0)
            .align_x(ui.start())
            .into();
    }
    ui.row([texts, control.into()]).spacing(18.0).into()
}

fn change(change: Change) -> Message {
    Message::Preferences(Action::Change(change))
}

/// A setting that is on or off.
fn toggle<'a>(
    ui: &Ui,
    title: Phrase,
    hint: Option<Phrase>,
    on: bool,
    changed: fn(bool) -> Change,
) -> Element<'a, Message> {
    let texts = texts(ui, ui.say(title), hint.map(|hint| ui.say(hint)));
    ui.row([texts, switch(ui, on, change(changed(!on)))])
        .spacing(18.0)
        .into()
}

/// A text field with its name above it.
fn labelled<'a>(
    ui: &Ui,
    title: Phrase,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let label = Line::new(ui.say(title))
        .size(size::SMALL)
        .font(MEDIUM)
        .color(ui.colors.muted);
    Column::new()
        .push(label.fill(ui.start()))
        .push(control)
        .spacing(6.0)
        .width(Fill)
        .into()
}

// --- Pages --------------------------------------------------------------------

fn profile<'a>(app: &'a App, form: &'a Form) -> Sections<'a> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = form.name.text();
    let about = form.about.text();
    let preview = Column::new()
        .push(
            Line::new(name.as_str())
                .size(size::TITLE)
                .font(SEMIBOLD)
                .fill(ui.start()),
        )
        .push(ui.paragraph(about, size::SMALL, colors.muted));
    let picture = Avatar::person(colors, &name, app.hue(app.me), 64.0);
    let preview = ui.row([picture.into(), preview.into()]).spacing(16.0);

    let boxed_field = |name, placeholder: Phrase, lines| {
        field(app, name).map_or_else(gap, |field| {
            let field = field.placeholder(ui.say(placeholder));
            let field = if lines > 1 {
                field.lines(Enter::Breaks, lines)
            } else {
                field
            };
            boxed(ui, field).into()
        })
    };
    let name = boxed_field(FieldName::Name, Phrase::YourNameHint, 1);
    let about = boxed_field(FieldName::About, Phrase::AboutYouHint, 4);
    let is_new = form.has_new_profile(&app.settings);
    let save = is_new.then_some(Message::Preferences(Action::SaveProfile));
    let fields = Column::new()
        .push(labelled(ui, Phrase::YourName, name))
        .push(labelled(ui, Phrase::AboutYou, about))
        .push(ui.row([
            gap(),
            button(ui, Tone::Primary, ui.say(Phrase::Save), save).into(),
        ]))
        .spacing(14.0);

    let id = app.me.to_string();
    let copy = icon_button(ui, icons::COPY, 30.0).on_press(Message::Copy(id.clone()));
    let identity = Column::new()
        .push(texts(
            ui,
            ui.say(Phrase::YourId),
            Some(ui.say(Phrase::YourIdHint)),
        ))
        .push(
            ui.row([
                Line::new(id)
                    .font(MONO)
                    .size(size::SMALL)
                    .fill(ui.start())
                    .into(),
                tip(ui, copy, ui.say(Phrase::CopyId), Side::Top),
            ])
            .spacing(8.0),
        )
        .spacing(6.0);
    vec![
        section(
            ui,
            [
                preview.into(),
                labelled(ui, Phrase::YourColor, hues(app, 26.0)),
            ],
        ),
        section(ui, [fields.into()]),
        section(ui, [identity.into()]),
    ]
}

fn appearance(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let look = &app.settings.appearance;
    let themes = [
        (Phrase::ThemeSystem, Theme::System),
        (Phrase::ThemeLight, Theme::Light),
        (Phrase::ThemeDark, Theme::Dark),
    ]
    .map(|(phrase, theme)| {
        (
            ui.say(phrase),
            look.theme == theme,
            change(Change::Theme(theme)),
        )
    });
    // A language is always written in itself, so that everybody finds theirs.
    let languages = [
        (ui.say(Phrase::LanguageSystem), Language::System),
        ("English", Language::English),
        ("العربية", Language::Arabic),
    ]
    .map(|(label, language)| {
        (
            label,
            look.language == language,
            change(Change::Language(language)),
        )
    });
    let densities = [
        (Phrase::DensityComfortable, Density::Comfortable),
        (Phrase::DensityCompact, Density::Compact),
    ]
    .map(|(phrase, density)| {
        (
            ui.say(phrase),
            look.density == density,
            change(Change::Density(density)),
        )
    });
    let clocks = [
        (Phrase::Clock12, Clock::TwelveHours),
        (Phrase::Clock24, Clock::TwentyFourHours),
    ]
    .map(|(phrase, clock)| {
        (
            ui.say(phrase),
            look.clock == clock,
            change(Change::Clock(clock)),
        )
    });

    vec![
        section(
            ui,
            [
                setting(app, Phrase::Theme, None, segmented(ui, themes)),
                setting(app, Phrase::AccentColor, None, accents(app)),
            ],
        ),
        section(
            ui,
            [
                setting(app, Phrase::Language, None, segmented(ui, languages)),
                setting(app, Phrase::ClockSetting, None, segmented(ui, clocks)),
            ],
        ),
        section(
            ui,
            [
                setting(app, Phrase::Size, Some(Phrase::SizeHint), stepper(app)),
                setting(app, Phrase::Density, None, segmented(ui, densities)),
            ],
        ),
    ]
}

fn accents(app: &App) -> Element<'_, Message> {
    const DOT: f32 = 26.0;

    let ui = &app.ui;
    let dots = Accent::ALL.map(|accent| {
        let (on_light, on_dark) = accent_colors(accent);
        let color = if ui.colors.dark { on_dark } else { on_light };
        let is_chosen = app.settings.appearance.accent == accent;
        let mark = if is_chosen {
            readable_on(color)
        } else {
            Color::TRANSPARENT
        };
        let look = Look {
            idle: Some(color),
            radius: DOT / 2.0,
            ..Look::default()
        };
        Tile::new(icons::CHECK.view(DOT * 0.6, mark), look)
            .width(DOT)
            .height(DOT)
            .centered()
            .on_press(change(Change::Accent(accent)))
            .into()
    });
    ui.row(dots).spacing(7.0).into()
}

/// Makes everything larger or smaller.
fn stepper(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let scale = app.settings.appearance.scale;
    let step = |icon, larger| {
        let next = next_scale(scale, larger).map(|scale| change(Change::Scale(scale)));
        icon_button(ui, icon, HEIGHT - 8.0)
            .on_press_maybe(next)
            .into()
    };
    let label = Line::new(format!("{scale}%"))
        .font(MEDIUM)
        .fill(Horizontal::Center);
    let row = ui.row([
        step(icons::MINUS, false),
        container(label).width(52.0).into(),
        step(icons::PLUS, true),
    ]);
    container(row)
        .padding(4.0)
        .style(filled(ui.colors.raised, radius::MEDIUM, None))
        .into()
}

fn chat(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let chat = &app.settings.chat;
    vec![
        section(
            ui,
            [toggle(
                ui,
                Phrase::EnterSends,
                Some(Phrase::EnterSendsHint),
                chat.enter_sends,
                Change::EnterSends,
            )],
        ),
        section(
            ui,
            [
                toggle(
                    ui,
                    Phrase::ReadReceipts,
                    Some(Phrase::ReadReceiptsHint),
                    chat.read_receipts,
                    Change::ReadReceipts,
                ),
                toggle(
                    ui,
                    Phrase::TypingNotices,
                    Some(Phrase::TypingNoticesHint),
                    chat.typing_notices,
                    Change::TypingNotices,
                ),
            ],
        ),
    ]
}

fn graphics(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let graphics = &app.settings.graphics;
    let mut sections = Vec::new();
    if app.needs_restart() {
        sections.push(restart(ui));
    }
    sections.push(heading(
        ui,
        Phrase::GraphicsAdapter,
        Some(Phrase::GraphicsAdapterHint),
    ));

    let current = render::current();
    let hint = ui.say(Phrase::AdapterAutomaticHint).to_owned();
    let automatic = adapter(
        ui,
        icons::SPARKLES,
        ui.say(Phrase::AdapterAutomatic).to_owned(),
        hint,
        graphics.adapter.is_none(),
        false,
        change(Change::Adapter(None)),
    );
    let mut choices = Column::new().push(automatic).spacing(8.0);
    match &app.adapters {
        None => {
            let text = Line::new(ui.say(Phrase::AdaptersLoading)).color(ui.colors.muted);
            choices = choices.push(container(text.fill(ui.start())).padding([8.0, 2.0]));
        }
        Some(adapters) => {
            choices = choices.extend(adapters.iter().map(|gpu| {
                let is_used = current
                    .as_ref()
                    .is_some_and(|c| render::same_adapter(&c.adapter, &gpu.adapter));
                let is_chosen = graphics
                    .adapter
                    .as_ref()
                    .is_some_and(|chosen| render::same_adapter(chosen, &gpu.adapter));
                offered(ui, gpu, is_chosen, is_used)
            }));
        }
    }
    sections.push(choices.into());

    let label = menus::backend_label(ui, graphics.backend);
    let look = Look {
        idle: Some(ui.colors.raised),
        ..Look::outlined(&ui.colors)
    };
    let backend = ui
        .row([
            Line::new(label).font(MEDIUM).into(),
            icons::CHEVRON_DOWN.view(16.0, ui.colors.muted).into(),
        ])
        .spacing(8.0);
    let backend = Tile::new(backend, look)
        .height(HEIGHT)
        .padding([0.0, 12.0])
        .centered()
        .selected(matches!(app.menu, Some((Menu::Backend, _))))
        .on_press_at(|area| Message::OpenMenu(Menu::Backend, Place::Beside(area)));
    sections.push(section(
        ui,
        [
            setting(
                app,
                Phrase::GraphicsBackend,
                Some(Phrase::GraphicsBackendHint),
                backend,
            ),
            toggle(
                ui,
                Phrase::Vsync,
                Some(Phrase::VsyncHint),
                graphics.vsync,
                Change::Vsync,
            ),
            toggle(
                ui,
                Phrase::Antialiasing,
                None,
                graphics.antialiasing,
                Change::Antialiasing,
            ),
        ],
    ));
    sections
}

/// Says that a restart is necessary and offers it.
fn restart<'a>(ui: &Ui) -> Element<'a, Message> {
    let colors = &ui.colors;
    let text = Line::new(ui.say(Phrase::RestartNeeded))
        .font(MEDIUM)
        .fill(ui.start());
    let now = button(
        ui,
        Tone::Primary,
        ui.say(Phrase::RestartNow),
        Some(Message::Restart),
    );
    let content = ui
        .row([
            icons::ROTATE_CCW.view(18.0, colors.accent_text).into(),
            text.into(),
            now.into(),
        ])
        .spacing(12.0);
    container(content)
        .padding(ui.pad(10.0, 10.0, 10.0, 16.0))
        .style(filled(colors.accent_soft, radius::LARGE, None))
        .into()
}

fn offered<'a>(ui: &Ui, gpu: &Gpu, is_chosen: bool, is_used: bool) -> Element<'a, Message> {
    let (icon, kind) = match gpu.kind {
        GpuKind::Dedicated => (icons::ZAP, Phrase::AdapterDedicated),
        GpuKind::Integrated => (icons::LEAF, Phrase::AdapterIntegrated),
        GpuKind::Virtual => (icons::APP_WINDOW, Phrase::AdapterVirtual),
        GpuKind::Software => (icons::CPU, Phrase::AdapterSoftware),
    };
    let choose = change(Change::Adapter(Some(gpu.adapter.clone())));
    let name = i18n::isolate(&gpu.adapter.name);
    adapter(
        ui,
        icon,
        name,
        ui.say(kind).to_owned(),
        is_chosen,
        is_used,
        choose,
    )
}

/// A graphics adapter that can be chosen.
fn adapter<'a>(
    ui: &Ui,
    icon: Icon,
    name: String,
    kind: String,
    is_chosen: bool,
    is_used: bool,
    message: Message,
) -> Element<'a, Message> {
    let colors = &ui.colors;
    let tint = if is_chosen {
        colors.accent_text
    } else {
        colors.muted
    };
    let texts = Column::new()
        .push(Line::new(name).font(MEDIUM).fill(ui.start()))
        .push(
            Line::new(kind)
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        );
    let mut parts = vec![icon.view(20.0, tint).into(), texts.into()];
    if is_used {
        let label = Line::new(ui.say(Phrase::AdapterInUse))
            .size(size::TINY)
            .font(MEDIUM);
        let label = container(label.color(colors.success))
            .padding([2.0, 8.0])
            .style(filled(
                colors.success.scale_alpha(0.14),
                radius::SMALL,
                None,
            ));
        parts.push(label.into());
    }
    let mark = if is_chosen {
        colors.accent_text
    } else {
        Color::TRANSPARENT
    };
    parts.push(icons::CHECK.view(18.0, mark).into());
    let look = Look {
        idle: Some(colors.raised.scale_alpha(0.55)),
        hovered: Some(colors.raised),
        border: Some(if is_chosen {
            colors.accent
        } else {
            colors.border
        }),
        radius: radius::LARGE,
        ..Look::default()
    };
    Tile::new(ui.row(parts).spacing(14.0), look)
        .padding([11.0, 16.0])
        .width(Fill)
        .on_press(message)
        .into()
}

fn network<'a>(app: &'a App, form: &'a Form) -> Sections<'a> {
    let ui = &app.ui;
    let settings = &app.settings.network;
    let mut sections = vec![
        section(
            ui,
            [toggle(
                ui,
                Phrase::Visible,
                Some(Phrase::VisibleHint),
                settings.visible,
                Change::Visible,
            )],
        ),
        heading(ui, Phrase::Networks, Some(Phrase::NetworksHint)),
    ];
    if app.networks.is_empty() {
        let text = Line::new(ui.say(Phrase::NoNetworks))
            .color(ui.colors.muted)
            .fill(ui.start());
        sections.push(section(ui, [text.into()]));
    } else {
        sections.push(section(
            ui,
            app.networks.iter().map(|network| attached(app, network)),
        ));
    }

    sections.push(heading(
        ui,
        Phrase::KnownAddresses,
        Some(Phrase::KnownAddressesHint),
    ));
    let add = form
        .new_address()
        .map(|_| Message::Preferences(Action::AddAddress));
    let input = field(app, FieldName::Address).map_or_else(gap, |field| {
        boxed(ui, field.placeholder(ui.say(Phrase::AddressHint))).into()
    });
    let entry = ui
        .row([
            input,
            button(ui, Tone::Plain, ui.say(Phrase::Add), add).into(),
        ])
        .spacing(8.0);
    let known = settings.manual.iter().map(|address| {
        let forget = change(Change::ForgetAddress(address.clone()));
        let remove = icon_button(ui, icons::TRASH_2, 30.0).on_press(forget);
        ui.row([
            icons::MAP_PIN.view(17.0, ui.colors.muted).into(),
            Line::new(i18n::isolate(address))
                .font(MEDIUM)
                .fill(ui.start())
                .into(),
            tip(ui, remove, ui.say(Phrase::Remove), Side::Top),
        ])
        .spacing(12.0)
        .into()
    });
    sections.push(section(ui, known.chain([entry.into()])));

    sections.push(heading(ui, Phrase::Ports, None));
    sections.push(section(ui, [ports(app, form)]));
    sections
}

/// A network this computer is attached to.
fn attached<'a>(app: &App, network: &Network) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_used = !app.settings.network.ignored.contains(&network.name);
    let icon = match network.kind {
        lanlah_engine::NetworkKind::Local | lanlah_engine::NetworkKind::Loopback => icons::ROUTER,
        lanlah_engine::NetworkKind::Virtual => icons::APP_WINDOW,
        _ => icons::GLOBE,
    };
    let address = i18n::isolate(&network.address.to_string());
    let label = network_label(ui, network.kind);
    let about = if label == network.name {
        address
    } else {
        format!("{label} · {address}")
    };
    let tint = if is_used {
        ui.colors.accent_text
    } else {
        ui.colors.faint
    };
    let texts = Column::new()
        .push(
            Line::new(i18n::embed(&network.name))
                .font(MEDIUM)
                .fill(ui.start()),
        )
        .push(
            Line::new(about)
                .size(size::SMALL)
                .color(ui.colors.muted)
                .fill(ui.start()),
        );
    let flip = change(Change::Network(network.name.clone(), !is_used));
    ui.row([
        icon.view(20.0, tint).into(),
        texts.into(),
        switch(ui, is_used, flip),
    ])
    .spacing(14.0)
    .into()
}

fn ports<'a>(app: &'a App, form: &'a Form) -> Element<'a, Message> {
    let ui = &app.ui;
    let input = |name, title| {
        let field = field(app, name).map_or_else(gap, |field| boxed(ui, field).into());
        labelled(ui, title, field)
    };
    let save = form
        .new_ports(&app.settings)
        .map(|_| Message::Preferences(Action::SavePorts));
    let listening = format!("{} {}", ui.say(Phrase::ListeningOn), app.port);
    let fields = [
        input(FieldName::Port, Phrase::ConnectionPort),
        input(FieldName::DiscoveryPort, Phrase::DiscoveryPort),
    ];
    let hints = Column::new()
        .push(
            Line::new(listening)
                .size(size::SMALL)
                .color(ui.colors.muted)
                .fill(ui.start()),
        )
        .push(ui.hint(Phrase::DiscoveryPortHint));
    let save = button(ui, Tone::Primary, ui.say(Phrase::Save), save);
    Column::new()
        .push(ui.row(fields).spacing(14.0))
        .push(ui.row([hints.into(), save.into()]).spacing(14.0))
        .spacing(12.0)
        .into()
}

fn about(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let version = format!("{} {}", ui.say(Phrase::Version), i18n::isolate(VERSION));
    let head = Column::new()
        .push(logo(56.0))
        .push(Space::new().height(12.0))
        .push(ui.centered("LANlah", size::HEADING, SEMIBOLD, colors.text))
        .push(ui.centered(version, size::BODY, crate::ui::theme::SANS, colors.muted))
        .push(ui.centered(
            ui.say(Phrase::License),
            size::SMALL,
            crate::ui::theme::SANS,
            colors.faint,
        ))
        .align_x(Center)
        .width(Fill);
    let open = |message| button(ui, Tone::Plain, ui.say(Phrase::OpenFolder), Some(message));
    let source = ui
        .row([
            texts(
                ui,
                ui.say(Phrase::SourceCode),
                Some(&i18n::isolate(REPOSITORY)),
            ),
            open(Message::OpenLink(REPOSITORY.to_owned())).into(),
        ])
        .spacing(18.0);
    let folder = i18n::isolate(&app.paths.data().display().to_string());
    let data = ui
        .row([
            texts(ui, ui.say(Phrase::DataFolder), Some(&folder)),
            open(Message::OpenDataFolder).into(),
        ])
        .spacing(18.0);
    vec![
        container(head).height(Shrink).padding([10.0, 0.0]).into(),
        section(ui, [source.into(), data.into()]),
    ]
}

/// The logo as it is on the desktop.
fn logo<'a>(size: f32) -> Element<'a, Message> {
    iced::widget::image(crate::ui::logo())
        .width(size)
        .height(size)
        .into()
}
