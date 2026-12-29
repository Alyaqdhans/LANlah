//! What the interface knows about one conversation.
//!
//! Only a stretch of the history is in memory. It grows while the user scrolls
//! and is cut off at the far end, so that even a conversation of many years
//! stays light.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use iced::time::Instant;
use jiff::ZonedDateTime;
use lanlah_engine::wire::id::{OpId, PeerId};
use lanlah_engine::wire::op::{Attachment, MAX_TEXT, Timestamp};
use lanlah_engine::{Audit, Content, Conversation, Entry, Insight, Interest, Part, Progress};

use super::files::{Attached, Outgoing};
use crate::ui::field::Draft;
use crate::ui::i18n::{self, Lang};
use crate::ui::list::{self, Key, Sight, Target};
use crate::ui::markup::{self, Block};

/// Entries kept in memory.
const KEPT: usize = 300;
/// With more unread messages than this, the conversation opens at the first.
const MANY: u32 = 40;
/// Messages by the same person share a header for this long.
const TOGETHER: Duration = Duration::from_mins(5);
/// How long somebody counts as writing after the last sign of it.
const TYPING: Duration = Duration::from_secs(5);

/// A timeline entry, prepared for showing.
#[derive(Debug)]
pub(crate) struct Post {
    pub(crate) entry: Entry,
    /// When it was written, in the user's time zone.
    pub(crate) at: ZonedDateTime,
    /// The text, split at its markup.
    pub(crate) blocks: Vec<Block>,
    /// Whether it is nothing but a few emoji.
    pub(crate) is_jumbo: bool,
    /// Whether a plugin has changed how it looks. Everything else is still about what was
    /// written.
    pub(crate) is_altered: bool,
}

impl Post {
    fn new(entry: Entry) -> Self {
        let text = match &entry.content {
            Content::Message { text, .. } => text.as_str(),
            _ => "",
        };
        let blocks = markup::parse(text);
        Self {
            at: i18n::local(entry.time),
            is_jumbo: markup::is_emoji_only(&blocks),
            is_altered: false,
            blocks,
            entry,
        }
    }

    /// Whether its author can write something else instead. A plugin would not notice that.
    pub(crate) fn can_be_corrected(&self) -> bool {
        self.card().is_none() && self.text().is_some_and(|text| !text.is_empty())
    }

    /// The text as it was written, if it is a message.
    pub(crate) fn text(&self) -> Option<&str> {
        match &self.entry.content {
            Content::Message { text, .. } => Some(text),
            _ => None,
        }
    }

    /// What was sent along.
    pub(crate) fn attachments(&self) -> &[Attachment] {
        match &self.entry.content {
            Content::Message { attachments, .. } => attachments,
            _ => &[],
        }
    }

    fn order(&self) -> (Timestamp, OpId) {
        (self.entry.place, self.entry.id)
    }
}

/// What a message says in a few words. If that is nothing, what was sent along is called.
pub(crate) fn gist(lang: Lang, text: &str, files: &[String]) -> String {
    let text = markup::plain(text);
    if text.is_empty() && !files.is_empty() {
        i18n::list(lang, files)
    } else {
        text
    }
}

/// The identity of an entry's row.
pub(crate) fn key(id: OpId) -> Key {
    list::key(id.as_bytes())
}

/// What the text being written is going to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// A new message.
    #[default]
    Say,
    /// The answer to a message.
    Answer(OpId),
    /// The new text of a message.
    Correct(OpId),
}

/// What a long message looks like while it is being written.
#[derive(Debug, Default)]
pub(crate) struct Preview {
    pub(crate) blocks: Vec<Block>,
    /// Goes up when the end should be in sight.
    pub(crate) ends: u64,
}

/// What the user has missed.
#[derive(Clone, Copy, Debug)]
struct Absence {
    /// Everything after this is new.
    since: Timestamp,
    /// How many messages others have written.
    count: u32,
    /// Whether the user still has to be led to the first one.
    leads_back: bool,
}

/// Whether everything in a conversation is being checked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    /// It is.
    Running,
    /// This has come of it.
    Done(Audit),
}

/// Where to go once a page has arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    Newest,
    FirstUnread,
    Message(OpId),
}

/// A row of the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// A new day begins, with the post at this position.
    Day(usize),
    /// Everything below is new to the user.
    New,
    /// The post at this position. A head shows who wrote it.
    Post {
        /// Its position.
        index: usize,
        /// Whether the author and time are shown.
        is_head: bool,
        /// Whether the next post does not belong to it.
        is_tail: bool,
    },
}

