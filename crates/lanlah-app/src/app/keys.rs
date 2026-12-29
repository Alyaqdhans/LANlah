//! Keys that work while something else is in front, and how they are chosen.

use std::collections::HashMap;

use iced::keyboard::{self, key::Physical};
use iced::{Event as Input, Subscription, Task, event, mouse};
use lanlah_engine::Command;
use lanlah_engine::settings::{Activation, Chord, Key, Made, Modifiers, Settings};
use lanlah_keys::{Reach, Watch};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::desktop::Choice;
use super::preferences::{Action as Preference, Change};
use super::{App, Message, Tone, voice};
use crate::ui::i18n::Phrase;

/// What a key can do.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Act {
    /// Others hear the user while it is held.
    Talk,
    Mute,
    Deafen,
    /// Removes the noise around the user, or keeps it again.
    Noise,
    /// Answers whoever is calling.
    Answer,
    /// Declines a call, or leaves the voice.
    Leave,
    /// Something of a plugin.
    Added(Made),
}

impl Act {
    pub(crate) const ALL: [Self; 6] = [
        Self::Talk,
        Self::Mute,
        Self::Deafen,
        Self::Noise,
        Self::Answer,
        Self::Leave,
    ];

    /// The keys that the user has chosen for it.
    pub(crate) fn chord(&self, settings: &Settings) -> Option<Chord> {
        match self {
            Self::Talk => Some(settings.voice.key),
            Self::Mute => settings.keys.mute,
            Self::Deafen => settings.keys.deafen,
            Self::Noise => settings.keys.noise,
            Self::Answer => settings.keys.answer,
            Self::Leave => settings.keys.leave,
            Self::Added(made) => settings.keys.added.get(&made.to_string()).copied(),
        }
    }

    /// Changes them. Whatever they did before loses them. There is always a key to talk.
    pub(crate) fn choose(&self, settings: &mut Settings, chord: Option<Chord>) {
        let keys = &mut settings.keys;
        let places = [
            (Self::Mute, &mut keys.mute),
            (Self::Deafen, &mut keys.deafen),
            (Self::Noise, &mut keys.noise),
            (Self::Answer, &mut keys.answer),
            (Self::Leave, &mut keys.leave),
        ];
        for (act, place) in places {
            if act == *self {
                *place = chord;
            } else if *place == chord {
                *place = None;
            }
        }
        keys.added.retain(|_, other| Some(*other) != chord);
        match self {
            Self::Talk => settings.voice.key = chord.unwrap_or_default(),
            Self::Added(made) => {
                let made = made.to_string();
                match chord {
                    Some(chord) => drop(keys.added.insert(made, chord)),
                    None => drop(keys.added.remove(&made)),
                }
            }
            _ => {}
        }
    }

    /// The name by which a desktop knows it.
    #[cfg(target_os = "linux")]
    fn name(&self) -> String {
        let name = match self {
            Self::Talk => "talk",
            Self::Mute => "mute",
            Self::Deafen => "deafen",
            Self::Noise => "noise",
            Self::Answer => "answer",
            Self::Leave => "leave",
            Self::Added(made) => return made.to_string(),
        };
        name.to_owned()
    }
}

/// Something about keys.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Waits for the keys that should do something, or not any more.
    Catch(Act),
    /// These were pressed meanwhile.
    Caught(Chord),
    /// Nothing does it any more.
    Forget(Act),
    /// Somebody holds the keys for something, or does not any more.
    Held(Act, bool),
    /// Asks the desktop to listen to keys, or not any more.
    Ask(bool),
    /// Shows the dialog of the desktop.
    Configure,
    /// The desktop listens to these keys.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "no desktop asks")
    )]
    Known(Known),
    /// The user does not want that after all.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "no desktop asks")
    )]
    Declined,
    /// The desktop has no such thing.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "no desktop asks")
    )]
    Missing,
}

/// The keys that a desktop listens to.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    /// In its own words.
    pub(crate) keys: HashMap<Act, String>,
    /// Whether it has a dialog in which others are chosen.
    pub(crate) can_choose: bool,
}

/// Everything about keys.
pub(crate) struct State {
    /// What the next keys are for.
    pub(crate) catching: Option<Act>,
    /// From where they can be heard.
    pub(crate) reach: Reach,
    /// The keys that the desktop listens to.
    pub(crate) known: Option<Known>,
    watch: Option<Watch>,
    /// What is being watched.
    watched: Vec<(Act, Chord)>,
    #[cfg(target_os = "linux")]
    portal: Option<lanlah_keys::Portal>,
    /// What the desktop was asked to listen to.
    #[cfg(target_os = "linux")]
    asked: Vec<String>,
    news: UnboundedSender<Action>,
}

