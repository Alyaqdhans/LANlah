//! People who talk to each other.
//!
//! Whoever takes part in the voice of the open conversation stands on the line
//! above the page, which swings below the one who is heard. While the user takes
//! part, a row above their own name says where, whatever else is open.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Color, Fill, Shrink};
use lanlah_engine::Kind;
use lanlah_engine::settings::Noise;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{Right, Rights};

use super::{
    COLUMN, INDENT, bridge, color_of, is_narrow, letter_of, page_width, plain_letter, show,
};
use crate::app::chat::Chat;
use crate::app::voice::{Action, Participant};
use crate::app::{App, Menu, Message, rights};
use crate::ui::block::Block;
use crate::ui::bowstring::{Bowstring, Tune};
use crate::ui::controls::{Side, button, decision, icon_button, raised, tip};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list;
use crate::ui::loudness::Loudness;
use crate::ui::stage::{Speaker, Stage};
use crate::ui::switchboard::{EDGE, LIST, NARROW, Socket};
use crate::ui::telly::{Spot, Stir};
use crate::ui::theme::{MEDIUM, NAME, mix, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::{BEND, THIN, WIDTH};
use crate::ui::{Element, Ui, filled, gap, icons};

/// Size of the letters on the line, and the smallest one in a crowd.
const LETTER: f32 = 62.0;
const SMALLEST: f32 = 24.0;
/// Stands for everybody who has no place on the line.
const OTHERS: u64 = u64::MAX;
/// People who still have room next to each other in the list.
const GATHERED: usize = 5;
/// Room between two buttons that have a menu each.
pub(super) const NEXT: f32 = 4.0;

const fn act(action: Action) -> Message {
    Message::Voice(action)
}

/// Where the first letter stands. In front of it there is room for a telly behind the bend of the
/// line, whether they share something or not, so that nobody has to move for it.
fn beginning(app: &App) -> f32 {
    let line = if is_narrow(app) { NARROW } else { 0.0 };
    line + BEND + 24.0
}

/// How wide the line is on which people stand who talk to each other.
pub(crate) fn line_width(app: &App) -> f32 {
    page_width(app) - beginning(app) - EDGE
}

/// Everybody in the voice of a conversation, if there is anybody.
pub(super) fn stage<'a>(app: &'a App, chat: &Chat, socket: Socket) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let id = chat.info.id;
    // In a large call, only some of them have a place.
    let (participants, hidden) = app.front(id);
    if participants.is_empty() {
        return None;
    }
    let is_here = app.voice.place() == Some(id);
    // Many people stand closer together, and pictures need the room as well.
    let has_pictures = is_here && !app.show.hung().is_empty();
    let letter = if participants.len() > 8 || has_pictures {
        42.0
    } else {
        LETTER
    };
    // Nobody stands on anybody else.
    let places = participants.len() + usize::from(hidden > 0);
    let room = line_width(app) / places as f32;
    let letter = letter.min(room * 0.7).max(SMALLEST);
    let mut people: Vec<Speaker<'a, Message>> = participants
        .iter()
        .map(|one| somebody(app, id, one, letter))
        .collect();
    people.extend((hidden > 0).then(|| others(app, hidden, letter)));
    let partner = match chat.info.kind {
        Kind::Direct(peer) => Some(peer),
        Kind::Group { .. } => None,
    };
    if let Some(peer) = partner.filter(|_| is_here && participants.len() == 1) {
        people.push(expected(app, peer, letter));
    }
    // Whoever has the word thinks of nothing else for now.
    let next = word(app).or_else(|| show::invitation(app));
    let mut invitation = next.filter(|_| is_here);
    let end: Element<'a, Message> = if !is_here && !app.may(id, app.me, Right::Join) {
        Space::new().into()
    } else if !is_here {
        entrance(app, id, partner)
    } else if is_narrow(app) {
        container(controls(app, 38.0, false))
            .padding([6.0, 0.0])
            .into()
    } else {
        invitation.take().unwrap_or_else(|| Space::new().into())
    };
    let stand = Letter::person(ui, "", letter).grounded().height();
    let stage = Stage::new(people, end, ui, stand, socket);
    let stage = container(stage).padding(ui.pad(24.0, EDGE, 14.0, beginning(app)));
    // Where the controls stand at the end of the line already, it gets a row of its own.
    let invitation = invitation.map(|invitation| {
        let invitation = container(invitation).align_x(ui.end()).width(Fill);
        invitation.padding(ui.pad(0.0, EDGE, 14.0, INDENT))
    });
    // It is always a column. Otherwise everybody on the line would be somebody else when the
    // invitation comes, and nothing could change slowly.
    let stage = Column::new().push(stage.width(Fill)).push(invitation);
    Some(stage.into())
}

