//! The settings for keys, and everything that keys can do in the window.

use iced::widget::Space;
use lanlah_engine::settings::{Activation, Key};
use lanlah_keys::Reach;

use super::settings::{Sections, change, heading, spaced, texts};
use crate::app::keys::{Act, Action};
use crate::app::preferences::Change;
use crate::app::{App, Message};
use crate::ui::controls::{Side, button, icon_button, tip, word};
use crate::ui::fold::named;
use crate::ui::i18n::{self, Phrase};
use crate::ui::line::Line;
use crate::ui::theme::MEDIUM;
use crate::ui::tile::{Look, Tile};
use crate::ui::toggle::Toggle;
use crate::ui::{Element, Ui, icons};

impl Act {
    /// What it does, in a few words.
    pub(crate) const fn title(&self) -> Phrase {
        match self {
            Self::Talk => Phrase::KeyTalk,
            Self::Mute => Phrase::KeyMute,
            Self::Deafen => Phrase::KeyDeafen,
            Self::Noise => Phrase::KeyNoise,
            Self::Answer => Phrase::KeyAnswer,
            Self::Leave => Phrase::KeyLeave,
            // Those have names of their own.
            Self::Added(_) => Phrase::PagePlugins,
        }
    }

    const fn hint(&self) -> Option<Phrase> {
        match self {
            Self::Leave => Some(Phrase::KeyLeaveHint),
            _ => None,
        }
    }
}

/// The keys for something, which can be pressed to choose others unless the desktop has chosen.
pub(super) fn chooser<'a>(app: &'a App, act: &Act) -> Element<'a, Message> {
    let ui = &app.ui;
    if let Some(known) = &app.keys.known {
        let keys = known.keys.get(act).filter(|keys| !keys.is_empty());
        let color = if keys.is_some() {
            ui.colors.line
        } else {
            ui.colors.muted
        };
        let keys = Line::new(i18n::isolate(keys.map_or("–", String::as_str)));
        return keys.font(MEDIUM).color(color).into();
    }
    let chord = act.chord(&app.settings);
    let label = if app.keys.catching.as_ref() == Some(act) {
        Line::new(ui.say(Phrase::PressAnyKey))
    } else if let Some(chord) = chord {
        Line::new(i18n::isolate(&chord.label()))
    } else {
        Line::new(ui.say(Phrase::ChooseKeys))
    };
    let has_some = chord.is_some() || app.keys.catching.as_ref() == Some(act);
    let look = Look {
        text: Some(if has_some {
            ui.colors.line
        } else {
            ui.colors.muted
        }),
        text_hovered: Some(ui.colors.ink),
        ..Look::default()
    };
    let keys = Tile::new(label.font(MEDIUM), look)
        .height(36.0)
        .centered()
        .on_press(Message::Keys(Action::Catch(act.clone())));
    if chord.is_none() || *act == Act::Talk {
        return keys.into();
    }
    let forget =
        icon_button(ui, icons::X, 32.0).on_press(Message::Keys(Action::Forget(act.clone())));
    let forget = tip(ui, forget, ui.say(Phrase::Remove), Side::Top);
    ui.row([keys.into(), forget]).spacing(6.0).into()
}

fn row<'a>(ui: &Ui, act: &Act, end: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let hint = act.hint().map(|hint| ui.say(hint));
    let texts = texts(ui, ui.say(act.title()), hint);
    named(act, spaced(ui.row([texts, end.into()]).spacing(24.0)))
}

/// What plugins can do with a key. They may suggest one, but the user has to take it.
fn added(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let lang = ui.lang.code();
    let mut rows: Sections<'_> = app
        .plugins
        .keys()
        .map(|(made, key)| {
            let from = app.plugin_name(&made.plugin);
            let act = Act::Added(made);
            let texts = texts(ui, key.label.say(lang), Some(&i18n::embed(&from)));
            let is_free = act.chord(&app.settings).is_none();
            let is_waiting = app.keys.catching.as_ref() == Some(&act);
            let usual = key.usual.filter(|_| is_free && !is_waiting);
            let usual = usual.filter(|_| app.keys.known.is_none());
            let usual = usual.map(|chord| {
                let label = i18n::isolate(&chord.label());
                let label = i18n::tell(ui.lang, Phrase::TakeKey, &label, "");
                let take = Change::Keys(act.clone(), Some(chord));
                word(ui, label, Some(change(take))).into()
            });
            let end = usual.into_iter().chain([chooser(app, &act)]);
            let end = ui.row(end).spacing(20.0);
            named(&act, spaced(ui.row([texts, end.into()]).spacing(24.0)))
        })
        .collect();
    if !rows.is_empty() {
        rows.insert(0, heading(ui, Phrase::PagePlugins, None));
    }
    rows
}

