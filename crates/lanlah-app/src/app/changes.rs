//! What is new in every version of LANlah.
//!
//! LANlah brings along what `CHANGELOG.md` says, in both languages, so nobody needs the internet
//! to read it. Only what is new in a newer version has to be fetched.

use jiff::civil::Date;

use crate::releases::Version;
use crate::ui::i18n::Lang;
use crate::ui::markup::{self, Block};

const ENGLISH: &str = include_str!("../../../../CHANGELOG.md");
const ARABIC: &str = include_str!("../../../../CHANGELOG.ar.md");

/// What is new in one version.
#[derive(Clone, Debug)]
pub(crate) struct Release {
    pub(crate) version: Version,
    /// What it is about, in a few words.
    pub(crate) title: String,
    /// When it came out.
    pub(crate) day: Option<Date>,
    pub(crate) blocks: Vec<Block>,
}

/// Everything that this version knows, the newest one first.
pub(super) fn known(lang: Lang) -> Vec<Release> {
    read(match lang {
        Lang::Ar => ARABIC,
        Lang::En | Lang::Other(_) => ENGLISH,
    })
}

/// Reads a text in which every version begins like `## 1.1.0 · Videos in the chat (2027-01-02)`.
/// Everything before 1.1.0 finds the number only if that is the first word. What is not finished yet
/// has none, and nobody has to know about it.
pub(super) fn read(text: &str) -> Vec<Release> {
    let parts = text.split("\n## ").skip(1);
    let releases = parts.filter_map(|part| {
        let (head, text) = part.split_once('\n')?;
        let (version, about) = head.split_once(' ').unwrap_or((head, ""));
        let (title, day) = about.rsplit_once('(').unwrap_or((about, ""));
        let mut blocks = markup::parse(text.trim());
        for block in &mut blocks {
            // What stands above a few lines is smaller than what stands above all of them.
            if let Block::Heading(level, _) = block {
                *level = 4;
            }
        }
        Some(Release {
            version: Version::parse(version.trim())?,
            title: title.trim_matches([' ', '·']).to_owned(),
            day: day.trim().trim_end_matches(')').parse().ok(),
            blocks,
        })
    });
    releases.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_say_the_same() {
        let (english, arabic) = (known(Lang::En), known(Lang::Ar));
        assert!(english.len() >= 11);
        let outline = |releases: &[Release]| -> Vec<_> {
            let outline = releases.iter().map(|release| {
                let entries = release.blocks.iter().map(|block| match block {
                    Block::List(list) => list.items.len(),
                    _ => 0,
                });
                (
                    release.version,
                    release.day,
                    entries.sum::<usize>(),
                    release.blocks.len(),
                )
            });
            outline.collect()
        };
        assert_eq!(outline(&english), outline(&arabic));
        // The newest one is on top, and everybody knows when it came out.
        assert!(english.is_sorted_by(|one, next| one.version > next.version));
        assert!(english.is_sorted_by(|one, next| one.day >= next.day));
        assert!(english.iter().all(|release| release.day.is_some()));
        // Everybody sees at once what each of them is about.
        let all = english.iter().chain(&arabic);
        assert!(
            all.clone()
                .all(|one| (5..60).contains(&one.title.chars().count()))
        );
        assert!(
            all.clone()
                .all(|one| matches!(one.blocks[0], Block::Heading(..)))
        );
    }

    #[test]
    fn nobody_releases_a_version_without_saying_what_is_new() {
        let own = Version::own();
        for (lang, text) in [(Lang::En, ENGLISH), (Lang::Ar, ARABIC)] {
            let is_said = known(lang).first().map(|release| release.version) == own;
            assert!(is_said || text.contains("\n## Unreleased\n"));
        }
    }

    #[test]
    fn older_versions_can_still_read_it() {
        // They want to know what is new in this one, and only know the first word as its number.
        for text in [ENGLISH, ARABIC] {
            let parts = text.split("\n## ").skip(1);
            let words: Vec<_> = parts.filter_map(|part| part.split_once(' ')).collect();
            assert!(words.len() > 15);
            for (number, _) in words {
                assert!(Version::parse(number).is_some(), "{number}");
            }
        }
    }

    #[test]
    fn only_versions_with_a_number_count() {
        let text = "# Changes\n\nAll of them.\n\n## Unreleased\n\n- Soon\n\n## 1.2.0 · More (and better) (2027-02-03)\n\nMore.\n\n- a\n- b\n\n## 1.1.0\n\n- c\n\n## 1.0.3 (2027-01-01)\n\n- d\n";
        let releases = read(text);
        let versions: Vec<_> = releases.iter().map(|one| one.version.to_string()).collect();
        assert_eq!(versions, ["1.2.0", "1.1.0", "1.0.3"]);
        let titles: Vec<_> = releases.iter().map(|one| one.title.as_str()).collect();
        assert_eq!(titles, ["More (and better)", "", ""]);
        assert_eq!(
            releases[0].day.map(|day| day.to_string()).as_deref(),
            Some("2027-02-03")
        );
        assert_eq!(releases[0].blocks.len(), 2);
        assert_eq!(releases[1].day, None);
        assert!(releases[2].day.is_some());
        assert!(read("nothing").is_empty());
    }
}
