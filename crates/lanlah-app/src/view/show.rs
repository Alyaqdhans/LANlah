//! What others show.
//!
//! It is let down from the line that people stand on, like a projection screen.

use std::sync::Arc;
use std::time::Duration;

use iced::widget::{Column, Space, container};
use iced::{Color, Fill, Size};
use lanlah_engine::settings::Style;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Figures, Format, Maker, Makings, Viewer};

use super::connections::fact;
use super::{INDENT, with_menu};
use crate::app::chat::Chat;
use crate::app::show::{Action, OwnWindow};
use crate::app::{App, Menu, Message};
use crate::render;
use crate::ui::block::Block;
use crate::ui::cinema::Cinema;
use crate::ui::controls::{Side, icon_button, raised, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list::List;
use crate::ui::screens::{Hung, Screens, Touch};
use crate::ui::slider::Slider;
use crate::ui::switchboard::{EDGE, Socket};
use crate::ui::telly::{Screen, Spot, Stir, Telly};
use crate::ui::theme::{MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::BEND;
use crate::ui::{Element, icons, list};

/// What has to be left for what is said and for writing.
const REST: f32 = 230.0;
/// Width of the menu with everything about a show.
const WIDTH: f32 = 468.0;
/// The widest block that offers to watch somebody.
const INVITATION: f32 = 330.0;

const fn act(action: Action) -> Message {
    Message::Show(action)
}

/// Everything the user watches, if this is where it is shown.
pub(super) fn screens<'a>(
    app: &'a App,
    chat: &Chat,
    socket: Socket,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    if app.voice.place() != Some(chat.info.id) {
        return None;
    }
    let hung = app.show.hung();
    if hung.is_empty() {
        return None;
    }
    let hung = hung
        .into_iter()
        .enumerate()
        .map(|(position, (peer, viewer))| Hung {
            key: list::key(peer.as_bytes()),
            // Only the first one is large enough for the figures.
            caption: caption(app, peer, (position == 0).then_some(&viewer)),
            tools: tools(app, peer),
            viewer,
        })
        .collect();
    let screens = Screens::new(ui, hung, REST, socket, |touch| act(Action::Touch(touch)))
        .wish(app.show.height)
        .density(app.density())
        // Both of them fill the whole window.
        .covered(app.is_behind());
    let screens = container(screens).padding(ui.pad(0.0, EDGE + 8.0, 0.0, INDENT + 4.0));
    Some(screens.width(Fill).into())
}

/// Lets the user show something, or ends it.
pub(super) fn switch(app: &App) -> Element<'_, Message> {
    let colors = &app.ui.colors;
    // Here, what is on is what one has to know. It has the colour of whoever shares.
    let (color, hint, action) = if app.show.shows.own.is_some() {
        (colors.line, Phrase::ShowIsOn, Action::End)
    } else {
        (colors.ink, Phrase::ShowIsOff, Action::Choose)
    };
    let look = (icons::SCREEN_SHARE, color);
    with_menu(app, look, hint, act(action), Menu::Sharing)
}

/// Who shows it, and how well it arrives if somebody wants to know.
fn caption<'a>(app: &'a App, peer: PeerId, viewer: Option<&Arc<Viewer>>) -> Element<'a, Message> {
    let ui = &app.ui;
    let name = app.name_in(app.voice.place(), peer);
    let name = Line::new(name).size(size::SMALL + 0.5).font(NAME);
    let viewer = viewer.filter(|_| app.shows_numbers());
    let numbers = viewer.map(|viewer| {
        let line = Line::new(numbers(app, peer, viewer))
            .size(size::SMALL)
            .color(ui.colors.muted);
        // There is more to know than fits here.
        let line = Tile::new(line, Look::word(&ui.colors))
            .on_press_at(move |area| Message::OpenMenu(Menu::Show(peer), Place::Beside(area)));
        tip(ui, line, ui.say(Phrase::ShowDetails), Side::Top)
    });
    ui.row([name.into()].into_iter().chain(numbers))
        .spacing(12.0)
        .into()
}

/// How long a picture is on its way from somebody.
fn way(app: &App, peer: PeerId) -> Duration {
    let record = app.record(peer);
    let trip = record.and_then(|record| record.read().summary(2).now);
    trip.unwrap_or_default() / 2
}

fn dimensions(size: lanlah_engine::Size) -> String {
    i18n::isolate(&format!("{} × {}", size.width, size.height))
}

pub(super) fn megabits(bits: u32) -> String {
    i18n::isolate(&format!("{:.1} Mbit/s", f64::from(bits) / 1e6))
}

