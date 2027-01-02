//! The list of conversations and people.
//!
//! How large a row is says how much it wants attention. The conversation that is
//! open is the largest one. It takes the place of a title above the messages,
//! and everything about it unrolls below it. Groups and people have a part of
//! the list each, so that nobody writes to a group what is meant for one person.

use iced::widget::{Column, Space, container};
use iced::{Center, Fill};
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::{Content, Entry, Interest, Kind, Person, fold};

use super::conversation::with_keys;
use super::{
    COLUMN, HEAD, SWITCH, availability_phrase, bridge, conversation_letter, details, field,
    is_narrow, news_in_list, nothing, settings, standing, unfolds, voice,
};
use crate::app::chat::{self, Chat, gist};
use crate::app::preferences::{Action, Page};
use crate::app::{App, FieldName, Menu, Message, Section, Talk};
use crate::ui::controls::{Side, icon_button, tip};
use crate::ui::field::Frame;
use crate::ui::floating::Place;
use crate::ui::fold::Fold;
use crate::ui::grow::{Growth, Rank};
use crate::ui::i18n::{self, Counted, Phrase};
use crate::ui::letter::Letter;
use crate::ui::line::Line;
use crate::ui::list::{self, Key, List};
use crate::ui::note::Note;
use crate::ui::opening::{Emerge, Way};
use crate::ui::switchboard::{Contact, Socket};
use crate::ui::theme::{DISPLAY, LOUD, MEDIUM, NAME, size};
use crate::ui::tile::{Look, Tile};
use crate::ui::{Element, gap, icons};

type Row<'a> = (Key, Element<'a, Message>);

/// Height of the part above the list.
const TOP: f32 = 74.0;
/// Height of the name of a part of the list.
const PART: f32 = 36.0;
/// Height of the name of the user, with everything that is next to it.
const CARD: f32 = 52.0;
/// The row with everything about the open conversation.
const DETAILS: Key = Key::MAX - 7;
/// The headings above people without a conversation, above groups, and above everybody else.
const NEARBY: Key = Key::MAX - 8;
const GROUPS: Key = Key::MAX - 9;
const PEOPLE: Key = Key::MAX - 10;
/// What there is to say about two people who can only reach each other through the user.
const BRIDGE: Key = Key::MAX - 11;

pub(super) fn view(app: &App, socket: Socket) -> Element<'_, Message> {
    let ui = &app.ui;
    let query = app.search.text();
    let query = query.trim();
    let is_searching = !query.is_empty();
    let rows = if is_searching {
        results(app, query)
    } else {
        everything(app)
    };
    let open = app.current().map(|chat| list::key(chat.info.id.as_bytes()));
    let is_listed = |key: &Key| rows.iter().any(|(known, _)| known == key);
    let head = open.filter(is_listed);
    let plug = head.map(|head| if is_listed(&DETAILS) { DETAILS } else { head });
    if app.current().is_some() && plug.is_none() {
        // While searching, the line begins at what is being looked for.
        socket.set(Contact::Row(TOP - 8.0));
    }
    // Whoever does not match the search any more folds up, and so does what has been answered. The
    // details have the line that comes down with them.
    let rows = rows.into_iter().map(|(key, row)| {
        let row = if key == DETAILS {
            row
        } else {
            Fold::new(Some(row)).into()
        };
        (key, row)
    });
    let list = List::new(ui, rows.collect())
        .margin(4.0)
        .glides()
        .steady(app.bridges.count, BRIDGE)
        .keep(head)
        .plug(plug, socket);
    let others = Column::new()
        .push(top(app))
        .push(list)
        .width(Fill)
        .height(Fill);
    Column::new()
        .push(Emerge::new(Way::Near, others).kept())
        .push(Fold::new(news_in_list(app)))
        .push(Fold::new(voice::live(app)))
        .push(Emerge::new(Way::Begins, own_card(app)))
        .width(Fill)
        .height(Fill)
        .into()
}

