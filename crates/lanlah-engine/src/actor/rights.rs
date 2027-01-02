//! What people may do in groups, as far as that is about voices, shows and raised hands.
//!
//! Whatever is written down is judged by the store. Nothing of a voice or a show is, so
//! everybody who sends or plays something decides about it at that moment. Nobody has to trust
//! anybody else for that: whoever may not speak is not heard, no matter what they send.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use lanlah_net::Link;
use lanlah_store::{Access, Charter, Moment, Refusal, StoreError};
use lanlah_wire::control::{Control, Hand, Show, Watching};
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::{Body, Timestamp};
use lanlah_wire::order::{Order, Right, Rights, Until};
use tokio::time::Instant;

use super::Actor;
use crate::voice::Permit;
use crate::{Event, Notice};

/// After this time at the latest, everything is looked at again.
const LONGEST: Duration = Duration::from_hours(24);

/// Whoever has one of these can decide about a voice while it goes on.
const GUARDS: Rights = Rights::of(&[Right::Mute, Right::Deafen, Right::EndShows]);

/// What the rights of people were when they were looked at last.
#[derive(Debug, Default)]
pub(super) struct Standing {
    /// When they have to be looked at again.
    due: Option<Instant>,
    /// Where something is only allowed or forbidden until this time.
    end: Option<(ConversationId, Timestamp)>,
    /// What the user may do in the voice that they take part in.
    own: Option<(ConversationId, Rights)>,
    /// What the user would like to do.
    hand: Option<Hand>,
    /// The hands that the interface knows about.
    shown: Vec<(PeerId, Hand)>,
}

impl Standing {
    /// Something has changed that rights depend on.
    pub(super) fn hurry(&mut self) {
        self.due = Some(Instant::now());
    }

    /// When something is only allowed or forbidden until a certain time.
    pub(super) const fn wake(&self) -> Option<Instant> {
        self.due
    }
}

/// What somebody would still have to be allowed out of what they would like to do.
fn missing(charter: &Charter, peer: PeerId, wants: Rights, moment: Moment) -> Rights {
    wants.without(charter.rights_of(peer, moment))
}

/// Whether somebody may decide whether somebody else may do these things.
fn may_decide(
    charter: &Charter,
    peer: PeerId,
    about: PeerId,
    wants: Rights,
    moment: Moment,
) -> bool {
    let may = |right: Right| charter.may(peer, right.guard(), moment);
    charter.is_above(peer, about) && wants.iter().any(may)
}

impl Actor {
    /// Who may do what in a group, and the moment that this is asked for. Nothing if it is a
    /// private conversation.
    fn charter(
        &self,
        conversation: ConversationId,
    ) -> Result<Option<(Arc<Charter>, Moment)>, StoreError> {
        let Some(charter) = self.store.charter(conversation)? else {
            return Ok(None);
        };
        let now = Moment::at(self.clock.now());
        let is_guard = |peer| !charter.rights_of(peer, now).within(GUARDS).is_empty();
        let participants = self.voices.participants(conversation);
        let guards = participants.filter(|(peer, _)| is_guard(*peer));
        let voice = guards.map(|(_, since)| since).min();
        Ok(Some((charter, Moment { voice, ..now })))
    }

    /// Whether somebody may do something in a conversation right now.
    pub(super) fn may(
        &self,
        conversation: ConversationId,
        peer: PeerId,
        right: Right,
    ) -> Result<bool, StoreError> {
        let charter = self.charter(conversation)?;
        Ok(charter.is_none_or(|(charter, moment)| charter.may(peer, right, moment)))
    }

    /// Whether both are members of a conversation, and this person may do something there.
    pub(super) fn shares(
        &self,
        conversation: ConversationId,
        peer: PeerId,
        right: Right,
    ) -> Result<bool, StoreError> {
        Ok(self.store.access(conversation, peer)? == Access::Full
            && self.store.access(conversation, self.me)? == Access::Full
            && self.may(conversation, peer, right)?)
    }