pub(super) fn time(time: Duration) -> String {
    i18n::isolate(&super::details::milliseconds(time))
}

fn rate(app: &App, rate: f32) -> String {
    i18n::tell(app.ui.lang, Phrase::PerSecond, &format!("{rate:.0}"), "")
}

/// How far a show is behind.
fn behind(app: &App, peer: PeerId, figures: &Figures) -> Duration {
    // Whatever is held back is decoded in the meantime.
    way(app, peer) + (figures.delay + figures.decoding).max(figures.hold)
}

/// Size, pictures and bits per second, the format, and how far behind it is.
fn numbers(app: &App, peer: PeerId, viewer: &Viewer) -> String {
    let figures = viewer.figures();
    let behind = behind(app, peer, &figures);
    [
        dimensions(figures.size),
        rate(app, figures.rate),
        megabits(figures.bits),
        i18n::isolate(figures.format.map_or("", Format::name)),
        time(behind),
    ]
    .join("  ")
}

/// Who encodes or decodes pictures.
fn maker(app: &App, maker: &Maker) -> String {
    match maker {
        Maker::Processor(library) => i18n::tell(app.ui.lang, Phrase::TheProcessor, library, ""),
        Maker::Adapter(name) => i18n::isolate(name),
    }
}

/// Everything about what somebody shows: how it is made, or how it arrives.
pub(super) fn details(app: &App, peer: PeerId) -> Element<'_, Message> {
    let ui = &app.ui;
    let mut content = Column::new().width(WIDTH);
    let facts = if peer == app.me {
        making(app)
    } else {
        content = content.push(style(app, peer));
        vec![(None, arriving(app, peer))]
    };
    for (title, facts) in facts {
        if let Some(title) = title {
            let line = Line::new(ui.say(title)).size(size::SMALL + 0.5).font(NAME);
            let line = line.fill(ui.start());
            content = content.push(container(line).padding([6.0, 20.0]));
        }
        content = content.extend(facts.into_iter().map(|(name, value)| fact(ui, name, value)));
    }
    if peer == app.me && app.show.shows.audience.is_empty() {
        // There are no pictures that something could be said about.
        let hint = container(ui.hint(Phrase::NobodyWatchesHint));
        content = content.push(hint.padding([4.0, 20.0]));
    }
    let content = content.extend(super::passing::view(app, peer));
    let page = List::page(ui, list::key(peer.as_bytes()), content)
        .on(ui.colors.raised)
        .shrink();
    let room = (app.height() - 96.0).max(200.0);
    Column::new()
        .push(super::origin::title(ui, Phrase::ShowDetails))
        .push(container(page).max_height(room))
        .width(WIDTH)
        .into()
}

/// Lets the user choose how soon they see what somebody shows, and says what those recommend.
fn style(app: &App, peer: PeerId) -> Element<'_, Message> {
    let ui = &app.ui;
    let person = app.people.get(&peer);
    let choice = person.and_then(|person| person.preferences.show_style);
    let name = Line::new(ui.say(Phrase::ShowStyle)).size(size::SMALL + 0.5);
    let styles = super::showing::styles(ui, choice.unwrap_or_default(), |style| {
        // Whoever does not want anything special goes by what is recommended.
        let choice = (style != Style::Automatic).then_some(style);
        act(Action::Style(peer, choice))
    });
    let row = ui.row([name.font(NAME).fill(ui.start()).into(), styles]);
    let wish = app.show.wish(peer).map(|wish| {
        let wish = ui.say(super::showing::style_name(wish));
        let text = i18n::tell(
            ui.lang,
            Phrase::StyleWish,
            &i18n::embed(&app.name_in(app.voice.place(), peer)),
            wish,
        );
        Line::new(text).size(size::TINY).color(ui.colors.muted)
    });
    let content = Column::new().push(row).push(wish);
    let content = content.align_x(ui.start());
    content.padding(ui.pad(2.0, 20.0, 8.0, 20.0)).into()
}

type Facts = Vec<(Phrase, String)>;

