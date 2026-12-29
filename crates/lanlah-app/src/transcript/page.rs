//! A web page that needs nothing from anywhere else and has no scripts.

use std::fmt::Write as _;
use std::io::{self, Write};

use iced::Color;
use lanlah_engine::Content;

use super::{Pen, Said, Transcript, address};
use crate::ui::i18n::{self, Phrase};
use crate::ui::markup::{self, Align, Block, Digits, Shade, Span, Table};
use crate::ui::theme::Colors;

pub(super) struct Page;

const STYLE: &str = "
*{box-sizing:border-box}
body{margin:0 auto;max-width:46rem;padding:3rem 1.25rem 6rem;background:var(--sheet);color:var(--ink);
font:16px/1.5 'IBM Plex Sans','Segoe UI Variable','Segoe UI',system-ui,'Noto Sans Arabic',sans-serif}
h1{font-size:3.2rem;font-weight:300;line-height:1.1;margin:0 0 .75rem}
.members{color:var(--muted);margin:0;padding-bottom:1.1rem;border-bottom:3px solid var(--line)}
h2{font-size:1.35rem;font-weight:400;margin:3rem 0 1rem}
.said{margin:1.4rem 0}
.said>*{width:fit-content;max-width:100%}
.said>a{display:block}
.said>hr,.said>pre{width:auto}
.own{margin-inline-start:18%;padding-inline-end:1rem;border-inline-end:2px solid var(--line)}
.own>*{margin-inline-start:auto}
.by{margin-block:0 .15rem}
.by b{font-weight:600}
.by span,.event,.files span,.reactions{color:var(--muted);font-size:.85rem}
.said p,.said li,.said h3,.said h4,.said h5,.said h6{white-space:pre-wrap;overflow-wrap:anywhere;margin-block:.35rem}
.said p:not([class]),.said li,.said h3,.said h4,.said h5,.said h6{unicode-bidi:plaintext}
.said h3,.said h4,.said h5,.said h6{font-weight:400;font-size:1.3rem}
.large{font-size:2.4rem;line-height:1.3}
[dir=ltr]>li{text-align:left}
[dir=rtl]>li{text-align:right}
blockquote{margin-block:.4rem;margin-inline:0;padding-inline-start:.8rem;border-inline-start:2px solid var(--faint);color:var(--muted)}
code,pre{font-family:'IBM Plex Mono','Cascadia Code',Consolas,Menlo,monospace;font-size:.92em}
code{background:var(--raised);padding:.1em .3em}
pre{background:var(--raised);padding:.8rem 1rem;overflow-x:auto}
pre code{background:none;padding:0}
.comment{color:var(--muted)}.keyword{color:var(--line)}.value{color:var(--value)}.added{color:var(--good)}.removed{color:var(--bad)}
table{border-collapse:collapse;margin:.5rem 0}
th,td{padding:.3rem .8rem .3rem 0;border-bottom:1px solid var(--faint);text-align:start}
th{font-weight:600}
.middle{text-align:center}.end{text-align:end}
ul,ol{padding-inline-start:1.4rem;margin:.35rem 0}
.task{list-style:none;margin-inline-start:-1.4rem}
.arabic{list-style-type:arabic-indic}
.persian{list-style-type:persian}
hr{border:0;border-top:1px solid var(--faint);margin:1rem 0}
a{color:var(--line)}
img{display:block;max-width:100%;max-height:28rem;margin:.5rem 0}
.files{list-style:none;padding:0}
@media print{body{max-width:none;padding:0}.said{break-inside:avoid}}
";

/// Text that means nothing but itself.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => plain.push_str("&amp;"),
            '<' => plain.push_str("&lt;"),
            '>' => plain.push_str("&gt;"),
            '"' => plain.push_str("&quot;"),
            '\'' => plain.push_str("&#39;"),
            letter => plain.push(letter),
        }
    }
    plain
}

