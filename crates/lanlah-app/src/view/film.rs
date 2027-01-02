//! Films: among messages, in a window of their own, and on the whole screen.
//!
//! They stand on their line like pictures. What can be done with one stands below that.

use std::sync::Arc;

use iced::alignment::Horizontal;
use iced::widget::{Column, Space, container};
use iced::{Center, Fill, Size, window};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::wire::op::{Attachment, Glimpse};
use lanlah_engine::{FilmState, FilmTrouble, Screening, TrackKind};

use super::{Deed, file, is_tight, menus, spread};
use crate::app::films::{self, Action};
use crate::app::show::OwnWindow;
use crate::app::{App, Message, cutting, show};
use crate::render;
use crate::ui::cinema::Cinema;
use crate::ui::controls::{SMALL, Side, icon_button, raised, tip};
use crate::ui::gallery;
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::icon::Icon;
use crate::ui::line::Line;
use crate::ui::list;
use crate::ui::pair::Pair;
use crate::ui::reel::{Reel, SHORTEST, Touch};
use crate::ui::slider::Slider;
use crate::ui::theme::size;
use crate::ui::{Element, Ui, icons};

/// The largest film among messages.
const LARGEST: Size = Size::new(480.0, 320.0);
/// The same if nobody knows its shape yet.
const UNKNOWN: (u32, u32) = (16 * 30, 9 * 30);
/// Below this width, what stands below a film needs a second row.
const NARROW: f32 = 400.0;
/// Size of the buttons where there is nothing but a film.
const LARGE: f32 = 40.0;

const fn act(action: Action) -> Message {
    Message::Film(action)
}

/// A number for the pictures of a film.
fn key(of: AttachmentId) -> u64 {
    list::key(of.message.as_bytes()) ^ u64::from(of.position)
}

/// How large a film is among messages. Small ones are not made larger, but nobody has to look for
/// them either.
fn fit((width, height): (u32, u32)) -> Size {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (LARGEST.width / width).min(LARGEST.height / height);
    let scale = scale.min((200.0 / width.max(height)).max(1.0));
    Size::new((width * scale).max(40.0), (height * scale).max(40.0))
}

/// Something that can be done with a film.
fn tool<'a>(
    app: &App,
    size: f32,
    icon: Icon,
    phrase: Phrase,
    action: Action,
) -> Element<'a, Message> {
    let button = icon_button(&app.ui, icon, size).on_press(act(action));
    tip(&app.ui, button, app.ui.say(phrase), Side::Top)
}

/// Lets the film be heard, or not.
fn sound<'a>(app: &App, size: f32) -> Element<'a, Message> {
    let (icon, phrase) = if app.film.is_silent {
        (icons::VOLUME_X, Phrase::SoundIsOff)
    } else {
        (icons::VOLUME_2, Phrase::SoundIsOn)
    };
    tool(
        app,
        size,
        icon,
        phrase,
        Action::Silence(!app.film.is_silent),
    )
}

/// Where somebody is in a film, and how long it is altogether.
fn time(now: i64, film: Option<&FilmState>, length: u64) -> String {
    let seconds = |time: i64| time.max(0).cast_unsigned() / 1_000_000;
    let contents = film.and_then(|film| film.contents.as_ref());
    let known = contents.and_then(|contents| contents.duration);
    let length = known.map_or(length / 1000, seconds);
    let whole = (length > 0).then(|| i18n::duration(length));
    let now = (film.is_some() || now > 0).then(|| i18n::duration(seconds(now)));
    match (now, whole) {
        (Some(now), Some(whole)) => i18n::isolate(&format!("{now} / {whole}")),
        (now, whole) => now.or(whole).unwrap_or_default(),
    }
}

/// The same, and how many people it comes from while it comes from several of them at once.
fn progress(app: &App, of: AttachmentId, clock: String) -> String {
    let way = app.files.info(of).and_then(|info| info.watched);
    let way = way.filter(|way| way.sources > 1 && way.done < way.total);
    way.map_or(clock.clone(), |way| {
        let helpers = Counted::Sources.say(app.ui.lang, way.sources);
        [clock, helpers].join(file::DOT)
    })
}

/// What kind of shape a film has, as far as anybody says so.
fn shape(attachment: &Attachment) -> (u32, u32) {
    let known = attachment.film.as_ref();
    known.map_or(UNKNOWN, |film| (film.width, film.height))
}

