//! Catches up with what has happened while the user was away.
//!
//! Whoever is connected says what they hold. Whatever is missing here is asked for in
//! portions, from several people at once if several of them have it. This only decides whom to
//! ask for what and knows how much is still to come; it neither sends nor stores anything.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use lanlah_store::Handed;
use lanlah_wire::control::Stretch;
use lanlah_wire::id::{ConversationId, PeerId};
use tokio::time::Instant;

/// Operations one person is asked for at a time.
const PORTION: u64 = 500;
/// How long somebody may take to answer before somebody else is asked.
const PATIENCE: Duration = Duration::from_secs(20);
/// Operations that have to wait for others at most, per conversation.
const WAITING: usize = 5000;
/// It is only worth mentioning if it is about that many operations or takes that long.
const MANY: u64 = 200;
const LONG: Duration = Duration::from_millis(400);
/// Pause between telling the user twice.
const PAUSE: Duration = Duration::from_millis(100);

/// Somebody who hands over what is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Giver {
    /// Who it is.
    pub peer: PeerId,
    /// Operations that have come from them.
    pub count: u64,
    /// How many bytes those had.
    pub bytes: u64,
    /// Bytes per second since they were asked for the first time.
    pub speed: u64,
}

/// How far a conversation has caught up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Operations that have arrived. Most of them are messages.
    pub done: u64,
    /// How many there are altogether.
    pub total: u64,
    /// Who hands them over.
    pub from: Vec<Giver>,
}

/// What somebody has handed over until now.
#[derive(Clone, Copy, Debug)]
struct Given {
    count: u64,
    bytes: u64,
    since: Instant,
}

/// Something that is missing, and who has it.
#[derive(Debug)]
struct Open {
    stretch: Stretch,
    sources: Vec<PeerId>,
}

/// Something that somebody was asked for.
#[derive(Debug)]
struct Asked {
    parts: Vec<Open>,
    until: Instant,
}

/// A conversation that catches up.
#[derive(Debug)]
struct Catching {
    open: Vec<Open>,
    asked: HashMap<PeerId, Asked>,
    done: u64,
    /// Everybody who was asked for something.
    from: BTreeMap<PeerId, Given>,
    since: Instant,
    told: Option<Instant>,
    /// What cannot be applied before something else arrives.
    waiting: Vec<Handed>,
}

/// Everything that is missing at the moment.
#[derive(Debug, Default)]
pub(crate) struct Backlog(HashMap<ConversationId, Catching>);

impl Backlog {
    /// Somebody has something that is missing here.
    pub(crate) fn note(
        &mut self,
        conversation: ConversationId,
        source: PeerId,
        lacking: &[Stretch],
        now: Instant,
    ) {
        if lacking.is_empty() {
            return;
        }
        let catching = self.0.entry(conversation).or_insert_with(|| Catching {
            open: Vec::new(),
            asked: HashMap::new(),
            done: 0,
            from: BTreeMap::new(),
            since: now,
            told: None,
            waiting: Vec::new(),
        });
        for stretch in lacking {
            catching.note(source, *stretch);
        }
    }

    /// Whom to ask for what now. Everybody is asked for one portion at a time.
    pub(crate) fn next(
        &mut self,
        conversation: ConversationId,
        now: Instant,
    ) -> Vec<(PeerId, Vec<Stretch>)> {
        let Some(catching) = self.0.get_mut(&conversation) else {
            return Vec::new();
        };
        catching.next(now)
    }

    /// Operations that have been waiting for others.
    pub(crate) fn take_waiting(&mut self, conversation: ConversationId) -> Vec<Handed> {
        let catching = self.0.get_mut(&conversation);
        catching
            .map(|catching| std::mem::take(&mut catching.waiting))
            .unwrap_or_default()
    }

    /// Keeps operations that do not fit yet.
    pub(crate) fn wait(
        &mut self,
        conversation: ConversationId,
        ops: impl IntoIterator<Item = Handed>,
    ) {
        if let Some(catching) = self.0.get_mut(&conversation) {
            catching.waiting.extend(ops);
            catching.waiting.truncate(WAITING);
        }
    }

    /// So much has come from somebody, whether or not it was of any use.
    pub(crate) fn given(
        &mut self,
        conversation: ConversationId,
        peer: PeerId,
        count: u64,
        bytes: u64,
    ) {
        let catching = self.0.get_mut(&conversation);
        if let Some(given) = catching.and_then(|catching| catching.from.get_mut(&peer)) {
            given.count += count;
            given.bytes += bytes;
        }
    }

    /// So many operations have been applied.
    pub(crate) fn applied(&mut self, conversation: ConversationId, count: u64) {
        if let Some(catching) = self.0.get_mut(&conversation) {
            catching.done += count;
        }
    }

