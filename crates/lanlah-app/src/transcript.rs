//! Writes a conversation into a file that anybody can read without LANlah.
//!
//! It becomes a web page for people, Markdown for whoever wants to go on writing, or JSON for
//! programs. Pictures and small files lie in a folder next to it.

mod data;
mod markdown;
mod page;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::ZonedDateTime;
use lanlah_engine::pictures::{PictureError, to_png};
use lanlah_engine::settings::Clock;
use lanlah_engine::wire::file::AttachmentId;
use lanlah_engine::wire::id::{ConversationId, PeerId};
use lanlah_engine::wire::op::{Attachment, Media};
use lanlah_engine::{Archive, Charter, Content, Entry, Paths, StoreError, clean_name, free_path};

use crate::app::keeping;
use crate::ui::i18n::{self, Lang, Phrase};
use crate::ui::orders::Teller;
use crate::ui::theme::Colors;

/// Everything that is necessary to put a conversation into words.
pub(crate) struct Transcript {
    pub(crate) paths: Paths,
    pub(crate) me: PeerId,
    pub(crate) conversation: ConversationId,
    /// What it is called.
    pub(crate) name: String,
    /// Everybody in it.
    pub(crate) members: Vec<PeerId>,
    /// What holds in it, if it is a group.
    pub(crate) charter: Option<Arc<Charter>>,
    /// What the user calls everybody they know.
    pub(crate) names: HashMap<PeerId, String>,
    pub(crate) lang: Lang,
    pub(crate) clock: Clock,
    /// By day and by night.
    pub(crate) colors: [Colors; 2],
}

/// Why nothing was written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum TranscriptError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    File(#[from] io::Error),
}

/// Something that was sent along.
struct Sent<'a> {
    file: &'a Attachment,
    /// Where it lies, seen from the transcript. Nothing if it is not here.
    place: Option<String>,
}

impl Sent<'_> {
    const fn is_picture(&self) -> bool {
        matches!(self.file.media, Media::Image { .. })
    }
}

/// Somebody has said something, or something has happened.
struct Said<'a> {
    entry: &'a Entry,
    author: String,
    time: ZonedDateTime,
    files: Vec<Sent<'a>>,
}

/// Writes in one of the formats.
trait Pen {
    fn begin(&mut self, transcript: &Transcript, to: &mut dyn Write) -> io::Result<()>;
    /// A new day begins.
    fn day(&mut self, day: &str, to: &mut dyn Write) -> io::Result<()>;
    fn write(
        &mut self,
        said: &Said<'_>,
        transcript: &Transcript,
        to: &mut dyn Write,
    ) -> io::Result<()>;
    fn end(&mut self, to: &mut dyn Write) -> io::Result<()>;
}

/// The folder next to a transcript, which is only there if there is something in it.
struct Folder {
    path: PathBuf,
    /// Its name, as it is written into the transcript.
    name: String,
}

impl Folder {
    fn new(to: &Path, lang: Lang) -> Self {
        let stem = to.file_stem().unwrap_or_default().to_string_lossy();
        let name = Phrase::FilesOf.get(lang).replace("{a}", &stem);
        let path = free_path(to.parent().unwrap_or(Path::new("")), &name, true);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Self {
            name: name.into_owned(),
            path,
        }
    }

    /// Puts a file there. Returns where it lies, seen from the transcript.
    fn take(&self, from: &Path, file: &Attachment) -> io::Result<String> {
        fs::create_dir_all(&self.path)?;
        let name = clean_name(&file.name);
        // Hardly any program knows it yet, and no web browser shows it everywhere.
        let is_new = from.extension() == Some(OsStr::new("jxl"));
        let to = if let Some(stem) = name.strip_suffix(".jxl").filter(|_| is_new) {
            let to = free_path(&self.path, &format!("{stem}.png"), false);
            let png = to_png(from).map_err(|error| match error {
                PictureError::File(error) => error,
                error => io::Error::other(error),
            })?;
            fs::write(&to, png)?;
            to
        } else {
            let is_folder = matches!(file.media, Media::Folder { .. });
            let to = free_path(&self.path, &name, is_folder);
            copy(from, &to)?;
            to
        };
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        Ok(format!("{}/{name}", self.name))
    }
}

/// Copies a file, or a folder with everything in it.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

