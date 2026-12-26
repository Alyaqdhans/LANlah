//! The fonts everything is written with.
//!
//! They are part of the application, so that it looks the same everywhere. Only
//! scripts they do not cover come from the fonts of the system.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use emojis::{Emoji, EmojiVersion};
use iced::advanced::graphics::text::cosmic_text::fontdb::{Database, Source};
use iced::advanced::graphics::text::cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Fallback, Family, FontSystem, Metrics, PlatformFallback, Shaping,
    Style,
};
use unicode_script::Script;

use super::shaped::with_fonts;

const FILES: [&[u8]; 13] = [
    include_bytes!("../../../../assets/fonts/LANlahSans-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-Medium.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-SemiBold.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-Bold.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-Italic.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-BoldItalic.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahDisplay-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahDisplay-Medium.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahDisplay-SemiBold.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahMono.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahEmblem.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahEmoji.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahIcons.ttf"),
];
/// The family for everything that is read.
const SANS: &str = "LANlah Sans";
/// The family with all emoji.
pub(super) const EMOJI: &str = "LANlah Emoji";
/// The family with emoji in the colour of the text.
pub(super) const EMBLEM: &str = "LANlah Emblem";
/// The newest emoji that are in there.
const NEWEST: EmojiVersion = EmojiVersion::new(17, 0);

/// Makes the fonts available. Call it before any text is shown.
pub(crate) fn install() {
    with_fonts(|fonts| {
        let nothing = FontSystem::new_with_locale_and_db(String::new(), Database::new());
        let (locale, mut known) = std::mem::replace(fonts, nothing).into_locale_and_db();
        for file in FILES {
            known.load_font_source(Source::Binary(Arc::new(file)));
        }
        let fallback = OwnFirst::new();
        *fonts = FontSystem::new_with_locale_and_db_and_fallback(locale, known, fallback);
    });
}

/// Whether everything in a text has italic letters of its own. The other scripts have none,
/// and get slanted instead.
fn has_italic(text: &str) -> bool {
    text.chars().all(|c| {
        matches!(c, '\u{20}'..='\u{24f}' | '\u{370}'..='\u{52f}' | '\u{1e00}'..='\u{1eff}'
            | '\u{2010}'..='\u{2026}')
    })
}

/// Leans the letters of a word to the side. `has_own` says whether the font they are
/// written with comes with an italic.
pub(super) fn slanted<'a>(attrs: Attrs<'a>, word: &str, has_own: bool) -> Attrs<'a> {
    if has_own && has_italic(word) {
        attrs.style(Style::Italic)
    } else {
        attrs.cache_key_flags(CacheKeyFlags::FAKE_ITALIC)
    }
}

/// Whether an emoji is in our font and therefore looks the same everywhere.
pub(crate) fn draws(emoji: &Emoji) -> bool {
    emoji.emoji_version() <= NEWEST
}

