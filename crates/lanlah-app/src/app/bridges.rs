//! Ways between people in different networks that lead through this computer.
//!
//! The engine asks whenever two of them would like to reach each other. The question unfolds below
//! the letter of one of them and goes away by itself, without deciding anything. A mark stays, and
//! brings it back. If more people are waiting, it is still one question for all of them, and
//! nobody has to answer it over and over again: from the second time on, the answer can hold for
//! everybody.

use std::time::Duration;

use iced::Task;
use lanlah_engine::settings::Bridging;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Bridge, Command};

use super::{App, Message};
use crate::ui::i18n::{self, Phrase};

/// For how long a question stays if nobody looks at it.
pub(crate) const STAYS: Duration = Duration::from_secs(20);

/// Two people, the one with the lower identity first.
pub(crate) type Pair = (PeerId, PeerId);

/// How the user answers a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    /// Hands everything on from now on.
    Connect,
    /// The same as long as LANlah runs.
    Once,
    Refuse,
}

/// What the user does about two people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Unfolds what there is to say about them, or folds it up again.
    Show(Pair),
    /// Unfolds it in any case.
    Open(Pair),
    /// It has been there for long enough.
    Fold,
    /// Answers for everybody who is waiting.
    Reply(Reply),
    /// Whether that is going to hold for everybody, so that nobody asks again.
    Settle(bool),
    /// Does not hand anything on between them any more.
    Stop(Pair),
    /// Changes in the settings what holds for them.
    Decide(Pair, bool),
    /// Asks again the next time.
    Forget(Pair),
}

/// What is unfolded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) between: Pair,
    /// Whether it folds up by itself, because nobody has asked for it.
    pub(crate) passes: bool,
}

/// All of them.
#[derive(Debug, Default)]
pub(crate) struct Bridges {
    all: Vec<Bridge>,
    pub(crate) shown: Option<Shown>,
    /// Whether the next answer holds for everybody.
    pub(crate) is_last: bool,
    /// How often something was unfolded.
    pub(crate) count: u64,
}

impl Bridges {
    /// What there is between two people.
    pub(crate) fn get(&self, between: Pair) -> Option<&Bridge> {
        self.all.iter().find(|bridge| bridge.between == between)
    }

    /// Everybody who waits for an answer.
    pub(crate) fn waiting(&self) -> Vec<Pair> {
        let waiting = self.all.iter().filter(|bridge| bridge.record.is_none());
        waiting.map(|bridge| bridge.between).collect()
    }

    /// The first one that somebody has to do with. Questions come before anything else.
    pub(crate) fn of(&self, peer: PeerId) -> Option<&Bridge> {
        let theirs = |bridge: &&Bridge| [bridge.between.0, bridge.between.1].contains(&peer);
        let mut theirs: Vec<&Bridge> = self.all.iter().filter(theirs).collect();
        theirs.sort_by_key(|bridge| bridge.record.is_some());
        theirs.first().copied()
    }

    fn show(&mut self, between: Pair, passes: bool) {
        self.shown = Some(Shown { between, passes });
        self.count += 1;
    }

    /// Takes in what the engine says. Returns whom it asks about, unless there was a question
    /// already. Then it is also about them.
    fn hear(&mut self, all: Vec<Bridge>) -> Option<Pair> {
        let was_waiting = !self.waiting().is_empty();
        let new = all.iter().filter(|bridge| bridge.record.is_none());
        let new = new
            .map(|bridge| bridge.between)
            .find(|between| self.get(*between).is_none());
        self.all = all;
        self.is_last &= !self.waiting().is_empty();
        if let Some(shown) = self.shown {
            self.shown = self.get(shown.between).map(|_| shown);
        }
        if let (Some(between), None) = (new, self.shown) {
            self.show(between, true);
        }
        new.filter(|_| !was_waiting)
    }
}

impl App {
    pub(super) fn hear_bridges(&mut self, all: Vec<Bridge>) -> Task<Message> {
        match self.bridges.hear(all) {
            Some(between) => {
                // Whoever looks at LANlah sees it below one of their letters.
                let text = self.tell_apart(&self.bridges.waiting());
                self.tell_aside(text, Some(Message::Bridge(Action::Open(between))));
                Task::none()
            }
            None => Task::none(),
        }
    }

    /// Who cannot reach whom: two people by name, or everybody whom it is about.
    pub(crate) fn tell_apart(&self, waiting: &[Pair]) -> String {
        let lang = self.ui.lang;
        if let [(a, b)] = waiting {
            return i18n::tell(lang, Phrase::BridgeTitle, &self.name(*a), &self.name(*b));
        }
        let mut people: Vec<PeerId> = waiting.iter().flat_map(|(a, b)| [*a, *b]).collect();
        people.sort_unstable();
        people.dedup();
        let mut names: Vec<String> = people.into_iter().map(|peer| self.name(peer)).collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        let names = i18n::everybody(lang, &names);
        let text = self.ui.say(Phrase::BridgeSeveral).replace("{a}", &names);
        i18n::in_order(lang, &text)
    }

