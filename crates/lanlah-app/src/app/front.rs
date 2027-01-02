//! Who stands on the line of a large call.
//!
//! With forty people, there is not enough room for everybody, and nobody could read a name. So only
//! those stand there who matter right now: the user, whoever shares something, is heard or raises a
//! hand, and whoever may speak where not everybody may. All others are a number at the end.
//!
//! Nobody changes their place because of that. Whoever comes takes the place of somebody who matters
//! less, and the others stay where they are.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::order::{Right, RoleId};

use super::App;
use super::voice::Participant;
use crate::view;

/// The least room that somebody needs to be recognised, with their name below them.
const ROOM: f32 = 70.0;
/// So many stand there even in the smallest window.
const FEWEST: usize = 3;
/// For how long somebody still matters after they have said something.
const LATELY: Duration = Duration::from_secs(20);

/// How much somebody matters, the most important ones first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    Own,
    Shares,
    /// They are heard, or were a moment ago.
    Speaks,
    Raises,
    /// Not everybody may speak, but they may.
    MaySpeak,
    Leads,
    /// It is that long ago that they have said something.
    Spoke(Duration),
    Listens,
}

/// Who stands there, from where the line begins.
#[derive(Debug, Default)]
pub(crate) struct Front {
    place: Option<ConversationId>,
    people: Vec<PeerId>,
}

/// How many people a line of this width has room for.
pub(crate) fn room(width: f32) -> usize {
    ((width / ROOM) as usize).max(FEWEST)
}

/// Chooses so many of all, and leaves those where they are who stay. Everybody comes with how much
/// they matter, in the order in which they have joined.
fn choose(before: &[PeerId], all: &[(Weight, PeerId)], count: usize) -> Vec<PeerId> {
    let mut wanted: Vec<_> = all.iter().enumerate().collect();
    wanted.sort_by_key(|(joined, (weight, _))| (*weight, *joined));
    wanted.truncate(count);
    // Whoever is new comes in the order of joining.
    wanted.sort_by_key(|(joined, _)| *joined);
    let chosen: HashSet<PeerId> = wanted.iter().map(|(_, (_, peer))| *peer).collect();
    let known: HashSet<PeerId> = before.iter().copied().collect();
    let new = wanted.iter().map(|(_, (_, peer))| *peer);
    let mut new = new.filter(|peer| !known.contains(peer));
    let mut people: Vec<PeerId> = before
        .iter()
        .filter_map(|peer| {
            if chosen.contains(peer) {
                Some(*peer)
            } else {
                new.next()
            }
        })
        .collect();
    people.extend(new);
    people
}

impl App {
    /// Finds out who stands on the line of the open conversation.
    pub(super) fn arrange_front(&mut self) {
        let Some(place) = self.open else {
            self.front = Front::default();
            return;
        };
        let everybody = self.participants(place);
        let count = room(view::line_width(self));
        let hidden = if everybody.len() <= count {
            self.front = Front::default();
            HashSet::new()
        } else {
            let heard = self.voice.ears.heard();
            let weigh = |one: &Participant| (self.weigh(place, one.peer, &heard), one.peer);
            let all: Vec<_> = everybody.iter().map(weigh).collect();
            let before = Some(place) == self.front.place;
            let before = if before { &self.front.people[..] } else { &[] };
            // The number needs a place as well.
            let people = choose(before, &all, count - 1);
            let hidden = all.iter().map(|(_, peer)| *peer);
            let hidden = hidden.filter(|peer| !people.contains(peer)).collect();
            self.front = Front {
                place: Some(place),
                people,
            };
            hidden
        };
        self.voice.ears.listen_for(hidden);
    }

