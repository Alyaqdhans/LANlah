//! Dialogs: forms and questions in the middle of the window.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lanlah_engine::settings::Storage;
use lanlah_engine::wire::card::PluginId;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::op::{MAX_NAME, Rule};
use lanlah_engine::wire::order::{GroupKind, RoleId};
use lanlah_engine::{Catalogue, Command, Keep, Offer};
use lanlah_plugins::needs::Grants;
use lanlah_plugins::{Candidate, Request};

use super::moving::{self, Step};
use super::rights::Span;
use crate::ui::field::Draft;
use crate::ui::i18n::Phrase;

/// Longest address that is accepted, in characters.
const MAX_ADDRESS: usize = 253;

/// What is being asked.
#[derive(Debug)]
pub(crate) enum Dialog {
    /// Start a group.
    NewGroup {
        name: Draft,
        emblem: String,
        members: BTreeSet<PeerId>,
        kind: GroupKind,
    },
    /// Change how a group looks.
    EditGroup {
        group: ConversationId,
        name: Draft,
        emblem: String,
    },
    /// Bring people into a group.
    AddPeople {
        group: ConversationId,
        members: BTreeSet<PeerId>,
    },
    /// Look for somebody at an address.
    AddAddress { address: Draft },
    /// Give somebody another name.
    Nickname { peer: PeerId, name: Draft },
    /// Give a role a name. Without a role, there is a new one.
    RoleName {
        group: ConversationId,
        role: Option<RoleId>,
        name: Draft,
    },
    /// Propose a rule to a group.
    Propose {
        group: ConversationId,
        topic: Topic,
        rule: Option<Rule>,
        /// What holds now.
        current: Vec<Rule>,
    },
    /// Show a screen or a window to everybody in the voice.
    Show {
        /// Looks for what there is as long as it exists. Some systems show a dialog of
        /// their own instead.
        catalogue: Option<Catalogue>,
        offers: Vec<Offer>,
    },
    /// Write everything into a file for another computer.
    TakeAlong {
        password: Draft,
        /// Whether the password can be read.
        is_shown: bool,
    },
    /// Go on here with a file from another computer.
    MoveIn {
        file: PathBuf,
        password: Draft,
        is_shown: bool,
        step: Step,
    },
    /// Add a plugin, or another version of one.
    AddPlugin {
        candidate: Box<Candidate>,
        /// What it may do.
        grants: Grants,
    },
    /// Let another program in.
    LetIn { request: Request, grants: Grants },
    /// Remove a plugin.
    RemovePlugin(PluginId),
    /// Say what is new in every version.
    Changes,
    /// Make sure.
    Confirm(Question),
}

/// What a group can agree on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Topic {
    /// For how long messages are kept, and whether the last ones stay in any case.
    Keep,
    /// How much room files get.
    Room,
    /// From which size on files are only sent once.
    Large,
}

impl Topic {
    /// Whether a rule is about this.
    pub(crate) const fn covers(self, rule: Rule) -> bool {
        matches!(
            (self, rule),
            (Self::Keep, Rule::Keep(_) | Rule::Last(_))
                | (Self::Room, Rule::Room(_))
                | (Self::Large, Rule::Large(_))
        )
    }
}

/// Something that cannot be taken back easily.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Question {
    Leave(ConversationId),
    /// The same for whoever is the only one who looks after the group.
    LeaveAlone(ConversationId),
    Clear(ConversationId),
    /// The same for a group that the user has left. Nothing is left of it then.
    Discard(ConversationId),
    ClearEverything,
    /// Keep messages of a conversation for a shorter time.
    Forget(ConversationId, Option<Keep>),
    /// The same for all of them.
    ForgetEverywhere(Storage),
    Block(PeerId),
    /// Remove somebody from the list, and the conversation with them as well.
    Remove(PeerId),
    /// Remove somebody from a group, and maybe keep them out for that long.
    RemoveMember(ConversationId, PeerId, Option<Span>),
    /// Remove a role, whoever has it.
    EndRole(ConversationId, RoleId),
    /// Let somebody else own a group.
    HandOver(ConversationId, PeerId),
    /// Remove everything that LANlah keeps by itself.
    RemoveFiles,
    /// Remove everything that LANlah has on this computer, because the user leaves for good.
    RemoveEverything,
    /// Open something that came from somebody else and is a program.
    OpenProgram(AttachmentId),
    /// The same for a file in the folder that the user looks into, by its place.
    OpenProgramInside(u32),
    /// Fetch something although large files take more room than they may.
    FetchAnyway {
        of: AttachmentId,
        /// Bytes that they take already.
        taken: u64,
        /// Bytes that they may take.
        most: u64,
    },
}

