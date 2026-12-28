//! Colours for code.
//!
//! This knows no grammar, only what comments, texts, numbers and important words look like.
//! That is enough to find one's way, and it never gets lost in half a program.

use super::{Shade, Span};

/// Code longer than this is shown without colours.
const LONGEST: usize = 20_000;

/// What code of a language looks like.
struct Language {
    names: &'static [&'static str],
    /// What begins a comment that ends with the line.
    remarks: &'static [&'static str],
    /// What begins and ends a longer comment.
    comment: Option<(&'static str, &'static str)>,
    /// What texts begin and end with, the longest first.
    quotes: &'static [&'static str],
    words: &'static str,
    /// Whether capital letters make no difference.
    is_loose: bool,
}

const C_LIKE: Language = Language {
    names: &[],
    remarks: &["//"],
    comment: Some(("/*", "*/")),
    quotes: &["\"", "'"],
    words: "",
    is_loose: false,
};

const SCRIPT: Language = Language {
    remarks: &["#"],
    comment: None,
    ..C_LIKE
};

const LANGUAGES: &[Language] = &[
    Language {
        names: &["rust", "rs"],
        quotes: &["\""],
        words: "as async await break const continue crate dyn else enum extern false fn for if \
                impl in let loop match mod move mut pub ref return self Self static struct super \
                trait true type unsafe use where while yield",
        ..C_LIKE
    },
    Language {
        names: &[
            "c", "h", "cpp", "c++", "cc", "hpp", "cxx", "arduino", "glsl", "hlsl", "wgsl",
        ],
        words: "alignas auto bool break case catch char class co_await co_return co_yield concept \
                const constexpr continue default delete do double else enum explicit export extern \
                false final float fn for friend goto if inline int let long mutable namespace new \
                noexcept nullptr operator override private protected public register requires \
                return short signed sizeof static struct switch template this throw true try \
                typedef typename union unsigned using var virtual void volatile while",
        ..C_LIKE
    },
    Language {
        names: &["cs", "csharp", "c#"],
        words: "abstract as async await base bool break byte case catch char class const continue \
                decimal default delegate do double else enum event explicit extern false finally \
                fixed float for foreach get if implicit in int interface internal is lock long \
                namespace new null object operator out override params private protected public \
                readonly record ref return sbyte sealed set short sizeof static string struct \
                switch this throw true try typeof uint ulong using var virtual void where while \
                yield",
        ..C_LIKE
    },
    Language {
        names: &[
            "java", "kotlin", "kt", "scala", "groovy", "gradle", "dart", "swift",
        ],
        quotes: &["\"\"\"", "\"", "'"],
        words: "abstract actor any as associatedtype async await boolean break by byte case catch \
                char class companion const continue data def default defer do double else enum \
                extends extension false final finally float for fun func get guard if implements \
                import in init inline inner int interface internal is lateinit let long mixin nil \
                new null object open operator out override package private protected protocol \
                public record required return sealed self set short static struct super suspend \
                switch this throw throws trait true try typealias val var void when where while \
                with yield",
        ..C_LIKE
    },
    Language {
        names: &[
            "js",
            "javascript",
            "ts",
            "typescript",
            "jsx",
            "tsx",
            "mjs",
            "json",
            "json5",
            "jsonc",
        ],
        quotes: &["`", "\"", "'"],
        words: "abstract any as async await boolean break case catch class const continue debugger \
                declare default delete do else enum export extends false finally for from function \
                get if implements import in infer instanceof interface is keyof let namespace never \
                new null number object of private protected public readonly return satisfies set \
                static string super switch symbol this throw true try type typeof undefined unknown \
                var void while with yield",
        ..C_LIKE
    },
    Language {
        names: &["go", "golang"],
        quotes: &["`", "\"", "'"],
        words: "any break case chan const continue default defer else fallthrough false for func go \
                goto if import interface iota map nil package range return select struct switch \
                true type var",
        ..C_LIKE
    },
    Language {
        names: &["php"],
        remarks: &["//", "#"],
        words: "abstract and array as break callable case catch class clone const continue declare \
                default do echo else elseif empty enum extends false final finally fn for foreach \
                function global if implements include instanceof interface isset match namespace \
                new null or print private protected public readonly require require_once return \
                static switch this throw trait true try unset use var while xor yield",
        ..C_LIKE
    },
    Language {
        names: &["css", "scss", "less"],
        words: "and from import important include keyframes media mixin not only or supports to",
        ..C_LIKE
    },
    Language {
        names: &["python", "py"],
        quotes: &["\"\"\"", "'''", "\"", "'"],
        words: "False None True and as assert async await break case class continue def del elif \
                else except finally for from global if import in is lambda match nonlocal not or \
                pass raise return self try type while with yield",
        ..SCRIPT
    },
    Language {
        names: &["ruby", "rb", "elixir", "ex", "crystal"],
        words: "alias and begin break case class def defined do else elsif end ensure false fn for \
                if in module next nil not or redo require rescue retry return self super then true \
                undef unless until when while yield",
        ..SCRIPT
    },
    Language {
        names: &[
            "sh",
            "bash",
            "zsh",
            "shell",
            "fish",
            "console",
            "make",
            "makefile",
            "docker",
            "dockerfile",
        ],
        words: "alias case cd do done echo elif else esac eval exec exit export false fi for from \
                function if in local read return run set shift source sudo then trap true unset \
                until while cmd copy entrypoint env expose workdir FROM RUN CMD COPY ENTRYPOINT ENV \
                EXPOSE WORKDIR",
        ..SCRIPT
    },
    Language {
        names: &["powershell", "ps1", "pwsh"],
        comment: Some(("<#", "#>")),
        words: "begin break catch class continue data do dynamicparam else elseif end enum exit \
                filter finally for foreach from function if in param process return switch throw \
                trap try until using while",
        is_loose: true,
        ..SCRIPT
    },
    Language {
        names: &["bat", "cmd", "batch"],
        remarks: &["::", "rem "],
        comment: None,
        quotes: &["\""],
        words: "call cd copy del do echo else endlocal exist exit for goto if in mkdir move not off \
                pause ren rmdir set setlocal shift start",
        is_loose: true,
    },
    Language {
        names: &[
            "toml",
            "yaml",
            "yml",
            "ini",
            "conf",
            "cfg",
            "properties",
            "env",
            "nix",
        ],
        remarks: &["#", ";"],
        quotes: &["\"\"\"", "'''", "\"", "'"],
        words: "false no null off on true yes",
        ..SCRIPT
    },
    Language {
        names: &["sql", "sqlite", "postgres", "mysql"],
        remarks: &["--"],
        words: "add all alter and as asc begin between by case check column commit constraint \
                create cross default delete desc distinct drop else end exists foreign from full \
                group having if in index inner insert into is join key left like limit not null on \
                or order outer primary references right rollback select set table then transaction \
                trigger union unique update using values view when where with",
        is_loose: true,
        ..C_LIKE
    },
    Language {
        names: &["lua"],
        remarks: &["--"],
        comment: Some(("--[[", "]]")),
        words: "and break do else elseif end false for function goto if in local nil not or repeat \
                return then true until while",
        ..C_LIKE
    },
    Language {
        names: &["haskell", "hs", "elm"],
        remarks: &["--"],
        comment: Some(("{-", "-}")),
        quotes: &["\""],
        words: "case class data default deriving do else forall foreign if import in infix infixl \
                infixr instance let module newtype of then type where",
        is_loose: false,
    },
    Language {
        names: &["html", "xml", "svg", "vue", "svelte", "markdown", "md"],
        remarks: &[],
        comment: Some(("<!--", "-->")),
        quotes: &["\""],
        words: "",
        is_loose: false,
    },
];