    /// Somebody has answered. `is_held` says which numbers of an author are here by now.
    pub(crate) fn answered(
        &mut self,
        conversation: ConversationId,
        peer: PeerId,
        is_held: impl Fn(PeerId, u64) -> bool,
    ) {
        if let Some(catching) = self.0.get_mut(&conversation)
            && let Some(asked) = catching.asked.remove(&peer)
        {
            catching.reopen(peer, asked, &is_held);
        }
    }

    /// Whoever takes too long, and in which conversations.
    pub(crate) fn overdue(&self, now: Instant) -> Vec<(ConversationId, PeerId)> {
        let all = self.0.iter().flat_map(|(conversation, catching)| {
            let late = catching
                .asked
                .iter()
                .filter(|(_, asked)| asked.until <= now);
            late.map(|(peer, _)| (*conversation, *peer))
        });
        all.collect()
    }

    /// Somebody is gone. Returns the conversations in which others have to help out.
    pub(crate) fn lose(&mut self, peer: PeerId) -> Vec<ConversationId> {
        let mut affected = Vec::new();
        for (conversation, catching) in &mut self.0 {
            if let Some(asked) = catching.asked.remove(&peer) {
                catching.open.extend(asked.parts);
                affected.push(*conversation);
            }
            let given = catching.from.get(&peer);
            if given.is_some_and(|given| given.count == 0) {
                catching.from.remove(&peer);
            }
            for open in &mut catching.open {
                open.sources.retain(|source| *source != peer);
            }
            let asked = catching
                .asked
                .values_mut()
                .flat_map(|asked| &mut asked.parts);
            for part in asked {
                part.sources.retain(|source| *source != peer);
            }
            catching.open.retain(|open| !open.sources.is_empty());
        }
        affected
    }

    /// When something has to be looked at next.
    pub(crate) fn wake(&self) -> Option<Instant> {
        let asked = self.0.values().flat_map(|catching| catching.asked.values());
        asked.map(|asked| asked.until).min()
    }

    /// Whether a conversation is complete now, as far as anybody who is there can help.
    /// Forgets about it in that case. Returns whether the user knew about it.
    pub(crate) fn finish(&mut self, conversation: ConversationId) -> Option<bool> {
        let catching = self.0.get(&conversation)?;
        if !catching.open.is_empty() || !catching.asked.is_empty() {
            return None;
        }
        let catching = self.0.remove(&conversation)?;
        if catching.done > 0 {
            tracing::info!(
                count = catching.done,
                people = catching.from.len(),
                time = ?catching.since.elapsed(),
                "caught up with a conversation"
            );
        }
        if !catching.waiting.is_empty() {
            tracing::warn!(
                count = catching.waiting.len(),
                "some operations never fitted in"
            );
        }
        Some(catching.told.is_some())
    }

    /// What to tell the user about a conversation, if it is worth it and not too soon.
    pub(crate) fn tell(&mut self, conversation: ConversationId, now: Instant) -> Option<Progress> {
        let catching = self.0.get_mut(&conversation)?;
        let left = catching.left();
        let total = catching.done + left;
        let is_worth_it = total >= MANY || now - catching.since >= LONG;
        let is_too_soon = catching.told.is_some_and(|told| now - told < PAUSE);
        if left == 0 || !is_worth_it || is_too_soon {
            return None;
        }
        catching.told = Some(now);
        let from = catching.from.iter().map(|(peer, given)| {
            // Somebody who has only just been asked has no speed yet.
            let time = (now - given.since).as_millis().max(100) as u64;
            Giver {
                peer: *peer,
                count: given.count,
                bytes: given.bytes,
                speed: given.bytes * 1000 / time,
            }
        });
        Some(Progress {
            done: catching.done,
            total,
            from: from.collect(),
        })
    }
}

impl Catching {
    /// Operations that have not arrived.
    fn left(&self) -> u64 {
        let asked = self.asked.values().flat_map(|asked| &asked.parts);
        let all = self.open.iter().chain(asked);
        all.map(|open| open.stretch.count()).sum()
    }

    fn note(&mut self, source: PeerId, stretch: Stretch) {
        let mut stretch = stretch;
        let asked = self.asked.values_mut().flat_map(|asked| &mut asked.parts);
        for known in self.open.iter_mut().chain(asked) {
            let same = known.stretch;
            let overlaps = same.author == stretch.author
                && same.first <= stretch.last
                && stretch.first <= same.last;
            if !overlaps {
                continue;
            }
            // Whoever has the end of it has the rest as well.
            if stretch.last >= same.last && !known.sources.contains(&source) {
                known.sources.push(source);
            }
            if stretch.first >= same.first {
                // Everything up to there is taken care of.
                stretch.first = stretch.first.max(same.last + 1);
            } else {
                stretch.last = same.first - 1;
            }
            if stretch.first > stretch.last {
                return;
            }
        }
        self.open.push(Open {
            stretch,
            sources: vec![source],
        });
    }

