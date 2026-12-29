//! The fonts everything is written with.
//!
//! They are part of the application, so that it looks the same everywhere. Only
//! scripts they do not cover come from the fonts of the system. Those are hundreds of
//! files, which take longer than everything else at the start when they were not read for a
//! while. So nobody touches them before the first letter that needs them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, Once, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use emojis::{Emoji, EmojiVersion};
use iced::advanced::graphics::text::cosmic_text::fontdb::{Database, FaceInfo, ID, Source};
use iced::advanced::graphics::text::cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Fallback, Family, FontSystem, Metrics, PlatformFallback, Shaping,
    Style, SwashCache,
};
use lanlah_shield::shielded;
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
/// What ours are called while others take their place. They still know letters that those lack.
const OWN: &str = " Own";
const OWN_SANS: &str = "LANlah Sans Own";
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
/// Goes up whenever texts have to be shaped again, because there are other fonts now.
static EDITION: AtomicU32 = AtomicU32::new(0);
/// Fonts that take the place of ours.
static WORN: Mutex<Vec<ID>> = Mutex::new(Vec::new());
/// Whether the font for everything that is read comes with italic letters.
static HAS_ITALIC: AtomicBool = AtomicBool::new(true);
/// Who hears about that.
static LISTENER: OnceLock<UnboundedSender<Lettering>> = OnceLock::new();

/// Makes the fonts available. Call it before any text is shown.
pub(crate) fn install() {
    static ONCE: Once = Once::new();

    ONCE.call_once(|| with_raw_fonts(add_ours));
}

/// Adds our own fonts to those that are there.
fn add_ours(fonts: &mut FontSystem) {
    let nothing = FontSystem::new_with_locale_and_db(String::new(), Database::new());
    let (locale, mut known) = std::mem::replace(fonts, nothing).into_locale_and_db();
    for file in FILES {
        known.load_font_source(Source::Binary(Arc::new(file)));
    }
    let fallback = OwnFirst::new();
    *fonts = FontSystem::new_with_locale_and_db_and_fallback(locale, known, fallback);
}

/// Something about fonts that the window has to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Lettering {
    /// Texts look different, because the fonts of the system are there or take too long, or
    /// because the user has chosen others.
    Changed,
    /// The fonts that the user has chosen cannot be used, and this is why.
    Refused(String),
}

/// Hears of everything about fonts.
pub(crate) fn news() -> UnboundedReceiver<Lettering> {
    let (tell, list) = unbounded_channel();
    drop(LISTENER.set(tell));
    list
}

/// Whether the fonts of the system are there as well.
pub(super) fn are_complete() -> bool {
    SYSTEM.load(Ordering::Acquire) == THERE
}

/// Which fonts there are. Everything that was shaped with others has to be shaped again.
pub(super) fn edition() -> u32 {
    EDITION.load(Ordering::Acquire)
}

/// What a font of somebody else is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// Everything that is read.
    Text,
    /// Names and titles.
    Display,
    /// Code.
    Code,
}

impl Role {
    const ALL: [Self; 3] = [Self::Text, Self::Display, Self::Code];

    /// The family that everything is written with that asks for it.
    const fn family(self) -> &'static str {
        match self {
            Self::Text => SANS,
            Self::Display => "LANlah Display",
            Self::Code => "LANlah Mono",
        }
    }
}

/// Fonts of somebody else, and what they are for.
pub(crate) type Wardrobe = Vec<(Role, Arc<Vec<u8>>)>;

/// Everything in a file, as if it were ours.
fn faces(role: Role, file: &Arc<Vec<u8>>) -> Vec<FaceInfo> {
    let mut found = Database::new();
    let file = Arc::<Vec<u8>>::clone(file);
    found.load_font_source(Source::Binary(file));
    let faces = found.faces().cloned().map(|mut face| {
        for (name, _) in &mut face.families {
            role.family().clone_into(name);
        }
        face
    });
    faces.collect()
}

/// Gives a family another name.
fn rename(known: &mut Database, from: &str, to: &str) {
    let is_it = |face: &&FaceInfo| face.families.iter().any(|(name, _)| name == from);
    let found: Vec<_> = known.faces().filter(is_it).cloned().collect();
    for mut face in found {
        known.remove_face(face.id);
        for (name, _) in &mut face.families {
            to.clone_into(name);
        }
        known.push_face_info(face);
    }
}

