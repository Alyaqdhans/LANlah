//! What the controls above a text field do to the text in it.
//!
//! Everything in here only looks at a text and a selection, and says what to replace. So it
//! can be undone in one step like anything else that is typed, and tested without a field.

use std::ops::Range;

use super::markup::{self, Ink, Role};

/// What one step to the side is in code.
const STEP: &str = "    ";

/// Something that can be done with the text that is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Bold,
    Italic,
    Struck,
    Code,
    Link,
    /// Three sizes, one after the other.
    Heading,
    Bullets,
    Numbers,
    Tasks,
    Quote,
    CodeBlock,
    /// So many columns and rows, not counting the head.
    Table(u8, u8),
    Rule,
}

impl Format {
    /// What a key does while the command key is held.
    pub(crate) const fn of(key: char, has_shift: bool) -> Option<Self> {
        Some(match (key, has_shift) {
            ('b', false) => Self::Bold,
            ('i', false) => Self::Italic,
            ('e', false) => Self::Code,
            ('x', true) => Self::Struck,
            ('c', true) => Self::CodeBlock,
            ('u', true) => Self::Link,
            ('h', true) => Self::Heading,
            ('l', true) => Self::Tasks,
            ('7', true) => Self::Numbers,
            ('8', true) => Self::Bullets,
            ('9', true) => Self::Quote,
            _ => return None,
        })
    }

    /// The keys for it, as everybody writes them.
    pub(crate) const fn keys(self) -> Option<&'static str> {
        let (usual, mac) = match self {
            Self::Bold => ("Ctrl+B", "⌘B"),
            Self::Italic => ("Ctrl+I", "⌘I"),
            Self::Code => ("Ctrl+E", "⌘E"),
            Self::Struck => ("Ctrl+Shift+X", "⇧⌘X"),
            Self::CodeBlock => ("Ctrl+Shift+C", "⇧⌘C"),
            Self::Link => ("Ctrl+Shift+U", "⇧⌘U"),
            Self::Heading => ("Ctrl+Shift+H", "⇧⌘H"),
            Self::Tasks => ("Ctrl+Shift+L", "⇧⌘L"),
            Self::Numbers => ("Ctrl+Shift+7", "⇧⌘7"),
            Self::Bullets => ("Ctrl+Shift+8", "⇧⌘8"),
            Self::Quote => ("Ctrl+Shift+9", "⇧⌘9"),
            Self::Table(..) | Self::Rule => return None,
        };
        Some(if cfg!(target_os = "macos") {
            mac
        } else {
            usual
        })
    }
}

/// A part of a text that is replaced, and what is selected after that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Rewrite {
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    pub(crate) selection: Range<usize>,
}

/// Does something with the selected part of a text. `title` names the columns of a new
/// table.
pub(crate) fn apply(text: &str, selection: Range<usize>, format: Format, title: &str) -> Rewrite {
    match format {
        Format::Code if text[selection.clone()].contains('\n') => code_block(text, selection),
        Format::Bold | Format::Italic | Format::Struck | Format::Code => {
            let inks = markup::paint(text);
            let pairs = pairs(text, &inks, format);
            if let Some(place) = beyond(&pairs, &selection) {
                return go(place..place);
            }
            if let Some(marks) = around(&pairs, &selection) {
                return without(text, marks, selection);
            }
            mark(text, selection, sign_of(format))
        }
        Format::Link => link(text, selection, ""),
        Format::Heading => heading(text, selection),
        Format::Bullets => list(text, selection, Kind::Bullet),
        Format::Numbers => list(text, selection, Kind::Number),
        Format::Tasks => list(text, selection, Kind::Task),
        Format::Quote => quote(text, selection),
        Format::CodeBlock => code_block(text, selection),
        Format::Table(columns, rows) => table(text, &selection, title, columns, rows),
        Format::Rule => {
            let place = selection.end;
            on_its_own(text, place, "---\n", 4..4)
        }
    }
}

/// What the selected text is already. The same formats would take that away.
pub(crate) fn current(text: &str, selection: &Range<usize>) -> Vec<Format> {
    let inks = markup::paint(text);
    if fences_around(text, &inks, selection).is_some() {
        return vec![Format::CodeBlock];
    }
    let pieces = pieces(text, selection.clone());
    let is_styled = |format| {
        let sign = sign_of(format);
        around(&pairs(text, &inks, format), selection).is_some()
            || (!pieces.is_empty()
                && pieces
                    .iter()
                    .all(|piece| styled(text, piece, sign).is_some()))
    };
    let is_list = |kind| all(text, selection, |line| Prefix::of(line).kind == Some(kind));
    let first = text[lines(text, selection)].split('\n').next();
    let checks = [
        (Format::Bold, is_styled(Format::Bold)),
        (Format::Italic, is_styled(Format::Italic)),
        (Format::Struck, is_styled(Format::Struck)),
        (Format::Code, is_styled(Format::Code)),
        (Format::Heading, first.is_some_and(|line| level(line) > 0)),
        (Format::Bullets, is_list(Kind::Bullet)),
        (Format::Numbers, is_list(Kind::Number)),
        (Format::Tasks, is_list(Kind::Task)),
        (
            Format::Quote,
            all(text, selection, |line| line.starts_with('>')),
        ),
    ];
    let current = checks.into_iter().filter(|(_, is_on)| *is_on);
    current.map(|(format, _)| format).collect()
}

// --- Styles -------------------------------------------------------------------

/// The sign that turns a style on and off.
const fn sign_of(format: Format) -> &'static str {
    match format {
        Format::Bold => "**",
        Format::Italic => "*",
        Format::Struck => "~~",
        _ => "`",
    }
}

