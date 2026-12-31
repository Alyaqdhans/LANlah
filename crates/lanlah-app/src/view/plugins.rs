//! Plugins: the page about them in the settings, the question whether to add one, and their
//! panels.

use std::collections::BTreeMap;
use std::path::Path;

use iced::widget::{Column, Space, container};
use iced::{Center, Fill, Shrink, Top};
use lanlah_engine::settings::{Made, Noise};
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::id::ConversationId;
use lanlah_plugins::manifest::{Button, Manifest};
use lanlah_plugins::needs::{Extent, Grants, Need};
use lanlah_plugins::types::{LogLevel, Spot};
use lanlah_plugins::{Candidate, Mood, Program, Request, Resident, Source};

use super::drawn::Drawn;
use super::settings::{Sections, change, choice, heading, texts};
use super::{entry, is_narrow, market};
use crate::app::looks::Offered;
use crate::app::market::Action as Market;
use crate::app::plugins::{Action, Stage};
use crate::app::preferences::Change;
use crate::app::{App, Menu, Message};
use crate::ui::controls::{SMALL, Side, danger, decision, icon_button, link, tip, word};
use crate::ui::floating::Place;
use crate::ui::flow::Flow;
use crate::ui::fold::{Fold, named};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::pile::Pile;
use crate::ui::theme::{DISPLAY, MEDIUM, MONO, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::turn::Turn;
use crate::ui::{Element, Ui, gap, icons};

/// Width of a panel.
pub(super) const PANEL: f32 = 380.0;
/// How far everything about a plugin stands behind its name.
pub(super) const BEHIND: f32 = 46.0;
/// Notes of a plugin that are shown.
const NOTES: usize = 40;

/// The icon that a plugin has chosen, or the usual one.
pub(super) fn icon(name: Option<&String>) -> Icon {
    name.and_then(|name| icons::named(name))
        .unwrap_or(icons::PUZZLE)
}

/// A button of a plugin in a menu.
pub(super) fn deed<'a>(
    app: &App,
    plugin: &PluginId,
    button: &Button,
    spot: Spot,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let front = icon(button.icon.as_ref()).view(18.0, ui.colors.muted);
    let label = button.label.say(ui.lang.code());
    let act = Action::Act(plugin.clone(), button.name.clone(), spot);
    entry(ui, front, label, ui.colors.ink)
        .on_press(Message::Plugins(act))
        .into()
}

/// What a plugin or a program can do once that is allowed.
pub(super) fn need(ui: &Ui, need: Need, web: &[&str]) -> String {
    let phrase = match need {
        Need::People => Phrase::NeedPeople,
        Need::Chats => Phrase::NeedChats,
        Need::Groups => Phrase::NeedGroups,
        Need::Read => Phrase::NeedRead,
        Need::Write => Phrase::NeedWrite,
        Need::Voice => Phrase::NeedVoice,
        Need::Shows => Phrase::NeedShows,
        Need::Files => Phrase::NeedFiles,
        Need::Notify => Phrase::NeedNotify,
        Need::Clipboard => Phrase::NeedClipboard,
        Need::Settings => Phrase::NeedSettings,
        Need::Web => {
            let servers: Vec<_> = web.iter().map(|server| i18n::isolate(server)).collect();
            let servers = i18n::list(ui.lang, &servers);
            return ui.say(Phrase::NeedWeb).replace("{a}", &servers);
        }
        Need::ChangeSent => Phrase::NeedChangeSent,
        Need::ChangeShown => Phrase::NeedChangeShown,
        Need::OwnVoice => Phrase::NeedOwnVoice,
    };
    ui.say(phrase).to_owned()
}

fn servers(manifest: &Manifest) -> Vec<&str> {
    manifest.web.iter().map(String::as_str).collect()
}

/// What something is about, and more about it below, on as many lines as that takes.
fn about<'a>(ui: &Ui, title: &str, hint: &str) -> Element<'a, Message> {
    let title = ui.paragraph(title, size::BODY, ui.colors.ink).font(MEDIUM);
    let hint = ui.paragraph(i18n::embed(hint), size::SMALL, ui.colors.muted);
    Column::new()
        .push(title)
        .push(hint)
        .width(Fill)
        .align_x(ui.start())
        .into()
}

