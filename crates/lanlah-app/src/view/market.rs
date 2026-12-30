//! The list of plugins that others have shared, and how safe every one of them is.

use iced::widget::{Column, Row, Space, container};
use iced::{Center, Fill};
use lanlah_engine::wire::file::Held;
use lanlah_engine::wire::op::Timestamp;
use lanlah_plugins::Resident;
use lanlah_plugins::market::{Offer, PAGE, Rating, Reason};

use super::field;
use super::plugins::{BEHIND, icon, need, small};
use super::settings::{Sections, texts};
use crate::app::market::{Action, Answer, Group};
use crate::app::{App, FieldName, Message};
use crate::ui::controls::{button, lined, word};
use crate::ui::fold::{Fold, named};
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::parts::Parts;
use crate::ui::theme::{DISPLAY, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::{Element, Ui, gap};

/// Where everybody can say that something is wrong with a plugin.
const REPORT: &str =
    "https://github.com/Alyaqdhans/LANlah-plugins/issues/new?template=report.yml&plugin=";
/// Where it is explained how to add one.
const SHARE: &str = "https://alyaqdhans.github.io/LANlah/make/share-it/";
/// How wide the points of a plugin are drawn.
const SCALE: f32 = 84.0;

fn act(action: Action) -> Message {
    Message::Market(action)
}

/// The list, or the question whether LANlah may ask for it.
pub(super) fn list(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let market = &app.market;
    let is_allowed = app.settings.plugins.online;
    let Some(all) = &market.market else {
        let title = Line::new(ui.say(Phrase::MarketTitle))
            .size(size::LOUD)
            .font(DISPLAY);
        let mut sections: Sections<'_> = vec![
            named(Phrase::MarketTitle, title.fill(ui.start())),
            Space::new().height(4.0).into(),
            named(Phrase::MarketHint, ui.hint(Phrase::MarketHint)),
            Space::new().height(16.0).into(),
        ];
        if !is_allowed {
            let show = button(
                ui,
                ui.say(Phrase::ShowMarket),
                Some(act(Action::Allow(true))),
            );
            let show = ui.row([show.into(), gap()]);
            sections.push(named(Phrase::ShowMarket, show));
        }
        sections.extend(answer(app));
        return sections;
    };

    let mut sections: Sections<'_> = Vec::new();
    if let Some(search) = field(app, FieldName::Market) {
        let search = lined(ui, search.placeholder(ui.say(Phrase::Search)));
        sections.push(named(Phrase::Search, search));
        sections.push(Space::new().height(10.0).into());
    }
    let is_there = |group: &Group| all.plugins.iter().any(|offer| group.has(offer));
    if Group::ALL.iter().filter(|group| is_there(group)).count() > 1 {
        let every = (Phrase::EveryKind, None);
        let groups = Group::ALL.into_iter().filter(is_there).map(|group| {
            let phrase = match group {
                Group::Things => Phrase::KindThings,
                Group::Voice => Phrase::KindVoice,
                Group::Looks => Phrase::KindLooks,
            };
            (phrase, Some(group))
        });
        let groups = std::iter::once(every).chain(groups).map(|(phrase, group)| {
            let is_chosen = market.group == group;
            (
                ui.say(phrase).to_owned(),
                is_chosen,
                act(Action::Choose(group)),
            )
        });
        let groups = container(super::settings::many(ui, groups));
        let groups = groups.width(Fill).align_x(ui.start());
        sections.push(named(Phrase::EveryKind, groups));
        sections.push(Space::new().height(8.0).into());
    }
    let offers = app.offers();
    if offers.is_empty() {
        sections.push(named(Phrase::NoResults, ui.hint(Phrase::NoResults)));
    } else {
        // Nobody should take these numbers for how much people like something.
        let title = Line::new(ui.say(Phrase::Safety)).size(size::SMALL);
        let title = title.color(ui.colors.muted).fill(ui.end());
        let title = container(title).padding([2.0, 0.0]);
        sections.push(named(Phrase::Safety, title));
    }
    sections.extend(offers.into_iter().map(|offer| self::offer(app, offer)));
    let end = Space::new().height(20.0);
    sections.push(named(Phrase::MarketFrom, end));
    sections.extend(answer(app));
    // How old the list is, and who may ask for a newer one.
    let made = Timestamp::from_millis(all.made);
    let made = i18n::moment(ui.lang, ui.clock, &i18n::local(made), &ui.now());
    let made = i18n::tell(ui.lang, Phrase::MarketFrom, &made, "");
    let texts = texts(ui, ui.say(Phrase::AskForMarket), Some(&made));
    let toggle = Toggle::new(ui, is_allowed, act(Action::Allow(!is_allowed)));
    sections.push(named(Phrase::AskForMarket, toggle.beside(texts)));
    let is_passed_on = app.settings.plugins.nearby;
    let hint = ui.say(Phrase::PassListOnHint);
    let texts = self::texts(ui, ui.say(Phrase::PassListOn), Some(hint));
    let toggle = Toggle::new(ui, is_passed_on, act(Action::Pass(!is_passed_on)));
    sections.push(named(Phrase::PassListOn, toggle.beside(texts)));
    let share = Message::OpenLink(SHARE.to_owned());
    let page = Message::OpenLink(PAGE.to_owned());
    let row = ui.row([
        word(ui, ui.say(Phrase::ShareYours), Some(share)).into(),
        word(ui, ui.say(Phrase::OnTheWebsite), Some(page)).into(),
        gap(),
    ]);
    sections.push(named(Phrase::ShareYours, row.spacing(26.0)));
    sections
}