/// Two marks that belong together.
type Pair = [Range<usize>; 2];

/// Where a style begins and ends, everywhere in a text.
fn pairs(text: &str, inks: &[(Range<usize>, Ink)], format: Format) -> Vec<Pair> {
    let is_one = |(range, ink): &&(Range<usize>, Ink)| {
        let sign = &text[range.clone()];
        ink.role == Role::Mark
            && match format {
                Format::Bold => ink.bold && matches!(sign, "**" | "__"),
                Format::Italic => ink.italic && matches!(sign, "*" | "_"),
                Format::Struck => ink.struck && sign == "~~",
                Format::Code => ink.code && matches!(sign, "`" | "``"),
                _ => false,
            }
    };
    in_pairs(inks.iter().filter(is_one))
}

/// Two by two: what opens something, and what closes it.
fn in_pairs<'a>(inks: impl Iterator<Item = &'a (Range<usize>, Ink)>) -> Vec<Pair> {
    let ranges: Vec<_> = inks.map(|(range, _)| range.clone()).collect();
    ranges.as_chunks::<2>().0.to_vec()
}

/// The marks that everything selected lies between.
fn around(pairs: &[Pair], selection: &Range<usize>) -> Option<Pair> {
    let mut pairs = pairs.iter();
    let pair =
        pairs.find(|[open, close]| open.end <= selection.start && selection.end <= close.start);
    pair.cloned()
}

/// At the end of something in a style, the caret steps out of it or back into it, so that
/// one can go on writing the other way.
fn beyond(pairs: &[Pair], selection: &Range<usize>) -> Option<usize> {
    let at = selection.is_empty().then_some(selection.start)?;
    pairs.iter().find_map(|[open, close]| match at {
        _ if open.end == close.start => None,
        _ if at == close.start => Some(close.end),
        _ if at == close.end => Some(close.start),
        _ => None,
    })
}

/// Only selects something else.
const fn go(selection: Range<usize>) -> Rewrite {
    Rewrite {
        range: selection.start..selection.start,
        text: String::new(),
        selection,
    }
}

/// Takes two marks away. Whatever is selected between them stays selected.
fn without(text: &str, [open, close]: Pair, selection: Range<usize>) -> Rewrite {
    let shift = open.len();
    Rewrite {
        text: text[open.end..close.start].to_owned(),
        range: open.start..close.end,
        selection: selection.start - shift..selection.end - shift,
    }
}

/// Whether a character is part of a word.
fn is_word(c: char) -> bool {
    // Small vowel signs belong to the letters below them.
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '\u{64b}'..='\u{65f}' | '\u{670}')
}

/// The word around a place in a text.
fn word_at(text: &str, at: usize) -> Range<usize> {
    let before = text[..at].char_indices().rev();
    let start = before.take_while(|(_, c)| is_word(*c)).last();
    let end = text[at..].find(|c| !is_word(c)).unwrap_or(text.len() - at);
    start.map_or(at, |(start, _)| start)..at + end
}

/// Whether a style reaches up to the end of `before`. Two stars are not one star twice.
fn ends_with_mark(before: &str, mark: &str) -> bool {
    let sign = mark.chars().next().unwrap_or_default();
    let count = before.len() - before.trim_end_matches(sign).len();
    has_mark(count, mark)
}

fn starts_with_mark(after: &str, mark: &str) -> bool {
    let sign = mark.chars().next().unwrap_or_default();
    let count = after.len() - after.trim_start_matches(sign).len();
    has_mark(count, mark)
}

const fn has_mark(count: usize, mark: &str) -> bool {
    match mark.as_bytes() {
        b"*" => count % 2 == 1,
        b"**" => count >= 2,
        _ => count >= mark.len(),
    }
}

/// The parts of the lines in a selection that a style applies to: without space at their
/// ends, and without what makes them entries of a list.
fn pieces(text: &str, selection: Range<usize>) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = selection.start;
    for line in text[selection.clone()].split('\n') {
        let begins = text[..start].ends_with('\n') || start == 0;
        let shift = if begins { Prefix::of(line).length() } else { 0 };
        let inside = &line[shift..];
        let from = start + shift + (inside.len() - inside.trim_start().len());
        let piece = from..from + inside.trim().len();
        if !piece.is_empty() {
            pieces.push(piece);
        }
        start += line.len() + 1;
    }
    pieces
}