/// Other names that people write next to a fence. There are no colours for most of them.
const OTHERS: &str = "ada ahk asciidoc asm autohotkey awk bibtex clj clojure cmake cobol \
                      coffeescript csv delphi diff erl erlang f# fortran fs fsharp gcode gdscript \
                      graphql hcl http jinja jl jq julia latex lisp log matlab mermaid nasm nginx \
                      nim objc objectivec ocaml octave pascal patch perl pl plain plaintext prolog \
                      proto protobuf r racket regex ron rst sass scheme sol solidity tcl terraform \
                      tex text tf tsv txt typst vb vba vbnet verilog vhdl vim wasm wat zig";

/// Whether this names a language, and is not the beginning of the code itself.
pub(super) fn is_language(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let mut known = LANGUAGES.iter().flat_map(|language| language.names);
    known.any(|known| *known == name) || OTHERS.split(' ').any(|known| known == name)
}

/// Cuts code into pieces that are written differently.
pub(super) fn highlight(code: &str, language: &str) -> Vec<Span> {
    let name = language.to_ascii_lowercase();
    if code.len() > LONGEST {
        return vec![piece(code, Shade::Plain)];
    }
    if matches!(name.as_str(), "diff" | "patch") {
        return changes(code);
    }
    let known = LANGUAGES
        .iter()
        .find(|language| language.names.contains(&name.as_str()));
    match known {
        Some(language) => language.read(code),
        None => vec![piece(code, Shade::Plain)],
    }
}