/// One conversation.
#[expect(
    clippy::struct_excessive_bools,
    reason = "they do not depend on each other"
)]
#[derive(Debug)]
pub(crate) struct Chat {
    pub(crate) info: Conversation,
    /// The part of the history that is in memory, oldest first.
    pub(crate) posts: Vec<Post>,
    /// Whether there is more before the first post.
    pub(crate) has_older: bool,
    /// Whether there is more after the last post.
    pub(crate) has_newer: bool,
    pub(crate) is_loaded: bool,
    loading: Option<Part>,
    goal: Option<Goal>,
    /// Where the timeline was last told to go.
    pub(crate) steer: (u64, Target),
    /// What is on screen, once the timeline has said so.
    pub(crate) sight: Option<Sight>,
    /// What was unread when the conversation was opened. This is where the user
    /// left off, so it stays until they leave again.
    absence: Option<Absence>,
    /// How far it has caught up with what happened while the user was away.
    pub(crate) catching_up: Option<Progress>,
    /// Messages that arrived below what is in sight.
    pub(crate) missed: u32,
    pub(crate) draft: Draft,
    /// Files that are sent with the next message.
    pub(crate) files: Vec<Attached>,
    /// Messages whose files are not ready yet.
    pub(crate) outgoing: Vec<Outgoing>,
    /// There is one while the place to write at takes all the room.
    pub(crate) preview: Option<Preview>,
    pub(crate) purpose: Purpose,
    /// What was being written before a message was corrected.
    set_aside: String,
    typing: HashMap<PeerId, Instant>,
    /// How far others have read.
    pub(crate) seen: HashMap<PeerId, Timestamp>,
    pub(crate) pinned: Option<Vec<Post>>,
    /// When others were last told that the user is writing.
    pub(crate) told_typing: Option<Instant>,
    /// How it is kept, as soon as somebody wants to know.
    pub(crate) insight: Option<Insight>,
    pub(crate) check: Option<Check>,
    /// Whether something of what is unread is meant for the user in particular.
    pub(crate) is_meant: bool,
    /// Whether what has been written goes out as soon as the user may write again.
    pub(crate) is_armed: bool,
}

impl Chat {
    pub(crate) fn new(info: Conversation) -> Self {
        Self {
            info,
            posts: Vec::new(),
            has_older: false,
            has_newer: false,
            is_loaded: false,
            loading: None,
            goal: None,
            steer: (0, Target::End),
            sight: None,
            absence: None,
            catching_up: None,
            missed: 0,
            draft: Draft::new(MAX_TEXT),
            files: Vec::new(),
            outgoing: Vec::new(),
            preview: None,
            purpose: Purpose::Say,
            set_aside: String::new(),
            typing: HashMap::new(),
            seen: HashMap::new(),
            pinned: None,
            told_typing: None,
            insight: None,
            check: None,
            is_meant: false,
            is_armed: false,
        }
    }

    /// Lets a message look different, because a plugin wants that.
    pub(crate) fn alter(&mut self, message: OpId, text: &str) {
        let pinned = self.pinned.iter_mut().flatten();
        for post in self.posts.iter_mut().chain(pinned) {
            if post.entry.id == message && post.text().is_some() {
                post.blocks = markup::parse(text);
                post.is_jumbo = markup::is_emoji_only(&post.blocks);
                post.is_altered = true;
            }
        }
    }

    /// Whether anybody has ever decided something about roles or rights in this group.
    pub(crate) fn has_roles(&self) -> bool {
        let charter = self.info.kind.charter();
        charter.is_some_and(|charter| charter.is_special())
    }

    /// The conversation comes on screen. Returns what has to be loaded.
    pub(crate) fn enter(&mut self) -> Option<Part> {
        self.missed = 0;
        self.sight = None;
        let unread = self.info.unread;
        // With unread messages, it opens there anyway.
        let leads_back = unread == 0;
        self.absence = (unread > 0 || self.catching_up.is_some()).then(|| self.miss(leads_back));
        if self.is_loaded && !self.has_newer && self.reaches(self.info.read_up_to) {
            self.go(if unread > 0 {
                Goal::FirstUnread
            } else {
                Goal::Newest
            });
            return None;
        }
        self.goal = Some(if unread > 0 {
            Goal::FirstUnread
        } else {
            Goal::Newest
        });
        Some(self.load(if unread > MANY {
            Part::Around(self.info.read_up_to)
        } else {
            Part::Newest
        }))
    }

    /// A lot is about to arrive while the conversation is on screen. The user should not
    /// find themselves at the end of it without having seen the rest.
    pub(crate) fn expect_news(&mut self) {
        if self.absence.is_none() || self.info.unread == 0 {
            self.absence = Some(self.miss(true));
        }
    }

    /// Everything that has not been read counts as missed.
    const fn miss(&self, leads_back: bool) -> Absence {
        Absence {
            since: self.info.read_up_to,
            count: self.info.unread,
            leads_back,
        }
    }

    /// When the user left off, if anything has happened since.
    pub(crate) fn unread_since(&self) -> Option<Timestamp> {
        self.absence.map(|absence| absence.since)
    }