/// Adds a style, or takes it away if all of the selection has it.
fn mark(text: &str, selection: Range<usize>, mark: &str) -> Rewrite {
    let width = mark.len();
    let mut selection = selection;
    let caret = selection.is_empty().then_some(selection.start);
    if selection.is_empty() {
        let (before, after) = text.split_at(selection.start);
        if ends_with_mark(before, mark) && starts_with_mark(after, mark) {
            let at = selection.start - width;
            return Rewrite {
                range: at..selection.end + width,
                text: String::new(),
                selection: at..at,
            };
        }
        selection = word_at(text, selection.start);
        if selection.is_empty() {
            let at = selection.start;
            return Rewrite {
                range: at..at,
                text: mark.repeat(2),
                selection: at + width..at + width,
            };
        }
    }
    let pieces = pieces(text, selection.clone());
    let Some((first, last)) = pieces.first().zip(pieces.last()) else {
        return Rewrite {
            range: selection.clone(),
            text: text[selection.clone()].to_owned(),
            selection,
        };
    };
    let styled: Vec<_> = pieces
        .iter()
        .map(|piece| styled(text, piece, mark))
        .collect();
    let takes_away = styled.iter().all(Option::is_some);
    let outer = |piece: &Range<usize>, styled: &Option<Styled>| match styled {
        Some(styled) if takes_away => styled.outer.clone(),
        _ => piece.clone(),
    };
    let parts: Vec<_> = pieces.iter().zip(&styled).collect();
    let end = parts
        .last()
        .map_or(last.end, |(piece, styled)| outer(piece, styled).end);
    let range = outer(first, &styled[0]).start..end;
    let mut new = String::new();
    let mut at = range.start;
    let mut marked = Vec::new();
    for (piece, styled) in parts {
        let outer = outer(piece, styled);
        new.push_str(&text[at..outer.start]);
        let start = range.start + new.len();
        match styled {
            Some(styled) if takes_away => {
                new.push_str(&text[styled.inner.clone()]);
                marked.push(start..start + styled.inner.len());
            }
            // This one has it already.
            Some(_) => {
                new.push_str(&text[piece.clone()]);
                marked.push(start..start + piece.len());
            }
            None => {
                new.extend([mark, &text[piece.clone()], mark]);
                marked.push(start + width..start + width + piece.len());
            }
        }
        at = outer.end;
    }
    let selection = if let Some(at) = caret {
        // Whoever goes on typing does not want to replace the word.
        let at = if takes_away {
            at.saturating_sub(width)
        } else {
            at + width
        };
        at..at
    } else {
        marked.first().map_or(range.start, |piece| piece.start)
            ..marked.last().map_or(range.start, |piece| piece.end)
    };
    Rewrite {
        range,
        text: new,
        selection,
    }
}

/// Where a piece of text that has a style begins and ends, with and without the marks.
struct Styled {
    outer: Range<usize>,
    inner: Range<usize>,
}

/// Looks for the marks of a style, which can be just outside of a selection or just inside
/// of it, at each end on its own.
fn styled(text: &str, piece: &Range<usize>, mark: &str) -> Option<Styled> {
    let width = mark.len();
    let inside = &text[piece.clone()];
    let (start, inner_start) = if ends_with_mark(&text[..piece.start], mark) {
        (piece.start - width, piece.start)
    } else if starts_with_mark(inside, mark) {
        (piece.start, piece.start + width)
    } else {
        return None;
    };
    let (end, inner_end) = if starts_with_mark(&text[piece.end..], mark) {
        (piece.end + width, piece.end)
    } else if ends_with_mark(inside, mark) {
        (piece.end, piece.end - width)
    } else {
        return None;
    };
    (inner_start < inner_end).then_some(Styled {
        outer: start..end,
        inner: inner_start..inner_end,
    })
}

/// Makes a link out of the selected words, or out of the selected address.
fn link(text: &str, selection: Range<usize>, address: &str) -> Rewrite {
    let selection = if selection.is_empty() {
        word_at(text, selection.start)
    } else {
        selection
    };
    let words = text[selection.clone()].trim();
    let start = selection.start;
    let is_address = ["https://", "http://", "www."]
        .iter()
        .any(|scheme| words.starts_with(scheme));
    let (new, place) = if is_address && address.is_empty() {
        // The name is still missing.
        (format!("[]({words})"), start + 1)
    } else if address.is_empty() && !words.is_empty() {
        (format!("[{words}]()"), start + words.len() + 3)
    } else {
        let new = format!("[{words}]({address})");
        let end = if words.is_empty() { 1 } else { new.len() };
        (new, start + end)
    };
    Rewrite {
        range: selection,
        text: new,
        selection: place..place,
    }
}

// --- Lines --------------------------------------------------------------------

/// What the entries of a list begin with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Bullet,
    Number,
    Task,
}

/// What a line begins with before its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Prefix<'a> {
    /// Space, and signs of a quote.
    outside: &'a str,
    /// What makes it an entry of a list.
    marker: &'a str,
    kind: Option<Kind>,
}

impl<'a> Prefix<'a> {
    fn of(line: &'a str) -> Self {
        let mut at = 0;
        loop {
            let rest = &line[at..];
            let space = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            if let Some(after) = rest[space..].strip_prefix("> ") {
                at = line.len() - after.len();
            } else {
                at += space;
                break;
            }
        }
        let (outside, rest) = line.split_at(at);
        let digits = rest.find(|c: char| !c.is_numeric()).unwrap_or(rest.len());
        let (kind, width) = if rest.starts_with(['-', '*', '+', '•']) {
            (Kind::Bullet, rest.chars().next().map_or(0, char::len_utf8))
        } else if (1..=12).contains(&digits) && rest[digits..].starts_with(['.', ')']) {
            (Kind::Number, digits + 1)
        } else {
            (Kind::Bullet, 0)
        };
        if width == 0 || !rest[width..].starts_with(' ') {
            return Self {
                outside,
                ..Self::default()
            };
        }
        let after = &rest[width + 1..];
        let is_task = ["[ ] ", "[x] ", "[X] "]
            .iter()
            .any(|mark| after.starts_with(mark));
        let (kind, width) = if is_task {
            (Kind::Task, width + 5)
        } else {
            (kind, width + 1)
        };
        Self {
            outside,
            marker: &rest[..width],
            kind: Some(kind),
        }
    }

    const fn length(&self) -> usize {
        self.outside.len() + self.marker.len()
    }
}

/// What a line says without what makes it a quote or an entry of a list.
pub(super) fn content(line: &str) -> &str {
    &line[Prefix::of(line).length()..]
}

