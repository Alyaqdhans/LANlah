//! Writes out short words before they are sent.

use lanlah_plugin::*;

/// Those that everybody has at first.
const USUAL: [(&str, &str); 3] = [
    (":shrug:", "¯\\_(ツ)_/¯"),
    (":flip:", "(╯°□°)╯︵ ┻━┻"),
    (":back:", "┬─┬ノ( º _ ºノ)"),
];
/// Most of them, and longest text, in characters.
const MOST: usize = 100;
const LONGEST: usize = 1000;

#[derive(Default)]
struct Shortcuts {
    words: Vec<(String, String)>,
    /// What the user is about to add.
    short: String,
    long: String,
}

/// Writes out every short word that stands by itself. Code stays as it is.
fn write_out(text: &str, words: &[(String, String)]) -> String {
    let mut is_code = false;
    let mut result = String::new();
    for (number, line) in text.split('\n').enumerate() {
        if number > 0 {
            result.push('\n');
        }
        let is_fence = line.trim_start().starts_with("```");
        is_code ^= is_fence;
        if is_code || is_fence || line.contains('`') {
            result.push_str(line);
            continue;
        }
        for (number, word) in line.split(' ').enumerate() {
            if number > 0 {
                result.push(' ');
            }
            let known = words.iter().find(|(short, _)| short == word);
            result.push_str(known.map_or(word, |(_, long)| long));
        }
    }
    result
}

impl Shortcuts {
    fn save(&self) {
        let lines = self.words.iter();
        let lines = lines.map(|(short, long)| format!("{short}\t{}", long.replace('\n', "\u{b}")));
        let text = lines.collect::<Vec<_>>().join("\n");
        complain(keep::set("words", text.as_bytes()));
    }
}

impl Plugin for Shortcuts {
    fn start() -> Result<Self, String> {
        let kept = keep::get("words").map_err(|fault| fault.explain())?;
        let words = match kept.and_then(|kept| String::from_utf8(kept).ok()) {
            Some(text) => {
                let lines = text.lines().filter_map(|line| line.split_once('\t'));
                let words = lines.map(|(a, b)| (a.to_owned(), b.replace('\u{b}', "\n")));
                words.collect()
            }
            None => USUAL.map(|(a, b)| (a.to_owned(), b.to_owned())).into(),
        };
        Ok(Self {
            words,
            ..Self::default()
        })
    }

    fn before_sending(&mut self, draft: &Draft) -> Verdict {
        let text = write_out(&draft.text, &self.words);
        if text == draft.text {
            Verdict::Pass
        } else {
            Verdict::Change(text)
        }
    }

    fn act(&mut self, deed: Deed) {
        match deed.name.as_str() {
            "short" => self.short = deed.value().to_owned(),
            "long" => self.long = deed.value().to_owned(),
            "add" => {
                let is_word = |text: &str| !text.is_empty() && !text.contains(char::is_whitespace);
                let is_fine = is_word(&self.short) && !self.long.is_empty();
                if !is_fine || self.words.len() >= MOST || self.long.chars().count() > LONGEST {
                    let text = say(&[
                        (
                            "en",
                            "An abbreviation can't have spaces, and it needs a text",
                        ),
                        ("ar", "الاختصار بلا مسافات، ويحتاج إلى نص"),
                    ]);
                    return window::say(text, window::Tone::Bad);
                }
                let (short, long) = (
                    std::mem::take(&mut self.short),
                    std::mem::take(&mut self.long),
                );
                self.words.retain(|(known, _)| *known != short);
                self.words.push((short, long));
                self.save();
            }
            name => {
                if let Some(number) = name.strip_prefix("remove-") {
                    let number: usize = number.parse().unwrap_or(usize::MAX);
                    if number < self.words.len() {
                        self.words.remove(number);
                        self.save();
                    }
                }
            }
        }
    }

    fn draw(&mut self, _: &str) -> Drawing {
        let remove = say(&[("en", "Remove"), ("ar", "إزالة")]);
        let short = say(&[("en", "Abbreviation"), ("ar", "الاختصار")]);
        let long = say(&[("en", "Full text"), ("ar", "النص الكامل")]);
        let add = say(&[("en", "Add"), ("ar", "إضافة")]);
        Drawing::new()
            .each(
                self.words.iter().enumerate(),
                |drawing, (number, (short, long))| {
                    let long = long.replace('\n', " ");
                    drawing.row(|row| {
                        row.text(short)
                            .quiet(long)
                            .button(format!("remove-{number}"), remove)
                    })
                },
            )
            .row(|row| {
                row.field("short", short, &*self.short)
                    .field("long", long, &*self.long)
            })
            .button("add", add)
    }
}

export!(Shortcuts);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_words_are_written_out() {
        let words = [("omw".to_owned(), "on my way".to_owned())];
        let written = |text| write_out(text, &words);
        assert_eq!(written("omw  now, omw"), "on my way  now, on my way");
        assert_eq!(written("omwx xomw"), "omwx xomw");
        assert_eq!(written("omw\nomw"), "on my way\non my way");
        assert_eq!(written("`omw` omw"), "`omw` omw");
        assert_eq!(written("```\nomw\n```\nomw"), "```\nomw\n```\non my way");
    }
}