impl Transcript {
    /// Writes everything down. The ending of the file says how.
    pub(crate) fn write(&self, to: &Path) -> Result<(), TranscriptError> {
        let archive = Archive::open(&self.paths, self.me)?;
        let ending = to.extension().unwrap_or_default().to_ascii_lowercase();
        let mut pen: Box<dyn Pen> = match ending.to_str() {
            Some("json") => Box::new(data::Data::default()),
            Some("html" | "htm") => Box::new(page::Page),
            _ => Box::new(markdown::Markdown),
        };
        // Whoever looks at the file sees all of it or nothing.
        let mut unfinished = to.file_name().unwrap_or_default().to_owned();
        unfinished.push(".part");
        let unfinished = to.with_file_name(unfinished);
        let mut file = BufWriter::new(File::create(&unfinished)?);
        let written = self
            .fill(
                &archive,
                pen.as_mut(),
                &Folder::new(to, self.lang),
                &mut file,
            )
            .and_then(|()| Ok(file.flush()?));
        drop(file);
        if written.is_err() {
            // What went wrong before matters more.
            drop(fs::remove_file(&unfinished));
            return written;
        }
        Ok(fs::rename(&unfinished, to)?)
    }

    fn fill(
        &self,
        archive: &Archive,
        pen: &mut dyn Pen,
        folder: &Folder,
        to: &mut dyn Write,
    ) -> Result<(), TranscriptError> {
        pen.begin(self, to)?;
        let mut day = None;
        for entries in archive.read(self.conversation) {
            for entry in entries? {
                let time = i18n::local(entry.time);
                if day != Some(time.date()) {
                    day = Some(time.date());
                    pen.day(&i18n::full_day(self.lang, &time), to)?;
                }
                let said = Said {
                    author: self.name_of(entry.author),
                    files: sent(archive, folder, &entry)?,
                    entry: &entry,
                    time,
                };
                pen.write(&said, self, to)?;
            }
        }
        Ok(pen.end(to)?)
    }

    fn name_of(&self, peer: PeerId) -> String {
        let name = self.names.get(&peer).cloned();
        name.unwrap_or_else(|| peer.short())
    }

    fn time_of_day(&self, time: &ZonedDateTime) -> String {
        i18n::time_of_day(self.lang, self.clock, time)
    }

    fn say(&self, phrase: Phrase) -> &'static str {
        phrase.get(self.lang)
    }

    /// Lets `use_it` put into words what was decided in a group.
    fn tell<T>(&self, said: &Said<'_>, use_it: impl FnOnce(&Teller<'_>) -> T) -> T {
        use_it(&Teller {
            lang: self.lang,
            clock: self.clock,
            now: said.time.clone(),
            me: self.me,
            name: &|peer| self.name_of(peer),
            charter: self.charter.as_deref(),
        })
    }

    /// What has happened, if nobody has said anything.
    fn event(&self, said: &Said<'_>) -> Option<String> {
        match &said.entry.content {
            Content::Event(event) => {
                let lines = self.tell(said, |teller| {
                    crate::view::describe(teller, event, said.entry.author)
                });
                let lines: Vec<String> = lines.into_iter().map(|(_, text)| text).collect();
                let text = keeping::one_line(self.lang, &lines.join("\n"));
                Some(text).filter(|text| !text.is_empty())
            }
            Content::Proposal(proposal) => {
                let who = keeping::proposer(self.lang, proposal, self.me, &said.author);
                let matter = self.tell(said, |teller| teller.matter(&proposal.matter));
                let matter = keeping::one_line(self.lang, &matter);
                Some(format!("{who}: {matter}"))
            }
            Content::Deleted => Some(self.say(Phrase::MessageDeleted).to_owned()),
            Content::Message { .. } => None,
        }
    }

    /// Who has answered with which emoji.
    fn reactions(&self, entry: &Entry) -> Vec<(String, String)> {
        let reactions = entry.reactions.iter();
        let reactions = reactions.map(|reaction| {
            let names = reaction.peers.iter().map(|peer| self.name_of(*peer));
            let names: Vec<String> = names.collect();
            (reaction.emoji.clone(), i18n::list(self.lang, &names))
        });
        reactions.collect()
    }
}

