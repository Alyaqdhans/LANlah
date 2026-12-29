//! The markup of messages: Markdown, as people know it from elsewhere.
//!
//! Titles, lists, tasks, tables, quotes, code, links and styles. Whatever does not make
//! sense stays as it was typed, so no message ever loses text, and somebody with an older
//! version can still read everything.

mod blocks;
mod code;
mod inline;
mod paint;

use unicode_segmentation::UnicodeSegmentation;

pub(crate) use blocks::parse;
#[cfg(test)]
pub(crate) use inline::inline;
pub(crate) use paint::{Ink, Role, paint};

/// A part of a message that stands on its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Block {
    /// Running text.
    Text(Vec<Span>),
    /// A title, from 1, the largest, to 6.
    Heading(u8, Vec<Span>),
    /// What somebody else said.
    Quote(Vec<Self>),
    /// Code, shown exactly as written.
    Code(Code),
    List(List),
    Table(Table),
    /// A line that divides.
    Rule,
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
    /// What it is in the code it belongs to.
    pub(crate) shade: Shade,
}

impl Span {
    /// Whether both look the same, whatever they say.
    fn is_like(&self, other: &Self) -> bool {
        let style = |span: &Self| (span.bold, span.italic, span.struck, span.code, span.shade);
        style(self) == style(other) && self.link == other.link
    }
}

/// What a piece of code is, which decides how it is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Shade {
    #[default]
    Plain,
    Comment,
    Keyword,
    /// Text and numbers.
    Value,
    Added,
    Removed,
}

/// A block of code.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Code {
    pub(crate) spans: Vec<Span>,
    /// The name of the language, as somebody wrote it.
    pub(crate) language: String,
}

/// Says that the text behind it is read from left to right. It cannot be seen.
pub(super) const LEFT_TO_RIGHT: char = '\u{200e}';

impl Code {
    fn new(text: &str, language: &str) -> Self {
        let mut spans = code::highlight(text, language);
        // That is how code is read, in whatever language somebody comments on it. Without a
        // mark, the first letter of a line would decide.
        let mut lines = text.split('\n').map(|line| direction(line) == Some(true));
        if lines.clone().any(|is_rtl| is_rtl) {
            let mut is_rtl = lines.next();
            for span in &mut spans {
                let mut marked = String::with_capacity(span.text.len() + 8);
                for piece in span.text.split_inclusive('\n') {
                    // Only the first piece of a line still knows its direction.
                    if is_rtl.take() == Some(true) {
                        marked.push(LEFT_TO_RIGHT);
                    }
                    marked.push_str(piece);
                    if piece.ends_with('\n') {
                        is_rtl = lines.next();
                    }
                }
                span.text = marked;
            }
        }
        Self {
            spans,
            language: language.to_owned(),
        }
    }

    /// The code itself.
    pub(crate) fn text(&self) -> String {
        let text: String = self.spans.iter().map(|span| span.text.as_str()).collect();
        text.replace(LEFT_TO_RIGHT, "")
    }
}

/// A list. The entries of one with a number count on from it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct List {
    pub(crate) first: Option<u64>,
    pub(crate) digits: Digits,
    pub(crate) items: Vec<Item>,
}

/// The digits a list is counted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Digits {
    Latin,
    Arabic,
    Persian,
}

impl Digits {
    const fn zero(self) -> char {
        match self {
            Self::Latin => '0',
            Self::Arabic => '٠',
            Self::Persian => '۰',
        }
    }

    /// The digits that one of them belongs to.
    fn of(digit: char) -> Option<Self> {
        let all = [Self::Latin, Self::Arabic, Self::Persian];
        all.into_iter().find(|digits| digits.value(digit).is_some())
    }

    fn value(self, digit: char) -> Option<u64> {
        let value = (digit as u32).checked_sub(self.zero() as u32)?;
        (value < 10).then_some(value.into())
    }

    /// Writes a number.
    pub(crate) fn write(self, number: u64) -> String {
        let digits = number.to_string();
        let digits = digits.bytes().map(|digit| u32::from(digit - b'0'));
        let digits = digits.filter_map(|digit| char::from_u32(self.zero() as u32 + digit));
        digits.collect()
    }
}