fn color(color: Color) -> String {
    let [red, green, blue, _] = color.into_rgba8();
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// The colours of LANlah, for the style above.
fn colors(colors: &Colors) -> String {
    let value = colors.shade(Shade::Value).unwrap_or(colors.ink);
    let all = [
        ("sheet", colors.sheet),
        ("raised", colors.raised),
        ("ink", colors.ink),
        ("muted", colors.muted),
        ("faint", colors.faint),
        ("line", colors.line),
        ("value", value),
        ("good", colors.good),
        ("bad", colors.bad),
    ];
    let all = all.map(|(name, value)| format!("--{name}:{}", color(value)));
    format!(":root{{{}}}", all.join(";"))
}

/// Text in its styles.
fn spans(spans: &[Span], out: &mut String) {
    for span in spans {
        let is_safe = |link: &&String| {
            let link = link.to_ascii_lowercase();
            let mut schemes = ["https://", "http://", "mailto:"].into_iter();
            schemes.any(|scheme| link.starts_with(scheme))
        };
        let link = span.link.as_ref().filter(is_safe);
        if let Some(link) = link {
            // Writing to a string never fails.
            let _ = write!(out, "<a href=\"{}\" rel=\"noreferrer\">", plain(link));
        }
        let tags = [
            (span.bold, "strong"),
            (span.italic, "em"),
            (span.struck, "s"),
            (span.code, "code"),
        ];
        let tags = tags.iter().filter(|(is_used, _)| *is_used);
        for (_, tag) in tags.clone() {
            let _ = write!(out, "<{tag}>");
        }
        out.push_str(&plain(&span.text));
        for (_, tag) in tags.rev() {
            let _ = write!(out, "</{tag}>");
        }
        if link.is_some() {
            out.push_str("</a>");
        }
    }
}

const fn class_of(shade: Shade) -> &'static str {
    match shade {
        Shade::Plain => "",
        Shade::Comment => "comment",
        Shade::Keyword => "keyword",
        Shade::Value => "value",
        Shade::Added => "added",
        Shade::Removed => "removed",
    }
}

/// On which side something begins. Without letters, that is the side of whatever is around it.
const fn side(is_rtl: Option<bool>) -> &'static str {
    match is_rtl {
        Some(true) => " dir=\"rtl\"",
        Some(false) => " dir=\"ltr\"",
        None => "",
    }
}