    /// Looks at the rights of everybody again if something has changed, or if something was only
    /// allowed until now.
    pub(super) fn settle_rights(&mut self) -> Result<(), StoreError> {
        if self.standing.due.is_none_or(|due| due > Instant::now()) {
            return Ok(());
        }
        self.standing.due = None;
        self.settle_voice()?;
        self.settle_shows()?;
        self.settle_hands()?;
        let now = self.clock.now();
        if let Some((conversation, _)) = self.standing.end.take_if(|(_, end)| *end < now) {
            self.show_conversation(conversation)?;
        }
        self.plan_rights(now)
    }

    /// Plans to look again as soon as something ends that only holds for a time.
    fn plan_rights(&mut self, now: Timestamp) -> Result<(), StoreError> {
        let mut next: Option<(ConversationId, Timestamp)> = None;
        for conversation in self.store.groups()? {
            if let Some(charter) = self.store.charter(conversation)?
                && let Some(end) = charter.next_end(now)
                && next.is_none_or(|(_, next)| end < next)
            {
                next = Some((conversation, end));
            }
        }
        self.standing.end = next;
        if let Some((_, end)) = next {
            // The end itself still belongs to it. Whoever said a thousand years gets that, too.
            let wait = end.since(now).min(LONGEST) + Duration::from_millis(1);
            let due = Instant::now() + wait;
            self.standing.due = Some(self.standing.due.map_or(due, |known| known.min(due)));
        }
        Ok(())
    }

    /// Who speaks and who hears the others in the voice of the user.
    fn settle_voice(&mut self) -> Result<(), StoreError> {
        let mut guarded = Vec::new();
        for conversation in self.voices.places() {
            let charter = self.charter(conversation)?;
            let since = charter.and_then(|(_, moment)| moment.voice);
            guarded.extend(since.map(|since| (conversation, since)));
        }
        let own = self.voices.participation().map(|own| own.conversation);
        let charter = match own {
            Some(conversation) => self.charter(conversation)?,
            None => None,
        };
        let (Some(conversation), Some((charter, moment))) = (own, charter) else {
            self.standing.own = None;
            self.voices.permit(HashMap::new(), guarded);
            return Ok(());
        };
        if !charter.may(self.me, Right::Join, moment) {
            self.emit(Event::Notice(Notice::Refused(Refusal::Lacks(Right::Join))));
            let outcomes = self.voices.leave();
            self.follow(outcomes)?;
            return Ok(());
        }
        let permits = self.voices.participants(conversation).map(|(peer, _)| {
            let permit = Permit {
                speaks: charter.may(peer, Right::Speak, moment),
                hears: charter.may(peer, Right::Hear, moment),
            };
            (peer, permit)
        });
        let permits: HashMap<PeerId, Permit> = permits
            .filter(|(_, permit)| *permit != Permit::EVERYTHING)
            .collect();
        let outcomes = self.voices.permit(permits, guarded);
        if !outcomes.is_empty() {
            self.follow(outcomes)?;
        }

        // Whoever has just come sees what they may do. After that, it is news.
        let rights = charter.rights_of(self.me, moment).within(Rights::LIVE);
        let before = self.standing.own.replace((conversation, rights));
        if let Some((_, before)) = before.filter(|(before, _)| *before == conversation) {
            let (gained, lost) = (rights.without(before), before.without(rights));
            if !gained.is_empty() || !lost.is_empty() {
                self.emit(Event::Notice(Notice::Rights {
                    conversation,
                    gained,
                    lost,
                }));
            }
        }
        Ok(())
    }

    /// Who shows something, and who watches it.
    fn settle_shows(&mut self) -> Result<(), StoreError> {
        if let Some(own) = self.theatre.own()
            && !self.may(own.conversation, self.me, Right::Show)?
        {
            self.end_show()?;
        }
        let people: Vec<PeerId> = self.sessions.keys().copied().collect();
        for peer in people {
            self.settle_show(peer)?;
            self.settle_seat(peer)?;
        }
        Ok(())
    }

