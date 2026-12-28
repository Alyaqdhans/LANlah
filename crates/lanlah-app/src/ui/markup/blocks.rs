//! Splits a message into what stands on its own: titles, lists, tables, quotes, code and
//! the text between them.
//!
//! The rules are those of Markdown as GitHub knows it, except where they would surprise
//! somebody who just writes a message: every line stays a line, a sign that means nothing
//! stays where it is, and nothing disappears.

use super::code::is_language;
use super::inline::inline;
use super::{Align, Block, Code, Digits, Item, List, Span, Table, Task};

/// How deep quotes and lists can be inside of each other.
pub(super) const DEEPEST: usize = 6;
/// Columns of a table. Whatever would be in others is in the last one.
const COLUMNS: usize = 16;
/// Rows of a table.
const ROWS: usize = 200;

/// Splits a message into blocks.
pub(crate) fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.split('\n').collect();
    Parser { text }.blocks(&lines, 0)
}

struct Parser<'a> {
    /// The whole message, of which all lines are parts.
    text: &'a str,
}

impl<'a> Parser<'a> {
    fn blocks(&self, lines: &[&'a str], depth: usize) -> Vec<Block> {
        let mut blocks = Vec::new();
        // Lines of running text.
        let mut open: Vec<&str> = Vec::new();
        let mut at = 0;
        // What follows the end of some code in the same line.
        let mut rest: Option<&'a str> = None;
        while at < lines.len() {
            let line = rest.take().unwrap_or(lines[at]);
            let following = &lines[at + 1..];
            if let Some((code, count, after)) = fence(line, following) {
                close(&mut open, &mut blocks);
                blocks.push(Block::Code(code));
                at += count;
                rest = after;
                if after.is_none() {
                    at += 1;
                }
                continue;
            }
            let found = heading(line)
                .map(|heading| (heading, 1))
                .or_else(|| is_rule(line).then_some((Block::Rule, 1)))
                .or_else(|| table(line, following))
                .or_else(|| (depth < DEEPEST).then(|| self.quote(line, following, depth))?)
                .or_else(|| (depth < DEEPEST).then(|| self.list(line, following, depth))?);
            if let Some((block, count)) = found {
                close(&mut open, &mut blocks);
                blocks.push(block);
                at += count;
            } else {
                open.push(line);
                at += 1;
            }
        }
        close(&mut open, &mut blocks);
        blocks
    }

    /// What somebody else said, and how many lines it has.
    fn quote(&self, line: &'a str, following: &[&'a str], depth: usize) -> Option<(Block, usize)> {
        let mut lines = vec![unquote(line)?];
        lines.extend(following.iter().map_while(|line| unquote(line)));
        let count = lines.len();
        Some((Block::Quote(self.blocks(&lines, depth + 1)), count))
    }

    /// A list with everything in it, and how many lines it has.
    fn list(&self, line: &'a str, following: &[&'a str], depth: usize) -> Option<(Block, usize)> {
        let first = Marker::of(line)?;
        let mut items = vec![vec![first.rest]];
        let mut inside = first.inside;
        let mut count = 1;
        while let Some(line) = following.get(count - 1) {
            let marker = Marker::of(line).filter(|marker| marker.belongs_next_to(&first));
            if line.trim().is_empty() {
                // It goes on after empty lines if what follows belongs to it.
                let rest = following[count - 1..].iter();
                let blank = rest.take_while(|line| line.trim().is_empty()).count();
                let goes_on = following.get(count - 1 + blank).is_some_and(|next| {
                    let marker = Marker::of(next);
                    indent(next) >= first.indent + 2
                        || marker.is_some_and(|marker| marker.belongs_next_to(&first))
                });
                if !goes_on {
                    break;
                }
                items.last_mut()?.extend(std::iter::repeat_n("", blank));
                count += blank;
                continue;
            }
            if let Some(marker) = marker {
                inside = marker.inside;
                items.push(vec![marker.rest]);
            } else if indent(line) >= first.indent + 2 {
                items.last_mut()?.push(outdent(line, inside));
            } else {
                break;
            }
            count += 1;
        }
        let items = items.into_iter().map(|lines| self.item(lines, depth));
        let list = List {
            first: first.number,
            digits: first.digits,
            items: items.collect(),
        };
        Some((Block::List(list), count))
    }

    fn item(&self, mut lines: Vec<&'a str>, depth: usize) -> Item {
        let mut task = None;
        if let Some(first) = lines.first_mut() {
            let bytes = first.as_bytes();
            let is_box = bytes.first() == Some(&b'[')
                && bytes.get(2) == Some(&b']')
                && matches!(bytes.get(3), None | Some(b' '));
            let state = bytes.get(1).filter(|_| is_box);
            if let Some(state @ (b' ' | b'x' | b'X')) = state {
                task = Some(Task {
                    is_done: *state != b' ',
                    at: self.offset(first) + 1,
                });
                *first = first[3..].trim_start();
            }
        }
        Item {
            task,
            blocks: self.blocks(&lines, depth + 1),
        }
    }

    /// Where a part of the message begins.
    fn offset(&self, part: &str) -> usize {
        (part.as_ptr() as usize).saturating_sub(self.text.as_ptr() as usize)
    }
}