fn piece(text: &str, shade: Shade) -> Span {
    Span {
        text: text.to_owned(),
        shade,
        ..Span::default()
    }
}

/// Adds a piece, or makes the last one longer.
fn add(spans: &mut Vec<Span>, text: &str, shade: Shade) {
    match spans.last_mut() {
        Some(last) if last.shade == shade => last.text.push_str(text),
        _ if text.is_empty() => {}
        _ => spans.push(piece(text, shade)),
    }
}

/// What was added and removed between two versions.
fn changes(code: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    for line in code.split_inclusive('\n') {
        let shade = match line.as_bytes().first() {
            Some(b'+') => Shade::Added,
            Some(b'-') => Shade::Removed,
            Some(b'@') => Shade::Keyword,
            _ => Shade::Plain,
        };
        add(&mut spans, line, shade);
    }
    spans
}

impl Language {
    fn read(&self, code: &str) -> Vec<Span> {
        let mut spans = Vec::new();
        let mut at = 0;
        while at < code.len() {
            let rest = &code[at..];
            let (length, shade) = self
                .comment(rest)
                .map(|length| (length, Shade::Comment))
                .or_else(|| Some((self.quote(rest)?, Shade::Value)))
                .or_else(|| self.word(rest))
                .unwrap_or_else(|| {
                    let next = rest.chars().next().map_or(1, char::len_utf8);
                    (next, Shade::Plain)
                });
            add(&mut spans, &rest[..length], shade);
            at += length;
        }
        spans
    }

    fn comment(&self, rest: &str) -> Option<usize> {
        if let Some((open, close)) = self.comment
            && let Some(inside) = rest.strip_prefix(open)
        {
            let end = inside.find(close).map(|end| end + close.len());
            return Some(open.len() + end.unwrap_or(inside.len()));
        }
        let is_remark = self.remarks.iter().any(|remark| {
            rest.get(..remark.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(remark))
        });
        is_remark.then(|| rest.find('\n').unwrap_or(rest.len()))
    }

    fn quote(&self, rest: &str) -> Option<usize> {
        let quote = self.quotes.iter().find(|quote| rest.starts_with(**quote));
        let Some(quote) = quote else {
            // A single character. Otherwise it is the name of a lifetime.
            let inside = rest.strip_prefix('\'')?;
            let end = inside
                .char_indices()
                .skip(1)
                .take(8)
                .find(|(_, c)| *c == '\'')?;
            let is_short = end.0 <= 4 || inside.starts_with('\\');
            return is_short.then_some(end.0 + 2);
        };
        let is_long = quote.len() > 1 || *quote == "`";
        let mut at = quote.len();
        while at < rest.len() {
            let here = &rest[at..];
            if here.starts_with(*quote) {
                return Some(at + quote.len());
            }
            let mut signs = here.chars();
            let sign = signs.next()?;
            at += sign.len_utf8();
            if sign == '\\' {
                at += signs.next().map_or(0, char::len_utf8);
            } else if sign == '\n' && !is_long {
                // Something else begins with the same sign.
                return None;
            }
        }
        is_long.then_some(rest.len())
    }