/// An entry of a list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Item {
    pub(crate) task: Option<Task>,
    pub(crate) blocks: Vec<Block>,
}

/// Something to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Task {
    pub(crate) is_done: bool,
    /// Where the mark that says so is in the message.
    pub(crate) at: usize,
}

/// Which side of its column text is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Align {
    Start,
    Middle,
    End,
}

/// Rows and columns. All rows have as many cells as there are columns.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Table {
    pub(crate) head: Vec<Vec<Span>>,
    pub(crate) rows: Vec<Vec<Vec<Span>>>,
    pub(crate) aligns: Vec<Align>,
}

impl Table {
    /// Whether it is read from right to left, which the first cell that says so decides.
    pub(crate) fn is_rtl(&self) -> Option<bool> {
        let cells = self.head.iter().chain(self.rows.iter().flatten());
        cells.flatten().find_map(|span| direction(&span.text))
    }
}

/// Whether text begins with a letter that is written from right to left. Nothing if there
/// is no letter in it.
pub(crate) fn direction(text: &str) -> Option<bool> {
    let first = text.chars().find(|c| c.is_alphabetic())?;
    Some(inline::is_rtl(first))
}

impl Block {
    /// Whether it is read from right to left. Nothing if there is no letter in it.
    pub(crate) fn is_rtl(&self) -> Option<bool> {
        let of = |spans: &[Span]| spans.iter().find_map(|span| direction(&span.text));
        match self {
            Self::Text(spans) | Self::Heading(_, spans) => of(spans),
            Self::Quote(blocks) => blocks.iter().find_map(Self::is_rtl),
            Self::List(list) => list.is_rtl(),
            Self::Table(table) => table.is_rtl(),
            Self::Code(_) | Self::Rule => None,
        }
    }

    /// Writes it down on a single line, without its markup.
    fn tell(&self, out: &mut String) {
        let mut add = |text: &str| {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(text);
        };
        let plain =
            |spans: &[Span]| -> String { spans.iter().map(|span| span.text.as_str()).collect() };
        match self {
            Self::Text(spans) | Self::Heading(_, spans) => add(&plain(spans)),
            Self::Quote(blocks) => blocks.iter().for_each(|block| block.tell(out)),
            Self::Code(code) => add(&code.text()),
            Self::List(list) => {
                for (index, item) in list.items.iter().enumerate() {
                    let mark = match (item.task, list.first) {
                        (Some(Task { is_done: true, .. }), _) => "☑".to_owned(),
                        (Some(_), _) => "☐".to_owned(),
                        (None, Some(first)) => {
                            format!("{}.", list.digits.write(first + index as u64))
                        }
                        (None, None) => "•".to_owned(),
                    };
                    if !out.is_empty() && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push_str(&mark);
                    item.blocks.iter().for_each(|block| block.tell(out));
                }
            }
            Self::Table(table) => {
                for row in std::iter::once(&table.head).chain(&table.rows) {
                    let cells: Vec<String> = row.iter().map(|cell| plain(cell)).collect();
                    add(&cells.join(" | "));
                }
            }
            Self::Rule => {}
        }
    }
}