/// Something below a film that gives way if there is too little room, and something at the end,
/// where the picture ends as well.
pub(super) fn below<'a>(
    ui: &Ui,
    attachment: &Attachment,
    start: Element<'a, Message>,
    end: Element<'a, Message>,
) -> Element<'a, Message> {
    let start = container(start).width(Fill).align_x(ui.start());
    let row = ui.row([start.into(), end]);
    let row = row.spacing(10.0).align_y(Center);
    // Words have some room around them that nobody sees.
    let width = fit(shape(attachment)).width.max(SHORTEST) + 8.0;
    let row = container(row).max_width(width);
    container(row).width(Fill).align_x(ui.start()).into()
}

/// What can be done with a film among messages once it is open.
fn tools<'a>(app: &App, is_open: bool, is_elsewhere: bool) -> Vec<Element<'a, Message>> {
    if !is_open {
        return Vec::new();
    }
    let sound = sound(app, SMALL);
    let tool = |icon, phrase, action| tool(app, SMALL, icon, phrase, action);
    if is_elsewhere {
        let icon = icons::CORNER_DOWN_LEFT;
        return vec![sound, tool(icon, Phrase::AttachShow, Action::Detach)];
    }
    let window = render::has_windows().then(|| {
        let icon = icons::PICTURE_IN_PICTURE_2;
        tool(icon, Phrase::DetachShow, Action::Detach)
    });
    let fill = tool(icons::MAXIMIZE, Phrase::FillScreen, Action::Fill);
    [Some(sound), window, Some(fill)]
        .into_iter()
        .flatten()
        .collect()
}

/// What is wrong with a film, if anybody has to know.
fn trouble(app: &App, of: AttachmentId, film: &FilmState) -> Option<(Phrase, bool)> {
    match &film.trouble {
        Some(FilmTrouble::Damaged | FilmTrouble::Crashed) => {
            return Some((Phrase::FilmBroken, true));
        }
        Some(FilmTrouble::Gone) => return Some((Phrase::FileGone, true)),
        Some(_) => return Some((Phrase::FilmUnknown, true)),
        None if film.unknown.is_some() => return Some((Phrase::FilmUnknown, true)),
        None => {}
    }
    let info = app.files.info(of)?;
    let is_lost = info.watched.is_some_and(|way| way.sources == 0);
    (film.is_waiting && is_lost).then_some((Phrase::FilmWaits, false))
}

/// A film that was sent with a message, and everything that can be done with it.
pub(super) fn among_messages<'a>(
    app: &'a App,
    of: AttachmentId,
    attachment: &'a Attachment,
    author: PeerId,
    side: Horizontal,
) -> Element<'a, Message> {
    let ui = &app.ui;
    let known = attachment.film.as_ref();
    let length = known.map_or(0, |film| film.length);
    let blur = known.and_then(|film| gallery::blurred(&Glimpse::decode(&film.preview).blur));
    let trailer = app.files.path(of.trailer());
    let preview = trailer.and_then(gallery::preview);
    // In another window, it is seen only there, and its line is still here.
    let is_elsewhere = app.film.of == Some(of) && app.has_film_elsewhere();
    let screening = app.film.screening(of).cloned();
    let film = screening.as_ref().map(|screening| screening.state());
    let start = app.film.place(of);
    let size = fit(shape(attachment));
    let reel = Reel::line(ui, key(of), move |touch| films::touched(of, touch))
        .picture(size, blur)
        .preview(preview)
        .screening(screening)
        .about(length, app.share_here(of))
        .from(start)
        .apart(is_elsewhere.then(|| ui.say(Phrase::FilmIsApart)))
        .covered(app.is_behind());

    let now = film.as_ref().map_or(start, |film| film.time);
    let clock = progress(app, of, time(now, film.as_ref(), length));
    let clock = Line::new(clock).size(size::SMALL).color(ui.colors.muted);
    let name = Line::new(i18n::embed(&attachment.name));
    let name = name.size(size::SMALL).color(ui.colors.muted).middle();
    let handle = spread::handle(app, of, file::small(ui, attachment), false);
    let name = Pair::new(ui, name, handle, 6.0);
    let tools = ui.row(tools(app, film.is_some(), is_elsewhere));
    // While it is on its way, that stands next to how it is going.
    let end = (!file::is_under_way(app, of)).then(|| file::end(app, of, attachment, author));
    let end = ui.row(end.flatten());
    let row = |start, end| container(below(ui, attachment, start, end)).height(SMALL);
    let mut content = Column::new().push(reel).align_x(side);
    content = if is_tight(app) || size.width < NARROW {
        // What can be done with the film stands closer to it than what belongs to the file.
        content
            .push(row(clock.into(), tools.into()))
            .push(row(name.into(), end.into()))
    } else {
        let start = ui.row([clock.into(), name.into()]).spacing(10.0);
        let end = ui.row([tools.into(), end.into()]);
        content.push(row(start.into(), end.into()))
    };
    let trouble = film.as_ref().and_then(|film| trouble(app, of, film));
    if let Some((phrase, is_bad)) = trouble {
        let color = if is_bad {
            ui.colors.bad
        } else {
            ui.colors.muted
        };
        let text = ui.paragraph(ui.say(phrase), size::SMALL, color);
        content = content.push(container(text).max_width(LARGEST.width));
    }
    content.into()
}

