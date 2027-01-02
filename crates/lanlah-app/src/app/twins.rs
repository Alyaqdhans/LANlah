//! Tells people apart whose names are the same, or begin with the same letter.
//!
//! Salim and Sara are both an S. So a small second letter stands next to the large one: the first
//! one in which a name differs from all others that begin like it, or else the first one that
//! nobody has yet. If all of it is the same, there is a number instead, in the order in which
//! people have come. Everybody who has ever been in a conversation counts. So nothing changes for
//! the others when somebody goes, and it is the same on every computer.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::{Kind, fold};
use unicode_segmentation::UnicodeSegmentation;

use super::App;

/// What tells somebody apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    /// Another letter of their name.
    letter: Option<String>,
    /// Which one of all with this name they are. The first one is 1.
    number: Option<usize>,
}

impl Mark {
    /// What stands next to the large letter.
    pub(crate) fn sign(&self) -> String {
        let number = self.number.map(|number| number.to_string());
        let parts = self.letter.iter().chain(&number);
        parts.map(String::as_str).collect()
    }
}

/// Whoever needs something to be told apart.
type Marks = HashMap<PeerId, Mark>;

/// The letters of a name without anything else, as they are written and as they are compared.
fn letters(name: &str) -> Vec<(&str, String)> {
    let letters = name.graphemes(true);
    let letters = letters.filter(|letter| letter.chars().any(char::is_alphanumeric));
    letters.map(|letter| (letter, fold(letter))).collect()
}

/// Everybody who is called the same.
struct Name<'a> {
    letters: Vec<(&'a str, String)>,
    peers: Vec<PeerId>,
}

impl<'a> Name<'a> {
    /// The letters as they are compared.
    fn folded(&self) -> impl Iterator<Item = &String> {
        self.letters.iter().map(|(_, letter)| letter)
    }

    fn is(&self, letters: &[(&str, String)]) -> bool {
        self.folded().eq(letters.iter().map(|(_, letter)| letter))
    }

    /// The first letter in which it differs from all others.
    fn differs(&self, others: &[Self]) -> Option<&(&'a str, String)> {
        let differs = |(place, (_, own)): &(usize, &(&str, String))| {
            let others = others.iter().filter(|other| !other.is(&self.letters));
            let mut letters = others.map(|other| other.letters.get(*place));
            letters.all(|letter| letter.is_none_or(|(_, letter)| letter != own))
        };
        let mut letters = self.letters.iter().enumerate().skip(1);
        letters.find(differs).map(|(_, letter)| letter)
    }

    /// Whether somebody else is called like this, and has more to their name.
    fn begins_another(&self, others: &[Self]) -> bool {
        let mut others = others.iter().filter(|other| !other.is(&self.letters));
        others.any(|other| {
            let same = self.folded().zip(other.folded()).filter(|(a, b)| a == b);
            same.count() == self.letters.len()
        })
    }
}

/// Finds a letter for each of several names that begin with the same one. At most one of them
/// stays without, because it is the beginning of another one.
fn signs(names: &[Name<'_>]) -> Vec<Option<String>> {
    // Those who share a name have numbers.
    let shared = names.iter().filter(|name| name.peers.len() > 1);
    let numbers = shared.flat_map(|name| 1..=name.peers.len());
    let mut taken: HashSet<String> = numbers.map(|number| number.to_string()).collect();
    let mut signs = vec![None; names.len()];
    let mut later = Vec::new();
    let mut is_one_plain = false;
    for (index, name) in names.iter().enumerate() {
        match name.differs(names) {
            Some((letter, folded)) if taken.insert(folded.clone()) => {
                signs[index] = Some((*letter).to_owned());
            }
            None if !is_one_plain && name.begins_another(names) => is_one_plain = true,
            // Somebody else has got that letter, or there is none.
            _ => later.push(index),
        }
    }
    for index in later {
        let mut letters = names[index].letters.iter().skip(1);
        let free = letters.find(|(_, folded)| taken.insert(folded.clone()));
        let sign = free.map(|(letter, _)| (*letter).to_owned());
        // With so many of them, a letter of the name may not be enough.
        let number = || (2..).map(|number: usize| number.to_string());
        signs[index] = sign.or_else(|| number().find(|number| taken.insert(number.clone())));
    }
    signs
}

/// Finds out what tells people apart, who come in the order in which they have joined. Without
/// `has_letters`, only those get something who are called the same.
fn marks<'a>(people: impl IntoIterator<Item = (PeerId, &'a str)>, has_letters: bool) -> Marks {
    let mut alike: BTreeMap<String, Vec<Name<'a>>> = BTreeMap::new();
    for (peer, name) in people {
        let letters = letters(name);
        // Without any letter, there is nothing that could be compared.
        let Some((_, first)) = letters.first() else {
            continue;
        };
        let names = alike.entry(first.clone()).or_default();
        if let Some(known) = names.iter_mut().find(|known| known.is(&letters)) {
            known.peers.push(peer);
        } else {
            let peers = vec![peer];
            names.push(Name { letters, peers });
        }
    }
    let mut marks = Marks::new();
    for names in alike.values() {
        let signs = if has_letters && names.len() > 1 {
            signs(names)
        } else {
            vec![None; names.len()]
        };
        // If there is only one name that several people have, a number says enough about them.
        let shared = names.iter().filter(|name| name.peers.len() > 1).count();
        for (name, sign) in names.iter().zip(signs) {
            let is_shared = name.peers.len() > 1;
            let letter = sign.filter(|_| !is_shared || shared > 1);
            for (index, peer) in name.peers.iter().enumerate() {
                let mark = Mark {
                    letter: letter.clone(),
                    number: is_shared.then_some(index + 1),
                };
                if mark != Mark::default() {
                    marks.insert(*peer, mark);
                }
            }
        }
    }
    marks
}