fn top(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let search = field(app, FieldName::Search).map(|field| {
        let field = field.placeholder(ui.say(Phrase::Search)).framed(Frame {
            padding: [9.0, 0.0].into(),
            resting: None,
            focused: Some(ui.colors.line),
        });
        Element::from(field)
    });
    let is_open = matches!(app.menu, Some((Menu::New, _)));
    let new = icon_button(ui, icons::PLUS, 40.0)
        .selected(is_open)
        .on_press_at(|area| Message::OpenMenu(Menu::New, Place::Beside(area)));
    // Where everybody stands on the line. In a small window, there is only the list.
    let home = (!is_narrow(app)).then(|| {
        let home = icon_button(ui, icons::HOUSE, 40.0)
            .selected(app.open.is_none())
            .on_press(Message::Leave);
        let label = with_keys(ui.say(Phrase::HomeAgain), Some("Esc"));
        tip(ui, home, label, Side::Bottom)
    });
    let new = tip(ui, new, ui.say(Phrase::Add), Side::Bottom);
    let buttons = ui.row(home.into_iter().chain([new]));
    ui.row([
        icons::SEARCH.view(19.0, ui.colors.muted).into(),
        search.unwrap_or_else(gap),
        buttons.into(),
    ])
    .spacing(14.0)
    .height(TOP)
    .padding(ui.pad(0.0, 14.0, 0.0, 22.0))
    .into()
}

/// The user, whether they want to be reached, and the way to the settings.
fn own_card(app: &App) -> Element<'_, Message> {
    let ui = &app.ui;
    let availability = Some(app.availability);
    let own = &app.settings.profile.name;
    let name = Line::new(own).font(NAME).fill(ui.start());
    let status = ui.say(availability_phrase(availability)).to_owned();
    let load = settings::load(app).filter(|_| app.settings.appearance.details);
    let status = match load {
        Some(load) => i18n::in_order(ui.lang, &format!("{status} · {load}")),
        None => status,
    };
    let status = Line::new(status)
        .size(size::SMALL)
        .color(ui.colors.muted)
        .fill(ui.start());
    let who = ui
        .row([
            Letter::person(ui, own, 34.0)
                .color(ui.colors.line)
                .standing(ui, availability)
                .width(COLUMN)
                .sound(app.voice.ears.own.clone())
                .into(),
            Column::new().push(name).push(status).into(),
        ])
        .spacing(14.0);
    let card = Tile::new(who, Look::row(&ui.colors))
        .padding(ui.pad(8.0, 8.0, 8.0, 18.0))
        .width(Fill)
        .selected(matches!(app.menu, Some((Menu::Availability, _))))
        .on_press_at(|area| Message::OpenMenu(Menu::Availability, Place::Beside(area)));
    let open = Message::Preferences(Action::Open(Page::Profile));
    let settings = Tile::new(icons::SETTINGS.inherit(19.0), Look::ghost(&ui.colors))
        .width(SWITCH)
        .height(SWITCH)
        .centered()
        .on_press(open);
    let settings = tip(ui, settings, ui.say(Phrase::Settings), Side::Top);
    // When a call begins, they go up into its row, and they come down again when it is over.
    let ears = app.voice.place().is_none().then(|| {
        let ears = ui.row(voice::ears(app).into_iter().flatten());
        let ears = ears.spacing(voice::NEXT);
        Note::hanging(container(ears).center_y(CARD)).into()
    });
    // Their place is there all the time.
    let ears = ears.unwrap_or_else(|| Space::new().into());
    let all = ui.row([card.into(), ears, settings]);
    all.spacing(voice::NEXT)
        .padding(ui.pad(6.0, 14.0, 14.0, 0.0))
        .into()
}

