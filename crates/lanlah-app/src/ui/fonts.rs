//! The fonts everything is written with.
//!
//! They are part of the application, so that it looks the same everywhere. Only
//! scripts they do not cover come from the fonts of the system.

use std::sync::Arc;

use emojis::{Emoji, EmojiVersion};
use iced::advanced::graphics::text::cosmic_text::fontdb::{Database, Source};
use iced::advanced::graphics::text::cosmic_text::{Fallback, FontSystem, PlatformFallback};
use unicode_script::Script;

use super::shaped::with_fonts;

const FILES: [&[u8]; 7] = [
    include_bytes!("../../../../assets/fonts/LANlahSans-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-Medium.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-SemiBold.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahSans-Bold.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahMono.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahEmoji.ttf"),
    include_bytes!("../../../../assets/fonts/LANlahIcons.ttf"),
];
/// The family with all emoji.
pub(super) const EMOJI: &str = "LANlah Emoji";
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
        let fallback = OwnEmojiFirst::new();
        *fonts = FontSystem::new_with_locale_and_db_and_fallback(locale, known, fallback);
    });
}

/// Whether an emoji is in our font and therefore looks the same everywhere.
pub(crate) fn draws(emoji: &Emoji) -> bool {
    emoji.emoji_version() <= NEWEST
}

/// Where to look for what our fonts do not have. Without this, emoji would come
/// from the system, which draws them differently and may lack the newer ones.
struct OwnEmojiFirst(Vec<&'static str>);

impl OwnEmojiFirst {
    fn new() -> Self {
        let others = PlatformFallback.common_fallback();
        Self([EMOJI].iter().chain(others).copied().collect())
    }
}

impl Fallback for OwnEmojiFirst {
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
    use iced::advanced::graphics::text::cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};

    use super::*;

    /// The fonts a text is drawn with, one entry per visible glyph. Glyphs that
    /// exist nowhere are `None`.
    fn drawn_with(family: &str, text: &str) -> Vec<Option<String>> {
        with_fonts(|fonts| {
            let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 20.0));
            let attrs = Attrs::new().family(Family::Name(family));
            buffer.set_text(fonts, text, &attrs, Shaping::Advanced, None);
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
                    face.families.first().map(|(name, _)| name.clone())
                })
                .collect()
        })
    }

    #[test]
    fn every_emoji_is_one_picture() {
        install();
        for emoji in emojis::iter().filter(|emoji| draws(emoji)) {
            let tones = emoji
                .skin_tones()
                .into_iter()
                .flatten()
                .map(|tone| tone.as_str());
            for text in std::iter::once(emoji.as_str()).chain(tones) {
                let alone = drawn_with(EMOJI, text);
                assert_eq!(alone, [Some(EMOJI.to_owned())], "{text} ({})", emoji.name());
                let in_text = drawn_with("LANlah Sans", text);
                assert_eq!(in_text.len(), 1, "{text} ({}) falls apart", emoji.name());
            }
        }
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
