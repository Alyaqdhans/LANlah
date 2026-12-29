//! Splits running text into pieces with a style each.
//!
//! Anybody can send any text, so reading one must not take longer than its length allows.
//! Nothing here looks for the same thing twice.

use std::collections::HashMap;
use std::ops::Range;

use super::Span;

/// Characters that a backslash takes their meaning from. Not the backslash itself, because
/// `\\NAS\Games` is a place and not a mistake.
const ESCAPED: &str = "*_~`#|[]()!<>-+.:";
/// Shrugs contain an escaped sign, and everybody forgets that.
const SHRUG: &str = r"¯\_(ツ)_/¯";
/// The longest name of an emoji.
const LONGEST_NAME: usize = 40;
/// How deep styles can be inside of each other. There are only a few, but somebody could
/// send a thousand stars.
const DEEPEST: usize = 8;

/// Splits running text into styled spans.
pub(crate) fn inline(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    style(text, &Span::default(), &mut spans);
    let mut spans = close_words(spans);
    for span in &mut spans {
        // With the rest of its word, the name of a link can say something else than before.
        let pretends = |address: &mut String| is_misleading(&span.text, address);
        span.link.take_if(pretends);
    }
    spans
}

/// Whoever wants to know what is in a text, part by part.
pub(super) trait Reader<'a> {
    /// Text in a style.
    fn text(&mut self, part: &'a str, style: &Span);

    /// Signs that say what the text next to them looks like.
    fn mark(&mut self, part: &'a str, style: &Span);

    /// Something that reads differently from how it is written. `inside` is the part of it
    /// that is not just signs.
    fn found(&mut self, part: &'a str, found: Found);
}

/// Something that reads differently from how it is written.
pub(super) struct Found {
    pub(super) spans: Vec<Span>,
    length: usize,
    pub(super) inside: Range<usize>,
}

/// Only what is meant to be read matters.
impl<'a> Reader<'a> for Vec<Span> {
    fn text(&mut self, part: &'a str, style: &Span) {
        push(part, style, self);
    }

    fn mark(&mut self, _part: &'a str, _style: &Span) {}

    fn found(&mut self, _part: &'a str, found: Found) {
        for span in found.spans {
            join(span, self);
        }
    }
}

/// Lets styles end where words do, in text written from right to left. The text
/// layout puts the pieces of such a word in the wrong order otherwise, for
/// instance a comma right behind a bold word. Letters are joined there, so a
/// style for half a word would not look right anyway.
///
/// The longer part of a word decides. In Arabic, "and" is a single letter that is
/// part of the next word, and it should not take the style of that word away.
fn close_words(spans: Vec<Span>) -> Vec<Span> {
    let mut closed: Vec<Span> = Vec::with_capacity(spans.len());
    // Where the last word begins in the last span, and how many letters it has.
    let mut word = (0, 0);
    for mut span in spans {
        if let Some(last) = closed.last_mut()
            && last.text.ends_with(is_rtl)
        {
            let (start, length) = word;
            let end = span.text.find(ends_word).unwrap_or(span.text.len());
            let own = letters(&span.text[..end]);
            // Nothing becomes code that was not meant to be.
            if own > length && !span.code && !last.code {
                span.text.insert_str(0, &last.text[start..]);
                last.text.truncate(start);
                if last.text.is_empty() {
                    closed.pop();
                }
            } else {
                last.text.push_str(&span.text[..end]);
                span.text.drain(..end);
                word.1 += own;
                if span.text.is_empty() {
                    continue;
                }
            }
        }
        let before = span.text.char_indices().rfind(|(_, c)| ends_word(*c));
        let start = before.map_or(0, |(index, c)| index + c.len_utf8());
        word = (start, letters(&span.text[start..]));
        match closed.last_mut() {
            Some(last) if last.is_like(&span) => {
                word.0 += last.text.len();
                last.text.push_str(&span.text);
            }
            _ => closed.push(span),
        }
    }
    closed
}

/// Whether a word that is written from right to left ends before this character. Latin
/// letters and numbers have an order of their own, even without a space in between.
fn ends_word(c: char) -> bool {
    c.is_whitespace() || (c.is_alphanumeric() && !is_rtl(c))
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

/// Whether a character belongs to a script that is written from right to left.
pub(super) const fn is_rtl(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// Turns a style on.
type Apply = fn(&mut Span);

const PAIRS: [(&str, Apply); 5] = [
    ("**", |span| span.bold = true),
    ("__", |span| span.bold = true),
    ("~~", |span| span.struck = true),
    ("*", |span| span.italic = true),
    ("_", |span| span.italic = true),
];

/// Reads a text aloud, in the order in which it is written.
pub(super) fn style<'a>(text: &'a str, base: &Span, reader: &mut impl Reader<'a>) {
    within(text, base, 0, reader);
}

/// Reads what is inside of so many styles.
fn within<'a>(text: &'a str, base: &Span, depth: usize, reader: &mut impl Reader<'a>) {
    if depth >= DEEPEST {
        return reader.text(text, base);
    }
    // A link cannot contain another one.
    let brackets = if base.link.is_none() {
        brackets(text)
    } else {
        HashMap::new()
    };
    // Marks that nothing closes from here on.
    let mut is_unclosed = [false; PAIRS.len()];
    let mut plain = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let before = text[..at].chars().next_back();
        let step = rest.chars().next().map_or(1, char::len_utf8);

        if rest.starts_with(SHRUG) {
            at += SHRUG.len();
            continue;
        }
        if let Some(escaped) = escaped(rest) {
            reader.text(&text[plain..at], base);
            reader.mark(&text[at..=at], base);
            plain = at + 1;
            at = plain + escaped;
            continue;
        }
        let found = match ticks(rest) {
            Ticks::Unclosed(width) => {
                at += width;
                continue;
            }
            Ticks::Code(length, width) => Some(code(rest, length, width, base)),
            Ticks::None if base.link.is_some() => emoji(rest, before, base),
            Ticks::None => named_link(text, at, &brackets, base)
                .or_else(|| link(rest, before, base))
                .or_else(|| emoji(rest, before, base)),
        };
        if let Some(found) = found {
            reader.text(&text[plain..at], base);
            let part = &rest[..found.length];
            at += found.length;
            reader.found(part, found);
            plain = at;
            continue;
        }
        let pair = PAIRS.iter().position(|(mark, _)| rest.starts_with(mark));
        if let Some(index) = pair.filter(|index| !is_unclosed[*index])
            && let Some(inside) = opened(rest, before, PAIRS[index].0)
        {
            let (mark, apply) = PAIRS[index];
            if let Some(length) = closed(inside, mark) {
                reader.text(&text[plain..at], base);
                let mut inner = base.clone();
                apply(&mut inner);
                let end = mark.len() + length;
                reader.mark(&rest[..mark.len()], &inner);
                within(&inside[..length], &inner, depth + 1, reader);
                reader.mark(&rest[end..end + mark.len()], &inner);
                at += end + mark.len();
                plain = at;
                continue;
            }
            is_unclosed[index] = true;
        }
        at += step;
    }
    reader.text(&text[plain..], base);
}

/// The length of a character that has lost its meaning to a backslash before it.
fn escaped(rest: &str) -> Option<usize> {
    let next = rest.strip_prefix('\\')?.chars().next()?;
    ESCAPED.contains(next).then_some(next.len_utf8())
}

/// What the backticks at the start of a text are.
enum Ticks {
    None,
    /// So many that nothing closes.
    Unclosed(usize),
    /// The beginning of code: its length, and that of the marks on each side.
    Code(usize, usize),
}

fn ticks(rest: &str) -> Ticks {
    let width = rest.len() - rest.trim_start_matches('`').len();
    if width == 0 {
        return Ticks::None;
    }
    let mark = &rest[..width];
    let mut from = width;
    while let Some(end) = rest[from..].find(mark) {
        let end = from + end;
        let after = &rest[end + width..];
        if !after.starts_with('`') {
            return Ticks::Code(end - width, width);
        }
        // Longer rows of marks belong to the code.
        from = end + width + (after.len() - after.trim_start_matches('`').len());
    }
    Ticks::Unclosed(width)
}

/// How far to go so as not to look into code or at signs that have lost their meaning.
fn skipped(rest: &str) -> Option<usize> {
    if let Some(length) = escaped(rest) {
        return Some(1 + length);
    }
    match ticks(rest) {
        Ticks::None => None,
        Ticks::Unclosed(width) => Some(width),
        Ticks::Code(length, width) => Some(length + 2 * width),
    }
}

fn code(rest: &str, length: usize, width: usize, base: &Span) -> Found {
    let mut text = &rest[width..width + length];
    if width > 1 {
        // A space keeps marks at the edges of the code apart from those around it.
        text = text.strip_prefix(' ').unwrap_or(text);
        text = text.strip_suffix(' ').unwrap_or(text);
    }
    let span = Span {
        text: text.to_owned(),
        code: true,
        ..base.clone()
    };
    Found {
        spans: vec![span],
        length: length + 2 * width,
        inside: width..width + length,
    }
}

/// For every bracket that opens something, where that is closed. Nothing goes on in the next
/// line.
fn brackets(text: &str) -> HashMap<usize, usize> {
    let mut closed = HashMap::new();
    if !text.contains("](") {
        return closed;
    }
    let (mut square, mut round) = (Vec::new(), Vec::new());
    let mut at = 0;
    while let Some(sign) = text[at..].chars().next() {
        if let Some(length) = skipped(&text[at..]) {
            at += length;
            continue;
        }
        match sign {
            '[' => square.push(at),
            '(' => round.push(at),
            ']' => closed.extend(square.pop().map(|open| (open, at))),
            ')' => closed.extend(round.pop().map(|open| (open, at))),
            '\n' => {
                square.clear();
                round.clear();
            }
            _ => {}
        }
        at += sign.len_utf8();
    }
    closed
}

/// A link with a name of its own, or a picture, which is only opened when somebody wants to.
fn named_link(
    text: &str,
    at: usize,
    brackets: &HashMap<usize, usize>,
    base: &Span,
) -> Option<Found> {
    let is_picture = text[at..].starts_with("![");
    let open = at + usize::from(is_picture);
    if !text[open..].starts_with('[') {
        return None;
    }
    let close = *brackets.get(&open)?;
    let target = close + 1;
    if !text[target..].starts_with('(') {
        return None;
    }
    let end = *brackets.get(&target)?;
    let inside = text[target + 1..end].trim();
    // A title in quotes says nothing that the name does not.
    let address = inside.split_once(char::is_whitespace);
    let address = address.map_or(inside, |(address, title)| {
        let is_title = title.trim_start().starts_with(['"', '\'']);
        if is_title { address } else { inside }
    });
    let address = address.trim_start_matches('<').trim_end_matches('>');
    let address = full_address(address)?;
    let base = Span {
        link: Some(address.clone()),
        ..base.clone()
    };
    let mut spans = Vec::new();
    let name = text[open + 1..close].trim();
    if name.is_empty() {
        push(&address, &base, &mut spans);
    } else {
        style(name, &base, &mut spans);
    }
    let shown: String = spans.iter().map(|span| span.text.as_str()).collect();
    if is_misleading(&shown, &address) {
        // The name looks like a different address, so the real one is shown as well.
        let real = format!(" ({})", host(&address).unwrap_or(&address));
        push(&real, &base, &mut spans);
    }
    Some(Found {
        spans,
        length: end + 1 - at,
        inside: open + 1 - at..close - at,
    })
}

/// An address that can be opened.
fn full_address(address: &str) -> Option<String> {
    if address.is_empty() || address.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = address.to_ascii_lowercase();
    if ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
    {
        return Some(address.to_owned());
    }
    // `example.com/page` is clear enough. Nothing else is opened.
    let host = address.split(['/', '?', '#']).next()?;
    let (name, end) = host.rsplit_once('.')?;
    let is_name = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '.'))
    };
    (is_name(name) && is_name(end) && end.len() > 1 && !end.contains(|c: char| c.is_numeric()))
        .then(|| format!("https://{address}"))
}

