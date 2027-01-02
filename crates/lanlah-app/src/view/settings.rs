//! The settings.
//!
//! They work like the conversations: the page that is open is the largest word in
//! the list, the line leads from there to what can be changed, and what has to be
//! confirmed stands at its end.

use std::path::PathBuf;
use std::sync::OnceLock;

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, Stack, container};
use iced::{Bottom, Fill, Size};
use lanlah_engine::settings::{Bridging, Clock, Density, Language, Made, Sheet, Theme, Wire};
use lanlah_engine::{Network, VERSION};

use super::{
    HEAD, INDENT, bridge, connections, desktop, field, filing, is_menu, is_narrow, is_tight,
    keeping, keys, menus, network_label, plugins, showing, sound, unfolds,
};
use crate::app::finding;
use crate::app::looks::Offered;
use crate::app::news::{self, Answer};
use crate::app::preferences::{Action, Change, Form, Page, next_scale};
use crate::app::{App, FieldName, Menu, Message, bridges, moving};
use crate::render::{self, Gpu, GpuKind};
use crate::ui::block::HEIGHT;
use crate::ui::controls::{
    SMALL, Side, button, decision, icon_button, lined, link, many, segmented, tip, word,
};
use crate::ui::field::{Draft, Enter};
use crate::ui::floating::{Floating, Place};
use crate::ui::flow::Flow;
use crate::ui::fold::named;
use crate::ui::grow::{Growth, Rank};
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{Key, List, Target, key_of};
use crate::ui::logo::Logo;
use crate::ui::pile::Pile;
use crate::ui::sample::{self, Sample};
use crate::ui::switchboard::{Contact, EDGE, FOOT, Socket, Switchboard};
use crate::ui::theme::{DISPLAY, MEDIUM, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::turn::Turn;
use crate::ui::wire::WIDTH;
use crate::ui::{Element, Ui, gap, icons};

/// Height of the field to search in.
const SEARCH: f32 = 48.0;

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub(super) fn view<'a>(app: &'a App, form: &'a Form) -> Element<'a, Message> {
    let ui = &app.ui;
    let close = Message::Preferences(Action::Close);
    let socket = Socket::default();
    let is_small = is_narrow(app);
    let everything: Element<'a, Message> = if !is_small {
        let pages = navigation(app, form, socket.clone());
        // As the page is drawn up, it seems to be the same line.
        Switchboard::new(ui, Some(pages), page(app, form), socket)
            .going_on()
            .into()
    } else if form.is_inside {
        socket.set(Contact::Title(HEAD));
        let title = Line::new(ui.say(form.page.title()))
            .size(size::LARGE)
            .at_least(size::TITLE)
            .font(DISPLAY);
        let back = Message::Preferences(Action::Leave);
        let content = Column::new()
            .push(leading(ui, back, Phrase::Back, title.fill(ui.start())))
            .push(page(app, form));
        Switchboard::new(ui, None, content.into(), socket).into()
    } else {
        navigation(app, form, socket)
    };
    let back = if is_small && form.is_inside {
        Message::Preferences(Action::Leave)
    } else {
        close
    };
    Floating::new(everything, Place::Cover, ui.rtl(), &ui.colors)
        .on_dismiss(back)
        .into()
}

/// A title with a button in front of it that leads back.
fn leading<'a>(ui: &Ui, back: Message, phrase: Phrase, title: Line) -> Element<'a, Message> {
    let icon = match (phrase, ui.rtl()) {
        (Phrase::Back, false) => icons::ARROW_LEFT,
        (Phrase::Back, true) => icons::ARROW_RIGHT,
        _ => icons::X,
    };
    let button = icon_button(ui, icon, 40.0).on_press(back);
    ui.row([tip(ui, button, ui.say(phrase), Side::Bottom), title.into()])
        .spacing(8.0)
        .height(HEAD)
        .padding(ui.pad(0.0, 24.0, 4.0, 14.0))
        .into()
}

/// Height of a page in the list, of the one that is open, and of the name of a group.
const ROW: f32 = 36.0;
const OPEN: f32 = 48.0;
const GROUP: f32 = 34.0;

