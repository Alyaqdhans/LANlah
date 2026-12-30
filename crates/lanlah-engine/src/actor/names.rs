//! Names of people whom somebody only knows through others.
//!
//! In a group, not everybody is connected to everybody else, for instance because they are in
//! different virtual networks. Their messages still arrive, because others hand them on. This does
//! the same with names: everybody signs their own, and whoever meets somebody from the same group
//! compares which names both of them know, and since when.

use std::collections::{BTreeSet, HashMap};

use lanlah_net::Link;
use lanlah_store::{PeerRecord, StoreError};
use lanlah_wire::control::Control;
use lanlah_wire::id::PeerId;
use lanlah_wire::nameplate::{MAX_NAMEPLATES, Nameplate};
use lanlah_wire::op::Timestamp;

use super::{Actor, Session};

/// What is known of the names of others, and of the user.
#[derive(Debug, Default)]
pub(super) struct Names {
    plates: HashMap<PeerId, Nameplate>,
    /// Whether the user has already stood by their name although others have heard a newer one.
    /// Two computers with the same identity would never stop doing that.
    has_insisted: bool,
}

impl Names {
    pub(super) fn remembered(people: &[PeerRecord]) -> Self {
        let plates = people.iter().filter_map(|person| person.nameplate.clone());
        Self {
            plates: plates.map(|plate| (plate.peer, plate)).collect(),
            has_insisted: false,
        }
    }

    /// When somebody has written the name that is known here, or zero.
    fn time(&self, peer: PeerId) -> Timestamp {
        let plate = self.plates.get(&peer);
        plate.map_or_default(|plate| plate.time)
    }
}

impl Session {
    /// Whether they pass names on.
    fn passes_names(&self) -> bool {
        self.version >= Some((1, 0))
    }
}

impl Actor {
    /// Signs the name of the user if it is another one than before. Returns whether it is.
    pub(super) fn sign_name(&mut self) -> Result<bool, StoreError> {
        let profile = self.profile();
        let known = self.names.plates.get(&self.me);
        if profile.name.is_empty() || known.is_some_and(|plate| plate.profile == profile) {
            return Ok(false);
        }
        // Otherwise, others would not believe it, no matter what the clock says.
        let time = self.clock.now().after(self.names.time(self.me));
        let plate = Nameplate::new(&self.identity, profile, time);
        self.store.save_nameplate(&plate)?;
        self.names.plates.insert(self.me, plate);
        Ok(true)
    }

    /// The user has another name.
    pub(super) fn tell_name(&mut self) -> Result<(), StoreError> {
        if self.sign_name()?
            && let Some(own) = self.names.plates.get(&self.me)
        {
            let message = Control::Names(vec![own.clone()]);
            for session in self
                .sessions
                .values()
                .filter(|session| session.passes_names())
            {
                session.link.send(&message);
            }
        }
        Ok(())
    }

    /// Everybody whose name somebody may hear from here, and may tell: both of them, and whoever
    /// is in the same groups.
    fn circle_of(&self, peer: PeerId) -> Result<BTreeSet<PeerId>, StoreError> {
        let companions = self.store.companions(peer)?;
        let companions = companions.into_iter().map(|(one, _)| one);
        Ok(companions.chain([self.me, peer]).collect())
    }

    /// Tells somebody which names are known here, unless they have heard exactly that already.
    pub(super) fn compare_names(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let session = self.sessions.get(&peer);
        if !session.is_some_and(Session::passes_names) {
            return Ok(());
        }
        let circle = self.circle_of(peer)?.into_iter();
        let known: Vec<_> = circle.map(|one| (one, self.names.time(one))).collect();
        if let Some(session) = self.sessions.get_mut(&peer)
            && session.known != known
        {
            for part in known.chunks(MAX_NAMEPLATES) {
                session.link.send(&Control::Known(part.to_vec()));
            }
            session.known = known;
        }
        Ok(())
    }

    /// Somebody says which names they know. They get those that are newer here.
    pub(super) fn hear_known(
        &self,
        link: &Link,
        known: Vec<(PeerId, Timestamp)>,
    ) -> Result<(), StoreError> {
        let circle = self.circle_of(link.peer())?;
        let known = known.into_iter().take(MAX_NAMEPLATES);
        let known = known.filter(|(one, _)| circle.contains(one));
        let newer: Vec<Nameplate> = known
            .filter_map(|(one, time)| {
                let plate = self.names.plates.get(&one);
                plate.filter(|plate| plate.time > time)
            })
            .cloned()
            .collect();
        if !newer.is_empty() {
            link.send(&Control::Names(newer));
        }
        Ok(())
    }

    /// Somebody passes names on.
    pub(super) fn hear_names(
        &mut self,
        link: &Link,
        plates: Vec<Nameplate>,
    ) -> Result<(), StoreError> {
        let from = link.peer();
        let circle = self.circle_of(from)?;
        for plate in plates.into_iter().take(MAX_NAMEPLATES) {
            let peer = plate.peer;
            let is_newer = plate.time > self.names.time(peer);
            if !is_newer || !circle.contains(&peer) || !plate.is_genuine() {
                continue;
            }
            self.store.save_nameplate(&plate)?;
            if peer == self.me {
                // The user had another name on another computer, or before they brought back an
                // older copy of everything. What they are called here holds from now on.
                self.names.plates.insert(peer, plate);
                if !std::mem::replace(&mut self.names.has_insisted, true) {
                    self.tell_name()?;
                }
                continue;
            }
            self.person(peer).profile = plate.profile.clone();
            self.show_person(peer);
            let message = Control::Names(vec![plate.clone()]);
            self.names.plates.insert(peer, plate);
            // Everybody else who is in a group with them. Nobody hears the same twice, because it
            // is not newer any more then.
            for (companion, _) in self.store.companions(peer)? {
                let session = self.sessions.get(&companion);
                let session = session.filter(|session| session.passes_names());
                if let Some(session) = session.filter(|_| companion != from && companion != peer) {
                    session.link.send(&message);
                }
            }
        }
        Ok(())
    }
}