impl Question {
    /// The question, what happens, and the label of the button.
    pub(crate) const fn phrases(self) -> (Phrase, Phrase, Phrase) {
        match self {
            Self::Leave(_) => (
                Phrase::LeaveGroupTitle,
                Phrase::LeaveGroupText,
                Phrase::LeaveGroup,
            ),
            Self::LeaveAlone(_) => (
                Phrase::LastOwnerTitle,
                Phrase::LastOwnerText,
                Phrase::LeaveGroup,
            ),
            Self::EndRole(..) => (
                Phrase::RemoveRoleTitle,
                Phrase::RemoveRoleText,
                Phrase::Remove,
            ),
            Self::HandOver(..) => (
                Phrase::HandOverTitle,
                Phrase::HandOverText,
                Phrase::HandOver,
            ),
            Self::Clear(_) => (
                Phrase::ClearHistoryTitle,
                Phrase::ClearHistoryHint,
                Phrase::ClearHistory,
            ),
            Self::Discard(_) => (
                Phrase::RemoveGroupTitle,
                Phrase::RemoveGroupText,
                Phrase::Remove,
            ),
            Self::ClearEverything => (
                Phrase::ClearEverythingTitle,
                Phrase::ClearEverythingHint,
                Phrase::ClearEverything,
            ),
            Self::Forget(..) | Self::ForgetEverywhere(_) => {
                (Phrase::ForgetTitle, Phrase::ForgetText, Phrase::Delete)
            }
            Self::Block(_) => (Phrase::BlockTitle, Phrase::BlockHint, Phrase::Block),
            Self::Remove(_) => (
                Phrase::RemovePersonTitle,
                Phrase::RemovePersonText,
                Phrase::Remove,
            ),
            Self::RemoveMember(..) => (
                Phrase::RemoveMemberTitle,
                Phrase::RemoveMemberText,
                Phrase::Remove,
            ),
            Self::RemoveFiles => (
                Phrase::RemoveFilesTitle,
                Phrase::RemoveFilesText,
                Phrase::Delete,
            ),
            Self::RemoveEverything => (
                Phrase::RemoveAllTitle,
                Phrase::RemoveAllText,
                Phrase::RemoveAll,
            ),
            Self::OpenProgram(_) | Self::OpenProgramInside(_) => (
                Phrase::OpenProgramTitle,
                Phrase::OpenProgramText,
                Phrase::OpenFolder,
            ),
            Self::FetchAnyway { .. } => (
                Phrase::FetchAnywayTitle,
                Phrase::FetchAnywayText,
                Phrase::Download,
            ),
        }
    }
}

/// Something the user does in a dialog.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    NewGroup,
    EditGroup(ConversationId),
    AddPeople(ConversationId),
    AddAddress,
    Nickname(PeerId),
    Propose(ConversationId, Topic),
    /// Asks how a new role is called.
    NewRole(ConversationId),
    /// Asks whether a plugin should go.
    RemovePlugin(PluginId),
    /// Asks how a role should be called instead.
    RenameRole(ConversationId, RoleId),
    Ask(Question),
    /// Pick or unpick somebody.
    Toggle(PeerId),
    /// Pick all of them, or none of them if they are picked already.
    ToggleAll(Vec<PeerId>),
    Emblem(String),
    /// Pick what kind of group it becomes.
    Kind(GroupKind),
    /// Pick what to propose.
    Choose(Rule),
    Submit,
    Close,
}

impl Dialog {
    pub(crate) fn new_group() -> Self {
        Self::NewGroup {
            name: Draft::new(MAX_NAME),
            emblem: String::new(),
            members: BTreeSet::new(),
            kind: GroupKind::default(),
        }
    }

    pub(crate) fn name_role(group: ConversationId, role: Option<RoleId>, current: &str) -> Self {
        Self::RoleName {
            group,
            role,
            name: Draft::with(MAX_NAME, current),
        }
    }

    pub(crate) fn edit_group(group: ConversationId, name: &str, emblem: &str) -> Self {
        Self::EditGroup {
            group,
            name: Draft::with(MAX_NAME, name),
            emblem: emblem.to_owned(),
        }
    }

    pub(crate) const fn add_people(group: ConversationId) -> Self {
        Self::AddPeople {
            group,
            members: BTreeSet::new(),
        }
    }