/// The pages in groups, and what the user looks for among all settings. The one that is open is
/// the title of what is next to it.
fn navigation<'a>(app: &'a App, form: &'a Form, socket: Socket) -> Element<'a, Message> {
    let ui = &app.ui;
    let current = form.page;
    let is_small = is_narrow(app);
    let query = form.query.text();
    let is_searching = !query.trim().is_empty();
    let rows = if is_searching {
        results(ui, finding::find(&query, ui.lang))
    } else {
        pages(ui, (!is_small).then_some(current))
    };
    let plug = (!is_small && !is_searching).then_some(current as Key);
    if !is_small && is_searching {
        // The line begins at what is being looked for.
        socket.set(Contact::Row(HEAD + SEARCH - 4.0));
    }
    let mut list = List::new(ui, rows)
        .scope(Key::from(is_searching))
        .margin(4.0)
        .glides()
        .plug(plug, socket);
    if is_small && current != Page::Profile && !is_searching {
        // Whoever comes back finds the list the way it was.
        let (key, flash) = (current as Key, false);
        list = list.go(1, Target::Row { key, flash });
    }
    let title = Line::new(ui.say(Phrase::Settings)).color(ui.colors.muted);
    let close = Message::Preferences(Action::Close);
    let search = field(app, FieldName::Settings).map_or_else(gap, |field| {
        lined(ui, field.placeholder(ui.say(Phrase::SearchSettings))).into()
    });
    let icon = icons::SEARCH.view(18.0, ui.colors.muted);
    let search = ui.row([icon.into(), search]).spacing(12.0);
    Column::new()
        .push(leading(ui, close, Phrase::Close, title.fill(ui.start())))
        .push(search.height(SEARCH).padding(ui.pad(0.0, 24.0, 8.0, 22.0)))
        .push(list)
        .width(Fill)
        .height(Fill)
        .into()
}

/// Every page below the name of its group.
fn pages<'a>(ui: &Ui, current: Option<Page>) -> Vec<(Key, Element<'a, Message>)> {
    let mut rows = Vec::new();
    for (index, (group, pages)) in Page::GROUPS.into_iter().enumerate() {
        let name = Line::new(ui.say(group))
            .size(size::SMALL)
            .font(MEDIUM)
            .color(ui.colors.muted)
            .fill(ui.start());
        let name = container(name)
            .height(GROUP)
            .align_y(Bottom)
            .padding(ui.pad(0.0, 22.0, 5.0, 22.0));
        rows.push((Key::MAX - index as Key, name.into()));
        for page in pages {
            let is_current = current == Some(*page);
            let label = Line::new(ui.say(page.title()));
            let (label, height) = if is_current {
                // Not every language has a short word for everything.
                let label = label.font(DISPLAY).size(size::TITLE);
                (label.at_least(size::BODY), OPEN)
            } else {
                (label, ROW)
            };
            let color = if is_current {
                ui.colors.line
            } else {
                ui.colors.muted
            };
            let icon = container(page.icon().view(18.0, color)).center_x(22.0);
            let growth = Growth::default();
            let label = growth.name(ui, label.fill(ui.start()));
            let row = ui.row([icon.into(), label]);
            let row = Tile::new(row.spacing(13.0), Look::row(&ui.colors))
                .height(height)
                .padding([0.0, 22.0])
                .width(Fill)
                .on_press(Message::Preferences(Action::Open(*page)));
            let rank = if is_current { Rank::Open } else { Rank::Quiet };
            rows.push((*page as Key, growth.row(rank, row)));
        }
    }
    rows
}

/// What fits to what the user looks for, and on which page that is.
fn results<'a>(ui: &Ui, found: Vec<finding::Entry>) -> Vec<(Key, Element<'a, Message>)> {
    if found.is_empty() {
        let hint = Some(Phrase::NoSettingFound);
        return vec![(0, super::nothing(ui, Phrase::NoResults, hint))];
    }
    let rows = found.into_iter().map(|(page, title, _)| {
        let name = Line::new(ui.say(title)).fill(ui.start());
        let place = Line::new(ui.say(page.title()))
            .size(size::SMALL)
            .color(ui.colors.muted)
            .fill(ui.start());
        let texts = Column::new().push(name).push(place);
        let icon = container(page.icon().view(18.0, ui.colors.muted)).center_x(22.0);
        let row = ui.row([icon.into(), texts.into()]).spacing(13.0);
        let row = Tile::new(row, Look::row(&ui.colors))
            .height(52.0)
            .padding([0.0, 22.0])
            .width(Fill)
            .on_press(Message::Preferences(Action::Find(page, title)));
        (key_of((page as usize, title)), row.into())
    });
    rows.collect()
}

/// What can be changed, and at the end of the line what has to be confirmed.
fn page<'a>(app: &'a App, form: &'a Form) -> Element<'a, Message> {
    let ui = &app.ui;
    let sections = match form.page {
        Page::Profile => profile(app, form),
        Page::Appearance => appearance(app),
        Page::Chat => chat(app),
        Page::Notices => desktop::notices(app),
        Page::Files => filing::page(app),
        Page::Voice => sound::page(app),
        Page::Show => showing::page(app),
        Page::Keys => keys::page(app),
        Page::Graphics => graphics(app),
        Page::Network => network(app, form),
        Page::Storage => keeping::page(app),
        Page::Desktop => desktop::desktop(app),
        Page::Plugins => plugins::page(app),
        Page::About => about(app),
    };
    let sections = Pile::new().extend(sections).max_width(720.0);
    let content = container(sections)
        .width(Fill)
        .align_x(ui.start())
        .padding(ui.pad(30.0, EDGE, 80.0, INDENT));
    let list = List::page(ui, form.page as Key, content);
    // It comes from where its name stands in the list next to it.
    let list = Turn::new(ui, list, form.page as usize, form.page as usize);

    let next = match form.page {
        Page::Graphics if app.needs_restart() => Some((Phrase::RestartNow, Some(Message::Restart))),
        _ => None,
    };
    let foot = ui.row(next.map(|(phrase, message)| {
        let mut parts = vec![gap()];
        if phrase == Phrase::RestartNow {
            let why = Line::new(ui.say(Phrase::RestartNeeded)).color(ui.colors.muted);
            parts.push(why.into());
        }
        parts.push(button(ui, ui.say(phrase), message).into());
        ui.row(parts).spacing(22.0).into()
    }));
    let foot = container(foot)
        .width(Fill)
        .height(HEIGHT)
        .padding(ui.pad(0.0, EDGE, 0.0, INDENT));
    let content = Column::new()
        .push(list)
        .push(foot)
        .push(Space::new().height(FOOT - WIDTH / 2.0));
    Stack::new().push(content).width(Fill).height(Fill).into()
}

