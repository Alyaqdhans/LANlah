//! How conversations are kept: their chains, their rules and the room they take.

use std::collections::HashSet;

use iced::Task;
use lanlah_engine::settings::Files;
use lanlah_engine::wire::id::{ConversationId, OpId, PeerId};
use lanlah_engine::wire::op::Rule;
use lanlah_engine::{
    Command, Content, Entry, Event, Keep, Matter, Origin, Outcome, Proposal, Rules, Stored, Version,
};

use super::chat::Check;
use super::dialog::{self, Question, Topic};
use super::preferences::Page;
use super::{App, Menu, Message, Tone};
use crate::ui::i18n::{self, Phrase};

/// Something the user wants to happen to what is kept.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    /// Keeps messages of a conversation that long on this computer, or as long as usual.
    Keep(ConversationId, Option<Keep>),
    /// The same for all conversations about which the user has not decided anything.
    KeepAll(Option<Keep>),
    /// Checks everything in a conversation again.
    Check(ConversationId),
    /// Votes on a proposal, or votes differently.
    Vote(ConversationId, OpId, bool),
}

/// What is known about everything that is kept.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// What a message has said until now, oldest first.
    pub(crate) versions: Option<(OpId, Vec<Version>)>,
    /// Where the message comes from that the user wanted to know about last.
    pub(crate) origin: Option<Origin>,
    /// How much room everything takes.
    pub(crate) stored: Option<Stored>,
    /// Whether something has changed since that was found out, or since a conversation was
    /// inspected.
    has_changed: bool,
    /// Decisions the user has been told about.
    announced: HashSet<OpId>,
}