/// What can be done with a film besides what can be done with every file.
pub(super) fn deeds<'a>(app: &App, of: AttachmentId) -> Vec<Element<'a, Message>> {
    let ui = &app.ui;
    // Whoever has a film can send a part of it on.
    let path = app.files.path(of);
    let place = app.open.filter(|place| app.can_send_files(*place));
    let cut = place.zip(path).map(|(place, path)| {
        let cut = Message::Cut(cutting::Action::Open(place, path.to_owned()));
        Deed::new(icons::SCISSORS, Phrase::CutFilm, cut).in_menu(ui)
    });
    let Some(screening) = app.film.screening(of) else {
        let open = act(Action::Open(of, app.film.place(of)));
        let play = Deed::new(icons::PLAY, Phrase::PlayFilm, open).in_menu(ui);
        return [play].into_iter().chain(cut).collect();
    };
    let film = screening.state();
    let (icon, phrase) = if film.is_playing {
        (icons::PAUSE, Phrase::Pause)
    } else {
        (icons::PLAY, Phrase::PlayFilm)
    };
    let volume = Column::new()
        .push(menus::share(ui, Phrase::VolumeOf, loudness(app)))
        .push(volume(app).width(Fill));
    let mut items = vec![
        container(volume).padding([2.0, 18.0]).into(),
        Deed::new(icon, phrase, act(Action::Toggle)).in_menu(ui),
    ];
    let contents = film.contents.as_ref();
    let tracks = contents.map_or(&[][..], |contents| &contents.tracks);
    let sounds = tracks.iter().filter(|track| track.kind == TrackKind::Sound);
    let sounds: Vec<_> = sounds.collect();
    if sounds.len() > 1 {
        let title = Line::new(ui.say(Phrase::SoundOfFilm)).size(size::SMALL);
        let title = title.color(ui.colors.muted).fill(ui.start());
        items.push(container(title).padding([6.0, 18.0]).into());
        items.extend(sounds.into_iter().zip(1_u64..).map(|(track, number)| {
            let known = [&track.title, &track.language].map(String::as_str);
            let known = known.into_iter().filter(|text| !text.is_empty());
            let known: Vec<_> = known.collect();
            let label = if known.is_empty() {
                i18n::number(number)
            } else {
                i18n::embed(&known.join(" · "))
            };
            let is_heard = film.sound == Some(track.number);
            menus::option(ui, &label, is_heard, act(Action::Sound(track.number)))
        }));
    }
    items.extend(cut);
    items
}

/// How loud films are, in percent.
fn loudness(app: &App) -> f32 {
    let film = &app.film;
    f32::from(if film.is_silent { 0 } else { film.volume })
}

/// Changes that.
fn volume<'a>(app: &App) -> Slider<'a, Message> {
    let slider = Slider::new(&app.ui, 0.0..=200.0, 5.0, loudness(app), |percent| {
        act(Action::Volume(percent as u16))
    });
    slider.usual(100.0)
}

/// What a touch means where there is nothing but the film. Two quick ones `fill` the screen.
fn touched(touch: Touch, fill: Message) -> Message {
    match touch {
        Touch::Fill => fill,
        Touch::Silence => act(Action::Mute),
        Touch::Open(_) | Touch::Toggle => act(Action::Toggle),
        // Everything that can be done is there already.
        Touch::Menu(_) => act(Action::Tick),
    }
}

/// The film with as much room as there is, in the main window.
pub(super) fn filled_screen(app: &App) -> Option<Element<'_, Message>> {
    let icon = icons::MINIMIZE;
    let end = tool(app, LARGE, icon, Phrase::LeaveFullScreen, Action::Fill);
    let (density, width) = (app.density(), app.width());
    cinema(app, density, width, [end], |touch| {
        touched(touch, act(Action::Fill))
    })
}