/// The group has just let the user speak. Their microphone is off until they press this, so that
/// nobody is heard without knowing it.
fn word(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    if !app.voice.voices.has_word {
        return None;
    }
    let label = Line::new(ui.say(Phrase::SpeakNow)).font(MEDIUM).middle();
    let content = ui.row([icons::MIC.inherit(20.0).into(), label.into()]);
    let block = Block::new(ui, content.spacing(10.0), Some(act(Action::Mute)));
    Some(block.swelling().into())
}

/// How many others are there who have no place on the line.
fn others(app: &App, count: usize, letter: f32) -> Speaker<'_, Message> {
    let ui = &app.ui;
    let number = Letter::text(ui, i18n::isolate(&format!("+{count}")), letter * 0.7);
    let number = number.grounded().hug();
    let width = number.wide();
    let number = Tile::new(number, Look::word(&ui.colors));
    // It ends where all letters do.
    let stand = Letter::person(ui, "", letter).grounded().height();
    let number = container(number).height(stand).align_y(Bottom);
    Speaker {
        content: number.into(),
        key: OTHERS,
        width,
        loudness: Loudness::default(),
        tune: None,
        stir: Stir::default(),
    }
}

/// Somebody on the line, with their name below it.
fn somebody<'a>(
    app: &'a App,
    place: ConversationId,
    one: &Participant,
    letter: f32,
) -> Speaker<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.name_in(place, one.peer);
    // It does not matter whether they or the group want it like that.
    let is_deaf = one.participation.is_deafened || !app.may(place, one.peer, Right::Hear);
    let is_mute = one.participation.is_muted || !app.may(place, one.peer, Right::Speak);
    let is_silent = is_deaf || is_mute;
    let has_raised = app.has_raised(place, one.peer);
    // Whoever shows something is easy to find, as long as they do.
    let shows = if one.peer == app.me {
        app.show.shows.own.is_some()
    } else {
        app.show.of(one.peer).is_some()
    };
    let (color, own) = if one.is_lost {
        (colors.faint, colors.faint)
    } else if is_silent {
        (colors.muted, color_of(app, one.peer))
    } else {
        (color_of(app, one.peer), color_of(app, one.peer))
    };
    let picture = plain_letter(app, place, one.peer, letter);
    let picture = picture.grounded().hug();
    let width = picture.wide();
    let sign = show::Sign {
        spot: Spot::beside(&picture, letter, ui.rtl()),
        color: own,
        is_lost: one.is_lost,
        stir: Stir::default(),
    };
    let stir = sign.stir.clone();
    let picture = if one.is_lost {
        picture.color(color)
    } else {
        picture.around(color)
    };
    let label = if one.is_lost {
        let left = app.voice.waits_for(one.peer).unwrap_or_default();
        i18n::tell(
            ui.lang,
            Phrase::LostTheLine,
            &i18n::duration(left.as_secs()),
            "",
        )
    } else if one.peer == app.me {
        ui.say(Phrase::You).to_owned()
    } else {
        name
    };
    let label = Line::new(label).size(size::SMALL + 0.5).font(NAME);
    let label = if one.is_lost || is_silent {
        label.color(colors.muted)
    } else if shows {
        label
    } else {
        // The letter answers the pointer for both.
        label.color(colors.ink)
    };
    let mark = if has_raised {
        Some(icons::HAND.view(16.0, colors.line).into())
    } else {
        let icon = silence(app, one.peer, [is_deaf, is_mute]);
        icon.map(|icon| icon.view(13.0, colors.muted).into())
    };
    let way = bridge::passed_on(app, one.peer, Side::Bottom);
    // The name stays below the letter, whatever somebody switches off. What stands behind it is
    // laid out first, so that only the name gives way when there is little room.
    let caption = way.into_iter().chain(mark).chain([label.into()]);
    let caption = Ui::row_of(!ui.rtl(), caption).spacing(5.0);
    let peer = one.peer;
    let open = move |area| Message::OpenMenu(Menu::Person(peer), Place::Beside(area));
    // A press on the letter does something else then, so only one of them answers the pointer.
    let caption: Element<'a, Message> = if shows {
        let caption = Tile::new(caption, Look::name(colors));
        caption.on_press_at(open).into()
    } else {
        caption.into()
    };
    let content = figure(app, peer, (picture, color), caption, (shows, sign))
        .on_press_at(open)
        .on_menu(move |at| Message::OpenMenu(Menu::Person(peer), Place::At(at)));
    Speaker {
        content: content.into(),
        key: list::key(peer.as_bytes()),
        width,
        loudness: if one.peer == app.me {
            app.voice.ears.own.clone()
        } else {
            app.voice.ears.of(one.peer)
        },
        tune: app.voice.voices.calls.contains(&peer).then_some(Tune::Ring),
        stir,
    }
}