    /// Somebody may have been allowed to show what they show, or not any more.
    pub(super) fn settle_show(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let Some(show) = self.sessions.get(&peer).map(|session| session.show) else {
            return Ok(());
        };
        let mut allowed: Option<Show> = None;
        if let Some(show) = show {
            let id = show.conversation;
            let is_seen =
                self.shares(id, peer, Right::Show)? && self.may(id, self.me, Right::Watch)?;
            allowed = is_seen.then_some(show);
        }
        if let Some(session) = self.sessions.get_mut(&peer)
            && session.heard != allowed
        {
            session.heard = allowed;
            self.theatre.hear(&session.link, allowed);
        }
        Ok(())
    }

    /// Somebody may watch what the user shows, or not any more.
    pub(super) fn settle_seat(&mut self, peer: PeerId) -> Result<(), StoreError> {
        let Some(wanted) = self.sessions.get(&peer).map(|session| session.watching) else {
            return Ok(());
        };
        let mut allowed: Option<Watching> = None;
        if let (Some(wanted), Some(own)) = (wanted, self.theatre.own())
            && self.voices.is_with(peer)
            && self.may(own.conversation, peer, Right::Watch)?
        {
            let hears = wanted.hears && self.may(own.conversation, peer, Right::Hear)?;
            allowed = Some(Watching { hears, ..wanted });
        }
        if let Some(session) = self.sessions.get_mut(&peer)
            && session.seated != allowed
        {
            session.seated = allowed;
            let knows_pieces = session.knows_pieces();
            self.theatre.seat(&session.link, allowed, knows_pieces);
            self.plan_rehearsal();
        }
        Ok(())
    }

    // --- Raised hands -------------------------------------------------------------------------

    /// The user would like to do something that they may not do, or does not any more.
    pub(super) fn raise_hand(
        &mut self,
        conversation: ConversationId,
        wants: Rights,
    ) -> Result<(), StoreError> {
        let before = self.standing.hand.take();
        if let Some(before) = before.filter(|before| before.conversation != conversation) {
            self.tell_hand(Hand {
                wants: Rights::NONE,
                ..before
            })?;
        }
        let same = before.filter(|before| before.conversation == conversation);
        let hand = Hand {
            conversation,
            wants,
            // Whoever wants something else in addition does not have to go to the end again.
            since: same.map_or_else(|| self.clock.now(), |before| before.since),
        };
        self.standing.hand = (!wants.is_empty()).then_some(hand);
        self.tell_hand(hand)?;
        self.show_hands()
    }

    fn tell_hand(&self, hand: Hand) -> Result<(), StoreError> {
        self.tell_members(hand.conversation, &Control::Hand(hand))
    }

    /// Whoever is new has to know what the user would like to do.
    pub(super) fn greet_with_hand(&self, link: &Link) -> Result<(), StoreError> {
        if let Some(hand) = self.standing.hand
            && self.store.access(hand.conversation, link.peer())? == Access::Full
        {
            link.send(&Control::Hand(hand));
        }
        Ok(())
    }

    /// Somebody raises a hand, or puts it down again.
    pub(super) fn hear_hand(&mut self, peer: PeerId, hand: Hand) -> Result<(), StoreError> {
        if let Some(session) = self.sessions.get_mut(&peer) {
            session.hand = Some(hand).filter(|hand| !hand.wants.is_empty());
        }
        self.show_hands()
    }

    /// The user does not want to allow what somebody would like to do, at least not now.
    pub(super) fn lower_hand(
        &mut self,
        conversation: ConversationId,
        peer: PeerId,
    ) -> Result<(), StoreError> {
        self.tell_members(conversation, &Control::Lower { conversation, peer })?;
        self.hear_lower(self.me, conversation, peer)
    }