/// The name of the computer in an address.
fn host(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    Some(host.strip_prefix("www.").unwrap_or(host))
}

/// Whether a name pretends to lead somewhere else.
fn is_misleading(name: &str, address: &str) -> bool {
    let pretended = full_address(name.trim());
    let pretended = pretended.as_deref().and_then(host);
    pretended.is_some_and(|pretended| {
        host(address).is_none_or(|real| !real.eq_ignore_ascii_case(pretended))
    })
}

/// A link as it is.
fn link(rest: &str, before: Option<char>, base: &Span) -> Option<Found> {
    if before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    // Between `<` and `>`, the signs around it are not part of the text.
    if let Some(inside) = rest.strip_prefix('<') {
        let length = inside.find('>')?;
        let address = &inside[..length];
        (link_length(address)? == length).then_some(())?;
        return Some(linked(address, address, base, 1));
    }
    // Nor does one begin in the middle of another.
    if before.is_some_and(|c| matches!(c, '.' | '-')) {
        return None;
    }
    let length = link_length(rest)?;
    let address = &rest[..length];
    let is_short = address
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("www."));
    let full = if is_short {
        format!("https://{address}")
    } else {
        address.to_owned()
    };
    Some(linked(address, &full, base, 0))
}

/// A link with so many signs on each side of it.
fn linked(text: &str, address: &str, base: &Span, margin: usize) -> Found {
    let span = Span {
        text: text.to_owned(),
        link: Some(address.to_owned()),
        ..base.clone()
    };
    Found {
        spans: vec![span],
        length: text.len() + 2 * margin,
        inside: margin..margin + text.len(),
    }
}