    fn weigh(
        &self,
        place: ConversationId,
        peer: PeerId,
        heard: &HashMap<PeerId, Instant>,
    ) -> Weight {
        if peer == self.me {
            return Weight::Own;
        }
        if self.show.of(peer).is_some() {
            return Weight::Shares;
        }
        let since = heard.get(&peer).map(Instant::elapsed);
        if since.is_some_and(|since| since < LATELY) {
            return Weight::Speaks;
        }
        if self.has_raised(place, peer) {
            return Weight::Raises;
        }
        let may = |right| self.may(place, peer, right);
        // Where everybody may speak, that says nothing about anybody.
        if self.is_class(place) && may(Right::Speak) && !may(Right::Mute) {
            return Weight::MaySpeak;
        }
        // Between two people, nobody leads the other one.
        let is_group = self.charter(place).is_some();
        if is_group && may(Right::Mute) {
            return Weight::Leads;
        }
        since.map_or(Weight::Listens, Weight::Spoke)
    }

    /// Whether only some people may speak in a conversation, as in a class.
    pub(crate) fn is_class(&self, place: ConversationId) -> bool {
        let charter = self.charter(place);
        let member = charter.and_then(|(charter, _)| charter.role(RoleId::MEMBER));
        member.is_some_and(|role| !role.rights.has(Right::Speak))
    }

    /// Everybody who stands on the line of a conversation, and how many others there are.
    pub(crate) fn front(&self, place: ConversationId) -> (Vec<Participant>, usize) {
        let mut everybody = self.participants(place);
        if self.front.place != Some(place) {
            return (everybody, 0);
        }
        let all = everybody.len();
        let position = |peer: PeerId| self.front.people.iter().position(|one| *one == peer);
        everybody.retain(|one| position(one.peer).is_some());
        everybody.sort_by_key(|one| position(one.peer));
        let hidden = all - everybody.len();
        (everybody, hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    /// A class: everybody listens, apart from some.
    fn class(special: &[(u8, Weight)]) -> Vec<(Weight, PeerId)> {
        let weight = |number| {
            let mut special = special.iter();
            special
                .find(|(who, _)| *who == number)
                .map_or(Weight::Listens, |(_, weight)| *weight)
        };
        (0..40)
            .map(|number| (weight(number), peer(number)))
            .collect()
    }

    fn numbers(people: &[PeerId]) -> Vec<u8> {
        people.iter().map(|peer| peer.as_bytes()[0]).collect()
    }

    #[test]
    fn whoever_matters_gets_a_place() {
        let all = class(&[(7, Weight::Own), (20, Weight::Raises), (33, Weight::Speaks)]);
        // There is still room for those who came first.
        assert_eq!(numbers(&choose(&[], &all, 6)), [0, 1, 2, 7, 20, 33]);
        assert_eq!(numbers(&choose(&[], &all, 2)), [7, 33]);
    }

    #[test]
    fn nobody_changes_their_place_for_somebody_else() {
        let first = class(&[(7, Weight::Own), (0, Weight::Leads)]);
        let before = choose(&[], &first, 5);
        assert_eq!(numbers(&before), [0, 1, 2, 3, 7]);
        // One of the others says something, and takes the place of the last one who matters less.
        let then = class(&[(7, Weight::Own), (0, Weight::Leads), (30, Weight::Speaks)]);
        let after = choose(&before, &then, 5);
        assert_eq!(numbers(&after), [0, 1, 2, 30, 7]);
        // They stay after that, until somebody else needs the place.
        let spoke = Weight::Spoke(Duration::from_secs(60));
        let later = class(&[(7, Weight::Own), (0, Weight::Leads), (30, spoke)]);
        assert_eq!(numbers(&choose(&after, &later, 5)), [0, 1, 2, 30, 7]);
        // With more room, others come behind them. With less, somebody goes.
        assert_eq!(numbers(&choose(&after, &later, 7)), [0, 1, 2, 30, 7, 3, 4]);
        assert_eq!(numbers(&choose(&after, &later, 3)), [0, 30, 7]);
    }

    #[test]
    fn there_is_room_for_somebody_in_any_window() {
        assert_eq!(room(576.0), 8);
        assert_eq!(room(100.0), FEWEST);
    }
}