/// Puts everything next to the transcript that was sent with an entry and is here.
fn sent<'a>(
    archive: &Archive,
    folder: &Folder,
    entry: &'a Entry,
) -> Result<Vec<Sent<'a>>, TranscriptError> {
    let Content::Message { attachments, .. } = &entry.content else {
        return Ok(Vec::new());
    };
    let mut all = Vec::with_capacity(attachments.len());
    for (position, file) in (0..).zip(attachments) {
        let of = AttachmentId {
            message: entry.id,
            position,
        };
        let place = match archive.find(of)? {
            Some(path) => match folder.take(&path, file) {
                Ok(place) => Some(place),
                // Without room for this one, there is none for the rest either.
                Err(error) if error.kind() == io::ErrorKind::StorageFull => {
                    return Err(error.into());
                }
                Err(error) => {
                    tracing::warn!(%error, "a file is missing next to a transcript");
                    None
                }
            },
            None => None,
        };
        all.push(Sent { file, place });
    }
    Ok(all)
}

/// The same text without the marks that keep Arabic and English apart on the screen. Whoever
/// opens a plain file does that on their own.
fn bare(text: &str) -> String {
    text.replace(['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'], "")
}

/// The address of something next to the transcript. Whatever could mean something else in
/// there is written as numbers.
fn address(place: &str) -> String {
    let mut address = String::with_capacity(place.len());
    for byte in place.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            address.push(byte.into());
        } else {
            // Writing to a string never fails.
            let _ = write!(address, "%{byte:02X}");
        }
    }
    address
}

#[cfg(test)]
mod tests {
    use lanlah_engine::settings::{Sheet, Wire};
    use lanlah_engine::wire::id::{BlobHash, OpId};
    use lanlah_engine::wire::op::{Body, Timestamp};
    use lanlah_engine::{Original, Quote, Reaction};

    use super::*;

    fn peer(number: u8) -> PeerId {
        PeerId::from_bytes([number; 32])
    }

    fn transcript(lang: Lang) -> Transcript {
        let names = [(peer(1), "Rayan"), (peer(2), "<b>Mallory</b> & *co*")];
        Transcript {
            paths: Paths::within(Path::new("nowhere")),
            me: peer(1),
            conversation: ConversationId::from_bytes([1; 16]),
            name: "Friday <script>".to_owned(),
            members: vec![peer(1), peer(2)],
            charter: None,
            names: names.map(|(peer, name)| (peer, name.to_owned())).into(),
            lang,
            clock: Clock::TwentyFourHours,
            colors: [false, true].map(|dark| Colors::new(dark, Sheet::Night, Wire::Cobalt)),
        }
    }

    fn entry(number: u8, author: u8, content: Content) -> Entry {
        let time = Timestamp::from_millis(1_798_000_000_000 + u64::from(number) * 60_000);
        Entry {
            id: OpId::from_bytes([number; 16]),
            conversation: ConversationId::from_bytes([1; 16]),
            place: time,
            author: peer(author),
            time,
            content,
            pinned: false,
            reactions: Vec::new(),
            seq: number.into(),
            arrival: None,
        }
    }

    fn message(text: &str) -> Content {
        Content::Message {
            text: text.to_owned(),
            reply: None,
            attachments: Vec::new(),
            edited: false,
            card: None,
        }
    }

