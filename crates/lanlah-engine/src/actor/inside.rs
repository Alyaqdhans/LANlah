//! A folder that the user looks into: what is in it, and what is here of it.
//!
//! That takes nothing but its listing. If nobody on this computer has asked for that yet, it
//! comes from somebody who has the folder.

use std::sync::Arc;

use lanlah_files::{Bookmark, PartSet, Places};
use lanlah_net::Link;
use lanlah_store::{Holding, StoreError};
use lanlah_wire::file::{AttachmentId, Listing};
use lanlah_wire::id::{BlobHash, PeerId};
use lanlah_wire::op::Media;

use super::Actor;
use crate::Event;
use crate::depot::{Kind, picked};
use crate::event::Inside;

/// The folder that the user looks into.
pub(super) struct Look {
    of: AttachmentId,
    kind: Kind,
    listing: Option<Arc<Listing>>,
    /// How many parts are listed there.
    parts: u64,
    places: Option<Places>,
    /// Those who know what is in it and were not asked yet.
    sources: Vec<(Link, AttachmentId)>,
    /// Whether somebody is about to say what is in it, or this computer is.
    is_asking: bool,
    /// Whether others know that somebody is interested.
    is_announced: bool,
    /// What the interface knows.
    told: Option<Inside>,
}

impl Look {
    pub(super) const fn hash(&self) -> BlobHash {
        self.kind.hash
    }

    fn know(&mut self, listing: Arc<Listing>) {
        self.parts = listing
            .files
            .iter()
            .map(|file| file.parts.len() as u64)
            .sum();
        self.listing = Some(listing);
        self.sources.clear();
    }
}

/// Whether the interface does not have to be told about one after the other.
fn is_same(one: &Inside, other: &Inside) -> bool {
    let root = |inside: &Inside| {
        inside
            .places
            .as_ref()
            .map(|places| places.root().to_owned())
    };
    one.of == other.of
        && one.listing.is_some() == other.listing.is_some()
        && one.is_coming == other.is_coming
        && one.have == other.have
        && one.wanted == other.wanted
        && root(one) == root(other)
}

/// The parts that had arrived when that was written down the last time.
pub(super) fn bookmark(holding: &Holding) -> Option<Bookmark> {
    Bookmark::decode(holding.bookmark.as_deref()?)
}

/// Whether there is anything of it here.
pub(super) fn has_parts(holding: &Holding) -> bool {
    holding.is_complete() || bookmark(holding).is_some_and(|known| known.have().count() > 0)
}

impl Actor {
    /// The user looks into this folder from now on, or into none.
    pub(super) fn look_inside(&mut self, of: Option<AttachmentId>) -> Result<(), StoreError> {
        self.memory.look = None;
        let Some(of) = of else {
            return Ok(());
        };
        let attached = self.store.attached(of)?;
        let folder = attached.filter(|sent| matches!(sent.file.media, Media::Folder { .. }));
        let Some(attached) = folder else {
            return Ok(());
        };
        let hash = attached.file.hash;
        self.memory.look = Some(Look {
            of,
            kind: Kind {
                hash,
                is_folder: true,
                size: attached.file.size,
            },
            listing: None,
            parts: 0,
            places: None,
            sources: Vec::new(),
            is_asking: true,
            is_announced: false,
            told: None,
        });
        self.depot.hurry();
        if self.depot.stock(hash).is_some() {
            return Ok(());
        }
        let is_fine = self.depot.trouble(hash).is_none();
        let holding = self.store.holding(hash)?.filter(|_| is_fine);
        match holding.filter(has_parts) {
            Some(holding) => self.depot.open(holding),
            None => self.look_up_inside(hash),
        }
        Ok(())
    }

    /// Finds out whether it is known here what is in the folder, if that is still missing.
    pub(super) fn look_up_inside(&self, hash: BlobHash) {
        let look = self.memory.look.as_ref();
        if let Some(look) = look.filter(|look| look.hash() == hash && look.listing.is_none()) {
            self.depot.look_up(look.kind);
        }
    }

