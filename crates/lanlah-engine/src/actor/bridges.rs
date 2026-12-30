//! Ways between people who are in different networks, through somebody who is in both.
//!
//! Whoever is connected to two people from the same group introduces them to each other. If they are
//! not in the same network, that does not help. So whoever is in the middle offers to hand
//! everything on between them, and the one with the lower identity looks at all offers and wants
//! one of them. Nothing is handed on before the user in the middle has agreed: they are asked about
//! both by name, unless they have decided about that before. The network does the rest, see
//! [`Mesh::bridge`](lanlah_net::Mesh::bridge) and [`Mesh::detour`](lanlah_net::Mesh::detour).
//!
//! A direct way is always better. Even so, whoever could help is remembered next to it, and asked
//! as soon as it breaks.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use lanlah_net::{Farewell, Link, Record};
use lanlah_store::StoreError;
use lanlah_wire::control::{Bridge as Word, Control};
use lanlah_wire::id::PeerId;
use tokio::time::Instant;

use super::{Actor, Session};
use crate::event::{Bridge, Event};
use crate::settings::Bridging;

/// How long two people have to find each other after somebody has offered to help or the direct way
/// is broken, and after they were introduced to each other. In that case, it nearly always works.
const HEAD_START: Duration = Duration::from_secs(3);
const INTRODUCED: Duration = Duration::from_secs(15);
/// When somebody does not answer for so long, the next one is asked as well.
const PATIENCE: Duration = Duration::from_secs(60);
/// How many of those who could help are remembered next to a direct way.
const SPARE: usize = 4;

/// Two people, the one with the lower identity first.
pub(super) type Pair = (PeerId, PeerId);

fn pair(a: PeerId, b: PeerId) -> Pair {
    (a.min(b), a.max(b))
}

/// What there is between two others who are both connected to the user.
#[derive(Debug)]
enum State {
    /// They would like to reach each other, and the user has not decided about that yet.
    Asked,
    /// Everything between them is handed on.
    Open(Arc<Record>),
}

/// Somebody through whom the user could reach somebody else.
#[derive(Debug)]
struct Offer {
    through: PeerId,
    is_agreed: bool,
    /// When it can be taken. Nothing as long as there is a direct way, or it is not known that both
    /// are in the same group.
    from: Option<Instant>,
    /// When they were asked for it.
    asked: Option<Instant>,
    is_open: bool,
}

/// All ways that lead through somebody.
#[derive(Debug, Default)]
pub(super) struct Bridges {
    /// Those that lead through this computer.
    pairs: BTreeMap<Pair, State>,
    /// What the user has decided for as long as LANlah runs.
    for_now: HashMap<Pair, bool>,
    /// Who could lead the user to whom.
    offers: HashMap<PeerId, Vec<Offer>>,
}

/// When the next offer should be taken, if any.
fn due(offers: &[Offer]) -> Option<Instant> {
    if offers.iter().any(|offer| offer.is_open) {
        return None;
    }
    let first = offers.iter().filter(|offer| offer.asked.is_none());
    let first = first.filter_map(|offer| offer.from).min()?;
    let asked = offers.iter().filter_map(|offer| offer.asked).max();
    Some(asked.map_or(first, |asked| first.max(asked + PATIENCE)))
}

impl Bridges {
    /// When there is something to do next.
    pub(super) fn wake(&self) -> Option<Instant> {
        self.offers.values().filter_map(|offers| due(offers)).min()
    }
}

impl Session {
    /// Whether they can hand something on, or be reached through somebody else.
    pub(super) fn knows_bridges(&self) -> bool {
        self.version >= Some((1, 0))
    }

    /// Whether nobody else is in between.
    fn is_direct(&self) -> bool {
        self.link.through().is_none()
    }
}

impl Actor {
    /// Somebody who could help, or be helped.
    fn neighbour(&self, peer: PeerId) -> Option<&Session> {
        let session = self.sessions.get(&peer)?;
        (session.is_direct() && session.knows_bridges() && !self.blocks(peer)).then_some(session)
    }

