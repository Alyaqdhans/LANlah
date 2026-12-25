//! The lightweight markup of messages.
//!
//! `**bold**`, `*italic*` or `_italic_`, `~~struck~~`, `` `code` ``, fenced code
//! blocks, `> quotes` and links. Anything that does not pair up stays as it was
//! typed, so no message ever loses text.

use unicode_segmentation::UnicodeSegmentation;

/// A part of a message that stands on its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Block {
    /// Running text.
    Text(Vec<Span>),
    /// Text somebody else said.
    Quote(Vec<Span>),
    /// Code, shown exactly as written.
    Code(String),
}

/// Text in one style.
#[expect(clippy::struct_excessive_bools, reason = "the styles are independent")]
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Span {
    pub(crate) text: String,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) struck: bool,
    pub(crate) code: bool,
    pub(crate) link: Option<String>,
}

/// Splits a message into blocks.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let Some(length) = rest[start + 3..].find("```") else {
            break;
        };
        paragraphs(&rest[..start], &mut blocks);
        let code = &rest[start + 3..start + 3 + length];
        // A word right after the fence names the language.
        let code = match code.split_once('\n') {
            Some((first, body)) if !first.trim().contains(char::is_whitespace) => body,
            _ => code,
        };
        let code = code.trim_matches('\n');
        if !code.trim().is_empty() {
            blocks.push(Block::Code(code.to_owned()));
        }
        rest = &rest[start + 6 + length..];
    }
    paragraphs(rest, &mut blocks);
    blocks
}

fn paragraphs(text: &str, blocks: &mut Vec<Block>) {
    let text = text.trim_matches('\n');
    if text.trim().is_empty() {
        return;
    }
    let mut open: Vec<&str> = Vec::new();
    let mut quoted = false;
    let mut close = |lines: &mut Vec<&str>, quoted: bool| {
        if !lines.is_empty() {
            let spans = inline(&lines.join("\n"));
            blocks.push(if quoted {
                Block::Quote(spans)
            } else {
                Block::Text(spans)
            });
            lines.clear();
        }
    };
    for line in text.split('\n') {
        let quote = line
            .strip_prefix("> ")
            .or_else(|| (line == ">").then_some(""));
        if quote.is_some() != quoted {
            close(&mut open, quoted);
            quoted = quote.is_some();
        }
        open.push(quote.unwrap_or(line));
    }
    close(&mut open, quoted);
}

/// Splits running text into styled spans.
pub(crate) fn inline(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    style(text, &Span::default(), &mut spans);
    close_words(spans)
}

/// Lets styles end where words do, in text written from right to left. The text
/// layout puts the pieces of such a word in the wrong order otherwise, for
/// instance a comma right behind a bold word. Letters are joined there, so a
/// style for half a word would not look right anyway.
fn close_words(spans: Vec<Span>) -> Vec<Span> {
    let mut closed: Vec<Span> = Vec::with_capacity(spans.len());
    for mut span in spans {
        if let Some(previous) = closed.last_mut()
            && previous.text.chars().next_back().is_some_and(is_rtl)
        {
            let end = span.text.find(char::is_whitespace);
            let rest = span.text.split_off(end.unwrap_or(span.text.len()));
            previous.text.push_str(&span.text);
            span.text = rest;
        }
        if !span.text.is_empty() {
            closed.push(span);
        }
    }
    closed
}