/// The lines that a selection touches.
fn lines(text: &str, selection: &Range<usize>) -> Range<usize> {
    let start = text[..selection.start].rfind('\n').map_or(0, |at| at + 1);
    let mut end = selection.end;
    // A selection that ends where a line begins does not mean that line.
    if end > selection.start && text[..end].ends_with('\n') {
        end -= 1;
    }
    let end = text[end..].find('\n').map_or(text.len(), |at| end + at);
    start..end.max(start)
}

/// Writes every line of a selection anew. The caret stays behind the same text, or all
/// lines stay selected.
fn rewrite(
    text: &str,
    selection: &Range<usize>,
    mut change: impl FnMut(&str) -> String,
) -> Rewrite {
    let range = lines(text, selection);
    let old = &text[range.clone()];
    let new: Vec<String> = old.split('\n').map(&mut change).collect();
    let new = new.join("\n");
    let selection = if selection.is_empty() {
        // What is behind the caret has not changed.
        let behind = range.end - selection.end;
        let place = range.start + new.len() - behind.min(new.len());
        place..place
    } else {
        range.start..range.start + new.len()
    };
    Rewrite {
        range,
        text: new,
        selection,
    }
}

/// Whether all lines in a selection, except for empty ones, are like that.
fn all(text: &str, selection: &Range<usize>, is_so: impl Fn(&str) -> bool) -> bool {
    let mut found = false;
    let range = lines(text, selection);
    let is_so = text[range]
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .all(|line| {
            found = true;
            is_so(line)
        });
    found && is_so
}

fn list(text: &str, selection: Range<usize>, kind: Kind) -> Rewrite {
    let ends = all(text, &selection, |line| Prefix::of(line).kind == Some(kind));
    let is_single = !text[lines(text, &selection)].contains('\n');
    let mut number = 0;
    rewrite(text, &selection, |line| {
        let prefix = Prefix::of(line);
        let rest = &line[prefix.length()..];
        if ends || (line.trim().is_empty() && !is_single) {
            return format!("{}{rest}", prefix.outside);
        }
        number += 1;
        let marker = match kind {
            Kind::Bullet => "- ".to_owned(),
            Kind::Number => format!("{number}. "),
            Kind::Task => "- [ ] ".to_owned(),
        };
        format!("{}{marker}{rest}", prefix.outside)
    })
}

fn quote(text: &str, selection: Range<usize>) -> Rewrite {
    let ends = all(text, &selection, |line| line.starts_with('>'));
    rewrite(text, &selection, |line| {
        if ends {
            let line = line.strip_prefix('>').unwrap_or(line);
            line.strip_prefix(' ').unwrap_or(line).to_owned()
        } else {
            format!("> {line}")
        }
    })
}

/// The level of a title, or zero.
fn level(line: &str) -> usize {
    let signs = line.len() - line.trim_start_matches('#').len();
    if line[signs..].starts_with(' ') {
        signs
    } else {
        0
    }
}

fn heading(text: &str, selection: Range<usize>) -> Rewrite {
    let first = text[lines(text, &selection)].split('\n').next();
    let next = (first.map_or(0, level) + 1) % 4;
    rewrite(text, &selection, |line| {
        let signs = level(line);
        let rest = if signs > 0 { &line[signs + 1..] } else { line };
        if next == 0 {
            rest.to_owned()
        } else {
            format!("{} {rest}", "#".repeat(next))
        }
    })
}

/// Puts something on lines of its own. `selection` counts from its beginning.
fn on_its_own(text: &str, at: usize, new: &str, selection: Range<usize>) -> Rewrite {
    let line = lines(text, &(at..at));
    let is_blank = text[line.clone()].trim().is_empty();
    // It takes the place of an empty line, or follows the one it was asked for in.
    let range = if is_blank { line } else { line.end..line.end };
    let before = if is_blank { "" } else { "\n" };
    let start = range.start + before.len();
    // What follows stays on a line of its own as well.
    let new = if text[range.end..].starts_with('\n') {
        new.trim_end_matches('\n')
    } else {
        new
    };
    Rewrite {
        text: format!("{before}{new}"),
        selection: start + selection.start.min(new.len())..start + selection.end.min(new.len()),
        range,
    }
}

/// The lines with the fences of the code that everything selected is in.
fn fences_around(
    text: &str,
    inks: &[(Range<usize>, Ink)],
    selection: &Range<usize>,
) -> Option<Pair> {
    let is_fence = |(range, ink): &&(Range<usize>, Ink)| {
        let sign = text[range.clone()].trim_start();
        ink.role == Role::Mark && ink.code && (sign.starts_with("```") || sign.starts_with("~~~"))
    };
    let fences = in_pairs(inks.iter().filter(is_fence));
    let mut fences = fences.into_iter();
    fences.find(|[open, close]| open.start <= selection.start && selection.end <= close.end)
}

/// Whether a place is inside of code that has lines of its own.
fn is_in_code(text: &str, at: usize) -> bool {
    let fences = fences_around(text, &markup::paint(text), &(at..at));
    fences.is_some_and(|[open, close]| open.end <= at && at <= close.start)
}

/// Whether somebody has just begun such code, at the end of this line.
fn opens_code(text: &str, at: usize) -> bool {
    let line = lines(text, &(at..at));
    let whole = text[line.clone()].trim_start();
    let is_fence = whole.starts_with("```") && !whole[3..].contains('`');
    // As soon as it has an end, it is painted.
    is_fence && at == line.end && {
        let start = line.end - whole.len();
        let mut inks = markup::paint(text).into_iter();
        !inks.any(|(range, ink)| ink.code && range.contains(&start))
    }
}