/// Ends running text.
fn close(open: &mut Vec<&str>, blocks: &mut Vec<Block>) {
    let is_blank = |line: &&str| line.trim().is_empty();
    let first = open.iter().position(|line| !is_blank(line));
    let last = open.iter().rposition(|line| !is_blank(line));
    if let (Some(first), Some(last)) = (first, last) {
        paragraph(&open[first..=last].join("\n"), blocks);
    }
    open.clear();
}

/// Running text, in the middle of which there can be code of its own.
fn paragraph(text: &str, blocks: &mut Vec<Block>) {
    let running = |text: &str| {
        let text = text.trim_matches('\n');
        (!text.trim().is_empty()).then(|| Block::Text(inline(text)))
    };
    let mut rest = text;
    while let Some(start) = rest.find("```")
        && let Some(length) = rest[start + 3..].find("```")
        && !rest[start + 3..start + 3 + length].trim().is_empty()
    {
        blocks.extend(running(&rest[..start]));
        let code = rest[start + 3..start + 3 + length].trim_matches('\n');
        blocks.push(Block::Code(Code::new(code, "")));
        rest = &rest[start + 6 + length..];
    }
    blocks.extend(running(rest));
}

/// Spaces at the beginning of a line.
fn indent(line: &str) -> usize {
    let blanks = line.chars().take_while(|c| matches!(c, ' ' | '\t'));
    blanks.map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

/// Removes up to `most` spaces from the beginning of a line.
fn outdent(line: &str, most: usize) -> &str {
    let mut width = 0;
    let end = line.find(|c| {
        width += match c {
            ' ' => 1,
            '\t' => 4,
            _ => return true,
        };
        width > most
    });
    &line[end.unwrap_or(line.len())..]
}

/// Code between fences: what is in it, how many more lines it takes, and what follows it in
/// its last line.
pub(super) fn fence<'a>(
    line: &'a str,
    following: &[&'a str],
) -> Option<(Code, usize, Option<&'a str>)> {
    let line = line.trim_start();
    let sign = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let width = line.len() - line.trim_start_matches(sign).len();
    if width < 3 || (sign == '~' && line.len() == width && following.is_empty()) {
        return None;
    }
    let (mark, info) = line.split_at(width);
    if info.contains(mark) {
        // It ends in the same line, which is a matter of the text around it.
        return None;
    }
    // A word right after the fence can name the language. Anything else is code already.
    let info = info.trim();
    let is_code = !info.is_empty() && !is_language(info);
    let mut lines = if is_code { vec![info] } else { Vec::new() };
    let end = following.iter().position(|line| line.contains(mark))?;
    lines.extend(&following[..end]);
    let last = following[end];
    let (code, after) = last.split_once(mark)?;
    if !code.trim().is_empty() {
        lines.push(code);
    }
    let after = after.trim_start_matches(sign);
    let after = (!after.trim().is_empty()).then(|| after.trim_start());
    let code = lines.join("\n");
    let code = code.trim_matches('\n');
    let language = if is_code { "" } else { info };
    // An empty pair of fences is nothing anybody wants to see.
    (!code.trim().is_empty()).then(|| (Code::new(code, language), end + 1, after))
}

pub(super) fn heading(line: &str) -> Option<Block> {
    let text = line.trim_start_matches('#');
    let level = line.len() - text.len();
    if !(1..=6).contains(&level) || !text.starts_with([' ', '\t']) {
        return None;
    }
    let mut text = text.trim();
    // Some people close them as well.
    let open = text.trim_end_matches('#');
    if open.ends_with(' ') || open.is_empty() {
        text = open.trim_end();
    }
    (!text.is_empty()).then(|| Block::Heading(level as u8, inline(text)))
}

/// Whether a line only divides.
pub(super) fn is_rule(line: &str) -> bool {
    let mut signs = line.chars().filter(|c| !matches!(c, ' ' | '\t'));
    let Some(sign @ ('-' | '*' | '_')) = signs.next() else {
        return false;
    };
    let mut count = 1;
    signs.all(|other| {
        count += 1;
        other == sign
    }) && count >= 3
}

/// What a quoted line says. Faces such as `>_<` are not meant like that.
pub(super) fn unquote(line: &str) -> Option<&str> {
    let rest = line.trim_start().strip_prefix('>')?;
    let text = rest.trim_start_matches('>');
    (text.is_empty() || text.starts_with([' ', '\t']))
        .then(|| rest.strip_prefix(' ').unwrap_or(rest))
}

/// What an entry of a list begins with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Marker<'a> {
    indent: usize,
    /// The sign itself, or what follows the number.
    sign: char,
    number: Option<u64>,
    digits: Digits,
    /// How far the text of the entry is away from the beginning of the line.
    inside: usize,
    pub(super) rest: &'a str,
}