/// What keeps somebody from hearing or being heard, if there is something.
fn silence(app: &App, peer: PeerId, [is_deaf, is_mute]: [bool; 2]) -> Option<Icon> {
    let person = app.people.get(&peer);
    if is_deaf {
        Some(icons::HEADPHONE_OFF)
    } else if is_mute {
        Some(icons::MIC_OFF)
    } else {
        let is_muted = person.is_some_and(|person| person.preferences.muted);
        is_muted.then_some(icons::VOLUME_X)
    }
}

/// A letter on the line with something below it. Everybody is built in the same way, whatever they
/// do at the moment. Otherwise they would be somebody else as soon as they show something, and
/// whoever is new begins the way it ends, without any telly that pops up.
fn figure<'a>(
    app: &'a App,
    peer: PeerId,
    (letter, color): (Letter, Color),
    caption: impl Into<Element<'a, Message>>,
    (shows, sign): (bool, show::Sign),
) -> Tile<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    // Whoever shows something has two places to press, and everybody else has one.
    let (look, whole) = if shows {
        (Look::letter(colors, color), Look::default())
    } else {
        (Look::default(), Look::letter(colors, color))
    };
    // The screen is what most people want then. Everything else is at the telly and the name.
    let (watch, hint) = show::looking(app, peer).unzip();
    let picture = Tile::new(letter, look).on_press_maybe(watch);
    let hint = hint.flatten().map_or("", |hint| ui.say(hint));
    let picture = tip(ui, picture, hint, Side::Top);
    let picture = show::signed(app, peer, picture, shows, sign);
    let caption = container(caption).padding(ui.pad(WIDTH + 11.0, 8.0, 0.0, 0.0));
    let content = Column::new()
        .push(picture)
        .push(caption)
        .align_x(ui.start());
    Tile::new(content, whole)
}

/// Somebody who has not answered yet.
fn expected(app: &App, peer: PeerId, letter: f32) -> Speaker<'_, Message> {
    let ui = &app.ui;
    let picture = plain_letter(app, app.voice.place(), peer, letter);
    let picture = picture.grounded().hug();
    let width = picture.wide();
    let sign = show::Sign {
        spot: Spot::beside(&picture, letter, ui.rtl()),
        color: ui.colors.faint,
        is_lost: false,
        stir: Stir::default(),
    };
    let caption = Line::new(ui.say(Phrase::Calling))
        .size(size::SMALL + 0.5)
        .color(ui.colors.muted);
    Speaker {
        stir: sign.stir.clone(),
        content: figure(
            app,
            peer,
            (picture, ui.colors.faint),
            caption,
            (false, sign),
        )
        .into(),
        key: list::key(peer.as_bytes()),
        width,
        loudness: Loudness::default(),
        tune: Some(Tune::Wait),
    }
}

/// The way into the voice, at the end of the line.
fn entrance(
    app: &App,
    conversation: ConversationId,
    partner: Option<PeerId>,
) -> Element<'_, Message> {
    let ui = &app.ui;
    let caller = partner.filter(|peer| app.voice.voices.calls.contains(peer));
    let (phrase, action) = if caller.is_some() {
        (Phrase::AnswerCall, Action::Join(conversation))
    } else if app.could_watch(conversation) {
        (Phrase::JoinAndWatch, Action::JoinToWatch(conversation))
    } else {
        (Phrase::JoinVoice, Action::Join(conversation))
    };
    let join = button(ui, ui.say(phrase), Some(act(action)));
    let decline = caller.map(|peer| {
        let decline = Some(act(Action::Decline(peer)));
        decision(
            ui,
            Some(icons::PHONE_OFF),
            ui.say(Phrase::DeclineCall),
            false,
            decline,
        )
        .into()
    });
    ui.row(decline.into_iter().chain([join.into()]))
        .spacing(14.0)
        .into()
}