/// An emoji that somebody has written as `:name:`.
fn emoji(rest: &str, before: Option<char>, base: &Span) -> Option<Found> {
    let inside = rest.strip_prefix(':')?;
    if before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let is_part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+');
    let length = inside.find(|c| !is_part(c))?;
    if length == 0 || length > LONGEST_NAME || !inside[length..].starts_with(':') {
        return None;
    }
    let emoji = emojis::get_by_shortcode(&inside[..length])?;
    let mut spans = Vec::new();
    push(emoji.as_str(), base, &mut spans);
    Some(Found {
        spans,
        length: length + 2,
        inside: 0..length + 2,
    })
}

/// What follows a mark at the start of `rest`, if something can begin there.
fn opened<'a>(rest: &'a str, before: Option<char>, mark: &str) -> Option<&'a str> {
    let inside = &rest[mark.len()..];
    // Marks hug the words they style, which keeps `2 * 3 * 4` intact.
    if inside.starts_with(char::is_whitespace) {
        return None;
    }
    // Underscores inside words are part of names such as `snake_case`.
    let is_name = mark.starts_with('_') && before.is_some_and(char::is_alphanumeric);
    (!is_name).then_some(inside)
}

/// The length of what a mark encloses that has been opened right before `inside`. If nothing
/// closes it, nothing closes the same mark further on either.
fn closed(inside: &str, mark: &str) -> Option<usize> {
    let single = &mark[..1];
    let mut length = 0;
    while length < inside.len() {
        let here = &inside[length..];
        // Neither code nor escaped signs end anything.
        if let Some(skipped) = skipped(here) {
            length += skipped;
            continue;
        }
        if !here.starts_with(mark) {
            length += here.chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let after = here[mark.len()..].chars().next();
        // Of three stars, the last two close what the first two opened.
        if mark.len() == 2 && here[2..].starts_with(single) {
            length += 1;
            continue;
        }
        let hugs = length > 0 && !inside[..length].ends_with(char::is_whitespace);
        let ends_word = !mark.starts_with('_') || after.is_none_or(|c| !c.is_alphanumeric());
        // `*` must not stop at the first half of `**`.
        let is_whole = mark.len() == 2
            || !(here[1..].starts_with(single) || inside[..length].ends_with(single));
        if hugs && ends_word && is_whole {
            return Some(length);
        }
        length += mark.len();
    }
    None
}

fn push(text: &str, style: &Span, spans: &mut Vec<Span>) {
    let span = Span {
        text: text.to_owned(),
        ..style.clone()
    };
    join(span, spans);
}

/// Adds a span, or makes the last one longer if both have the same style.
fn join(span: Span, spans: &mut Vec<Span>) {
    if span.text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(last) if last.is_like(&span) => last.text.push_str(&span.text),
        _ => spans.push(span),
    }
}

