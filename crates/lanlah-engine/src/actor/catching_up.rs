//! Comparing what two people hold, and handing over what one of them lacks.
//!
//! Versions before 0.4.0 compare numbers with `Sync` and get whatever they lack pushed to
//! them. Newer ones tell each other what they hold with `States`, and whoever lacks something
//! asks for it.

use std::collections::{HashMap, HashSet};

use lanlah_net::Link;
use lanlah_store::{Access, Claim, Handed, Inserted, StoreError};
use lanlah_wire::control::{Control, Holdings, Piece, State, Stretch};
use lanlah_wire::id::{ConversationId, PeerId};
use lanlah_wire::op::{SignedOp, verify_all};
use tokio::time::Instant;

use super::{ASK_AGAIN, Actor, BATCH, BATCH_BYTES, COMPARED, GOSSIP, Session, Touched};
use crate::Event;

/// Stretches somebody can ask for at once.
const ASKED: usize = 512;

impl Actor {
    /// Tells somebody what is held here, so that both can find out what they lack.
    pub(super) fn compare(
        &mut self,
        peer: PeerId,
        conversations: &[ConversationId],
    ) -> Result<(), StoreError> {
        let Some(session) = self
            .sessions
            .get(&peer)
            .filter(|session| session.is_greeted())
        else {
            // As soon as they have introduced themselves, everything is compared.
            return Ok(());
        };
        if session.asks() {
            return self.tell_states(peer, conversations);
        }
        for part in conversations.chunks(COMPARED) {
            let holdings = part.iter().map(|id| self.store.holdings(*id));
            session.link.send(&Control::Sync {
                holdings: holdings.collect::<Result<_, _>>()?,
                reply: false,
            });
        }
        Ok(())
    }

    /// Tells somebody what is held here of some conversations, unless they know that already.
    fn tell_states(
        &mut self,
        peer: PeerId,
        conversations: &[ConversationId],
    ) -> Result<(), StoreError> {
        let mut states = Vec::new();
        for conversation in conversations {
            let access = self.store.access(*conversation, peer)?;
            if access != Access::Nothing {
                states.push(self.store.state(*conversation, access)?);
            }
        }
        let Some(session) = self.sessions.get_mut(&peer) else {
            return Ok(());
        };
        states.retain(|state| {
            let code = state.code();
            session.told.insert(state.conversation, code) != Some(code)
        });
        for part in states.chunks(COMPARED) {
            session.link.send(&Control::States(part.to_vec()));
        }
        Ok(())
    }

    /// Somebody says what they hold.
    pub(super) fn hear_states(
        &mut self,
        link: &Link,
        states: Vec<State>,
    ) -> Result<(), StoreError> {
        let peer = link.peer();
        let mut behind = Vec::new();
        for theirs in states.into_iter().take(COMPARED) {
            let conversation = theirs.conversation;
            if conversation == ConversationId::direct(self.me, peer) {
                // Even what the user has written there may only exist on the other side.
                self.store.expect_direct(peer)?;
            }
            let mut lacking = self.store.lacking(&theirs)?;
            // What a third person did not have any more, this one may still have.
            let session = self.sessions.get_mut(&peer);
            if session.is_some_and(|session| session.searched.insert(conversation)) {
                lacking.extend(self.store.holes(conversation)?);
            }
            self.backlog
                .note(conversation, peer, &lacking, Instant::now());
            self.fetch(conversation)?;

            let access = self.store.access(conversation, peer)?;
            let ours = self.store.state(conversation, access)?;
            let is_behind = ours.heads.iter().any(|own| {
                let mut heads = theirs.heads.iter();
                let known = heads.find(|head| head.author == own.author);
                known.is_none_or(|head| head.seq < own.seq)
            });
            if is_behind {
                behind.push(conversation);
            }
        }
        self.tell_states(peer, &behind)
    }

    /// Asks for whatever is still missing, and tells the user how it is going.
    pub(super) fn fetch(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let now = Instant::now();
        for (peer, stretches) in self.backlog.next(conversation, now) {
            if let Some(session) = self.sessions.get(&peer) {
                session.link.send(&Control::Fetch {
                    conversation,
                    stretches,
                });
            }
        }
        if let Some(progress) = self.backlog.tell(conversation, now) {
            self.emit(Event::CatchingUp(conversation, Some(progress)));
        }
        if let Some(was_told) = self.backlog.finish(conversation)
            && was_told
        {
            // Everything has been counted before it is over.
            self.show_conversation(conversation)?;
            self.emit(Event::CatchingUp(conversation, None));
            self.emit(Event::Reload(conversation));
        }
        Ok(())
    }

