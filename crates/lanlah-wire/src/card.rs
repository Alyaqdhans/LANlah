//! Messages that a plugin draws, such as a list to tick or a game.
//!
//! A [`Card`] travels with an ordinary message. Whoever does not have its plugin, or an older
//! version, sees the text of that message. What others do with it are [moves](crate::op::Body::Moved),
//! signed operations like everything else. Nobody but the plugin knows what they mean: it goes
//! through all of them in their order, so everybody who has it comes to the same result.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::id::PeerId;

/// Longest name of a plugin, or of a kind of cards, in characters.
pub const MAX_PLUGIN_NAME: usize = 40;
/// The most that a plugin can write on a card, in bytes.
pub const MAX_CARD: usize = 16 * 1024;
/// The most that one move can say, in bytes.
pub const MAX_MOVE: usize = 1024;

/// Whether a plugin, or a kind of its cards, can have this name: small letters, digits and
/// hyphens in between.
#[must_use]
pub fn is_plugin_name(name: &str) -> bool {
    let is_allowed = |letter: char| matches!(letter, 'a'..='z' | '0'..='9' | '-');
    (1..=MAX_PLUGIN_NAME).contains(&name.len())
        && name.chars().all(is_allowed)
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// Which plugin it is. Two authors can use the same name without knowing about each other.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PluginId {
    /// The key with which its author signs it. It is one for plugins and has nothing to do with
    /// the author as a person.
    pub author: PeerId,
    /// What its author calls it, see [`is_plugin_name`].
    pub name: String,
}

impl fmt::Display for PluginId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.author)
    }
}

/// The name of a plugin cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("this is not the name of a plugin")]
pub struct BadPluginId;

impl FromStr for PluginId {
    type Err = BadPluginId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (name, author) = text.split_once('@').ok_or(BadPluginId)?;
        let author = author.parse().map_err(|_rejected| BadPluginId)?;
        is_plugin_name(name)
            .then(|| Self {
                author,
                name: name.to_owned(),
            })
            .ok_or(BadPluginId)
    }
}

/// What a plugin draws instead of the text of a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// Who can draw it.
    pub plugin: PluginId,
    /// Which of its kinds of cards it is.
    pub kind: String,
    /// What it says. Only the plugin knows how to read that.
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

impl Card {
    pub(crate) fn is_within_limits(&self) -> bool {
        is_plugin_name(&self.plugin.name)
            && is_plugin_name(&self.kind)
            && self.data.len() <= MAX_CARD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_plain() {
        for good in ["dice", "four-in-a-row", "7", &"a".repeat(MAX_PLUGIN_NAME)] {
            assert!(is_plugin_name(good), "{good}");
        }
        let long = "a".repeat(MAX_PLUGIN_NAME + 1);
        for bad in ["", "Dice", "a b", "-a", "a-", "نرد", "../x", "a.b", &long] {
            assert!(!is_plugin_name(bad), "{bad}");
        }
    }

    #[test]
    fn plugins_have_a_name_and_an_author() {
        let plugin = PluginId {
            author: PeerId::from_bytes([7; 32]),
            name: "dice".into(),
        };
        let text = plugin.to_string();
        assert!(text.starts_with("dice@"), "{text}");
        assert_eq!(text.parse(), Ok(plugin));
        for bad in ["dice", "dice@", "Dice@0707", "@0707", "dice@xyz"] {
            assert_eq!(bad.parse::<PluginId>(), Err(BadPluginId), "{bad}");
        }
    }
}
