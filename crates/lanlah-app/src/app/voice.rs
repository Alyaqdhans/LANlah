//! Voices: who takes part where, how loud everybody is, and what the user does
//! about it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iced::Task;
use iced::window::{self, UserAttention};
use lanlah_engine::settings::Noise;
use lanlah_engine::wire::control::{Hand, Participation};
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::{
    Command, Devices, Effort, Event, Level, Reception, Serving, Side, Trouble, Voices,
};

use super::{App, Message};
use crate::render;
use crate::ui::loudness::Loudness;

/// Something the user does about voices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    /// Takes part in the voice of a conversation, or calls somebody.
    Join(ConversationId),
    /// Takes part in it to watch what is shown there.
    JoinToWatch(ConversationId),
    /// Answers somebody who calls.
    Answer(PeerId),
    Decline(PeerId),
    Leave,
    /// Switches the microphone off or on.
    Mute,
    /// Stops hearing others, or hears them again.
    Deafen,
    /// Removes the noise around the user, or keeps it again.
    Noise,
    /// Makes somebody louder or quieter, in percent.
    Volume(PeerId, u16),
    /// Does not hear somebody, or hears them again.
    Silence(PeerId, bool),
    /// Lets the user hear themselves, or not any more.
    Try,
}

/// Everything about voices.
#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) voices: Voices,
    /// Whether the others hear something of the user right now.
    pub(super) is_talking: bool,
    /// Since when the user has been where they are now.
    pub(super) since: Option<Instant>,
    /// Who has lost the line, and since when.
    lost: HashMap<PeerId, Instant>,
    pub(crate) ears: Arc<Ears>,
    pub(crate) receptions: HashMap<PeerId, Reception>,
    /// What it takes to remove the noise around the user.
    pub(crate) effort: Option<Effort>,
    /// What it takes to change the own voice, if a plugin does that.
    pub(crate) effect_effort: Option<Effort>,
    /// What everybody in the voice of the user gets to hear from them.
    pub(crate) servings: HashMap<PeerId, Serving>,
    pub(crate) devices: Option<Devices>,
    pub(crate) troubles: HashMap<Side, Trouble>,
    /// Whether the user hears themselves.
    pub(crate) is_trying: bool,
    /// Who raises a hand anywhere, whoever has done so first at the beginning.
    pub(crate) hands: Vec<(PeerId, Hand)>,
}

/// How loud everybody is. It changes many times a second, so whoever receives
/// the news of the engine writes it here, and the application is not bothered.
#[derive(Debug, Default)]
pub(crate) struct Ears {
    /// Whatever the microphone picks up.
    pub(crate) microphone: Loudness,
    /// The user while they talk.
    pub(crate) own: Loudness,
    /// Whether they do.
    is_talking: AtomicBool,
    others: Mutex<HashMap<PeerId, Loudness>>,
    past: Mutex<Past>,
}

/// Who was heard, and whom the application wants to hear of.
#[derive(Debug, Default)]
struct Past {
    /// When somebody was heard last.
    heard: HashMap<PeerId, Instant>,
    /// Whoever takes part, but cannot be seen in a large call.
    hidden: HashSet<PeerId>,
    /// When the application was told last that one of them is heard.
    told: Option<Instant>,
}

/// The shortest time until it is told again. There may be no place for somebody.
const AGAIN: Duration = Duration::from_secs(1);

impl Ears {
    /// Somebody else while they talk.
    pub(crate) fn of(&self, peer: PeerId) -> Loudness {
        let mut others = self.others.lock().unwrap_or_else(PoisonError::into_inner);
        others.entry(peer).or_default().clone()
    }

    /// When everybody was heard last.
    pub(super) fn heard(&self) -> HashMap<PeerId, Instant> {
        let past = self.past.lock().unwrap_or_else(PoisonError::into_inner);
        past.heard.clone()
    }

    /// Tells the application as soon as one of them is heard.
    pub(super) fn listen_for(&self, hidden: HashSet<PeerId>) {
        let mut past = self.past.lock().unwrap_or_else(PoisonError::into_inner);
        past.hidden = hidden;
    }