    /// What time it was at a place in the conversation. Where the clock of somebody was ahead,
    /// the place itself says something else, and only the posts there know.
    pub(crate) fn time_of(&self, place: Timestamp, now: Timestamp) -> Option<ZonedDateTime> {
        let after = self.posts.partition_point(|post| post.entry.place <= place);
        let post = after.checked_sub(1).map(|index| &self.posts[index]);
        post.map(|post| post.at.clone())
            .or_else(|| (place <= now).then(|| i18n::local(place)))
    }

    /// How many messages are new since the user left off.
    pub(crate) fn news(&self, me: PeerId) -> u32 {
        let Some(Absence { since, count, .. }) = self.absence else {
            return 0;
        };
        let is_new = |post: &&Post| {
            post.entry.place > since && post.entry.author != me && post.text().is_some()
        };
        let known = self.posts.iter().filter(is_new).count() as u32;
        if self.reaches(since) && !self.has_newer {
            // Missed calls are unread as well, but nobody has said anything.
            count.min(known)
        } else {
            count.max(known)
        }
    }

    /// Something has arrived that the user has missed.
    fn count_news(&mut self, me: PeerId) {
        if let Some(absence) = self.absence.as_mut().filter(|_| self.catching_up.is_some()) {
            let posts = self.posts.iter().rev();
            let new = posts.take_while(|post| post.entry.place > absence.since);
            let known = new.filter(|post| post.entry.author != me && post.text().is_some());
            let known = known.count() as u32;
            absence.count = absence.count.max(known).max(self.info.unread);
        }
    }

    /// Whether the user wants to know about what they have not read.
    pub(crate) const fn is_wanted(&self) -> bool {
        match self.info.interest {
            Interest::Everything => true,
            Interest::Personal => self.is_meant,
            Interest::Nothing => false,
        }
    }

    /// What is known about the conversation has changed.
    pub(crate) fn update(&mut self, info: Conversation, me: PeerId) {
        self.is_meant &= info.unread > 0;
        self.info = info;
        self.count_news(me);
    }

    /// The conversation leaves the screen.
    pub(crate) fn leave(&mut self) {
        self.absence = None;
        self.pinned = None;
        self.check = None;
        if !self.has_newer {
            self.drop_oldest();
        }
    }

    /// Whether everything after `time` is in memory.
    fn reaches(&self, time: Timestamp) -> bool {
        !self.has_older
            || self
                .posts
                .first()
                .is_some_and(|first| first.entry.place <= time)
    }

    fn load(&mut self, part: Part) -> Part {
        self.loading = Some(part);
        part
    }

    /// Everything has to be loaded again, for instance because a lot has arrived at once.
    /// Whoever reads something further up stays there. Returns what to ask for.
    pub(crate) fn reload(&mut self) -> Option<Part> {
        self.pinned = None;
        if matches!(
            self.loading,
            Some(Part::Newest | Part::Around(_) | Part::Between(..))
        ) {
            // What is on its way was looked up after the change.
            return None;
        }
        let is_at_end = self.sees_end() && !self.has_newer;
        if is_at_end
            && let Some(absence) = &mut self.absence
            && std::mem::take(&mut absence.leads_back)
        {
            let since = absence.since;
            self.goal = Some(Goal::FirstUnread);
            return Some(self.load(Part::Around(since)));
        }
        let stretch = self.posts.first().zip(self.posts.last());
        if let Some((first, last)) = stretch.filter(|_| !is_at_end) {
            let (first, last) = (first.entry.place, last.entry.place);
            return Some(self.load(Part::Between(first, last)));
        }
        self.goal = Some(Goal::Newest);
        Some(self.load(Part::Newest))
    }

    /// Goes to the newest message. Returns what has to be loaded for that.
    pub(crate) fn go_to_newest(&mut self) -> Option<Part> {
        self.missed = 0;
        if self.has_newer {
            self.goal = Some(Goal::Newest);
            return Some(self.load(Part::Newest));
        }
        self.go(Goal::Newest);
        None
    }

    /// Goes to a message. Returns what has to be loaded for that.
    pub(crate) fn go_to(&mut self, id: OpId, time: Timestamp) -> Option<Part> {
        if self.post(id).is_some() {
            self.go(Goal::Message(id));
            return None;
        }
        self.goal = Some(Goal::Message(id));
        Some(self.load(Part::Around(time)))
    }

    fn go(&mut self, goal: Goal) {
        let target = match goal {
            Goal::Newest => Target::End,
            Goal::Message(id) => Target::Row {
                key: key(id),
                flash: true,
            },
            Goal::FirstUnread => {
                // Whatever is at the end now has not been seen.
                self.sight = None;
                Target::Row {
                    key: NEW,
                    flash: false,
                }
            }
        };
        self.steer = (self.steer.0 + 1, target);
    }