fn everything(app: &App) -> Vec<Row<'_>> {
    let chats = app.conversations();
    let mut rows: Vec<Row<'_>> = Vec::new();
    let is_group = |chat: &&Chat| matches!(chat.info.kind, Kind::Group { .. });
    let (groups, people): (Vec<&Chat>, Vec<&Chat>) = chats.iter().copied().partition(is_group);
    // As long as all of them are the same, nobody has to be told what they are.
    let has_both = !groups.is_empty() && !people.is_empty();
    let parts = [
        (GROUPS, Section::Groups, groups),
        (PEOPLE, Section::People, people),
    ];
    for (key, section, chats) in parts {
        if has_both {
            rows.push((key, part(app, section, &chats)));
        }
        let is_folded = has_both && app.is_folded(section);
        for chat in chats {
            let key = list::key(chat.info.id.as_bytes());
            if app.open == Some(chat.info.id) {
                rows.push((key, head(app, chat, false)));
                if app.shows_details {
                    rows.push((DETAILS, details::view(app, chat)));
                }
            } else if !is_folded {
                rows.push((key, conversation(app, chat)));
            }
        }
    }
    let is_listed = |peer: PeerId| {
        chats
            .iter()
            .any(|chat| matches!(chat.info.kind, Kind::Direct(other) if other == peer))
    };
    let others: Vec<&Person> = app
        .nearby()
        .into_iter()
        .filter(|person| !is_listed(person.id))
        .collect();
    if !others.is_empty() && !chats.is_empty() {
        rows.push((NEARBY, heading(app, Phrase::Nearby)));
    }
    rows.extend(
        others
            .into_iter()
            .map(|person| (list::key(person.id.as_bytes()), nearby(app, person))),
    );
    unfold_bridge(app, &mut rows);
    rows
}

/// Puts the question about two people below the letter of the first one who is in the list, or
/// above everything if neither of them is.
fn unfold_bridge<'a>(app: &'a App, rows: &mut Vec<Row<'a>>) {
    let Some(shown) = app.bridges.shown else {
        return;
    };
    let Some(bubble) = bridge::bubble(app, shown) else {
        return;
    };
    let is_theirs = |key: Key| {
        [shown.between.0, shown.between.1].into_iter().any(|peer| {
            let conversation = ConversationId::direct(app.me, peer);
            key == list::key(peer.as_bytes()) || key == list::key(conversation.as_bytes())
        })
    };
    let place = rows.iter().position(|(key, _)| is_theirs(*key));
    let place = place.map_or(0, |place| place + 1);
    // Everything about an open conversation belongs to its name.
    let place = place + usize::from(rows.get(place).is_some_and(|(key, _)| *key == DETAILS));
    rows.insert(place, (BRIDGE, bubble));
}

/// The name of a part of the list, which can be folded up. Then it says how much is unread.
fn part<'a>(app: &App, section: Section, chats: &[&Chat]) -> Element<'a, Message> {
    let ui = &app.ui;
    let phrase = match section {
        Section::Groups => Phrase::ListGroups,
        Section::People => Phrase::ListPeople,
    };
    let is_folded = app.is_folded(section);
    let arrow = match (is_folded, ui.rtl()) {
        (false, _) => icons::CHEVRON_DOWN,
        (true, false) => icons::CHEVRON_RIGHT,
        (true, true) => icons::CHEVRON_LEFT,
    };
    let label = Line::new(ui.say(phrase)).size(size::SMALL + 0.5);
    let label = ui.row([label.font(MEDIUM).into(), arrow.inherit(14.0).into()]);
    let chats = chats.iter().filter(|chat| chat.is_wanted());
    let unread: u32 = chats.map(|chat| chat.info.unread).sum();
    let unread = (is_folded && unread > 0).then(|| {
        let unread = Line::new(i18n::number(unread.into())).font(NAME);
        unread.color(ui.colors.line).into()
    });
    let content = ui.row([label.spacing(5.0).into(), gap()].into_iter().chain(unread));
    Tile::new(content, Look::ghost(&ui.colors))
        .height(PART)
        .padding(ui.pad(6.0, 20.0, 0.0, 20.0))
        .width(Fill)
        .on_press(Message::FoldUp(section))
        .into()
}

fn heading(app: &App, phrase: Phrase) -> Element<'_, Message> {
    let ui = &app.ui;
    let line = Line::new(ui.say(phrase))
        .size(size::SMALL + 0.5)
        .font(MEDIUM)
        .color(ui.colors.muted);
    container(line.fill(ui.start()))
        .height(PART)
        .align_y(Center)
        .padding(ui.pad(6.0, 20.0, 0.0, 20.0))
        .into()
}

