//! What a plugin can only do if the user allows it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use lanlah_engine::wire::id::ConversationId;
use serde::{Deserialize, Serialize};

/// Something that has to be allowed, one by one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Need {
    /// See who there is, what they are called and whether they are around.
    People,
    /// See the conversations of the user and who is in them.
    Chats,
    /// Start and change groups, bring people in or remove them.
    Groups,
    /// Read messages.
    Read,
    /// Write, change and delete messages as the user.
    Write,
    /// See who talks, join, leave and mute.
    Voice,
    /// See who shows something, watch it, and end what the user shows.
    Shows,
    /// Read files that were sent, and send some.
    Files,
    /// Tell the user something while they do something else.
    Notify,
    /// Put something onto the clipboard. Nothing can read it.
    Clipboard,
    /// See and change all settings.
    Settings,
    /// Talk to certain servers on the internet.
    Web,
    /// Look at what the user is about to send, and change it.
    ChangeSent,
    /// Change how messages are shown to the user.
    ChangeShown,
    /// Change the voice of the user, for instance to remove noise.
    OwnVoice,
}

impl Need {
    /// All of them.
    pub const ALL: [Self; 15] = [
        Self::People,
        Self::Chats,
        Self::Groups,
        Self::Read,
        Self::Write,
        Self::Voice,
        Self::Shows,
        Self::Files,
        Self::Notify,
        Self::Clipboard,
        Self::Settings,
        Self::Web,
        Self::ChangeSent,
        Self::ChangeShown,
        Self::OwnVoice,
    ];

    /// How it is called in a `plugin.toml`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::People => "people",
            Self::Chats => "chats",
            Self::Groups => "groups",
            Self::Read => "read",
            Self::Write => "write",
            Self::Voice => "voice",
            Self::Shows => "shows",
            Self::Files => "files",
            Self::Notify => "notify",
            Self::Clipboard => "clipboard",
            Self::Settings => "settings",
            Self::Web => "web",
            Self::ChangeSent => "change-sent",
            Self::ChangeShown => "change-shown",
            Self::OwnVoice => "own-voice",
        }
    }

    /// Whether the user can allow it for some conversations only.
    #[must_use]
    pub const fn is_by_chat(self) -> bool {
        matches!(
            self,
            Self::Read | Self::Write | Self::ChangeSent | Self::ChangeShown
        )
    }

    /// Whether other programs can ask for it. The rest only makes sense for a plugin.
    #[must_use]
    pub const fn is_for_programs(self) -> bool {
        !matches!(
            self,
            Self::Web | Self::ChangeSent | Self::ChangeShown | Self::OwnVoice
        )
    }
}

impl fmt::Display for Need {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How far something is allowed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Extent {
    /// Everywhere, or nowhere.
    Everywhere(bool),
    /// Only in these conversations.
    Some(BTreeSet<String>),
}

/// What the user has allowed. Whatever is missing is not allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Grants(BTreeMap<Need, Extent>);

impl Grants {
    /// All of these, everywhere.
    pub fn of(needs: impl IntoIterator<Item = Need>) -> Self {
        let all = needs.into_iter();
        Self(all.map(|need| (need, Extent::Everywhere(true))).collect())
    }

    /// Changes how far something is allowed.
    pub fn set(&mut self, need: Need, extent: Extent) {
        self.0.insert(need, extent);
    }

    /// How far something is allowed.
    #[must_use]
    pub fn extent(&self, need: Need) -> &Extent {
        self.0.get(&need).unwrap_or(&Extent::Everywhere(false))
    }

    /// Whether the user has ever decided about it.
    #[must_use]
    pub fn is_known(&self, need: Need) -> bool {
        self.0.contains_key(&need)
    }

    /// Whether it is allowed at least somewhere.
    #[must_use]
    pub fn has(&self, need: Need) -> bool {
        match self.extent(need) {
            Extent::Everywhere(is_allowed) => *is_allowed,
            Extent::Some(chats) => !chats.is_empty(),
        }
    }

    /// Whether it is allowed in this conversation.
    #[must_use]
    pub fn has_in(&self, need: Need, chat: ConversationId) -> bool {
        match self.extent(need) {
            Extent::Everywhere(is_allowed) => *is_allowed,
            Extent::Some(chats) => chats.contains(&chat.to_string()),
        }
    }

    /// Forgets whatever is not among these.
    pub fn keep_only(&mut self, needs: &BTreeSet<Need>) {
        self.0.retain(|need, _| needs.contains(need));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_same_everywhere() {
        for need in Need::ALL {
            let json = serde_json::to_string(&need).unwrap();
            assert_eq!(json, format!("\"{need}\""));
        }
    }

    #[test]
    fn something_can_be_allowed_in_some_conversations_only() {
        let [here, there] = [1, 2].map(|id| ConversationId::from_bytes([id; 16]));
        let mut grants = Grants::of([Need::People]);
        assert!(grants.has(Need::People) && !grants.has(Need::Read));
        let some = BTreeSet::from([here.to_string()]);
        grants.set(Need::Read, Extent::Some(some));
        assert!(grants.has(Need::Read));
        assert!(grants.has_in(Need::Read, here) && !grants.has_in(Need::Read, there));
        let text = toml::to_string(&grants).unwrap();
        assert_eq!(toml::from_str::<Grants>(&text).unwrap(), grants);
        grants.set(Need::Read, Extent::Some(BTreeSet::new()));
        assert!(!grants.has(Need::Read));
        grants.keep_only(&BTreeSet::from([Need::Read]));
        assert!(!grants.has(Need::People));
    }
}