/// What is known about that, until somebody gets another name.
#[derive(Debug, Default)]
pub(super) struct Twins(RefCell<HashMap<Option<ConversationId>, Rc<Marks>>>);

impl Twins {
    /// Somebody has come, or is called something else.
    pub(super) fn forget(&mut self) {
        self.0.get_mut().clear();
    }
}

impl App {
    /// What tells people apart in a conversation, or among everybody this computer knows.
    fn marks(&self, place: Option<ConversationId>) -> Rc<Marks> {
        let known = self.twins.0.borrow().get(&place).map(Rc::clone);
        known.unwrap_or_else(|| {
            let marks = Rc::new(self.find_marks(place));
            self.twins.0.borrow_mut().insert(place, Rc::clone(&marks));
            marks
        })
    }

    fn find_marks(&self, place: Option<ConversationId>) -> Marks {
        let everybody = match place {
            Some(place) => {
                let chat = self.chats.get(&place);
                chat.map_or_else(Vec::new, |chat| chat.info.everybody.clone())
            }
            None => self.everybody(),
        };
        let names: Vec<_> = everybody
            .into_iter()
            .map(|peer| (peer, self.plain_name(peer)))
            .collect();
        let names = names.iter().map(|(peer, name)| (*peer, name.as_str()));
        // In a list, all of the name stands next to the letter anyway.
        marks(names, place.is_some())
    }

    /// Everybody this computer knows. Whoever is in a large group, such as a class, comes first and
    /// in its order, so that they have the same number everywhere.
    fn everybody(&self) -> Vec<PeerId> {
        let chats = self.chats.values();
        let mut groups: Vec<_> = chats
            .filter(|chat| matches!(chat.info.kind, Kind::Group { .. }))
            .map(|chat| (Reverse(chat.info.everybody.len()), chat.info.id))
            .collect();
        groups.sort_unstable();
        let members = groups.iter().filter_map(|(_, id)| self.chats.get(id));
        let members = members.flat_map(|chat| chat.info.everybody.iter().copied());
        let mut others: Vec<_> = self.people.keys().copied().collect();
        others.sort_unstable();
        let mut known = HashSet::new();
        members
            .chain([self.me])
            .chain(others)
            .filter(|peer| known.insert(*peer))
            .collect()
    }

    /// What tells somebody apart in a conversation, or among everybody this computer knows.
    pub(crate) fn mark(
        &self,
        place: impl Into<Option<ConversationId>>,
        peer: PeerId,
    ) -> Option<Mark> {
        self.marks(place.into()).get(&peer).cloned()
    }

    /// What somebody is called among everybody. If others are called the same, a number says which
    /// one it is.
    pub(crate) fn name(&self, peer: PeerId) -> String {
        self.name_in(None, peer)
    }

    /// The same in a conversation, where everybody sees the same number.
    pub(crate) fn name_in(&self, place: impl Into<Option<ConversationId>>, peer: PeerId) -> String {
        numbered(self.plain_name(peer), self.mark(place, peer).as_ref())
    }

    /// The number of the user among all in a conversation who are called the same, and how many of
    /// them there are.
    pub(super) fn own_number(&self, place: ConversationId) -> Option<(usize, usize)> {
        let own = self.marks(Some(place)).get(&self.me)?.number?;
        let name = letters(&self.settings.profile.name);
        let name = Name {
            letters: name,
            peers: Vec::new(),
        };
        let chat = self.chats.get(&place)?;
        let everybody = chat.info.everybody.iter();
        let same = everybody.filter(|peer| name.is(&letters(&self.plain_name(**peer))));
        Some((own, same.count()))
    }
}