// --- Building blocks ----------------------------------------------------------

pub(super) type Sections<'a> = Vec<Element<'a, Message>>;

/// A title above settings that belong together.
pub(super) fn heading<'a>(ui: &Ui, title: Phrase, hint: Option<Phrase>) -> Element<'a, Message> {
    let line = Line::new(ui.say(title))
        .size(size::TITLE - 2.0)
        .font(DISPLAY)
        .fill(ui.start());
    let mut content = Column::new().push(line).spacing(2.0);
    if let Some(hint) = hint {
        content = content.push(ui.hint(hint));
    }
    let content = container(content).padding(iced::Padding::ZERO.top(30.0).bottom(8.0));
    named(title, content)
}

/// What a setting is called and does.
pub(super) fn texts<'a>(ui: &Ui, title: &str, hint: Option<&str>) -> Element<'a, Message> {
    // A long one goes on in the next line instead of being cut off.
    let title = ui.paragraph(title.to_owned(), size::BODY, ui.colors.ink);
    let mut texts = Column::new()
        .push(title.font(MEDIUM))
        .width(Fill)
        .align_x(ui.start());
    if let Some(hint) = hint {
        texts = texts.push(ui.paragraph(hint.to_owned(), size::SMALL, ui.colors.muted));
    }
    texts.into()
}

/// Room around a setting.
pub(super) fn spaced<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding([11.0, 0.0])
        .center_y(iced::Shrink)
        .into()
}

/// A setting with the control that changes it.
pub(super) fn setting<'a>(
    app: &App,
    title: Phrase,
    hint: Option<Phrase>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let hint = hint.map(|hint| ui.say(hint));
    named(title, beside(app, ui.say(title), hint, control))
}

/// The same for texts that are not among ours.
fn beside<'a>(
    app: &App,
    title: &str,
    hint: Option<&str>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let texts = texts(ui, title, hint);
    if is_tight(app) {
        let content = Column::new()
            .push(texts)
            .push(control)
            .spacing(6.0)
            .align_x(ui.start());
        return spaced(content);
    }
    spaced(ui.row([texts, control.into()]).spacing(24.0))
}

/// One of several things. A few of them stand next to the title, and more of them below it, on as
/// many lines as they need.
pub(super) fn choice<'a>(
    app: &App,
    title: Phrase,
    hint: Option<Phrase>,
    choices: impl IntoIterator<Item = (String, bool, Message)>,
) -> Element<'a, Message> {
    /// Letters that fit next to a title.
    const FEW: usize = 36;

    let ui = &app.ui;
    let choices: Vec<_> = choices.into_iter().collect();
    let letters = choices.iter().map(|(label, ..)| label.chars().count());
    if letters.sum::<usize>() <= FEW && !is_tight(app) {
        return setting(app, title, hint, segmented(ui, choices));
    }
    let content = Column::new()
        .push(texts(ui, ui.say(title), hint.map(|hint| ui.say(hint))))
        .push(many(ui, choices))
        .spacing(2.0)
        .align_x(ui.start());
    named(title, spaced(content))
}

pub(super) fn change(change: Change) -> Message {
    Message::Preferences(Action::Change(change))
}

/// A setting that is on or off.
pub(super) fn toggle<'a>(
    ui: &Ui,
    title: Phrase,
    hint: Option<Phrase>,
    on: bool,
    changed: fn(bool) -> Change,
) -> Element<'a, Message> {
    let texts = texts(ui, ui.say(title), hint.map(|hint| ui.say(hint)));
    let bead = Toggle::new(ui, on, change(changed(!on)));
    named(title, bead.beside(texts))
}

/// A text field with its name above it. What was written there is saved by itself, and it says so.
fn labelled<'a>(
    ui: &Ui,
    title: Phrase,
    is_saved: bool,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let small = |text| Line::new(ui.say(text)).size(size::SMALL);
    let label = small(title).color(ui.colors.muted).fill(ui.start());
    let saved = is_saved.then(|| {
        let icon = icons::CHECK.view(14.0, ui.colors.good);
        let text = small(Phrase::Saved).color(ui.colors.good);
        ui.row([icon.into(), text.into()]).spacing(5.0).into()
    });
    let head = [label.into()].into_iter().chain(saved);
    let content = Column::new()
        .push(ui.row(head).spacing(12.0))
        .push(control)
        .width(Fill);
    named(title, content)
}

