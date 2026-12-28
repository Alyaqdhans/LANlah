//! The fonts everything is written with.
//!
//! They are part of the application, so that it looks the same everywhere. Only
//! scripts they do not cover come from the fonts of the system. Those are hundreds of
//! files, which take longer than everything else at the start when they were not read for a
//! while. So nobody touches them before the first letter that needs them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Once, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use emojis::{Emoji, EmojiVersion};
use iced::advanced::graphics::text::cosmic_text::fontdb::{Database, Source};
use iced::advanced::graphics::text::cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Fallback, Family, FontSystem, Metrics, PlatformFallback, Shaping,
    Style,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use unicode_script::Script;

use super::shaped::{with_fonts, with_raw_fonts};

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
/// How long a text without some of its letters is not shown at all, because they are about
/// to come. After that, it is better to read the rest.
const PATIENCE: Duration = Duration::from_millis(500);

/// Nobody has needed the fonts of the system so far.
const UNREAD: u8 = 0;
/// They are being read.
const COMING: u8 = 1;
/// That takes long.
const LATE: u8 = 2;
/// They are there, or there are none.
const THERE: u8 = 3;

/// How far the fonts of the system are.
static SYSTEM: AtomicU8 = AtomicU8::new(UNREAD);
/// Who hears about that.
static LISTENER: OnceLock<UnboundedSender<()>> = OnceLock::new();

/// Makes the fonts available. Call it before any text is shown.
pub(crate) fn install() {
    static ONCE: Once = Once::new();

    let work = |fonts: &mut FontSystem| {
        let nothing = FontSystem::new_with_locale_and_db(String::new(), Database::new());
        let (locale, mut known) = std::mem::replace(fonts, nothing).into_locale_and_db();
        for file in FILES {
            known.load_font_source(Source::Binary(Arc::new(file)));
        }
        let fallback = OwnFirst::new();
        *fonts = FontSystem::new_with_locale_and_db_and_fallback(locale, known, fallback);
    };
    ONCE.call_once(|| with_raw_fonts(work));
}

/// Hears whenever texts look different, because the fonts of the system are there or because
/// they take too long.
pub(crate) fn news() -> UnboundedReceiver<()> {
    let (tell, list) = unbounded_channel();
    drop(LISTENER.set(tell));
    list
}

/// Whether the fonts of the system are there as well. Everything that was shaped before has
/// to be shaped again.
pub(super) fn are_complete() -> bool {
    SYSTEM.load(Ordering::Acquire) == THERE
}

/// Whether a text has all of its letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Coverage {
    is_partial: bool,
}

impl Coverage {
    /// Looks through a text that was just shaped. If it needs the fonts of the system, they
    /// are read now.
    pub(super) fn of(buffer: &Buffer) -> Self {
        if are_complete() {
            return Self::default();
        }
        let mut glyphs = buffer.layout_runs().flat_map(|run| run.glyphs);
        let is_partial = glyphs.any(|glyph| glyph.glyph_id == 0 && glyph.w > 0.0);
        if is_partial {
            read();
        }
        Self { is_partial }
    }

    /// Whether the text can be shown, or whether its letters come in a moment.
    pub(super) fn is_enough(self) -> bool {
        !self.is_partial || SYSTEM.load(Ordering::Relaxed) >= LATE
    }
}

/// Reads the fonts of the system in the background, unless somebody has done that already.
fn read() {
    let first = SYSTEM.compare_exchange(UNREAD, COMING, Ordering::Relaxed, Ordering::Relaxed);
    if first.is_err() {
        return;
    }
    if let Err(error) = thread::Builder::new().name("fonts".to_owned()).spawn(add) {
        tracing::warn!(%error, "the fonts of the system cannot be read");
        tell(THERE);
    }
}

/// Adds the fonts of the system to ours, and says when that takes too long.
fn add() {
    let (send, receive) = mpsc::channel();
    let read = move || {
        let begin = Instant::now();
        let mut system = Database::new();
        system.load_system_fonts_now();
        let (faces, took) = (system.len(), begin.elapsed());
        tracing::info!(faces, ?took, "read the fonts of the system");
        // The other side waits for nothing else.
        let _ = send.send(system);
    };
    let reader = thread::Builder::new().name("font files".to_owned());
    if let Err(error) = reader.spawn(read) {
        tracing::warn!(%error, "the fonts of the system cannot be read");
    }
    let system = match receive.recv_timeout(PATIENCE) {
        Err(RecvTimeoutError::Timeout) => {
            tell(LATE);
            receive.recv().ok()
        }
        system => system.ok(),
    };
    if let Some(system) = system {
        with_fonts(|fonts| {
            let known = fonts.db_mut();
            for face in system.faces() {
                known.push_face_info(face.clone());
            }
        });
    }
    tell(THERE);
}

/// Says how far the fonts of the system are now.
fn tell(state: u8) {
    SYSTEM.store(state, Ordering::Release);
    if let Some(listener) = LISTENER.get() {
        // Nobody looks at texts any more.
        let _ = listener.send(());
    }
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

    /// How a text of these letters is covered.
    fn coverage(text: &str) -> Coverage {
        let buffer = with_fonts(|fonts| {
            let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 20.0));
            let attrs = Attrs::new().family(Family::Name(SANS));
            buffer.set_text(fonts, text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts, false);
            buffer
        });
        Coverage::of(&buffer)
    }

    #[test]
    fn fonts_of_the_system_are_read_for_letters_that_are_missing() {
        install();
        let ours = coverage("Hello Мария, أهلًا يا سالم 👋🏽 → 12 %\u{2060}\u{200d}\n\tnew");
        assert!(!ours.is_partial);
        // Nobody else has needed them so far, unless another test was faster.
        let ours = with_fonts(|fonts| fonts.db().len());
        let chinese = "你好";
        let begin = Instant::now();
        if coverage(chinese).is_partial {
            while !are_complete() {
                assert!(begin.elapsed() < Duration::from_secs(60), "nothing comes");
                thread::sleep(Duration::from_millis(5));
            }
        }
        // Once everything is there, nothing is worth waiting for.
        assert!(coverage(chinese).is_enough());
        let everything = with_fonts(|fonts| fonts.db().len());
        println!("{ours} of our own, {everything} together");
        assert!(everything >= ours);
        if cfg!(windows) {
            let fonts = drawn_with(SANS, chinese);
            assert!(fonts.iter().all(Option::is_some), "{fonts:?}");
        }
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