/// Whether an emoji can be drawn in the colour of the text. The newest ones only
/// exist in colour.
pub(crate) fn has_emblem(emoji: &str) -> bool {
    thread_local! {
        static KNOWN: RefCell<HashMap<String, bool>> = RefCell::default();
    }
    if let Some(known) = KNOWN.with_borrow(|known| known.get(emoji).copied()) {
        return known;
    }
    let is_there = with_fonts(|fonts| {
        let mut buffer = Buffer::new(fonts, Metrics::new(16.0, 20.0));
        let attributes = Attrs::new().family(Family::Name(EMBLEM));
        buffer.set_text(fonts, emoji, &attributes, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let mut glyphs = buffer
            .layout_runs()
            .flat_map(|run| run.glyphs)
            .filter(|glyph| glyph.w > 0.0);
        let first = glyphs.next();
        let family = first.and_then(|glyph| {
            let face = fonts.db().face(glyph.font_id)?;
            Some(glyph.glyph_id != 0 && face.families.iter().any(|(name, _)| name == EMBLEM))
        });
        family == Some(true) && glyphs.next().is_none()
    });
    KNOWN.with_borrow_mut(|known| known.insert(emoji.to_owned(), is_there));
    is_there
}

/// Where to look for what a font does not have. Without this, emoji would come
/// from the system, which draws them differently and may lack the newer ones, and
/// so would names in scripts that the font for names does not know.
struct OwnFirst(Vec<&'static str>);

impl OwnFirst {
    fn new() -> Self {
        let others = PlatformFallback.common_fallback();
        Self([SANS, EMOJI].iter().chain(others).copied().collect())
    }
}

impl Fallback for OwnFirst {
    fn common_fallback(&self) -> &[&'static str] {
        &self.0
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }

    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fonts a text is drawn with, one entry per visible glyph. Glyphs that
    /// exist nowhere are `None`.
    fn drawn_with(family: &str, text: &str) -> Vec<Option<String>> {
        let attrs = Attrs::new().family(Family::Name(family));
        let faces = faces(&attrs, text).into_iter();
        faces.map(|face| face.map(|(name, _)| name)).collect()
    }

    /// The same with the style of the letters.
    fn faces(attrs: &Attrs<'_>, text: &str) -> Vec<Option<(String, Style)>> {
        with_fonts(|fonts| {
            let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 20.0));
            buffer.set_text(fonts, text, attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            let runs = buffer.layout_runs();
            let glyphs = runs
                .flat_map(|run| run.glyphs)
                .filter(|glyph| glyph.w > 0.0);
            glyphs
                .map(|glyph| {
                    let face = fonts
                        .db()
                        .face(glyph.font_id)
                        .filter(|_| glyph.glyph_id != 0)?;
                    let name = face.families.first().map(|(name, _)| name.clone());
                    name.map(|name| (name, face.style))
                })
                .collect()
        })
    }

    #[test]
    fn italic_letters_are_complete() {
        install();
        let attrs = Attrs::new().family(Family::Name(SANS));
        let own = |style| Some((SANS.to_owned(), style));
        let letters = (' '..'\u{2100}').filter(|c| has_italic(&c.to_string()));
        for letter in letters.map(String::from) {
            if faces(&attrs, &letter) == [own(Style::Normal)] {
                let italic = faces(&attrs.clone().style(Style::Italic), &letter);
                assert_eq!(italic, [own(Style::Italic)], "{letter:?}");
            }
        }
        assert!(has_italic("naïve, Мария") && !has_italic("قهوة") && !has_italic("ok 👍"));
    }

    #[test]
    fn every_emoji_is_one_picture() {
        install();
        for emoji in emojis::iter().filter(|emoji| draws(emoji)) {
            let tones = emoji.skin_tones().into_iter().flatten().map(Emoji::as_str);
            for text in std::iter::once(emoji.as_str()).chain(tones) {
                let alone = drawn_with(EMOJI, text);
                assert_eq!(alone, [Some(EMOJI.to_owned())], "{text} ({})", emoji.name());
                let in_text = drawn_with("LANlah Sans", text);
                assert_eq!(in_text.len(), 1, "{text} ({}) falls apart", emoji.name());
            }
        }
    }

    #[test]
    fn emblems_are_one_picture_in_the_colour_of_the_text() {
        install();
        let missing: Vec<_> = emojis::iter()
            .filter(|emoji| draws(emoji) && !has_emblem(emoji.as_str()))
            .map(Emoji::as_str)
            .collect();
        for emoji in &missing {
            assert_eq!(drawn_with(EMOJI, emoji).len(), 1, "{emoji}");
        }
        // Only what is newer than the font.
        assert!(
            missing.len() < 40,
            "{} are missing: {missing:?}",
            missing.len()
        );
        assert!(has_emblem("🎮") && has_emblem("👨‍👩‍👧") && has_emblem("🇴🇲"));
    }

    #[test]
    fn names_in_other_scripts_use_our_own_font() {
        install();
        let mut fonts = drawn_with("LANlah Display", "Мария سالم Ali");
        fonts.dedup();
        let names: Vec<_> = fonts.iter().flatten().map(String::as_str).collect();
        assert_eq!(names, ["LANlah Sans", "LANlah Display"]);
    }

    #[test]
    fn emoji_do_not_disturb_the_text_around_them() {
        install();
        let mut fonts = drawn_with("LANlah Sans", "سلام 👋🏽 hello");
        fonts.dedup();
        let names: Vec<_> = fonts.iter().flatten().collect();
        assert_eq!(names, ["LANlah Sans", EMOJI, "LANlah Sans"]);
    }
}