// --- Pages --------------------------------------------------------------------

fn profile<'a>(app: &'a App, form: &Form) -> Sections<'a> {
    let ui = &app.ui;
    let is_saved = |field| form.saved == Some(field);
    let input = |name, placeholder: Phrase, lines, text_size| {
        field(app, name).map_or_else(gap, |field| {
            let field = field.placeholder(ui.say(placeholder)).size(text_size);
            let field = if lines > 1 {
                field.lines(Enter::Breaks, lines)
            } else {
                field
            };
            lined(ui, field).into()
        })
    };
    let written = app.draft(FieldName::Name).map(Draft::text);
    let letter = Letter::person(ui, &written.unwrap_or_default(), 104.0)
        .color(ui.colors.line)
        .standing(ui, Some(app.availability))
        .hug();
    let name = input(FieldName::Name, Phrase::YourNameHint, 1, size::TITLE);
    let head = ui
        .row([letter.into(), {
            let is_saved = is_saved(FieldName::Name);
            labelled(ui, Phrase::YourName, is_saved, name)
        }])
        .spacing(28.0)
        .align_y(Bottom);
    let about = input(FieldName::About, Phrase::AboutYouHint, 4, size::BODY);

    let id = app.me.to_string();
    let copy = icon_button(ui, icons::COPY, SMALL).on_press(Message::Copy(id.clone()));
    let id = ui
        .row([
            Line::new(id)
                .font(MONO)
                .size(size::SMALL)
                .fill(ui.start())
                .into(),
            tip(ui, copy, ui.say(Phrase::CopyId), Side::Top),
        ])
        .spacing(8.0);
    vec![
        head.into(),
        Space::new().height(26.0).into(),
        labelled(ui, Phrase::AboutYou, is_saved(FieldName::About), about),
        heading(ui, Phrase::YourId, Some(Phrase::YourIdHint)),
        id.into(),
        heading(
            ui,
            Phrase::AnotherComputer,
            Some(Phrase::AnotherComputerHint),
        ),
        ui.row([
            word(
                ui,
                ui.say(Phrase::TakeAlong),
                Some(Message::Moving(moving::Action::Pack)),
            )
            .into(),
            word(
                ui,
                ui.say(Phrase::BringAlong),
                Some(Message::Moving(moving::Action::Look)),
            )
            .into(),
            gap(),
        ])
        .spacing(26.0)
        .into(),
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
    let others = app.offered_languages();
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

    let languages = languages.map(|(label, is_chosen, message)| {
        let is_chosen = is_chosen && !others.iter().any(|(_, _, is_worn)| *is_worn);
        (label.to_owned(), is_chosen, message)
    });
    let others = others
        .into_iter()
        .map(|(made, label, is_worn)| (label, is_worn, change(Change::Translation(made))));
    let mut sections = vec![
        choice(
            app,
            Phrase::Language,
            None,
            languages.into_iter().chain(others),
        ),
        setting(app, Phrase::Theme, None, segmented(ui, themes)),
        choice(app, Phrase::SheetColor, None, sheets(app)),
        wires(app),
    ];
    sections.extend(fonts(app));
    sections.extend([
        Space::new().height(18.0).into(),
        setting(app, Phrase::Size, Some(Phrase::SizeHint), stepper(app)),
        setting(app, Phrase::Density, None, segmented(ui, densities)),
        setting(app, Phrase::ClockSetting, None, segmented(ui, clocks)),
    ]);
    sections.extend(movement(app));
    sections.extend([toggle(
        ui,
        Phrase::Everything,
        Some(Phrase::EverythingHint),
        look.details,
        Change::Everything,
    )]);
    sections
}

/// What moves, and when.
fn movement(app: &App) -> Sections<'_> {
    let (ui, look) = (&app.ui, &app.settings.appearance);
    vec![
        toggle(
            ui,
            Phrase::Motion,
            Some(Phrase::MotionHint),
            look.motion,
            Change::Motion,
        ),
        toggle(
            ui,
            Phrase::Opening,
            Some(Phrase::OpeningHint),
            look.opening,
            Change::Opening,
        ),
        #[cfg(windows)]
        toggle(
            ui,
            Phrase::Splash,
            Some(Phrase::SplashHint),
            look.splash,
            Change::Splash,
        ),
    ]
}

/// What a colour of the line is called.
fn wire_name(app: &App, wire: Wire) -> String {
    let phrase = match wire {
        Wire::Added => {
            // It has the name of the colours that it belongs to.
            let mut colours = app.offered_colours().into_iter();
            let worn = colours.find(|(_, _, is_worn)| *is_worn);
            return worn.map_or_else(String::new, |(_, label, _)| label);
        }
        Wire::Copper => Phrase::WireCopper,
        Wire::Silver => Phrase::WireSilver,
        Wire::Brass => Phrase::WireBrass,
        Wire::Cobalt => Phrase::WireCobalt,
        Wire::Jade => Phrase::WireJade,
        Wire::Rose => Phrase::WireRose,
        Wire::Turquoise => Phrase::WireTurquoise,
        Wire::Sky => Phrase::WireSky,
        Wire::Olive => Phrase::WireOlive,
        Wire::Clay => Phrase::WireClay,
        Wire::Purple => Phrase::WirePurple,
    };
    app.ui.say(phrase).to_owned()
}