    /// Whether the last row in memory is on screen.
    pub(crate) fn sees_end(&self) -> bool {
        self.sight.is_some_and(|sight| sight.at_end)
    }

    /// Another part is in sight. Returns what has to be loaded next.
    pub(crate) fn look_at(&mut self, sight: Sight) -> Option<Part> {
        self.sight = Some(sight);
        if sight.at_end && !self.has_newer {
            self.missed = 0;
        }
        if self.loading.is_some() || !self.is_loaded {
            return None;
        }
        let (first, last) = (
            self.posts.first()?.entry.place,
            self.posts.last()?.entry.place,
        );
        if self.has_newer && sight.near_end.is_some() {
            return Some(self.load(Part::After(last)));
        }
        (self.has_older && sight.near_start.is_some()).then(|| self.load(Part::Before(first)))
    }

    /// A page that was asked for has arrived.
    pub(crate) fn take_page(
        &mut self,
        part: Part,
        entries: Vec<Entry>,
        has_older: bool,
        has_newer: bool,
    ) {
        if self.loading != Some(part) {
            return;
        }
        self.loading = None;
        let page = entries.into_iter().map(Post::new);
        match part {
            Part::Newest | Part::Around(_) => {
                self.posts = page.collect();
                self.has_older = has_older;
                self.has_newer = has_newer;
                self.is_loaded = true;
                if let Some(goal) = self.goal.take() {
                    self.go(goal);
                }
            }
            Part::Between(..) => {
                self.posts = page.collect();
                self.has_older = has_older;
                self.has_newer = has_newer;
            }
            Part::Before(_) => {
                self.posts.splice(0..0, page);
                self.has_older = has_older;
                if self.posts.len() > KEPT {
                    // The next page begins behind the last one, so nothing that was written
                    // at the same moment may be left out.
                    let last = self.posts[KEPT - 1].entry.place;
                    let end = self.posts.partition_point(|post| post.entry.place <= last);
                    if end < self.posts.len() {
                        self.posts.truncate(end);
                        self.has_newer = true;
                    }
                }
            }
            Part::After(_) => {
                self.posts.extend(page);
                self.has_newer = has_newer;
                self.drop_oldest();
            }
        }
    }

    fn drop_oldest(&mut self) {
        let surplus = self.posts.len().saturating_sub(KEPT);
        let Some(first) = self.posts.get(surplus).map(|post| post.entry.place) else {
            return;
        };
        let start = self.posts.partition_point(|post| post.entry.place < first);
        if start > 0 {
            self.posts.drain(..start);
            self.has_older = true;
        }
    }

    /// Entries are new or changed.
    pub(crate) fn take(&mut self, added: Vec<Entry>, changed: Vec<Entry>, me: PeerId) {
        for entry in changed {
            let pinned = self.pinned.iter_mut().flatten();
            for post in self.posts.iter_mut().chain(pinned) {
                if post.entry.id == entry.id {
                    *post = Post::new(entry.clone());
                }
            }
        }
        for entry in added {
            self.typing.remove(&entry.author);
            if !self.is_loaded {
                continue;
            }
            let post = Post::new(entry);
            let position = self
                .posts
                .partition_point(|known| known.order() < post.order());
            let is_last = position == self.posts.len();
            let is_mine = post.entry.author == me;
            if is_last && !is_mine && (self.has_newer || !self.sees_end()) {
                self.missed += u32::from(post.text().is_some());
            }
            // Beyond the stretch in memory, scrolling there will load it.
            let is_outside =
                (is_last && self.has_newer) || (position == 0 && self.has_older && !is_last);
            let is_known = self
                .posts
                .get(position)
                .is_some_and(|p| p.entry.id == post.entry.id);
            if !is_outside && !is_known {
                self.posts.insert(position, post);
            }
        }
        self.count_news(me);
        let has_news = self.news(me) > 0 && self.sees_end();
        if let Some(absence) = self.absence.as_mut().filter(|_| has_news)
            && std::mem::take(&mut absence.leads_back)
        {
            self.go(Goal::FirstUnread);
        }
        if self.sees_end() && !self.has_newer {
            self.drop_oldest();
        }
    }

    /// The point up to which the user has read by now, if that is news.
    pub(crate) fn newly_read(&self) -> Option<Timestamp> {
        let last = self.posts.last()?.entry.place;
        let is_read = self.is_loaded && !self.has_newer && self.sees_end();
        (is_read && last > self.info.read_up_to).then_some(last)
    }

    /// A post by its identifier.
    pub(crate) fn post(&self, id: OpId) -> Option<&Post> {
        self.posts
            .iter()
            .chain(self.pinned.iter().flatten())
            .find(|post| post.entry.id == id)
    }