/// What a button for something looks like that is on or off. It says how that is, and not what a press
/// would do. What is off is what one has to know, so it has the colour of the line.
const fn switch(ui: &Ui, is_off: bool, off: Icon, on: Icon) -> (Icon, Color) {
    if is_off {
        (off, ui.colors.line)
    } else {
        (on, ui.colors.ink)
    }
}

/// Whether others hear the user, and whether the user hears them. Without a call, that is how the
/// next one begins, and both stand next to the name of the user. They go up to everything else as
/// soon as there is one. What a group does not let the user do is not there.
pub(super) fn ears(app: &App) -> [Option<Element<'_, Message>>; 2] {
    let ui = &app.ui;
    let voices = &app.voice.voices;
    let place = app.voice.place();
    let may = |right| place.is_none_or(|place| app.may(place, app.me, right));
    let is_talking = place.is_some();
    let is_off = voices.is_muted || voices.is_deafened;
    let look = switch(ui, is_off, icons::MIC_OFF, icons::MIC);
    let hint = match (is_off, is_talking) {
        (false, true) => Phrase::MicrophoneIsOn,
        (true, true) => Phrase::MicrophoneIsOff,
        (false, false) => Phrase::MicrophoneOnInCalls,
        (true, false) => Phrase::MicrophoneOffInCalls,
    };
    let (mute, menu) = (act(Action::Mute), Menu::Microphone);
    let microphone = || super::with_menu(app, look, hint, mute, menu);
    let look = switch(
        ui,
        voices.is_deafened,
        icons::HEADPHONE_OFF,
        icons::HEADPHONES,
    );
    let hint = match (voices.is_deafened, is_talking) {
        (false, true) => Phrase::SoundIsOn,
        (true, true) => Phrase::SoundIsOff,
        (false, false) => Phrase::SoundOnInCalls,
        (true, false) => Phrase::SoundOffInCalls,
    };
    let (deafen, menu) = (act(Action::Deafen), Menu::Speakers);
    let headphones = || super::with_menu(app, look, hint, deafen, menu);
    [
        may(Right::Speak).then(microphone),
        may(Right::Hear).then(headphones),
    ]
}

/// Everything that can be done while the user talks, and the way out, each of them this wide.
fn controls(app: &App, width: f32, is_wide: bool) -> Element<'_, Message> {
    let ui = &app.ui;
    let place = app.voice.place();
    let may = |right| place.is_none_or(|place| app.may(place, app.me, right));
    let is_call = app
        .voice
        .place()
        .and_then(|place| app.chats.get(&place))
        .is_some_and(|chat| matches!(chat.info.kind, Kind::Direct(_)));
    let is_kept = app.settings.voice.noise == Noise::Kept;
    let look = switch(ui, is_kept, icons::WIND_OFF, icons::WIND);
    let hint = if is_kept {
        Phrase::NoiseIsKept
    } else {
        Phrase::NoiseIsRemoved
    };
    let noise = super::with_menu(app, look, hint, act(Action::Noise), Menu::Noise);
    let leave = if is_call {
        Phrase::HangUp
    } else {
        Phrase::LeaveVoice
    };
    // This cannot be switched on and off like everything next to it, so it looks different.
    let (surface, bad) = (ui.colors.hover, ui.colors.bad);
    let look = Look {
        edge: None,
        idle: Some(surface),
        hovered: Some(mix(surface, bad, 0.2)),
        pressed: Some(mix(surface, bad, 0.32)),
        text: Some(bad),
        text_hovered: Some(bad),
        radius: 0.0,
    };
    let out = Tile::new(icons::PHONE_OFF.inherit(18.0), look)
        .width(width + 8.0)
        .height(34.0)
        .centered()
        .on_press(act(Action::Leave));
    let out = tip(ui, out, ui.say(leave), Side::Top);
    let out = container(out).padding(ui.pad(2.0, 0.0, 2.0, 8.0)).into();
    let is_showing = app.show.shows.own.is_some();
    let screen = (is_showing || may(Right::Show)).then(|| show::switch(app));
    // What the group does not let the user do is not there. They can ask for it instead.
    let hand = place.and_then(|place| hand(app, place, width));
    let noise = may(Right::Speak).then_some(noise);
    let apart = is_wide.then(gap);
    let [microphone, headphones] = ears(app);
    let all = [
        hand,
        microphone,
        headphones,
        noise,
        screen,
        apart,
        Some(out),
    ];
    ui.row(all.into_iter().flatten()).spacing(NEXT).into()
}