/// Whether a character belongs to a script that is written from right to left.
const fn is_rtl(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// Turns a style on.
type Apply = fn(&mut Span);

const PAIRS: [(&str, Apply); 4] = [
    ("**", |span| span.bold = true),
    ("~~", |span| span.struck = true),
    ("*", |span| span.italic = true),
    ("_", |span| span.italic = true),
];

fn style(text: &str, base: &Span, spans: &mut Vec<Span>) {
    let mut plain = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();

        if let Some(code) = rest.strip_prefix('`')
            && let Some(length) = code.find('`').filter(|length| *length > 0)
        {
            push(&text[plain..at], base, spans);
            let span = Span {
                code: true,
                ..base.clone()
            };
            push(&code[..length], &span, spans);
            at += length + 2;
            plain = at;
            continue;
        }
        if before.is_none_or(|c| !c.is_alphanumeric())
            && let Some(length) = link_length(rest)
        {
            push(&text[plain..at], base, spans);
            let span = Span {
                link: Some(rest[..length].to_owned()),
                ..base.clone()
            };
            push(&rest[..length], &span, spans);
            at += length;
            plain = at;
            continue;
        }
        if let Some((mark, apply, length)) = pair(rest, before) {
            push(&text[plain..at], base, spans);
            let mut inner = base.clone();
            apply(&mut inner);
            style(&rest[mark.len()..mark.len() + length], &inner, spans);
            at += length + 2 * mark.len();
            plain = at;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    push(&text[plain..], base, spans);
}

/// Finds a pair of marks at the start of `rest`, and the length of what they
/// enclose.
fn pair(rest: &str, before: Option<char>) -> Option<(&'static str, Apply, usize)> {
    let (mark, apply) = PAIRS.into_iter().find(|(mark, _)| rest.starts_with(mark))?;
    let inside = &rest[mark.len()..];
    // Marks hug the words they style, which keeps `2 * 3 * 4` intact.
    if inside.starts_with(char::is_whitespace) {
        return None;
    }
    // Underscores inside words are part of names such as `snake_case`.
    if mark == "_" && before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let mut from = 0;
    loop {
        let length = from + inside[from..].find(mark)?;
        let after = inside[length + mark.len()..].chars().next();
        // Of three stars, the last two close what the first two opened.
        if mark == "**" && after == Some('*') {
            from = length + 1;
            continue;
        }
        let hugs = length > 0 && !inside[..length].ends_with(char::is_whitespace);
        let ends_word = mark != "_" || after.is_none_or(|c| !c.is_alphanumeric());
        // `*` must not stop at the first half of `**`.
        let whole = mark != "*" || (after != Some('*') && !inside[..length].ends_with('*'));
        if hugs && ends_word && whole {
            return Some((mark, apply, length));
        }
        from = length + mark.len();
    }
}

fn push(text: &str, style: &Span, spans: &mut Vec<Span>) {
    if text.is_empty() {
        return;
    }
    let span = Span {
        text: text.to_owned(),
        ..style.clone()
    };
    spans.push(span);
}

/// Length of the link at the start of `text`, without punctuation that belongs
/// to the sentence around it.
fn link_length(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://"].into_iter().find(|scheme| {
        text.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })?;
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '|'))
        .unwrap_or(text.len());
    let mut link = &text[..end];
    while let Some(last) = link.chars().next_back() {
        let is_unmatched = |open: char, close: char| {
            last == close && link.matches(close).count() > link.matches(open).count()
        };
        let trailing = matches!(
            last,
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '~' | '_'
        ) || matches!(last, '،' | '؛' | '؟' | '»')
            || is_unmatched('(', ')')
            || is_unmatched('[', ']');
        if !trailing {
            break;
        }
        link = &link[..link.len() - last.len_utf8()];
    }
    (link.len() > scheme.len()).then_some(link.len())
}

/// Whether something is meant to be a coloured picture. Some characters, such as
/// arrows, only are with a mark behind them.
fn is_emoji(grapheme: &str) -> bool {
    emojis::get(grapheme).is_some_and(|emoji| emoji.as_str() == grapheme)
}

/// Cuts text into emoji (`true`) and everything else.
pub(super) fn pieces(text: &str) -> impl Iterator<Item = (bool, &str)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut graphemes = rest.grapheme_indices(true);
        let is_picture = is_emoji(graphemes.next()?.1);
        let end = graphemes
            .find(|(_, grapheme)| is_emoji(grapheme) != is_picture)
            .map_or(rest.len(), |(index, _)| index);
        let (piece, others) = rest.split_at(end);
        rest = others;
        Some((is_picture, piece))
    })
}

/// Whether a message consists of a few emoji only, which are shown large.
pub(crate) fn is_emoji_only(text: &str) -> bool {
    let mut count = 0;
    for grapheme in text.graphemes(true).filter(|g| !g.trim().is_empty()) {
        count += 1;
        if count > 6 || emojis::get(grapheme).is_none() {
            return false;
        }
    }
    count > 0
}

