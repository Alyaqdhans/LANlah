//! Voices: who takes part where, how loud everybody is, and what the user does
//! about it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Physical};
use iced::window::{self, UserAttention};
use iced::{Event as Input, Task, event, mouse};
use lanlah_engine::settings::Key;
use lanlah_engine::wire::control::Participation;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::{Command, Devices, Event, Level, Reception, Side, Trouble, Voices};

use super::preferences::{Action as Preference, Change};
use super::{App, Message};
use crate::render;
use crate::ui::loudness::Loudness;

/// Something the user does about voices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    /// Takes part in the voice of a conversation, or calls somebody.
    Join(ConversationId),
    /// Answers somebody who calls.
    Answer(PeerId),
    Decline(PeerId),
    Leave,
    /// Switches the microphone off or on.
    Mute,
    /// Stops hearing others, or hears them again.
    Deafen,
    /// Makes somebody louder or quieter, in percent.
    Volume(PeerId, u16),
    /// Does not hear somebody, or hears them again.
    Silence(PeerId, bool),
    /// Lets the user hear themselves, or not any more.
    Try,
    /// Waits for the key that should be held to talk, or not any more.
    Catch,
    /// A key was pressed or released.
    Key(Key, bool),
}

/// Everything about voices.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) voices: Voices,
    /// Since when the user has been where they are now.
    pub(super) since: Option<Instant>,
    pub(crate) ears: Arc<Ears>,
    pub(crate) receptions: HashMap<PeerId, Reception>,
    pub(crate) devices: Option<Devices>,
    pub(crate) troubles: HashMap<Side, Trouble>,
    /// Whether the user hears themselves.
    pub(crate) is_trying: bool,
    /// Whether the next key is the one to talk.
    pub(crate) is_catching: bool,
}

/// How loud everybody is. It changes many times a second, so whoever receives
/// the news of the engine writes it here, and the application is not bothered.
#[derive(Debug, Default)]
pub(crate) struct Ears {
    /// Whatever the microphone picks up.
    pub(crate) microphone: Loudness,
    /// The user while they talk.
    pub(crate) own: Loudness,
    others: Mutex<HashMap<PeerId, Loudness>>,
}

impl Ears {
    /// Somebody else while they talk.
    pub(crate) fn of(&self, peer: PeerId) -> Loudness {
        let mut others = self.others.lock().unwrap_or_else(PoisonError::into_inner);
        others.entry(peer).or_default().clone()
    }

    /// Takes in how loud everybody is. Returns whether this was what the event
    /// is about.
    pub(super) fn hear(&self, event: &Event) -> bool {
        let Event::Levels { own, others } = event else {
            return false;
        };
        let talks = |level: &Level| {
            if level.is_talking {
                level.loudness
            } else {
                0.0
            }
        };
        let mut has_begun = self.microphone.set(own.loudness);
        has_begun |= self.own.set(talks(own));
        for (peer, level) in others {
            has_begun |= self.of(*peer).set(talks(level));
        }
        if has_begun {
            render::redraw();
        }
        true
    }

    /// Nobody is heard any more.
    fn close(&self) {
        self.microphone.set(0.0);
        self.own.set(0.0);
        let others = self.others.lock().unwrap_or_else(PoisonError::into_inner);
        for loudness in others.values() {
            loudness.set(0.0);
        }
    }
}

/// Somebody who takes part in a voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Participant {
    pub(crate) peer: PeerId,
    pub(crate) participation: Participation,
    /// Whether their connection is gone right now.
    pub(crate) is_lost: bool,
}

impl State {
    /// Where the user takes part.
    pub(crate) fn place(&self) -> Option<ConversationId> {
        self.voices.own.map(|own| own.conversation)
    }

    /// Whether the user hears somebody, or would if they said something.
    pub(crate) fn is_with(&self, peer: PeerId) -> bool {
        let is_here =
            |participation: &Participation| self.place() == Some(participation.conversation);
        self.voices
            .others
            .iter()
            .any(|(other, participation, _)| *other == peer && is_here(participation))
    }

    /// How long the user has been there.
    pub(crate) fn duration(&self) -> Duration {
        self.since.map(|since| since.elapsed()).unwrap_or_default()
    }

    /// Whether anything has to be told about keys.
    fn needs_keys(&self, app: &App) -> bool {
        use lanlah_engine::settings::Activation;

        // Elsewhere, the engine asks the system itself.
        let is_deaf_system = cfg!(not(any(windows, target_os = "macos")));
        let talks_by_key = app.settings.voice.activation == Activation::Key;
        self.is_catching || (is_deaf_system && talks_by_key && self.voices.own.is_some())
    }
}

impl App {
    /// Everybody in the voice of a conversation, whoever came first first.
    pub(crate) fn participants(&self, conversation: ConversationId) -> Vec<Participant> {
        let voices = &self.voice.voices;
        let own = voices.own.map(|participation| Participant {
            peer: self.me,
            participation,
            is_lost: false,
        });
        let others = voices
            .others
            .iter()
            .map(|&(peer, participation, is_lost)| Participant {
                peer,
                participation,
                is_lost,
            });
        let mut all: Vec<Participant> = others
            .chain(own)
            .filter(|one| one.participation.conversation == conversation)
            .filter(|one| !self.is_blocked(one.peer))
            .collect();
        all.sort_by_key(|one| (one.participation.since, one.peer));
        all
    }

