//! Keys that are held together.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::Key;

/// Keys that change what others do. It does not matter on which side of the keyboard they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    /// None of them.
    pub const NONE: Self = Self(0);
    /// Ctrl.
    pub const CONTROL: Self = Self(1);
    /// Alt, or Option on a Mac.
    pub const ALT: Self = Self(2);
    /// Shift.
    pub const SHIFT: Self = Self(4);
    /// The key with the sign of the system.
    pub const SYSTEM: Self = Self(8);

    /// All of them with what they are stored as and what is printed on them.
    const ALL: [(Self, &'static str, &'static str); 4] = [
        (Self::CONTROL, "Control", "Ctrl"),
        (
            Self::ALT,
            "Alt",
            if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            },
        ),
        (Self::SHIFT, "Shift", "Shift"),
        (
            Self::SYSTEM,
            "System",
            if cfg!(target_os = "macos") {
                "Cmd"
            } else if cfg!(windows) {
                "Win"
            } else {
                "Super"
            },
        ),
    ];

    /// These and others.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether all of the others are among these.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// One by one.
    pub fn iter(self) -> impl Iterator<Item = Self> {
        let all = Self::ALL.into_iter().map(|(one, ..)| one);
        all.filter(move |one| self.contains(*one))
    }
}

/// A key together with those that have to be held at the same time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Chord {
    /// What has to be held as well.
    pub modifiers: Modifiers,
    /// The key itself.
    pub key: Key,
}

impl Chord {
    /// What is printed on the keys.
    #[must_use]
    pub fn label(self) -> String {
        let modifiers = Modifiers::ALL.into_iter();
        let held = modifiers.filter(|(one, ..)| self.modifiers.contains(*one));
        let labels = held.map(|(_, _, label)| label);
        let labels: Vec<_> = labels.chain([self.key.label()]).collect();
        labels.join(" + ")
    }

    /// Whether somebody who holds the other keys holds these as well, but means the others.
    pub(crate) fn is_part_of(self, other: Self) -> bool {
        self.key == other.key
            && self.modifiers != other.modifiers
            && other.modifiers.contains(self.modifiers)
    }
}

impl From<Key> for Chord {
    fn from(key: Key) -> Self {
        Self {
            modifiers: Modifiers::default(),
            key,
        }
    }
}

/// This is not the name of any keys.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("there are no keys called {0:?}")]
pub struct NotAChord(String);

impl FromStr for Chord {
    type Err = NotAChord;

    fn from_str(text: &str) -> Result<Self, NotAChord> {
        let unknown = || NotAChord(text.to_owned());
        let mut names: Vec<_> = text.split('+').map(str::trim).collect();
        let key = names.pop().and_then(Key::from_name).ok_or_else(unknown)?;
        let mut modifiers = Modifiers::default();
        for name in names {
            let mut all = Modifiers::ALL.into_iter();
            let (one, ..) = all.find(|(_, own, _)| *own == name).ok_or_else(unknown)?;
            modifiers = modifiers.with(one);
        }
        Ok(Self { modifiers, key })
    }
}

impl TryFrom<String> for Chord {
    type Error = NotAChord;

    fn try_from(text: String) -> Result<Self, NotAChord> {
        text.parse()
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (one, name, _) in Modifiers::ALL {
            if self.modifiers.contains(one) {
                write!(f, "{name}+")?;
            }
        }
        write!(f, "{:?}", self.key)
    }
}

impl From<Chord> for String {
    fn from(chord: Chord) -> Self {
        chord.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: Modifiers = Modifiers::CONTROL.with(Modifiers::SHIFT);

    #[test]
    fn they_are_stored_by_name() {
        let chord = Chord {
            modifiers: BOTH,
            key: Key::KeyM,
        };
        assert_eq!(chord.to_string(), "Control+Shift+KeyM");
        assert_eq!("Control+Shift+KeyM".parse(), Ok(chord));
        assert_eq!("Shift + Control + KeyM".parse(), Ok(chord));
        assert_eq!(chord.label(), "Ctrl + Shift + M");
        let stored = serde_json::to_string(&chord).unwrap();
        assert_eq!(serde_json::from_str::<Chord>(&stored).unwrap(), chord);
        // That is how versions before 0.6 stored the key to talk.
        assert_eq!("ControlRight".parse(), Ok(Chord::from(Key::ControlRight)));
        for wrong in ["", "Control+", "Hyper+KeyM", "KeyM+Control", "Escape"] {
            assert_eq!(wrong.parse::<Chord>(), Err(NotAChord(wrong.to_owned())));
        }
    }

    #[test]
    fn more_keys_mean_something_else() {
        let few = Chord::from(Key::KeyM);
        let many = Chord {
            modifiers: BOTH,
            ..few
        };
        assert!(few.is_part_of(many) && !many.is_part_of(few) && !few.is_part_of(few));
        assert!(!few.is_part_of(Chord::from(Key::KeyN)));
        assert_eq!(BOTH.iter().count(), 2);
    }
}