/// Whether a new line is wanted here rather than sending what has been written.
pub(crate) fn wants_lines(text: &str, at: usize) -> bool {
    // Most messages have nothing to do with code.
    let has_fence = text.contains("```") || text.contains("~~~");
    has_fence && (is_in_code(text, at) || opens_code(text, at))
}

fn code_block(text: &str, selection: Range<usize>) -> Rewrite {
    if let Some([open, close]) = fences_around(text, &markup::paint(text), &selection) {
        // The line breaks next to the fences go with them.
        let start = (open.end + 1).min(close.start);
        let code = text[start..close.start].trim_end_matches('\n');
        let place = |at: usize| open.start + at.clamp(start, start + code.len()) - start;
        return Rewrite {
            text: code.to_owned(),
            selection: place(selection.start)..place(selection.end),
            range: open.start..close.end,
        };
    }
    let range = lines(text, &selection);
    let code = &text[range.clone()];
    let start = range.start + 4;
    Rewrite {
        text: format!("```\n{code}\n```"),
        selection: if selection.is_empty() {
            let shift = selection.start - range.start;
            start + shift..start + shift
        } else {
            start..start + code.len()
        },
        range,
    }
}

// --- Tables -------------------------------------------------------------------

fn table(text: &str, selection: &Range<usize>, title: &str, columns: u8, rows: u8) -> Rewrite {
    let columns = columns.max(1);
    let head = (1..=columns).map(|column| format!(" {title} {column} |"));
    let mut new = format!("|{}\n|", head.collect::<String>());
    new.push_str(&" --- |".repeat(columns.into()));
    for _ in 0..rows.max(1) {
        new.push_str("\n|");
        new.push_str(&"  |".repeat(columns.into()));
    }
    new.push('\n');
    let first = format!("{title} 1").len();
    on_its_own(text, selection.end, &new, 2..2 + first)
}

/// The cells of a row of a table, with what is written in each of them.
fn cells(text: &str, line: &Range<usize>) -> Option<Vec<Range<usize>>> {
    let row = &text[line.clone()];
    let indent = row.len() - row.trim_start().len();
    if !row[indent..].starts_with('|') {
        return None;
    }
    let mut borders = Vec::new();
    let mut is_escaped = false;
    for (at, sign) in row.char_indices() {
        if sign == '|' && !is_escaped {
            borders.push(line.start + at);
        }
        is_escaped = sign == '\\' && !is_escaped;
    }
    let cells = borders.windows(2).map(|pair| {
        let inside = &text[pair[0] + 1..pair[1]];
        let start = pair[0] + 1 + (inside.len() - inside.trim_start().len());
        if inside.trim().is_empty() {
            // The caret stands between the two spaces.
            let middle = pair[0] + 1 + inside.len().min(1);
            middle..middle
        } else {
            start..start + inside.trim().len()
        }
    });
    Some(cells.collect())
}