/// How something arrives that the user watches.
fn arriving(app: &App, peer: PeerId) -> Facts {
    let Some(viewer) = app.show.viewer(peer) else {
        return Vec::new();
    };
    let figures = viewer.figures();
    let way = way(app, peer);
    let mut facts = Vec::new();
    if let Some(format) = figures.format {
        facts.push((Phrase::PictureFormat, i18n::isolate(format.name())));
    }
    if let Some(known) = &figures.maker {
        facts.push((Phrase::DecodedBy, maker(app, known)));
    }
    facts.extend([
        (Phrase::PictureSize, dimensions(figures.size)),
        (
            Phrase::PictureRate,
            i18n::isolate(&format!("{:.1}", figures.rate)),
        ),
        (Phrase::PictureSpeed, megabits(figures.bits)),
        (Phrase::OnTheWay, time(way)),
        (Phrase::LateBy, time(figures.delay)),
        (Phrase::DecodingTime, time(figures.decoding)),
    ]);
    if !figures.hold.is_zero() {
        facts.push((Phrase::PicturesHeld, time(figures.hold)));
    }
    facts.push((Phrase::Behind, time(behind(app, peer, &figures))));
    let wait = app.show.passing(peer).map(|passing| passing.read().wait);
    if let Some(wait) = wait.filter(|wait| !wait.is_zero()) {
        facts.push((Phrase::SoundWaits, time(wait)));
    }
    if figures.left_out > 0.005 {
        facts.push((Phrase::LeftOut, percent(figures.left_out)));
    }
    facts.extend(gaps(figures.starts, figures.repairs));
    facts
}

/// Which part of something it is.
pub(super) fn percent(share: f32) -> String {
    i18n::isolate(&format!("{:.0} %", share * 100.0))
}

/// How often a show had to begin anew, and how often it went on from an older picture.
fn gaps(starts: u32, repairs: u32) -> [(Phrase, String); 2] {
    [
        (Phrase::NewStarts, i18n::number(starts.into())),
        (Phrase::Repairs, i18n::number(repairs.into())),
    ]
}

/// How the pictures of the user are made. Whoever has less room than the others gets their own.
fn making(app: &App) -> Vec<(Option<Phrase>, Facts)> {
    let ui = &app.ui;
    let count = app.show.shows.audience.len();
    let viewers = (Phrase::PictureViewers, i18n::number(count as u64));
    let makings = app.show.shows.makings.as_ref();
    let makings = makings.map_or_default(Makings::read);
    let is_shared = makings.len() < 2;
    let layers = makings.iter().map(|making| {
        let title = if making.layer == 0 {
            Phrase::LayerGood
        } else {
            Phrase::LayerLight
        };
        let speed = i18n::tell(
            ui.lang,
            Phrase::Of,
            &megabits(making.bits),
            &megabits(making.most),
        );
        let mut facts = vec![
            (Phrase::PictureFormat, i18n::isolate(making.format.name())),
            (Phrase::EncodedBy, maker(app, &making.maker)),
            (Phrase::PictureSize, dimensions(making.size)),
            (
                Phrase::PictureRate,
                i18n::isolate(&format!("{:.1}", making.rate)),
            ),
            (Phrase::PictureSpeed, speed),
            (Phrase::EncodingTime, time(making.encoding)),
        ];
        facts.extend(gaps(making.starts, making.repairs));
        ((!is_shared).then_some(title), facts)
    });
    std::iter::once((None, vec![viewers]))
        .chain(layers)
        .collect()
}

/// Something that can be done with a picture.
fn tool(app: &App, size: f32, icon: Icon, phrase: Phrase, action: Action) -> Element<'_, Message> {
    let button = icon_button(&app.ui, icon, size).on_press(act(action));
    tip(&app.ui, button, app.ui.say(phrase), Side::Top)
}

/// Everything that can be done with a picture.
fn tools(app: &App, peer: PeerId) -> Element<'_, Message> {
    const SIZE: f32 = 36.0;

    let ui = &app.ui;
    let numbers = tool(
        app,
        SIZE,
        icons::GAUGE,
        Phrase::ShowNumbers,
        Action::Numbers,
    );
    let action = Action::Fill(Some(peer));
    let fill = tool(app, SIZE, icons::MAXIMIZE, Phrase::FillScreen, action);
    let (icon, action) = (icons::PICTURE_IN_PICTURE_2, Action::Detach(peer));
    let own = tool(app, SIZE, icon, Phrase::DetachShow, action);
    let own = render::has_windows().then_some(own);
    let action = Action::RollUp(peer);
    let end = tool(app, SIZE, icons::CHEVRON_UP, Phrase::StopWatching, action);
    let sound = sound(app, peer, SIZE);
    let tools = [Some(numbers), own, Some(fill), Some(end)];
    let row = ui.row([sound].into_iter().chain(tools).flatten());
    raised(ui, row).into()
}