impl List {
    pub(crate) fn is_rtl(&self) -> Option<bool> {
        let blocks = self.items.iter().flat_map(|item| &item.blocks);
        blocks.into_iter().find_map(Block::is_rtl)
    }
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
pub(crate) fn is_emoji_only(blocks: &[Block]) -> bool {
    let [Block::Text(spans)] = blocks else {
        return false;
    };
    let mut count = 0;
    for span in spans {
        for grapheme in span.text.graphemes(true).filter(|g| !g.trim().is_empty()) {
            count += 1;
            if count > 6 || span.code || emojis::get(grapheme).is_none() {
                return false;
            }
        }
    }
    count > 0
}

/// The message without its markup, on one line, for previews.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::new();
    for block in parse(text) {
        block.tell(&mut out);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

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

    fn text(content: &str) -> Block {
        Block::Text(inline(content))
    }

    fn code(content: &str, language: &str) -> Block {
        Block::Code(Code::new(content, language))
    }

    /// Spells blocks out, one per line, with what is inside of others further in.
    fn outline(source: &str) -> String {
        fn go(blocks: &[Block], depth: usize, out: &mut Vec<String>) {
            for block in blocks {
                let shift = "  ".repeat(depth);
                let plain = |spans: &[Span]| -> String {
                    let text: String = spans.iter().map(|span| span.text.as_str()).collect();
                    text.replace('\n', &format!("\n{shift}"))
                };
                match block {
                    Block::Text(spans) => out.push(format!("{shift}{}", plain(spans))),
                    Block::Heading(level, spans) => {
                        out.push(format!("{shift}h{level} {}", plain(spans)));
                    }
                    Block::Quote(blocks) => {
                        out.push(format!("{shift}quote"));
                        go(blocks, depth + 1, out);
                    }
                    Block::Code(code) => {
                        out.push(format!("{shift}code {}: {}", code.language, code.text()));
                    }
                    Block::List(list) => {
                        let first = list
                            .first
                            .map_or("bullets".to_owned(), |n| list.digits.write(n));
                        out.push(format!("{shift}list {first}"));
                        for item in &list.items {
                            let task = item
                                .task
                                .map_or("", |task| if task.is_done { " done" } else { " open" });
                            out.push(format!("{shift}-{task}"));
                            go(&item.blocks, depth + 1, out);
                        }
                    }
                    Block::Table(table) => {
                        for row in std::iter::once(&table.head).chain(&table.rows) {
                            let cells: Vec<_> = row.iter().map(|cell| plain(cell)).collect();
                            out.push(format!("{shift}| {} |", cells.join(" | ")));
                        }
                    }
                    Block::Rule => out.push(format!("{shift}---")),
                }
            }
        }
        let mut out = Vec::new();
        go(&parse(source), 0, &mut out);
        out.join("\n")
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
        assert_eq!(
            spell("__loud__ and _quiet_"),
            ["b:loud", ": and ", "i:quiet"]
        );
        assert_eq!(spell("**a `**` b**"), ["b:a ", "bc:**", "b: b"]);
    }

    #[test]
    fn arabic_words_have_one_style() {
        assert_eq!(
            spell("يوم **الجمعة**، سأحضر"),
            [":يوم ", "b:الجمعة،", ": سأحضر"]
        );
        assert_eq!(spell("ال**مهم** هنا"), ["b:المهم", ": هنا"]);
        assert_eq!(spell("**مهم**ة هنا"), ["b:مهمة", ": هنا"]);
        assert_eq!(spell("**مهم**"), ["b:مهم"]);
        assert_eq!(spell("**(مهم)**. ثم"), ["b:(مهم)", ":. ثم"]);
        assert_eq!(spell("`cables`، ثم"), ["c:cables", ":، ثم"]);
    }

    #[test]
    fn an_and_takes_no_style_away() {
        assert_eq!(
            spell("**عمر** و**سارة** و*لينا*، ثم"),
            ["b:عمر", ": ", "b:وسارة", ": ", "i:ولينا،", ": ثم"]
        );
        // Latin letters and numbers have an order of their own.
        assert_eq!(spell("و`code` ثم"), [":و", "c:code", ": ثم"]);
        assert_eq!(spell("و**2** ثم"), [":و", "b:2", ": ثم"]);
        assert_eq!(spell("*قبل* و*بعد*"), ["i:قبل", ": ", "i:وبعد"]);
        assert_eq!(spell("**2**و**ثلاثة**"), ["b:2وثلاثة"]);
        assert_eq!(
            spell("و[الموقع](https://a.example) ثم"),
            ["l:والموقع", ": ثم"]
        );
        // Whoever copies code gets nothing else with it.
        assert_eq!(spell("و`ملف` ثم"), [":وملف ثم"]);
    }

    #[test]
    fn half_a_word_does_not_hide_where_a_link_leads() {
        let address = "https://evil.example";
        assert_eq!(
            spell(&format!("[بنك]({address}).السعودية")),
            [":بنك.السعودية"]
        );
        assert_eq!(
            spell(&format!("ب.ن[كالسعودية]({address})")),
            [":ب.نكالسعودية"]
        );
        // This is all that looks like a link.
        assert_eq!(spell(&format!("بنك.[هنا]({address})")), [":بنك.", "l:هنا"]);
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
            r"\\NAS\Games\new",
            r"C:\Users\rayan",
            "[no] (link)",
            "[a](not a link)",
            "10:30:45",
            ":nothing_like_that:",
            r"¯\_(ツ)_/¯",
            ">_<",
            "<3",
        ] {
            assert_eq!(spell(text), [format!(":{text}")]);
            assert_eq!(outline(text), text);
        }
    }