impl State {
    /// Also returns what happens to keys.
    pub(super) fn new() -> (Self, UnboundedReceiver<Action>) {
        let (news, list) = mpsc::unbounded_channel();
        let this = Self {
            catching: None,
            reach: lanlah_keys::reach(),
            known: None,
            watch: None,
            watched: Vec::new(),
            #[cfg(target_os = "linux")]
            portal: None,
            #[cfg(target_os = "linux")]
            asked: Vec::new(),
            news,
        };
        (this, list)
    }
}

impl App {
    /// What keys can do at the moment, except for the one to talk, which is looked at where
    /// voices are worked on.
    fn wanted_keys(&self) -> Vec<(Act, Chord)> {
        let voices = &self.voice.voices;
        let acts = Act::ALL.into_iter().filter(|act| match act {
            Act::Talk => false,
            Act::Mute | Act::Deafen | Act::Noise => voices.own.is_some(),
            Act::Answer => !voices.calls.is_empty(),
            Act::Leave => voices.own.is_some() || !voices.calls.is_empty(),
            Act::Added(_) => true,
        });
        let added = self.plugins.keys().map(|(made, _)| Act::Added(made));
        let chords = acts.chain(added).filter_map(|act| {
            let chord = act.chord(&self.settings)?;
            Some((act, chord))
        });
        chords.collect()
    }

    /// Looks at exactly those keys that can do something now.
    pub(super) fn follow_keys(&mut self) {
        #[cfg(target_os = "linux")]
        self.follow_portal();
        // Whoever chooses a key does not want to use it.
        let is_busy = self.keys.catching.is_some() || self.engine.is_none();
        // Tests must not care about what somebody types elsewhere.
        let is_deaf = self.keys.reach != Reach::Everywhere || cfg!(feature = "remote");
        let wanted = if is_busy || is_deaf {
            Vec::new()
        } else {
            self.wanted_keys()
        };
        if wanted == self.keys.watched {
            return;
        }
        self.keys.watch = None;
        if !wanted.is_empty() {
            let news = self.keys.news.clone();
            let acts: Vec<Act> = wanted.iter().map(|(act, _)| act.clone()).collect();
            let chords = wanted.iter().map(|(_, chord)| *chord).collect();
            let watch = Watch::new(chords, move |index, is_held| {
                // Nobody listens any more while quitting.
                drop(news.send(Action::Held(acts[index].clone(), is_held)));
            });
            let watch = watch.map_err(|error| tracing::warn!(%error, "nobody looks at keys"));
            self.keys.watch = watch.ok();
        }
        self.keys.watched = wanted;
    }

    /// Asks the desktop to listen to keys, if the user wants that.
    #[cfg(target_os = "linux")]
    fn follow_portal(&mut self) {
        use lanlah_keys::{News, Portal, Wish};

        let asks = self.settings.keys.asks
            && self.keys.reach == Reach::Asking
            && self.engine.is_some()
            && !cfg!(feature = "remote");
        if !asks {
            self.keys.portal = None;
            return;
        }
        let own = Act::ALL.map(|act| (self.ui.say(act.title()).to_owned(), act));
        let added = self.plugins.keys().map(|(made, key)| {
            let label = key.label.say(self.ui.lang.code()).to_owned();
            (label, Act::Added(made))
        });
        let acts: Vec<(String, Act)> = own.into_iter().chain(added).collect();
        let ids: Vec<String> = acts.iter().map(|(_, act)| act.name()).collect();
        if self.keys.portal.is_some() && self.keys.asked == ids {
            return;
        }
        // A desktop only takes all of them at once.
        self.keys.portal = None;
        self.keys.asked.clone_from(&ids);
        let wishes = acts.iter().map(|(text, act)| Wish {
            id: act.name(),
            text: text.clone(),
            chord: act.chord(&self.settings),
        });
        let wishes = wishes.collect();
        let act = move |id: &str| {
            let place = ids.iter().position(|known| known == id)?;
            Some(acts[place].1.clone())
        };
        let news = self.keys.news.clone();
        let portal = Portal::open(wishes, move |heard| {
            let action = match heard {
                News::Known { keys, can_choose } => {
                    let keys = keys.into_iter();
                    let keys = keys.filter_map(|(id, keys)| Some((act(&id)?, keys)));
                    let keys = keys.collect();
                    Some(Action::Known(Known { keys, can_choose }))
                }
                News::Pressed(id) => act(&id).map(|act| Action::Held(act, true)),
                News::Released(id) => act(&id).map(|act| Action::Held(act, false)),
                News::Declined => Some(Action::Declined),
                News::Missing => Some(Action::Missing),
            };
            if let Some(action) = action {
                // Nobody listens any more while quitting.
                drop(news.send(action));
            }
        });
        self.keys.portal = portal.ok();
    }