    fn word(&self, rest: &str) -> Option<(usize, Shade)> {
        let first = rest.chars().next()?;
        if !(first.is_alphanumeric() || first == '_') {
            return None;
        }
        let is_number = first.is_ascii_digit();
        let is_part = |c: char| c.is_alphanumeric() || c == '_' || (is_number && c == '.');
        let mut length = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        if is_number {
            // `0..9` is two numbers.
            length = rest[..length].find("..").unwrap_or(length);
            return Some((length, Shade::Value));
        }
        let word = &rest[..length];
        let mut words = self.words.split_ascii_whitespace();
        let is_known = if self.is_loose {
            words.any(|known| known.eq_ignore_ascii_case(word))
        } else {
            words.any(|known| known == word)
        };
        let shade = if is_known {
            Shade::Keyword
        } else {
            Shade::Plain
        };
        Some((length, shade))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spells code out as `shade:text`, without what is plain.
    fn spell(language: &str, code: &str) -> Vec<String> {
        let spans = highlight(code, language);
        let whole: String = spans.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(whole, code, "nothing may be lost");
        let marks = spans.iter().filter(|span| span.shade != Shade::Plain);
        marks
            .map(|span| {
                let mark = match span.shade {
                    Shade::Plain => ' ',
                    Shade::Comment => 'c',
                    Shade::Keyword => 'k',
                    Shade::Value => 'v',
                    Shade::Added => '+',
                    Shade::Removed => '-',
                };
                format!("{mark}:{}", span.text)
            })
            .collect()
    }

    #[test]
    fn what_matters_stands_out() {
        assert_eq!(
            spell(
                "rust",
                "let x: &'a str = \"a \\\" b\"; // why\nfor c in 0..9 { 'x' }"
            ),
            [
                "k:let",
                "v:\"a \\\" b\"",
                "c:// why",
                "k:for",
                "k:in",
                "v:0",
                "v:9",
                "v:'x'"
            ]
        );
        assert_eq!(
            spell("py", "def f(x):\n    '''text\nmore'''\n    return x # done"),
            ["k:def", "v:'''text\nmore'''", "k:return", "c:# done"]
        );
        assert_eq!(
            spell("SQL", "select * from users -- all\nWHERE id = 7"),
            ["k:select", "k:from", "c:-- all", "k:WHERE", "v:7"]
        );
        assert_eq!(
            spell("json", "{\"a\": 1.5, \"b\": null}"),
            ["v:\"a\"", "v:1.5", "v:\"b\"", "k:null"]
        );
        assert_eq!(
            spell("diff", "@@ 1 @@\n-old\n+new\n same"),
            ["k:@@ 1 @@\n", "-:-old\n", "+:+new\n"]
        );
        assert_eq!(spell("html", "<b> <!-- a\nb --> it's"), ["c:<!-- a\nb -->"]);
    }

    #[test]
    fn unknown_languages_stay_plain() {
        assert_eq!(spell("", "let it be"), Vec::<String>::new());
        assert_eq!(spell("klingon", "\"nuqneH\""), Vec::<String>::new());
    }

    #[test]
    fn half_a_program_is_no_problem() {
        for language in LANGUAGES {
            for code in [
                "\"", "'", "/*", "'''", "\\", "`é", "0x", "9..", "#", "ß_1 'ü", "<!--", "",
            ] {
                spell(language.names[0], code);
            }
        }
    }
}