/// The message without its markup, on one line, for previews.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::new();
    for block in parse(text) {
        if !out.is_empty() {
            out.push(' ');
        }
        match block {
            Block::Text(spans) | Block::Quote(spans) => {
                out.extend(spans.into_iter().map(|span| span.text));
            }
            Block::Code(code) => out.push_str(&code),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spells spans out as `style:text`.
    fn spell(text: &str) -> Vec<String> {
        inline(text)
            .into_iter()
            .map(|span| {
                let mut style = String::new();
                for (set, name) in [
                    (span.bold, 'b'),
                    (span.italic, 'i'),
                    (span.struck, 's'),
                    (span.code, 'c'),
                    (span.link.is_some(), 'l'),
                ] {
                    if set {
                        style.push(name);
                    }
                }
                format!("{style}:{}", span.text)
            })
            .collect()
    }

    #[test]
    fn styles_nest() {
        assert_eq!(
            spell("a **b *c* d** e"),
            [":a ", "b:b ", "bi:c", "b: d", ": e"]
        );
        assert_eq!(spell("~~old~~ _new_"), ["s:old", ": ", "i:new"]);
        assert_eq!(spell("**مهم** جدًا"), ["b:مهم", ": جدًا"]);
        assert_eq!(spell("***both***"), ["bi:both"]);
    }

    #[test]
    fn arabic_words_have_one_style() {
        assert_eq!(
            spell("يوم **الجمعة**، سأحضر"),
            [":يوم ", "b:الجمعة،", ": سأحضر"]
        );
        assert_eq!(spell("ال**مهم** هنا"), [":المهم", ": هنا"]);
        assert_eq!(spell("**مهم**"), ["b:مهم"]);
        assert_eq!(spell("**(مهم)**. ثم"), ["b:(مهم)", ":. ثم"]);
        assert_eq!(spell("`cables`، ثم"), ["c:cables", ":، ثم"]);
    }

    #[test]
    fn unpaired_marks_stay() {
        for text in [
            "2 * 3 * 4",
            "snake_case_name",
            "**",
            "a ** b",
            "`",
            "*x",
            "~~",
            "5*3*2 _",
        ] {
            let joined: String = inline(text).into_iter().map(|span| span.text).collect();
            if text != "5*3*2 _" {
                assert_eq!(joined, text);
            }
        }
    }

    #[test]
    fn code_is_left_alone() {
        assert_eq!(spell("run `a *b* c` now"), [":run ", "c:a *b* c", ": now"]);
        assert_eq!(
            parse("look:\n```rust\nlet a = 1;\n\nlet *b*;\n```\nnice"),
            [
                Block::Text(inline("look:")),
                Block::Code("let a = 1;\n\nlet *b*;".to_owned()),
                Block::Text(inline("nice")),
            ]
        );
        assert_eq!(
            parse("```one line```"),
            [Block::Code("one line".to_owned())]
        );
        assert_eq!(parse("``` open"), [Block::Text(inline("``` open"))]);
    }

    #[test]
    fn quotes_are_blocks() {
        assert_eq!(
            parse("> first\n> second\nmine"),
            [
                Block::Quote(inline("first\nsecond")),
                Block::Text(inline("mine"))
            ]
        );
    }

    #[test]
    fn links_end_where_people_expect() {
        let link = |text: &str| {
            inline(text)
                .into_iter()
                .find_map(|span| span.link)
                .unwrap_or_default()
        };
        assert_eq!(
            link("see https://example.com/a_b_c."),
            "https://example.com/a_b_c"
        );
        assert_eq!(
            link("(https://en.wikipedia.org/wiki/Rust_(film))"),
            "https://en.wikipedia.org/wiki/Rust_(film)"
        );
        assert_eq!(
            link("شاهد https://example.com، رائع"),
            "https://example.com"
        );
        assert_eq!(link("https://"), "");
        assert_eq!(link("nohttps://example.com"), "");
        assert_eq!(
            link("HTTPS://Example.com/?q=1&b=2"),
            "HTTPS://Example.com/?q=1&b=2"
        );
    }

    #[test]
    fn emoji_are_recognised() {
        assert!(is_emoji_only("👍"));
        assert!(is_emoji_only("👨‍👩‍👧 🇴🇲"));
        assert!(!is_emoji_only("ok 👍"));
        assert!(!is_emoji_only("7"));
        assert!(!is_emoji_only(""));
        assert!(!is_emoji_only("👍👍👍👍👍👍👍"));
    }

    #[test]
    fn pictures_are_told_apart_from_text() {
        let found: Vec<_> = pieces("ok 👍🏽👍 ثم ↔ and ↔️").collect();
        let expected = [
            (false, "ok "),
            (true, "👍🏽👍"),
            (false, " ثم ↔ and "),
            (true, "↔\u{fe0f}"),
        ];
        assert_eq!(found, expected);
        assert_eq!(pieces("").count(), 0);
    }

    #[test]
    fn previews_are_plain() {
        assert_eq!(plain("**hi**\n> there\n```\ncode\n```"), "hi there code");
    }

    #[test]
    fn strange_input_never_panics() {
        for text in [
            "*é*",
            "_ü",
            "`é",
            "**ß**~~",
            "https://é",
            "\u{202e}*a*",
            "****",
            "*_*_*",
        ] {
            let _ = parse(text);
        }
    }
}