    fn next(&mut self, now: Instant) -> Vec<(PeerId, Vec<Stretch>)> {
        let mut orders = Vec::new();
        // What comes later by the same author cannot be applied before what comes first, so
        // nobody else is asked for it.
        let mut busy: HashSet<PeerId> = self
            .asked
            .values()
            .flat_map(|asked| asked.parts.iter().map(|part| part.stretch.author))
            .collect();
        self.open
            .sort_by_key(|open| (open.stretch.author, open.stretch.first));
        let sources: BTreeSet<PeerId> = self
            .open
            .iter()
            .flat_map(|open| open.sources.iter().copied())
            .collect();
        let idle: Vec<PeerId> = sources
            .into_iter()
            .filter(|source| !self.asked.contains_key(source))
            .collect();
        // With several people, everybody gets a fair share of what there is.
        let share = (self.left() / idle.len().max(1) as u64 + 1).clamp(PORTION / 10, PORTION);
        for source in idle {
            let mut room = share;
            let mut parts = Vec::new();
            let mut index = 0;
            while index < self.open.len() && room > 0 {
                let open = &mut self.open[index];
                let author = open.stretch.author;
                if busy.contains(&author) || !open.sources.contains(&source) {
                    index += 1;
                    continue;
                }
                busy.insert(author);
                if open.stretch.count() <= room {
                    room -= open.stretch.count();
                    parts.push(self.open.remove(index));
                    continue;
                }
                if !parts.is_empty() {
                    // Better a smaller portion than one author who keeps two people busy.
                    busy.remove(&author);
                    break;
                }
                let middle = open.stretch.first + room;
                parts.push(Open {
                    stretch: Stretch {
                        last: middle - 1,
                        ..open.stretch
                    },
                    sources: open.sources.clone(),
                });
                open.stretch.first = middle;
                room = 0;
            }
            if parts.is_empty() {
                continue;
            }
            orders.push((source, parts.iter().map(|part| part.stretch).collect()));
            self.from.entry(source).or_insert(Given {
                count: 0,
                bytes: 0,
                since: now,
            });
            self.asked.insert(
                source,
                Asked {
                    parts,
                    until: now + PATIENCE,
                },
            );
        }
        orders
    }

