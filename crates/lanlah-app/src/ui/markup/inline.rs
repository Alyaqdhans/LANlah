//! Splits running text into pieces with a style each.

use super::Span;

/// Characters that a backslash takes their meaning from. Not the backslash itself, because
/// `\\NAS\Games` is a place and not a mistake.
const ESCAPED: &str = "*_~`#|[]()!<>-+.:";
/// Shrugs contain an escaped sign, and everybody forgets that.
const SHRUG: &str = r"¯\_(ツ)_/¯";
/// The longest name of an emoji.
const LONGEST_NAME: usize = 40;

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

fn style(text: &str, base: &Span, spans: &mut Vec<Span>) {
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
            push(&text[plain..at], base, spans);
            plain = at + 1;
            at = plain + escaped;
            continue;
        }
        // What replaces the text, and how much of it.
        let found = code(rest, base)
            .or_else(|| named_link(rest, base))
            .or_else(|| link(rest, before, base))
            .or_else(|| emoji(rest, before, base));
        if let Some((new, length)) = found {
            push(&text[plain..at], base, spans);
            for span in new {
                join(span, spans);
            }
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
        at += step;
    }
    push(&text[plain..], base, spans);
}

/// The length of a character that has lost its meaning to a backslash before it.
fn escaped(rest: &str) -> Option<usize> {
    let next = rest.strip_prefix('\\')?.chars().next()?;
    ESCAPED.contains(next).then_some(next.len_utf8())
}

/// The length of code at the start of `rest`, and that of its marks.
fn code_length(rest: &str) -> Option<(usize, usize)> {
    let width = rest.len() - rest.trim_start_matches('`').len();
    if width == 0 {
        return None;
    }
    let mark = &rest[..width];
    let mut from = width;
    loop {
        let end = from + rest[from..].find(mark)?;
        let after = &rest[end + width..];
        if end == width || !after.starts_with('`') {
            return (end > width).then_some((end - width, width));
        }
        // Longer rows of marks belong to the code.
        from = end + width + (after.len() - after.trim_start_matches('`').len());
    }
}

fn code(rest: &str, base: &Span) -> Option<(Vec<Span>, usize)> {
    let (length, width) = code_length(rest)?;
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
    Some((vec![span], length + 2 * width))
}

/// Length of what is between two brackets, which may contain others.
fn enclosed(rest: &str, open: char, close: char) -> Option<usize> {
    let inside = rest.strip_prefix(open)?;
    let mut depth = 0;
    let mut at = 0;
    while at < inside.len() {
        let here = &inside[at..];
        if let Some(length) = escaped(here) {
            at += 1 + length;
            continue;
        }
        if let Some((length, width)) = code_length(here) {
            at += length + 2 * width;
            continue;
        }
        let c = here.chars().next()?;
        if c == close {
            if depth == 0 {
                return Some(at);
            }
            depth -= 1;
        } else if c == open {
            depth += 1;
        } else if c == '\n' {
            return None;
        }
        at += c.len_utf8();
    }
    None
}

/// A link with a name of its own, or a picture, which is only opened when somebody wants to.
fn named_link(rest: &str, base: &Span) -> Option<(Vec<Span>, usize)> {
    let is_picture = rest.starts_with("![");
    let start = &rest[usize::from(is_picture)..];
    let length = enclosed(start, '[', ']')?;
    let name = &start[1..=length];
    let target = &start[length + 2..];
    let target_length = enclosed(target, '(', ')')?;
    let inside = target[1..=target_length].trim();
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
    let name = name.trim();
    if name.is_empty() {
        push(&address, &base, &mut spans);
    } else {
        // The name cannot contain another link.
        style(name, &Span::default(), &mut spans);
        for span in &mut spans {
            span.link.clone_from(&base.link);
            span.bold |= base.bold;
            span.italic |= base.italic;
            span.struck |= base.struck;
        }
    }
    let shown: String = spans.iter().map(|span| span.text.as_str()).collect();
    if is_misleading(&shown, &address) {
        // The name looks like a different address, so the real one is shown as well.
        let real = format!(" ({})", host(&address).unwrap_or(&address));
        push(&real, &base, &mut spans);
    }
    let length = usize::from(is_picture) + length + 2 + target_length + 2;
    Some((spans, length))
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
fn link(rest: &str, before: Option<char>, base: &Span) -> Option<(Vec<Span>, usize)> {
    if before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    // Between `<` and `>`, the signs around it are not part of the text.
    if let Some(inside) = rest.strip_prefix('<') {
        let length = inside.find('>')?;
        let address = &inside[..length];
        (link_length(address)? == length).then_some(())?;
        return Some((linked(address, address, base), length + 2));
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
    Some((linked(address, &full, base), length))
}

fn linked(text: &str, address: &str, base: &Span) -> Vec<Span> {
    vec![Span {
        text: text.to_owned(),
        link: Some(address.to_owned()),
        ..base.clone()
    }]
}

/// An emoji that somebody has written as `:name:`.
fn emoji(rest: &str, before: Option<char>, base: &Span) -> Option<(Vec<Span>, usize)> {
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
    Some((spans, length + 2))
}

/// Finds a pair of marks at the start of `rest`, and the length of what they
/// enclose.
fn pair(rest: &str, before: Option<char>) -> Option<(&'static str, Apply, usize)> {
    let (mark, apply) = PAIRS.into_iter().find(|(mark, _)| rest.starts_with(mark))?;
    let is_underscore = mark.starts_with('_');
    let inside = &rest[mark.len()..];
    // Marks hug the words they style, which keeps `2 * 3 * 4` intact.
    if inside.starts_with(char::is_whitespace) {
        return None;
    }
    // Underscores inside words are part of names such as `snake_case`.
    if is_underscore && before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let single = &mark[..1];
    let mut length = 0;
    while length < inside.len() {
        let here = &inside[length..];
        // Neither code nor escaped signs end anything.
        if let Some(escaped) = escaped(here) {
            length += 1 + escaped;
            continue;
        }
        if let Some((code, width)) = code_length(here) {
            length += code + 2 * width;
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
        let ends_word = !is_underscore || after.is_none_or(|c| !c.is_alphanumeric());
        // `*` must not stop at the first half of `**`.
        let is_whole = mark.len() == 2
            || !(here[1..].starts_with(single) || inside[..length].ends_with(single));
        if hugs && ends_word && is_whole {
            return Some((mark, apply, length));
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
fn join(mut span: Span, spans: &mut Vec<Span>) {
    if span.text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        let text = std::mem::take(&mut span.text);
        let before = std::mem::take(&mut last.text);
        let is_alike = *last == span;
        last.text = before;
        if is_alike {
            last.text.push_str(&text);
            return;
        }
        span.text = text;
    }
    spans.push(span);
}

/// Length of the link at the start of `text`, without punctuation that belongs
/// to the sentence around it.
fn link_length(text: &str) -> Option<usize> {
    let scheme = ["https://", "http://", "www."].into_iter().find(|scheme| {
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
    let is_complete = scheme != "www." || full_address(link).is_some();
    (link.len() > scheme.len() && is_complete).then_some(link.len())
}
