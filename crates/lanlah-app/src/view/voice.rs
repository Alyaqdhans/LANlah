//! People who talk to each other.
//!
//! Whoever takes part in the voice of the open conversation stands on the line
//! above the page, which swings below the one who is heard. While the user takes
//! part, a row above their own name says where, whatever else is open.

use iced::widget::{Column, Space, container};
use iced::{Bottom, Fill, Shrink};
use lanlah_engine::Kind;
use lanlah_engine::wire::id::{ConversationId, PeerId};

use super::{COLUMN, INDENT, is_narrow};
use crate::app::chat::Chat;
use crate::app::voice::{Action, Participant};
use crate::app::{App, Menu, Message};
use crate::ui::bowstring::{Bowstring, Tune};
use crate::ui::controls::{Side, button, icon_button, raised, tip, word};
use crate::ui::floating::Place;
use crate::ui::i18n::{self, Phrase};
use crate::ui::icon::Icon;
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list;
use crate::ui::loudness::Loudness;
use crate::ui::stage::{Speaker, Stage};
use crate::ui::switchboard::{EDGE, LIST, Socket};
use crate::ui::theme::{NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::wire::{THIN, WIDTH};
use crate::ui::{Element, filled, icons};

/// Size of the letters on the line.
const LETTER: f32 = 62.0;
/// People who still have room next to each other in the list.
const GATHERED: usize = 5;

const fn act(action: Action) -> Message {
    Message::Voice(action)
}

/// Everybody in the voice of a conversation, if there is anybody.
pub(super) fn stage<'a>(app: &'a App, chat: &Chat, socket: Socket) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let id = chat.info.id;
    let participants = app.participants(id);
    if participants.is_empty() {
        return None;
    }
    let is_here = app.voice.place() == Some(id);
    // Many people stand closer together, and pictures need the room as well.
    let has_pictures = is_here && !app.show.shows.watched.is_empty();
    let letter = if participants.len() > 8 || has_pictures {
        42.0
    } else {
        LETTER
    };
    let mut people: Vec<Speaker<'a, Message>> = participants
        .iter()
        .map(|one| somebody(app, one, letter))
        .collect();
    let partner = match chat.info.kind {
        Kind::Direct(peer) => Some(peer),
        Kind::Group { .. } => None,
    };
    if let Some(peer) = partner.filter(|_| is_here && participants.len() == 1) {
        people.push(expected(app, peer, letter));
    }
    let end: Element<'a, Message> = if !is_here {
        entrance(app, id, partner)
    } else if is_narrow(app) {
        container(controls(app)).padding([6.0, 0.0]).into()
    } else {
        Space::new().into()
    };
    let stand = Letter::person(ui, "", letter).grounded().height();
    let stage = Stage::new(people, end, stand, ui.rtl(), socket);
    let stage = container(stage).padding(ui.pad(24.0, EDGE, 14.0, INDENT + 4.0));
    Some(stage.width(Fill).into())
}

/// Somebody on the line, with their name below it.
fn somebody<'a>(app: &'a App, one: &Participant, letter: f32) -> Speaker<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = app.name(one.peer);
    let is_silent = one.participation.is_muted || one.participation.is_deafened;
    let picture = Letter::person(ui, &name, letter).grounded().hug();
    let width = picture.wide();
    let picture = if one.is_lost {
        picture.color(colors.faint)
    } else if is_silent {
        picture.color(colors.muted)
    } else {
        picture
    };
    let mark = if one.participation.is_deafened {
        Some(icons::HEADPHONE_OFF)
    } else if one.participation.is_muted {
        Some(icons::MIC_OFF)
    } else if app
        .people
        .get(&one.peer)
        .is_some_and(|p| p.preferences.muted)
    {
        Some(icons::VOLUME_X)
    } else {
        None
    };
    let label = if one.is_lost {
        ui.say(Phrase::LostTheLine).to_owned()
    } else if one.peer == app.me {
        ui.say(Phrase::You).to_owned()
    } else {
        name
    };
    let label = Line::new(label).size(size::SMALL + 0.5).font(NAME);
    let label = if one.is_lost || is_silent {
        label.color(colors.muted)
    } else {
        label
    };
    let mark = mark.map(|icon: Icon| icon.view(13.0, colors.muted).into());
    let caption = ui.row(mark.into_iter().chain([label.into()])).spacing(5.0);
    let content = Column::new()
        .push(picture)
        .push(Space::new().height(WIDTH + 11.0))
        .push(container(caption).padding(ui.pad(0.0, 8.0, 0.0, 0.0)))
        .align_x(ui.start());
    let peer = one.peer;
    let tile = Tile::new(content, Look::letter(colors))
        .on_press_at(move |area| Message::OpenMenu(Menu::Person(peer), Place::Beside(area)))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(peer), Place::At(at)));
    let content = Column::new()
        .push(tile)
        .push(super::show::rolled_up(app, peer))
        .spacing(6.0)
        .align_x(ui.start());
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
    }
}