    /// Pinned messages have arrived.
    pub(crate) fn take_pinned(&mut self, entries: Vec<Entry>) {
        self.pinned = Some(entries.into_iter().map(Post::new).collect());
    }

    /// Starts correcting a message.
    pub(crate) fn correct(&mut self, id: OpId) {
        let Some(text) = self.post(id).and_then(Post::text).map(str::to_owned) else {
            return;
        };
        if !matches!(self.purpose, Purpose::Correct(_)) {
            self.set_aside = self.draft.text();
        }
        self.purpose = Purpose::Correct(id);
        self.draft.set(&text);
        self.is_armed = false;
    }

    /// A file that is about to be sent.
    pub(crate) fn attached(&mut self, number: u64) -> Option<&mut Attached> {
        let waiting = self.outgoing.iter_mut();
        let waiting = waiting.flat_map(|message| &mut message.files);
        let mut files = self.files.iter_mut().chain(waiting);
        files.find(|file| file.number == number)
    }

    /// A file is not sent after all.
    pub(crate) fn take_back(&mut self, number: u64) {
        self.is_armed = false;
        self.files.retain(|file| file.number != number);
        for message in &mut self.outgoing {
            message.files.retain(|file| file.number != number);
        }
    }

    /// Takes all messages out that can be sent by now. None of them overtakes another one.
    pub(crate) fn ready_to_go(&mut self) -> Vec<Outgoing> {
        let is_ready = |message: &&Outgoing| {
            message.is_checked && message.files.iter().all(Attached::is_ready)
        };
        let count = self.outgoing.iter().take_while(is_ready).count();
        let ready = self.outgoing.drain(..count);
        // Nothing may be left of it.
        let has_content =
            |message: &Outgoing| !(message.text.is_empty() && message.files.is_empty());
        ready.filter(has_content).collect()
    }

    /// The newest message by the user, which the up key corrects.
    pub(crate) fn latest_by(&self, author: PeerId) -> Option<OpId> {
        let mut posts = self.posts.iter().rev();
        let latest = posts.find(|p| p.entry.author == author && p.can_be_corrected())?;
        Some(latest.entry.id)
    }

    /// Takes all the room there is for writing, or gives it back.
    pub(crate) fn enlarge(&mut self, is_large: bool) {
        self.preview = is_large.then(Preview::default);
        self.refresh();
    }

    /// Shows what the text has become.
    pub(crate) fn refresh(&mut self) {
        if let Some(preview) = &mut self.preview {
            preview.blocks = markup::parse(self.draft.text().trim());
            preview.ends += u64::from(self.draft.is_at_end());
        }
    }

    /// Goes back to writing a new message.
    pub(crate) fn just_say(&mut self) {
        if matches!(self.purpose, Purpose::Correct(_)) {
            self.draft.set(&std::mem::take(&mut self.set_aside));
        }
        self.purpose = Purpose::Say;
        self.is_armed = false;
    }

    /// Somebody is writing.
    pub(crate) fn hear_typing(&mut self, peer: PeerId, now: Instant) {
        self.typing.insert(peer, now + TYPING);
    }

    /// Forgets who has stopped writing.
    pub(crate) fn expire_typing(&mut self, now: Instant) {
        self.typing.retain(|_, until| *until > now);
    }

    /// Everybody who is writing, in a stable order.
    pub(crate) fn writers(&self) -> Vec<PeerId> {
        let mut writers: Vec<PeerId> = self.typing.keys().copied().collect();
        writers.sort_unstable();
        writers
    }

    /// The rows of the timeline.
    pub(crate) fn rows(&self, me: PeerId) -> Vec<(Key, Row)> {
        let mut rows = Vec::with_capacity(self.posts.len() + 8);
        let mut previous: Option<&Post> = None;
        let mut is_divided = false;
        let mut days = HashSet::new();
        for (index, post) in self.posts.iter().enumerate() {
            let is_new_day = previous.is_none_or(|p| p.at.date() != post.at.date());
            if is_new_day {
                // The same day comes back if the clock of somebody was wrong in between.
                let day = day_key(post);
                let is_back = !days.insert(day);
                let day = if is_back { !key(post.entry.id) } else { day };
                rows.push((day, Row::Day(index)));
            }
            let is_first_unread = !is_divided
                && post.entry.author != me
                && self
                    .unread_since()
                    .is_some_and(|time| post.entry.place > time);
            if is_first_unread {
                rows.push((NEW, Row::New));
                is_divided = true;
            }
            let continues = previous.is_some_and(|p| {
                p.entry.author == post.entry.author
                    && is_plain(p)
                    && is_plain(post)
                    && !is_reply(post)
                    && apart(post, p) < TOGETHER
            });
            let is_head = is_new_day || is_first_unread || !continues;
            if !is_head && let Some((_, Row::Post { is_tail, .. })) = rows.last_mut() {
                *is_tail = false;
            }
            let row = Row::Post {
                index,
                is_head,
                is_tail: true,
            };
            rows.push((key(post.entry.id), row));
            previous = Some(post);
        }
        rows
    }
}