/// A name, and which one of all with this name it is.
fn numbered(name: String, mark: Option<&Mark>) -> String {
    match mark.and_then(|mark| mark.number) {
        Some(number) => format!("{name} {number}"),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What stands next to the letter of everybody, who are called that and come in this order.
    fn signs(names: &[&str]) -> Vec<String> {
        let peer = |index: usize| PeerId::from_bytes([index as u8; 32]);
        let people = names.iter().enumerate();
        let marks = marks(people.map(|(index, name)| (peer(index), *name)), true);
        let sign = |index| marks.get(&peer(index)).map_or(String::new(), Mark::sign);
        (0..names.len()).map(sign).collect()
    }

    #[test]
    fn the_first_letter_that_differs_tells_people_apart() {
        assert_eq!(signs(&["Salim", "Sara"]), ["l", "r"]);
        assert_eq!(signs(&["Salim", "Sara", "Maya"]), ["l", "r", ""]);
        assert_eq!(signs(&["Salim", "Salma", "Sara"]), ["i", "m", "r"]);
        assert_eq!(signs(&["Ahmed Khalid", "Ahmed Said"]), ["K", "S"]);
        // It is a letter of their name as they write it, and not as it is compared.
        assert_eq!(signs(&["SALIM", "sara"]), ["L", "r"]);
        assert_eq!(signs(&["أحمد", "أمل", "إيمان"]), ["ح", "م", "ي"]);
    }

    #[test]
    fn whoever_is_called_like_a_part_of_somebody_else_stays_plain() {
        assert_eq!(signs(&["Sara", "Sara K"]), ["", "K"]);
        assert_eq!(signs(&["Sara K", "Sara", "Salim"]), ["K", "", "l"]);
        assert_eq!(signs(&["S", "Salim"]), ["", "a"]);
    }

    #[test]
    fn the_same_name_gets_a_number_in_the_order_of_joining() {
        assert_eq!(signs(&["Ahmed", "Amal", "Ahmed"]), ["1", "m", "2"]);
        // Nobody sees a difference between these.
        assert_eq!(signs(&["Ahmed", "ahmed ", "AHMED"]), ["1", "2", "3"]);
        assert_eq!(signs(&["أحمد", "احمد"]), ["1", "2"]);
        assert_eq!(signs(&["🎮", "🎮", ""]), ["", "", ""]);
    }

    #[test]
    fn several_names_that_people_share_are_told_apart_as_well() {
        let names = ["Ahmed", "Ali", "Ahmed", "Ali", "Amal"];
        assert_eq!(signs(&names), ["h1", "l1", "h2", "l2", "m"]);
        // In a list, where their names stand next to the letters, numbers are enough.
        let peers = [1, 2, 3].map(|number| PeerId::from_bytes([number; 32]));
        let people = peers.into_iter().zip(["Ahmed", "Ahmed", "Amal"]);
        let marks = marks(people, false);
        let sign = |peer| marks.get(peer).map_or(String::new(), Mark::sign);
        assert_eq!(peers.each_ref().map(sign), ["1", "2", ""]);
    }

    #[test]
    fn nobody_has_the_same_sign_as_somebody_else() {
        // Sali and Siam both differ from all others with an i.
        assert_eq!(signs(&["Sali", "Sala", "Siam"]), ["i", "a", "m"]);
        // No letter of Sami is at a place where nobody else has it, so it is the next one.
        let names = ["Sam", "Sami", "Sal", "Salim"];
        assert_eq!(signs(&names), ["", "a", "l", "m"]);
        let names = [
            "Salim", "Salma", "Sara", "Said", "Saif", "Sami", "Samir", "Saleh", "Sultan", "Suad",
            "Sana", "Safa", "Saud", "Salem", "Sara", "Sulaiman", "Saif Ali", "Shams", "Shaima",
        ];
        let signs = signs(&names);
        let mut all = HashSet::new();
        for (name, sign) in names.iter().zip(&signs) {
            assert!(all.insert(sign.clone()), "{name}: {sign} in {signs:?}");
        }
    }

    #[test]
    fn whoever_comes_later_changes_nothing_for_those_with_other_letters() {
        let before = signs(&["Salim", "Sara", "Maya", "Omar"]);
        let after = signs(&["Salim", "Sara", "Maya", "Omar", "Mona"]);
        assert_eq!(before[..2], after[..2]);
        assert_eq!(after[2..], ["a", "", "o"]);
    }
}
