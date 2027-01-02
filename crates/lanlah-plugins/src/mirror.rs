//! What LANlah knows at the moment, so that nobody has to ask the window for it.

use std::collections::{HashMap, HashSet};

use lanlah_engine::wire::card::{Card, PluginId};
use lanlah_engine::wire::control::{Availability, Show, Subject};
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::op::{Media, Timestamp};
use lanlah_engine::wire::order::Right;
use lanlah_engine::{
    Content, Conversation, Entry, Event, FileState, Kind, Moment, Person, Settings, Voices,
};

use crate::types;

/// Everything that is known at the moment. The window tells what changes.
#[derive(Debug)]
pub struct Mirror {
    /// Who the user is.
    pub me: PeerId,
    /// Everybody whom they have ever met.
    pub people: HashMap<PeerId, Person>,
    /// All conversations.
    pub chats: HashMap<ConversationId, Conversation>,
    /// Who talks where.
    pub voices: Voices,
    /// What the user shows.
    pub own_show: Option<Show>,
    /// What others show.
    pub shows: Vec<(PeerId, Show)>,
    /// Whose shows the user watches.
    pub watched: Vec<PeerId>,
    /// All settings.
    pub settings: Settings,
    /// Whether the user wants to be reached.
    pub availability: Availability,
    /// The conversation that the user looks at.
    pub current: Option<ConversationId>,
    /// The language of the window, such as `en`.
    pub language: String,
    /// Whether the window is dark.
    pub is_dark: bool,
    /// Files that are on their way.
    pub arriving: HashSet<AttachmentId>,
}

impl Mirror {
    /// What there is before anybody has said anything.
    #[must_use]
    pub fn new(me: PeerId, settings: Settings) -> Self {
        Self {
            me,
            people: HashMap::new(),
            chats: HashMap::new(),
            voices: Voices::default(),
            own_show: None,
            shows: Vec::new(),
            watched: Vec::new(),
            settings,
            availability: Availability::Online,
            current: None,
            language: "en".to_owned(),
            is_dark: true,
            arriving: HashSet::new(),
        }
    }

    /// Whether anything in here is different after an event, or anybody could want to hear of it.
    #[must_use]
    pub const fn is_news(event: &Event) -> bool {
        matches!(
            event,
            Event::Person(_)
                | Event::Forgotten(_)
                | Event::Conversation(_)
                | Event::Entries { .. }
                | Event::Typing(..)
                | Event::Voices(_)
                | Event::Shows(_)
                | Event::Files(_)
                | Event::Draft(..)
        )
    }

    /// Takes in what has happened.
    pub(crate) fn hear(&mut self, event: &Event) {
        match event {
            Event::Person(person) => {
                self.people.insert(person.id, Person::clone(person));
            }
            Event::Forgotten(peer) => {
                self.people.remove(peer);
                self.chats
                    .retain(|_, chat| !matches!(chat.kind, Kind::Direct(other) if other == *peer));
            }
            Event::Conversation(chat) => {
                self.chats.insert(chat.id, Conversation::clone(chat));
            }
            Event::Voices(voices) => self.voices = Voices::clone(voices),
            Event::Shows(shows) => {
                self.own_show = shows.own;
                self.shows.clone_from(&shows.others);
                self.watched = shows.watched.iter().map(|(peer, _)| *peer).collect();
            }
            Event::Files(files) => {
                for (of, info) in files {
                    if matches!(info.state, FileState::Arriving(_) | FileState::Waiting(_)) {
                        self.arriving.insert(*of);
                    } else {
                        self.arriving.remove(of);
                    }
                }
            }
            _ => {}
        }
    }

    /// What to call somebody.
    #[must_use]
    pub fn name(&self, peer: PeerId) -> String {
        if peer == self.me {
            return self.settings.profile.name.clone();
        }
        let person = self.people.get(&peer);
        person.map_or_else(|| peer.short(), Person::name)
    }

    pub(crate) fn is_blocked(&self, peer: PeerId) -> bool {
        let person = self.people.get(&peer);
        person.is_some_and(|person| person.preferences.blocked)
    }

    /// Whether the user may do something in a conversation. In private ones, everybody may.
    pub(crate) fn may(&self, chat: ConversationId, right: Right, now: Timestamp) -> bool {
        self.chats.get(&chat).is_some_and(|chat| {
            let charter = chat.kind.charter();
            let guarded = self.voices.guarded.iter();
            let mut since = guarded.filter(|(place, _)| *place == chat.id);
            let moment = Moment {
                time: now,
                voice: since.next().map(|(_, since)| *since),
            };
            chat.joined && charter.is_none_or(|charter| charter.may(self.me, right, moment))
        })
    }

    // --- For plugins ---------------------------------------------------------------------------

    pub(crate) fn someone(&self, peer: PeerId) -> Option<types::Someone> {
        let presence = |availability| match availability {
            Some(Availability::Online) => types::Presence::Online,
            Some(Availability::Idle) => types::Presence::Idle,
            Some(Availability::Busy) => types::Presence::Busy,
            Some(Availability::Hidden) | None => types::Presence::Offline,
        };
        if peer == self.me {
            return Some(types::Someone {
                id: peer.to_string(),
                name: self.settings.profile.name.clone(),
                about: self.settings.profile.about.clone(),
                presence: presence(Some(self.availability)),
                last_seen: Timestamp::now().as_millis(),
                is_favorite: false,
                is_blocked: false,
            });
        }
        let person = self.people.get(&peer)?;
        Some(types::Someone {
            id: peer.to_string(),
            name: person.name(),
            about: person.profile.about.clone(),
            presence: presence(person.availability()),
            last_seen: person.last_seen.as_millis(),
            is_favorite: person.preferences.favorite,
            is_blocked: person.preferences.blocked,
        })
    }