/// Every colour the line can have, with the letter that others see in it.
fn wires(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let name = app.name(app.me);
    let added = app.worn.line(ui.colors.is_dark());
    // Without the colours that it belongs to, the line is the usual one.
    let chosen = match app.settings.appearance.wire {
        Wire::Added if added.is_none() => Wire::default(),
        chosen => chosen,
    };
    let own = Wire::ALL.map(|wire| (wire, ui.colors.wire(wire)));
    let all = added
        .map(|color| (Wire::Added, color))
        .into_iter()
        .chain(own);
    let pieces = all.map(|(wire, color)| {
        let letter = Letter::person(ui, &name, 23.0).width(sample::LENGTH);
        let piece = Column::new()
            .push(letter.grounded().color(color))
            .push(Sample::new(color, wire == chosen));
        let tile = Tile::new(piece, Look::default()).on_press(change(Change::Wire(wire)));
        // Below them there is nothing that could be covered.
        tip(ui, tile, wire_name(app, wire), Side::Bottom)
    });
    let pieces = Flow::new(ui, pieces.collect(), Size::new(10.0, 8.0));
    // Nobody else has the colours that a plugin brings along.
    let hint = if chosen == Wire::Added {
        Phrase::WireOnlyHere
    } else {
        Phrase::WireForAll
    };
    let hint = i18n::tell(ui.lang, hint, &wire_name(app, chosen), "");
    let title = Phrase::WireColor;
    let content = Column::new()
        .push(texts(ui, ui.say(title), Some(&hint)))
        .push(pieces)
        .spacing(10.0)
        .align_x(ui.start());
    named(title, spaced(content))
}

/// Fonts that plugins offer, or ours. Without any, there is nothing to choose.
fn fonts(app: &App) -> Option<Element<'_, Message>> {
    let offered = app.offered_fonts();
    if offered.is_empty() {
        return None;
    }
    let choices = with_ours(app, offered, Change::Fonts);
    Some(choice(app, Phrase::Fonts, None, choices))
}

/// Everything of a kind that plugins offer, behind what LANlah brings along.
pub(super) fn with_ours(
    app: &App,
    offered: Vec<Offered>,
    choose: fn(Option<Made>) -> Change,
) -> impl Iterator<Item = (String, bool, Message)> {
    let is_worn = offered.iter().any(|(_, _, is_worn)| *is_worn);
    let usual = app.ui.say(Phrase::AsUsual).to_owned();
    let ours = (usual, !is_worn, change(choose(None)));
    let offered = offered
        .into_iter()
        .map(move |(made, label, is_worn)| (label, is_worn, change(choose(Some(made)))));
    std::iter::once(ours).chain(offered)
}

/// The sheets are too much alike for samples, so they are chosen by name.
fn sheets(app: &App) -> impl Iterator<Item = (String, bool, Message)> {
    let ui = &app.ui;
    let offered = app.offered_colours();
    let is_added = offered.iter().any(|(_, _, is_worn)| *is_worn);
    let names = Sheet::ALL.map(|sheet| {
        let name = match sheet {
            Sheet::Verdigris => Phrase::SheetVerdigris,
            Sheet::Night => Phrase::SheetNight,
            Sheet::Umber => Phrase::SheetUmber,
            Sheet::Graphite => Phrase::SheetGraphite,
            Sheet::Black if ui.colors.is_dark() => Phrase::SheetBlack,
            Sheet::Black => Phrase::SheetWhite,
        };
        let is_chosen = app.settings.appearance.sheet == sheet && !is_added;
        (
            ui.say(name).to_owned(),
            is_chosen,
            change(Change::Sheet(sheet)),
        )
    });
    let offered = offered
        .into_iter()
        .map(|(made, label, is_worn)| (label, is_worn, change(Change::Colours(made))));
    names.into_iter().chain(offered)
}

/// Makes everything larger or smaller.
fn stepper(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let scale = app.settings.appearance.scale;
    let step = |icon, larger| {
        let next = next_scale(scale, larger).map(|scale| change(Change::Scale(scale)));
        icon_button(ui, icon, 36.0).on_press_maybe(next).into()
    };
    let label = Line::new(format!("{scale}%"))
        .size(size::LOUD)
        .font(DISPLAY)
        .fill(Horizontal::Center);
    ui.row([
        step(icons::MINUS, false),
        container(label).width(62.0).into(),
        step(icons::PLUS, true),
    ])
    .into()
}