/// Lets the user ask for what they may not do in the voice of a group, or take that back.
fn hand(app: &App, place: ConversationId, width: f32) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let missing = [Right::Speak, Right::Show].into_iter();
    let missing: Vec<Right> = missing
        .filter(|right| !app.may(place, app.me, *right))
        .collect();
    let is_raised = !app.own_wish(place).is_empty();
    let raise = |wants| Message::Rights(rights::Action::Raise(place, wants));
    let phrase = match missing[..] {
        [] => return None,
        _ if is_raised => Phrase::HandDown,
        [Right::Speak] => Phrase::HandToSpeak,
        [Right::Show] => Phrase::HandToShow,
        _ => Phrase::HandToWrite,
    };
    let look = Look {
        text: Some(if is_raised {
            ui.colors.line
        } else {
            ui.colors.ink
        }),
        ..Look::ghost(&ui.colors)
    };
    let button = Tile::new(icons::HAND.inherit(19.0), look)
        .width(width)
        .height(38.0)
        .centered();
    let button = match missing[..] {
        _ if is_raised => button.on_press(raise(Rights::NONE)),
        [right] => button.on_press(raise(right.into())),
        // There is more than one thing to ask for.
        _ => button
            .selected(matches!(app.menu, Some((Menu::Wish(_), _))))
            .on_press_at(move |area| Message::OpenMenu(Menu::Wish(place), Place::Beside(area))),
    };
    Some(tip(ui, button, ui.say(phrase), Side::Top))
}

/// Where the user is talking, while they are.
pub(super) fn live(app: &App) -> Option<Element<'_, Message>> {
    let ui = &app.ui;
    let place = app.voice.place()?;
    let chat = app.chats.get(&place)?;
    let is_waiting =
        matches!(chat.info.kind, Kind::Direct(_)) && app.participants(place).len() == 1;
    let state = if app
        .voice
        .troubles
        .contains_key(&lanlah_engine::Side::Microphone)
    {
        ui.say(Phrase::MicrophoneTrouble).to_owned()
    } else if app
        .voice
        .troubles
        .contains_key(&lanlah_engine::Side::Speakers)
    {
        ui.say(Phrase::SpeakersTrouble).to_owned()
    } else if is_waiting {
        ui.say(Phrase::Calling).to_owned()
    } else {
        i18n::duration(app.voice.duration().as_secs())
    };
    let has_trouble = !app.voice.troubles.is_empty();
    let name = Line::new(app.conversation_name(&chat.info))
        .font(NAME)
        .fill(ui.start());
    let state = Line::new(state).size(size::SMALL).color(if has_trouble {
        ui.colors.bad
    } else {
        ui.colors.line
    });
    let pulse = super::connections::pulse(app).filter(|_| !has_trouble && !is_waiting);
    let name = Tile::new(name, Look::row(&ui.colors))
        .padding(ui.pad(6.0, 8.0, 6.0, 20.0))
        .width(Fill)
        .on_press(Message::Open(place));
    let end = ui.pad(0.0, 22.0, 0.0, 0.0);
    // What is wrong takes more than a few letters.
    let (beside, below) = if has_trouble {
        let state = container(state.fill(ui.start()));
        (None, Some(state.padding(ui.pad(0.0, 22.0, 4.0, 20.0))))
    } else {
        let state = [Some(state.into()), pulse].into_iter().flatten();
        (Some(ui.row(state).padding(end).into()), None)
    };
    let head = ui.row([Some(name.into()), beside].into_iter().flatten());
    let controls = container(controls(app, 38.0, true)).padding(ui.pad(0.0, 14.0, 4.0, 11.0));
    let content = Column::new().push(head).push(below).push(controls);
    Some(content.padding(ui.pad(6.0, 0.0, 0.0, 0.0)).into())
}

