//! Files that are sent and received.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use iced::Task;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{Attachment, MAX_ATTACHMENTS, Media};
use lanlah_engine::{Command, Draft, Event, FileInfo, FileNote, FileState, FileTrouble, Notice};
use lanlah_engine::{Way, Whereabouts};

use super::dialog::{self, Question};
use super::{App, Message, Tone};
use crate::ui::i18n::{self, Phrase};

/// Endings of files that do something as soon as they are opened. They are only opened after
/// the user has thought about it.
const PROGRAMS: [&str; 45] = [
    "apk",
    "app",
    "appimage",
    "bat",
    "bin",
    "cmd",
    "com",
    "command",
    "cpl",
    "deb",
    "desktop",
    "dmg",
    "exe",
    "flatpakref",
    "gadget",
    "hta",
    "inf",
    "jar",
    "js",
    "jse",
    "lnk",
    "msc",
    "msi",
    "msix",
    "msp",
    "pif",
    "pkg",
    "ps1",
    "py",
    "pyw",
    "reg",
    "rpm",
    "run",
    "scf",
    "scr",
    "sh",
    "snap",
    "svg",
    "url",
    "vb",
    "vbe",
    "vbs",
    "workflow",
    "ws",
    "wsf",
];

/// Something about files.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Lets the user look for files to send, or for a folder.
    Look { folder: bool },
    /// Sends these with the next message in a conversation.
    Attach(ConversationId, Vec<PathBuf>),
    /// Something is held above the window, or not any more.
    Hover(bool),
    /// Something was dropped into the window.
    Drop(PathBuf),
    /// Does not send something after all.
    TakeBack(ConversationId, u64),
    /// Opens something that is here.
    Open(AttachmentId),
    /// The same, although it is a program.
    OpenProgram(AttachmentId),
    /// Shows something that is here in its folder.
    Reveal(AttachmentId),
    /// Fetches something, or goes on with it. Asks the user where to put it if they want that.
    Fetch(AttachmentId),
    /// Fetches something to a certain place.
    FetchTo(AttachmentId, PathBuf),
    /// Copies something that is here to another place.
    SaveAs(AttachmentId),
    /// The user has decided where to put something.
    Save(AttachmentId, PathBuf),
    /// Tells the engine what to do.
    Tell(Command),
    /// Lets the user look for the folder for downloads.
    LookForFolder,
}

/// A file that is sent with the next message.
#[derive(Clone, Debug)]
pub(crate) struct Attached {
    /// The number it is called by.
    pub(crate) number: u64,
    /// What it is called as long as nothing else is known.
    pub(crate) name: String,
    pub(crate) draft: Draft,
}

impl Attached {
    /// Whether it can be sent.
    pub(crate) const fn is_ready(&self) -> bool {
        matches!(self.draft, Draft::Ready(_))
    }
}

/// A message that is sent as soon as its files are ready.
#[derive(Clone, Debug)]
pub(crate) struct Outgoing {
    pub(crate) text: String,
    pub(crate) reply_to: Option<OpId>,
    pub(crate) files: Vec<Attached>,
}

/// What the interface knows about files.
#[derive(Debug, Default)]
pub(crate) struct State {
    infos: HashMap<AttachmentId, FileInfo>,
    /// The number of the last file that was attached.
    last: u64,
    /// Whether something is held above the window.
    pub(crate) is_hovered: bool,
}

impl State {
    /// What there is to know about something that was sent.
    pub(crate) fn info(&self, of: AttachmentId) -> Option<&FileInfo> {
        self.infos.get(&of)
    }

    /// Where something is, if it is here.
    pub(crate) fn path(&self, of: AttachmentId) -> Option<&Path> {
        match &self.info(of)?.state {
            FileState::Here { path, .. } => Some(path),
            _ => None,
        }
    }

    /// Whether something is here because LANlah keeps it by itself.
    pub(crate) fn is_kept(&self, of: AttachmentId) -> bool {
        self.info(of).is_some_and(|info| {
            matches!(info.state, FileState::Here { place, .. } if place == Whereabouts::Kept)
        })
    }
}