    pub(crate) fn conversation(
        &self,
        id: ConversationId,
        now: Timestamp,
    ) -> Option<types::Conversation> {
        let chat = self.chats.get(&id)?;
        let (name, emblem, partner) = match &chat.kind {
            Kind::Direct(peer) => (self.name(*peer), String::new(), Some(peer.to_string())),
            Kind::Group { name, emblem, .. } => (name.clone(), emblem.clone(), None),
        };
        let rights = Right::ALL.into_iter();
        let rights = rights.filter(|right| self.may(id, *right, now));
        Some(types::Conversation {
            id: id.to_string(),
            name,
            emblem,
            partner,
            members: chat.members.iter().map(PeerId::to_string).collect(),
            is_joined: chat.joined,
            unread: chat.unread,
            latest: chat.latest.as_millis(),
            rights: rights.map(|right| right_name(right).to_owned()).collect(),
        })
    }

    pub(crate) fn talkers(&self) -> Vec<types::Talker> {
        let own = self.voices.own.map(|own| (self.me, own));
        let others = self.voices.others.iter();
        let others = others.map(|(peer, participation, _)| (*peer, *participation));
        let all = own.into_iter().chain(others);
        all.map(|(peer, there)| types::Talker {
            who: peer.to_string(),
            chat: there.conversation.to_string(),
            since: there.since.as_millis(),
            is_muted: there.is_muted,
            is_deafened: there.is_deafened,
        })
        .collect()
    }

    pub(crate) fn all_shows(&self) -> Vec<types::Show> {
        let own = self.own_show.iter().map(|show| (self.me, show));
        let others = self.shows.iter().map(|(peer, show)| (*peer, show));
        own.chain(others)
            .map(|(peer, show)| types::Show {
                who: peer.to_string(),
                chat: show.conversation.to_string(),
                since: show.since.as_millis(),
                is_screen: matches!(show.subject, Subject::Screen),
                has_sound: show.has_sound,
                is_watched: self.watched.contains(&peer),
            })
            .collect()
    }
}

/// What a right is called in the interface for plugins.
pub(crate) const fn right_name(right: Right) -> &'static str {
    match right {
        Right::Write => "write",
        Right::SendFiles => "send-files",
        Right::React => "react",
        Right::MentionAll => "mention-all",
        Right::Pin => "pin",
        Right::DeleteOthers => "delete-others",
        Right::Add => "add",
        Right::Remove => "remove",
        Right::Restrict => "restrict",
        Right::Look => "look",
        Right::Roles => "roles",
        Right::Propose => "propose",
        Right::Vote => "vote",
        Right::Join => "join",
        Right::Speak => "speak",
        Right::Hear => "hear",
        Right::Mute => "mute",
        Right::Deafen => "deafen",
        Right::Watch => "watch",
        Right::Show => "show",
        Right::EndShows => "end-shows",
        Right::Plugins => "plugins",
        // Those of newer versions never get here.
        _ => "",
    }
}

/// A message as plugins see it. Whoever has not sent a card does not get to see it. Nothing if it
/// is no message, or was deleted.
pub(crate) fn note(entry: &Entry, reader: Option<&PluginId>) -> Option<types::Note> {
    let Content::Message {
        text,
        reply,
        attachments,
        edited,
        card,
    } = &entry.content
    else {
        return None;
    };
    let own = card
        .as_ref()
        .filter(|dealt| Some(&dealt.card.plugin) == reader);
    let attachments = attachments.iter().map(|file| types::Attachment {
        name: file.name.clone(),
        size: file.size,
        kind: match file.media {
            Media::File => "file",
            Media::Image { .. } => "picture",
            Media::Audio { .. } => "sound",
            Media::Folder { .. } => "folder",
        }
        .to_owned(),
    });
    let reactions = entry.reactions.iter().map(|reaction| types::Reaction {
        emoji: reaction.emoji.clone(),
        by: reaction.peers.iter().map(PeerId::to_string).collect(),
    });
    Some(types::Note {
        id: entry.id.to_string(),
        chat: entry.conversation.to_string(),
        author: entry.author.to_string(),
        at: entry.time.as_millis(),
        place: entry.place.as_raw(),
        text: text.clone(),
        answers: reply.as_ref().map(|reply| reply.id.to_string()),
        attachments: attachments.collect(),
        reactions: reactions.collect(),
        is_edited: *edited,
        is_pinned: entry.pinned,
        card: own.map(|dealt| self::card(&dealt.card)),
        steps: own.map_or_else(Vec::new, |dealt| steps(&dealt.moves)),
    })
}

/// A card, as the plugin sees it that has sent it.
pub(crate) fn card(card: &Card) -> types::Card {
    types::Card {
        kind: card.kind.clone(),
        data: card.data.clone(),
    }
}

/// What was done with a card, as plugins see it.
pub(crate) fn steps(moves: &[lanlah_engine::Move]) -> Vec<types::Step> {
    let steps = moves.iter().map(|step| types::Step {
        by: step.author.to_string(),
        at: step.time.as_millis(),
        data: step.data.clone(),
    });
    steps.collect()
}