/// How much time has passed between two posts. If the clock of somebody was wrong, the later
/// one can be from an earlier time.
fn apart(one: &Post, other: &Post) -> Duration {
    let (one, other) = (one.entry.time, other.entry.time);
    one.since(other).max(other.since(one))
}

/// The row above the first unread message.
const NEW: Key = Key::MAX;

fn day_key(post: &Post) -> Key {
    let date = post.at.date();
    let days = i64::from(date.year()) * 400 + i64::from(date.day_of_year());
    // Far away from the keys of messages, which are random.
    Key::MAX / 2 + days.unsigned_abs()
}

fn is_plain(post: &Post) -> bool {
    !matches!(post.entry.content, Content::Event(_) | Content::Proposal(_))
}

fn is_reply(post: &Post) -> bool {
    matches!(&post.entry.content, Content::Message { reply: Some(_), .. })
}

#[cfg(test)]
mod tests {
    use lanlah_engine::Kind;
    use lanlah_engine::wire::id::ConversationId;

    use super::*;

    const ME: PeerId = PeerId::from_bytes([1; 32]);
    const FRIEND: PeerId = PeerId::from_bytes([2; 32]);

    /// Noon of a day, in milliseconds.
    const NOON: u64 = 1_766_664_000_000;

    fn entry(number: u16, author: PeerId, minutes: u64) -> Entry {
        let mut id = [0; 16];
        id[..2].copy_from_slice(&number.to_be_bytes());
        Entry {
            id: OpId::from_bytes(id),
            conversation: ConversationId::direct(ME, FRIEND),
            author,
            place: Timestamp::from_millis(NOON + minutes * 60_000),
            time: Timestamp::from_millis(NOON + minutes * 60_000),
            content: Content::Message {
                text: number.to_string(),
                reply: None,
                attachments: Vec::new(),
                edited: false,
                card: None,
            },
            pinned: false,
            reactions: Vec::new(),
            seq: 1,
            arrival: None,
        }
    }

    fn chat(unread: u32) -> Chat {
        Chat::new(Conversation {
            id: ConversationId::direct(ME, FRIEND),
            kind: Kind::Direct(FRIEND),
            members: vec![ME, FRIEND],
            joined: true,
            preview: None,
            unread,
            read_up_to: Timestamp::from_millis(NOON + 5 * 60_000),
            interest: Interest::Everything,
            hidden: false,
            latest: Timestamp::default(),
            has_forgotten: false,
            flaws: 0,
            waits_until: None,
        })
    }

    fn numbers(chat: &Chat) -> Vec<&str> {
        chat.posts.iter().filter_map(Post::text).collect()
    }

    /// Everything is visible.
    fn everything() -> Sight {
        Sight {
            at_end: true,
            near_start: Some(1),
            near_end: Some(2),
        }
    }

    #[test]
    fn messages_are_grouped_by_author_and_time() {
        let mut chat = chat(0);
        assert_eq!(chat.enter(), Some(Part::Newest));
        let entries = vec![
            entry(1, FRIEND, 0),
            entry(2, FRIEND, 1),
            entry(3, ME, 2),
            entry(4, ME, 3),
            entry(5, ME, 30),
        ];
        chat.take_page(Part::Newest, entries, false, false);
        let heads: Vec<bool> = chat
            .rows(ME)
            .into_iter()
            .filter_map(|(_, row)| match row {
                Row::Post { is_head, .. } => Some(is_head),
                _ => None,
            })
            .collect();
        assert_eq!(heads, [true, false, true, false, true]);
        let tails = chat.rows(ME).into_iter().filter_map(|(_, row)| match row {
            Row::Post { is_tail, .. } => Some(is_tail),
            _ => None,
        });
        assert!(tails.eq([false, true, false, true, true]));
        assert_eq!(chat.rows(ME)[0].1, Row::Day(0));
    }

    #[test]
    fn a_line_marks_the_first_unread_message() {
        let mut chat = chat(2);
        assert_eq!(chat.enter(), Some(Part::Newest));
        let entries = vec![entry(1, FRIEND, 4), entry(2, ME, 6), entry(3, FRIEND, 7)];
        chat.take_page(Part::Newest, entries, false, false);
        let rows: Vec<Row> = chat.rows(ME).into_iter().map(|(_, row)| row).collect();
        assert_eq!(rows[3], Row::New);
        assert_eq!(
            chat.steer.1,
            Target::Row {
                key: NEW,
                flash: false
            }
        );
        // It stays while the user answers, or everything would jump.
        chat.take(vec![entry(4, ME, 8)], Vec::new(), ME);
        assert_eq!(chat.rows(ME)[3].1, Row::New);
        chat.leave();
        assert!(!chat.rows(ME).iter().any(|(_, row)| *row == Row::New));
    }