    /// Takes note of who is heard. Returns whether the application has to know.
    fn note(&self, others: &[(PeerId, Level)]) -> bool {
        let mut past = self.past.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let mut is_news = false;
        for (peer, _) in others.iter().filter(|(_, level)| level.is_talking) {
            past.heard.insert(*peer, now);
            is_news |= past.hidden.contains(peer);
        }
        let is_news = is_news && past.told.is_none_or(|told| now - told >= AGAIN);
        if is_news {
            past.told = Some(now);
        }
        is_news
    }

    /// Takes in how loud everybody is. Returns whether there is nothing else to the event: the
    /// application only hears of it when the user begins or stops talking, and when somebody is
    /// heard who cannot be seen.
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
        let is_news = self.note(others);
        self.is_talking.swap(own.is_talking, Ordering::Relaxed) == own.is_talking && !is_news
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
    pub(super) fn new(ears: Arc<Ears>) -> Self {
        Self {
            ears,
            ..Self::default()
        }
    }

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

    /// How long the call still waits for somebody who has lost the line.
    pub(crate) fn waits_for(&self, peer: PeerId) -> Option<Duration> {
        let since = self.lost.get(&peer)?;
        Some(lanlah_engine::GRACE.saturating_sub(since.elapsed()))
    }

    /// How long the user has been there.
    pub(crate) fn duration(&self) -> Duration {
        self.since.map_or_default(|since| since.elapsed())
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

    pub(super) fn handle_voice(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Join(conversation) => {
                self.menu = None;
                self.send(Command::JoinVoice(conversation));
            }
            Action::JoinToWatch(conversation) => {
                self.menu = None;
                self.join_to_watch(conversation);
            }
            Action::Answer(peer) => {
                let conversation = ConversationId::direct(self.me, peer);
                self.send(Command::JoinVoice(conversation));
                return self.handle(Message::Meet(peer));
            }
            Action::Decline(peer) => self.send(Command::Decline(peer)),
            Action::Leave => self.send(Command::LeaveVoice),
            Action::Noise => self.configure(|settings| {
                let is_kept = settings.voice.noise == Noise::Kept;
                settings.voice.keep_noise(!is_kept);
            }),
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
        self.keys.catching = None;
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
                let gone = voices.others.iter().filter(|(_, _, is_lost)| *is_lost);
                let now = Instant::now();
                let gone = gone.map(|(peer, ..)| (*peer, *state.lost.get(peer).unwrap_or(&now)));
                state.lost = gone.collect();
                let is_called = voices
                    .calls
                    .iter()
                    .any(|peer| !state.voices.calls.contains(peer));
                if voices.own.is_none() {
                    state.receptions.clear();
                    state.servings.clear();
                    state.effort = None;
                    state.ears.close();
                }
                let is_picked = voices.has_word && !state.voices.has_word;
                let place = state.place();
                let before = std::mem::replace(&mut state.voices, *voices);
                if state.place() != place {
                    state.since = state.place().map(|_| Instant::now());
                }
                self.note_voices(&before);
                self.watch_as_promised();
                if (is_called || is_picked) && !self.is_focused {
                    let urgent = Some(UserAttention::Critical);
                    return Ok(window::request_user_attention(self.window, urgent));
                }
            }
            Event::Levels { own, .. } => state.is_talking = own.is_talking,
            Event::Receptions(receptions) => {
                state.receptions = receptions.into_iter().collect();
            }
            Event::Effort(effort) => state.effort = Some(effort),
            Event::EffectEffort(effort) => state.effect_effort = Some(effort),
            Event::Servings(servings) => state.servings = servings.into_iter().collect(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_only_hears_when_somebody_begins_or_stops() {
        let ears = Ears::default();
        let levels = |is_talking| Event::Levels {
            own: Level {
                loudness: 0.5,
                is_talking,
            },
            others: Vec::new(),
        };
        let all =
            [false, true, true, false, false].map(|is_talking| ears.hear(&levels(is_talking)));
        // These are the ones that end there.
        assert_eq!(all, [true, false, true, false, true]);
    }
}