fn chat(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let chat = &app.settings.chat;
    vec![
        toggle(
            ui,
            Phrase::EnterSends,
            Some(Phrase::EnterSendsHint),
            chat.enter_sends,
            Change::EnterSends,
        ),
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
        toggle(
            ui,
            Phrase::Controls,
            Some(Phrase::ControlsHint),
            chat.controls,
            Change::Controls,
        ),
    ]
}

fn graphics(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let graphics = &app.settings.graphics;
    let mut sections = vec![heading(
        ui,
        Phrase::GraphicsAdapter,
        Some(Phrase::GraphicsAdapterHint),
    )];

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
    let mut choices = Pile::new().push(automatic);
    match &app.adapters {
        None => {
            let text = Line::new(ui.say(Phrase::AdaptersLoading)).color(ui.colors.muted);
            choices = choices.push(container(text.fill(ui.start())).padding([12.0, 0.0]));
        }
        Some(adapters) => {
            let used = current.as_ref().map(|gpu| &gpu.adapter);
            let adapters = render::offered(adapters, [graphics.adapter.as_ref(), used]);
            choices = choices.extend(adapters.map(|gpu| {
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
    let is_open = is_menu(app, &Menu::Backend);
    let backend = ui
        .row([
            Line::new(label).font(MEDIUM).into(),
            unfolds(is_open).inherit(17.0).into(),
        ])
        .spacing(8.0);
    let backend = Tile::new(backend, Look::word(&ui.colors))
        .height(36.0)
        .centered()
        .selected(is_open)
        .on_press_at(|area| Message::OpenMenu(Menu::Backend, Place::Beside(area)));
    sections.extend([
        Space::new().height(18.0).into(),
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
            Phrase::FilmsOnCard,
            Some(Phrase::FilmsOnCardHint),
            graphics.films,
            Change::FilmsOnCard,
        ),
    ]);
    sections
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
    let kind = if is_used {
        format!("{kind} · {}", ui.say(Phrase::AdapterInUse))
    } else {
        kind
    };
    let (name_color, icon_color) = if is_chosen {
        (colors.line, colors.line)
    } else {
        (colors.ink, colors.muted)
    };
    let texts = Column::new()
        .push(
            Line::new(name.as_str())
                .size(size::LOUD)
                .font(NAME)
                .color(name_color)
                .fill(ui.start()),
        )
        .push(
            Line::new(kind)
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        );
    let mark = if is_chosen {
        colors.line
    } else {
        iced::Color::TRANSPARENT
    };
    let row = ui.row([
        container(icon.view(21.0, icon_color)).center_x(30.0).into(),
        texts.into(),
        icons::CHECK.view(21.0, mark).into(),
    ]);
    let tile = Tile::new(row.spacing(16.0), Look::row(colors))
        .height(62.0)
        .padding(ui.pad(0.0, 14.0, 0.0, 0.0))
        .width(Fill)
        .on_press(message);
    named(name, tile)
}

fn network<'a>(app: &'a App, form: &'a Form) -> Sections<'a> {
    let ui = &app.ui;
    let settings = &app.settings.network;
    let mut sections = vec![
        toggle(
            ui,
            Phrase::Visible,
            Some(Phrase::VisibleHint),
            settings.visible,
            Change::Visible,
        ),
        heading(ui, Phrase::Networks, Some(Phrase::NetworksHint)),
    ];
    if app.networks.is_empty() {
        let text = Line::new(ui.say(Phrase::NoNetworks))
            .color(ui.colors.muted)
            .fill(ui.start());
        sections.push(text.into());
    } else {
        sections.extend(app.networks.iter().map(|network| attached(app, network)));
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
        lined(ui, field.placeholder(ui.say(Phrase::AddressHint))).into()
    });
    let entry = ui
        .row([input, word(ui, ui.say(Phrase::Add), add).into()])
        .spacing(18.0);
    sections.extend(settings.manual.iter().map(|address| {
        let forget = change(Change::ForgetAddress(address.clone()));
        let remove = icon_button(ui, icons::TRASH_2, 32.0).on_press(forget);
        let row = ui.row([
            Line::new(i18n::isolate(address))
                .font(MEDIUM)
                .fill(ui.start())
                .into(),
            tip(ui, remove, ui.say(Phrase::Remove), Side::Top),
        ]);
        named(address, row.height(44.0))
    }));
    sections.push(named(Phrase::Add, entry));

    sections.push(heading(ui, Phrase::Speed, None));
    let limits = lanlah_engine::settings::Network::UPLOADS.map(|megabits| {
        let name = if megabits == 0 {
            ui.say(Phrase::Automatic).to_owned()
        } else {
            megabits.to_string()
        };
        let message = change(Change::SendLimit(megabits));
        (name, settings.upload == megabits, message)
    });
    sections.push(setting(
        app,
        Phrase::SendLimit,
        Some(Phrase::SendLimitHint),
        segmented(ui, limits),
    ));

    sections.extend(others(app));

    sections.push(heading(ui, Phrase::Ports, None));
    sections.push(ports(app, form));

    sections.push(heading(ui, Phrase::Time, None));
    sections.push(toggle(
        ui,
        Phrase::CommonTime,
        Some(Phrase::CommonTimeHint),
        settings.common_time,
        Change::CommonTime,
    ));
    if settings.common_time {
        let text = ui.paragraph(own_clock(ui), size::SMALL + 0.5, ui.colors.muted);
        sections.push(text.into());
    }
    sections
}

/// Whether people in different networks can reach each other through this computer, and what has
/// been decided about some of them.
fn others(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let settings = &app.settings.network;
    let ways = [
        (Bridging::Ask, Phrase::BridgingAsk),
        (Bridging::Always, Phrase::Always),
        (Bridging::Never, Phrase::Never),
    ];
    let ways = ways.map(|(way, phrase)| {
        let message = change(Change::Bridging(way));
        (ui.say(phrase), settings.bridging == way, message)
    });
    let mut sections = vec![
        heading(ui, Phrase::Bridging, Some(Phrase::BridgingHint)),
        spaced(segmented(ui, ways)),
    ];
    if settings.bridging == Bridging::Never {
        return sections;
    }
    let limits = [0, 1, 2, 5, 10, 20].map(|megabits| {
        let name = if megabits == 0 {
            ui.say(Phrase::NoLimit).to_owned()
        } else {
            megabits.to_string()
        };
        let message = change(Change::BridgeLimit(megabits));
        (name, settings.bridge_limit == megabits, message)
    });
    sections.push(setting(
        app,
        Phrase::BridgeLimit,
        Some(Phrase::BridgeLimitHint),
        segmented(ui, limits),
    ));
    let decided = settings.decided_bridges();
    sections.extend(decided.map(|(between, allows)| {
        let act = |action| Message::Bridge(action);
        let names = Line::new(bridge::say(app, Phrase::BridgePair, between));
        let decide = act(bridges::Action::Decide(between, !allows));
        let remove = icon_button(ui, icons::TRASH_2, 32.0);
        let remove = remove.on_press(act(bridges::Action::Forget(between)));
        let names = names.font(MEDIUM).fill(ui.start());
        let row = ui.row([
            Toggle::new(ui, allows, decide).beside(names).into(),
            tip(ui, remove, ui.say(Phrase::Remove), Side::Top),
        ]);
        named(between, row.spacing(18.0).height(44.0))
    }));
    sections
}

/// What is known about the clock of this computer.
fn own_clock(ui: &Ui) -> String {
    let shift = ui.time.shift();
    let phrase = match shift {
        _ if !ui.time.is_sure() => Phrase::ClockIsUnknown,
        0 => Phrase::ClockAgrees,
        1.. => Phrase::ClockIsBehind,
        _ => Phrase::ClockIsAhead,
    };
    let span = i18n::span(ui.lang, shift.unsigned_abs());
    let mut text = i18n::tell(ui.lang, phrase, &span, "");
    if ui.time.is_sure() && i18n::may_be_the_zone(shift.unsigned_abs()) {
        text = format!("{text} {}", ui.say(Phrase::ZoneIsWrong));
    }
    text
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
    let row = ui.row([
        container(icon.view(20.0, ui.colors.muted))
            .center_x(30.0)
            .into(),
        texts.into(),
    ]);
    let toggle = Toggle::new(ui, is_used, flip).beside(row.spacing(16.0));
    named(&network.name, toggle)
}

fn ports<'a>(app: &'a App, form: &Form) -> Element<'a, Message> {
    let ui = &app.ui;
    let input = |name, title| {
        let field = field(app, name).map_or_else(gap, |field| lined(ui, field).into());
        labelled(ui, title, form.saved == Some(name), field)
    };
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
    Column::new()
        .push(ui.row(fields).spacing(28.0))
        .push(hints)
        .spacing(12.0)
        .into()
}

fn about(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let version = format!("{} {}", ui.say(Phrase::Version), i18n::isolate(VERSION));
    let names = Column::new()
        .push(
            Line::new("LANlah")
                .size(size::LARGE)
                .font(DISPLAY)
                .fill(ui.start()),
        )
        .push(Line::new(version).color(colors.muted).fill(ui.start()));
    let head = ui.row([Logo::new(ui, 56.0).into(), names.into()]);
    let head = head.spacing(20.0);
    let row = |title: Phrase, value: String, message| {
        let open = word(ui, ui.say(Phrase::OpenFolder), Some(message));
        let texts = texts(ui, ui.say(title), Some(&i18n::isolate(&value)));
        named(title, spaced(ui.row([texts, open.into()]).spacing(24.0)))
    };
    let source = Message::OpenLink(REPOSITORY.to_owned());
    let licenses = licenses().map(|file| {
        let name = LICENSES.to_owned();
        let open = Message::OpenLink(file.display().to_string());
        row(Phrase::Licenses, name, open)
    });
    let mut sections: Sections<'_> = vec![
        head.into(),
        Space::new().height(20.0).into(),
        ui.paragraph(ui.say(Phrase::License), size::BODY, colors.muted)
            .into(),
        Space::new().height(14.0).into(),
        row(Phrase::SourceCode, REPOSITORY.to_owned(), source),
    ];
    sections.extend(licenses);
    sections.extend(versions(app));
    sections.extend(moment(app));
    sections.push(heading(ui, Phrase::Thanks, None));
    sections.push(ui.paragraph(CREDITS, size::SMALL, colors.muted).into());
    sections
}