/// The conversation that is open. In a small window it lies above the messages
/// and leads back to the list.
pub(super) fn head<'a>(app: &'a App, chat: &Chat, leads_back: bool) -> Element<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let info = &chat.info;
    let name = app.conversation_name(info);
    // Long names are smaller instead of being cut off early.
    let text_size = match name.chars().count() {
        0..=15 => size::TITLE,
        16..=19 => 20.0,
        _ => size::LOUD,
    };
    let name = Line::new(name).size(text_size).font(LOUD).fill(ui.start());
    let growth = Growth::default();
    let status = match &info.kind {
        Kind::Direct(peer) => super::availability_text(ui, app.people.get(peer)),
        Kind::Group { .. } => {
            let is_around = |peer: &&PeerId| app.availability_of(**peer).is_some();
            let around = info.members.iter().filter(is_around).count();
            format!(
                "{} · {}",
                Counted::Members.say(ui.lang, info.members.len()),
                Counted::Online.say(ui.lang, around)
            )
        }
    };
    let status = Line::new(status).size(size::SMALL).color(colors.muted);
    let unroll = unfolds(app.shows_details);
    let status = ui
        .row([status.into(), unroll.view(15.0, colors.muted).into()])
        .spacing(4.0);
    let who = ui
        .row([
            growth.letter(conversation_letter(app, info, 42.0).width(COLUMN)),
            Column::new()
                .push(growth.name(ui, name))
                .push(status)
                .align_x(ui.start())
                .into(),
        ])
        .spacing(14.0);
    let id = info.id;
    let start = if leads_back { 4.0 } else { 18.0 };
    let row = Tile::new(who, Look::row(colors))
        .padding(ui.pad(0.0, 8.0, 4.0, start))
        .height(HEAD)
        .width(Fill)
        .on_press(Message::Talk(Talk::ToggleDetails))
        .on_menu(move |at| Message::OpenMenu(Menu::Conversation(id), Place::At(at)));
    let talk = voice::start(app, chat);
    let way = match info.kind {
        Kind::Direct(peer) => way(app, peer),
        Kind::Group { .. } => None,
    };
    let row = ui
        .row([row.into()].into_iter().chain(way).chain(talk))
        .padding(ui.pad(0.0, 14.0, 0.0, 0.0));
    if !leads_back {
        return growth.row(Rank::Open, row);
    }
    let icon = if ui.rtl() {
        icons::ARROW_RIGHT
    } else {
        icons::ARROW_LEFT
    };
    let back = icon_button(ui, icon, 40.0).on_press(Message::Leave);
    ui.row([
        tip(ui, back, ui.say(Phrase::Back), Side::Bottom),
        row.into(),
    ])
    .spacing(6.0)
    .padding(ui.pad(0.0, 0.0, 0.0, 14.0))
    .into()
}

fn conversation<'a>(app: &'a App, chat: &Chat) -> Element<'a, Message> {
    let ui = &app.ui;
    let info = &chat.info;
    let is_loud = info.unread > 0 && chat.is_wanted();
    let is_somebody_writing = !chat.writers().is_empty();
    let text = if let Some(progress) = &chat.catching_up {
        let share = progress.done * 100 / progress.total.max(1);
        let share = i18n::isolate(&format!("{share} %"));
        ui.say(Phrase::CatchingUpShort).replace("{a}", &share)
    } else if is_somebody_writing {
        ui.say(Phrase::Writing).to_owned()
    } else {
        summary(app, chat)
    };
    let growth = Growth::default();
    let mut parts = Parts {
        growth: growth.clone(),
        letter: conversation_letter(app, info, letter_size(is_loud)),
        name: app.conversation_name(info),
        text,
        is_live: is_somebody_writing || chat.catching_up.is_some(),
        end: Vec::new(),
    };
    if let Kind::Direct(peer) = info.kind {
        parts.end.extend(way(app, peer));
    }
    let id = info.id;
    let talks = !app.participants(id).is_empty();
    let tile = if is_loud {
        parts.end.extend(talks.then(|| voice::gathering(app, id)));
        loud(app, parts, info.unread)
    } else {
        if talks {
            parts.text = String::new();
            parts.end.push(voice::gathering(app, id));
        } else if info.interest == Interest::Nothing {
            let mark = icons::BELL_OFF.view(15.0, ui.colors.muted);
            parts.end.push(mark.into());
        }
        quiet(app, parts)
    };
    let tile = tile
        .on_press(Message::Open(id))
        .on_menu(move |at| Message::OpenMenu(Menu::Conversation(id), Place::At(at)));
    growth.row(if is_loud { Rank::Loud } else { Rank::Quiet }, tile)
}