    pub(super) fn handle_keys(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Catch(act) => {
                let is_same = self.keys.catching.as_ref() == Some(&act);
                self.keys.catching = (!is_same).then_some(act);
            }
            Action::Caught(chord) => {
                let Some(act) = self.keys.catching.clone() else {
                    return Task::none();
                };
                let voice = &self.settings.voice;
                let talks = voice.activation == Activation::Key && voice.key == chord;
                if talks && act != Act::Talk {
                    // Still waits for others.
                    return self.toast(Tone::Bad, self.ui.say(Phrase::KeysTaken));
                }
                self.keys.catching = None;
                let change = Preference::Change(Change::Keys(act, Some(chord)));
                return self.handle_preferences(change);
            }
            Action::Forget(act) => {
                self.keys.catching = None;
                let change = Preference::Change(Change::Keys(act, None));
                return self.handle_preferences(change);
            }
            Action::Held(Act::Talk, is_held) => self.send(Command::PressToTalk(is_held)),
            // Everything else happens as soon as the key is down.
            Action::Held(_, false) => {}
            Action::Held(act, true) => {
                let is_called = !self.voice.voices.calls.is_empty();
                let choice = match act {
                    Act::Talk => return Task::none(),
                    Act::Added(made) => return self.press_key(made),
                    Act::Noise => return self.handle_voice(voice::Action::Noise),
                    Act::Mute => Choice::Mute,
                    Act::Deafen => Choice::Deafen,
                    Act::Answer => Choice::Answer,
                    Act::Leave if is_called => Choice::Decline,
                    Act::Leave => Choice::LeaveVoice,
                };
                return self.choose_outside(choice, None);
            }
            Action::Ask(asks) => {
                self.keys.known = None;
                self.configure(|settings| settings.keys.asks = asks);
            }
            Action::Configure =>
            {
                #[cfg(target_os = "linux")]
                if let Some(portal) = &self.keys.portal {
                    portal.choose();
                }
            }
            Action::Known(known) => {
                self.keys.known = Some(known);
                // Nobody says it any more if others were held before.
                self.send(Command::PressToTalk(false));
            }
            Action::Declined => return self.handle_keys(Action::Ask(false)),
            Action::Missing => {
                self.keys.known = None;
                self.keys.reach = Reach::Here;
            }
        }
        Task::none()
    }

    /// Listens to keys in the window while somebody wants to know about them.
    pub(super) fn key_subscription(&self) -> Subscription<Message> {
        if self.keys.catching.is_some() {
            return event::listen_with(|input, _, _| {
                let chord = catch(&input)?;
                Some(Message::Keys(Action::Caught(chord)))
            });
        }
        // Where nobody else can say it, the window has to do.
        let is_deaf = self.keys.reach != Reach::Everywhere && self.keys.known.is_none();
        let talks_by_key = self.settings.voice.activation == Activation::Key;
        if is_deaf && talks_by_key && self.voice.voices.own.is_some() {
            return event::listen_with(|input, _, _| {
                let (key, is_down) = key(&input)?;
                Some(Message::TalkKey(key, is_down))
            });
        }
        Subscription::none()
    }
}

/// The key behind an event, and whether it went down.
fn key(input: &Input) -> Option<(Key, bool)> {
    let named = |key: &Physical| match key {
        Physical::Code(code) => Key::from_name(&format!("{code:?}")),
        Physical::Unidentified(_) => None,
    };
    let button = |button: &mouse::Button| match button {
        mouse::Button::Middle => Some(Key::MouseMiddle),
        mouse::Button::Back => Some(Key::MouseBack),
        mouse::Button::Forward => Some(Key::MouseForward),
        _ => None,
    };
    match input {
        Input::Keyboard(keyboard::Event::KeyPressed { physical_key, .. }) => {
            Some((named(physical_key)?, true))
        }
        Input::Keyboard(keyboard::Event::KeyReleased { physical_key, .. }) => {
            Some((named(physical_key)?, false))
        }
        Input::Mouse(mouse::Event::ButtonPressed(pressed)) => Some((button(pressed)?, true)),
        Input::Mouse(mouse::Event::ButtonReleased(released)) => Some((button(released)?, false)),
        _ => None,
    }
}

