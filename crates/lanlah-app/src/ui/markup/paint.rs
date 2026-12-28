//! What a message looks like while it is still being written.
//!
//! Every sign stays where it is, but those that only say what the text around them is stand
//! back, and that text looks the way it is going to.

use std::ops::Range;

use super::blocks::{DEEPEST, Marker, fence, heading, is_rule, table, unquote};
use super::inline::{Found, Reader, style};
use super::{Shade, Span, code};

/// How a part of a text is written.
#[expect(clippy::struct_excessive_bools, reason = "the styles are independent")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ink {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) struck: bool,
    pub(crate) code: bool,
    pub(crate) role: Role,
}

/// What a part of a text is there for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Role {
    /// To be read.
    #[default]
    Text,
    /// To be read, but it stands back.
    Quiet,
    /// To say what the text around it is.
    Mark,
    /// To begin an entry of a list, or to divide.
    Sign,
    /// To be opened.
    Link,
    /// Code, by what it is there.
    Code(Shade),
}

/// Tells how every part of a text is written, from its beginning to its end. What is left
/// out is ordinary text.
pub(crate) fn paint(text: &str) -> Vec<(Range<usize>, Ink)> {
    let mut painter = Painter {
        text,
        inks: Vec::new(),
        base: Ink::default(),
        depth: 0,
    };
    let lines: Vec<&str> = text.split('\n').collect();
    painter.blocks(&lines);
    painter.inks
}

struct Painter<'a> {
    text: &'a str,
    inks: Vec<(Range<usize>, Ink)>,
    /// What everything looks like where it is at the moment.
    base: Ink,
    /// How many quotes and lists are around it.
    depth: usize,
}

impl<'a> Reader<'a> for Painter<'a> {
    fn text(&mut self, part: &'a str, style: &Span) {
        self.add(part, self.base.role, style);
    }

    fn mark(&mut self, part: &'a str, style: &Span) {
        self.add(part, Role::Mark, style);
    }

    fn found(&mut self, part: &'a str, found: Found) {
        let Some(first) = found.spans.first() else {
            return;
        };
        let role = if first.link.is_some() {
            Role::Link
        } else if first.code {
            self.base.role
        } else {
            // The name of an emoji.
            Role::Sign
        };
        self.add(&part[..found.inside.start], Role::Mark, first);
        self.add(&part[found.inside.clone()], role, first);
        self.add(&part[found.inside.end..], Role::Mark, first);
    }
}

impl<'a> Painter<'a> {
    /// Where a part of the text begins.
    fn offset(&self, part: &str) -> usize {
        (part.as_ptr() as usize).saturating_sub(self.text.as_ptr() as usize)
    }

    fn add(&mut self, part: &str, role: Role, style: &Span) {
        let start = self.offset(part);
        self.put(
            start..start + part.len(),
            Ink {
                bold: self.base.bold || style.bold,
                italic: style.italic,
                struck: style.struck,
                code: style.code,
                role,
            },
        );
    }

    fn put(&mut self, range: Range<usize>, ink: Ink) {
        if range.is_empty() || ink == Ink::default() {
            return;
        }
        match self.inks.last_mut() {
            Some((last, same)) if last.end == range.start && *same == ink => last.end = range.end,
            _ => self.inks.push((range, ink)),
        }
    }

    /// Something that is only a sign, whatever is around it.
    fn sign(&mut self, part: &str, role: Role) {
        self.add(part, role, &Span::default());
    }

    /// Paints with something different about everything.
    fn with(&mut self, change: impl FnOnce(&mut Ink), work: impl FnOnce(&mut Self)) {
        let before = self.base;
        change(&mut self.base);
        self.depth += 1;
        work(self);
        self.depth -= 1;
        self.base = before;
    }