/// Whether something does more than being looked at once it is opened.
pub(crate) fn is_program(path: &Path) -> bool {
    let ending = path.extension().map(|ending| ending.to_string_lossy());
    ending.is_some_and(|ending| PROGRAMS.contains(&ending.to_lowercase().as_str()))
}

/// What is wrong with a file.
pub(crate) const fn trouble(trouble: &FileTrouble, is_own: bool) -> Phrase {
    match (trouble, is_own) {
        (FileTrouble::Full, _) => Phrase::DiskFull,
        (FileTrouble::TooLarge, _) => Phrase::DiskLimit,
        (FileTrouble::TooMuch, _) => Phrase::FolderTooMuch,
        (FileTrouble::Gone, true) => Phrase::OriginalGone,
        (FileTrouble::Gone, false) => Phrase::FileGone,
        (FileTrouble::Changed, _) => Phrase::OriginalChanged,
        _ => Phrase::DiskBroken,
    }
}

fn tell(command: Command) -> Message {
    Message::Files(Action::Tell(command))
}

/// Fetches something wherever that is usual.
fn fetch(of: AttachmentId) -> Command {
    Command::Fetch {
        of,
        to: None,
        anyway: false,
    }
}

/// Lets something wait.
pub(crate) fn pause(of: AttachmentId) -> Message {
    tell(Command::Pause(of))
}

/// Gives something up.
pub(crate) fn cancel(of: AttachmentId) -> Message {
    tell(Command::Cancel(of))
}

/// Goes on with something.
pub(crate) fn go_on(of: AttachmentId) -> Message {
    tell(fetch(of))
}

/// Asks for something.
pub(crate) fn ask_for(of: AttachmentId) -> Message {
    tell(Command::AskFor(of))
}

/// Gives something to somebody, or not.
pub(crate) fn give(of: AttachmentId, peer: PeerId, agrees: bool) -> Message {
    tell(Command::Give { of, peer, agrees })
}

impl App {
    /// Something that was sent, if its message is on screen.
    pub(crate) fn attachment(&self, of: AttachmentId) -> Option<(&Attachment, PeerId)> {
        let mut chats = self.chats.values();
        let post = chats.find_map(|chat| chat.post(of.message))?;
        let file = post.attachments().get(usize::from(of.position))?;
        Some((file, post.entry.author))
    }