    /// Pretends something about the first two people who are connected, for pictures.
    #[cfg(feature = "remote")]
    pub(super) fn imagine_apart(&mut self, what: &str) -> Task<Message> {
        use std::sync::Arc;

        use lanlah_engine::{Record, Second, Traffic};

        let mut people: Vec<_> = self.people.values_mut().collect();
        people.retain(|person| person.connection.is_some());
        people.sort_by_cached_key(|person| person.profile.name.clone());
        let [first, second, ..] = &mut people[..] else {
            return Task::none();
        };
        let pair = |a: PeerId, b: PeerId| (a.min(b), a.max(b));
        let between = pair(first.id, second.id);
        let record = match what {
            "through" => {
                if let Some(connection) = &mut first.connection {
                    connection.through = Some(second.id);
                }
                return Task::none();
            }
            "open" => {
                let passed = |passed| Traffic {
                    passed,
                    ..Traffic::default()
                };
                let mut second = Second::default();
                (second.up, second.down) = (passed(140_000), passed(12_000));
                Some(Arc::new(Record::imagined([second; 6])))
            }
            "ask" => None,
            // Two of them are in the same network, and the third one is in another one.
            "several" => {
                let third = people.get(2).map_or(between.1, |person| person.id);
                let pairs = [between, pair(people[0].id, third)];
                let ask = |between| Bridge {
                    between,
                    record: None,
                };
                return self.hear_bridges(pairs.map(ask).to_vec());
            }
            _ => return self.hear_bridges(Vec::new()),
        };
        self.hear_bridges(vec![Bridge { between, record }])
    }

    pub(super) fn cross(&mut self, action: Action) -> Task<Message> {
        let network = &mut self.settings.network;
        match action {
            Action::Show(between) => {
                let shown = self.bridges.shown.map(|shown| shown.between);
                if shown == Some(between) {
                    self.bridges.shown = None;
                } else {
                    self.bridges.show(between, false);
                }
                return Task::none();
            }
            Action::Open(between) => {
                self.bridges.show(between, false);
                return Task::none();
            }
            Action::Fold => {
                self.bridges.shown = None;
                return Task::none();
            }
            Action::Settle(is_last) => {
                self.bridges.is_last = is_last;
                return Task::none();
            }
            Action::Reply(reply) => self.answer_for_others(reply),
            Action::Stop((a, b)) => {
                self.bridges.shown = None;
                network.set_bridge(a, b, Some(false));
                // Whatever was allowed only for now ends as well.
                self.send(Command::Bridge((a, b), false));
            }
            Action::Decide((a, b), allows) => {
                network.set_bridge(a, b, Some(allows));
                self.send(Command::Bridge((a, b), allows));
            }
            Action::Forget((a, b)) => network.set_bridge(a, b, None),
        }
        self.send(Command::Configure(Box::new(self.settings.clone())));
        self.refocus()
    }

    fn answer_for_others(&mut self, reply: Reply) {
        let waiting = self.bridges.waiting();
        let is_last = std::mem::take(&mut self.bridges.is_last);
        let network = &mut self.settings.network;
        network.bridging_asked = true;
        match (reply, is_last) {
            (Reply::Refuse, true) => network.bridging = Bridging::Never,
            (Reply::Connect | Reply::Once, true) => network.bridging = Bridging::Always,
            (Reply::Once, false) => {
                for between in &waiting {
                    self.send(Command::Bridge(*between, true));
                }
            }
            (Reply::Connect | Reply::Refuse, false) => {
                for (a, b) in &waiting {
                    network.set_bridge(*a, *b, Some(reply == Reply::Connect));
                }
            }
        }
        // What has come of it takes the place of the question for a moment.
        self.bridges.shown = None;
        if let Some(first) = waiting.first().filter(|_| reply != Reply::Refuse) {
            self.bridges.show(*first, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn pair(a: u8, b: u8) -> Pair {
        (PeerId::from_bytes([a; 32]), PeerId::from_bytes([b; 32]))
    }

    fn bridge(between: Pair, is_open: bool) -> Bridge {
        Bridge {
            between,
            record: is_open.then(Arc::default),
        }
    }

    #[test]
    fn a_question_unfolds_once() {
        let mut bridges = Bridges::default();
        let (first, second) = (pair(1, 2), pair(1, 3));
        assert_eq!(bridges.hear(vec![bridge(first, false)]), Some(first));
        let shown = bridges.shown.unwrap();
        assert!(shown.between == first && shown.passes);
        // It is about the next one as well then, and nobody is told twice.
        let both = vec![bridge(first, false), bridge(second, false)];
        assert_eq!(bridges.hear(both), None);
        assert_eq!(bridges.shown.unwrap().between, first);
        assert_eq!(bridges.waiting(), [first, second]);
        bridges.shown = None;
        assert_eq!(
            bridges.hear(vec![bridge(first, false), bridge(second, false)]),
            None
        );
        assert_eq!(bridges.shown, None);
    }

    #[test]
    fn it_goes_with_the_people() {
        let mut bridges = Bridges::default();
        bridges.hear(vec![bridge(pair(1, 2), false)]);
        assert_eq!(bridges.hear(Vec::new()), None);
        assert_eq!(bridges.shown, None);
    }

    #[test]
    fn whoever_is_not_asked_any_more_has_not_answered() {
        let mut bridges = Bridges::default();
        bridges.hear(vec![bridge(pair(1, 2), false), bridge(pair(3, 4), true)]);
        bridges.is_last = true;
        bridges.hear(vec![bridge(pair(1, 2), false)]);
        assert!(bridges.is_last);
        // They are gone, so the next question begins with nothing.
        bridges.hear(vec![bridge(pair(3, 4), true)]);
        assert!(!bridges.is_last && bridges.waiting().is_empty());
    }

    #[test]
    fn questions_come_first() {
        let mut bridges = Bridges::default();
        let (open, asked) = (pair(1, 2), pair(1, 3));
        bridges.hear(vec![bridge(open, true), bridge(asked, false)]);
        let between = |peer: PeerId| bridges.of(peer).map(|bridge| bridge.between);
        assert_eq!(between(open.0), Some(asked));
        assert_eq!(between(open.1), Some(open));
        assert_eq!(between(PeerId::from_bytes([9; 32])), None);
    }
}
