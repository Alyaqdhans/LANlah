//! Files that are sent and received.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use arboard::Clipboard;
use iced::Task;
use lanlah_engine::pictures::{self, Raw};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{Attachment, Glimpse, MAX_ATTACHMENTS, Media, Timestamp};
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Command, Draft, Event, FileDetails, FileInfo, FileNote, FileState};
use lanlah_engine::{FileTrouble, Notice, Pick, Refusal, Way, Whereabouts};

use super::cutting::Whole;
use super::dialog::{self, Question};
use super::{App, Message, Tone, plugins};
use crate::ui::i18n::{self, Phrase};
use crate::ui::{list, orders};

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

/// Most files that come by themselves are there after a moment. Nobody has to read before that
/// how they are doing, and what is below them does not have to move twice.
const MOMENT: Duration = Duration::from_millis(1200);

/// Something about files.
#[derive(Clone, Debug)]
pub(crate) enum Action {
    /// Lets the user search for files to send, or for a folder.
    Search { folder: bool },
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
    /// Opens the details of something, or closes them.
    Details(AttachmentId),
    /// Fetches something, or goes on with it. Asks the user where to put it if they want that.
    Fetch(AttachmentId),
    /// Fetches several things to wherever that is usual.
    FetchAll(Vec<AttachmentId>),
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
    /// Sends a picture with the next message that was copied from somewhere.
    Paste(ConversationId, Arc<Raw>),
    /// Shows a picture with as much room as there is, or nothing any more.
    Look(Option<AttachmentId>),
    /// Shows a picture as soon as it is here, or does not wait for that any more.
    Await(AttachmentId),
    /// Goes on to the next picture, or back to the one before.
    Turn(bool),
    /// Copies a picture, so that it can be pasted somewhere else.
    CopyPicture(AttachmentId),
    /// A picture was copied, or could not be.
    Copied(bool),
}

/// A picture that can be looked at.
#[derive(Clone, Debug)]
pub(crate) struct Shown {
    pub(crate) of: AttachmentId,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    pub(crate) author: PeerId,
    pub(crate) time: Timestamp,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: u64,
    pub(crate) blur: Vec<u8>,
}

/// A file that is sent with the next message.
#[derive(Clone, Debug)]
pub(crate) struct Attached {
    /// The number it is called by.
    pub(crate) number: u64,
    /// What it is called as long as nothing else is known.
    pub(crate) name: String,
    pub(crate) draft: Draft,
    /// The film that it is, or that it is a part of.
    pub(crate) film: Option<Whole>,
}

impl Attached {
    /// Whether it can be sent.
    pub(crate) const fn is_ready(&self) -> bool {
        matches!(self.draft, Draft::Ready(..))
    }
}

/// A message that is sent as soon as its files are ready.
#[derive(Clone, Debug)]
pub(crate) struct Outgoing {
    /// Tells them apart.
    pub(crate) number: u64,
    pub(crate) text: String,
    pub(crate) reply_to: Option<OpId>,
    pub(crate) files: Vec<Attached>,
    /// Whether every plugin has looked at it that wants to.
    pub(crate) is_checked: bool,
}

/// What the interface knows about files.
#[derive(Debug, Default)]
pub(crate) struct State {
    infos: HashMap<AttachmentId, FileInfo>,
    /// Since when something is on its way that nobody had to ask for.
    begun: HashMap<AttachmentId, Instant>,
    /// The number of the last file that was attached.
    last: u64,
    /// Whether something is held above the window.
    pub(crate) is_hovered: bool,
    /// The picture that has all the room there is.
    pub(crate) viewed: Option<AttachmentId>,
    /// The picture that is shown like that as soon as it is here, and where it was pressed.
    awaited: Option<(AttachmentId, ConversationId)>,
    /// How files get around whose details are shown.
    details: HashMap<AttachmentId, FileDetails>,
    /// Files whose details the user has opened, or closed if they are open otherwise.
    turned: HashSet<AttachmentId>,
    /// Whose details the engine tells at the moment.
    followed: Vec<AttachmentId>,
    /// How often the user has opened or closed details, and the last message in which.
    pub(crate) unfolded: (u64, list::Key),
    /// What was fetched last, where to, and what was picked out of it. There may be a question
    /// about that.
    fetched: Option<(AttachmentId, Option<PathBuf>, Option<Pick>)>,
}