    pub(crate) fn add_address() -> Self {
        Self::AddAddress {
            address: Draft::new(MAX_ADDRESS),
        }
    }

    pub(crate) fn nickname(peer: PeerId, current: &str) -> Self {
        Self::Nickname {
            peer,
            name: Draft::with(MAX_NAME, current),
        }
    }

    /// The text field of the dialog.
    pub(crate) const fn draft(&self) -> Option<&Draft> {
        match self {
            Self::NewGroup { name, .. }
            | Self::EditGroup { name, .. }
            | Self::Nickname { name, .. }
            | Self::RoleName { name, .. }
            | Self::AddAddress { address: name } => Some(name),
            Self::TakeAlong { password, .. }
            | Self::MoveIn {
                password,
                step: Step::Asking(_) | Step::Opening,
                ..
            } => Some(password),
            Self::AddPeople { .. }
            | Self::Propose { .. }
            | Self::Show { .. }
            | Self::MoveIn { .. }
            | Self::AddPlugin { .. }
            | Self::LetIn { .. }
            | Self::RemovePlugin(_)
            | Self::Changes
            | Self::Confirm(_) => None,
        }
    }

    /// The people that can be picked and are.
    pub(crate) const fn members_mut(&mut self) -> Option<&mut BTreeSet<PeerId>> {
        match self {
            Self::NewGroup { members, .. } | Self::AddPeople { members, .. } => Some(members),
            _ => None,
        }
    }

    pub(crate) const fn emblem_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::NewGroup { emblem, .. } | Self::EditGroup { emblem, .. } => Some(emblem),
            _ => None,
        }
    }

    /// Whether everything necessary has been filled in.
    pub(crate) fn is_ready(&self) -> bool {
        match self {
            Self::NewGroup { name, .. } | Self::EditGroup { name, .. } => !name.is_blank(),
            // Those that every group has get their usual name back.
            Self::RoleName { role, name, .. } => {
                !name.is_blank() || role.is_some_and(RoleId::is_built_in)
            }
            Self::AddPeople { members, .. } => !members.is_empty(),
            Self::AddAddress { address } => is_address(&address.text()),
            Self::Propose { rule, .. } => rule.is_some(),
            Self::TakeAlong { password, .. } => moving::is_good(password),
            Self::MoveIn { password, step, .. } => match step {
                Step::Asking(_) => !password.is_blank(),
                Step::Opening => false,
                Step::Ready(_) => true,
            },
            Self::Nickname { .. }
            | Self::AddPlugin { .. }
            | Self::LetIn { .. }
            | Self::RemovePlugin(_)
            | Self::Changes
            | Self::Confirm(_) => true,
            Self::Show { .. } => false,
        }
    }
}

impl Question {
    /// What the engine has to do once the user agrees, if a single command says it.
    pub(crate) fn command(self, me: PeerId) -> Option<Command> {
        match self {
            Self::Leave(group) | Self::LeaveAlone(group) => Some(Command::RemoveMember(group, me)),
            Self::Forget(conversation, keep) => Some(Command::SetKeep(conversation, keep)),
            Self::RemoveFiles => Some(Command::RemoveFiles),
            Self::Clear(_)
            | Self::Discard(_)
            | Self::Remove(_)
            | Self::ClearEverything
            | Self::ForgetEverywhere(_)
            | Self::Block(_)
            | Self::RemoveMember(..)
            | Self::EndRole(..)
            | Self::HandOver(..)
            | Self::FetchAnyway { .. }
            | Self::RemoveEverything
            | Self::OpenProgram(_)
            | Self::OpenProgramInside(_) => None,
        }
    }
}

/// Whether text can be an address: a host name or IP address, with or without a
/// port.
pub(crate) fn is_address(text: &str) -> bool {
    let text = text.trim();
    let is_allowed =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']');
    !text.is_empty()
        && text.chars().all(is_allowed)
        && text.chars().any(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_checked() {
        for good in [
            "26.1.2.3",
            " 192.168.1.5:47110 ",
            "ahmed-pc",
            "[fd7a::1]:47110",
            "pc.lan",
        ] {
            assert!(is_address(good), "{good}");
        }
        for bad in ["", "  ", "hello there", "جهاز", "http://x/", "..."] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn a_group_needs_a_name() {
        let dialog = Dialog::new_group();
        assert!(!dialog.is_ready());
        dialog.draft().unwrap().set("  ");
        assert!(!dialog.is_ready());
        dialog.draft().unwrap().set("Friends");
        assert!(dialog.is_ready());
    }
}