    pub(super) fn handle_files(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        match action {
            Action::Look { folder } => {
                let Some(conversation) = self.open else {
                    return Task::none();
                };
                let dialog = rfd::AsyncFileDialog::new();
                let chosen = async move {
                    let paths = |found: rfd::FileHandle| found.path().to_owned();
                    if folder {
                        dialog.pick_folder().await.into_iter().map(paths).collect()
                    } else {
                        let found = dialog.pick_files().await.unwrap_or_default();
                        found.into_iter().map(paths).collect()
                    }
                };
                return Task::perform(chosen, move |paths| {
                    Message::Files(Action::Attach(conversation, paths))
                });
            }
            Action::Attach(conversation, paths) => self.send_along(conversation, paths),
            Action::Hover(is_hovered) => {
                self.files.is_hovered = is_hovered;
                return Task::none();
            }
            Action::Drop(path) => {
                self.files.is_hovered = false;
                if let Some(conversation) = self.open.filter(|_| self.is_talking()) {
                    self.send_along(conversation, vec![path]);
                }
            }
            Action::TakeBack(conversation, number) => {
                self.send(Command::Detach(number));
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    chat.take_back(number);
                }
                self.dispatch(conversation);
            }
            Action::Open(of) => {
                let Some(path) = self.files.path(of).map(Path::to_owned) else {
                    return self.refocus();
                };
                let is_own = self
                    .attachment(of)
                    .is_none_or(|(_, author)| author == self.me);
                if is_program(&path) && !is_own {
                    let question = Question::OpenProgram(of);
                    return self.handle_dialog(dialog::Action::Ask(question));
                }
                return open_outside(path);
            }
            Action::OpenProgram(of) => {
                if let Some(path) = self.files.path(of) {
                    return open_outside(path.to_owned());
                }
            }
            Action::Reveal(of) => {
                if let Some(path) = self.files.path(of).map(Path::to_owned) {
                    return outside(move || opener::reveal(path));
                }
            }
            Action::Fetch(of) => {
                let is_chosen = self.settings.files.choose;
                if let Some((file, _)) = self.attachment(of).filter(|_| is_chosen) {
                    return choose_place(file, self.downloads(), move |path| {
                        Message::Files(Action::FetchTo(of, path))
                    });
                }
                self.send(fetch(of));
            }
            Action::FetchTo(of, path) => self.send(Command::Fetch {
                of,
                to: Some(path),
                anyway: false,
            }),
            Action::SaveAs(of) => {
                if let Some((file, _)) = self.attachment(of) {
                    return choose_place(file, self.downloads(), move |path| {
                        Message::Files(Action::Save(of, path))
                    });
                }
            }
            Action::Save(of, path) => self.send(Command::SaveAs(of, path)),
            Action::Tell(command) => self.send(command),
            Action::LookForFolder => {
                let dialog = rfd::AsyncFileDialog::new().set_directory(self.downloads());
                return Task::perform(dialog.pick_folder(), |found| {
                    let folder = found.map(|found| found.path().to_owned());
                    folder.map_or(Message::CloseMenu, |folder| {
                        let change = super::preferences::Change::Downloads(Some(folder));
                        Message::Preferences(super::preferences::Action::Change(change))
                    })
                });
            }
        }
        self.refocus()
    }

    /// The folder for downloads.
    pub(crate) fn downloads(&self) -> PathBuf {
        let chosen = self.settings.files.folder.clone();
        chosen.unwrap_or_else(|| self.paths.downloads().to_owned())
    }

    /// Gets files ready to be sent with the next message.
    fn send_along(&mut self, conversation: ConversationId, paths: Vec<PathBuf>) {
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return;
        };
        if !chat.info.joined {
            return;
        }
        let mut commands = Vec::new();
        for path in paths {
            if chat.files.len() == MAX_ATTACHMENTS {
                break;
            }
            self.files.last += 1;
            let name = path.file_name().unwrap_or(path.as_os_str());
            chat.files.push(Attached {
                number: self.files.last,
                name: name.to_string_lossy().into_owned(),
                draft: Draft::Packing(Way::default()),
            });
            commands.push(Command::Attach {
                draft: self.files.last,
                conversation,
                path,
            });
        }
        for command in commands {
            self.send(command);
        }
    }

    /// Sends messages whose files are ready by now.
    pub(super) fn dispatch(&mut self, conversation: ConversationId) {
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return;
        };
        let ready = chat.ready_to_go();
        for message in ready {
            self.send(Command::Post {
                conversation,
                text: message.text,
                reply_to: message.reply_to,
                files: message.files.iter().map(|file| file.number).collect(),
            });
        }
    }

    pub(super) fn hear_files(&mut self, event: Event) -> Result<Task<Message>, Event> {
        match event {
            Event::Files(news) => {
                self.files.infos.extend(news);
                Ok(Task::none())
            }
            Event::Draft(number, draft) => Ok(self.hear_draft(number, draft)),
            Event::TooMuch { of, taken, most } => {
                let question = Question::FetchAnyway { of, taken, most };
                Ok(self.handle_dialog(dialog::Action::Ask(question)))
            }
            Event::Notice(notice) => self.hear_file_notice(notice),
            other => Err(other),
        }
    }

    fn hear_draft(&mut self, number: u64, draft: Draft) -> Task<Message> {
        let mut chats = self.chats.iter_mut();
        let found = chats.find_map(|(id, chat)| Some((*id, chat.attached(number)?)));
        let Some((conversation, file)) = found else {
            return Task::none();
        };
        if let Draft::Failed(trouble) = &draft {
            let name = i18n::embed(&file.name);
            let reason = self.ui.say(self::trouble(trouble, false));
            if let Some(chat) = self.chats.get_mut(&conversation) {
                chat.take_back(number);
            }
            self.dispatch(conversation);
            return self.toast(Tone::Bad, format!("{name}: {reason}"));
        }
        file.draft = draft;
        self.dispatch(conversation);
        Task::none()
    }

    fn hear_file_notice(&mut self, notice: Notice) -> Result<Task<Message>, Event> {
        let lang = self.ui.lang;
        let about =
            |note: &FileNote| Message::OpenAt(note.conversation, note.of.message, note.time);
        let (tone, text, target) = match notice {
            Notice::FileWanted(peer, note) => {
                let text = i18n::tell(lang, Phrase::FileWanted, &self.name(peer), &note.name);
                (Tone::Good, text, Some(about(&note)))
            }
            Notice::FileAnswered(peer, note, agrees) => {
                let (tone, phrase) = if agrees {
                    (Tone::Good, Phrase::FileGiven)
                } else {
                    (Tone::Bad, Phrase::FileRefused)
                };
                let text = i18n::tell(lang, phrase, &self.name(peer), &note.name);
                (tone, text, Some(about(&note)))
            }
            Notice::FileSaved(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let text = i18n::tell(lang, Phrase::FileSaved, &name.to_string_lossy(), "");
                (Tone::Good, text, None)
            }
            Notice::FileNotSaved(_, trouble) => {
                let reason = self.ui.say(self::trouble(&trouble, false));
                (Tone::Bad, reason.to_owned(), None)
            }
            other => return Err(Event::Notice(other)),
        };
        Ok(self.toast_about(tone, text, target))
    }
}