/// Where something is. A long path can go on in the next line after every folder.
fn path(path: &Path) -> String {
    let path = path.display().to_string();
    i18n::isolate(&path.replace('\\', "\\\u{200b}").replace('/', "/\u{200b}"))
}

/// A title with less weight than that of a section.
pub(super) fn small<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    let line = Line::new(ui.say(phrase)).size(size::SMALL);
    let line = line.color(ui.colors.muted).fill(ui.start());
    container(line)
        .padding(iced::Padding::ZERO.top(12.0).bottom(2.0))
        .into()
}

// --- The page in the settings -------------------------------------------------------------------

pub(super) fn page(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let is_open = app.market.is_open;
    let below = if is_open { market::list(app) } else { own(app) };
    let below = Pile::new().extend(below).width(Fill);
    vec![
        ui.paragraph(ui.say(Phrase::PluginsHint), size::BODY, ui.colors.muted)
            .into(),
        Space::new().height(12.0).into(),
        market::turn(app),
        Space::new().height(14.0).into(),
        Turn::new(ui, below, is_open, usize::from(is_open)).into(),
    ]
}

/// The plugins that are here, and what else has to do with them.
fn own(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let add = Message::Plugins(Action::Search { follows: false });
    let row = ui.row([word(ui, ui.say(Phrase::AddPlugin), Some(add)).into(), gap()]);
    let mut sections: Sections<'_> = vec![
        named(Phrase::AddPlugin, row),
        Space::new().height(10.0).into(),
    ];
    if app.plugins.residents.is_empty() {
        let title = Line::new(ui.say(Phrase::NoPlugins));
        let title = title.size(size::LOUD).font(DISPLAY).color(ui.colors.muted);
        sections.push(named(Phrase::NoPlugins, title.fill(ui.start())));
        let hint = ui.hint(Phrase::NoPluginsHint);
        sections.push(named(Phrase::NoPluginsHint, hint));
    }
    let residents = app.plugins.residents.iter();
    sections.extend(residents.map(|resident| self::resident(app, resident)));
    sections.extend(programs(app));
    sections.push(heading(
        ui,
        Phrase::ForAuthors,
        Some(Phrase::ForAuthorsHint),
    ));
    let follow = Message::Plugins(Action::Search { follows: true });
    let guide = Message::OpenLink(GUIDE.to_owned());
    let row = ui.row([
        word(ui, ui.say(Phrase::FollowFolder), Some(follow)).into(),
        link(ui, ui.say(Phrase::HowToWrite), Some(guide)).into(),
        gap(),
    ]);
    sections.push(named(Phrase::FollowFolder, row.spacing(26.0)));
    sections
}

/// Where the interface for plugins is explained.
const GUIDE: &str = "https://alyaqdhans.github.io/LANlah/make/your-first-plugin/";

/// How a plugin is doing, in a word.
const fn mood(mood: &Mood) -> Phrase {
    match mood {
        Mood::Off => Phrase::PluginOff,
        Mood::Busy => Phrase::PluginBusy,
        Mood::Here(_) => Phrase::PluginRuns,
        Mood::Quiet => Phrase::PluginReady,
        Mood::Broken(_) => Phrase::PluginBroken,
    }
}