    fn blocks(&self, peer: PeerId) -> bool {
        let person = self.people.get(&peer);
        person.is_some_and(|person| person.preferences.blocked)
    }

    /// Whether two people are in the same group.
    fn are_companions(&self, a: PeerId, b: PeerId) -> Result<bool, StoreError> {
        let companions = self.store.companions(a)?;
        Ok(companions
            .into_iter()
            .any(|(one, is_there)| is_there && one == b))
    }

    /// Whether the user cannot reach somebody, and has nothing against it.
    fn is_apart_from(&self, peer: PeerId) -> bool {
        let is_there = self.sessions.get(&peer).is_some_and(Session::is_direct);
        peer != self.me && !is_there && !self.blocks(peer)
    }

    /// What the user has decided about two people, if anything.
    fn consent(&self, (a, b): Pair) -> Option<bool> {
        let network = &self.settings.network;
        match network.bridging {
            Bridging::Never => return Some(false),
            Bridging::Ask | Bridging::Always => {}
        }
        let decided = self.bridges.for_now.get(&(a, b)).copied();
        let decided = decided.or_else(|| network.bridge(a, b));
        decided.or((network.bridging == Bridging::Always).then_some(true))
    }

    // --- In the middle --------------------------------------------------------

    /// Somebody new is connected. They and everybody else whom they have not been introduced to
    /// may miss each other.
    pub(super) fn offer_bridges(&self, newcomer: PeerId) -> Result<(), StoreError> {
        let Some(session) = self.neighbour(newcomer) else {
            return Ok(());
        };
        for (companion, is_there) in self.store.companions(newcomer)? {
            let other = self
                .neighbour(companion)
                .filter(|_| is_there && companion != newcomer);
            let Some(other) = other else {
                continue;
            };
            let pair = pair(newcomer, companion);
            let consent = self.consent(pair);
            if consent == Some(false) || session.is_introduced_to(other) {
                continue;
            }
            let is_agreed = consent == Some(true);
            let first = if pair.0 == newcomer { session } else { other };
            let word = Word::Possible { is_agreed };
            first.link.send(&Control::Bridge(pair.1, word));
        }
        Ok(())
    }

    /// Tells both of a pair the same.
    fn tell_pair(&self, (a, b): Pair, word: Word) {
        for (one, other) in [(a, b), (b, a)] {
            if let Some(session) = self.sessions.get(&one) {
                session.link.send(&Control::Bridge(other, word));
            }
        }
    }

    fn open_bridge(&mut self, pair: Pair) {
        let record = self.mesh.bridge(pair.0, pair.1);
        self.bridges.pairs.insert(pair, State::Open(record));
        self.tell_pair(pair, Word::Open);
    }

    /// Ends what there is between two people, or does not let it begin.
    fn close_bridge(&mut self, pair: Pair) {
        if self.bridges.pairs.remove(&pair).is_some() {
            self.mesh.unbridge(pair.0, pair.1);
            self.tell_pair(pair, Word::Closed);
        }
    }

    /// Somebody asks for a way to somebody else.
    fn hear_wanted(&mut self, from: PeerId, to: PeerId) -> Result<(), StoreError> {
        let pair = pair(from, to);
        let is_possible = self.neighbour(from).is_some()
            && self.neighbour(to).is_some()
            && self.are_companions(from, to)?;
        match self.consent(pair).filter(|_| is_possible) {
            Some(true) => self.open_bridge(pair),
            None if is_possible => {
                self.bridges.pairs.entry(pair).or_insert(State::Asked);
            }
            Some(false) | None => {
                if let Some(session) = self.sessions.get(&from) {
                    session.link.send(&Control::Bridge(to, Word::Closed));
                }
            }
        }
        Ok(())
    }