/// How the last question has ended, unless there is an answer.
fn answer(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    match &app.market.answer {
        Answer::None => None,
        Answer::Asking => {
            let hint = ui.hint(Phrase::MarketComing);
            Some(named(Phrase::MarketComing, hint))
        }
        Answer::Silence(why) => {
            let text = i18n::tell(ui.lang, Phrase::MarketSilent, &i18n::isolate(why), "");
            let text = ui.paragraph(text, size::SMALL, ui.colors.muted);
            let again = word(ui, ui.say(Phrase::TryAgain), Some(act(Action::Ask)));
            let content = Column::new().push(text).push(again).align_x(ui.start());
            Some(named(Phrase::MarketSilent, content.width(Fill)))
        }
    }
}

/// How safe a plugin is, as a number and as a part of a line. Only the one that the user looks at
/// has the colour of the line.
fn points<'a>(ui: &Ui, rating: &Rating, is_open: bool) -> Element<'a, Message> {
    let held = Held::Rows(vec![(0, u64::from(rating.points))]);
    let line = Parts::new(ui, &held, &[], Some(10));
    let line = if is_open { line.own() } else { line };
    let number = Line::new(rating.points.to_string())
        .size(size::LOUD)
        .font(NAME);
    let most = Line::new("/ 10").size(size::SMALL).color(ui.colors.muted);
    // Such a number is read from left to right in every language.
    let number = Row::new().push(number).push(most);
    let number = number.spacing(4.0).align_y(Center);
    Column::new()
        .push(number)
        .push(line)
        .spacing(3.0)
        .width(SCALE)
        .align_x(ui.end())
        .into()
}

/// A plugin that others have shared. More about it unrolls below that.
fn offer<'a>(app: &'a App, offer: &'a Offer) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let lang = ui.lang.code();
    let is_open = app.market.unfolded.as_ref() == Some(&offer.id);
    let color = if is_open { colors.line } else { colors.ink };
    let mark = icon(offer.icon.as_ref());
    let mark = mark.view(20.0, if is_open { colors.line } else { colors.muted });
    let here = app.has_offer(offer);
    let note = match here {
        Some(resident) if app.update_for(resident).is_some() => {
            let version = i18n::isolate(&offer.version);
            i18n::tell(ui.lang, Phrase::NewerIsThere, &version, "")
        }
        Some(_) => ui.say(Phrase::PluginIsHere).to_owned(),
        None if is_open => i18n::embed(&offer.author),
        None => i18n::embed(offer.about.say(lang)),
    };
    let texts = Column::new()
        .push(
            Line::new(offer.name.say(lang))
                .size(size::LOUD)
                .font(NAME)
                .color(color)
                .fill(ui.start()),
        )
        .push(
            Line::new(note)
                .size(size::SMALL)
                .color(colors.muted)
                .fill(ui.start()),
        )
        .width(Fill);
    let row = ui.row([
        container(mark).center_x(30.0).into(),
        texts.into(),
        points(ui, &offer.rating, is_open),
    ]);
    let head = Tile::new(row.spacing(16.0).align_y(Center), Look::row(colors))
        .height(62.0)
        .width(Fill)
        .on_press(act(Action::Unfold(offer.id.clone())));
    let more = is_open.then(|| {
        let padding = ui.pad(0.0, 0.0, 22.0, BEHIND);
        container(more(app, offer, here)).padding(padding)
    });
    named(&offer.id, Column::new().push(head).push(Fold::new(more)))
}