/// Does something outside of LANlah that may take a moment, and says so if it fails.
fn outside(work: impl FnOnce() -> Result<(), opener::OpenError> + Send + 'static) -> Task<Message> {
    let work = tokio::task::spawn_blocking(work);
    Task::perform(work, |done| {
        let failure = done.map(Result::err).ok().flatten();
        if let Some(error) = &failure {
            tracing::warn!(%error, "something could not be opened");
        }
        Message::Opened(failure.is_none())
    })
}

/// Opens a link, file or folder with whatever the system uses for it.
pub(super) fn open_outside(target: impl Into<PathBuf>) -> Task<Message> {
    let target = target.into();
    outside(move || opener::open(target))
}

/// Lets the user decide where to put something.
fn choose_place(
    file: &Attachment,
    folder: PathBuf,
    then: impl Fn(PathBuf) -> Message + Send + 'static,
) -> Task<Message> {
    let is_folder = matches!(file.media, Media::Folder { .. });
    let name = file.name.clone();
    // The system only knows folders that exist.
    let folder = if folder.is_dir() {
        Some(folder)
    } else {
        folder.parent().map(Path::to_owned)
    };
    let mut dialog = rfd::AsyncFileDialog::new();
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    let chosen = async move {
        if is_folder {
            let found = dialog.pick_folder().await;
            found.map(|found| found.path().join(&name))
        } else {
            let found = dialog.set_file_name(name).save_file().await;
            found.map(|found| found.path().to_owned())
        }
    };
    Task::perform(chosen, move |path| path.map_or(Message::CloseMenu, &then))
}

/// Files that the user has copied somewhere else, for instance in their folder.
pub(crate) fn copied() -> Vec<PathBuf> {
    let clipboard = arboard::Clipboard::new();
    let files = clipboard.and_then(|mut clipboard| clipboard.get().file_list());
    files.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_recognised_by_their_ending() {
        for name in ["Setup.EXE", "a.b.lnk", "x.sh", "C:/f/run.ps1"] {
            assert!(is_program(Path::new(name)), "{name}");
        }
        for name in ["photo.png", "exe", "game.zip", "", "صورة.jpg", "a.exe.txt"] {
            assert!(!is_program(Path::new(name)), "{name}");
        }
        assert!(PROGRAMS.is_sorted());
    }
}