/// Whether there is a newer version, and who may say so.
fn versions(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let versions = &app.settings.versions;
    let see = Message::News(news::Action::Open);
    let see = link(ui, ui.say(Phrase::WhatsNew), Some(see));
    let (texts, next) = if let Some(news) = app.news() {
        let update = Message::News(news::Action::Update);
        let (label, update) = super::changes::step(app, update);
        let get = decision(ui, None, label, false, update);
        (texts(ui, &app.describe_news(news), None), get)
    } else {
        let answer = match app.news.answer {
            _ if app.news.is_asking => Phrase::Looking,
            Answer::Newest(_) => Phrase::IsNewest,
            Answer::Silence => Phrase::GithubIsSilent,
            Answer::None => Phrase::CheckHint,
        };
        let check = Message::News(news::Action::Check);
        let check = (!app.news.is_asking).then_some(check);
        let title = ui.say(Phrase::CheckForUpdates);
        let texts = texts(ui, title, Some(ui.say(answer)));
        (
            texts,
            decision(ui, None, ui.say(Phrase::CheckNow), false, check),
        )
    };
    let row = if is_tight(app) {
        let next = ui.row([see.into(), next.into(), gap()]).spacing(24.0);
        let content = Column::new().push(texts).push(next).spacing(6.0);
        spaced(content.align_x(ui.start()))
    } else {
        spaced(ui.row([texts, see.into(), next.into()]).spacing(24.0))
    };
    let row = named(Phrase::CheckNow, row);
    let mut sections = vec![heading(ui, Phrase::NewVersions, None), row];
    sections.extend([
        toggle(
            ui,
            Phrase::VersionsNearby,
            Some(Phrase::VersionsNearbyHint),
            versions.nearby,
            Change::VersionsNearby,
        ),
        toggle(
            ui,
            Phrase::VersionsOnline,
            Some(Phrase::VersionsOnlineHint),
            versions.checks,
            Change::VersionsOnline,
        ),
    ]);
    sections
}