    #[test]
    fn a_backslash_takes_the_meaning_of_a_sign() {
        assert_eq!(spell(r"\*not\* this"), [":*not* this"]);
        assert_eq!(spell(r"**a \** b**"), [r"b:a ** b"]);
        assert_eq!(outline(r"\# no title"), "# no title");
        assert_eq!(outline(r"1\. no list"), "1. no list");
    }

    #[test]
    fn code_is_left_alone() {
        assert_eq!(spell("run `a *b* c` now"), [":run ", "c:a *b* c", ": now"]);
        assert_eq!(spell("`` a`b ``"), ["c:a`b"]);
        assert_eq!(
            parse("look:\n```rust\nlet a = 1;\n\nlet *b*;\n```\nnice"),
            [
                text("look:"),
                code("let a = 1;\n\nlet *b*;", "rust"),
                text("nice")
            ]
        );
        assert_eq!(parse("```one line```"), [code("one line", "")]);
        assert_eq!(
            parse("a ```b``` c"),
            [text("a "), code("b", ""), text(" c")]
        );
        assert_eq!(parse("``` open"), [text("``` open")]);
        // Some people are in a hurry.
        assert_eq!(
            parse("```\nfirst\nlast``` and more"),
            [code("first\nlast", ""), text("and more")]
        );
        assert_eq!(parse("~~~\n```\n~~~"), [code("```", "")]);
        // Whatever is not a language belongs to the code.
        assert_eq!(parse("```C++\nint a;\n```"), [code("int a;", "C++")]);
        assert_eq!(parse("```hello\nthere```"), [code("hello\nthere", "")]);
        assert_eq!(parse("```hello\n```"), [code("hello", "")]);
    }

    #[test]
    fn titles_have_levels() {
        assert_eq!(
            outline("# One\n### Three ###\n####### none"),
            "h1 One\nh3 Three\n####### none"
        );
        // Nobody wants a title for a number or a tag.
        assert_eq!(outline("#1 fan\n#lanlah"), "#1 fan\n#lanlah");
    }

    #[test]
    fn quotes_contain_anything() {
        assert_eq!(
            parse("> first\n> second\nmine"),
            [Block::Quote(vec![text("first\nsecond")]), text("mine")]
        );
        assert_eq!(
            outline("> a\n>> b\n> - c\n> - d"),
            "quote\n  a\n  quote\n    b\n  list bullets\n  -\n    c\n  -\n    d"
        );
    }

    #[test]
    fn lists_can_be_inside_of_each_other() {
        assert_eq!(
            outline("- a\n  - b\n    more\n  - c\n- d\nend"),
            "list bullets\n-\n  a\n  list bullets\n  -\n    b\n    more\n  -\n    c\n-\n  d\nend"
        );
        assert_eq!(
            outline("3. three\n4) other\n\n5) five"),
            "list 3\n-\n  three\nlist 4\n-\n  other\n-\n  five"
        );
        assert_eq!(outline("١. أول\n٢. ثان"), "list ١\n-\n  أول\n-\n  ثان");
        // Neither of these is a list.
        assert_eq!(outline("-5 degrees\n3.14\n+1"), "-5 degrees\n3.14\n+1");
        // An empty line does not end one, but something else does.
        assert_eq!(
            outline("- a\n\n- b\n\ntext"),
            "list bullets\n-\n  a\n-\n  b\ntext"
        );
    }