impl App {
    pub(super) fn handle_keeping(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Keep(conversation, keep) => {
                self.menu = None;
                if self.would_forget(conversation, keep) {
                    let question = Question::Forget(conversation, keep);
                    return self.handle_dialog(dialog::Action::Ask(question));
                }
                self.send(Command::SetKeep(conversation, keep));
                self.keeping.has_changed = true;
                self.refocus()
            }
            Action::KeepAll(keep) => {
                if self.would_forget_somewhere(keep) {
                    let question = Question::ForgetEverywhere(keep);
                    return self.handle_dialog(dialog::Action::Ask(question));
                }
                self.keep_all(keep);
                Task::none()
            }
            // The menu it was asked for in shows what comes of it.
            Action::Check(conversation) => {
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    chat.check = Some(Check::Running);
                }
                self.send(Command::Audit(conversation));
                Task::none()
            }
            Action::Vote(conversation, proposal, agrees) => {
                self.menu = None;
                self.send(Command::Vote {
                    conversation,
                    proposal,
                    agrees,
                });
                self.refocus()
            }
        }
    }

    /// Keeps the messages of all conversations that long, or as long as agreed.
    pub(super) fn keep_all(&mut self, keep: Option<Keep>) {
        self.configure(|settings| settings.storage.keep = keep);
        self.keeping.has_changed = true;
    }

    /// Whether something would disappear if the user decided this for a conversation.
    fn would_forget(&self, conversation: ConversationId, own: Option<Keep>) -> bool {
        let chat = self.chats.get(&conversation);
        let Some(insight) = chat.and_then(|chat| chat.insight.as_ref()) else {
            return false;
        };
        let keep = own
            .or(self.settings.storage.keep)
            .or(insight.rules.keep)
            .unwrap_or(Keep::USUAL);
        let oldest = insight.usage.and_then(|usage| usage.since);
        oldest.is_some_and(|oldest| oldest < keep.horizon(self.ui.time.now()))
    }

    /// The same for all conversations together. Which of them have an agreement or a choice of
    /// their own is not known here, so they count as well.
    fn would_forget_somewhere(&self, keep: Option<Keep>) -> bool {
        let horizon = keep.unwrap_or(Keep::USUAL).horizon(self.ui.time.now());
        let usage = self.keeping.stored.iter().flat_map(|stored| &stored.usage);
        usage
            .filter_map(|usage| usage.since)
            .any(|oldest| oldest < horizon)
    }

    /// What holds in a group at the moment.
    pub(super) fn current_rule(&self, group: ConversationId, topic: Topic) -> Rule {
        let chat = self.chats.get(&group);
        let rules = chat.and_then(|chat| chat.insight.as_ref());
        let rules = rules.map_or_else(Rules::default, |insight| insight.rules);
        match topic {
            Topic::Keep => Rule::Keep(match rules.keep.unwrap_or(Keep::USUAL) {
                Keep::Days(days) => Some(days),
                Keep::Forever => None,
            }),
            Topic::Room => Rule::Room(rules.room.unwrap_or(Files::default().room)),
            Topic::Large => Rule::Large(rules.large.unwrap_or(self.settings.files.large)),
        }
    }

    /// The conversation of which the user sees how it is kept.
    fn inspected(&self) -> Option<ConversationId> {
        match self.menu {
            Some((
                Menu::Chain(conversation) | Menu::Keep(conversation) | Menu::Files(conversation),
                _,
            )) => Some(conversation),
            _ if self.rights.is_some() => self.rights.as_ref().map(|page| page.group),
            _ => self.open.filter(|_| self.shows_details),
        }
    }

    /// Whether the user sees something that changes with everything that is written.
    pub(super) fn watches_storage(&self) -> bool {
        self.inspected().is_some() || self.shows_storage()
    }

    fn shows_storage(&self) -> bool {
        self.form.as_ref().map(|form| form.page) == Some(Page::Storage)
    }

    /// Finds out what the user wants to see about how things are kept.
    pub(super) fn inspect(&mut self) {
        self.keeping.has_changed = false;
        if let Some(conversation) = self.inspected() {
            self.send(Command::Inspect(conversation));
        }
        if self.shows_storage() {
            self.send(Command::Measure);
        }
    }

    /// Something has been written or forgotten. Everything has to be counted again then, so
    /// that waits for the next tick.
    pub(super) const fn inspect_soon(&mut self) {
        self.keeping.has_changed = true;
    }

    /// Finds it out again if it has changed.
    pub(super) fn keep_inspecting(&mut self) {
        let mut chats = self.chats.values();
        if self.keeping.has_changed && chats.all(|chat| chat.catching_up.is_none()) {
            self.inspect();
        }
    }

    pub(super) fn hear_keeping(&mut self, event: Event) -> Result<Task<Message>, Event> {
        match event {
            Event::CatchingUp(conversation, progress) => {
                let is_open = self.open == Some(conversation);
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    if is_open && chat.catching_up.is_none() && progress.is_some() {
                        chat.expect_news();
                    }
                    let is_over = chat.catching_up.is_some() && progress.is_none();
                    chat.catching_up = progress;
                    if is_over && chat.info.unread > 0 {
                        return Ok(self.expect_notice(conversation));
                    }
                }
            }
            Event::Insight(insight) => {
                if let Some(chat) = self.chats.get_mut(&insight.conversation) {
                    chat.insight = Some(*insight);
                }
            }
            Event::Audited(conversation, audit) => {
                if let Some(chat) = self.chats.get_mut(&conversation) {
                    chat.check = Some(Check::Done(audit));
                }
            }
            Event::Versions(message, versions) => {
                self.keeping.versions = Some((message, versions));
            }
            Event::Origin(origin) => self.keeping.origin = Some(*origin),
            Event::Stored(stored) => self.keeping.stored = Some(*stored),
            other => return Err(other),
        }
        Ok(Task::none())
    }

    /// Tells the user what their groups have decided just now.
    pub(super) fn announce_decisions(&mut self, changed: &[Entry]) -> Task<Message> {
        let mut decisions = Vec::new();
        for entry in changed {
            let (Content::Proposal(proposal), Some(chat)) =
                (&entry.content, self.chats.get(&entry.conversation))
            else {
                continue;
            };
            let (side, tone, phrase) = match proposal.outcome {
                Outcome::Accepted(_) => (&proposal.agree, Tone::Good, Phrase::GroupAccepted),
                Outcome::Rejected => (&proposal.disagree, Tone::Bad, Phrase::GroupRejected),
                Outcome::Open | Outcome::Expired => continue,
            };
            // Votes that arrive later do not change it any more, and whoever has decided it
            // has it in front of them.
            let is_own = side.last() == Some(&self.me);
            if self.keeping.announced.insert(proposal.id) && !is_own {
                let name = self.conversation_name(&chat.info);
                let matter = self.matter(entry.conversation, &proposal.matter);
                let matter = one_line(self.ui.lang, &matter);
                decisions.push((tone, i18n::tell(self.ui.lang, phrase, &name, &matter)));
            }
        }
        let toasts = decisions.into_iter();
        let toasts = toasts.map(|(tone, text)| self.toast(tone, text));
        Task::batch(toasts.collect::<Vec<_>>())
    }
}