fn is_below_head(row: &str) -> bool {
    row.contains('-') && row.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

/// Goes to the next cell of a table, or the one before. A new row is added behind the last
/// one.
fn next_cell(text: &str, at: usize, is_back: bool) -> Option<Rewrite> {
    let line = lines(text, &(at..at));
    let here = cells(text, &line).filter(|cells| !cells.is_empty())?;
    let next = if is_back {
        here.iter().rev().find(|cell| cell.end < at)
    } else {
        here.iter().find(|cell| cell.start > at)
    };
    if let Some(cell) = next {
        return Some(go(cell.clone()));
    }
    let mut line = line;
    loop {
        line = if is_back {
            let end = line.start.checked_sub(1)?;
            lines(text, &(end..end))
        } else if line.end < text.len() {
            lines(text, &(line.end + 1..line.end + 1))
        } else {
            0..0
        };
        let row = (!line.is_empty()).then(|| cells(text, &line)).flatten();
        match row {
            Some(_) if is_below_head(&text[line.clone()]) => {}
            Some(cells) => {
                let cell = if is_back { cells.last() } else { cells.first() };
                return cell.cloned().map(go);
            }
            None if is_back => return None,
            None => {
                // Behind the last row, another one begins.
                let end = lines(text, &(at..at)).end;
                let new = format!("\n|{}", "  |".repeat(here.len()));
                return Some(Rewrite {
                    range: end..end,
                    text: new,
                    selection: end + 3..end + 3,
                });
            }
        }
    }
}

// --- Keys ---------------------------------------------------------------------

/// Begins a new line that goes on with the list or quote of this one. An entry in which
/// nothing was written ends the list instead. Code gets an end, and stays where it is.
pub(crate) fn next_line(text: &str, at: usize) -> Option<Rewrite> {
    let line = lines(text, &(at..at));
    let whole = &text[line.clone()];
    if wants_lines(text, at) {
        let space = whole.len() - whole.trim_start_matches([' ', '\t']).len();
        let space = &whole[..space.min(at - line.start)];
        let end = if opens_code(text, at) {
            format!("\n{space}```")
        } else {
            String::new()
        };
        let place = at + 1 + space.len();
        return Some(Rewrite {
            range: at..at,
            text: format!("\n{space}{end}"),
            selection: place..place,
        });
    }
    let prefix = Prefix::of(whole);
    let is_quote = prefix.outside.contains('>');
    if (prefix.kind.is_none() && !is_quote) || at < line.start + prefix.length() {
        return None;
    }
    if whole[prefix.length()..].trim().is_empty() {
        return Some(Rewrite {
            range: line.start..at,
            text: String::new(),
            selection: line.start..line.start,
        });
    }
    let marker = match prefix.kind {
        None => String::new(),
        Some(Kind::Task) => {
            let sign = prefix.marker.split('[').next().unwrap_or("- ");
            format!("{}[ ] ", count_on(sign))
        }
        Some(_) => count_on(prefix.marker),
    };
    let new = format!("\n{}{marker}", prefix.outside);
    let place = at + new.len();
    Some(Rewrite {
        range: at..at,
        text: new,
        selection: place..place,
    })
}

/// The next number of a list, with the same digits. Everything else stays as it is.
fn count_on(marker: &str) -> String {
    let end = marker.find(|c: char| !c.is_numeric()).unwrap_or(0);
    let digits: Option<Vec<u32>> = marker[..end].chars().map(digit).collect();
    let (Some(digits), Some(first)) = (digits, marker.chars().next()) else {
        return marker.to_owned();
    };
    if digits.is_empty() {
        return marker.to_owned();
    }
    let number = digits
        .iter()
        .fold(0_u64, |sum, digit| sum * 10 + u64::from(*digit))
        + 1;
    let zero = first as u32 - digits[0];
    let number = number.to_string();
    let number = number.bytes().map(|digit| zero + u32::from(digit - b'0'));
    let number: String = number.filter_map(char::from_u32).collect();
    format!("{number}{}", &marker[end..])
}

/// The value of a digit, also of those that are used with Arabic letters.
fn digit(c: char) -> Option<u32> {
    let zeros = ['0', '٠', '۰'];
    let values = zeros
        .iter()
        .map(|zero| (c as u32).wrapping_sub(*zero as u32));
    values.into_iter().find(|value| *value < 10)
}

/// Does what the tab key is for here: goes to the next cell, or moves entries of a list or
/// lines of code further in or out.
pub(crate) fn tab(text: &str, selection: &Range<usize>, is_back: bool) -> Option<Rewrite> {
    if !wants_lines(text, selection.start) {
        return next_cell(text, selection.end, is_back).or_else(|| shift(text, selection, is_back));
    }
    if selection.is_empty() && !is_back {
        let at = selection.start;
        return Some(Rewrite {
            range: at..at,
            text: STEP.to_owned(),
            selection: at + STEP.len()..at + STEP.len(),
        });
    }
    Some(rewrite(text, selection, |line| {
        if is_back {
            let space = line.len() - line.trim_start_matches(' ').len();
            line[space.min(STEP.len())..].to_owned()
        } else {
            format!("{STEP}{line}")
        }
    }))
}

/// Makes a link of the selected words when an address is pasted over them.
pub(crate) fn paste(text: &str, selection: &Range<usize>, pasted: &str) -> Option<Rewrite> {
    let address = pasted.trim();
    let is_address = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme) && address.len() > scheme.len());
    let words = &text[selection.clone()];
    let is_wanted = is_address
        && !address.contains(char::is_whitespace)
        && !words.trim().is_empty()
        && !words.contains(['\n', '[', ']'])
        && !words.contains("://")
        && !wants_lines(text, selection.start);
    is_wanted.then(|| link(text, selection.clone(), address))
}