/// What can be done while something else is in front.
fn everywhere(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let talks = app.settings.voice.activation == Activation::Key;
    let acts = Act::ALL.into_iter();
    let acts = acts.filter(|act| *act != Act::Talk || talks);
    match app.keys.reach {
        Reach::Everywhere => {
            let rows = acts.map(|act| row(ui, &act, chooser(app, &act)));
            let hint = heading(ui, Phrase::KeysEverywhere, Some(Phrase::KeysEverywhereHint));
            let rows = std::iter::once(hint).chain(rows);
            rows.chain(added(app)).collect()
        }
        Reach::Asking => {
            let asks = app.settings.keys.asks;
            let hint = heading(ui, Phrase::KeysEverywhere, Some(Phrase::KeysAskingHint));
            let allow = texts(ui, ui.say(Phrase::KeysAsk), None);
            let message = Message::Keys(Action::Ask(!asks));
            let allow = Toggle::new(ui, asks, message).beside(allow);
            let mut sections = vec![hint, named(Phrase::KeysAsk, allow)];
            if let Some(known) = app.keys.known.as_ref().filter(|_| asks) {
                sections.extend(acts.map(|act| row(ui, &act, chooser(app, &act))));
                sections.extend(added(app));
                sections.push(Space::new().height(12.0).into());
                sections.push(if known.can_choose {
                    let choose = Some(Message::Keys(Action::Configure));
                    button(ui, ui.say(Phrase::ChooseKeys), choose).into()
                } else {
                    ui.hint(Phrase::KeysElsewhere).into()
                });
            }
            sections
        }
        Reach::Here => {
            let hint = heading(ui, Phrase::KeysEverywhere, Some(Phrase::KeysHereHint));
            let talk = talks.then(|| row(ui, &Act::Talk, chooser(app, &Act::Talk)));
            std::iter::once(hint).chain(talk).collect()
        }
    }
}

/// Something that always works in the window.
fn fixed<'a>(ui: &Ui, title: Phrase, keys: &[&str]) -> Element<'a, Message> {
    let keys = keys.join("   ");
    let keys = Line::new(i18n::isolate(&keys))
        .font(MEDIUM)
        .color(ui.colors.muted);
    let label = Line::new(ui.say(title)).fill(ui.start());
    let row = ui.row([label.into(), keys.into()]).spacing(24.0);
    named(title, row.height(36.0))
}

pub(super) fn page(app: &App) -> Sections<'_> {
    let ui = &app.ui;
    let control = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let with = |key: &str| format!("{control} + {key}");
    let alt = |key: &str| format!("{} + {key}", Key::AltLeft.label());
    let mut sections = everywhere(app);
    sections.push(heading(
        ui,
        Phrase::KeysInWindow,
        Some(Phrase::KeysInWindowHint),
    ));
    let (tab, back) = ("Tab", format!("{} + Tab", Key::ShiftLeft.label()));
    let menu = format!("{} + F10", Key::ShiftLeft.label());
    let larger = with("Shift + E");
    sections.extend([
        fixed(ui, Phrase::KeyNext, &[tab, &back]),
        fixed(ui, Phrase::KeyAround, &["↑", "↓", "←", "→"]),
        fixed(ui, Phrase::KeyPress, &["Enter"]),
        fixed(ui, Phrase::KeyMenu, &[&menu]),
        fixed(ui, Phrase::KeyBack, &["Esc"]),
        Space::new().height(14.0).into(),
        fixed(ui, Phrase::Search, &[&with("K")]),
        fixed(ui, Phrase::KeyNeighbour, &[&alt("↑"), &alt("↓")]),
        fixed(ui, Phrase::KeyCorrect, &["↑"]),
        fixed(ui, Phrase::MoreRoom, &[&larger]),
        fixed(ui, Phrase::KeySize, &[&with("+"), &with("-"), &with("0")]),
        fixed(ui, Phrase::Settings, &[&with(",")]),
    ]);
    if !cfg!(windows) {
        sections.push(fixed(ui, Phrase::QuitLanlah, &[&with("Q")]));
    }
    sections
}