/// How loud somebody wants to hear a show, from 0 to 200 percent, if there is
/// anything to hear.
pub(super) fn loudness(app: &App, peer: PeerId) -> Option<f32> {
    let is_audible = app.show.of(peer).is_some_and(|show| show.has_sound);
    let preferences = &app.people.get(&peer)?.preferences;
    is_audible.then(|| (preferences.show() * 100.0).round())
}

/// Lets a show be heard or not, if there is anything to hear.
fn sound(app: &App, peer: PeerId, size: f32) -> Option<Element<'_, Message>> {
    let is_silent = loudness(app, peer)? == 0.0;
    let (icon, phrase) = if is_silent {
        (icons::VOLUME_X, Phrase::SoundIsOff)
    } else {
        (icons::VOLUME_2, Phrase::SoundIsOn)
    };
    Some(if app.people.get(&peer)?.preferences.show_volume > 0.0 {
        tool(app, size, icon, phrase, Action::Silence(peer, !is_silent))
    } else {
        tool(app, size, icon, phrase, Action::Volume(peer, 100))
    })
}

/// Changes how loud a show is.
pub(super) fn volume<'a>(app: &App, peer: PeerId) -> Option<Slider<'a, Message>> {
    let percent = loudness(app, peer)?;
    let slider = Slider::new(&app.ui, 0.0..=200.0, 5.0, percent, move |percent| {
        act(Action::Volume(peer, percent as u16))
    });
    Some(slider.usual(100.0))
}

/// Size of the buttons where there is nothing but a show.
const LARGE: f32 = 40.0;

/// The show that fills the screen.
pub(super) fn filled_screen(app: &App, peer: PeerId) -> Option<Element<'_, Message>> {
    let action = Action::Fill(None);
    let end = tool(app, LARGE, icons::MINIMIZE, Phrase::LeaveFullScreen, action);
    let touch = |touch| act(Action::Touch(touch));
    cinema(app, peer, app.density(), true, [end], touch)
}

/// A show in a window of its own.
pub(super) fn own_window<'a>(
    app: &'a App,
    own: &OwnWindow,
    peer: PeerId,
) -> Option<Element<'a, Message>> {
    /// Below this width, there is no room for a slider.
    const NARROW: f32 = 620.0;

    let OwnWindow {
        id,
        is_full,
        width,
        density,
        ..
    } = *own;
    let (icon, phrase) = if app.settings.show.on_top {
        (icons::PIN_FILLED, Phrase::IsOnTop)
    } else {
        (icons::PIN, Phrase::IsNotOnTop)
    };
    let pin = tool(app, LARGE, icon, phrase, Action::StayOnTop);
    let (icon, phrase) = if is_full {
        (icons::MINIMIZE, Phrase::LeaveFullScreen)
    } else {
        (icons::MAXIMIZE, Phrase::FillScreen)
    };
    let fill = tool(app, LARGE, icon, phrase, Action::Stretch(id));
    let back = Action::Attach(peer);
    let back = tool(
        app,
        LARGE,
        icons::CORNER_DOWN_LEFT,
        Phrase::AttachShow,
        back,
    );
    let has_room = width / app.scale() > NARROW;
    let density = density * app.scale();
    cinema(
        app,
        peer,
        density,
        has_room,
        [pin, fill, back],
        move |touch| {
            act(match touch {
                Touch::Fill(_) => Action::Stretch(id),
                touch => Action::Touch(touch),
            })
        },
    )
}

/// A show that fills everything, with a few more tools at the end.
fn cinema<'a, const COUNT: usize>(
    app: &'a App,
    peer: PeerId,
    density: f32,
    has_room: bool,
    more: [Element<'a, Message>; COUNT],
    on_touch: impl Fn(Touch) -> Message + 'a,
) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let viewer = app.show.viewer(peer)?;
    let name = container(caption(app, peer, Some(viewer))).padding([8.0, 14.0]);
    let (icon, action) = (icons::GAUGE, Action::Numbers);
    let numbers = tool(app, LARGE, icon, Phrase::ShowNumbers, action);
    let volume = volume(app, peer).filter(|_| has_room).map(|slider| {
        let slider = container(slider.width(140.0));
        slider.padding(ui.pad(0.0, 10.0, 0.0, 2.0)).into()
    });
    let sound = sound(app, peer, LARGE).into_iter().chain(volume);
    let row = ui.row(sound.chain([numbers]).chain(more));
    let controls = [raised(ui, name).into(), raised(ui, row).into()];
    let key = list::key(peer.as_bytes());
    let viewer = Arc::clone(viewer);
    Some(Cinema::new(ui, key, viewer, controls, density, on_touch).into())
}

