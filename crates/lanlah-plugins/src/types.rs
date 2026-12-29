//! What plugins and other programs get to see.
//!
//! Every type stands in `wit/` with an explanation, and here once more for both doors: as a
//! part of the component model, and as JSON. Names and order have to be the same.

use std::fmt;

use serde::{Deserialize, Serialize};
use wasmtime::component::{ComponentType, Lift, Lower};

/// Describes types for both doors at once.
macro_rules! shared {
    ($(
        $(#[$about:meta])*
        $what:ident $name:ident $body:tt
    )*) => { $( shared!(@$what $(#[$about])* $name $body); )* };
    (@record $(#[$about:meta])* $name:ident { $(
        $(#[$field_about:meta])* $label:literal $field:ident: $type:ty,
    )* }) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower, Serialize, Deserialize)]
        #[component(record)]
        pub struct $name { $(
            $(#[$field_about])*
            #[component(name = $label)]
            #[serde(rename = $label)]
            #[doc = concat!("`", $label, "`")]
            pub $field: $type,
        )* }
    };
    (@choices $(#[$about:meta])* $name:ident { $($label:literal $case:ident,)* }) => {
        $(#[$about])*
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, ComponentType, Lift, Lower, Serialize, Deserialize,
        )]
        #[component(enum)]
        #[repr(u8)]
        pub enum $name { $(
            #[component(name = $label)]
            #[serde(rename = $label)]
            #[doc = concat!("`", $label, "`")]
            $case,
        )* }
    };
    (@variant $(#[$about:meta])* $name:ident { $($label:literal $case:ident $(($type:ty))?,)* }) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower, Serialize, Deserialize)]
        #[component(variant)]
        pub enum $name { $(
            #[component(name = $label)]
            #[serde(rename = $label)]
            #[doc = concat!("`", $label, "`")]
            $case $(($type))?,
        )* }
    };
}

shared! {
    /// Why something did not work.
    variant Fault {
        "not-allowed" NotAllowed(String),
        "unknown" Unknown,
        "wrong" Wrong(String),
        "failed" Failed(String),
    }

    /// Whether somebody can be reached.
    choices Presence {
        "online" Online,
        "idle" Idle,
        "busy" Busy,
        "offline" Offline,
    }

    /// Somebody that the user knows.
    record Someone {
        "id" id: String,
        "name" name: String,
        "about" about: String,
        "presence" presence: Presence,
        "last-seen" last_seen: u64,
        "is-favorite" is_favorite: bool,
        "is-blocked" is_blocked: bool,
    }

    /// What everybody may do in a new group.
    choices GroupKind {
        "friends" Friends,
        "equals" Equals,
        "class" Class,
        "news" News,
    }

    /// A conversation.
    record Conversation {
        "id" id: String,
        "name" name: String,
        "emblem" emblem: String,
        "partner" partner: Option<String>,
        "members" members: Vec<String>,
        "is-joined" is_joined: bool,
        "unread" unread: u32,
        "latest" latest: u64,
        "rights" rights: Vec<String>,
    }

    /// Something that was sent along.
    record Attachment {
        "name" name: String,
        "size" size: u64,
        "kind" kind: String,
    }

    /// An emoji that people have answered with.
    record Reaction {
        "emoji" emoji: String,
        "by" by: Vec<String>,
    }

    /// What a plugin draws instead of a text.
    record Card {
        "kind" kind: String,
        #[serde(with = "base64")]
        "data" data: Vec<u8>,
    }

    /// Something that somebody has done with a card.
    record Step {
        "by" by: String,
        "at" at: u64,
        #[serde(with = "base64")]
        "data" data: Vec<u8>,
    }

    /// A message.
    record Note {
        "id" id: String,
        "chat" chat: String,
        "author" author: String,
        "at" at: u64,
        "place" place: u64,
        "text" text: String,
        "answers" answers: Option<String>,
        "attachments" attachments: Vec<Attachment>,
        "reactions" reactions: Vec<Reaction>,
        "is-edited" is_edited: bool,
        "is-pinned" is_pinned: bool,
        "card" card: Option<Card>,
        "steps" steps: Vec<Step>,
    }

    /// Something that a group votes on.
    record Proposal {
        "id" id: String,
        "by" by: String,
        "text" text: String,
        "agree" agree: Vec<String>,
        "disagree" disagree: Vec<String>,
        "undecided" undecided: Vec<String>,
        "needed" needed: u32,
        "ends" ends: u64,
    }

    /// Somebody who talks.
    record Talker {
        "who" who: String,
        "chat" chat: String,
        "since" since: u64,
        "is-muted" is_muted: bool,
        "is-deafened" is_deafened: bool,
    }

    /// What the user does about voices.
    record VoiceState {
        "chat" chat: Option<String>,
        "is-muted" is_muted: bool,
        "is-deafened" is_deafened: bool,
        "calls" calls: Vec<String>,
    }

    /// Something that somebody shows.
    record Show {
        "who" who: String,
        "chat" chat: String,
        "since" since: u64,
        "is-screen" is_screen: bool,
        "has-sound" has_sound: bool,
        "is-watched" is_watched: bool,
    }

    /// Whether a file is on this computer.
    choices FileState {
        "here" Here,
        "arriving" Arriving,
        "away" Away,
    }

    /// Whether a short note is about something good.
    choices NoteTone {
        "good" Good,
        "bad" Bad,
    }

    /// Something to ask a server for.
    record Request {
        "method" method: String,
        "address" address: String,
        "headers" headers: Vec<(String, String)>,
        #[serde(with = "base64")]
        "body" body: Vec<u8>,
    }

    /// What a server has answered.
    record Response {
        "status" status: u16,
        "headers" headers: Vec<(String, String)>,
        #[serde(with = "base64")]
        "body" body: Vec<u8>,
    }

    /// How important something is that a plugin writes down.
    choices LogLevel {
        "debug" Debug,
        "info" Info,
        "warning" Warning,
        "error" Error,
    }

    /// Something has happened.
    variant Happening {
        "said" Said(Note),
        "changed" Changed(Note),
        "deleted" Deleted((String, String)),
        "writing" Writing((String, String)),
        "person" Person(Someone),
        "chat" Chat(Conversation),
        "turned" Turned(Option<String>),
        "voice" Voice,
        "shows" Shows,
        "arrived" Arrived((String, u8)),
        "settings" Settings,
        "timer" Timer(String),
    }

    /// Where the user has pressed something.
    variant Spot {
        "key" Key(Option<String>),
        "chat" Chat(String),
        "message" Message((String, String)),
        "person" Person((String, Option<String>)),
        "panel" Panel((String, Option<String>)),
    }

    /// The user wants something from a plugin.
    record Deed {
        "name" name: String,
        "spot" spot: Spot,
        "value" value: Option<String>,
    }

    /// How something is said.
    choices Tone {
        "plain" Plain,
        "quiet" Quiet,
        "loud" Loud,
        "good" Good,
        "bad" Bad,
    }

    /// A few words.
    record Text {
        "text" text: String,
        "tone" tone: Tone,
    }

    /// Something to press.
    record Button {
        "name" name: String,
        "label" label: String,
        "is-main" is_main: bool,
        "is-possible" is_possible: bool,
    }

    /// A line to write on.
    record Field {
        "name" name: String,
        "label" label: String,
        "value" value: String,
        "is-secret" is_secret: bool,
    }

    /// Something that is on or off.
    record Switch {
        "name" name: String,
        "label" label: String,
        "about" about: String,
        "is-on" is_on: bool,
    }

    /// One out of several.
    record Choice {
        "name" name: String,
        "label" label: String,
        "options" options: Vec<(String, String)>,
        "chosen" chosen: Option<String>,
    }

    /// Something to tick.
    record Tick {
        "name" name: String,
        "label" label: String,
        "is-done" is_done: bool,
        "by" by: Vec<String>,
    }

    /// How far something is.
    record Bar {
        "label" label: String,
        "share" share: f32,
    }

    /// A place on a board.
    record Square {
        "text" text: String,
        "tone" tone: Tone,
        "is-free" is_free: bool,
    }

    /// Squares next to each other.
    record Board {
        "name" name: String,
        "columns" columns: u32,
        "squares" squares: Vec<Square>,
    }

    /// Rows of words.
    record Table {
        "head" head: Vec<String>,
        "rows" rows: Vec<Vec<String>>,
    }

    /// A picture that is packed.
    record Picture {
        #[serde(with = "base64")]
        "data" data: Vec<u8>,
        "about" about: String,
    }

    /// A part of what a plugin shows.
    variant Part {
        "heading" Heading(String),
        "text" Text(Text),
        "markdown" Markdown(String),
        "button" Button(Button),
        "field" Field(Field),
        "switch" Switch(Switch),
        "choice" Choice(Choice),
        "tick" Tick(Tick),
        "bar" Bar(Bar),
        "board" Board(Board),
        "table" Table(Table),
        "picture" Picture(Picture),
        "person" Person(String),
        "people" People(Vec<String>),
        "row" Row(Vec<u32>),
        "column" Column(Vec<u32>),
        "gap" Gap,
    }

    /// Everything that a plugin shows in one place.
    record View {
        "parts" parts: Vec<Part>,
        "top" top: Vec<u32>,
    }

    /// A card with everything that was done with it.
    record Dealt {
        "id" id: String,
        "author" author: String,
        "me" me: String,
        "is-open" is_open: bool,
        "card" card: Card,
        "steps" steps: Vec<Step>,
    }

    /// Something that the user is about to send.
    record Draft {
        "chat" chat: String,
        "text" text: String,
    }

    /// What a plugin thinks of it.
    variant Verdict {
        "pass" Pass,
        "change" Change(String),
        "stop" Stop(String),
    }

    /// Something that is about to be shown.
    record Shown {
        "chat" chat: String,
        "id" id: String,
        "author" author: String,
        "text" text: String,
    }
}

impl Fault {
    pub(crate) fn wrong(why: impl Into<String>) -> Self {
        Self::Wrong(why.into())
    }

    pub(crate) fn failed(why: impl fmt::Display) -> Self {
        Self::Failed(why.to_string())
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAllowed(need) => write!(f, "the user has not allowed that: {need}"),
            Self::Unknown => f.write_str("there is nothing like that"),
            Self::Wrong(why) | Self::Failed(why) => f.write_str(why),
        }
    }
}

/// Most parts in a view.
pub const MAX_PARTS: usize = 1000;
/// How often parts can contain each other.
const DEEPEST: usize = 12;

impl View {
    /// Whether it can be drawn: every part that is named exists, none of them contains itself,
    /// and there are not too many.
    #[must_use]
    pub fn is_sound(&self) -> bool {
        /// Counts what is drawn, because the same part can stand in several places.
        fn count(view: &View, places: &[u32], depth: usize, left: &mut usize) -> bool {
            depth <= DEEPEST
                && places.iter().all(|place| {
                    let Some(part) = view.parts.get(*place as usize) else {
                        return false;
                    };
                    let has_room = left.checked_sub(1).is_some_and(|less| {
                        *left = less;
                        true
                    });
                    has_room
                        && match part {
                            Part::Row(inside) | Part::Column(inside) => {
                                count(view, inside, depth + 1, left)
                            }
                            _ => true,
                        }
                })
        }
        let mut left = MAX_PARTS;
        self.parts.len() <= MAX_PARTS && count(self, &self.top, 1, &mut left)
    }
}

/// Bytes in JSON.
pub(crate) mod base64 {
    use data_encoding::{BASE64, DecodeError};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(crate) fn encode(bytes: &[u8]) -> String {
        BASE64.encode(bytes)
    }

    pub(crate) fn decode(text: &str) -> Result<Vec<u8>, DecodeError> {
        BASE64.decode(text.as_bytes())
    }

    pub(crate) fn serialize<S: Serializer>(bytes: &[u8], to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&encode(bytes))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
        decode(&String::deserialize(from)?).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(parts: Vec<Part>, top: &[u32]) -> View {
        let top = top.to_vec();
        View { parts, top }
    }

    #[test]
    fn a_view_that_cannot_be_drawn_is_noticed() {
        let word = || Part::Heading("hi".into());
        assert!(view(vec![word(), Part::Row(vec![0, 0])], &[1, 0]).is_sound());
        assert!(View::is_sound(&view(Vec::new(), &[])));
        // Something is missing, contains itself, or grows without end.
        assert!(!view(vec![word()], &[1]).is_sound());
        assert!(!view(vec![Part::Row(vec![0])], &[0]).is_sound());
        assert!(!view(vec![Part::Row(vec![1]), Part::Column(vec![0])], &[0]).is_sound());
        let mut parts = vec![word()];
        for below in 0..10 {
            parts.push(Part::Row(vec![below; 10]));
        }
        assert!(!view(parts, &[10]).is_sound());
        assert!(!view(vec![word(); MAX_PARTS + 1], &[0]).is_sound());
    }

    #[test]
    fn json_reads_like_the_interface() {
        let step = Step {
            by: "b3".into(),
            at: 5,
            data: vec![1, 2, 255],
        };
        let json = serde_json::to_string(&step).unwrap();
        assert_eq!(json, r#"{"by":"b3","at":5,"data":"AQL/"}"#);
        assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
        let deed = Deed {
            name: "roll".into(),
            spot: Spot::Person(("b3".into(), None)),
            value: Some("2d6".into()),
        };
        let json = serde_json::to_string(&deed).unwrap();
        let expected = r#"{"name":"roll","spot":{"person":["b3",null]},"value":"2d6"}"#;
        assert_eq!(json, expected);
        let fault = Fault::NotAllowed("read".into());
        let json = serde_json::to_string(&fault).unwrap();
        assert_eq!(json, r#"{"not-allowed":"read"}"#);
        assert_eq!(
            serde_json::to_string(&Fault::Unknown).unwrap(),
            r#""unknown""#
        );
    }
}