/// A plugin: what it is called and whether it runs. More of it unrolls below that.
fn resident<'a>(app: &'a App, resident: &'a Resident) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let lang = ui.lang.code();
    let manifest = &resident.manifest;
    let is_open = app.plugins.unfolded.as_ref() == Some(&resident.id);
    let is_broken = matches!(resident.mood, Mood::Broken(_));
    let is_on = resident.mood != Mood::Off;
    let color = if is_open { colors.line } else { colors.ink };
    let status = if is_broken { colors.bad } else { colors.muted };
    let version = i18n::isolate(&manifest.version);
    let line = format!("{version} · {}", ui.say(mood(&resident.mood)));
    let texts = Column::new()
        .push(
            Line::new(manifest.name.say(lang))
                .size(size::LOUD)
                .font(NAME)
                .color(color)
                .fill(ui.start()),
        )
        .push(
            Line::new(i18n::in_order(ui.lang, &line))
                .size(size::SMALL)
                .color(status)
                .fill(ui.start()),
        );
    let id = &resident.id;
    let mark = if is_broken {
        icons::TRIANGLE_ALERT.view(20.0, colors.bad)
    } else {
        let color = if is_open { colors.line } else { colors.muted };
        icon(manifest.icon.as_ref()).view(20.0, color)
    };
    let unfold = ui.row([container(mark).center_x(30.0).into(), texts.into()]);
    let unfold = Tile::new(unfold.spacing(16.0), Look::row(colors))
        .height(62.0)
        .width(Fill)
        .on_press(Message::Plugins(Action::Unfold(id.clone())));
    let switch = Message::Plugins(Action::Switch(id.clone(), !is_on));
    // Whatever does harm stays off.
    let switch = app.harm(resident).is_none().then_some(switch);
    let toggle = switch.map(|switch| Toggle::new(ui, is_on, switch).into());
    let head = ui
        .row(std::iter::once(unfold.into()).chain(toggle))
        .spacing(14.0);
    let more = is_open.then(|| {
        let padding = ui.pad(0.0, 0.0, 18.0, BEHIND);
        container(more(app, resident)).padding(padding)
    });
    named(id, Column::new().push(head).push(Fold::new(more)))
}

/// Fetches the newer version of a plugin, if there is one.
fn newer<'a>(app: &App, resident: &Resident) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let offer = app.update_for(resident)?;
    let is_coming = app.market.coming.contains(&offer.id);
    let label = if is_coming {
        ui.say(Phrase::PluginComing).to_owned()
    } else {
        let version = i18n::isolate(&offer.version);
        i18n::tell(ui.lang, Phrase::UpdateTo, &version, "")
    };
    let get = Message::Market(Market::Get(offer.id.clone()));
    Some(decision(ui, None, label, false, (!is_coming).then_some(get)).into())
}

/// Everything about a plugin that the user has a look at.
fn more<'a>(app: &'a App, resident: &'a Resident) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let lang = ui.lang.code();
    let (id, manifest) = (&resident.id, &resident.manifest);
    let mut content = Pile::new().spacing(4.0).width(Fill).align_x(ui.start());
    if let Mood::Broken(why) = &resident.mood {
        let why = ui.paragraph(i18n::isolate(why), size::SMALL + 0.5, colors.bad);
        let again = Message::Plugins(Action::StartAgain(id.clone()));
        content = content
            .push(why)
            .push(word(ui, ui.say(Phrase::StartAgain), Some(again)));
    }
    if let Some(harm) = app.harm(resident) {
        let why = harm.why.say(lang);
        let why = i18n::tell(ui.lang, Phrase::PluginHarmful, manifest.name.say(lang), why);
        content = content.push(ui.paragraph(why, size::SMALL + 0.5, colors.bad));
    }
    content = content.push(newer(app, resident));
    content = content.push(ui.paragraph(manifest.about.say(lang), size::BODY, colors.ink));
    let author = i18n::embed(&manifest.author);
    let author = i18n::tell(ui.lang, Phrase::MadeBy, &author, "");
    content = content.push(ui.paragraph(author, size::SMALL, colors.muted));

    if !manifest.needs.is_empty() {
        content = content.push(small(ui, Phrase::MayDo));
        let needs = manifest.needs.iter();
        content = content.extend(needs.map(|(need, why)| {
            let extent = resident.grants.extent(*need);
            let title = self::need(ui, *need, &servers(manifest));
            allowed(app, id, *need, extent, &title, why.say(lang))
        }));
    }
    if let Some(page) = &manifest.page {
        let stage = Stage::Page(id.clone(), page.name.clone());
        if let Some((stage, canvas)) = app.plugins.stage(&stage) {
            let drawn = Drawn {
                app,
                stage,
                canvas,
                is_open: true,
            };
            let title = Line::new(page.label.say(lang)).size(size::SMALL);
            let title = title.color(colors.muted).fill(ui.start());
            content = content
                .push(Space::new().height(8.0))
                .push(title)
                .extend(drawn.show());
        }
    }
    content = content.extend(brings(app, resident));
    if matches!(resident.mood, Mood::Here(_)) && !manifest.panel.is_empty() {
        let panels = manifest.panel.iter().map(|panel| {
            let (id, name) = (id.clone(), panel.name.clone());
            let label = panel.label.say(lang);
            let front = icon(panel.icon.as_ref()).inherit(17.0);
            let label = Line::new(label).font(MEDIUM);
            let label = ui.row([front.into(), label.into()]).spacing(9.0);
            Tile::new(label, Look::word(&ui.colors))
                .height(36.0)
                .centered()
                .on_press_at(move |area| {
                    let place = Place::Beside(area);
                    Message::Plugins(Action::Open(id.clone(), name.clone(), place))
                })
                .into()
        });
        let panels = Flow::new(ui, panels.collect(), iced::Size::new(26.0, 0.0));
        content = content.push(Space::new().height(6.0)).push(panels);
    }
    content = content.push(Space::new().height(6.0));
    let is_detailed = app.plugins.is_detailed || app.settings.appearance.details;
    if is_detailed {
        content = content.push(details(app, resident));
    }
    let detail = (!app.settings.appearance.details).then(|| {
        let phrase = if is_detailed {
            Phrase::LessDetails
        } else {
            Phrase::Details
        };
        let detail = Message::Plugins(Action::Detail(!is_detailed));
        word(ui, ui.say(phrase), Some(detail)).into()
    });
    let source = manifest.source.as_ref().map(|source| {
        let open = Message::OpenLink(source.clone());
        link(ui, ui.say(Phrase::SourceCode), Some(open)).into()
    });
    let remove = Message::Dialog(crate::app::dialog::Action::RemovePlugin(id.clone()));
    let remove = danger(ui, ui.say(Phrase::Remove), Some(remove)).into();
    let row = ui.row(detail.into_iter().chain(source).chain([remove]));
    content.push(row.spacing(22.0)).into()
}