fn table(table: &Table, out: &mut String) {
    let _ = write!(out, "<table{}>", side(table.is_rtl()));
    let rows = std::iter::once((&table.head, "th")).chain(table.rows.iter().map(|row| (row, "td")));
    for (row, tag) in rows {
        out.push_str("<tr>");
        for (cell, align) in row.iter().zip(&table.aligns) {
            let class = match align {
                Align::Start => "",
                Align::Middle => " class=\"middle\"",
                Align::End => " class=\"end\"",
            };
            let _ = write!(out, "<{tag}{class}>");
            spans(cell, out);
            let _ = write!(out, "</{tag}>");
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
}

/// A message as it looks in LANlah. Every part of it is read in its own direction.
fn blocks(blocks: &[Block], out: &mut String) {
    for block in blocks {
        let side = side(block.is_rtl());
        match block {
            Block::Text(text) => {
                let _ = write!(out, "<p{side}>");
                spans(text, out);
                out.push_str("</p>");
            }
            Block::Heading(level, text) => {
                // The page and the days have the first two.
                let level = (level + 2).min(6);
                let _ = write!(out, "<h{level}{side}>");
                spans(text, out);
                let _ = write!(out, "</h{level}>");
            }
            Block::Quote(inside) => {
                let _ = write!(out, "<blockquote{side}>");
                self::blocks(inside, out);
                out.push_str("</blockquote>");
            }
            Block::Code(code) => {
                out.push_str("<pre dir=\"ltr\"><code>");
                for span in &code.spans {
                    let class = class_of(span.shade);
                    let text = plain(&span.text);
                    let _ = if class.is_empty() {
                        write!(out, "{text}")
                    } else {
                        write!(out, "<span class=\"{class}\">{text}</span>")
                    };
                }
                out.push_str("</code></pre>");
            }
            Block::List(list) => {
                let (tag, start) = match list.first {
                    Some(first) => ("ol", format!(" start=\"{first}\"")),
                    None => ("ul", String::new()),
                };
                let digits = match list.digits {
                    Digits::Latin => "",
                    Digits::Arabic => " class=\"arabic\"",
                    Digits::Persian => " class=\"persian\"",
                };
                let _ = write!(out, "<{tag}{start}{digits}{side}>");
                for item in &list.items {
                    match item.task {
                        Some(task) => {
                            let mark = if task.is_done { "☑" } else { "☐" };
                            let _ = write!(out, "<li class=\"task\">{mark} ");
                        }
                        None => out.push_str("<li>"),
                    }
                    // A single line does not need a paragraph of its own.
                    if let [Block::Text(text)] = &item.blocks[..] {
                        spans(text, out);
                    } else {
                        self::blocks(&item.blocks, out);
                    }
                    out.push_str("</li>");
                }
                let _ = write!(out, "</{tag}>");
            }
            Block::Table(content) => table(content, out),
            Block::Rule => out.push_str("<hr>"),
        }
    }
}

impl Pen for Page {
    fn begin(&mut self, transcript: &Transcript, to: &mut dyn Write) -> io::Result<()> {
        let lang = transcript.lang.code();
        let direction = if transcript.lang.is_rtl() {
            "rtl"
        } else {
            "ltr"
        };
        let name = plain(&transcript.name);
        let members = transcript.members.iter();
        let members: Vec<String> = members.map(|peer| transcript.name_of(*peer)).collect();
        let members = plain(&i18n::list(transcript.lang, &members));
        let [day, night] = &transcript.colors;
        writeln!(
            to,
            "<!DOCTYPE html>\n<html lang=\"{lang}\" dir=\"{direction}\">\n<head>\n\
             <meta charset=\"utf-8\">\n\
             <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
             img-src 'self' file:; style-src 'unsafe-inline'\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <meta name=\"color-scheme\" content=\"light dark\">\n\
             <title>{name}</title>\n<style>\n{}\n\
             @media (prefers-color-scheme:dark){{{}}}{STYLE}</style>\n</head>\n<body>\n\
             <h1><bdi>{name}</bdi></h1>\n<p class=\"members\">{members}</p>",
            colors(day),
            colors(night),
        )
    }

    fn day(&mut self, day: &str, to: &mut dyn Write) -> io::Result<()> {
        writeln!(to, "<h2>{}</h2>", plain(day))
    }

    fn write(
        &mut self,
        said: &Said<'_>,
        transcript: &Transcript,
        to: &mut dyn Write,
    ) -> io::Result<()> {
        let time = plain(&transcript.time_of_day(&said.time));
        if let Some(event) = transcript.event(said) {
            let event = plain(&event);
            return writeln!(to, "<p class=\"event\">{event} · {time}</p>");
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
        let mut out = String::new();
        let class = if said.entry.author == transcript.me {
            "said own"
        } else {
            "said"
        };
        let author = plain(&said.author);
        let _ = write!(
            out,
            "<article class=\"{class}\" id=\"{}\"><p class=\"by\"><b><bdi>{author}</bdi></b> \
             <span>{time}",
            said.entry.id
        );
        if *edited {
            let _ = write!(out, " · {}", plain(transcript.say(Phrase::Edited)));
        }
        out.push_str("</span></p>");
        if let Some(reply) = reply
            && let Some(original) = &reply.original
        {
            let author = plain(&transcript.name_of(original.author));
            let gist = markup::plain(&original.text);
            let gist = if gist.trim().is_empty() {
                original.files.join(", ")
            } else {
                gist
            };
            let _ = write!(
                out,
                "<blockquote{}><a href=\"#{}\"><bdi>{author}</bdi></a> {}</blockquote>",
                side(markup::direction(&gist)),
                reply.id,
                plain(&gist)
            );
        }
        let parts = markup::parse(text);
        if markup::is_emoji_only(&parts) {
            let _ = write!(out, "<p class=\"large\">{}</p>", plain(text.trim()));
        } else if !text.trim().is_empty() {
            blocks(&parts, &mut out);
        }
        let mut others = Vec::new();
        for sent in &said.files {
            let name = plain(&sent.file.name);
            let size = plain(&i18n::bytes(sent.file.size));
            match &sent.place {
                Some(place) if sent.is_picture() => {
                    let place = address(place);
                    let _ = write!(
                        out,
                        "<a href=\"{place}\"><img src=\"{place}\" alt=\"{name}\" loading=\"lazy\"></a>"
                    );
                }
                Some(place) => {
                    let place = address(place);
                    let link = format!("<a href=\"{place}\"><bdi>{name}</bdi></a>");
                    others.push(format!("<li>{link} <span>{size}</span></li>"));
                }
                None => others.push(format!("<li><bdi>{name}</bdi> <span>{size}</span></li>")),
            }
        }
        if !others.is_empty() {
            let _ = write!(out, "<ul class=\"files\">{}</ul>", others.concat());
        }
        for (emoji, names) in transcript.reactions(said.entry) {
            let (emoji, names) = (plain(&emoji), plain(&names));
            let _ = write!(out, "<p class=\"reactions\">{emoji} {names}</p>");
        }
        out.push_str("</article>");
        writeln!(to, "{out}")
    }

    fn end(&mut self, to: &mut dyn Write) -> io::Result<()> {
        writeln!(to, "</body>\n</html>")
    }
}