    #[test]
    fn long_absences_open_at_the_first_unread_message() {
        let mut chat = chat(500);
        assert_eq!(chat.enter(), Some(Part::Around(chat.info.read_up_to)));
    }

    #[test]
    fn late_messages_are_sorted_in() {
        let mut chat = chat(0);
        chat.enter();
        chat.take_page(
            Part::Newest,
            vec![entry(1, ME, 1), entry(3, ME, 3)],
            true,
            false,
        );
        chat.take(
            vec![entry(2, FRIEND, 2), entry(4, FRIEND, 4)],
            Vec::new(),
            ME,
        );
        // Older than everything in memory, so it belongs to a page not loaded.
        chat.take(vec![entry(9, FRIEND, 0)], Vec::new(), ME);
        // Known already.
        chat.take(vec![entry(4, FRIEND, 4)], Vec::new(), ME);
        assert_eq!(numbers(&chat), ["1", "2", "3", "4"]);
    }

    #[test]
    fn memory_is_limited_in_both_directions() {
        let mut chat = chat(0);
        chat.enter();
        let page = |from: u16, to: u16| -> Vec<Entry> {
            (from..to).map(|n| entry(n, FRIEND, u64::from(n))).collect()
        };
        chat.take_page(Part::Newest, page(900, 1000), true, false);
        let mut first = 900;
        while !chat.has_newer {
            let part = chat.look_at(everything()).unwrap();
            assert_eq!(chat.look_at(everything()), None, "asked twice");
            chat.take_page(part, page(first - 60, first), true, true);
            first -= 60;
        }
        assert_eq!(chat.posts.len(), KEPT);
        assert_eq!(numbers(&chat)[0], first.to_string());

        // Messages that arrive now are beyond what is in memory.
        chat.take(vec![entry(1000, FRIEND, 1000)], Vec::new(), ME);
        assert_eq!(chat.posts.len(), KEPT);
        assert_eq!(chat.missed, 1);

        let last = first + KEPT as u16;
        let part = chat.look_at(everything()).unwrap();
        assert_eq!(
            part,
            Part::After(entry(last - 1, ME, u64::from(last - 1)).place)
        );
        chat.take_page(part, page(last, 1001), true, false);
        assert_eq!(chat.posts.len(), KEPT);
        assert_eq!(numbers(&chat).last(), Some(&"1000"));
        assert!(chat.has_older && !chat.has_newer);
    }

    #[test]
    fn a_wrong_clock_does_not_mix_up_the_order() {
        const DAY: u64 = 24 * 60;
        // Nobody could put the second one right, and all others stand behind it.
        let at = |number, author, place, time| Entry {
            time: Timestamp::from_millis(NOON + time * 60_000),
            ..entry(number, author, place)
        };
        let mut chat = chat(2);
        chat.info.read_up_to = entry(0, ME, 40 * DAY).place;
        chat.enter();
        let page = vec![
            at(1, FRIEND, 1, 1),
            at(2, FRIEND, 40 * DAY, 40 * DAY),
            at(3, FRIEND, 40 * DAY + 1, 2),
            at(4, FRIEND, 40 * DAY + 2, 3),
        ];
        chat.take_page(Part::Newest, page, false, false);
        chat.take(vec![at(5, ME, 40 * DAY + 3, 9)], Vec::new(), ME);
        assert_eq!(numbers(&chat), ["1", "2", "3", "4", "5"]);
        assert_eq!(chat.newly_read(), None);
        assert_eq!(chat.news(ME), 2);
        let rows = chat.rows(ME);
        let kinds: Vec<_> = rows.iter().map(|(_, row)| row).collect();
        let post = |index, is_head, is_tail| Row::Post {
            index,
            is_head,
            is_tail,
        };
        let expected = [
            Row::Day(0),
            post(0, true, true),
            Row::Day(1),
            post(1, true, true),
            Row::Day(2),
            Row::New,
            post(2, true, false),
            post(3, false, true),
            post(4, true, true),
        ];
        assert_eq!(kinds, expected.iter().collect::<Vec<_>>());
        let keys: HashSet<Key> = rows.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys.len(), rows.len());