    /// The folder that the user looks into was opened.
    pub(super) fn note_opened(&mut self, hash: BlobHash) {
        let look = self.memory.look.as_mut();
        if let Some(look) = look.filter(|look| look.hash() == hash) {
            look.is_asking = false;
            self.depot.hurry();
        }
    }

    /// Somebody has said what is in a folder, or does not know.
    pub(super) fn hear_listed(
        &mut self,
        hash: BlobHash,
        listing: Option<Arc<Listing>>,
    ) -> Result<(), StoreError> {
        let look = self.memory.look.as_mut();
        let Some(look) = look.filter(|look| look.hash() == hash) else {
            return Ok(());
        };
        look.is_asking = false;
        self.depot.hurry();
        if let Some(listing) = listing {
            look.know(listing);
            return Ok(());
        }
        if !std::mem::replace(&mut look.is_announced, true) {
            // Whoever has any of it says so.
            let of = look.of;
            self.look_around(&[of], None)?;
        }
        self.ask_inside();
        Ok(())
    }

    /// Somebody has some of a folder, so they know what is in it.
    pub(super) fn note_source(&mut self, hash: BlobHash, link: &Link, of: AttachmentId) {
        let look = self.memory.look.as_mut();
        if let Some(look) = look.filter(|look| look.hash() == hash && look.listing.is_none()) {
            look.sources.push((link.clone(), of));
            self.ask_inside();
        }
    }

    /// Asks the next one who knows what is in the folder.
    fn ask_inside(&mut self) {
        let look = self.memory.look.as_mut();
        let Some(look) = look.filter(|look| !look.is_asking && look.listing.is_none()) else {
            return;
        };
        if let Some((link, of)) = look.sources.pop() {
            look.is_asking = true;
            self.depot.ask_inside(link, of, look.kind);
            self.depot.hurry();
        }
    }

    /// Somebody has connected who may know what is in the folder.
    pub(super) fn ask_newcomer(&self, peer: PeerId) -> Result<(), StoreError> {
        let look = self.memory.look.as_ref();
        let look = look.filter(|look| look.is_announced && look.listing.is_none());
        look.map_or(Ok(()), |look| self.look_around(&[look.of], Some(peer)))
    }

    /// Tells what is in the folder and what is here of it, if there is anything new.
    pub(super) fn show_inside(&mut self) -> Result<(), StoreError> {
        let Some(look) = &mut self.memory.look else {
            return Ok(());
        };
        let hash = look.hash();
        let stock = self.depot.stock(hash);
        if let Some(stock) = &stock {
            if look.listing.is_none() {
                look.know(Arc::clone(stock.listing()));
            }
            look.places = Some(stock.places());
        }
        let files = look
            .listing
            .as_ref()
            .map_or(0, |listing| listing.files.len()) as u64;
        let nothing = PartSet::none(look.parts);
        let (have, wanted) = if let Some(holding) = self.store.holding(hash)? {
            let have = match (&stock, bookmark(&holding)) {
                _ if holding.is_complete() => PartSet::all(look.parts),
                (Some(stock), _) => stock.have(),
                (None, Some(known)) if known.have().size() == look.parts => known.have().clone(),
                _ => nothing,
            };
            (
                have,
                picked(&holding).unwrap_or_else(|| PartSet::all(files)),
            )
        } else {
            look.places = None;
            (nothing, PartSet::none(files))
        };
        let inside = Inside {
            of: look.of,
            listing: look.listing.clone(),
            is_coming: look.is_asking && look.listing.is_none(),
            places: look.places.clone(),
            have,
            wanted,
        };
        if look
            .told
            .as_ref()
            .is_some_and(|told| is_same(told, &inside))
        {
            return Ok(());
        }
        look.told = Some(inside.clone());
        self.emit(Event::Inside(Box::new(inside)));
        Ok(())
    }
}