/// A few letters on a piece of the line: these people talk to each other.
pub(super) fn gathering(app: &App, conversation: ConversationId) -> Element<'_, Message> {
    let ui = &app.ui;
    let people = app.participants(conversation);
    let rest = people.len().saturating_sub(GATHERED);
    let letters = people
        .iter()
        .take(GATHERED)
        .map(|one| letter_of(app, conversation, one.peer, 17.0))
        .map(|letter| letter.grounded().hug().into());
    let rest = (rest > 0).then(|| {
        Letter::text(ui, format!("+{rest}"), 15.0)
            .grounded()
            .hug()
            .color(ui.colors.muted)
            .into()
    });
    let letters = ui
        .row(letters.chain(rest))
        .spacing(7.0)
        .align_y(Bottom)
        .padding([0.0, 3.0]);
    let line = container(Space::new().width(Fill).height(THIN)).style(filled(ui.colors.line));
    Column::new()
        .push(letters)
        .push(Space::new().height(2.0))
        .push(line)
        .width(Shrink)
        .into()
}

/// Everybody who is calling, above everything else. Whoever can be answered on
/// the page already is left out.
pub(super) fn calls(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let is_page_visible = app.form.is_none() && !(is_narrow(app) && app.shows_details);
    let is_on_page =
        |peer| is_page_visible && app.open == Some(ConversationId::direct(app.me, peer));
    let calls = &app.voice.voices.calls;
    let calls = calls
        .iter()
        .filter(|peer| !is_on_page(**peer))
        .map(|peer| call(app, *peer));
    let start = if is_narrow(app) {
        14.0
    } else {
        LIST + INDENT - 20.0
    };
    container(Column::with_children(calls).spacing(12.0).max_width(520.0))
        .width(Fill)
        .align_x(ui.start())
        .padding(ui.pad(18.0, 18.0, 0.0, start))
        .into()
}

/// Somebody who is calling stands on a line that rings.
fn call(app: &App, peer: PeerId) -> Element<'_, Message> {
    const SIZE: f32 = 58.0;
    const SPACE: f32 = 20.0;

    let ui = &app.ui;
    let name = app.name(peer);
    let letter = letter_of(app, None, peer, SIZE).grounded().hug();
    let width = letter.wide();
    let texts = Column::new()
        .push(
            Line::new(name)
                .size(size::TITLE - 2.0)
                .font(NAME)
                .fill(ui.start()),
        )
        .push(
            Line::new(ui.say(Phrase::IsCalling))
                .color(ui.colors.muted)
                .fill(ui.start()),
        )
        .padding(ui.pad(0.0, 0.0, 10.0, 0.0));
    let answer = button(
        ui,
        ui.say(Phrase::AnswerCall),
        Some(act(Action::Answer(peer))),
    );
    let decline = Some(act(Action::Decline(peer)));
    let decline = decision(
        ui,
        Some(icons::PHONE_OFF),
        ui.say(Phrase::DeclineCall),
        false,
        decline,
    );
    let row = ui
        .row([
            letter.into(),
            texts.into(),
            container(decline).padding([6.0, 0.0]).into(),
            answer.into(),
        ])
        .spacing(SPACE)
        .align_y(Bottom)
        .padding(ui.pad(20.0, SPACE, 0.0, SPACE));
    let string = Bowstring::new(ui, SPACE - 9.0, SPACE + width + 9.0);
    // The lower half of the string swings over what lies below.
    Column::new()
        .push(raised(ui, row).width(Fill))
        .push(container(string).padding(iced::Padding::ZERO.top(-Bowstring::MIDDLE)))
        .into()
}

/// Starts the voice of a conversation, or a call.
pub(super) fn start<'a>(app: &'a App, chat: &Chat) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let id = chat.info.id;
    let (icon, phrase, is_possible) = match chat.info.kind {
        Kind::Direct(peer) => {
            let is_there = app.availability_of(peer).is_some() && !app.is_blocked(peer);
            (icons::PHONE, Phrase::Call, is_there)
        }
        Kind::Group { .. } => {
            let may_join = chat.info.joined && app.may(id, app.me, Right::Join);
            (icons::PHONE_TWO, Phrase::TalkWithGroup, may_join)
        }
    };
    // Where somebody is already, the way in is at the end of the line.
    let is_going_on = !app.participants(id).is_empty();
    if !is_possible || is_going_on {
        return None;
    }
    let start = icon_button(ui, icon, COLUMN - 6.0).on_press(act(Action::Join(id)));
    Some(tip(ui, start, ui.say(phrase), Side::Bottom))
}