/// Moves entries of a list further in or out.
fn shift(text: &str, selection: &Range<usize>, is_out: bool) -> Option<Rewrite> {
    all(text, selection, |line| Prefix::of(line).kind.is_some()).then(|| {
        rewrite(text, selection, |line| {
            if is_out {
                let space = line.len() - line.trim_start_matches(' ').len();
                line[space.min(2)..].to_owned()
            } else {
                format!("  {line}")
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Does something with a text in which `|` stands at both ends of the selection, or once
    /// for the caret, and spells the result out in the same way.
    fn with(text: &str, work: impl FnOnce(&str, Range<usize>) -> Option<Rewrite>) -> String {
        let start = text.find('¦').unwrap();
        let rest = &text[start + '¦'.len_utf8()..];
        let end = rest.find('¦').map_or(start, |end| start + end);
        let plain = text.replace('¦', "");
        let Some(new_text) = work(&plain, start..end) else {
            return "nothing".to_owned();
        };
        let mut new = plain.clone();
        new.replace_range(new_text.range, &new_text.text);
        let Range { start, end } = new_text.selection;
        if start != end {
            new.insert(end, '¦');
        }
        new.insert(start, '¦');
        new
    }

    fn format(text: &str, format: Format) -> String {
        with(text, |text, selection| {
            Some(apply(text, selection, format, "Title"))
        })
    }

    fn enter(text: &str) -> String {
        with(text, |text, selection| next_line(text, selection.start))
    }

    #[test]
    fn styles_are_added_and_taken_away() {
        assert_eq!(format("a ¦word¦ b", Format::Bold), "a **¦word¦** b");
        assert_eq!(format("a **¦word¦** b", Format::Bold), "a ¦word¦ b");
        assert_eq!(format("a ¦**word**¦ b", Format::Bold), "a ¦word¦ b");
        // Space at the ends is not what anybody meant.
        assert_eq!(format("a ¦word ¦b", Format::Struck), "a ~~¦word¦~~ b");
        // Both styles at once.
        assert_eq!(format("**¦word¦**", Format::Italic), "***¦word¦***");
        assert_eq!(format("***¦word¦***", Format::Italic), "**¦word¦**");
        assert_eq!(format("***¦word¦***", Format::Bold), "*¦word¦*");
        // Without a selection it is the word below the caret, or what comes next.
        assert_eq!(format("مرح¦با بك", Format::Bold), "**مرح¦با** بك");
        assert_eq!(format("one two¦", Format::Italic), "one *two¦*");
        // Out of it, back into it, and away with it.
        assert_eq!(format("**two¦**", Format::Bold), "**two**¦");
        assert_eq!(format("**two**¦", Format::Bold), "**two¦**");
        assert_eq!(format("**t¦wo**", Format::Bold), "t¦wo");
        assert_eq!(format("a ¦", Format::Code), "a `¦`");
        assert_eq!(format("a **¦**", Format::Bold), "a ¦");
        // Somewhere in the middle of it is enough.
        assert_eq!(format("**one t¦wo three**", Format::Bold), "one t¦wo three");
        assert_eq!(format("a __b *¦c*__", Format::Bold), "a b *¦c*");
        assert_eq!(format("a __b *¦c*__", Format::Italic), "a __b ¦c__");
        assert_eq!(format("`¦a b` c", Format::Code), "¦a b c");
    }

    #[test]
    fn every_line_gets_its_own_marks() {
        let text = "¦- one\n- two\n\nthree¦";
        let bold = "- **¦one**\n- **two**\n\n**three¦**";
        assert_eq!(format(text, Format::Bold), bold);
        assert_eq!(format(bold, Format::Bold), "- ¦one\n- two\n\nthree¦");
        assert_eq!(format("¦a\nb¦", Format::Code), "```\n¦a\nb¦\n```");
    }

    #[test]
    fn links_know_what_is_missing() {
        assert_eq!(format("see ¦this¦", Format::Link), "see [this](¦)");
        assert_eq!(format("¦https://a.b¦", Format::Link), "[¦](https://a.b)");
        assert_eq!(format("¦", Format::Link), "[¦]()");
        let pasted = with("see ¦this¦ now", |text, selection| {
            Some(link(text, selection, "https://a.b"))
        });
        assert_eq!(pasted, "see [this](https://a.b)¦ now");
    }

    #[test]
    fn lines_become_lists_and_back() {
        assert_eq!(format("a\n¦b\nc¦", Format::Bullets), "a\n¦- b\n- c¦");
        assert_eq!(format("¦- b\n- c¦", Format::Numbers), "¦1. b\n2. c¦");
        assert_eq!(
            format("¦1. b\n\n2. c¦", Format::Tasks),
            "¦- [ ] b\n\n- [ ] c¦"
        );
        assert_eq!(format("¦- [x] b\n- [ ] c¦", Format::Tasks), "¦b\nc¦");
        assert_eq!(format("te¦xt", Format::Bullets), "- te¦xt");
        assert_eq!(format("¦", Format::Numbers), "1. ¦");
        assert_eq!(format("> a¦", Format::Bullets), "> - a¦");
        assert_eq!(format("a\n¦b", Format::Quote), "a\n> ¦b");
        assert_eq!(format("¦> a\n> b¦", Format::Quote), "¦a\nb¦");
    }

    #[test]
    fn titles_change_their_size() {
        let mut text = "Fri¦day".to_owned();
        for expected in ["# Fri¦day", "## Fri¦day", "### Fri¦day", "Fri¦day"] {
            text = format(&text, Format::Heading);
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn blocks_have_lines_of_their_own() {
        assert_eq!(format("¦", Format::CodeBlock), "```\n¦\n```");
        assert_eq!(format("```rust\na¦\nb\n```", Format::CodeBlock), "a¦\nb");
        assert_eq!(
            format("x\n¦```\na\n```¦\ny", Format::CodeBlock),
            "x\n¦a¦\ny"
        );
        assert_eq!(format("a¦\nb", Format::Rule), "a\n---¦\nb");
        assert_eq!(
            format("a¦", Format::Table(2, 1)),
            "a\n| ¦Title 1¦ | Title 2 |\n| --- | --- |\n|  |  |\n"
        );
        assert_eq!(
            format("¦", Format::Table(1, 1)),
            "| ¦Title 1¦ |\n| --- |\n|  |\n"
        );
    }

    #[test]
    fn a_list_goes_on_by_itself() {
        assert_eq!(enter("- a¦"), "- a\n- ¦");
        assert_eq!(enter("  * a¦b"), "  * a\n  * ¦b");
        assert_eq!(enter("9. a¦"), "9. a\n10. ¦");
        assert_eq!(enter("٩. أ¦"), "٩. أ\n١٠. ¦");
        assert_eq!(enter("- [x] a¦"), "- [x] a\n- [ ] ¦");
        assert_eq!(enter("> a¦"), "> a\n> ¦");
        // Enter twice ends it.
        assert_eq!(enter("- a\n- ¦"), "- a\n¦");
        assert_eq!(enter("> ¦"), "¦");
        assert_eq!(enter("plain¦"), "nothing");
        assert_eq!(enter("¦- a"), "nothing");
        assert_eq!(enter("-5¦"), "nothing");
    }

    #[test]
    fn code_gets_an_end_and_keeps_its_place() {
        assert_eq!(enter("```rust¦"), "```rust\n¦\n```");
        assert_eq!(enter("```\n  a¦\n```"), "```\n  a\n  ¦\n```");
        assert_eq!(enter("```\na\n```¦"), "nothing");
        assert_eq!(enter("```a```¦"), "nothing");
        let wants = |text: &str| {
            let at = text.find('¦').unwrap();
            wants_lines(&text.replace('¦', ""), at)
        };
        assert!(wants("```¦") && wants("```\n¦\n```") && wants("```rust¦\na\n```"));
        assert!(!wants("```\na\n```¦") && !wants("`a¦`") && !wants("¦```\na\n```"));
        let tab = |text: &str, is_back| with(text, |text, range| tab(text, &range, is_back));
        assert_eq!(tab("```\na¦\n```", false), "```\na    ¦\n```");
        assert_eq!(tab("```\n      a¦\n```", true), "```\n  a¦\n```");
        assert_eq!(tab("```\n¦a\nb¦\n```", false), "```\n¦    a\n    b¦\n```");
    }

    #[test]
    fn controls_know_what_is_on() {
        let on = |text: &str| {
            let start = text.find('¦').unwrap();
            let rest = &text[start + '¦'.len_utf8()..];
            let end = rest.find('¦').map_or(start, |end| start + end);
            current(&text.replace('¦', ""), &(start..end))
        };
        assert_eq!(on("a¦"), []);
        assert_eq!(on("**a ¦b** c"), [Format::Bold]);
        assert_eq!(on("**a b** ¦c"), []);
        assert_eq!(on("***a¦***"), [Format::Bold, Format::Italic]);
        assert_eq!(on("¦~~a~~¦"), [Format::Struck]);
        assert_eq!(on("# `a¦`"), [Format::Code, Format::Heading]);
        assert_eq!(on("> - a¦"), [Format::Bullets, Format::Quote]);
        assert_eq!(on("¦1. a\n2. b¦"), [Format::Numbers]);
        assert_eq!(on("```\n- *a*¦\n```"), [Format::CodeBlock]);
    }

    #[test]
    fn pasted_addresses_belong_to_the_selected_words() {
        let paste =
            |text: &str, address: &str| with(text, |text, range| paste(text, &range, address));
        assert_eq!(
            paste("¦this¦ one", "https://a.b\n"),
            "[this](https://a.b)¦ one"
        );
        for (text, pasted) in [
            ("this ¦", "https://a.b"),
            ("¦this¦", "a.b"),
            ("¦this¦", "https://a.b and more"),
            ("¦https://c.d¦", "https://a.b"),
            ("```\n¦a¦\n```", "https://a.b"),
        ] {
            assert_eq!(paste(text, pasted), "nothing", "{text}");
        }
    }

    #[test]
    fn every_key_does_what_its_name_says() {
        for key in ('a'..='z').chain('0'..='9') {
            for shift in ["", "Shift+"] {
                let Some(format) = Format::of(key, !shift.is_empty()) else {
                    continue;
                };
                if !cfg!(target_os = "macos") {
                    let keys = format!("Ctrl+{shift}{}", key.to_uppercase());
                    assert_eq!(format.keys(), Some(keys.as_str()));
                }
            }
        }
    }

    #[test]
    fn entries_move_in_and_out() {
        let go = |text: &str, is_out| with(text, |text, range| shift(text, &range, is_out));
        assert_eq!(go("- a¦", false), "  - a¦");
        assert_eq!(go("  - a¦", true), "- a¦");
        assert_eq!(go("- a¦", true), "- a¦");
        assert_eq!(go("¦- a\n- b¦", false), "¦  - a\n  - b¦");
        assert_eq!(go("text¦", false), "nothing");
    }

    #[test]
    fn a_table_is_filled_cell_by_cell() {
        let go =
            |text: &str, is_back| with(text, |text, range| next_cell(text, range.end, is_back));
        let head = "| ¦Title 1¦ | Title 2 |\n| --- | --- |\n|  |  |\n";
        let second = "| Title 1 | ¦Title 2¦ |\n| --- | --- |\n|  |  |\n";
        let third = "| Title 1 | Title 2 |\n| --- | --- |\n| ¦ |  |\n";
        assert_eq!(go(head, false), second);
        assert_eq!(go(second, false), third);
        assert_eq!(
            go(third, false),
            "| Title 1 | Title 2 |\n| --- | --- |\n|  | ¦ |\n"
        );
        assert_eq!(go(third, true), second);
        assert_eq!(
            go("| a |\n|---|\n| b¦ |", false),
            "| a |\n|---|\n| b |\n| ¦ |"
        );
        assert_eq!(go("no table¦", false), "nothing");
    }

    proptest! {
        #[test]
        fn nothing_ever_panics(
            text in r"([ \n*~`#>|\[\]().-]|[a-cأبé1٣🔥]|- \[ \] |\| a \||```\n){0,30}",
            a in 0_usize..80,
            b in 0_usize..80,
        ) {
            let places: Vec<usize> = (0..=text.len()).filter(|at| text.is_char_boundary(*at)).collect();
            let (a, b) = (places[a % places.len()], places[b % places.len()]);
            let selection = a.min(b)..a.max(b);
            let _ = current(&text, &selection);
            let formats = [
                Format::Bold, Format::Italic, Format::Struck, Format::Code, Format::Link,
                Format::Heading, Format::Bullets, Format::Numbers, Format::Tasks, Format::Quote,
                Format::CodeBlock, Format::Table(2, 2), Format::Rule,
            ];
            let edits = formats.map(|format| Some(apply(&text, selection.clone(), format, "T")));
            let keys = [
                next_line(&text, selection.end),
                next_cell(&text, selection.end, false),
                next_cell(&text, selection.end, true),
                shift(&text, &selection, true),
                shift(&text, &selection, false),
                tab(&text, &selection, true),
                tab(&text, &selection, false),
            ];
            for new_text in edits.into_iter().chain(keys).flatten() {
                let mut new = text.clone();
                new.replace_range(new_text.range, &new_text.text);
                // Whatever is selected exists.
                prop_assert!(new.get(new_text.selection).is_some());
            }
        }
    }
}