/// Everything of a kind that plugins bring: its title, what can be chosen, how that is done, and
/// how to go back to what LANlah brings along.
type Brought = (Phrase, Vec<Offered>, fn(Made) -> Change, Change);

/// What a plugin brings that one can choose, such as colours or an effect for the voice. All of
/// that is in other places of the settings as well, but nobody should have to look for it.
fn brings<'a>(app: &'a App, resident: &'a Resident) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    let (look, voice) = (&app.settings.appearance, &app.settings.voice);
    let may_work = resident.grants.has(Need::OwnVoice);
    let machines = |is_noise| {
        let machines = may_work.then(|| app.offered_machines(is_noise));
        machines.unwrap_or_default()
    };
    // Whatever LANlah has removed before.
    let usual_noise = match voice.usual_noise {
        Noise::Added => Noise::default(),
        usual => usual,
    };
    let kinds: [Brought; 6] = [
        (
            Phrase::Colours,
            app.offered_colours(),
            Change::Colours,
            Change::Sheet(look.sheet),
        ),
        (
            Phrase::Fonts,
            app.offered_fonts(),
            |made| Change::Fonts(Some(made)),
            Change::Fonts(None),
        ),
        (
            Phrase::Language,
            app.offered_languages(),
            Change::Translation,
            Change::Language(look.language),
        ),
        (
            Phrase::SoundsTitle,
            app.offered_sounds(),
            |made| Change::Sounds(Some(made)),
            Change::Sounds(None),
        ),
        (
            Phrase::NoiseTitle,
            machines(true),
            Change::Model,
            Change::Noise(usual_noise),
        ),
        (
            Phrase::EffectTitle,
            machines(false),
            |made| Change::Effect(Some(made)),
            Change::Effect(None),
        ),
    ];
    let rows = kinds
        .into_iter()
        .filter_map(|(title, offered, choose, back)| {
            let is_worn = offered.iter().any(|(_, _, is_worn)| *is_worn);
            let mut own = offered
                .into_iter()
                .filter(|(made, ..)| made.plugin == resident.id)
                .map(|(made, label, is_worn)| (label, is_worn, change(choose(made))))
                .peekable();
            own.peek()?;
            let usual = (ui.say(Phrase::AsUsual).to_owned(), !is_worn, change(back));
            Some(choice(app, title, None, std::iter::once(usual).chain(own)))
        });
    let mut rows: Vec<_> = rows.collect();
    if !rows.is_empty() {
        rows.insert(0, small(ui, Phrase::Brings));
    }
    rows
}