/// Takes everything back that was `worn`, and puts these on instead. Returns whether there are
/// italic letters for everything that is read.
fn swap(known: &mut Database, worn: &mut Vec<ID>, wardrobe: &Wardrobe) -> bool {
    for face in worn.drain(..) {
        known.remove_face(face);
    }
    for family in Role::ALL.map(Role::family) {
        rename(known, &format!("{family}{OWN}"), family);
    }
    let mut has_italic = true;
    for role in Role::ALL {
        let files = wardrobe.iter().filter(|(for_what, _)| *for_what == role);
        let found: Vec<_> = files.flat_map(|(role, file)| faces(*role, file)).collect();
        if found.is_empty() {
            continue;
        }
        if role == Role::Text {
            has_italic = found.iter().any(|face| face.style != Style::Normal);
        }
        rename(known, role.family(), &format!("{}{OWN}", role.family()));
        worn.extend(found.into_iter().map(|face| known.push_face_info(face)));
    }
    has_italic
}

/// Writes everything with these fonts from now on, and whatever they do not have with ours.
/// Without any, everything is written with ours again.
pub(crate) fn wear(wardrobe: &Wardrobe) {
    let mut worn = WORN.lock().unwrap_or_else(PoisonError::into_inner);
    let has_italic = with_fonts(|fonts| swap(fonts.db_mut(), &mut worn, wardrobe));
    HAS_ITALIC.store(has_italic, Ordering::Relaxed);
    EDITION.fetch_add(1, Ordering::Release);
    say(Lettering::Changed);
}

/// Tries fonts on in the background, and wears them after that. The last ones win.
pub(crate) fn change(wardrobe: Wardrobe) {
    static WISH: AtomicU32 = AtomicU32::new(0);

    let wish = WISH.fetch_add(1, Ordering::Relaxed) + 1;
    let work = move || {
        let result = if wardrobe.is_empty() {
            Ok(())
        } else {
            try_on(&wardrobe)
        };
        if WISH.load(Ordering::Relaxed) != wish {
            return;
        }
        match result {
            Ok(()) => wear(&wardrobe),
            Err(why) => say(Lettering::Refused(why)),
        }
    };
    if let Err(error) = thread::Builder::new().name("fonts".to_owned()).spawn(work) {
        tracing::warn!(%error, "nobody can try these fonts on");
    }
}

/// Finds out whether letters can be drawn with fonts of somebody else, in a place of their own.
/// Whatever goes wrong with them does so here, and not in the window. This takes a moment.
pub(crate) fn try_on(wardrobe: &Wardrobe) -> Result<(), String> {
    /// Letters of the scripts that LANlah and most of its languages are written in.
    const LETTERS: [std::ops::RangeInclusive<char>; 5] = [
        '\u{21}'..='\u{7e}',
        '\u{a1}'..='\u{17f}',
        '\u{391}'..='\u{45f}',
        '\u{620}'..='\u{6d3}',
        '\u{1ea0}'..='\u{1ef9}',
    ];

    let look = || {
        let mut known = Database::new();
        let mut families = Vec::new();
        for (role, file) in wardrobe {
            let found = faces(*role, file);
            if found.is_empty() {
                return Err("this font cannot be read".to_owned());
            }
            families.push(role.family());
            for face in found {
                known.push_face_info(face);
            }
        }
        let mut fonts = FontSystem::new_with_locale_and_db("en".to_owned(), known);
        let mut brush = SwashCache::new();
        let mut drawn = 0;
        for family in families {
            for letters in LETTERS {
                // In words, because letters change next to each other.
                let letters: Vec<char> = letters.collect();
                let text: Vec<String> = letters.chunks(5).map(String::from_iter).collect();
                let attrs = Attrs::new().family(Family::Name(family));
                let mut buffer = Buffer::new(&mut fonts, Metrics::new(24.0, 32.0));
                buffer.set_text(&mut fonts, &text.join(" "), &attrs, Shaping::Advanced, None);
                buffer.shape_until_scroll(&mut fonts, false);
                let runs = buffer.layout_runs();
                let glyphs: Vec<_> = runs.flat_map(|run| run.glyphs.to_vec()).collect();
                for glyph in glyphs {
                    let key = glyph.physical((0.0, 0.0), 1.0).cache_key;
                    let picture = brush.get_image_uncached(&mut fonts, key);
                    let is_seen = picture.is_some_and(|picture| !picture.data.is_empty());
                    drawn += usize::from(is_seen && glyph.glyph_id != 0);
                }
            }
        }
        if drawn < 26 {
            return Err("there are hardly any letters in this font".to_owned());
        }
        Ok(())
    };
    shielded(look).unwrap_or_else(|| Err("this font is damaged".to_owned()))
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
    EDITION.fetch_add(1, Ordering::Release);
    say(Lettering::Changed);
}

