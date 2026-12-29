//! Reads what was said, for whoever wants to have it in a file of their own.

use std::path::PathBuf;

use lanlah_store::{Entry, Holding, Proposal, Store, StoreError, Whereabouts};
use lanlah_wire::file::AttachmentId;
use lanlah_wire::id::{ConversationId, OpId, PeerId};
use lanlah_wire::op::Timestamp;

use crate::Paths;

/// Entries that are read at once.
const PART: usize = 500;

/// Everything that was said, while an engine goes on with it.
#[derive(Debug)]
pub struct Archive {
    store: Store,
}

impl Archive {
    /// Opens what the user with this identity keeps in `paths`.
    ///
    /// # Errors
    ///
    /// Fails when there is nothing, or when it cannot be read.
    pub fn open(paths: &Paths, me: PeerId) -> Result<Self, StoreError> {
        let store = Store::read_only(&paths.history(), me)?;
        Ok(Self { store })
    }

    /// Everything in a conversation, oldest first, some hundred entries at a time.
    pub fn read(
        &self,
        conversation: ConversationId,
    ) -> impl Iterator<Item = Result<Vec<Entry>, StoreError>> {
        let mut after = Some(Timestamp::default());
        std::iter::from_fn(move || {
            let entries = self.store.newer(conversation, after?, PART);
            // Whoever gets an error does not have to ask again.
            let last = entries.as_ref().ok().and_then(|entries| entries.last());
            after = last.map(|entry| entry.place);
            (entries.is_err() || after.is_some()).then_some(entries)
        })
    }

    /// Up to `count` entries of a conversation before a place, or the newest ones, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn before(
        &self,
        conversation: ConversationId,
        place: Option<Timestamp>,
        count: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        self.fresh().timeline(conversation, place, count)
    }

    /// Up to `count` entries behind a place, oldest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn after(
        &self,
        conversation: ConversationId,
        place: Timestamp,
        count: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        self.fresh().newer(conversation, place, count)
    }

    /// A single entry, if it is here.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn entry(&self, id: OpId) -> Result<Option<Entry>, StoreError> {
        self.fresh().entry(id)
    }

    /// Messages that contain every word, newest first.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn search(
        &self,
        words: &str,
        conversation: Option<ConversationId>,
        count: usize,
    ) -> Result<Vec<Entry>, StoreError> {
        self.fresh().search(words, conversation, count)
    }

    /// Everything that a group can still vote on.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn open_proposals(
        &self,
        conversation: ConversationId,
    ) -> Result<Vec<Proposal>, StoreError> {
        self.fresh().open_proposals(conversation)
    }

    /// Where a file is that was sent, if all of it is on this computer, no matter who keeps it.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn path(&self, of: AttachmentId) -> Result<Option<PathBuf>, StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(None);
        };
        let holding = self.store.holding(attached.file.hash)?;
        let path = holding
            .filter(Holding::is_complete)
            .map(|holding| PathBuf::from(holding.path));
        Ok(path.filter(|path| path.exists()))
    }

    /// The engine goes on with what is written down here. What was found out about a group
    /// before may not be true any more.
    fn fresh(&self) -> &Store {
        self.store.forget_groups();
        &self.store
    }

    /// Where LANlah keeps a file that was sent, if all of it is here. Others belong to the
    /// user, wherever they are.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read.
    pub fn find(&self, of: AttachmentId) -> Result<Option<PathBuf>, StoreError> {
        let Some(attached) = self.store.attached(of)? else {
            return Ok(None);
        };
        let holding = self.store.holding(attached.file.hash)?;
        let path = holding
            .filter(|holding| holding.is_complete() && holding.place == Whereabouts::Kept)
            .map(|holding| PathBuf::from(holding.path));
        Ok(path.filter(|path| path.exists()))
    }
}