/// Something that a plugin may do or not, and why it wants to.
fn allowed<'a>(
    app: &'a App,
    id: &PluginId,
    need: Need,
    extent: &Extent,
    title: &str,
    why: &str,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let texts = about(ui, title, why);
    let is_on = !matches!(extent, Extent::Everywhere(false));
    let flip = Action::Allow(id.clone(), need, Extent::Everywhere(!is_on));
    let toggle = Toggle::new(ui, is_on, Message::Plugins(flip));
    // Where it may do that, if that makes a difference.
    let place = (need.is_by_chat() && is_on).then(|| {
        let label = match extent {
            Extent::Some(chats) => Counted::InConversations.say(ui.lang, chats.len()),
            Extent::Everywhere(_) => ui.say(Phrase::Everywhere).to_owned(),
        };
        let content = ui
            .row([
                Line::new(label).size(size::SMALL).font(MEDIUM).into(),
                icons::CHEVRON_DOWN.inherit(14.0).into(),
            ])
            .spacing(5.0);
        let menu = Menu::Extent(id.clone(), need);
        let is_open = app.menu.as_ref().is_some_and(|(open, _)| *open == menu);
        Tile::new(content, Look::word(&ui.colors))
            .height(30.0)
            .centered()
            .selected(is_open)
            .on_press_at(move |area| Message::OpenMenu(menu.clone(), Place::Beside(area)))
            .into()
    });
    let about = ui.row([texts].into_iter().chain(place)).spacing(20.0);
    named(need, toggle.beside(about))
}

/// Lets the user say in which conversations a plugin may do something.
pub(super) fn extents<'a>(app: &'a App, id: &PluginId, need: Need) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    let Some(resident) = app.plugins.resident(id) else {
        return Vec::new();
    };
    let extent = resident.grants.extent(need);
    let is_everywhere = *extent == Extent::Everywhere(true);
    let row = |label: String, is_on: bool, extent: Extent| {
        let mark = if is_on {
            icons::CHECK.view(18.0, ui.colors.line)
        } else {
            icons::PLUS.view(16.0, ui.colors.faint)
        };
        let allow = Action::Allow(id.clone(), need, extent);
        let color = if is_on { ui.colors.line } else { ui.colors.ink };
        entry(ui, mark, &label, color)
            .on_press(Message::Plugins(allow))
            .into()
    };
    let everywhere = ui.say(Phrase::Everywhere).to_owned();
    let mut rows = vec![
        row(everywhere, is_everywhere, Extent::Everywhere(true)),
        Space::new().height(8.0).into(),
    ];
    let known = match extent {
        Extent::Some(chats) => chats.clone(),
        Extent::Everywhere(_) => std::collections::BTreeSet::new(),
    };
    rows.extend(app.conversations().into_iter().map(|chat| {
        let key = ConversationId::to_string(&chat.info.id);
        let is_on = known.contains(&key);
        let mut chosen = known.clone();
        if is_on {
            chosen.remove(&key);
        } else {
            chosen.insert(key);
        }
        row(
            app.conversation_name(&chat.info),
            is_on,
            Extent::Some(chosen),
        )
    }));
    rows
}

