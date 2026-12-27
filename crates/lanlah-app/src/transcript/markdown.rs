//! Markdown, which is what messages are written in anyway.

use std::io::{self, Write};

use lanlah_engine::Content;

use super::{Pen, Said, Transcript, address, bare};
use crate::ui::i18n::{self, Phrase};
use crate::ui::markup;

pub(super) struct Markdown;

/// Text that means nothing but itself.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for letter in bare(text).chars() {
        if matches!(
            letter,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~'
        ) {
            plain.push('\\');
        }
        plain.push(if letter == '\n' { ' ' } else { letter });
    }
    plain
}

impl Pen for Markdown {
    fn begin(&mut self, transcript: &Transcript, to: &mut dyn Write) -> io::Result<()> {
        writeln!(to, "# {}", plain(&transcript.name))?;
        let members = transcript.members.iter();
        let members: Vec<String> = members.map(|peer| transcript.name_of(*peer)).collect();
        writeln!(to, "\n{}", plain(&i18n::list(transcript.lang, &members)))
    }

    fn day(&mut self, day: &str, to: &mut dyn Write) -> io::Result<()> {
        writeln!(to, "\n## {day}")
    }

    fn write(
        &mut self,
        said: &Said<'_>,
        transcript: &Transcript,
        to: &mut dyn Write,
    ) -> io::Result<()> {
        let time = bare(&transcript.time_of_day(&said.time));
        if let Some(event) = transcript.event(said) {
            return writeln!(to, "\n*{}* · {time}", plain(&event));
        }
        let Content::Message {
            text,
            reply,
            edited,
            ..
        } = &said.entry.content
        else {
            return Ok(());
        };
        write!(to, "\n**{}** · {time}", plain(&said.author))?;
        if *edited {
            write!(to, " · {}", transcript.say(Phrase::Edited))?;
        }
        writeln!(to)?;
        if let Some(original) = reply.as_ref().and_then(|reply| reply.original.as_ref()) {
            let author = plain(&transcript.name_of(original.author));
            let gist = plain(&markup::plain(&original.text));
            writeln!(to, "\n> **{author}** {gist}")?;
        }
        if !text.is_empty() {
            writeln!(to, "\n{text}")?;
        }
        for sent in &said.files {
            let name = plain(&sent.file.name);
            let size = bare(&i18n::bytes(sent.file.size));
            match &sent.place {
                Some(place) if sent.is_picture() => {
                    writeln!(to, "\n![{name}]({})", address(place))?;
                }
                Some(place) => writeln!(to, "\n[{name}]({}) ({size})", address(place))?,
                None => writeln!(to, "\n{name} ({size})")?,
            }
        }
        for (emoji, names) in transcript.reactions(said.entry) {
            writeln!(to, "\n{emoji} {}", plain(&names))?;
        }
        Ok(())
    }

    fn end(&mut self, _to: &mut dyn Write) -> io::Result<()> {
        Ok(())
    }
}