fn say(news: Lettering) {
    if let Some(listener) = LISTENER.get() {
        // Nobody looks at texts any more.
        let _ = listener.send(news);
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
    if has_own && HAS_ITALIC.load(Ordering::Relaxed) && has_italic(word) {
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
        let own = [SANS, OWN_SANS, EMOJI];
        Self(own.iter().chain(others).copied().collect())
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
        let found = with_fonts(|fonts| faces_in(fonts, attrs, text)).into_iter();
        let about = |face: FaceInfo| Some((face.families.first()?.0.clone(), face.style));
        found.map(|face| face.and_then(about)).collect()
    }

    /// Everything about the fonts of these letters.
    fn faces_in(fonts: &mut FontSystem, attrs: &Attrs<'_>, text: &str) -> Vec<Option<FaceInfo>> {
        let mut buffer = Buffer::new(fonts, Metrics::new(14.0, 20.0));
        buffer.set_text(fonts, text, attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(fonts, false);
        let runs = buffer.layout_runs();
        let glyphs = runs.flat_map(|run| run.glyphs);
        let glyphs = glyphs.filter(|glyph| glyph.w > 0.0);
        glyphs
            .map(|glyph| {
                let face = fonts.db().face(glyph.font_id);
                face.filter(|_| glyph.glyph_id != 0).cloned()
            })
            .collect()
    }

    /// One of our own files, as if somebody else had sent it.
    fn sent(place: usize) -> Arc<Vec<u8>> {
        Arc::new(FILES[place].to_vec())
    }

    #[test]
    fn others_take_the_place_of_ours_and_give_it_back() {
        let nothing = Database::new();
        let mut fonts = FontSystem::new_with_locale_and_db("en".to_owned(), nothing);
        add_ours(&mut fonts);
        let ours = fonts.db().len();
        // What a face is really called, whatever it pretends to be.
        let mut real = |family: &str, text: &str| {
            let attrs = Attrs::new().family(Family::Name(family));
            let faces = faces_in(&mut fonts, &attrs, text).into_iter();
            let mut names: Vec<_> = faces.map(|face| face.unwrap().post_script_name).collect();
            names.dedup();
            names
        };
        let before = [real(SANS, "abc"), real(SANS, "سلام"), real(SANS, "👋")];
        let mono = real("LANlah Mono", "abc");
        let display = real("LANlah Display", "Ali");
        assert_ne!(before[0], mono);

        // Everything that is read is written like code now, and names as before.
        let mut worn = Vec::new();
        let wardrobe = vec![(Role::Text, sent(9))];
        assert!(!swap(fonts.db_mut(), &mut worn, &wardrobe));
        assert_eq!(worn.len(), 1);
        let mut real = |family: &str, text: &str| {
            let attrs = Attrs::new().family(Family::Name(family));
            let faces = faces_in(&mut fonts, &attrs, text).into_iter();
            let mut names: Vec<_> = faces.map(|face| face.unwrap().post_script_name).collect();
            names.dedup();
            names
        };
        assert_eq!(real(SANS, "abc"), mono);
        assert_eq!(real(SANS, "👋"), before[2]);
        assert_eq!(real("LANlah Display", "Ali"), display);
        // Letters that it does not have are still ours.
        assert_eq!(real(SANS, "سلام"), before[1]);

        // Something else after that, and then ours again.
        let wardrobe = vec![(Role::Display, sent(0)), (Role::Text, sent(4))];
        assert!(swap(fonts.db_mut(), &mut worn, &wardrobe));
        assert!(swap(fonts.db_mut(), &mut worn, &Vec::new()));
        assert_eq!((worn.len(), fonts.db().len()), (0, ours));
        let attrs = Attrs::new().family(Family::Name(SANS));
        let after = faces_in(&mut fonts, &attrs, "abc").remove(0).unwrap();
        assert_eq!([after.post_script_name], *before[0]);
    }

    #[test]
    fn fonts_are_tried_on_first() {
        try_on(&vec![(Role::Text, sent(0)), (Role::Display, sent(6))]).unwrap();
        for (file, why) in [
            (Vec::new(), "cannot be read"),
            (
                b"\0\x01\0\0 and nothing behind it".to_vec(),
                "cannot be read",
            ),
            // Only pictures.
            (FILES[12].to_vec(), "hardly any letters"),
        ] {
            let error = try_on(&vec![(Role::Text, Arc::new(file))]).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
        // Damaged in many places. It may work or not, but nothing else happens.
        for place in (200..FILES[7].len()).step_by(FILES[7].len() / 24) {
            let mut file = FILES[7].to_vec();
            file[place..]
                .iter_mut()
                .step_by(97)
                .for_each(|byte| *byte ^= 0x5a);
            drop(try_on(&vec![(Role::Text, Arc::new(file))]));
        }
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