    /// Listens to keys while somebody wants to know about them.
    pub(super) fn key_subscription(&self) -> iced::Subscription<Message> {
        if self.voice.needs_keys(self) {
            event::listen_with(|input, _, _| {
                let (key, is_down) = key(&input)?;
                Some(Message::Voice(Action::Key(key, is_down)))
            })
        } else {
            iced::Subscription::none()
        }
    }

    pub(super) fn handle_voice(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Join(conversation) => {
                self.menu = None;
                self.send(Command::JoinVoice(conversation));
            }
            Action::Answer(peer) => {
                let conversation = ConversationId::direct(self.me, peer);
                self.send(Command::JoinVoice(conversation));
                return self.handle(Message::Meet(peer));
            }
            Action::Decline(peer) => self.send(Command::Decline(peer)),
            Action::Leave => self.send(Command::LeaveVoice),
            Action::Mute => {
                // Whoever wants to be heard wants to hear as well.
                if self.voice.voices.is_deafened {
                    self.send(Command::Deafen(false));
                    if !self.voice.voices.is_muted {
                        return Task::none();
                    }
                }
                self.send(Command::Mute(!self.voice.voices.is_muted));
            }
            Action::Deafen => self.send(Command::Deafen(!self.voice.voices.is_deafened)),
            Action::Volume(peer, percent) => {
                self.adjust(peer, |preferences| {
                    preferences.volume = f32::from(percent) / 100.0;
                    preferences.muted = false;
                });
            }
            Action::Silence(peer, is_silent) => {
                self.adjust(peer, |preferences| preferences.muted = is_silent);
            }
            Action::Try => {
                self.voice.is_trying = !self.voice.is_trying;
                self.send(Command::TryMicrophone(self.voice.is_trying));
                if self.voice.voices.own.is_none() {
                    self.voice.ears.close();
                }
            }
            Action::Catch => self.voice.is_catching = !self.voice.is_catching,
            Action::Key(key, is_down) if self.voice.is_catching => {
                if is_down {
                    self.voice.is_catching = false;
                    let change = Preference::Change(Change::TalkKey(key));
                    return self.handle(Message::Preferences(change));
                }
            }
            Action::Key(key, is_down) => {
                if key == self.settings.voice.key {
                    self.send(Command::PressToTalk(is_down));
                }
            }
        }
        Task::none()
    }

    /// Changes what is remembered about somebody, without closing the menu.
    pub(super) fn adjust(
        &mut self,
        peer: PeerId,
        change: impl FnOnce(&mut lanlah_engine::PeerPreferences),
    ) {
        if let Some(person) = self.people.get_mut(&peer) {
            change(&mut person.preferences);
            let preferences = person.preferences.clone();
            self.send(Command::SetPreferences(peer, preferences));
        }
    }

    /// Stops everything that only makes sense while the settings are open.
    pub(super) fn end_trial(&mut self) {
        self.voice.is_catching = false;
        if self.voice.is_trying {
            self.voice.is_trying = false;
            self.send(Command::TryMicrophone(false));
        }
    }

    /// News about voices from the engine. Returns `None` for everything else.
    pub(super) fn hear_voice(&mut self, event: Event) -> Result<Task<Message>, Event> {
        let state = &mut self.voice;
        match event {
            Event::Voices(voices) => {
                let is_called = voices
                    .calls
                    .iter()
                    .any(|peer| !state.voices.calls.contains(peer));
                if voices.own.is_none() {
                    state.receptions.clear();
                    state.ears.close();
                }
                let place = state.place();
                let before = std::mem::replace(&mut state.voices, *voices);
                if state.place() != place {
                    state.since = state.place().map(|_| Instant::now());
                }
                self.note_voices(&before);
                if is_called && !self.is_focused {
                    let urgent = Some(UserAttention::Critical);
                    return Ok(window::request_user_attention(self.window, urgent));
                }
            }
            Event::Receptions(receptions) => {
                state.receptions = receptions.into_iter().collect();
            }
            Event::Devices(devices) => state.devices = Some(devices),
            Event::SoundTrouble(side, Some(trouble)) => {
                state.troubles.insert(side, trouble);
            }
            Event::SoundTrouble(side, None) => {
                state.troubles.remove(&side);
            }
            other => return Err(other),
        }
        Ok(Task::none())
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

#[cfg(test)]
mod tests {
    use iced::keyboard::key::Code;

    use super::*;

    #[test]
    fn keys_of_the_window_are_the_keys_of_the_engine() {
        for (code, expected) in [
            (Code::KeyV, Some(Key::KeyV)),
            (Code::Backquote, Some(Key::Backquote)),
            (Code::ControlRight, Some(Key::ControlRight)),
            (Code::NumpadAdd, Some(Key::NumpadAdd)),
            (Code::Digit5, Some(Key::Digit5)),
            (Code::F13, Some(Key::F13)),
            (Code::Escape, None),
            (Code::Enter, None),
        ] {
            assert_eq!(Key::from_name(&format!("{code:?}")), expected, "{code:?}");
        }
        let back = Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Back));
        assert_eq!(key(&back), Some((Key::MouseBack, true)));
        let left = Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        assert_eq!(key(&left), None);
    }
}
