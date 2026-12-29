//! What plugins and other programs get to hear.

use std::sync::PoisonError;

use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::ConversationId;
use lanlah_engine::{Command, Content, Draft, Entry, Event, FileState};

use super::lodgers::Life;
use super::worker::Worker;
use crate::guest::Task;
use crate::manifest::Topic;
use crate::mirror;
use crate::types::{Happening, Note};
use crate::visitor::Parcel;

/// What was said longer ago than this has only arrived now, because somebody was away. Plugins
/// find it in the conversation, but do not have to answer it.
const RECENT: u64 = 2 * 60 * 1000;

impl Worker {
    /// Tells everybody who wants to know and may know. If it is about a conversation, they have
    /// to be allowed to read that one.
    pub(super) fn tell(
        &mut self,
        topic: Topic,
        chat: Option<ConversationId>,
        happening: impl Fn() -> Happening,
    ) {
        self.tell_each(topic, chat, |_| Some(happening()));
    }

    fn tell_each(
        &mut self,
        topic: Topic,
        chat: Option<ConversationId>,
        happening: impl Fn(Option<&PluginId>) -> Option<Happening>,
    ) {
        for (id, lodger) in &self.lodgers {
            let Life::Runs { handle, .. } = &lodger.life else {
                continue;
            };
            let grants = &lodger.state.grants;
            let may_know = match chat {
                Some(chat) => grants.has_in(topic.needs(), chat),
                None => grants.has(topic.needs()),
            };
            if lodger.manifest.hears.contains(&topic)
                && may_know
                && let Some(happening) = happening(Some(id))
            {
                handle.give(Task::Hear(Box::new(happening)));
            }
        }
        for caller in self.callers.values_mut() {
            let Some(ear) = caller
                .ear
                .as_ref()
                .filter(|ear| ear.topics.contains(&topic))
            else {
                continue;
            };
            let grants = caller.grants.read().unwrap_or_else(PoisonError::into_inner);
            let may_know = match chat {
                Some(chat) => grants.has_in(topic.needs(), chat),
                None => grants.has(topic.needs()),
            };
            drop(grants);
            if may_know
                && let Some(happening) = happening(None)
                && !ear.tell(&happening)
            {
                tracing::warn!(program = caller.name, "a program does not listen any more");
                caller.ear = None;
            }
        }
    }

    pub(super) fn hear(&mut self, event: &Event) {
        // Whoever was on the way before, and is not any more, has arrived.
        let arrived: Vec<AttachmentId> = match event {
            Event::Files(files) => {
                let mirror = self.shared.look();
                let here = files.iter().filter(|(of, info)| {
                    matches!(info.state, FileState::Here { .. }) && mirror.arriving.contains(of)
                });
                here.map(|(of, _)| *of).collect()
            }
            _ => Vec::new(),
        };
        self.shared.change().hear(event);
        match event {
            Event::Person(person) => {
                let someone = self.shared.look().someone(person.id);
                self.tell_each(Topic::People, None, |_| {
                    someone.clone().map(Happening::Person)
                });
            }
            Event::Conversation(chat) => {
                let now = self.shared.clock.now();
                let chat = self.shared.look().conversation(chat.id, now);
                self.tell_each(Topic::Chats, None, |_| chat.clone().map(Happening::Chat));
            }
            Event::Entries {
                conversation,
                added,
                changed,
            } => {
                let now = self.shared.clock.now().as_millis();
                for entry in added {
                    if now.saturating_sub(entry.time.as_millis()) < RECENT {
                        self.tell_entry(*conversation, entry, Happening::Said);
                    }
                }
                for entry in changed {
                    self.tell_entry(*conversation, entry, Happening::Changed);
                }
            }
            Event::Typing(chat, peer) => {
                let about = (chat.to_string(), peer.to_string());
                self.tell(Topic::Messages, Some(*chat), || {
                    Happening::Writing(about.clone())
                });
            }
            Event::Voices(_) => self.tell(Topic::Voice, None, || Happening::Voice),
            Event::Shows(_) => self.tell(Topic::Shows, None, || Happening::Shows),
            Event::Files(_) => {
                for of in arrived {
                    let about = (of.message.to_string(), of.position);
                    self.tell(Topic::Files, None, || Happening::Arrived(about.clone()));
                }
            }
            Event::Draft(number, draft) => self.post(*number, draft),
            _ => {}
        }
    }

    fn tell_entry(
        &mut self,
        chat: ConversationId,
        entry: &Entry,
        happening: fn(Note) -> Happening,
    ) {
        if self.shared.look().is_blocked(entry.author) {
            return;
        }
        let is_deleted = matches!(entry.content, Content::Deleted);
        self.tell_each(Topic::Messages, Some(chat), |plugin| {
            if is_deleted {
                let about = (chat.to_string(), entry.id.to_string());
                return Some(Happening::Deleted(about));
            }
            mirror::note(entry, plugin).map(happening)
        });
    }

    /// Sends a file of a plugin once it is ready.
    fn post(&self, number: u64, draft: &Draft) {
        if matches!(draft, Draft::Packing(_)) {
            return;
        }
        let parcels = self.shared.parcels.lock();
        let parcel = parcels
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&number);
        let Some(Parcel { chat, text }) = parcel else {
            return;
        };
        match draft {
            Draft::Ready(..) => self.shared.engine.send(Command::Post {
                conversation: chat,
                text,
                reply_to: None,
                files: vec![number],
            }),
            _ => self.shared.engine.send(Command::Detach(number)),
        }
    }
}