/// What only some want to know about a plugin.
fn details<'a>(app: &'a App, resident: &'a Resident) -> Element<'a, Message> {
    let ui = &app.ui;
    let status = &resident.status;
    let hash = &resident.hash[..8];
    let hash = hash.iter().map(|byte| format!("{byte:02x}"));
    let hash = hash.collect::<Vec<_>>().concat();
    let source = match &resident.source {
        Source::File => ui.say(Phrase::FromFile).to_owned(),
        Source::List => ui.say(Phrase::FromList).to_owned(),
        Source::Folder(folder) => path(folder),
    };
    let added = i18n::moment(ui.lang, ui.clock, &i18n::local(resident.added), &ui.now());
    let worked = i18n::isolate(&format!("{:.2} s", status.worked().as_secs_f64()));
    let mut facts = vec![
        (
            Phrase::PluginAuthorKey,
            i18n::isolate(&resident.id.author.to_string()),
        ),
        (Phrase::PluginHash, i18n::isolate(&hash)),
        (Phrase::PluginSize, i18n::bytes(resident.size)),
        (Phrase::PluginSource, source),
        (Phrase::PluginSince, added),
        (
            Phrase::PluginLicense,
            i18n::isolate(&resident.manifest.license),
        ),
        (Phrase::TakesMemory, i18n::bytes(status.memory())),
        (Phrase::PluginWorked, worked),
    ];
    let calls = status.calls();
    if !calls.is_empty() {
        let calls = calls.iter().map(|(name, count)| format!("{name} {count}"));
        let calls = calls.collect::<Vec<_>>().join(" · ");
        facts.push((Phrase::PluginCalls, i18n::isolate(&calls)));
    }
    // Whether it was allowed does not matter here: this is where it wanted to go.
    let servers = status.servers();
    if !servers.is_empty() {
        let servers = servers.into_iter().collect::<Vec<_>>().join(" · ");
        facts.push((Phrase::PluginServers, i18n::isolate(&servers)));
    }
    let facts = facts.into_iter().map(|(phrase, value)| {
        let name = Line::new(ui.say(phrase)).size(size::SMALL);
        let name = name.color(ui.colors.muted).fill(ui.start());
        let value = ui.paragraph(value, size::SMALL, ui.colors.ink);
        let value = container(value).width(Fill).align_x(ui.start());
        let row = ui.row([container(name).width(150.0).into(), value.into()]);
        row.spacing(12.0)
            .padding([3.0, 0.0])
            .align_y(Top)
            .height(Shrink)
            .into()
    });
    let mut content = Column::with_children(facts).width(Fill);
    let lines = status.lines();
    if !lines.is_empty() {
        let copy: Vec<_> = lines.iter().map(|line| line.text.clone()).collect();
        let copy = icon_button(ui, icons::COPY, SMALL).on_press(Message::Copy(copy.join("\n")));
        let title = small(ui, Phrase::PluginNotes);
        let head = ui.row([title, tip(ui, copy, ui.say(Phrase::Copy), Side::Top)]);
        content = content.push(head);
        let skip = lines.len().saturating_sub(NOTES);
        content = content.extend(lines.into_iter().skip(skip).map(|line| {
            let color = match line.level {
                LogLevel::Error => ui.colors.bad,
                LogLevel::Warning => ui.colors.ink,
                LogLevel::Info | LogLevel::Debug => ui.colors.muted,
            };
            let time = i18n::time_of_day(ui.lang, ui.clock, &i18n::local(line.time));
            let time = Line::new(time).size(size::TINY).color(ui.colors.muted);
            // Whoever has written this writes from left to right.
            let text = ui.paragraph(i18n::isolate(&line.text), size::SMALL, color);
            let text = container(text.font(MONO)).width(Fill).align_x(ui.start());
            let time = container(time).width(74.0).align_x(ui.start());
            ui.row([time.into(), text.into()])
                .align_y(Top)
                .height(Shrink)
                .into()
        }));
    }
    content.into()
}

// --- Other programs -----------------------------------------------------------------------------

fn programs(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let is_open = app.settings.desktop.programs;
    let texts = texts(
        ui,
        ui.say(Phrase::LetProgramsIn),
        Some(ui.say(Phrase::LetProgramsInHint)),
    );
    let flip = Message::Plugins(Action::Door(!is_open));
    let toggle = Toggle::new(ui, is_open, flip);
    let door = toggle.beside(texts);
    let mut sections = vec![
        heading(ui, Phrase::OtherPrograms, None),
        named(Phrase::LetProgramsIn, door),
    ];
    let programs = app.plugins.programs.iter().filter(|_| is_open);
    sections.extend(programs.map(|program| self::program(app, program)));
    sections
}