    /// Hands over what somebody has asked for.
    pub(super) fn hand_over(
        &self,
        link: &Link,
        conversation: ConversationId,
        stretches: &[Stretch],
    ) -> Result<(), StoreError> {
        let access = self.store.access(conversation, link.peer())?;
        let stretches = &stretches[..stretches.len().min(ASKED)];
        let mut left = if access == Access::Nothing {
            Vec::new()
        } else {
            self.store.collect(conversation, stretches, access, BATCH)?
        }
        .into_iter()
        .peekable();
        loop {
            let mut pieces = Vec::new();
            let mut size = 0;
            // What says that something is gone only makes sense together with what follows.
            let mut is_open = false;
            while let Some(piece) = left.next_if(|_| size < BATCH_BYTES || is_open) {
                is_open = matches!(piece, Piece::Gone { .. });
                size += match &piece {
                    Piece::Op(op) => op.size(),
                    Piece::Gone { .. } => 100,
                };
                pieces.push(piece);
            }
            let is_last = left.peek().is_none();
            link.send(&Control::Pieces {
                conversation,
                pieces,
                is_last,
            });
            if is_last {
                return Ok(());
            }
        }
    }

    /// Somebody hands over what they were asked for.
    pub(super) fn take_pieces(
        &mut self,
        link: &Link,
        conversation: ConversationId,
        pieces: Vec<Piece>,
        is_last: bool,
    ) -> Result<(), StoreError> {
        let mut signed = Vec::with_capacity(pieces.len());
        // For every operation, what the sender says about those before it.
        let mut claims: Vec<Option<Claim>> = Vec::with_capacity(pieces.len());
        let mut claim = None;
        for piece in pieces {
            match piece {
                Piece::Op(op) => {
                    signed.push(op);
                    claims.push(claim.take());
                }
                Piece::Gone { stretch, id, time } => claim = Some(Claim { stretch, id, time }),
            }
        }
        let bytes = signed.iter().map(|op| op.size() as u64).sum();
        let count = signed.len() as u64;
        self.backlog.given(conversation, link.peer(), count, bytes);
        let mut open = self.backlog.take_waiting(conversation);
        let via = Some(link.peer());
        for (op, claim) in verify_all(signed).into_iter().zip(claims) {
            match op {
                Ok(op) if op.header().conversation == conversation => {
                    open.push(Handed { op, claim, via });
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, peer = ?link.peer(), "refused an operation");
                }
            }
        }

