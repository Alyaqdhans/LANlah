//! Ways between people in different networks that lead through this computer.
//!
//! The engine asks whenever two of them would like to reach each other. The question unfolds below
//! the letter of one of them and goes away by itself, without deciding anything. A mark stays, and
//! brings it back.

use std::time::Duration;

use iced::Task;
use lanlah_engine::wire::id::PeerId;
use lanlah_engine::{Bridge, Command};

use super::{App, Message};
use crate::ui::i18n::{self, Phrase};

/// For how long a question stays if nobody looks at it.
pub(crate) const STAYS: Duration = Duration::from_secs(20);

/// Two people, the one with the lower identity first.
pub(crate) type Pair = (PeerId, PeerId);

/// What the user does about two people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    /// Unfolds what there is to say about them, or folds it up again.
    Show(Pair),
    /// Unfolds it in any case.
    Open(Pair),
    /// It has been there for long enough.
    Fold,
    /// Hands everything on between them from now on, or as long as LANlah runs.
    Allow(Pair),
    AllowOnce(Pair),
    /// Does not, or not any more.
    Refuse(Pair),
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
    /// How often something was unfolded.
    pub(crate) count: u64,
}

impl Bridges {
    /// What there is between two people.
    pub(crate) fn get(&self, between: Pair) -> Option<&Bridge> {
        self.all.iter().find(|bridge| bridge.between == between)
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

    /// Takes in what the engine says. Returns whom it asks about for the first time.
    fn hear(&mut self, all: Vec<Bridge>) -> Option<Pair> {
        let new = all.iter().filter(|bridge| bridge.record.is_none());
        let new = new
            .map(|bridge| bridge.between)
            .find(|between| self.get(*between).is_none());
        self.all = all;
        if let Some(shown) = self.shown {
            self.shown = self.get(shown.between).map(|_| shown);
        }
        if let (Some(between), None) = (new, self.shown) {
            self.show(between, true);
        }
        new
    }
}

impl App {
    pub(super) fn hear_bridges(&mut self, all: Vec<Bridge>) -> Task<Message> {
        match self.bridges.hear(all) {
            Some((a, b)) => {
                // Whoever looks at LANlah sees it below one of their letters.
                let (a_name, b_name) = (self.name(a), self.name(b));
                let text = i18n::tell(self.ui.lang, Phrase::BridgeTitle, &a_name, &b_name);
                self.tell_aside(text, Some(Message::Bridge(Action::Open((a, b)))));
                Task::none()
            }
            None => Task::none(),
        }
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
        let between = (first.id.min(second.id), first.id.max(second.id));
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
            // What has come of it takes the place of the question for a moment.
            Action::AllowOnce(between) => {
                self.bridges.show(between, true);
                self.send(Command::Bridge(between, true));
                return self.refocus();
            }
            Action::Allow(between) => {
                self.bridges.show(between, true);
                network.set_bridge(between.0, between.1, Some(true));
            }
            Action::Refuse((a, b)) => {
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
        // Another one waits behind its mark.
        let both = vec![bridge(first, false), bridge(second, false)];
        assert_eq!(bridges.hear(both), Some(second));
        assert_eq!(bridges.shown.unwrap().between, first);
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