    #[test]
    fn tasks_know_where_their_mark_is() {
        fn marks(blocks: &[Block], out: &mut Vec<usize>) {
            for block in blocks {
                if let Block::List(list) = block {
                    for item in &list.items {
                        out.extend(item.task.map(|task| task.at));
                        marks(&item.blocks, out);
                    }
                }
            }
        }

        let source = "Todo:\n- [ ] buy **cables**\n- [x] map\n  1. [X] deep\n- [y] no";
        assert_eq!(
            outline(source),
            "Todo:\nlist bullets\n- open\n  buy cables\n- done\n  map\n  list 1\n  - done\n    deep\n-\n  [y] no"
        );
        let mut found = Vec::new();
        marks(&parse(source), &mut found);
        let signs: Vec<_> = found.iter().map(|at| &source[*at..=*at]).collect();
        assert_eq!(signs, [" ", "x", "X"]);
    }

    #[test]
    fn tables_have_the_same_cells_in_every_row() {
        let source =
            "| Game | Players |  |\n|:--|--:|:-:|\n| `a|b` | 4 | x | y |\n| c \\| d |\nafter";
        assert_eq!(
            outline(source),
            "| Game | Players |  |\n| a|b | 4 | x | y |\n| c | d |  |  |\nafter"
        );
        let Some(Block::Table(table)) = parse(source).into_iter().next() else {
            panic!("there is a table");
        };
        assert_eq!(table.aligns, [Align::Start, Align::End, Align::Middle]);
        assert_eq!(table.is_rtl(), Some(false));
        // Neither of these is one.
        for text in ["a | b", "a | b\nc | d", "a | b\n---", "| a |\n|---|---|"] {
            assert_eq!(outline(text).replace("---", ""), text.replace("---", ""));
        }
    }

    #[test]
    fn a_border_too_many_takes_nothing_away() {
        let rows = |source: &str| -> Vec<Vec<String>> {
            let Some(Block::Table(table)) = parse(source).into_iter().next() else {
                panic!("there is a table");
            };
            let text = |cell: &Vec<Span>| cell.iter().map(|span| span.text.as_str()).collect();
            let rows = std::iter::once(&table.head).chain(&table.rows);
            rows.map(|row| row.iter().map(text).collect()).collect()
        };
        assert_eq!(
            rows("|a|b|\n|-|-|\n| 1 | 2 | 3 ||\n|1||\n|| x || y"),
            [["a", "b"], ["1", "2 | 3"], ["1", ""], ["", "x || y"]]
        );
        assert_eq!(
            rows("|a|\n|-|\n x || y \n| `x | y` \\| | |\n||"),
            [["a"], ["x || y"], ["x | y |"], [""]]
        );
        // There are more columns than anybody can read.
        let wide = format!("|{}\n|{}", "a|".repeat(18), "-|".repeat(18));
        assert_eq!(rows(&wide)[0][14..], ["a", "a|a|a"]);
    }

    #[test]
    fn lines_can_divide() {
        assert_eq!(outline("a\n---\nb\n* * *\n--"), "a\n---\nb\n---\n--");
    }