    /// Somebody does not want to allow what somebody else would like to do.
    pub(super) fn hear_lower(
        &mut self,
        by: PeerId,
        conversation: ConversationId,
        peer: PeerId,
    ) -> Result<(), StoreError> {
        let hand = if peer == self.me {
            self.standing.hand
        } else {
            self.sessions.get(&peer).and_then(|session| session.hand)
        };
        let Some(hand) = hand.filter(|hand| hand.conversation == conversation) else {
            return Ok(());
        };
        let Some((charter, moment)) = self.charter(conversation)? else {
            return Ok(());
        };
        if !may_decide(&charter, by, peer, hand.wants, moment) {
            return Ok(());
        }
        if peer == self.me {
            self.raise_hand(conversation, Rights::NONE)?;
            self.emit(Event::Notice(Notice::NotNow(conversation, by)));
        } else if let Some(session) = self.sessions.get_mut(&peer) {
            session.hand = None;
        }
        self.show_hands()
    }

    /// Whoever has got what they wanted puts their hand down.
    fn settle_hands(&mut self) -> Result<(), StoreError> {
        if let Some(hand) = self.standing.hand {
            let is_member = self.store.access(hand.conversation, self.me)? == Access::Full;
            let wants = match self.charter(hand.conversation)?.filter(|_| is_member) {
                Some((charter, moment)) => missing(&charter, self.me, hand.wants, moment),
                None => Rights::NONE,
            };
            if wants != hand.wants {
                self.raise_hand(hand.conversation, wants)?;
            }
        }
        self.show_hands()
    }

    /// Everybody who raises a hand to say something in the voice that the user takes part in.
    pub(super) fn speakers_to_be(&self) -> impl Iterator<Item = PeerId> {
        let place = self.standing.own.map(|(place, _)| place);
        let hands = self.standing.shown.iter();
        let hands = hands.filter(move |(_, hand)| {
            Some(hand.conversation) == place && hand.wants.has(Right::Speak)
        });
        hands.map(|(peer, _)| *peer)
    }

    /// Tells the interface who raises a hand, whoever has done so first at the beginning.
    fn show_hands(&mut self) -> Result<(), StoreError> {
        let others = self.sessions.iter();
        let raised = others.filter_map(|(peer, session)| Some((*peer, session.hand?)));
        let own = self.standing.hand.map(|hand| (self.me, hand));
        let raised: Vec<(PeerId, Hand)> = raised.chain(own).collect();
        let mut hands = Vec::with_capacity(raised.len());
        for (peer, hand) in raised {
            let is_member = self.store.access(hand.conversation, peer)? == Access::Full;
            let Some((charter, moment)) = self.charter(hand.conversation)? else {
                continue;
            };
            // Only those that somebody could say yes to.
            let wants = missing(&charter, peer, hand.wants, moment).within(Rights::KNOWN);
            if is_member && !wants.is_empty() {
                hands.push((peer, Hand { wants, ..hand }));
            }
        }
        hands.sort_unstable_by_key(|(peer, hand)| (hand.since, *peer));
        if hands != self.standing.shown {
            self.standing.shown.clone_from(&hands);
            self.emit(Event::Hands(hands));
        }
        Ok(())
    }

    // --- Decisions ----------------------------------------------------------------------------

    /// Keeps somebody out of a group, or lets them come back.
    pub(super) fn keep_out(
        &mut self,
        conversation: ConversationId,
        peer: PeerId,
        until: Option<Until>,
    ) -> Result<(), StoreError> {
        let is_member = self.members(conversation)?.contains(&peer);
        let orders = vec![Order::KeepOut { peer, until }];
        self.write(conversation, Body::Ordered { orders })?;
        if until.is_some() && is_member {
            // Versions before 0.8.0 only know that somebody can be removed.
            self.write(conversation, Body::MemberRemoved { peer })?;
        }
        Ok(())
    }
}