/// Length of the link at the start of `text`, without punctuation that belongs
/// to the sentence around it.
fn link_length(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://", "www."].into_iter().find(|scheme| {
        text.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })?;
    if scheme == "www." {
        // What cannot be a name is not worth a closer look.
        let is_part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.');
        let name = &text[..text.find(|c| !is_part(c)).unwrap_or(text.len())];
        full_address(name.trim_end_matches(['.', '-']))?;
    }
    let end = text
        .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '|'))
        .unwrap_or(text.len());
    let mut link = &text[..end];
    // How many more brackets are closed than opened.
    let unmatched = |open: char, close: char| {
        let signs = link.chars();
        signs.fold(0_isize, |sum, c| {
            sum + isize::from(c == close) - isize::from(c == open)
        })
    };
    let (mut round, mut square) = (unmatched('(', ')'), unmatched('[', ']'));
    while let Some(last) = link.chars().next_back() {
        let is_trailing = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' | '~' | '_' | '،' | '؛' | '؟' | '»' => {
                true
            }
            ')' => round > 0,
            ']' => square > 0,
            _ => false,
        };
        if !is_trailing {
            break;
        }
        round -= isize::from(last == ')');
        square -= isize::from(last == ']');
        link = &link[..link.len() - last.len_utf8()];
    }
    let is_complete = scheme != "www." || full_address(link).is_some();
    (link.len() > scheme.len() && is_complete).then_some(link.len())
}