    /// Looks at everything again after the user has decided something, or somebody has gone.
    pub(super) fn review_bridges(&mut self) {
        let pairs: Vec<Pair> = self.bridges.pairs.keys().copied().collect();
        for pair in pairs {
            let is_there = self.neighbour(pair.0).is_some() && self.neighbour(pair.1).is_some();
            let is_asked = matches!(self.bridges.pairs.get(&pair), Some(State::Asked));
            match self.consent(pair) {
                Some(true) if is_there && is_asked => self.open_bridge(pair),
                Some(true) | None if is_there => {}
                _ => self.close_bridge(pair),
            }
        }
        self.show_bridges();
    }

    /// The user lets two people reach each other for as long as LANlah runs, or does not.
    pub(super) fn decide_for_now(&mut self, a: PeerId, b: PeerId, allows: bool) {
        self.bridges.for_now.insert(pair(a, b), allows);
        self.review_bridges();
    }

    fn show_bridges(&self) {
        let bridges = self.bridges.pairs.iter().map(|(between, state)| Bridge {
            between: *between,
            record: match state {
                State::Asked => None,
                State::Open(record) => Some(Arc::clone(record)),
            },
        });
        self.emit(Event::Bridges(bridges.collect()));
    }

    // --- At both ends ---------------------------------------------------------

    /// Somebody could lead the user to somebody else, now or as soon as there is no direct way.
    fn note_offer(&mut self, through: PeerId, to: PeerId, is_agreed: bool, wait: Duration) {
        let is_apart = self.is_apart_from(to);
        let offers = self.bridges.offers.entry(to).or_default();
        if let Some(known) = offers.iter_mut().find(|offer| offer.through == through) {
            known.is_agreed |= is_agreed;
        } else if is_apart || offers.len() < SPARE {
            offers.push(Offer {
                through,
                is_agreed,
                from: is_apart.then(|| Instant::now() + wait),
                asked: None,
                is_open: false,
            });
        }
    }

    /// Somebody has introduced somebody else. If that does not help, they can hand things on.
    pub(super) fn note_introduction(&mut self, by: PeerId, to: PeerId) {
        if self.me < to && self.neighbour(by).is_some() {
            self.note_offer(by, to, false, INTRODUCED);
        }
    }

    /// Offers to reach somebody count from now on: they are in a group with the user, the direct
    /// way to them is broken, or they are not blocked any more.
    pub(super) fn wake_offers(&mut self, to: PeerId) {
        if !self.is_apart_from(to) {
            return;
        }
        for offer in self.bridges.offers.get_mut(&to).into_iter().flatten() {
            offer
                .from
                .get_or_insert_with(|| Instant::now() + HEAD_START);
        }
    }

    /// Asks for the ways that are due.
    pub(super) fn take_offers(&mut self, now: Instant) -> Result<(), StoreError> {
        let missed = self.bridges.offers.iter();
        let missed = missed.filter(|(_, offers)| due(offers).is_some_and(|due| due <= now));
        for to in missed.map(|(to, _)| *to).collect::<Vec<_>>() {
            let Some(mut offers) = self.bridges.offers.remove(&to) else {
                continue;
            };
            if !self.is_apart_from(to) || !self.are_companions(self.me, to)? {
                // The group may still be on its way, or the user may stop blocking them.
                for offer in &mut offers {
                    offer.from = None;
                }
                self.bridges.offers.insert(to, offers);
                continue;
            }
            let trip = |peer: PeerId| {
                let session = self.sessions.get(&peer);
                session.map(|session| session.link.quality().round_trip)
            };
            let is_due = |offer: &&mut Offer| {
                offer.asked.is_none() && offer.from.is_some_and(|from| from <= now)
            };
            let open = offers.iter_mut().filter(is_due);
            // Whoever does not have to be asked first, and among those, whoever is closest.
            let best = open.min_by_key(|offer| (!offer.is_agreed, trip(offer.through)));
            if let Some(best) = best {
                best.asked = Some(now);
                if let Some(session) = self.sessions.get(&best.through) {
                    session.link.send(&Control::Bridge(to, Word::Wanted));
                }
            }
            self.bridges.offers.insert(to, offers);
        }
        Ok(())
    }

