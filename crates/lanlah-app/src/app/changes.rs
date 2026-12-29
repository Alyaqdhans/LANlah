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

/// Reads a text in which every version has a title like `## 0.8.0 (2026-12-29)`. What is not
/// finished yet has no number, and nobody has to know about it.
pub(super) fn read(text: &str) -> Vec<Release> {
    let parts = text.split("\n## ").skip(1);
    let releases = parts.filter_map(|part| {
        let (title, text) = part.split_once('\n')?;
        let (version, day) = title.split_once(' ').unwrap_or((title, ""));
        Some(Release {
            version: Version::parse(version.trim())?,
            day: day.trim().trim_matches(['(', ')']).parse().ok(),
            blocks: markup::parse(text.trim()),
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
    fn only_versions_with_a_number_count() {
        let text = "# Changes\n\nAll of them.\n\n## Unreleased\n\n- Soon\n\n## 1.2.0 (2027-02-03)\n\nMore.\n\n- a\n- b\n\n## 1.1.0\n\n- c\n";
        let releases = read(text);
        let versions: Vec<_> = releases.iter().map(|one| one.version.to_string()).collect();
        assert_eq!(versions, ["1.2.0", "1.1.0"]);
        assert_eq!(
            releases[0].day.map(|day| day.to_string()).as_deref(),
            Some("2027-02-03")
        );
        assert_eq!(releases[0].blocks.len(), 2);
        assert_eq!(releases[1].day, None);
        assert!(read("nothing").is_empty());
    }
}
