//! What is kept, and what there is to know about it.

use std::time::Duration;

use lanlah_store::{Store, StoreError, Whereabouts};
use lanlah_wire::id::ConversationId;
use tokio::time::Instant;

use super::Actor;
use crate::event::{Insight, Stored};
use crate::{Event, Notice};

/// Operations that are forgotten at once, so that nobody notices.
const PART: usize = 200;
/// Pause between two parts.
const BREATH: Duration = Duration::from_millis(250);
/// How often old messages are looked for.
const TIDY_EVERY: Duration = Duration::from_hours(6);
/// How long after the start that happens for the first time.
pub(super) const TIDY_FIRST: Duration = Duration::from_secs(45);

impl Actor {
    /// Something has changed about what may be kept. Several changes at once are looked at
    /// together.
    pub(super) fn tidy_soon(&mut self) {
        self.tidy = Instant::now() + Duration::from_secs(5);
    }

    /// Forgets a part of what is too old, or gives back the room it took, and plans the next
    /// part.
    pub(super) fn tidy(&mut self) -> Result<(), StoreError> {
        let now = Instant::now();
        // Even if something fails, it must not be tried without end.
        self.tidy = now + TIDY_EVERY;
        self.tidy_files()?;
        self.store.note_clock(self.clocks.note())?;
        let pruned = self.store.prune(self.earliest_now(), PART)?;
        for conversation in pruned.conversations {
            self.show_conversation(conversation)?;
            self.emit(Event::Reload(conversation));
        }
        // Files go together with the last message they belong to.
        self.drop_orphans()?;
        if pruned.is_unfinished || self.store.shrink()? {
            self.tidy = now + BREATH;
        }
        Ok(())
    }

    /// Tells everything there is to know about how a conversation is kept.
    pub(super) fn inspect(&self, conversation: ConversationId) -> Result<(), StoreError> {
        let Some(chain) = self.store.chain(conversation)? else {
            return Ok(());
        };
        self.emit(Event::Insight(Box::new(Insight {
            conversation,
            chain,
            usage: self.store.usage_of(conversation)?,
            keep: self.store.keep(conversation)?,
            own_keep: self.store.own_keep(conversation)?,
            rules: self.store.rules(conversation)?,
            open: self.store.open_proposals(conversation)?,
            decrees: self.store.decrees(conversation)?,
            overruled: self.store.overruled(conversation)?,
            owners_heard: self.store.owners_heard(conversation)?,
        })));
        Ok(())
    }

    /// Tells how much room everything takes.
    pub(super) fn measure(&self) -> Result<(), StoreError> {
        self.emit(Event::Stored(Box::new(Stored {
            size: self.store.size()?,
            kept: self.store.size_of(Whereabouts::Kept)?,
            saved: self.store.size_of(Whereabouts::Saved)?,
            watched: self.size_of_films()?,
            usage: self.store.usage()?,
        })));
        Ok(())
    }

    /// Checks everything in a conversation again. That can take a while, so it happens
    /// elsewhere.
    pub(super) fn audit(&self, conversation: ConversationId) {
        let (path, me, events) = (self.paths.history(), self.me, self.events.clone());
        tokio::task::spawn_blocking(move || {
            let audit = Store::open(&path, me).and_then(|store| store.audit(conversation));
            let event = match audit {
                Ok(audit) => Event::Audited(conversation, audit),
                Err(error) => Event::Notice(Notice::StorageFailed(error.to_string())),
            };
            // The interface may already be gone.
            drop(events.send(event));
        });
    }
}