const fn letter_size(is_loud: bool) -> f32 {
    if is_loud { 38.0 } else { 24.0 }
}

/// What a row consists of.
struct Parts<'a> {
    /// What becomes of it when somebody opens it.
    growth: Growth,
    letter: Letter,
    name: String,
    text: String,
    /// Whether the text says what is happening right now.
    is_live: bool,
    end: Vec<Element<'a, Message>>,
}

/// Whether the way to somebody leads through somebody else, or that of somebody else to them
/// through the user.
fn way<'a>(app: &App, peer: PeerId) -> Option<Element<'a, Message>> {
    bridge::mark(app, peer).or_else(|| bridge::passed_on(app, peer, Side::Top))
}

/// Something that wants attention.
fn loud<'a>(app: &'a App, parts: Parts<'a>, count: u32) -> Tile<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = Line::new(parts.name)
        .size(size::LOUD)
        .font(LOUD)
        .fill(ui.start());
    let text = Line::new(parts.text)
        .size(size::SMALL + 0.5)
        .color(if parts.is_live {
            colors.line
        } else {
            colors.ink
        })
        .fill(ui.start());
    let count = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let count = Line::new(count).size(29.0).font(DISPLAY).color(colors.line);
    let name = parts.growth.name(ui, name);
    let row = [
        parts.growth.letter(parts.letter.width(COLUMN)),
        Column::new().push(name).push(text).into(),
    ];
    let row = ui.row(row.into_iter().chain(parts.end).chain([count.into()]));
    Tile::new(row.spacing(14.0), Look::row(colors))
        .height(70.0)
        .padding(ui.pad(0.0, 22.0, 0.0, 18.0))
        .width(Fill)
}

/// Something that can wait.
fn quiet<'a>(app: &'a App, parts: Parts<'a>) -> Tile<'a, Message> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let name = container(Line::new(parts.name).font(NAME)).max_width(158.0);
    let text = Line::new(parts.text)
        .size(size::SMALL + 0.5)
        .color(if parts.is_live {
            colors.line
        } else {
            colors.muted
        })
        .fill(ui.start());
    let name = parts.growth.name(ui, name);
    let text = parts.growth.beside(ui, text);
    let texts = ui.row([name, text]).spacing(12.0);
    let letter = parts.growth.letter(parts.letter.width(COLUMN));
    let row = [letter, texts.into()];
    let row = ui.row(row.into_iter().chain(parts.end)).spacing(14.0);
    Tile::new(row, Look::row(colors))
        .height(48.0)
        .padding(ui.pad(0.0, 22.0, 0.0, 18.0))
        .width(Fill)
}

/// The newest message in a few words.
fn summary(app: &App, chat: &Chat) -> String {
    let ui = &app.ui;
    let info = &chat.info;
    let Some(preview) = &info.preview else {
        return match &info.kind {
            Kind::Direct(peer) => {
                let availability = app.availability_of(*peer);
                ui.say(availability_phrase(availability)).to_owned()
            }
            Kind::Group { .. } => Counted::Members.say(ui.lang, info.members.len()),
        };
    };
    if preview.matter.is_some() {
        return ui.say(Phrase::VoteBegan).to_owned();
    }
    let text = gist(ui.lang, &preview.text, &preview.files);
    if preview.author == app.me {
        i18n::attribute(ui.lang, ui.say(Phrase::You), &text)
    } else if app.is_blocked(preview.author) {
        ui.say(Phrase::BlockedMessage).to_owned()
    } else if matches!(info.kind, Kind::Group { .. }) {
        i18n::attribute(ui.lang, &app.name_in(info.id, preview.author), &text)
    } else {
        text
    }
}