/// How much of the processor and of the memory LANlah needs, once that is known.
pub(super) fn load(app: &App) -> Option<String> {
    let share = f64::from(app.load.share()?) * 100.0;
    let memory = i18n::bytes(app.load.memory()?);
    let share = i18n::isolate(&format!("{share:.1} %"));
    Some(format!("{share} · {memory}"))
}

/// What LANlah takes from this computer at the moment.
fn moment(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let row = |phrase: Phrase, value: String| {
        let title = Line::new(ui.say(phrase)).fill(ui.start());
        let value = Line::new(value).color(ui.colors.muted);
        let row = ui.row([title.into(), value.into()]).spacing(24.0);
        named(phrase, row.height(32.0))
    };
    let unknown = || "…".to_owned();
    let share = app.load.share().map(|share| f64::from(share) * 100.0);
    let share = share.map(|share| i18n::isolate(&format!("{share:.1} %")));
    let (up, down) = app.traffic();
    let connected = app.people.values();
    let connected = connected.filter(|person| person.connection.is_some());
    let connected = i18n::number(connected.count() as u64);
    vec![
        heading(ui, Phrase::Takes, Some(Phrase::TakesHint)),
        row(Phrase::TakesProcessor, share.unwrap_or_else(unknown)),
        row(
            Phrase::TakesMemory,
            app.load.memory().map_or_else(unknown, i18n::bytes),
        ),
        row(Phrase::YouSend, connections::speed(up)),
        row(Phrase::YouReceive, connections::speed(down)),
        row(Phrase::Connections, connected),
        row(
            Phrase::RunningFor,
            i18n::duration(app.load.time().as_secs()),
        ),
    ]
}

/// What the packages call the file with the licenses of everything that LANlah is made
/// of, see `packaging/licenses.py`.
const LICENSES: &str = "THIRD-PARTY-LICENSES.txt";

/// Where that file is, if there is one.
fn licenses() -> Option<&'static PathBuf> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| {
        let program = std::env::current_exe().ok()?;
        let folder = program.parent()?;
        // Next to the program on Windows, in its bundle on macOS, and on Linux where
        // everybody puts such things.
        ["", "../Resources", "../share/doc/lanlah"]
            .map(|place| folder.join(place).join(LICENSES))
            .into_iter()
            .find(|file| file.is_file())
    })
    .as_ref()
}

/// What others have made. Twemoji asks to be mentioned, the rest deserves it.
const CREDITS: &str = "\u{2066}IBM Plex (IBM), Kufam (Wael Morcos, Artur Schmal), Noto Emoji \
     (Google), Twemoji (jdecked and contributors, CC BY 4.0), Lucide, iced, wgpu, quinn, SQLite, \
     Opus, WebRTC, DPDFNet (Ceva), libaom, rav1d, Rust\u{2069}";