impl State {
    /// A number for the next file that is attached.
    pub(super) const fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Everything that is on its way.
    pub(crate) fn arriving(&self) -> impl Iterator<Item = AttachmentId> {
        let infos = self.infos.iter().filter(|(_, info)| {
            matches!(info.state, FileState::Arriving(_) | FileState::Waiting(_))
        });
        infos.map(|(of, _)| *of)
    }

    /// Takes in what is new. Returns whether something has begun to come by itself.
    fn hear(&mut self, news: Vec<(AttachmentId, FileInfo)>) -> bool {
        let mut has_begun = false;
        for (of, info) in news {
            let is_coming = matches!(info.state, FileState::Waiting(_) | FileState::Arriving(_));
            let is_first = self.infos.insert(of, info).is_none();
            if is_coming && is_first {
                self.begun.insert(of, Instant::now());
                has_begun = true;
            } else if !is_coming {
                self.begun.remove(&of);
            }
        }
        has_begun
    }

    /// Whether something has only just begun to come by itself.
    pub(crate) fn has_just_begun(&self, of: AttachmentId) -> bool {
        let begun = self.begun.get(&of);
        begun.is_some_and(|begun| begun.elapsed() < MOMENT)
    }

    /// What there is to know about something that was sent.
    pub(crate) fn info(&self, of: AttachmentId) -> Option<&FileInfo> {
        self.infos.get(&of)
    }

