//! What the user is told about while they do something else.
//!
//! Every conversation has at most one notice, which says what was written last. It goes away
//! as soon as the user has read it, wherever they did.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use iced::Task;
use lanlah_desktop::{Answer, Button, Herald, Notice, Reply, Urgency};
use lanlah_engine::settings::Wording;
use lanlah_engine::wire::control::Availability;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::{Body, Timestamp};
use lanlah_engine::wire::order::Right;
use lanlah_engine::{Command, Content, Entry, Interest, Kind, Voices};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use super::chat::gist;
use super::{App, Message, voice};
use crate::ui::i18n::{self, Counted, Phrase};

/// Messages that one notice shows.
const LINES: usize = 4;
/// Letters of a message that a notice shows.
const LETTERS: usize = 160;
/// What arrives within this time is told at once.
const MOMENT: Duration = Duration::from_millis(200);
/// Whoever writes a lot does not get attention for every single line.
const PAUSE: Duration = Duration::from_secs(4);

/// What a notice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Topic {
    /// Somebody has written something there.
    Conversation(ConversationId),
    /// They call.
    Call(PeerId),
    /// Somebody is alone in the voice of a group.
    Voice(ConversationId),
    /// The group lets the user speak.
    Word(ConversationId),
    /// Something else, which has a number.
    Other(u64),
    /// Everything goes on without the window.
    Stays,
}

/// What a button of a notice does.
const ANSWER: &str = "answer";
const DECLINE: &str = "decline";
const JOIN: &str = "join";
const SPEAK: &str = "speak";

/// Something that the user was told and has not seen yet.
#[derive(Debug)]
struct Told {
    /// By which the system knows it.
    tag: String,
    /// Where a press on it leads.
    target: Option<Message>,
}

/// What was written in a conversation that the user has not read yet.
#[derive(Debug, Default)]
struct Missed {
    /// The latest messages.
    lines: Vec<(OpId, String)>,
    /// How far they go.
    up_to: Timestamp,
    /// How many there were when the user was told about them, and when that was.
    told: Option<(u32, Instant)>,
}

/// Everything about what the user is told.
pub(crate) struct State {
    herald: Option<Herald>,
    /// Whether it makes sense to try that again.
    is_mute: bool,
    answers: UnboundedSender<Answer>,
    told: HashMap<Topic, Told>,
    missed: HashMap<ConversationId, Missed>,
    /// Where something has arrived a moment ago.
    due: HashSet<ConversationId>,
    /// The number of the next notice.
    next: u64,
}

impl State {
    /// Also returns what the user does with notices.
    pub(super) fn new() -> (Self, UnboundedReceiver<Answer>) {
        let (answers, answered) = mpsc::unbounded_channel();
        let this = Self {
            herald: None,
            is_mute: false,
            answers,
            told: HashMap::new(),
            missed: HashMap::new(),
            due: HashSet::new(),
            next: 0,
        };
        (this, answered)
    }
}