        let mut touched = Touched::default();
        let mut count = 0;
        // What did not fit may fit once something else has been applied.
        loop {
            open.sort_by_key(|handed| {
                let header = handed.op.header();
                (header.time, header.author, header.seq)
            });
            let outcomes = self.store.insert_all(&open)?;
            let before = count;
            let mut waiting = Vec::new();
            for (handed, outcome) in open.into_iter().zip(outcomes) {
                match outcome {
                    Inserted::Applied(change) => {
                        let gone = handed.claim.map_or(0, |claim| claim.stretch.count());
                        count += 1 + gone;
                        touched.note(change);
                    }
                    Inserted::Known | Inserted::Conflict => {}
                    Inserted::Gap | Inserted::Refused => waiting.push(handed),
                }
            }
            open = waiting;
            if open.is_empty() || count == before {
                break;
            }
        }
        self.backlog.applied(conversation, count);
        self.backlog.wait(conversation, open);
        if is_last {
            let store = &self.store;
            let is_held = |author, seq| store.holds(conversation, author, seq).unwrap_or(false);
            self.backlog.answered(conversation, link.peer(), is_held);
        }
        self.fetch(conversation)?;
        self.follow_up(HashMap::from([(conversation, touched)]))
    }

    /// Shows what has changed because of others, and tells further people about it.
    fn follow_up(&mut self, touched: HashMap<ConversationId, Touched>) -> Result<(), StoreError> {
        let mut membership = false;
        for (conversation, touched) in touched {
            if touched.is_empty() {
                continue;
            }
            membership |= touched.membership;
            self.gossip
                .entry(conversation)
                .or_insert(Instant::now() + GOSSIP);
            self.show_touched(conversation, touched)?;
        }
        if membership {
            self.update_mesh()?;
        }
        self.consider_clocks()
    }

    /// Something counts again whose content is not here any more. Whoever is there may still have
    /// it.
    pub(super) fn look_for_lost(&mut self, conversation: ConversationId) -> Result<(), StoreError> {
        let holes = self.store.holes(conversation)?;
        if holes.is_empty() {
            return Ok(());
        }
        let now = Instant::now();
        for peer in self.members(conversation)? {
            if self.sessions.get(&peer).is_some_and(Session::asks) {
                self.backlog.note(conversation, peer, &holes, now);
            }
        }
        self.fetch(conversation)
    }

    /// Somebody is not connected any more. Others have to help out.
    pub(super) fn lose_source(&mut self, peer: PeerId) -> Result<(), StoreError> {
        for conversation in self.backlog.lose(peer) {
            self.fetch(conversation)?;
        }
        Ok(())
    }

    /// Does not wait any longer for those who do not answer.
    pub(super) fn check_backlog(&mut self, now: Instant) -> Result<(), StoreError> {
        for (conversation, peer) in self.backlog.overdue(now) {
            tracing::warn!(?peer, "waited too long for a part of a conversation");
            self.backlog.answered(conversation, peer, |_, _| false);
            self.fetch(conversation)?;
        }
        Ok(())
    }

    // --- Versions before 0.4.0 ------------------------------------------------

    /// Hands over what the other side lacks, and asks for what it has more of.
    pub(super) fn answer(
        &self,
        link: &Link,
        theirs: &[Holdings],
        reply: bool,
    ) -> Result<(), StoreError> {
        let mut behind = Vec::new();
        for theirs in theirs.iter().take(COMPARED) {
            let conversation = theirs.conversation;
            let access = self.store.access(conversation, link.peer())?;
            if access != Access::Nothing {
                let (ops, more) = self.batch(theirs, access)?;
                if !ops.is_empty() {
                    link.send(&Control::Ops { ops, more });
                }
            }
            if !reply {
                let ours = self.store.holdings(conversation)?;
                let lacking = theirs.heads.iter().any(|(author, theirs)| {
                    let held = ours.heads.iter().find(|(known, _)| known == author);
                    held.is_none_or(|(_, ours)| ours < theirs)
                });
                if lacking {
                    behind.push(ours);
                }
            }
        }
        if !behind.is_empty() {
            link.send(&Control::Sync {
                holdings: behind,
                reply: true,
            });
        }
        Ok(())
    }

    /// The next operations somebody lacks, and whether there are more.
    fn batch(
        &self,
        theirs: &Holdings,
        access: Access,
    ) -> Result<(Vec<SignedOp>, bool), StoreError> {
        let missing = self.store.missing(theirs, BATCH + 1)?;
        let mut ops = Vec::with_capacity(missing.len());
        let mut size = 0;
        for (header, op) in missing {
            if !access.covers(header.time) {
                continue;
            }
            size += op.size();
            if ops.len() == BATCH || (size > BATCH_BYTES && !ops.is_empty()) {
                return Ok((ops, true));
            }
            ops.push(op);
        }
        Ok((ops, false))
    }

    // --- News -----------------------------------------------------------------

    /// Applies operations received from somebody, whoever wrote them.
    pub(super) fn take(
        &mut self,
        link: &Link,
        ops: Vec<SignedOp>,
        more: bool,
    ) -> Result<(), StoreError> {
        let peer = link.peer();
        let mut touched: HashMap<ConversationId, Touched> = HashMap::new();
        let mut incomplete: HashSet<ConversationId> = HashSet::new();
        let mut last = None;
        for op in verify_all(ops) {
            let op = match op {
                Ok(op) => op,
                Err(error) => {
                    tracing::warn!(%error, ?peer, "refused an operation");
                    continue;
                }
            };
            let conversation = op.header().conversation;
            last = Some(conversation);
            match self.store.insert(&op, Some(peer))? {
                Inserted::Applied(change) => touched.entry(conversation).or_default().note(change),
                Inserted::Known | Inserted::Conflict => {}
                Inserted::Gap | Inserted::Refused => {
                    incomplete.insert(conversation);
                }
            }
        }

        // An honest sender with more to give made progress just now.
        if more && let Some(conversation) = last.filter(|id| touched.contains_key(id)) {
            incomplete.remove(&conversation);
            link.send(&Control::Sync {
                holdings: vec![self.store.holdings(conversation)?],
                reply: true,
            });
        }
        let now = Instant::now();
        let mut asks = false;
        if let Some(session) = self.sessions.get_mut(&peer) {
            asks = session.asks();
            incomplete.retain(|conversation| {
                let asked = session.asked.insert(*conversation, now);
                asked.is_none_or(|at| now - at > ASK_AGAIN)
            });
        }
        for conversation in incomplete {
            if asks {
                // They answer with what they hold themselves.
                if let Some(session) = self.sessions.get_mut(&peer) {
                    session.told.remove(&conversation);
                }
                self.tell_states(peer, &[conversation])?;
                continue;
            }
            link.send(&Control::Sync {
                holdings: vec![self.store.holdings(conversation)?],
                reply: true,
            });
        }
        self.follow_up(touched)
    }
}