/// Everything that the list says about a plugin.
fn more<'a>(app: &'a App, offer: &'a Offer, here: Option<&Resident>) -> Element<'a, Message> {
    let ui = &app.ui;
    let lang = ui.lang.code();
    let mut content = Column::new().spacing(4.0).width(Fill).align_x(ui.start());
    content = content.push(ui.paragraph(offer.about.say(lang), size::BODY, ui.colors.ink));
    let size = i18n::bytes(offer.size);
    let about = [
        i18n::isolate(&offer.version),
        size,
        i18n::isolate(&offer.license),
    ];
    let about = i18n::in_order(ui.lang, &about.join(" · "));
    content = content.push(ui.paragraph(about, size::SMALL, ui.colors.muted));

    content = content.push(small(ui, Phrase::HowSafe));
    content = content.push(reasons(app, &offer.rating));
    let servers: Vec<&str> = offer.web.iter().map(String::as_str).collect();
    let mut needs = offer.needs().map(|one| need(ui, one, &servers)).peekable();
    if needs.peek().is_some() {
        content = content.push(small(ui, Phrase::WantsTo));
        content = content.extend(needs.map(|need| {
            let need = ui.paragraph(need, size::BODY - 0.5, ui.colors.ink);
            container(need).padding([2.0, 0.0]).into()
        }));
    }
    content = content.push(Space::new().height(12.0));
    if let Some(why) = &offer.rests {
        let why = i18n::embed(why.say(lang));
        let why = i18n::tell(ui.lang, Phrase::PluginRests, &why, "");
        content = content.push(ui.paragraph(why, size::SMALL + 0.5, ui.colors.bad));
    } else if here.is_none_or(|here| app.update_for(here).is_some()) {
        let is_coming = app.market.coming.contains(&offer.id);
        let label = match (is_coming, here) {
            (true, _) => ui.say(Phrase::PluginComing).to_owned(),
            (false, Some(_)) => {
                let version = i18n::isolate(&offer.version);
                i18n::tell(ui.lang, Phrase::UpdateTo, &version, "")
            }
            (false, None) => ui.say(Phrase::Add).to_owned(),
        };
        let get = (!is_coming).then(|| act(Action::Get(offer.id.clone())));
        content = content.push(button(ui, label, get));
    }
    let source = Message::OpenLink(offer.source.clone());
    let page = Message::OpenLink(format!("{PAGE}{}/", offer.id));
    let report = Message::OpenLink(format!("{REPORT}{}", offer.id));
    let row = ui.row([
        word(ui, ui.say(Phrase::SourceCode), Some(source)).into(),
        word(ui, ui.say(Phrase::OnTheWebsite), Some(page)).into(),
        word(ui, ui.say(Phrase::ReportPlugin), Some(report)).into(),
    ]);
    content.push(row.spacing(22.0)).into()
}

/// Where the points of a plugin come from.
pub(super) fn reasons<'a>(app: &App, rating: &Rating) -> Element<'a, Message> {
    let ui = &app.ui;
    let lang = ui.lang.code();
    let row = |reason: &Reason| {
        let points = i18n::isolate(&format!("{} / {}", reason.points, reason.most));
        let color = if reason.points == reason.most {
            ui.colors.muted
        } else {
            ui.colors.line
        };
        let points = Line::new(points).size(size::SMALL).font(MEDIUM);
        let points = points.color(color).fill(ui.start());
        let why = ui.paragraph(
            i18n::embed(reason.why.say(lang)),
            size::SMALL,
            ui.colors.ink,
        );
        let why = container(why).width(Fill).align_x(ui.start());
        let row = ui.row([container(points).width(44.0).into(), why.into()]);
        row.spacing(10.0).align_y(iced::Top).height(iced::Shrink)
    };
    let rows = rating.reasons.iter().map(|reason| row(reason).into());
    Column::with_children(rows).spacing(6.0).width(Fill).into()
}

/// Whether the user looks at their own plugins, or at those of others.
pub(super) fn turn(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let is_open = app.market.is_open;
    let choices = [(Phrase::PluginsYours, false), (Phrase::FindPlugins, true)];
    let choices =
        choices.map(|(phrase, side)| (ui.say(phrase), is_open == side, act(Action::Turn(side))));
    ui.row([crate::ui::controls::segmented(ui, choices), gap()])
        .into()
}
