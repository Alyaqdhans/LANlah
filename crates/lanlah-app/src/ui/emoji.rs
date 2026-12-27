//! Finding emoji by what people call them.
//!
//! Every emoji has a name and a few other words in both languages, and all of them count
//! whatever language the interface is in: who writes in Arabic still knows "lol".

use std::collections::HashMap;
use std::sync::LazyLock;

use emojis::Emoji;
use lanlah_engine::fold;

use super::fonts;

/// Made by `assets/emoji/build.py`.
const WORDS: &str = include_str!("../../../../assets/emoji/words.txt");
/// More than this nobody looks through.
const MOST: usize = 160;

/// A word without the article, which Arabic writes together with it.
fn bare(word: &str) -> &str {
    word.strip_prefix("ال").unwrap_or(word)
}

/// What an emoji is called, written the same way as what somebody looks for.
struct Names {
    /// Its name in every language.
    names: Vec<String>,
    /// Everything it is called, including the words of its names.
    words: Vec<String>,
}

impl Names {
    fn new<'a>(languages: impl Iterator<Item = &'a str>) -> Self {
        let mut names = Vec::new();
        let mut words = Vec::new();
        for language in languages {
            for (place, name) in language.split('|').enumerate() {
                let name = fold(name);
                words.extend(name.split([' ', '_', '-']).map(str::to_owned));
                if place == 0 && !name.is_empty() {
                    names.push(name);
                }
            }
        }
        words.retain(|word| !word.is_empty());
        words.sort_unstable();
        words.dedup();
        Self { names, words }
    }

    /// How well it fits to all words of a search. Zero is best.
    fn rank(&self, query: &str, words: &[&str]) -> Option<u8> {
        if self.names.iter().any(|name| bare(name) == bare(query)) {
            return Some(0);
        }
        let rank = |word: &&str| {
            let word = bare(word);
            let ranks = self.words.iter().filter_map(|known| {
                let known = bare(known);
                match known.find(word) {
                    Some(0) if known.len() == word.len() => Some(1),
                    Some(0) => Some(2),
                    Some(_) => Some(3),
                    None => None,
                }
            });
            ranks.min()
        };
        let ranks: Option<Vec<u8>> = words.iter().map(rank).collect();
        ranks?.into_iter().max()
    }
}

/// Every emoji that looks the same everywhere, in the usual order.
static KNOWN: LazyLock<Vec<(&'static Emoji, Names)>> = LazyLock::new(|| {
    let lines = WORDS.lines().filter_map(|line| line.split_once('\t'));
    let words: HashMap<&str, &str> = lines.collect();
    let emojis = emojis::iter().filter(|emoji| fonts::draws(emoji));
    let known = emojis.map(|emoji| {
        // The style is only written where somebody could expect another one.
        let bare = emoji.as_str().replace('\u{fe0f}', "");
        let languages = words.get(bare.as_str()).copied().unwrap_or_default();
        let own = std::iter::once(emoji.name()).chain(emoji.shortcodes());
        (emoji, Names::new(languages.split('\t').chain(own)))
    });
    known.collect()
});

/// Everything that a search finds, the best first.
pub(crate) fn find(query: &str) -> Vec<&'static Emoji> {
    if let Some(emoji) = emojis::get(query.trim()) {
        return vec![emoji];
    }
    let query = fold(query.trim());
    let words: Vec<&str> = query.split([' ', '_']).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let ranked = KNOWN.iter().filter_map(|(emoji, names)| {
        let rank = names.rank(&query, &words)?;
        Some((rank, *emoji))
    });
    let mut ranked: Vec<_> = ranked.collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked
        .into_iter()
        .map(|(_, emoji)| emoji)
        .take(MOST)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str, count: usize) -> Vec<&'static str> {
        find(query).iter().take(count).map(|e| e.as_str()).collect()
    }

    #[test]
    fn they_are_found_in_both_languages() {
        for (query, expected) in [
            ("thumbs up", "👍"),
            ("+1", "👍"),
            ("قلب أحمر", "❤️"),
            ("قلب احمر", "❤️"),
            ("coffee", "☕"),
            ("قهوة", "☕"),
            ("قهوه", "☕"),
            ("عمان", "🇴🇲"),
            ("Oman", "🇴🇲"),
            ("نخلة", "🌴"),
            ("هلال", "🌙"),
            ("lol", "😂"),
            ("هههه", "😂"),
            ("سماعة هاتف", "📞"),
        ] {
            let found = find(query);
            let place = found.iter().position(|emoji| emoji.as_str() == expected);
            assert!(place.is_some_and(|place| place < 8), "{query}: {place:?}");
        }
    }

    #[test]
    fn the_best_comes_first() {
        assert_eq!(first("red heart", 1), ["❤️"]);
        assert_eq!(first("camel", 1), ["🐪"]);
        assert_eq!(first("حريق", 1), ["🔥"]);
        // With or without the article.
        assert_eq!(first("الشمس", 3), first("شمس", 3));
    }

    #[test]
    fn nothing_is_found_by_accident() {
        assert_eq!(first("😂", 9), ["😂"]);
        assert_eq!(find("no such emoji").len(), 0);
        assert_eq!(find("  ").len(), 0);
        assert!(find("a").len() <= MOST);
    }

    #[test]
    fn everything_has_an_arabic_name() {
        let nameless: Vec<_> = KNOWN
            .iter()
            .filter(|(_, names)| {
                let is_arabic = |name: &String| name.chars().any(|c| ('ء'..='ي').contains(&c));
                !names.names.iter().any(is_arabic)
            })
            .map(|(emoji, _)| emoji.as_str())
            .collect();
        assert!(nameless.len() < 20, "{nameless:?}");
    }
}