impl<'a> Marker<'a> {
    pub(super) fn of(line: &'a str) -> Option<Self> {
        let indent = indent(line);
        let text = line.trim_start_matches([' ', '\t']);
        let first = text.chars().next()?;
        let (sign, number, digits, width) = if matches!(first, '-' | '*' | '+' | '•') {
            (first, None, Digits::Latin, first.len_utf8())
        } else {
            let digits = Digits::of(first)?;
            let end = text.find(|c| digits.value(c).is_none())?;
            let sign = text[end..]
                .chars()
                .next()
                .filter(|c| matches!(c, '.' | ')'))?;
            if text[..end].chars().count() > 9 {
                return None;
            }
            let number = text[..end].chars().filter_map(|c| digits.value(c));
            let number = number.fold(0, |sum, digit| sum * 10 + digit);
            (sign, Some(number), digits, end + 1)
        };
        let rest = &text[width..];
        // Without a space, it is `-5`, `+1` or `3.14`.
        let rest = if rest.is_empty() {
            rest
        } else {
            rest.strip_prefix([' ', '\t'])?
        };
        Some(Self {
            indent,
            sign,
            number,
            digits,
            inside: indent + text[..width].chars().count() + 1,
            rest: rest.trim_start(),
        })
    }

    /// Whether both are entries of the same list.
    fn belongs_next_to(&self, first: &Self) -> bool {
        let is_alike = self.sign == first.sign && self.number.is_some() == first.number.is_some();
        is_alike && self.indent.abs_diff(first.indent) < 2
    }
}

/// A table, and how many lines it has.
pub(super) fn table(line: &str, following: &[&str]) -> Option<(Block, usize)> {
    let below = following.first().filter(|_| line.contains('|'))?;
    let aligns: Vec<Align> = cells(below, usize::MAX)
        .iter()
        .map(|cell| align(cell))
        .collect::<Option<_>>()?;
    if cells(line, usize::MAX).len() != aligns.len() || !below.contains(['|', ':']) {
        return None;
    }
    let columns = aligns.len().min(COLUMNS);
    let row = |line: &str| -> Vec<Vec<Span>> {
        let cells = cells(line, columns);
        let texts = cells.iter().map(String::as_str);
        // Every row has the same number of cells, whatever somebody wrote.
        let texts = texts.chain(std::iter::repeat(""));
        texts.take(columns).map(inline).collect()
    };
    let rows = following[1..].iter();
    let rows = rows.take_while(|line| line.contains('|') && !line.trim().is_empty());
    let rows: Vec<_> = rows.take(ROWS).map(|line| row(line)).collect();
    let count = 2 + rows.len();
    let table = Table {
        head: row(line),
        rows,
        aligns: aligns.into_iter().take(COLUMNS).collect(),
    };
    Some((Block::Table(table), count))
}

/// Splits a row of a table into so many cells `at_most`. The last one gets everything that is
/// left, just as it was typed, so a border too many takes nothing away.
fn cells(line: &str, at_most: usize) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = Vec::new();
    let mut cell = String::new();
    // How much of the cell there is without the borders and spaces at its end.
    let mut end = 0;
    let mut is_code = false;
    let mut signs = line.chars().peekable();
    while let Some(sign) = signs.next() {
        match sign {
            '\\' if signs.peek() == Some(&'|') => {
                signs.next();
                cell.push('|');
                end = cell.len();
            }
            '|' if !is_code && cells.len() + 1 < at_most => {
                cells.push(cell[..end].trim_start().to_owned());
                cell.clear();
                end = 0;
            }
            '|' if !is_code => cell.push(sign),
            _ => {
                is_code ^= sign == '`';
                cell.push(sign);
                if !sign.is_whitespace() {
                    end = cell.len();
                }
            }
        }
    }
    // The border at the end of a row does not begin another cell.
    if end > 0 || cells.is_empty() {
        cells.push(cell[..end].trim_start().to_owned());
    }
    cells
}

/// Reads a cell of the line below the head.
fn align(cell: &str) -> Option<Align> {
    let dashes = cell.trim_start_matches(':').trim_end_matches(':');
    if dashes.is_empty() || !dashes.chars().all(|c| c == '-') {
        return None;
    }
    Some(match (cell.starts_with(':'), cell.ends_with(':')) {
        (true, true) => Align::Middle,
        (false, true) => Align::End,
        _ => Align::Start,
    })
}