/// The keys that somebody has chosen, as soon as that is clear. One that changes others only
/// counts by itself if it is let go before anything else was pressed.
pub(crate) fn catch(input: &Input) -> Option<Chord> {
    use std::cell::Cell;

    thread_local! {
        /// The key that was pressed last, as long as it could be meant.
        static ALONE: Cell<Option<Key>> = const { Cell::new(None) };
        static HELD: Cell<Modifiers> = const { Cell::new(Modifiers::NONE) };
    }
    if let Input::Keyboard(
        keyboard::Event::KeyPressed { modifiers, .. }
        | keyboard::Event::ModifiersChanged(modifiers),
    ) = input
    {
        let pairs = [
            (modifiers.control(), Modifiers::CONTROL),
            (modifiers.alt(), Modifiers::ALT),
            (modifiers.shift(), Modifiers::SHIFT),
            (modifiers.logo(), Modifiers::SYSTEM),
        ];
        let held = pairs.into_iter().filter(|(is_held, _)| *is_held);
        let held = held.fold(Modifiers::NONE, |all, (_, one)| all.with(one));
        HELD.set(held);
    }
    let (key, is_down) = key(input)?;
    if key.modifier().is_some() {
        if is_down {
            ALONE.set(Some(key));
            return None;
        }
        return (ALONE.take() == Some(key)).then(|| key.into());
    }
    ALONE.set(None);
    let modifiers = HELD.get();
    is_down.then_some(Chord { modifiers, key })
}

#[cfg(test)]
mod tests {
    use iced::keyboard::key::{Code, NativeCode};
    use iced::keyboard::{Location, Modifiers as Held};

    use super::*;

    fn press(code: Code, modifiers: Held) -> Input {
        Input::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Unidentified,
            modified_key: keyboard::Key::Unidentified,
            physical_key: Physical::Code(code),
            location: Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    }

    fn release(code: Code) -> Input {
        Input::Keyboard(keyboard::Event::KeyReleased {
            key: keyboard::Key::Unidentified,
            modified_key: keyboard::Key::Unidentified,
            physical_key: Physical::Code(code),
            location: Location::Standard,
            modifiers: Held::empty(),
        })
    }

    #[test]
    fn keys_are_caught_as_soon_as_it_is_clear() {
        let chord = |text: &str| text.parse::<Chord>().ok();
        assert_eq!(catch(&press(Code::F8, Held::empty())), chord("F8"));
        // Ctrl could be the beginning of something.
        assert_eq!(catch(&press(Code::ControlLeft, Held::CTRL)), None);
        assert_eq!(catch(&press(Code::KeyM, Held::CTRL)), chord("Control+KeyM"));
        assert_eq!(catch(&release(Code::KeyM)), None);
        assert_eq!(catch(&release(Code::ControlLeft)), None);
        // But here it was all.
        assert_eq!(catch(&press(Code::ControlRight, Held::CTRL)), None);
        assert_eq!(catch(&release(Code::ControlRight)), chord("ControlRight"));
        let nothing = Input::Keyboard(keyboard::Event::ModifiersChanged(Held::SHIFT));
        assert_eq!(catch(&nothing), None);
        let button = mouse::Event::ButtonPressed(mouse::Button::Back);
        assert_eq!(catch(&Input::Mouse(button)), chord("Shift+MouseBack"));
    }

    #[test]
    fn the_same_keys_do_one_thing_only() {
        let (one, other) = (Chord::from(Key::F8), Chord::from(Key::F9));
        let mut settings = Settings::default();
        Act::Mute.choose(&mut settings, Some(one));
        Act::Answer.choose(&mut settings, Some(other));
        Act::Deafen.choose(&mut settings, Some(one));
        assert_eq!(Act::Mute.chord(&settings), None);
        assert_eq!(Act::Deafen.chord(&settings), Some(one));
        assert_eq!(Act::Answer.chord(&settings), Some(other));
        Act::Talk.choose(&mut settings, Some(other));
        assert_eq!(Act::Talk.chord(&settings), Some(other));
        assert_eq!(Act::Answer.chord(&settings), None);
        // The same goes for plugins.
        let author = lanlah_engine::wire::id::PeerId::from_bytes([1; 32]);
        let plugin = lanlah_engine::wire::card::PluginId {
            author,
            name: "dice".to_owned(),
        };
        let name = "roll".to_owned();
        let roll = Act::Added(Made { plugin, name });
        roll.choose(&mut settings, Some(one));
        assert_eq!(Act::Deafen.chord(&settings), None);
        Act::Deafen.choose(&mut settings, Some(one));
        assert_eq!(roll.chord(&settings), None);
        // Nothing else loses anything when something has none any more.
        Act::Deafen.choose(&mut settings, None);
        Act::Talk.choose(&mut settings, None);
        assert_eq!(Act::Talk.chord(&settings), Some(Chord::default()));
    }

    #[test]
    fn unknown_keys_are_nothing() {
        let unknown = Input::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Unidentified,
            modified_key: keyboard::Key::Unidentified,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers: Held::empty(),
            text: None,
            repeat: false,
        });
        assert_eq!(key(&unknown), None);
        // Escape ends the choice.
        assert_eq!(catch(&press(Code::Escape, Held::empty())), None);
    }
}