fn program<'a>(app: &'a App, program: &'a Program) -> Element<'a, Message> {
    let ui = &app.ui;
    let place = program.path.as_deref().map(path);
    let texts = Column::new()
        .push(
            Line::new(&*program.name)
                .size(size::LOUD)
                .font(NAME)
                .fill(ui.start()),
        )
        .push(place.map(|place| ui.paragraph(place, size::SMALL, ui.colors.muted)))
        .width(Fill)
        .align_x(ui.start());
    let dismiss = Message::Plugins(Action::Dismiss(program.name.clone()));
    let dismiss = icon_button(ui, icons::TRASH_2, 32.0).on_press(dismiss);
    let is_open = app.plugins.unfolded_program.as_ref() == Some(&program.name);
    let color = if is_open {
        ui.colors.line
    } else {
        ui.colors.muted
    };
    let mark = container(icons::TERMINAL.view(20.0, color)).center_x(30.0);
    let unfold = ui.row([mark.into(), texts.into()]).spacing(16.0);
    let unfold = Tile::new(unfold, Look::row(&ui.colors))
        .width(Fill)
        .padding([10.0, 0.0])
        .on_press(Message::Plugins(Action::UnfoldProgram(
            program.name.clone(),
        )));
    let head = ui.row([
        unfold.into(),
        tip(ui, dismiss, ui.say(Phrase::ForgetProgram), Side::Top),
    ]);
    let needs = program.needs.iter().filter(|_| is_open);
    let needs = needs.map(|(need, why)| {
        let is_on = program.grants.has(*need);
        let allow = Action::AllowProgram(program.name.clone(), *need, !is_on);
        let title = self::need(ui, *need, &[]);
        let texts = about(ui, &title, why);
        let toggle = Toggle::new(ui, is_on, Message::Plugins(allow));
        toggle.beside(texts).into()
    });
    let needs = Column::with_children(needs);
    let needs = is_open.then(|| container(needs).padding(ui.pad(0.0, 0.0, 10.0, BEHIND)));
    let program_with_needs = Column::new()
        .push(head.spacing(14.0))
        .push(Fold::new(needs));
    named(&program.name, program_with_needs)
}

// --- Questions ------------------------------------------------------------------------------------

/// What somebody needs, each with a switch.
fn wishes<'a>(
    ui: &Ui,
    needs: impl IntoIterator<Item = (Need, String)>,
    servers: &[&str],
    grants: &Grants,
    before: Option<&Grants>,
) -> Element<'a, Message> {
    let rows = needs.into_iter().map(|(need, why)| {
        let title = self::need(ui, need, servers);
        // Whoever knows it already only has to look at what is new.
        let is_new = before.is_some_and(|before| !before.is_known(need));
        let title = if is_new {
            format!("{title} · {}", ui.say(Phrase::IsNew))
        } else {
            title
        };
        let texts = about(ui, &title, &why);
        let toggle = Toggle::new(ui, grants.has(need), Message::Plugins(Action::Grant(need)));
        toggle.beside(texts).into()
    });
    Column::with_children(rows).into()
}

/// What there is to know before a plugin is added.
pub(super) fn candidate<'a>(
    app: &'a App,
    candidate: &'a Candidate,
    grants: &Grants,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let lang = ui.lang.code();
    let manifest = &candidate.manifest;
    let version = i18n::isolate(&manifest.version);
    let version = match &candidate.before {
        Some((before, _)) if *before != manifest.version => {
            let arrow = if ui.rtl() { "←" } else { "→" };
            format!("{} {arrow} {version}", i18n::isolate(before))
        }
        _ => format!("{} {version}", ui.say(Phrase::Version)),
    };
    let author = i18n::embed(&manifest.author);
    let author = i18n::tell(ui.lang, Phrase::MadeBy, &author, "");
    let line = format!("{version} · {author} · {}", i18n::bytes(candidate.size));
    let line = Line::new(i18n::in_order(ui.lang, &line));
    let line = line.size(size::SMALL + 0.5).color(colors.muted);
    let mut content = Column::new()
        .push(line.fill(ui.start()))
        .push(Space::new().height(8.0))
        .push(ui.paragraph(manifest.about.say(lang), size::BODY, colors.ink));
    if manifest.is_plain() {
        // The dialog says so at its end.
    } else if manifest.needs.is_empty() {
        content = content
            .push(Space::new().height(12.0))
            .push(ui.hint(Phrase::NeedsNothing));
    } else {
        let needs = manifest.needs.iter();
        let needs = needs.map(|(need, why)| (*need, why.say(lang).to_owned()));
        let before = candidate.before.as_ref().map(|(_, grants)| grants);
        let wishes = wishes(ui, needs, &servers(manifest), grants, before);
        content = content.push(small(ui, Phrase::WantsTo)).push(wishes);
    }
    content.into()
}

