//! JSON, for programs. Times are in UTC.

use std::collections::BTreeMap;
use std::io::{self, Write};

use lanlah_engine::{Content, VERSION};
use serde::Serialize;

use super::{Pen, Said, Transcript, bare};

#[derive(Default)]
pub(super) struct Data {
    has_entries: bool,
}

#[derive(Serialize)]
struct File<'a> {
    name: &'a str,
    bytes: u64,
    /// The hash of what is in it.
    blake3: String,
    /// Where it lies, seen from this file.
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<&'a str>,
}

#[derive(Serialize)]
struct Message<'a> {
    id: String,
    time: String,
    /// The ID of its author.
    author: String,
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<&'a str>,
    /// What has happened, if nobody has said anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    event: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_to: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    edited: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    files: Vec<File<'a>>,
    /// Emoji, and the IDs of those who have chosen them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    reactions: BTreeMap<&'a str, Vec<String>>,
}

impl Pen for Data {
    fn begin(&mut self, transcript: &Transcript, to: &mut dyn Write) -> io::Result<()> {
        let members = transcript.members.iter();
        let members: BTreeMap<String, String> = members
            .map(|peer| (peer.to_string(), transcript.name_of(*peer)))
            .collect();
        write!(to, "{{\n\"program\": ")?;
        serde_json::to_writer(&mut *to, &format!("LANlah {VERSION}"))?;
        write!(to, ",\n\"conversation\": ")?;
        serde_json::to_writer(&mut *to, &transcript.name)?;
        write!(to, ",\n\"members\": ")?;
        serde_json::to_writer(&mut *to, &members)?;
        write!(to, ",\n\"messages\": [")
    }

    fn day(&mut self, _day: &str, _to: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }

    fn write(
        &mut self,
        said: &Said<'_>,
        transcript: &Transcript,
        to: &mut dyn Write,
    ) -> io::Result<()> {
        let entry = said.entry;
        let (text, reply_to, edited) = match &entry.content {
            Content::Message {
                text,
                reply,
                edited,
                ..
            } => {
                let reply = reply.as_ref().map(|reply| reply.id.to_string());
                (Some(text.as_str()), reply, *edited)
            }
            _ => (None, None, false),
        };
        let files = said.files.iter().map(|sent| File {
            name: &sent.file.name,
            bytes: sent.file.size,
            blake3: sent.file.hash.to_string(),
            path: sent.place.as_deref(),
        });
        let reactions = entry.reactions.iter().map(|reaction| {
            let peers = reaction.peers.iter().map(ToString::to_string);
            (reaction.emoji.as_str(), peers.collect())
        });
        let message = Message {
            id: entry.id.to_string(),
            time: said.time.timestamp().to_string(),
            author: entry.author.to_string(),
            name: &said.author,
            text,
            event: transcript.event(said).map(|event| bare(&event)),
            reply_to,
            edited,
            pinned: entry.pinned,
            files: files.collect(),
            reactions: reactions.collect(),
        };
        let comma = if std::mem::replace(&mut self.has_entries, true) {
            ","
        } else {
            ""
        };
        writeln!(to, "{comma}")?;
        serde_json::to_writer(to, &message)?;
        Ok(())
    }

    fn end(&mut self, to: &mut dyn Write) -> io::Result<()> {
        writeln!(to, "\n]\n}}")
    }
}