/// How long something is kept, as something to choose.
pub(crate) fn keep(lang: i18n::Lang, keep: Keep) -> String {
    use i18n::Counted;

    match keep {
        Keep::Forever => {
            let text = Phrase::ForEver.get(lang);
            let mut letters = text.chars();
            let first = letters.next().map(char::to_uppercase);
            first.into_iter().flatten().chain(letters).collect()
        }
        Keep::Days(days) if days % 365 == 0 => Counted::KeptYears.say(lang, days as usize / 365),
        Keep::Days(days) if days % 30 == 0 => Counted::KeptMonths.say(lang, days as usize / 30),
        Keep::Days(days) => Counted::KeptDays.say(lang, days as usize),
    }
}

/// The same for the middle of a sentence.
pub(crate) fn keep_for(lang: i18n::Lang, time: Keep) -> String {
    match time {
        Keep::Forever => Phrase::ForEver.get(lang).to_owned(),
        Keep::Days(_) => Phrase::For.get(lang).replace("{a}", &keep(lang, time)),
    }
}

/// Says whose proposal it is.
pub(crate) fn proposer(lang: i18n::Lang, proposal: &Proposal, me: PeerId, name: &str) -> String {
    let is_rule = matches!(proposal.matter, Matter::Rule(_));
    let phrase = match (is_rule, proposal.author == me) {
        (true, true) => Phrase::ProposedByYou,
        (true, false) => Phrase::Proposes,
        (false, true) => Phrase::SuggestedByYou,
        (false, false) => Phrase::Suggests,
    };
    i18n::tell(lang, phrase, name, "")
}

/// Something that stands on several lines, in a single one.
pub(crate) fn one_line(lang: i18n::Lang, text: &str) -> String {
    text.replace('\n', &format!("{} ", lang.semicolon()))
}

/// A rule in a few words.
pub(crate) fn rule(lang: i18n::Lang, rule: Rule) -> String {
    let room = |mebibytes: u32| i18n::bytes(u64::from(mebibytes) << 20);
    let (phrase, about) = match rule {
        Rule::Keep(days) => {
            let time = days.map_or(Keep::Forever, Keep::Days);
            (Phrase::RuleKeep, keep_for(lang, time))
        }
        Rule::Room(mebibytes) => (Phrase::RuleRoom, room(mebibytes)),
        Rule::Large(mebibytes) => (Phrase::RuleLarge, room(mebibytes)),
        // Newer versions may know others, but they are not shown at all.
        _ => return String::new(),
    };
    phrase.get(lang).replace("{a}", &about)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::i18n::Lang;

    #[test]
    fn rules_read_like_sentences() {
        let say = |lang, this| rule(lang, this).replace(['\u{2066}', '\u{2069}'], "");
        assert_eq!(
            say(Lang::En, Rule::Keep(Some(90))),
            "Keep messages for 3 months"
        );
        assert_eq!(
            say(Lang::En, Rule::Keep(Some(45))),
            "Keep messages for 45 days"
        );
        assert_eq!(say(Lang::En, Rule::Keep(None)), "Keep messages forever");
        assert_eq!(
            say(Lang::Ar, Rule::Keep(Some(730))),
            "الاحتفاظ بالرسائل لمدة سنتين"
        );
        assert_eq!(
            say(Lang::En, Rule::Room(5 << 10)),
            "Use up to 5 GB for files on every computer"
        );
        assert_eq!(keep(Lang::En, Keep::Forever), "Forever");
        assert_eq!(keep(Lang::Ar, Keep::Forever), "دائمًا");
    }
}