        // What is said about the time goes by what was written there, and not by the place.
        let now = Timestamp::from_millis(NOON + DAY * 60_000);
        let since = chat.unread_since().unwrap();
        let time = chat.time_of(since, now).unwrap();
        assert_eq!(time, chat.posts[1].at);
        chat.posts.clear();
        assert_eq!(chat.time_of(since, now), None);
        let usual = Timestamp::from_millis(NOON);
        assert_eq!(chat.time_of(usual, now), Some(i18n::local(usual)));
    }

    fn is_led_to_the_first_unread_message(chat: &Chat) -> bool {
        matches!(chat.steer.1, Target::Row { key: NEW, .. })
    }

    #[test]
    fn whoever_catches_up_is_led_to_what_they_have_missed() {
        let mut chat = chat(0);
        chat.enter();
        chat.take_page(Part::Newest, vec![entry(1, FRIEND, 5)], false, false);
        chat.look_at(everything());
        let progress = |done| Progress {
            done,
            total: 900,
            from: Vec::new(),
        };
        chat.expect_news();
        chat.catching_up = Some(progress(0));
        // So much has arrived that everything is loaded again.
        let since = chat.info.read_up_to;
        assert_eq!(chat.reload(), Some(Part::Around(since)));
        chat.info.unread = 400;
        chat.update(chat.info.clone(), ME);
        let page = |numbers: std::ops::Range<u16>| -> Vec<Entry> {
            numbers
                .map(|n| entry(n, FRIEND, 4 + u64::from(n)))
                .collect()
        };
        chat.take_page(Part::Around(since), page(1..31), false, true);
        assert!(is_led_to_the_first_unread_message(&chat));
        assert_eq!(chat.news(ME), 400);
        assert_eq!(chat.newly_read(), None);

        // While more arrives, they stay where they are.
        chat.look_at(Sight::default());
        let (serial, stretch) = (chat.steer.0, chat.reload().unwrap());
        let times = (entry(1, ME, 5).place, entry(30, ME, 34).place);
        assert_eq!(stretch, Part::Between(times.0, times.1));
        // Another change in the meantime does not make it any newer.
        assert_eq!(chat.reload(), None);
        chat.take_page(stretch, page(1..31), false, true);
        assert_eq!(chat.steer.0, serial);
    }

    #[test]
    fn a_few_missed_messages_are_shown_from_the_first_one_on() {
        let mut chat = chat(0);
        chat.enter();
        chat.take_page(Part::Newest, vec![entry(1, FRIEND, 5)], false, false);
        chat.look_at(everything());
        chat.expect_news();
        chat.catching_up = Some(Progress {
            done: 0,
            total: 3,
            from: Vec::new(),
        });
        chat.take(vec![entry(2, ME, 6)], Vec::new(), ME);
        assert!(!is_led_to_the_first_unread_message(&chat));
        let missed = vec![entry(3, FRIEND, 7), entry(4, FRIEND, 8)];
        chat.take(missed, Vec::new(), ME);
        assert!(is_led_to_the_first_unread_message(&chat));
        assert_eq!(chat.news(ME), 2);
        // What is said from now on is not news from the time of the absence.
        chat.catching_up = None;
        chat.take(vec![entry(5, FRIEND, 9)], Vec::new(), ME);
        assert_eq!(chat.news(ME), 2);
    }

    #[test]
    fn nothing_written_at_the_same_moment_is_torn_apart() {
        let mut chat = chat(0);
        chat.enter();
        let page = |from: u16, to: u16| -> Vec<Entry> {
            // Always three at the same time.
            (from..to)
                .map(|n| entry(n, FRIEND, u64::from(n / 3)))
                .collect()
        };
        chat.take_page(Part::Newest, page(300, 600), true, false);
        let part = chat.look_at(everything()).unwrap();
        chat.take_page(part, page(200, 300), true, true);
        assert_eq!(
            numbers(&chat).last(),
            Some(&"500"),
            "three with 166 minutes"
        );
        assert!(chat.has_newer);
    }

    #[test]
    fn corrections_do_not_lose_what_was_being_written() {
        let mut chat = chat(0);
        chat.enter();
        chat.take_page(Part::Newest, vec![entry(7, ME, 1)], false, false);
        chat.draft.set("half a thought");
        chat.correct(chat.latest_by(ME).unwrap());
        assert_eq!(chat.draft.text(), "7");
        chat.just_say();
        assert_eq!(chat.draft.text(), "half a thought");
    }

    #[test]
    fn only_what_was_in_sight_counts_as_read() {
        let mut chat = chat(1);
        chat.enter();
        chat.take_page(Part::Newest, vec![entry(1, FRIEND, 9)], false, false);
        assert_eq!(chat.newly_read(), None);
        chat.look_at(everything());
        assert_eq!(chat.newly_read(), Some(entry(1, FRIEND, 9).place));
        chat.info.read_up_to = entry(1, FRIEND, 9).place;
        assert_eq!(chat.newly_read(), None);
    }

    #[test]
    fn writers_are_forgotten() {
        let mut chat = chat(0);
        let now = Instant::now();
        chat.hear_typing(FRIEND, now);
        assert_eq!(chat.writers(), [FRIEND]);
        chat.expire_typing(now + TYPING + TYPING);
        assert_eq!(chat.writers(), []);
    }
}