/// Somebody without a conversation.
fn nearby<'a>(app: &'a App, person: &Person) -> Element<'a, Message> {
    let ui = &app.ui;
    let is_favorite = person.preferences.favorite;
    let star = is_favorite.then(|| icons::STAR_FILLED.view(15.0, ui.colors.alert).into());
    let parts = Parts {
        growth: Growth::default(),
        letter: standing(app, None, person.id, letter_size(false)),
        name: app.name(person.id),
        text: ui
            .say(availability_phrase(person.availability()))
            .to_owned(),
        is_live: false,
        end: way(app, person.id).into_iter().chain(star).collect(),
    };
    let id = person.id;
    quiet(app, parts)
        .on_press(Message::Meet(id))
        .on_menu(move |at| Message::OpenMenu(Menu::Person(id), Place::At(at)))
        .into()
}

fn results<'a>(app: &'a App, query: &str) -> Vec<Row<'a>> {
    let query = fold(query);
    let matches = |name: &str| fold(name).contains(&query);

    let mut rows: Vec<Row<'a>> = Vec::new();
    let chats = app.conversations();
    let mut listed = Vec::new();
    for chat in chats
        .iter()
        .filter(|chat| matches(&app.conversation_name(&chat.info)))
    {
        if let Kind::Direct(peer) = chat.info.kind {
            listed.push(peer);
        }
        rows.push((list::key(chat.info.id.as_bytes()), conversation(app, chat)));
    }
    let people = app.acquaintances();
    let people = people
        .iter()
        .filter(|p| matches(&p.name()) && !listed.contains(&p.id));
    rows.extend(people.map(|person| (list::key(person.id.as_bytes()), nearby(app, person))));

    let now = app.ui.now();
    let hits: Vec<Row<'a>> = app
        .found
        .iter()
        .filter(|entry| !app.is_blocked(entry.author))
        .filter_map(|entry| Some((chat::key(entry.id), hit(app, entry, &now)?)))
        .collect();
    if !hits.is_empty() {
        rows.push((2, heading(app, Phrase::Messages)));
        rows.extend(hits);
    }
    if rows.is_empty() {
        rows.push((
            3,
            nothing(&app.ui, Phrase::NoResults, Some(Phrase::NobodyFound)),
        ));
    }
    rows
}

/// A message that matches the search.
fn hit<'a>(app: &'a App, entry: &Entry, now: &ZonedDateTime) -> Option<Element<'a, Message>> {
    let ui = &app.ui;
    let colors = &ui.colors;
    let chat = app.chats.get(&entry.conversation)?;
    let Content::Message {
        text, attachments, ..
    } = &entry.content
    else {
        return None;
    };
    // Something may only have been found because of the name of a file.
    let files: Vec<String> = attachments.iter().map(|file| file.name.clone()).collect();
    let text = gist(ui.lang, text, &files);
    let time = i18n::short_time(ui.lang, ui.clock, &i18n::local(entry.time), now);
    let first = ui
        .row([
            Line::new(app.conversation_name(&chat.info))
                .font(NAME)
                .fill(ui.start())
                .into(),
            Line::new(time).size(size::TINY).color(colors.muted).into(),
        ])
        .spacing(8.0);
    let author = if entry.author == app.me {
        ui.say(Phrase::You).to_owned()
    } else {
        app.name_in(entry.conversation, entry.author)
    };
    let second = Line::new(i18n::attribute(ui.lang, &author, &text))
        .size(size::SMALL + 0.5)
        .color(colors.muted)
        .fill(ui.start());
    let row = Tile::new(
        Column::new().push(first).push(second).spacing(1.0),
        Look::row(colors),
    )
    .padding(ui.pad(8.0, 22.0, 8.0, 22.0))
    .width(Fill)
    .on_press(Message::OpenAt(entry.conversation, entry.id, entry.place));
    Some(row.into())
}