/// What there is to know before a program is let in.
pub(super) fn request<'a>(
    app: &'a App,
    request: &'a Request,
    grants: &Grants,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let place = request.path.as_deref().map(path);
    let place = place.map(|place| ui.paragraph(place, size::SMALL + 0.5, ui.colors.muted));
    let needs: BTreeMap<_, _> = request.needs.clone();
    let wishes = wishes(ui, needs, &[], grants, request.before.as_ref());
    Column::new()
        .push(place)
        .push(small(ui, Phrase::WantsTo))
        .push(wishes)
        .into()
}

/// What to think of before somebody gets in.
pub(super) fn warning<'a>(ui: &Ui, phrase: Phrase) -> Element<'a, Message> {
    shielded(ui, phrase != Phrase::OnlyLooks, ui.say(phrase))
}

/// What there is to know about the plugin that somebody is about to add: what the list says about
/// it, or that nobody has looked at it.
pub(super) fn judged<'a>(app: &App, candidate: &Candidate) -> Element<'a, Message> {
    let ui = &app.ui;
    let market = app.market.market.as_ref();
    let offer = market.and_then(|market| market.origin(&candidate.id));
    let offer = offer.filter(|offer| offer.version == candidate.manifest.version);
    if let Some(offer) = offer {
        let points = offer.rating.points.to_string();
        let text = i18n::tell(ui.lang, Phrase::BuiltByList, &points, "");
        return shielded(ui, offer.rating.points < 5, &text);
    }
    warning(
        ui,
        if candidate.manifest.is_plain() {
            Phrase::OnlyLooks
        } else {
            Phrase::NobodyHasChecked
        },
    )
}

fn shielded<'a>(ui: &Ui, is_warning: bool, text: &str) -> Element<'a, Message> {
    let icon = if is_warning {
        icons::SHIELD_ALERT
    } else {
        icons::SHIELD_CHECK
    };
    let icon = icon.view(17.0, ui.colors.muted);
    // It belongs to the first line of the text.
    let icon = container(icon).padding(iced::Padding::ZERO.top(1.0));
    let text = ui.paragraph(text.to_owned(), size::SMALL, ui.colors.muted);
    let text = container(text).width(Fill).align_x(ui.start());
    ui.row([icon.into(), text.into()])
        .spacing(10.0)
        .align_y(Top)
        .height(Shrink)
        .into()
}

// --- Panels ---------------------------------------------------------------------------------------

/// A panel of a plugin, below its title.
pub(super) fn panel<'a>(app: &'a App, id: &PluginId, name: &str) -> Element<'a, Message> {
    let ui = &app.ui;
    let lang = ui.lang.code();
    let resident = app.plugins.resident(id);
    let panels = resident.map(|resident| resident.manifest.panel.iter());
    let panel = panels.and_then(|mut panels| panels.find(|panel| panel.name == name));
    let title = panel.map_or(name, |panel| panel.label.say(lang)).to_owned();
    let title = Line::new(title).size(size::TITLE).font(DISPLAY);
    let close = icon_button(ui, icons::X, 32.0).on_press(Message::CloseMenu);
    let head = ui
        .row([
            title.fill(ui.start()).into(),
            tip(ui, close, ui.say(Phrase::Close), Side::Bottom),
        ])
        .align_y(Center);
    let stage = Stage::Panel(id.clone(), name.to_owned());
    let drawn = app.plugins.stage(&stage).and_then(|(stage, canvas)| {
        let drawn = Drawn {
            app,
            stage,
            canvas,
            is_open: true,
        };
        drawn.show()
    });
    // A plugin answers within a moment.
    let drawn = drawn.unwrap_or_else(|| Space::new().height(40.0).into());
    let content = Column::new().push(head).push(drawn).spacing(8.0);
    let side = if is_narrow(app) { 16.0 } else { 22.0 };
    container(content.width(Fill))
        .padding(ui.pad(4.0, side, 8.0, side))
        .into()
}