/// Somebody who has not answered yet.
fn expected(app: &App, peer: PeerId, letter: f32) -> Speaker<'_, Message> {
    let ui = &app.ui;
    let picture = Letter::person(ui, &app.name(peer), letter)
        .grounded()
        .hug()
        .color(ui.colors.faint);
    let width = picture.wide();
    let caption = Line::new(ui.say(Phrase::Calling))
        .size(size::SMALL + 0.5)
        .color(ui.colors.muted);
    let content = Column::new()
        .push(picture)
        .push(Space::new().height(WIDTH + 11.0))
        .push(caption)
        .align_x(ui.start());
    Speaker {
        content: content.into(),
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
    let phrase = if caller.is_some() {
        Phrase::AnswerCall
    } else {
        Phrase::JoinVoice
    };
    let join = button(ui, ui.say(phrase), Some(act(Action::Join(conversation))));
    let decline = caller.map(|peer| {
        let decline = Some(act(Action::Decline(peer)));
        word(ui, ui.say(Phrase::DeclineCall), decline).into()
    });
    ui.row(decline.into_iter().chain([join.into()]))
        .spacing(24.0)
        .into()
}

/// Microphone, headphones, and the way out.
fn controls(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let voices = &app.voice.voices;
    let is_call = app
        .voice
        .place()
        .and_then(|place| app.chats.get(&place))
        .is_some_and(|chat| matches!(chat.info.kind, Kind::Direct(_)));
    // What is off is what one has to know, so it has the colour of the line.
    let switch = |is_off, off: Icon, on: Icon, phrases: (Phrase, Phrase), action| {
        let icon = if is_off { off } else { on };
        let phrase = if is_off { phrases.0 } else { phrases.1 };
        let look = Look {
            text: Some(if is_off {
                ui.colors.line
            } else {
                ui.colors.ink
            }),
            ..Look::ghost(&ui.colors)
        };
        let button = Tile::new(icon.inherit(19.0), look)
            .width(38.0)
            .height(38.0)
            .centered()
            .on_press(act(action));
        tip(ui, button, ui.say(phrase), Side::Top)
    };
    let microphone = switch(
        voices.is_muted || voices.is_deafened,
        icons::MIC_OFF,
        icons::MIC,
        (Phrase::MicrophoneOn, Phrase::MicrophoneOff),
        Action::Mute,
    );
    let headphones = switch(
        voices.is_deafened,
        icons::HEADPHONE_OFF,
        icons::HEADPHONES,
        (Phrase::HearEverybody, Phrase::HearNobody),
        Action::Deafen,
    );
    let leave = if is_call {
        Phrase::HangUp
    } else {
        Phrase::LeaveVoice
    };
    let out = icon_button(ui, icons::PHONE_OFF, 38.0).on_press(act(Action::Leave));
    let out = tip(ui, out, ui.say(leave), Side::Top);
    let screen = super::show::switch(app);
    let everything = [microphone, headphones].into_iter().chain(screen);
    ui.row(everything.chain([out])).into()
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
    let texts = Column::new()
        .push(
            Line::new(app.conversation_name(&chat.info))
                .font(NAME)
                .fill(ui.start()),
        )
        .push(
            Line::new(state)
                .size(size::SMALL)
                .color(if has_trouble {
                    ui.colors.bad
                } else {
                    ui.colors.line
                })
                .fill(ui.start()),
        );
    let tile = Tile::new(texts, Look::row(&ui.colors))
        .padding(ui.pad(6.0, 8.0, 6.0, 20.0))
        .width(Fill)
        .on_press(Message::Open(place));
    let row = ui
        .row([tile.into(), controls(app)])
        .padding(ui.pad(8.0, 14.0, 0.0, 0.0));
    Some(row.into())
}

/// A few letters on a piece of the line: these people talk to each other.
pub(super) fn gathering(app: &App, conversation: ConversationId) -> Element<'_, Message> {
    let ui = &app.ui;
    let people = app.participants(conversation);
    let rest = people.len().saturating_sub(GATHERED);
    let letters = people.iter().take(GATHERED).map(|one| {
        Letter::person(ui, &app.name(one.peer), 17.0)
            .grounded()
            .hug()
            .into()
    });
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
    let letter = Letter::person(ui, &name, SIZE).grounded().hug();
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
    let decline = word(ui, ui.say(Phrase::DeclineCall), decline);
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
        Kind::Group { .. } => (icons::AUDIO_LINES, Phrase::TalkWithGroup, chat.info.joined),
    };
    // Where somebody is already, the way in is at the end of the line.
    let is_going_on = !app.participants(id).is_empty();
    if !is_possible || is_going_on {
        return None;
    }
    let start = icon_button(ui, icon, COLUMN - 6.0).on_press(act(Action::Join(id)));
    Some(tip(ui, start, ui.say(phrase), Side::Bottom))
}

/// How somebody arrives, in numbers with their names.
pub(super) fn numbers(app: &App, peer: PeerId) -> Vec<(Phrase, String)> {
    let Some(reception) = app.voice.receptions.get(&peer) else {
        return Vec::new();
    };
    let percent = |share: f64| i18n::isolate(&format!("{:.1} %", share * 100.0));
    let time = |delay| i18n::isolate(&super::details::milliseconds(delay));
    let way = app.quality.get(&peer).map(|quality| {
        let lost = quality.lost as f64 / quality.sent.max(1) as f64;
        [
            (Phrase::ThereAndBack, time(quality.round_trip)),
            (Phrase::LostPackets, percent(lost)),
        ]
    });
    let sound = [
        (Phrase::HeldBack, time(reception.buffer)),
        (Phrase::MadeUp, percent(reception.invented.into())),
    ];
    way.into_iter().flatten().chain(sound).collect()
}