/// Cuts a text that is too long for a notice.
fn shortened(text: &str) -> String {
    let mut letters = text.char_indices();
    match letters.nth(LETTERS) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// Whether a text calls somebody by their name, or by the first word of it.
fn calls(text: &str, name: &str, number: Option<(usize, usize)>) -> bool {
    /// Arabic writes these together with the next word.
    const PARTICLES: [char; 5] = ['و', 'ف', 'ب', 'ل', 'ك'];

    let (text, name) = (text.to_lowercase(), name.trim().to_lowercase());
    let has = |name: &str| {
        text.match_indices(name).any(|(start, _)| {
            let before = text[..start]
                .trim_end_matches(PARTICLES)
                .chars()
                .next_back();
            let rest = &text[start + name.len()..];
            let is_apart = |letter: Option<char>| !letter.is_some_and(char::is_alphanumeric);
            is_apart(before) && is_apart(rest.chars().next()) && !is_about_another(rest, number)
        })
    };
    // Shorter words are too often something else.
    let first = name.split_whitespace().next();
    let first = first.filter(|first| first.chars().count() >= 3);
    !name.is_empty() && (has(&name) || first.is_some_and(has))
}

/// Whether a number right behind a name says that somebody else with that name is meant. Any other
/// number is a part of the sentence.
fn is_about_another(rest: &str, number: Option<(usize, usize)>) -> bool {
    let Some((own, all)) = number else {
        return false;
    };
    let digits = rest.trim_start().chars().map_while(|c| match c {
        '٠'..='٩' => Some(u32::from(c) - u32::from('٠')),
        c => c.to_digit(10),
    });
    let said = digits
        .take(3)
        .fold(0, |number, digit| number * 10 + digit as usize);
    said != own && (1..=all).contains(&said)
}

/// Whether a text calls everybody.
fn calls_all(text: &str) -> bool {
    /// People are used to different words for it.
    const WORDS: [&str; 5] = ["@everybody", "@everyone", "@all", "@الجميع", "@الكل"];

    let text = text.to_lowercase();
    WORDS.iter().any(|word| {
        let mut found = text.match_indices(word);
        found.any(|(start, _)| {
            let after = text[start + word.len()..].chars().next();
            let before = text[..start].chars().next_back();
            // An address such as team@all.example is something else.
            !after.is_some_and(char::is_alphanumeric) && !before.is_some_and(char::is_alphanumeric)
        })
    })
}

/// Whether somebody has called in vain.
const fn is_missed_call(entry: &Entry) -> bool {
    matches!(
        entry.content,
        Content::Event(Body::Called { seconds: None })
    )
}

impl App {
    /// Whether something in a conversation is meant for the user in particular.
    fn is_meant(&self, entry: &Entry) -> bool {
        let Content::Message { text, reply, .. } = &entry.content else {
            // Votes need everybody, and calls are for nobody else.
            return true;
        };
        let original = reply.as_ref().and_then(|quote| quote.original.as_ref());
        let is_answer = original.is_some_and(|original| original.author == self.me);
        let is_for_all =
            || calls_all(text) && self.may(entry.conversation, entry.author, Right::MentionAll);
        let number = self.own_number(entry.conversation);
        is_answer || calls(text, &self.settings.profile.name, number) || is_for_all()
    }

    /// Something was written in a conversation, or has changed there.
    pub(super) fn note_entries(
        &mut self,
        conversation: ConversationId,
        added: &[Entry],
        changed: &[Entry],
    ) {
        let Some(chat) = self.chats.get(&conversation) else {
            return;
        };
        let is_group = matches!(chat.info.kind, Kind::Group { .. });
        let lang = self.ui.lang;
        let line = |entry: &Entry| {
            let (text, is_said) = match &entry.content {
                Content::Message {
                    text, attachments, ..
                } => {
                    let files: Vec<_> = attachments.iter().map(|file| file.name.clone()).collect();
                    (gist(lang, text, &files), true)
                }
                Content::Proposal(_) => (self.ui.say(Phrase::VoteBegan).to_owned(), true),
                Content::Event(_) if is_missed_call(entry) => {
                    let name = self.name_in(entry.conversation, entry.author);
                    (i18n::tell(lang, Phrase::MissedCall, &name, ""), false)
                }
                Content::Event(_) | Content::Deleted => return None,
            };
            let text = shortened(&text);
            Some(if is_group && is_said {
                let name = self.name_in(entry.conversation, entry.author);
                i18n::attribute(lang, &name, &text)
            } else {
                text
            })
        };
        let news = added
            .iter()
            .filter(|entry| entry.author != self.me && !self.is_blocked(entry.author));
        let mut is_meant = false;
        let mut lines = Vec::new();
        for entry in news {
            if let Some(line) = line(entry) {
                is_meant |= self.is_meant(entry);
                lines.push((entry.id, line, entry.place));
            }
        }
        let changed: Vec<_> = changed
            .iter()
            .map(|entry| (entry.id, line(entry)))
            .collect();

        let missed = self.notices.missed.entry(conversation).or_default();
        for (id, line, place) in lines {
            missed.lines.push((id, line));
            missed.up_to = missed.up_to.max(place);
        }
        let too_many = missed.lines.len().saturating_sub(LINES);
        missed.lines.drain(..too_many);
        // Whatever somebody takes back has to go from here as well.
        let mut is_other = false;
        for (id, now) in changed {
            let Some(place) = missed.lines.iter().position(|(known, _)| *known == id) else {
                continue;
            };
            is_other = true;
            match now {
                Some(now) => missed.lines[place].1 = now,
                None => drop(missed.lines.remove(place)),
            }
        }
        if let Some(chat) = self.chats.get_mut(&conversation) {
            chat.is_meant |= is_meant;
        }
        if is_other {
            self.announce(conversation, Urgency::Quiet);
        }
    }

    /// The teacher picks the user, who may be looking at something else.
    fn note_word(&mut self, before: &Voices) {
        let now = &self.voice.voices;
        if before.has_word == now.has_word {
            return;
        }
        let Some(place) = now.own.or(before.own).map(|own| own.conversation) else {
            return;
        };
        if !now.has_word {
            self.withdraw(Topic::Word(place));
            return;
        }
        let Some(chat) = self.chats.get(&place).filter(|_| !self.is_focused) else {
            return;
        };
        let notice = Notice {
            title: self.conversation_name(&chat.info),
            text: self.ui.say(Phrase::MaySpeakNow).to_owned(),
            buttons: vec![Button {
                id: SPEAK.to_owned(),
                text: self.ui.say(Phrase::SwitchMicrophoneOn).to_owned(),
            }],
            urgency: Urgency::Call,
            ..Notice::default()
        };
        self.tell(Topic::Word(place), notice, Some(Message::Open(place)));
    }

    /// There is more to read in a conversation than before. That is told in a moment, because
    /// there may be more to come.
    pub(super) fn expect_notice(&mut self, conversation: ConversationId) -> Task<Message> {
        if self.is_focused || !self.notices.due.insert(conversation) {
            return Task::none();
        }
        let missed = self.notices.missed.get(&conversation);
        let told = missed.and_then(|missed| missed.told);
        let pause = told.map_or(Duration::ZERO, |(_, at)| PAUSE.saturating_sub(at.elapsed()));
        let moment = tokio::time::sleep(pause.max(MOMENT));
        Task::perform(moment, move |()| Message::Announce(conversation))
    }

    /// Tells the user what they have missed in a conversation.
    pub(super) fn announce_news(&mut self, conversation: ConversationId) {
        self.notices.due.remove(&conversation);
        self.announce(conversation, Urgency::Usual);
    }

    fn announce(&mut self, conversation: ConversationId, urgency: Urgency) {
        let Some(chat) = self.chats.get(&conversation) else {
            return;
        };
        let (count, is_missed) = (chat.info.unread, chat.info.unread > 0);
        // While a conversation catches up, there is always more to come.
        if self.is_focused || !is_missed || !chat.is_wanted() || chat.catching_up.is_some() {
            return;
        }
        let topic = Topic::Conversation(conversation);
        let name = self.conversation_name(&chat.info);
        let is_told = self.notices.told.contains_key(&topic);
        let missed = self.notices.missed.entry(conversation).or_default();
        // Either there is more than the last time, or something has changed about that.
        let is_more = !is_told || missed.told.is_none_or(|(known, _)| count > known);
        if is_more == (urgency == Urgency::Quiet) {
            return;
        }
        let at = missed.told.filter(|_| !is_more).map(|(_, at)| at);
        missed.told = Some((count, at.unwrap_or_else(Instant::now)));
        let lines: Vec<_> = missed.lines.iter().map(|(_, line)| line.clone()).collect();
        let said = if lines.is_empty() {
            // That much has arrived at once that nobody has looked at every single message.
            let preview = chat.info.preview.as_ref();
            preview.map_or_else(String::new, |preview| {
                let text = gist(self.ui.lang, &preview.text, &preview.files);
                shortened(&text)
            })
        } else {
            lines.join("\n")
        };
        let news = Counted::NewMessages.say(self.ui.lang, count as usize);
        let (title, text) = match self.settings.notices.wording {
            Wording::Everything if count as usize > lines.len() => {
                (name, format!("{said}\n{news}"))
            }
            Wording::Everything => (name, said),
            Wording::Sender => (name, news),
            Wording::Nothing => ("LANlah".to_owned(), news),
        };
        let can_answer = chat.info.joined && self.settings.notices.wording != Wording::Nothing;
        let reply = can_answer.then(|| Reply {
            hint: format!("{} {title}", self.ui.say(Phrase::WriteTo)),
            send: self.ui.say(Phrase::Send).to_owned(),
        });
        let notice = Notice {
            title,
            text,
            reply,
            urgency,
            ..Notice::default()
        };
        if self.settings.notices.messages {
            self.tell(topic, notice, Some(Message::Open(conversation)));
        }
    }

    /// Somebody has begun or stopped calling, or has joined or left a voice.
    pub(super) fn note_voices(&mut self, before: &Voices) {
        let now = self.voice.voices.clone();
        for peer in now.calls.iter().filter(|peer| !before.calls.contains(peer)) {
            let phrase = |id: &str, phrase| Button {
                id: id.to_owned(),
                text: self.ui.say(phrase).to_owned(),
            };
            let notice = Notice {
                title: self.name(*peer),
                text: self.ui.say(Phrase::IsCalling).to_owned(),
                buttons: vec![
                    phrase(DECLINE, Phrase::DeclineCall),
                    phrase(ANSWER, Phrase::AnswerCall),
                ],
                urgency: Urgency::Call,
                ..Notice::default()
            };
            if self.settings.notices.calls && !self.is_focused {
                self.tell(Topic::Call(*peer), notice, Some(Message::Meet(*peer)));
            }
        }
        for peer in before.calls.iter().filter(|peer| !now.calls.contains(peer)) {
            self.withdraw(Topic::Call(*peer));
        }

        self.note_word(before);

        let place = |voices: &Voices, wanted| {
            let own = voices.own.iter();
            let others = voices.others.iter().map(|(_, there, _)| there);
            own.chain(others).any(|there| there.conversation == wanted)
        };
        let is_with_others = now.own.is_some();
        for (peer, there, _) in &now.others {
            let conversation = there.conversation;
            let Some(chat) = self.chats.get(&conversation) else {
                continue;
            };
            let is_news = !place(before, conversation) && !is_with_others && !self.is_focused;
            let is_group = matches!(chat.info.kind, Kind::Group { .. });
            let is_wanted = chat.info.interest == Interest::Everything;
            if !is_news || !is_group || !is_wanted || !self.settings.notices.voices {
                continue;
            }
            let notice = Notice {
                title: self.conversation_name(&chat.info),
                text: i18n::tell(
                    self.ui.lang,
                    Phrase::VoiceBegan,
                    &self.name_in(conversation, *peer),
                    "",
                ),
                buttons: vec![Button {
                    id: JOIN.to_owned(),
                    text: self.ui.say(Phrase::JoinVoice).to_owned(),
                }],
                ..Notice::default()
            };
            let topic = Topic::Voice(conversation);
            self.tell(topic, notice, Some(Message::Open(conversation)));
        }
        let told: Vec<_> = self.notices.told.keys().copied().collect();
        for topic in told {
            if let Topic::Voice(conversation) = topic
                && (is_with_others || !place(&now, conversation))
            {
                self.withdraw(topic);
            }
        }
    }

    /// Tells something that would otherwise only be seen in the window.
    pub(super) fn tell_aside(&mut self, text: String, target: Option<Message>) {
        if self.is_focused || !self.settings.notices.others {
            return;
        }
        let notice = Notice {
            title: "LANlah".to_owned(),
            text,
            ..Notice::default()
        };
        let topic = Topic::Other(self.notices.next);
        self.tell(topic, notice, target);
    }

    /// Tells something that a plugin or a program wants the user to know.
    pub(super) fn tell_from(&mut self, title: String, text: String) {
        let notice = Notice {
            title,
            text,
            ..Notice::default()
        };
        let topic = Topic::Other(self.notices.next);
        self.tell(topic, notice, None);
    }

    /// Tells that everything goes on without the window.
    pub(super) fn tell_that_it_stays(&mut self) {
        let phrase = match self.desktop.has_place {
            true if cfg!(target_os = "macos") => Phrase::StaysTextInBar,
            true => Phrase::StaysText,
            false => Phrase::StaysTextWithoutIcon,
        };
        let notice = Notice {
            title: self.ui.say(Phrase::StaysTitle).to_owned(),
            text: self.ui.say(phrase).to_owned(),
            ..Notice::default()
        };
        self.tell(Topic::Stays, notice, None);
    }

    /// Shows what a notice looks like.
    pub(super) fn try_notice(&mut self) {
        let notice = Notice {
            title: "LANlah".to_owned(),
            text: self.ui.say(Phrase::NoticeTrial).to_owned(),
            has_sound: self.settings.notices.sound,
            ..Notice::default()
        };
        self.tell(Topic::Other(self.notices.next), notice, None);
    }

    fn tell(&mut self, topic: Topic, mut notice: Notice, target: Option<Message>) {
        if self.availability == Availability::Busy || self.engine.is_none() {
            return;
        }
        let told = self.notices.told.entry(topic).or_insert_with(|| {
            self.notices.next += 1;
            Told {
                tag: self.notices.next.to_string(),
                target: None,
            }
        });
        told.target = target;
        notice.tag.clone_from(&told.tag);
        // Calls ring by themselves.
        notice.has_sound = self.settings.notices.sound && notice.urgency == Urgency::Usual;
        if cfg!(feature = "remote") {
            // Tests stay out of the way of whoever is using the computer.
            let Notice { title, text, .. } = notice;
            tracing::info!(?topic, title, text, "the user would be told");
            return;
        }
        if self.notices.herald.is_none() && !self.notices.is_mute {
            self.introduce();
        }
        if let Some(herald) = &self.notices.herald {
            herald.tell(notice);
        }
    }

    /// Introduces LANlah to the part of the system that shows notices.
    fn introduce(&mut self) {
        let answers = self.notices.answers.clone();
        // Nobody listens any more while quitting.
        let herald = self
            .sign_file()
            .and_then(|icon| Herald::new(icon, move |answer| drop(answers.send(answer))));
        match herald {
            Ok(herald) => self.notices.herald = Some(herald),
            Err(error) => {
                tracing::warn!(%error, "there are no notices");
                self.notices.is_mute = true;
            }
        }
    }

    /// The file with the icon of LANlah, which has to exist as long as notices do.
    fn sign_file(&self) -> std::io::Result<PathBuf> {
        let icon = include_bytes!("../../../../assets/icon/lanlah-256.png");
        let file = self.paths.icon();
        if std::fs::read(&file).is_ok_and(|known| known == icon) {
            return Ok(file);
        }
        std::fs::write(&file, icon).map(|()| file)
    }

    fn withdraw(&mut self, topic: Topic) {
        let Some(told) = self.notices.told.remove(&topic) else {
            return;
        };
        tracing::debug!(?topic, "the user does not need that any more");
        if let Some(herald) = &self.notices.herald {
            herald.withdraw(&told.tag);
        }
    }

    /// Takes back whatever the user has seen in the meantime.
    pub(super) fn follow_notices(&mut self) {
        if self.engine.is_none() {
            self.notices.herald = None;
            return;
        }
        let chats = &self.chats;
        let is_read = |conversation: &ConversationId, missed: &Missed| {
            let info = chats.get(conversation).map(|chat| &chat.info);
            info.is_none_or(|info| info.unread == 0 || info.read_up_to >= missed.up_to)
        };
        let read = self.notices.missed.iter();
        let read = read.filter(|(id, missed)| is_read(id, missed));
        let read: Vec<_> = read.map(|(id, _)| *id).collect();
        for conversation in read {
            self.notices.missed.remove(&conversation);
            self.withdraw(Topic::Conversation(conversation));
        }
        if self.is_focused {
            self.withdraw(Topic::Stays);
        }
    }

    /// The user has done something with a notice.
    pub(super) fn handle_answer(&mut self, answer: Answer) -> Task<Message> {
        let (Answer::Open { tag, .. } | Answer::Button { tag, .. } | Answer::Reply { tag, .. }) =
            &answer;
        let mut told = self.notices.told.iter();
        let topic = told.find_map(|(topic, told)| (told.tag == *tag).then_some(*topic));
        match (topic, answer) {
            (topic, Answer::Open { token, .. }) => {
                let target = topic.and_then(|topic| {
                    let told = self.notices.told.get(&topic)?;
                    Some((topic, told.target.clone()?))
                });
                let raised = self.raise(token);
                let Some((topic, target)) = target else {
                    return raised;
                };
                if matches!(topic, Topic::Other(_)) {
                    self.withdraw(topic);
                }
                Task::batch([raised, self.handle(target)])
            }
            (Some(Topic::Call(peer)), Answer::Button { id, .. }) if id == ANSWER => {
                self.handle_voice(voice::Action::Answer(peer))
            }
            (Some(Topic::Call(peer)), Answer::Button { .. }) => {
                self.handle_voice(voice::Action::Decline(peer))
            }
            (Some(topic @ Topic::Voice(conversation)), Answer::Button { .. }) => {
                self.withdraw(topic);
                self.handle_voice(voice::Action::Join(conversation))
            }
            (Some(topic @ Topic::Word(_)), Answer::Button { .. }) => {
                self.withdraw(topic);
                if self.voice.voices.has_word {
                    self.send(Command::Mute(false));
                }
                Task::none()
            }
            (Some(Topic::Conversation(conversation)), Answer::Reply { text, .. }) => {
                self.sent += 1;
                self.send(Command::Post {
                    conversation,
                    text: text.trim().to_owned(),
                    reply_to: None,
                    files: Vec::new(),
                });
                // Whoever answers has read what they were told.
                let up_to = self.notices.missed.get(&conversation);
                let up_to = up_to.map(|missed| missed.up_to);
                if let Some(up_to) = up_to.filter(|up_to| *up_to > Timestamp::default()) {
                    if let Some(chat) = self.chats.get_mut(&conversation) {
                        chat.info.read_up_to = up_to.max(chat.info.read_up_to);
                    }
                    self.send(Command::MarkRead(conversation, up_to));
                }
                self.withdraw(Topic::Conversation(conversation));
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// What tests do with the latest notice.
    #[cfg(feature = "remote")]
    pub(super) fn answer_latest(&mut self, what: &str) -> Task<Message> {
        let told = self.notices.told.values().map(|told| told.tag.clone());
        let Some(tag) = told.max_by_key(|tag| tag.parse::<u64>().ok()) else {
            tracing::error!("there is no notice");
            return Task::none();
        };
        let token = None;
        let answer = match what.split_once(' ') {
            Some(("reply", text)) => Answer::Reply {
                tag,
                text: text.to_owned(),
            },
            Some(("press", id)) => Answer::Button {
                tag,
                id: id.to_owned(),
                token,
            },
            _ => Answer::Open { tag, token },
        };
        self.handle_answer(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_whole_words() {
        for (text, name, is_called) in [
            ("salem, are you there?", "Salem", true),
            ("ask Salem's brother", "Salem", true),
            ("Jerusalem is far", "Salem", false),
            ("where is basma", "Basma Al Harthy", true),
            ("the Harthy family", "Basma Al Harthy", false),
            ("al is short", "Al Harthy", false),
            ("يا سالم تعال", "سالم", true),
            ("أخبر خالد وسالم", "سالم", true),
            ("هذا لسالم", "سالم", true),
            ("المسالم", "سالم", false),
            ("anything", "", false),
            ("anything", "  ", false),
        ] {
            assert_eq!(calls(text, name, None), is_called, "{name} in {text}");
        }
    }

    #[test]
    fn a_number_says_which_of_them_is_called() {
        // The user is the first one of two.
        for (text, is_called) in [
            ("Ahmed, are you there?", true),
            ("Ahmed 1, are you there?", true),
            ("Ahmed 2, are you there?", false),
            ("Ahmed 5 minutes please", true),
            ("only Ahmed 2 and Ahmed 1", true),
        ] {
            assert_eq!(calls(text, "Ahmed", Some((1, 2))), is_called, "{text}");
        }
        assert!(calls("يا أحمد ٢ تعال", "أحمد", Some((2, 2))));
        assert!(!calls("يا أحمد ٢ تعال", "أحمد", Some((1, 2))));
        assert!(calls("Ahmed 2, are you there?", "Ahmed", None));
    }

    #[test]
    fn everybody_can_be_called_at_once() {
        for (text, is_called) in [
            ("@everybody we begin", true),
            ("Hello @Everyone!", true),
            ("(@all)", true),
            ("@الجميع نبدأ الآن", true),
            ("تعالوا يا @الكل", true),
            ("write to team@all.example", false),
            ("@allison knows", false),
            ("everybody knows", false),
        ] {
            assert_eq!(calls_all(text), is_called, "{text}");
        }
    }

    #[test]
    fn long_messages_are_cut() {
        assert_eq!(shortened("سلام"), "سلام");
        let long = "ab ".repeat(100);
        let short = shortened(&long);
        assert_eq!(short.chars().count(), LETTERS + 1);
        assert!(short.ends_with("a…"), "{short}");
    }
}