/// What others show, for whoever has not decided anything about it yet: a block at the end of
/// the line, like everything that comes next.
pub(super) fn invitation(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let offered = app.offered_shows();
    let label = match offered[..] {
        [] => return None,
        [peer] => {
            let name = app.name_in(app.voice.place(), peer);
            i18n::tell(ui.lang, Phrase::WatchOf, &name, "")
        }
        _ => Counted::WatchScreens.say(ui.lang, offered.len()),
    };
    let label = Line::new(label).font(MEDIUM).middle();
    let content = ui.row([icons::SCREEN_SHARE.inherit(20.0).into(), label.into()]);
    let watch = Some(act(Action::WatchAll));
    let block = Block::new(ui, content.spacing(10.0), watch).swelling();
    // As long as something hangs there, the line turns round at its end.
    let turn = if app.show.hung().is_empty() {
        0.0
    } else {
        BEND
    };
    let block = container(block).padding(ui.pad(0.0, turn, 0.0, 0.0));
    Some(block.max_width(INVITATION).into())
}

/// What a telly next to the letter of somebody looks like, and what a press on it does.
pub(super) struct Sign {
    pub(super) spot: Spot,
    /// The colour of their letter, whatever they have switched off.
    pub(super) color: Color,
    pub(super) is_lost: bool,
    pub(super) stir: Stir,
}

/// Puts a telly next to the letter of somebody, which is there as long as they show something. It
/// counts who watches, and lists them when it is pressed. What the user does not watch yet can be
/// watched with it.
pub(super) fn signed<'a>(
    app: &'a App,
    peer: PeerId,
    letter: impl Into<Element<'a, Message>>,
    shows: bool,
    sign: Sign,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let is_own = peer == app.me;
    let is_near = is_own || app.voice.is_with(peer);
    let is_watched = app.show.is_watched(peer);
    let (screen, hint) = if !is_near {
        // Nobody gets into a call by pressing it. Their name does the same.
        (Screen::Nothing, None)
    } else if is_own || is_watched {
        let known = app.watchers(peer);
        // It takes a moment until others have heard of the user.
        let is_missing = is_watched && known.is_some_and(|all| !all.contains(&app.me));
        let count = known.map_or(0, <[PeerId]>::len) + usize::from(is_missing);
        let screen = if count > 0 {
            Screen::Count(count)
        } else {
            Screen::Nothing
        };
        (screen, Some(Phrase::WhoWatches))
    } else {
        (Screen::Play, Some(Phrase::Watch))
    };
    let Size { width, height } = sign.spot.area();
    let area = Tile::new(Space::new(), Look::default())
        .width(width)
        .height(height);
    let area = if !is_near {
        area.on_press_at(move |area| Message::OpenMenu(Menu::Person(peer), Place::Beside(area)))
    } else if screen == Screen::Play {
        area.on_press(act(Action::Watch(peer)))
    } else {
        area.on_press_at(move |area| Message::OpenMenu(Menu::Watchers(peer), Place::Beside(area)))
    };
    let hint = hint.filter(|_| shows).map_or("", |hint| ui.say(hint));
    let area = tip(ui, area, hint, Side::Top);
    let look = Look::letter(colors, sign.color);
    let hovered = look.text_hovered.unwrap_or(sign.color);
    Telly::new(letter, area, sign.spot, ui.rtl())
        .shows(shows.then_some(screen))
        .colors(sign.color, hovered, colors.sheet)
        .rests(sign.is_lost || app.is_behind())
        .stirs(sign.stir)
        .into()
}

/// What happens when the letter of somebody is pressed who shows something, and what to call that,
/// if it still makes a difference. To press it twice does the same.
pub(super) fn looking(app: &App, peer: PeerId) -> Option<(Message, Option<Phrase>)> {
    if peer == app.me {
        app.show.shows.own?;
        return Some((act(Action::Choose), Some(Phrase::ShowSomethingElse)));
    }
    app.show.of(peer).filter(|_| app.voice.is_with(peer))?;
    let (action, phrase) = if app.show.is_detached(peer) {
        (Action::Attach(peer), Some(Phrase::AttachShow))
    } else {
        let hung = app.show.hung();
        let is_large = hung.first().is_some_and(|(large, _)| *large == peer);
        (Action::Watch(peer), (!is_large).then_some(Phrase::Watch))
    };
    Some((act(action), phrase))
}