    /// Whatever has not come after all is still missing. If there was no progress, the one
    /// who was asked cannot help.
    fn reopen(&mut self, peer: PeerId, asked: Asked, is_held: &impl Fn(PeerId, u64) -> bool) {
        for mut part in asked.parts {
            let Stretch {
                author,
                first,
                last,
            } = part.stretch;
            if is_held(author, last) {
                continue;
            }
            // Halving finds out quickly where it stopped.
            let (mut low, mut high) = (first, last);
            while low < high {
                let middle = low + (high - low) / 2;
                if is_held(author, middle) {
                    low = middle + 1;
                } else {
                    high = middle;
                }
            }
            if low == first {
                part.sources.retain(|source| *source != peer);
            }
            part.stretch.first = low;
            if !part.sources.is_empty() {
                self.open.push(part);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAT: ConversationId = ConversationId::from_bytes([1; 16]);

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    fn stretch(author: u8, first: u64, last: u64) -> Stretch {
        Stretch {
            author: peer(author),
            first,
            last,
        }
    }

    /// Asks everybody until nothing is missing. `has` says up to which number of an author
    /// somebody can hand over. Returns who was asked how often.
    fn run(
        backlog: &mut Backlog,
        held: &mut HashMap<PeerId, u64>,
        has: impl Fn(PeerId, PeerId) -> u64,
    ) -> HashMap<PeerId, usize> {
        let mut asked: HashMap<PeerId, usize> = HashMap::new();
        let now = Instant::now();
        for _ in 0..1000 {
            let orders = backlog.next(CHAT, now);
            if orders.is_empty() {
                break;
            }
            for (source, stretches) in orders {
                *asked.entry(source).or_default() += 1;
                let count: u64 = stretches.iter().map(Stretch::count).sum();
                assert!(count <= PORTION, "{count} at once");
                for stretch in stretches {
                    let own = held.entry(stretch.author).or_default();
                    let until = stretch.last.min(has(source, stretch.author));
                    if stretch.first <= *own + 1 && until > *own {
                        backlog.applied(CHAT, until - *own);
                        *own = until;
                    }
                }
                let held = &*held;
                backlog.answered(CHAT, source, |author, seq| {
                    held.get(&author).is_some_and(|own| *own >= seq)
                });
            }
        }
        asked
    }

    #[test]
    fn everything_arrives_in_portions() {
        let mut backlog = Backlog::default();
        let now = Instant::now();
        let lacking = [stretch(1, 1, 1200), stretch(2, 5, 9)];
        backlog.note(CHAT, peer(9), &lacking, now);
        let progress = backlog.tell(CHAT, now).unwrap();
        assert_eq!((progress.done, progress.total), (0, 1205));
        let mut held = HashMap::from([(peer(2), 4)]);
        let asked = run(&mut backlog, &mut held, |_, _| u64::MAX);
        assert_eq!(held[&peer(1)], 1200);
        assert_eq!(held[&peer(2)], 9);
        assert!(asked[&peer(9)] >= 3);
        assert_eq!(backlog.finish(CHAT), Some(true));
        assert_eq!(backlog.wake(), None);
    }

    #[test]
    fn several_people_hand_over_different_parts() {
        let mut backlog = Backlog::default();
        let now = Instant::now();
        let lacking = [stretch(1, 1, 300), stretch(2, 1, 300), stretch(3, 1, 300)];
        for source in [7, 8, 9] {
            backlog.note(CHAT, peer(source), &lacking, now);
        }
        let orders = backlog.next(CHAT, now);
        assert_eq!(orders.len(), 3);
        let authors: HashSet<PeerId> = orders
            .iter()
            .flat_map(|(_, stretches)| stretches.iter().map(|stretch| stretch.author))
            .collect();
        assert_eq!(authors.len(), 3);
        // Nobody is asked twice before they have answered.
        assert_eq!(backlog.next(CHAT, now), []);
        backlog.given(CHAT, peer(8), 20, 5000);
        backlog.given(CHAT, peer(6), 1, 1);
        let from = backlog
            .tell(CHAT, now + Duration::from_secs(2))
            .unwrap()
            .from;
        let given = |source: &Giver| (source.peer, source.count, source.bytes, source.speed);
        let from: Vec<_> = from.iter().map(given).collect();
        let nothing = |source| (peer(source), 0, 0, 0);
        // Nobody has asked the sixth one.
        assert_eq!(from, [nothing(7), (peer(8), 20, 5000, 2500), nothing(9)]);
    }

    #[test]
    fn whoever_cannot_help_is_replaced() {
        let mut backlog = Backlog::default();
        let now = Instant::now();
        // One of them claims more than they have, the other one comes later.
        backlog.note(CHAT, peer(8), &[stretch(1, 1, 400)], now);
        backlog.note(CHAT, peer(9), &[stretch(1, 1, 400)], now);
        let mut held = HashMap::new();
        let liar = |source, _| if source == peer(8) { 100 } else { 400 };
        run(&mut backlog, &mut held, liar);
        assert_eq!(held[&peer(1)], 400);
        assert_eq!(backlog.finish(CHAT), Some(false));

        // If nobody can help, it ends as well.
        backlog.note(CHAT, peer(8), &[stretch(1, 401, 500)], now);
        run(&mut backlog, &mut held, liar);
        assert_eq!(held[&peer(1)], 400);
        assert_eq!(backlog.finish(CHAT), Some(false));
    }

    #[test]
    fn a_lost_connection_is_no_problem() {
        let mut backlog = Backlog::default();
        let now = Instant::now();
        for source in [8, 9] {
            backlog.note(CHAT, peer(source), &[stretch(1, 1, 50)], now);
        }
        let orders = backlog.next(CHAT, now);
        assert_eq!(orders.len(), 1);
        let first = orders[0].0;
        assert_eq!(backlog.lose(first), [CHAT]);
        let orders = backlog.next(CHAT, now);
        assert_eq!(orders.len(), 1);
        assert_ne!(orders[0].0, first);
        assert_eq!(orders[0].1, [stretch(1, 1, 50)]);
        // The second one takes too long.
        assert_eq!(backlog.overdue(now), []);
        let late = now + PATIENCE;
        assert_eq!(backlog.wake(), Some(late));
        assert_eq!(backlog.overdue(late), [(CHAT, orders[0].0)]);
        backlog.lose(orders[0].0);
        assert_eq!(backlog.finish(CHAT), Some(false));
    }

    #[test]
    fn news_while_catching_up_are_only_counted_once() {
        let mut backlog = Backlog::default();
        let now = Instant::now();
        backlog.note(CHAT, peer(8), &[stretch(1, 1, 300)], now);
        backlog.next(CHAT, now);
        backlog.note(CHAT, peer(9), &[stretch(1, 1, 310)], now);
        backlog.note(CHAT, peer(9), &[stretch(1, 1, 310)], now);
        assert_eq!(backlog.tell(CHAT, now).unwrap().total, 310);
        // The rest has to wait for the beginning.
        assert_eq!(backlog.next(CHAT, now), []);
        // A hole in the middle of what is there.
        backlog.note(CHAT, peer(9), &[stretch(2, 5, 7)], now);
        assert_eq!(backlog.next(CHAT, now), [(peer(9), vec![stretch(2, 5, 7)])]);
    }
}