    /// How something gets around, if its details are shown.
    pub(crate) fn details(&self, of: AttachmentId) -> Option<&FileDetails> {
        self.details.get(&of)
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

const fn is_picture(file: &Attachment) -> bool {
    matches!(file.media, Media::Image { .. })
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
        (FileTrouble::Uncut, _) => Phrase::FilmUncut,
        _ => Phrase::DiskBroken,
    }
}

fn tell(command: Command) -> Message {
    Message::Files(Action::Tell(command))
}

/// Fetches something wherever that is usual.
const fn fetch(of: AttachmentId) -> Command {
    Command::Fetch {
        of,
        to: None,
        anyway: false,
        pick: None,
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
    /// Somebody who has to do with a file, as they are called where it was sent.
    pub(crate) fn name_at(&self, of: AttachmentId, peer: PeerId) -> String {
        let mut chats = self.chats.values();
        let chat = chats.find(|chat| chat.post(of.message).is_some());
        self.name_in(chat.map(|chat| chat.info.id), peer)
    }

    /// Something that was sent, if its message is on screen.
    pub(crate) fn attachment(&self, of: AttachmentId) -> Option<(&Attachment, PeerId)> {
        let mut chats = self.chats.values();
        let post = chats.find_map(|chat| chat.post(of.message))?;
        let file = post.attachments().get(usize::from(of.position))?;
        Some((file, post.entry.author))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one short arm per action reads best in one place"
    )]
    pub(super) fn handle_files(&mut self, action: Action) -> Task<Message> {
        self.menu = None;
        let place = match &action {
            Action::Attach(place, _) | Action::Paste(place, _) => Some(*place),
            Action::Drop(_) => self.open.filter(|_| self.is_talking()),
            _ => None,
        };
        if place.is_some_and(|place| !self.can_send_files(place)) {
            self.files.is_hovered = false;
            let refusal = Refusal::Lacks(Right::SendFiles);
            return self.toast(Tone::Bad, orders::refusal(self.ui.lang, refusal));
        }
        match action {
            Action::Search { folder } => {
                let Some(conversation) = self.open else {
                    return Task::none();
                };
                if cfg!(feature = "remote") {
                    // Tests stay out of the way of whoever is using the computer.
                    tracing::info!(folder, "something would be chosen");
                    return Task::none();
                }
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
            Action::Drop(path) if plugins::is_plugin(&path) && !self.is_talking() => {
                self.files.is_hovered = false;
                return self.look_at_plugin(path);
            }
            Action::Drop(path) => {
                self.files.is_hovered = false;
                if let Some(conversation) = self.open.filter(|_| self.is_talking()) {
                    self.send_along(conversation, vec![path]);
                }
            }
            Action::Paste(conversation, picture) => self.paste(conversation, picture),
            Action::Await(of) => {
                let is_awaited = self.files.awaited.is_some_and(|(before, _)| before == of);
                let place = self.open.filter(|_| !is_awaited);
                self.files.awaited = place.map(|place| (of, place));
            }
            Action::Look(of) => {
                self.files.awaited = None;
                self.files.viewed = of;
                if of.is_some() {
                    return super::release_focus();
                }
            }
            Action::Turn(is_forward) => {
                self.turn(is_forward);
                return Task::none();
            }
            Action::CopyPicture(of) => {
                let Some(path) = self.files.path(of).map(Path::to_owned) else {
                    return Task::none();
                };
                let work = tokio::task::spawn_blocking(move || copy_picture(&path));
                return Task::perform(work, |done| {
                    let is_copied = done.is_ok_and(|done| done);
                    Message::Files(Action::Copied(is_copied))
                });
            }
            Action::Copied(true) => return self.toast(Tone::Good, self.ui.say(Phrase::Copied)),
            Action::Copied(false) => {
                return self.toast(Tone::Bad, self.ui.say(Phrase::CannotCopy));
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
                if self
                    .attachment(of)
                    .is_some_and(|(file, _)| is_picture(file))
                {
                    return self.handle_files(Action::Look(Some(of)));
                }
                if plugins::is_plugin(&path) {
                    return self.look_at_plugin(path);
                }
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
                    return outside(move || show(&path));
                }
            }
            Action::Details(of) => {
                if !self.files.turned.remove(&of) {
                    self.files.turned.insert(of);
                }
                let (count, _) = self.files.unfolded;
                self.files.unfolded = (count + 1, super::chat::key(of.message));
            }
            Action::Fetch(of) => {
                let is_chosen = self.settings.files.choose;
                if let Some((file, _)) = self.attachment(of).filter(|_| is_chosen) {
                    return choose_place(file, &self.downloads(), move |path| {
                        Message::Files(Action::FetchTo(of, path))
                    });
                }
                self.fetch(of, None, None);
            }
            Action::FetchAll(all) => all.into_iter().for_each(|of| self.send(fetch(of))),
            Action::FetchTo(of, path) => self.fetch(of, Some(path), None),
            Action::SaveAs(of) => {
                if let Some((file, _)) = self.attachment(of) {
                    return choose_place(file, &self.downloads(), move |path| {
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

    /// Fetches something, or some files of a folder.
    pub(super) fn fetch(&mut self, of: AttachmentId, to: Option<PathBuf>, pick: Option<Pick>) {
        self.files.fetched = Some((of, to.clone(), pick.clone()));
        self.send(Command::Fetch {
            of,
            to,
            anyway: false,
            pick,
        });
    }

    /// Fetches the same although large files take more room than they may.
    pub(super) fn fetch_anyway(&mut self, of: AttachmentId) {
        let fetched = self.files.fetched.take().filter(|(known, ..)| *known == of);
        let (_, to, pick) = fetched.unwrap_or((of, None, None));
        self.send(Command::Fetch {
            of,
            to,
            anyway: true,
            pick,
        });
    }

    /// Whether the details of something are shown. Those of pictures only are if the user
    /// wants to see them.
    pub(crate) fn shows_details(&self, of: AttachmentId, is_picture: bool) -> bool {
        let is_usual = self.opens_files() && !is_picture;
        is_usual != self.files.turned.contains(&of)
    }

    /// Whether the details of files are open from the start.
    fn opens_files(&self) -> bool {
        self.settings.files.details || self.settings.appearance.details
    }

    /// Tells the engine whose details are shown, if that has changed.
    pub(super) fn follow_details(&mut self) {
        let is_any = self.opens_files() || !self.files.turned.is_empty();
        let posts = self.current().filter(|_| is_any);
        let posts = posts.map_or(&[][..], |chat| &chat.posts);
        let files = posts.iter().flat_map(|post| {
            let files = post.attachments().iter().zip(0..);
            files.map(|(file, position)| {
                let message = post.entry.id;
                (AttachmentId { message, position }, is_picture(file))
            })
        });
        let shown = files.filter(|(of, is_picture)| self.shows_details(*of, *is_picture));
        let shown: Vec<_> = shown.map(|(of, _)| of).collect();
        if shown == self.files.followed {
            return;
        }
        self.files.details.retain(|of, _| shown.contains(of));
        self.files.followed.clone_from(&shown);
        self.send(Command::ShowDetails(shown));
    }

    /// The folder for downloads.
    pub(crate) fn downloads(&self) -> PathBuf {
        let chosen = self.settings.files.folder.clone();
        chosen.unwrap_or_else(|| self.paths.downloads().to_owned())
    }

    /// Gets files ready to be sent with the next message.
    pub(super) fn send_along(&mut self, conversation: ConversationId, paths: Vec<PathBuf>) {
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return;
        };
        if !chat.info.joined {
            return;
        }
        chat.is_armed = false;
        let mut commands = Vec::new();
        for path in paths {
            if chat.files.len() == MAX_ATTACHMENTS {
                break;
            }
            let number = self.files.number();
            let name = path.file_name().unwrap_or(path.as_os_str());
            let name = name.to_string_lossy().into_owned();
            let film = lanlah_engine::is_film(&name).then(|| Whole {
                path: path.clone(),
                part: None,
            });
            chat.files.push(Attached {
                number,
                name,
                draft: Draft::Packing(Way::default()),
                film,
            });
            commands.push(Command::Attach {
                draft: number,
                conversation,
                path,
            });
        }
        for command in commands {
            self.send(command);
        }
    }

    /// Gets a picture ready that was copied from somewhere.
    fn paste(&mut self, conversation: ConversationId, picture: Arc<Raw>) {
        let now = self.ui.now();
        let name = format!(
            "{} {}",
            self.ui.say(Phrase::PastedPicture),
            now.strftime("%Y-%m-%d %H.%M.%S")
        );
        let Some(chat) = self.chats.get_mut(&conversation) else {
            return;
        };
        if !chat.info.joined || chat.files.len() == MAX_ATTACHMENTS {
            return;
        }
        chat.is_armed = false;
        let number = self.files.number();
        chat.files.push(Attached {
            number,
            name: name.clone(),
            draft: Draft::Packing(Way::default()),
            film: None,
        });
        self.send(Command::Paste {
            draft: number,
            conversation,
            name,
            picture,
        });
    }

    /// All pictures of the open conversation that are here and in memory, oldest first.
    pub(crate) fn pictures(&self) -> Vec<Shown> {
        let posts = self.current().map_or(&[][..], |chat| &chat.posts);
        let posts = posts
            .iter()
            .filter(|post| !self.is_blocked(post.entry.author));
        let shown = posts.flat_map(|post| {
            let files = post.attachments().iter().enumerate();
            files.filter_map(|(position, file)| {
                let of = AttachmentId {
                    message: post.entry.id,
                    position: position as u8,
                };
                let path = self.files.path(of)?.to_owned();
                shown(of, file, path, post.entry.author, post.entry.time)
            })
        });
        shown.collect()
    }

    /// The names of all files in the open conversation, and whether they are here.
    #[cfg(feature = "remote")]
    pub(crate) fn sent_files(&self) -> Vec<(String, bool)> {
        let posts = self.current().map_or(&[][..], |chat| &chat.posts);
        let files = posts.iter().flat_map(|post| {
            let files = post.attachments().iter().zip(0..);
            files.map(|(file, position)| {
                let message = post.entry.id;
                let of = AttachmentId { message, position };
                (file.name.clone(), self.files.path(of).is_some())
            })
        });
        files.collect()
    }

    /// The picture that has all the room there is.
    pub(crate) fn viewed(&self) -> Option<Shown> {
        let of = self.files.viewed?;
        let in_sight = self.pictures().into_iter().find(|shown| shown.of == of);
        // It may be a pinned one that is not in memory otherwise.
        in_sight.or_else(|| {
            let path = self.files.path(of)?.to_owned();
            let post = self.current()?.post(of.message)?;
            let file = post.attachments().get(usize::from(of.position))?;
            shown(of, file, path, post.entry.author, post.entry.time)
        })
    }

    /// Goes on to the next picture, or back to the one before.
    pub(super) fn turn(&mut self, is_forward: bool) {
        let all = self.pictures();
        let place = all
            .iter()
            .position(|shown| Some(shown.of) == self.files.viewed);
        let next = place.and_then(|place| {
            if is_forward {
                place.checked_add(1)
            } else {
                place.checked_sub(1)
            }
        });
        if let Some(next) = next.and_then(|next| all.get(next)) {
            self.files.viewed = Some(next.of);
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
                let has_begun = self.files.hear(news);
                if let Some((of, place)) = self.files.awaited
                    && self.files.path(of).is_some()
                {
                    self.files.awaited = None;
                    // Whoever has gone on to something else is not called back.
                    if self.open == Some(place) && self.is_talking() {
                        return Ok(self.handle_files(Action::Look(Some(of))));
                    }
                }
                if !has_begun {
                    return Ok(Task::none());
                }
                // If it takes longer after all, there is something to say about it.
                let moment = tokio::time::sleep(MOMENT);
                Ok(Task::perform(moment, |()| Message::Tick))
            }
            Event::Details(news) => {
                self.files.details.extend(news);
                Ok(Task::none())
            }
            Event::Inside(news) => Ok(self.hear_inside(news)),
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
        if let (Draft::Ready(ready, _), Some(most)) = (&draft, self.largest(conversation))
            && ready.size > u64::from(most) << 20
        {
            // Nobody would accept it.
            self.send(Command::Detach(number));
            if let Some(chat) = self.chats.get_mut(&conversation) {
                chat.take_back(number);
            }
            self.dispatch(conversation);
            let refusal = Refusal::TooLarge(most);
            return self.toast(Tone::Bad, orders::refusal(self.ui.lang, refusal));
        }
        let Some(file) = self.attached(conversation, number) else {
            return Task::none();
        };
        file.draft = draft;
        self.dispatch(conversation);
        Task::none()
    }

    fn attached(&mut self, conversation: ConversationId, number: u64) -> Option<&mut Attached> {
        self.chats.get_mut(&conversation)?.attached(number)
    }

    fn hear_file_notice(&mut self, notice: Notice) -> Result<Task<Message>, Event> {
        let lang = self.ui.lang;
        let about =
            |note: &FileNote| Message::OpenAt(note.conversation, note.of.message, note.place);
        let (tone, text, target) = match notice {
            Notice::NoFiles(peers) => {
                let names: Vec<String> = peers.iter().map(|peer| self.name(*peer)).collect();
                let names = i18n::everybody(lang, &names);
                let text = self.ui.say(Phrase::NoFiles).replace("{a}", &names);
                (Tone::Bad, text, None)
            }
            Notice::FileWanted(peer, note) => {
                let text = i18n::tell(
                    lang,
                    Phrase::FileWanted,
                    &self.name_in(note.conversation, peer),
                    &note.name,
                );
                (Tone::Good, text, Some(about(&note)))
            }
            Notice::FileAnswered(peer, note, agrees) => {
                let (tone, phrase) = if agrees {
                    (Tone::Good, Phrase::FileGiven)
                } else {
                    (Tone::Bad, Phrase::FileRefused)
                };
                let name = self.name_in(note.conversation, peer);
                let text = i18n::tell(lang, phrase, &name, &note.name);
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
pub(super) fn outside(
    work: impl FnOnce() -> Result<(), opener::OpenError> + Send + 'static,
) -> Task<Message> {
    let work = tokio::task::spawn_blocking(work);
    Task::perform(work, |done| {
        let failure = done.map(Result::err).ok().flatten();
        if let Some(error) = &failure {
            tracing::warn!(%error, "something could not be opened");
        }
        Message::Opened(failure.is_none())
    })
}

/// Shows where a file lies. Not everybody can point at it, but its folder always opens.
pub(super) fn show(path: &Path) -> Result<(), opener::OpenError> {
    let Err(error) = lanlah_desktop::reveal(path) else {
        return Ok(());
    };
    match path.parent() {
        Some(folder) if error.kind() != io::ErrorKind::NotFound => {
            tracing::debug!(%error, "only the folder is shown");
            opener::open(folder)
        }
        _ => Err(opener::OpenError::Io(error)),
    }
}

/// Opens a link, file or folder with whatever the system uses for it.
pub(super) fn open_outside(target: impl Into<PathBuf>) -> Task<Message> {
    let target = target.into();
    outside(move || opener::open(target))
}

/// Lets the user decide where to put something.
pub(super) fn choose_place(
    file: &Attachment,
    folder: &Path,
    then: impl Fn(PathBuf) -> Message + Send + 'static,
) -> Task<Message> {
    let name = file.name.clone();
    if !matches!(file.media, Media::Folder { .. }) {
        return save_as(name, folder, then);
    }
    let dialog = search_from(folder);
    let chosen = async move { dialog.pick_folder().await };
    Task::perform(chosen, move |found| {
        let path = found.map(|found| found.path().join(&name));
        path.map_or(Message::CloseMenu, &then)
    })
}

/// The same for a single file.
pub(super) fn save_as(
    name: String,
    folder: &Path,
    then: impl Fn(PathBuf) -> Message + Send + 'static,
) -> Task<Message> {
    let dialog = search_from(folder);
    let chosen = async move {
        if let Some(stem) = name.strip_suffix(".jxl") {
            // Not every program knows it yet, so there is something else to choose.
            let dialog = dialog.set_file_name(format!("{stem}.png"));
            let dialog = dialog.add_filter("PNG", &["png"]);
            dialog.add_filter("JPEG XL", &["jxl"]).save_file().await
        } else {
            dialog.set_file_name(name).save_file().await
        }
    };
    Task::perform(chosen, move |found| {
        let path = found.map(|found| found.path().to_owned());
        path.map_or(Message::CloseMenu, &then)
    })
}

/// A dialog of the system that begins in a folder. It only knows those that exist.
fn search_from(folder: &Path) -> rfd::AsyncFileDialog {
    let folder = if folder.is_dir() {
        Some(folder)
    } else {
        folder.parent()
    };
    let dialog = rfd::AsyncFileDialog::new();
    match folder {
        Some(folder) => dialog.set_directory(folder),
        None => dialog,
    }
}

/// Everything there is to know about a picture.
pub(crate) fn shown(
    of: AttachmentId,
    file: &Attachment,
    path: PathBuf,
    author: PeerId,
    time: Timestamp,
) -> Option<Shown> {
    let Media::Image {
        width,
        height,
        preview,
    } = &file.media
    else {
        return None;
    };
    Some(Shown {
        of,
        name: file.name.clone(),
        path,
        author,
        time,
        width: *width,
        height: *height,
        bytes: file.size,
        blur: Glimpse::decode(preview).blur,
    })
}

/// The clipboard. Some systems ask whoever has copied something when it is pasted, so it has
/// to stay open.
static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

fn with_clipboard<T>(work: impl FnOnce(&mut Clipboard) -> Result<T, arboard::Error>) -> Option<T> {
    let mut clipboard = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
    if clipboard.is_none() {
        *clipboard = Clipboard::new().ok();
    }
    work(clipboard.as_mut()?).ok()
}

/// What pasting means if there is something else than text in the clipboard: files that the
/// user has copied in their folder, or a picture.
pub(crate) fn pasted(conversation: ConversationId) -> Option<Action> {
    let files = with_clipboard(|clipboard| clipboard.get().file_list());
    if let Some(files) = files.filter(|files| !files.is_empty()) {
        return Some(Action::Attach(conversation, files));
    }
    let text = with_clipboard(|clipboard| clipboard.get().text());
    if text.is_some_and(|text| !text.is_empty()) {
        // Tables and web pages come with a picture of themselves.
        return None;
    }
    let picture = with_clipboard(|clipboard| clipboard.get().image())?;
    let mut pixels = picture.bytes.into_owned();
    let (dots, _) = pixels.as_chunks_mut::<4>();
    if dots.iter().all(|[.., alpha]| *alpha == 0) {
        // Not every program knows that this is about how opaque it is.
        for [.., alpha] in dots {
            *alpha = 255;
        }
    }
    let picture = Raw {
        width: picture.width as u32,
        height: picture.height as u32,
        pixels,
    };
    Some(Action::Paste(conversation, Arc::new(picture)))
}

/// Copies a picture for other programs.
fn copy_picture(path: &Path) -> bool {
    let picture = pictures::unpack(path);
    let picture = picture.map_err(|error| tracing::warn!(%error, "a picture cannot be copied"));
    let Ok(picture) = picture else {
        return false;
    };
    let picture = arboard::ImageData {
        width: picture.width as usize,
        height: picture.height as usize,
        bytes: picture.pixels.into(),
    };
    with_clipboard(|clipboard| clipboard.set().image(picture)).is_some()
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

    #[test]
    fn nothing_is_said_about_what_is_there_in_a_moment() {
        let of = |position| AttachmentId {
            message: OpId::from_bytes([1; 16]),
            position,
        };
        let mut state = State::default();
        let hear = |state: &mut State, position, news| {
            let standings = Vec::new();
            let info = FileInfo {
                state: news,
                picked: None,
                standings,
                watched: None,
                made_room: false,
            };
            state.hear(vec![(of(position), info)])
        };
        let waiting = || FileState::Waiting(Way::default());
        assert!(hear(&mut state, 0, waiting()));
        assert!(!hear(&mut state, 0, FileState::Arriving(Way::default())));
        assert!(state.has_just_begun(of(0)));
        // It takes longer after all.
        let earlier = Instant::now().checked_sub(MOMENT).unwrap();
        state.begun.insert(of(0), earlier);
        assert!(!state.has_just_begun(of(0)));
        // Whoever asks for something gets to see at once that it is coming.
        assert!(!hear(&mut state, 1, FileState::Away));
        assert!(!hear(&mut state, 1, waiting()));
        assert!(!state.has_just_begun(of(1)));
        hear(&mut state, 0, FileState::Away);
        assert!(state.begun.is_empty());
    }
}