    /// Somebody says something about a way to somebody else.
    pub(super) fn hear_bridge(
        &mut self,
        link: &Link,
        about: PeerId,
        word: Word,
    ) -> Result<(), StoreError> {
        let from = link.peer();
        if self.neighbour(from).is_none() || about == self.me || about == from {
            return Ok(());
        }
        match word {
            Word::Possible { is_agreed } => {
                if self.me < about {
                    self.note_offer(from, about, is_agreed, HEAD_START);
                }
            }
            Word::Wanted => {
                self.hear_wanted(from, about)?;
                self.show_bridges();
            }
            Word::Unwanted => {
                self.close_bridge(pair(from, about));
                self.show_bridges();
            }
            Word::Open if self.blocks(about) || !self.are_companions(self.me, about)? => {
                link.send(&Control::Bridge(about, Word::Unwanted));
            }
            Word::Open => self.take_bridge(about, from),
            Word::Closed => {
                self.mesh.detour(about, from, false);
                // Next to a direct way, that is only the answer to its end.
                if self.is_apart_from(about) {
                    self.forget_offers(|to, through| to == about && through == from);
                }
            }
        }
        Ok(())
    }

    /// Somebody hands everything on from now on.
    fn take_bridge(&mut self, to: PeerId, by: PeerId) {
        // Whoever has the higher identity is not the one who asks. They may not even have noticed
        // yet that the direct way is broken.
        let mut is_wanted = to < self.me;
        for offer in self.bridges.offers.get_mut(&to).into_iter().flatten() {
            if offer.through == by {
                // Otherwise, there is a better way by now, and they have been told so.
                offer.is_open = offer.asked.is_some();
                is_wanted |= offer.is_open;
            } else if offer.asked.take().is_some()
                && let Some(session) = self.sessions.get(&offer.through)
            {
                // Somebody else was faster.
                session.link.send(&Control::Bridge(to, Word::Unwanted));
            }
        }
        if is_wanted {
            self.mesh.detour(to, by, true);
        }
    }

    fn forget_offers(&mut self, is_over: impl Fn(PeerId, PeerId) -> bool) {
        self.bridges.offers.retain(|to, offers| {
            offers.retain(|offer| !is_over(*to, offer.through));
            !offers.is_empty()
        });
    }

    /// Somebody can be reached directly now, so nobody has to hand anything on any more.
    pub(super) fn end_detours(&mut self, peer: PeerId) {
        let Some(offers) = self.bridges.offers.get_mut(&peer) else {
            return;
        };
        // Whoever has done it before would do it again.
        offers.sort_by_key(|offer| !offer.is_open);
        for offer in &mut *offers {
            offer.is_agreed |= std::mem::take(&mut offer.is_open);
            offer.from = None;
            if offer.asked.take().is_some()
                && let Some(session) = self.sessions.get(&offer.through)
            {
                session.link.send(&Control::Bridge(peer, Word::Unwanted));
            }
        }
        offers.truncate(SPARE);
    }

    /// Somebody is gone, and so is every way that leads through them.
    pub(super) fn lose_bridges(&mut self, peer: PeerId, farewell: Farewell) {
        self.forget_offers(|_, through| through == peer);
        match farewell {
            // When they are back, whoever could help says so again.
            Farewell::Left | Farewell::Refused => drop(self.bridges.offers.remove(&peer)),
            // They may still be there, and only the way to them is broken.
            Farewell::Superseded | Farewell::TimedOut | Farewell::Broken => self.wake_offers(peer),
        }
        if self
            .bridges
            .pairs
            .keys()
            .any(|(a, b)| *a == peer || *b == peer)
        {
            self.review_bridges();
        }
    }
}