    #[test]
    fn links_can_have_a_name() {
        let links = |text: &str| -> Vec<(String, String)> {
            let spans = inline(text).into_iter();
            spans
                .filter_map(|span| Some((span.text, span.link?)))
                .collect()
        };
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            links("see [the *map*](https://example.com/a_(b) \"title\")!"),
            [
                pair("the ", "https://example.com/a_(b)"),
                pair("map", "https://example.com/a_(b)")
            ]
        );
        assert_eq!(
            links("[site](example.com/x)"),
            [pair("site", "https://example.com/x")]
        );
        assert_eq!(
            links("![cat](https://a.b/cat.png)"),
            [pair("cat", "https://a.b/cat.png")]
        );
        assert_eq!(
            links("<https://example.com>"),
            [pair("https://example.com", "https://example.com")]
        );
        assert_eq!(
            links("www.example.com."),
            [pair("www.example.com", "https://www.example.com")]
        );
        // What would run something, or lead somewhere on this computer, is no link.
        for text in [
            "[a](javascript:alert)",
            "[a](file:///c:/x)",
            "[a](../x)",
            "[a](C:\\x)",
        ] {
            assert_eq!(links(text), [], "{text}");
        }
    }

    #[test]
    fn nobody_is_led_astray() {
        let shown =
            |text: &str| -> String { inline(text).into_iter().map(|span| span.text).collect() };
        assert_eq!(
            shown("[https://bank.com](https://evil.com/bank.com)"),
            "https://bank.com (evil.com)"
        );
        assert_eq!(
            shown("[bank.com](https://bank.com@evil.com)"),
            "bank.com (evil.com)"
        );
        assert_eq!(shown("[bank.com](https://www.bank.com/login)"), "bank.com");
        assert_eq!(shown("[my bank](https://evil.com)"), "my bank");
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
        let is_emoji_only = |text| is_emoji_only(&parse(text));
        assert!(is_emoji_only("👍"));
        assert!(is_emoji_only("👨‍👩‍👧 🇴🇲"));
        assert!(is_emoji_only(":fire: 🔥"));
        assert!(!is_emoji_only("ok 👍"));
        assert!(!is_emoji_only("7"));
        assert!(!is_emoji_only(""));
        assert!(!is_emoji_only("`👍`"));
        assert!(!is_emoji_only("- 👍"));
        assert!(!is_emoji_only("👍👍👍👍👍👍👍"));
        assert_eq!(spell("so :fire:!"), [":so 🔥!"]);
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
        assert_eq!(
            plain("# Friday\n- [x] map\n- [ ] snacks\n\n| a | b |\n|--|--|\n| 1 | 2 |"),
            "Friday ☑ map ☐ snacks a | b 1 | 2"
        );
        assert_eq!(plain("2. two\n3. three"), "2. two 3. three");
    }

    #[test]
    fn code_is_read_from_left_to_right() {
        let source = "# تعليق\nx = 1  # قيمة\n# نهاية";
        let Some(Block::Code(code)) = parse(&format!("```py\n{source}\n```")).pop() else {
            panic!("no code");
        };
        assert_eq!(code.text(), source);
        let shown: String = code.spans.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(shown, "\u{200e}# تعليق\nx = 1  # قيمة\n\u{200e}# نهاية");
    }

    /// Whoever sends such a message does not mean well.
    #[test]
    fn nobody_can_keep_others_waiting() {
        let nasty = [
            "*a **b _c ~~d ",
            "[a](b",
            "[a",
            "[a](b [",
            "![",
            "[[",
            "((",
            "](",
            "`",
            "`a ``b ```c ",
            "\\",
            "*",
            "**a*",
            "_a ",
            "~~a ",
            "***a ",
            "https://a.b)",
            "www.",
            "www.,",
            "www.-",
            "https://",
            "<https://a",
            ":a",
            ":",
            "> ",
            ">",
            "- ",
            "- a\n",
            "\n",
            "  - a\n",
            "1. ",
            "| a ",
            "|",
            "|-|\n",
            "a | b\n--|--\n",
            "```a```",
            "```\n",
            "```a\n",
            "~~~\n",
            "# ",
            "- [ ] ",
            "/*",
            "\"",
            "'",
            "```c\n/* \" ' // ",
            "🔥",
            "أ*ب",
        ];
        for part in nasty {
            for end in ["", "a", ")", "]", "\n- b", "\n```"] {
                let mut text = part.repeat(8000 / part.chars().count());
                text.push_str(end);
                let start = std::time::Instant::now();
                std::hint::black_box((parse(&text), paint(&text)));
                let took = start.elapsed().as_millis();
                // It takes a few milliseconds, even without any optimisation.
                assert!(took < 1500, "{part:?} … {end:?} took {took} ms");
            }
        }
    }

    proptest! {
        #[test]
        fn strange_input_never_panics(text in r"([ \t\n*_~`#>|\[\]()!<:\\.0-9a-dأبت-]|https://|- \[x\] |é|🔥|```){0,60}") {
            let blocks = parse(&text);
            let _ = is_emoji_only(&blocks);
            let _ = plain(&text);
        }

        #[test]
        fn letters_and_numbers_never_disappear(
            text in r"([ \n*_~`#>|\[\]().-]|[abأبت0-9]|```|\n\|?-\|-\|?\n|\| ?[abأ]){0,60}",
        ) {
            // Everything with a meaning is a sign. The rest has to be there, in this order.
            // Only the numbers of lists are written anew. No language is called `a` or `b`.
            let keep = |text: &str| text.chars().filter(|c| c.is_alphabetic()).collect::<String>();
            prop_assert_eq!(keep(&plain(&text)), keep(&text));
        }
    }
}