    /// What a pen makes of these entries.
    fn write(pen: &mut dyn Pen, transcript: &Transcript, entries: &[Entry]) -> String {
        let mut out = Vec::new();
        pen.begin(transcript, &mut out).unwrap();
        pen.day("A day", &mut out).unwrap();
        for entry in entries {
            let files = match &entry.content {
                Content::Message { attachments, .. } => &attachments[..],
                _ => &[],
            };
            let files = files.iter().map(|file| Sent {
                file,
                place: Some(format!("Friday files/{}", file.name)),
            });
            let said = Said {
                author: transcript.name_of(entry.author),
                time: i18n::local(entry.time),
                files: files.collect(),
                entry,
            };
            pen.write(&said, transcript, &mut out).unwrap();
        }
        pen.end(&mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    fn conversation() -> Vec<Entry> {
        let picture = Attachment {
            hash: BlobHash::of(b"cat"),
            name: "a cat #1 (قطة).png".to_owned(),
            size: 2048,
            media: Media::Image {
                width: 4,
                height: 3,
                preview: Vec::new(),
            },
            is_once: false,
            film: None,
        };
        let mut answer = entry(
            3,
            1,
            Content::Message {
                text: "**لا** <img src=x onerror=alert(1)>\n- [x] done\n- one `a<b`\n\n\
                       ١. أولًا\n٢. ثانيًا\n\n> نعم"
                    .to_owned(),
                reply: Some(Quote {
                    id: OpId::from_bytes([2; 16]),
                    original: Some(Original {
                        author: peer(2),
                        place: Timestamp::from_millis(5),
                        text: "see **this**".to_owned(),
                        files: Vec::new(),
                    }),
                }),
                attachments: vec![picture],
                edited: true,
                card: None,
            },
        );
        answer.reactions = vec![Reaction {
            emoji: "👍".to_owned(),
            peers: vec![peer(1), peer(2)],
        }];
        let created = Body::GroupCreated {
            nonce: [0; 16],
            name: "Friday".to_owned(),
            emblem: String::new(),
            members: Vec::new(),
        };
        vec![
            entry(1, 1, Content::Event(created)),
            entry(
                2,
                2,
                message("see [this](javascript:alert(1)) https://example.org/?a&b"),
            ),
            answer,
            entry(4, 2, Content::Deleted),
            entry(5, 2, message("🔥🔥")),
        ]
    }

    #[test]
    fn a_page_shows_what_was_said_and_runs_nothing() {
        let page = write(&mut page::Page, &transcript(Lang::En), &conversation());
        for expected in [
            "<title>Friday &lt;script&gt;</title>",
            "&lt;b&gt;Mallory&lt;/b&gt; &amp; *co*",
            "<strong>لا</strong> &lt;img src=x onerror=alert(1)&gt;",
            "<li class=\"task\">☑ done</li>",
            "<ul dir=\"ltr\">",
            "<ol start=\"1\" class=\"arabic\" dir=\"rtl\"><li>أولًا</li>",
            "<blockquote dir=\"rtl\"><p dir=\"rtl\">نعم</p></blockquote>",
            "<code>a&lt;b</code>",
            "<a href=\"https://example.org/?a&amp;b\"",
            "<img src=\"Friday%20files/a%20cat%20%231%20%28",
            "<p class=\"large\">🔥🔥</p>",
            "<article class=\"said own\"",
            "default-src 'none'",
        ] {
            assert!(page.contains(expected), "{expected}\n{page}");
        }
        for unwanted in ["<script", "<img src=x", "href=\"javascript", "{a}"] {
            assert!(!page.contains(unwanted), "{unwanted}\n{page}");
        }
        let page = write(&mut page::Page, &transcript(Lang::Ar), &conversation());
        assert!(page.contains("<html lang=\"ar\" dir=\"rtl\">"));
    }

    #[test]
    fn markdown_stays_markdown() {
        let text = write(
            &mut markdown::Markdown,
            &transcript(Lang::En),
            &conversation(),
        );
        for expected in [
            "# Friday \\<script\\>",
            "**\\<b\\>Mallory\\</b\\> & \\*co\\***",
            "\n**لا** <img src=x onerror=alert(1)>\n- [x] done\n",
            "> **\\<b\\>Mallory\\</b\\> & \\*co\\*** see this",
            "![a cat \\#1 (قطة).png](Friday%20files/a%20cat%20%231%20%28",
            "👍 Rayan",
        ] {
            assert!(text.contains(expected), "{expected}\n{text}");
        }
    }

    #[test]
    fn programs_can_read_everything() {
        let text = write(
            &mut data::Data::default(),
            &transcript(Lang::En),
            &conversation(),
        );
        let data: serde_json::Value = serde_json::from_str(&text).unwrap();
        let messages = data["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 5);
        assert_eq!(data["conversation"], "Friday <script>");
        assert_eq!(messages[1]["name"], "<b>Mallory</b> & *co*");
        assert_eq!(messages[2]["reply_to"], messages[1]["id"]);
        assert_eq!(
            messages[2]["files"][0]["path"],
            "Friday files/a cat #1 (قطة).png"
        );
        assert_eq!(messages[2]["reactions"]["👍"].as_array().unwrap().len(), 2);
        assert!(messages[0]["event"].is_string() && messages[0]["text"].is_null());
        assert!(messages[4]["time"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn an_empty_conversation_is_fine() {
        for lang in [Lang::En, Lang::Ar] {
            let text = write(&mut data::Data::default(), &transcript(lang), &[]);
            serde_json::from_str::<serde_json::Value>(&text).unwrap();
        }
    }
}