/// The film in a window of its own.
pub(super) fn own_window<'a>(app: &'a App, own: &OwnWindow) -> Option<Element<'a, Message>> {
    let id: window::Id = own.id;
    let on_top = app.settings.show.on_top;
    let (icon, phrase) = if on_top {
        (icons::PIN_FILLED, Phrase::IsOnTop)
    } else {
        (icons::PIN, Phrase::IsNotOnTop)
    };
    let ui = &app.ui;
    let show_tool = |icon, phrase, action| {
        let button = icon_button(ui, icon, LARGE).on_press(Message::Show(action));
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let pin = show_tool(icon, phrase, show::Action::StayOnTop);
    let (icon, phrase) = if own.is_full {
        (icons::MINIMIZE, Phrase::LeaveFullScreen)
    } else {
        (icons::MAXIMIZE, Phrase::FillScreen)
    };
    let fill = show_tool(icon, phrase, show::Action::Stretch(id));
    let icon = icons::CORNER_DOWN_LEFT;
    let back = tool(app, LARGE, icon, Phrase::AttachShow, Action::Detach);
    let density = own.density * app.scale();
    let width = own.width / app.scale();
    let stretch = Message::Show(show::Action::Stretch(id));
    cinema(app, density, width, [pin, fill, back], move |touch| {
        touched(touch, stretch.clone())
    })
}

/// A film that fills everything, with its line and everything else below it.
fn cinema<'a, const COUNT: usize>(
    app: &'a App,
    density: f32,
    width: f32,
    more: [Element<'a, Message>; COUNT],
    on_touch: impl Fn(Touch) -> Message + Clone + 'a,
) -> Option<Element<'a, Message>> {
    /// Below this width, there is no room for the name and a slider.
    const SCANT: f32 = 620.0;

    let ui = &app.ui;
    let of = app.film.of?;
    let screening: Arc<Screening> = Arc::clone(app.film.screening.as_ref()?);
    let film = screening.state();
    let trailer = app.files.path(of.trailer());
    let preview = trailer.and_then(gallery::preview);
    let line = Reel::line(ui, key(of) ^ 2, on_touch.clone())
        .preview(preview)
        .screening(Some(Arc::clone(&screening)));
    let (icon, phrase) = if film.is_playing {
        (icons::PAUSE, Phrase::Pause)
    } else {
        (icons::PLAY, Phrase::PlayFilm)
    };
    let play = tool(app, LARGE, icon, phrase, Action::Toggle);
    let clock = progress(app, of, time(film.time, Some(&film), 0));
    let clock = Line::new(clock).size(size::SMALL + 0.5);
    let has_room = width > SCANT;
    let name = has_room.then(|| {
        let name = Line::new(i18n::embed(&app.film_name())).size(size::SMALL + 0.5);
        name.middle().fill(ui.start()).into()
    });
    let gap = || Space::new().width(Fill).into();
    let slider = has_room.then(|| {
        let slider = container(volume(app).width(120.0));
        slider.padding(ui.pad(0.0, 10.0, 0.0, 2.0)).into()
    });
    let start = ui.row([play, clock.into(), name.unwrap_or_else(gap)]);
    let start = container(start.spacing(12.0)).width(Fill);
    let end = [sound(app, LARGE)].into_iter().chain(slider).chain(more);
    let row = ui.row([start.into(), ui.row(end).into()]).spacing(16.0);
    let panel = Column::new().push(line).push(row).width(Fill);
    let panel = raised(ui, container(panel).padding([10.0, 16.0]));
    let cinema = Cinema::of_film(key(of), screening, panel.into(), density, on_touch);
    Some(cinema.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn films_keep_their_shape() {
        assert_eq!(fit((1920, 1080)), Size::new(480.0, 270.0));
        assert_eq!(fit((1080, 1920)), Size::new(180.0, 320.0));
        // Very small ones can still be seen.
        let small = fit((128, 96));
        assert!((small.width / small.height - 128.0 / 96.0).abs() < 0.01);
        assert!(small.width >= 128.0 && small.width <= 210.0, "{small:?}");
    }

    #[test]
    fn a_film_says_where_it_is() {
        let bare = |text: String| text.replace(['\u{2066}', '\u{2068}', '\u{2069}'], "");
        assert_eq!(bare(time(0, None, 95_400)), "1:35");
        assert_eq!(bare(time(0, None, 0)), "");
        let film = FilmState::default();
        assert_eq!(bare(time(0, Some(&film), 95_400)), "0:00 / 1:35");
        assert_eq!(bare(time(12_900_000, Some(&film), 0)), "0:12");
        // Somebody was here before.
        assert_eq!(bare(time(12_900_000, None, 95_400)), "0:12 / 1:35");
    }
}