    fn blocks(&mut self, lines: &[&'a str]) {
        // Lines of running text.
        let mut open: Vec<&'a str> = Vec::new();
        let mut at = 0;
        while at < lines.len() {
            let taken = self.block(lines[at], &lines[at + 1..], &mut open);
            if taken == 0 {
                open.push(lines[at]);
                at += 1;
            }
            at += taken;
        }
        self.close(&mut open);
    }

    /// Paints running text. A style can go on in the next line.
    fn close(&mut self, open: &mut Vec<&'a str>) {
        let (Some(first), Some(last)) = (open.first(), open.last()) else {
            return;
        };
        let whole = self.offset(first)..self.offset(last) + last.len();
        let length = open.iter().map(|line| line.len() + 1).sum::<usize>() - 1;
        if whole.len() == length {
            let text = self.text;
            style(&text[whole], &Span::default(), self);
        } else {
            // There are signs of a quote between them.
            for line in open.iter() {
                style(line, &Span::default(), self);
            }
        }
        open.clear();
    }

    /// Paints what stands on its own, and says how many lines that was.
    fn block(&mut self, line: &'a str, following: &[&'a str], open: &mut Vec<&'a str>) -> usize {
        if let Some((code, count, after)) = fence(line, following) {
            self.close(open);
            let after = after.unwrap_or_default();
            self.code(line, &code.language, &following[..count], after);
            return count + 1;
        }
        if heading(line).is_some() {
            self.close(open);
            let signs = line.len() - line.trim_start_matches('#').len();
            self.with(
                |ink| ink.bold = true,
                |this| {
                    this.sign(&line[..signs], Role::Mark);
                    style(&line[signs..], &Span::default(), this);
                },
            );
            return 1;
        }
        if is_rule(line) {
            self.close(open);
            self.sign(line, Role::Sign);
            return 1;
        }
        if let Some((_, count)) = table(line, following) {
            self.close(open);
            self.with(|ink| ink.bold = true, |this| this.row(line));
            self.sign(following[0], Role::Mark);
            for line in &following[1..count - 1] {
                self.row(line);
            }
            return count;
        }
        if self.depth >= DEEPEST {
            return 0;
        }
        if unquote(line).is_some() {
            self.close(open);
            let mut inside = Vec::new();
            for line in std::iter::once(&line).chain(following) {
                let Some(rest) = unquote(line) else {
                    break;
                };
                inside.push((&line[..line.len() - rest.len()], rest));
            }
            // In the order in which they are written.
            for (sign, _) in &inside {
                self.sign(sign, Role::Sign);
            }
            let lines: Vec<&str> = inside.iter().map(|(_, rest)| *rest).collect();
            self.with(|ink| ink.role = Role::Quiet, |this| this.blocks(&lines));
            self.inks.sort_by_key(|(range, _)| range.start);
            return inside.len();
        }
        if let Some(marker) = Marker::of(line) {
            self.close(open);
            self.sign(&line[..line.len() - marker.rest.len()], Role::Sign);
            let mut rest = marker.rest;
            let mut role = self.base.role;
            for (sign, is_done) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
                if let Some(task) = rest.strip_prefix(sign) {
                    self.sign(&rest[..3], Role::Sign);
                    rest = task;
                    if is_done {
                        role = Role::Quiet;
                    }
                    break;
                }
            }
            self.with(|ink| ink.role = role, |this| this.blocks(&[rest]));
            return 1;
        }
        0
    }

    /// Code between two fences, and what follows in the last line.
    fn code(&mut self, line: &'a str, language: &str, following: &[&'a str], after: &'a str) {
        let fence = Ink {
            code: true,
            role: Role::Mark,
            ..Ink::default()
        };
        let inside = Ink {
            role: Role::Code(Shade::Plain),
            ..fence
        };
        let start = line.trim_start();
        let width = start.len() - start.trim_start_matches(['`', '~']).len();
        // Without a language, the code may begin in the first line.
        let code = if language.is_empty() {
            start[width..].trim_start()
        } else {
            ""
        };
        let (from, end) = (self.offset(line), self.offset(line) + line.len());
        self.put(from..end - code.len(), fence);
        self.put(end - code.len()..end, inside);
        let Some((last, lines)) = following.split_last() else {
            return;
        };
        let end = last.find(&start[..width]).unwrap_or(last.len());
        let from = lines
            .first()
            .map_or_else(|| self.offset(last), |line| self.offset(line));
        let until = self.offset(last) + end;
        let text = &self.text[from..until];
        let is_whole = lines.iter().map(|line| line.len() + 1).sum::<usize>() + end == text.len();
        if is_whole {
            let mut at = from;
            for span in code::highlight(text, language) {
                let ink = Ink {
                    role: Role::Code(span.shade),
                    ..inside
                };
                self.put(at..at + span.text.len(), ink);
                at += span.text.len();
            }
        } else {
            for line in lines {
                let from = self.offset(line);
                self.put(from..from + line.len(), inside);
            }
        }
        let rest = last.len() - after.len();
        self.put(until..self.offset(last) + rest, fence);
        if !after.is_empty() {
            style(after, &Span::default(), self);
        }
    }

    /// A row of a table.
    fn row(&mut self, line: &'a str) {
        let mut start = 0;
        let mut is_escaped = false;
        for (at, sign) in line.char_indices() {
            if sign == '|' && !is_escaped {
                style(&line[start..at], &Span::default(), self);
                self.sign(&line[at..=at], Role::Mark);
                start = at + 1;
            }
            is_escaped = sign == '\\' && !is_escaped;
        }
        style(&line[start..], &Span::default(), self);
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// Spells out how a text is painted: letters for styles and roles, then the part.
    fn spell(text: &str) -> Vec<String> {
        let inks = paint(text).into_iter();
        inks.map(|(range, ink)| {
            let styles = [
                (ink.bold, 'b'),
                (ink.italic, 'i'),
                (ink.struck, 's'),
                (ink.code, 'c'),
            ];
            let mut name: String = styles
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| c)
                .collect();
            name.push_str(match ink.role {
                Role::Text | Role::Code(Shade::Plain) => "",
                Role::Quiet => "quiet",
                Role::Mark => "mark",
                Role::Sign => "sign",
                Role::Link => "link",
                Role::Code(_) => "+",
            });
            format!("{name}:{}", &text[range])
        })
        .collect()
    }

    #[test]
    fn signs_stand_back() {
        assert_eq!(spell("plain, 2 * 3 * 4"), [""; 0]);
        assert_eq!(spell("a **b** c"), ["bmark:**", "b:b", "bmark:**"]);
        assert_eq!(
            spell("**a *b***"),
            [
                "bmark:**", "b:a ", "bimark:*", "bi:b", "bimark:*", "bmark:**"
            ]
        );
        assert_eq!(spell("x `y` \\*"), ["cmark:`", "c:y", "cmark:`", "mark:\\"]);
        assert_eq!(
            spell("[name](a.bc) <https://a.bc> :coffee:"),
            [
                "mark:[",
                "link:name",
                "mark:](a.bc)",
                "mark:<",
                "link:https://a.bc",
                "mark:>",
                "sign::coffee:"
            ]
        );
        // Styles can go on in the next line.
        assert_eq!(spell("**a\nb**"), ["bmark:**", "b:a\nb", "bmark:**"]);
    }

    #[test]
    fn lines_say_what_they_are() {
        assert_eq!(
            spell("## Hi *you*"),
            ["bmark:##", "b: Hi ", "bimark:*", "bi:you", "bimark:*"]
        );
        assert_eq!(spell("- a\n  1. b"), ["sign:- ", "sign:  1. "]);
        assert_eq!(
            spell("- [ ] a\n- [x] b"),
            ["sign:- [ ]", "sign:- [x]", "quiet:b"]
        );
        assert_eq!(
            spell("> a\n> - **b**"),
            [
                "sign:> ", "quiet:a", "sign:> ", "sign:- ", "bmark:**", "bquiet:b", "bmark:**"
            ]
        );
        assert_eq!(spell("a\n---"), ["sign:---"]);
        assert_eq!(
            spell("| a | b |\n|---|--:|\n| 1 | `2` |"),
            [
                "bmark:|",
                "b: a ",
                "bmark:|",
                "b: b ",
                "bmark:|",
                "mark:|---|--:|",
                "mark:|",
                "mark:|",
                "cmark:`",
                "c:2",
                "cmark:`",
                "mark:|"
            ]
        );
    }

    #[test]
    fn code_has_its_colours() {
        assert_eq!(
            spell("```rust\nlet a = 1;\n```"),
            [
                "cmark:```rust",
                "c+:let",
                "c: a = ",
                "c+:1",
                "c:;\n",
                "cmark:```"
            ]
        );
        assert_eq!(
            spell("> ```\n> a\n> ```"),
            [
                "sign:> ",
                "cmark:```",
                "sign:> ",
                "c:a",
                "sign:> ",
                "cmark:```"
            ]
        );
        assert_eq!(
            spell("```\na\n``` *b*"),
            [
                "cmark:```",
                "c:a\n",
                "cmark:``` ",
                "imark:*",
                "i:b",
                "imark:*"
            ]
        );
        assert_eq!(
            spell("``` hello\na\n```"),
            ["cmark:``` ", "c:hello", "c:a\n", "cmark:```"]
        );
        // It has not been closed yet.
        assert_eq!(spell("```\na"), [""; 0]);
    }

    proptest! {
        #[test]
        fn every_part_is_painted_once(
            text in r"([ \n*~`#>|\[\]()._:-]|[a-cأب1٣🔥]|- \[x\] |\| a \||https://a.b|```\n){0,30}",
        ) {
            let mut end = 0;
            for (range, _) in paint(&text) {
                prop_assert!(range.start >= end && text.get(range.clone()).is_some(), "{range:?}");
                end = range.end;
            }
        }
    }
}
