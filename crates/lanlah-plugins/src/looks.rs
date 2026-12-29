//! What a plugin can bring without any code: colours, fonts, sounds and languages.
//!
//! All of them are only files, and all of them are checked before anybody sees a button to add
//! them. So whoever makes one hears of a mistake at once, and not those who use it.

use std::collections::{BTreeMap, HashMap};

use lanlah_engine::{Recording, Sound};
use serde::Deserialize;

use crate::manifest::{Fonts, Manifest};

type Files = BTreeMap<String, Vec<u8>>;

/// The longest text of a language, in characters. The longest one of ours has a third of that.
const MAX_TEXT: usize = 1_000;
/// Most texts of a language.
const MAX_TEXTS: usize = 5_000;
/// The forms that a language can have for amounts, as Unicode calls them.
pub const FORMS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// A colour such as `#1f1c16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Rgb(pub [u8; 3]);

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        let number = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let [_, r, g, b] = number
            .ok_or_else(|| format!("`{text}` is no colour such as #1f1c16"))?
            .to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

/// The colours for a time of day. LANlah works out what is missing, and changes whatever could
/// not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    /// What everything is written on.
    pub sheet: Rgb,
    /// Text and icons.
    pub ink: Rgb,
    /// The line, and whatever hangs on it.
    pub line: Rgb,
    /// Menus and dialogs, which lie on the sheet.
    pub raised: Option<Rgb>,
    /// Text and icons that stand back.
    pub muted: Option<Rgb>,
    /// Something worked.
    pub good: Option<Rgb>,
    /// Something failed, or destroys something.
    pub bad: Option<Rgb>,
}

/// Colours by day and by night.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colours {
    /// By day.
    pub light: Palette,
    /// By night.
    pub dark: Palette,
}

/// Which way a language is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// From left to right.
    Ltr,
    /// From right to left.
    Rtl,
}

/// The words of a language. Whatever is missing stays English.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tongue {
    /// How everybody else calls it, such as `fr` or `pt-BR`.
    pub code: String,
    /// Which way it is written, if that is not clear from `code`.
    pub direction: Option<Direction>,
    /// What stands between two names.
    pub comma: Option<String>,
    /// What stands between two sentences.
    pub semicolon: Option<String>,
    /// All twelve, or none.
    #[serde(default)]
    pub months: Vec<String>,
    /// All seven beginning with Monday, or none.
    #[serde(default)]
    pub weekdays: Vec<String>,
    /// The first and the second half of a day, or nothing.
    #[serde(default)]
    pub halves: Vec<String>,
    /// A day of this year, with `{weekday}`, `{day}` and `{month}`.
    pub day: Option<String>,
    /// A day of another year, with `{day}`, `{month}` and `{year}`.
    pub date: Option<String>,
    /// The same with numbers only.
    pub short: Option<String>,
    /// Every text by its name.
    #[serde(default)]
    pub phrases: BTreeMap<String, String>,
    /// Everything that is counted by its name, and its forms.
    #[serde(default)]
    pub counted: BTreeMap<String, BTreeMap<String, String>>,
}

/// Whether a text can be shown. Characters that change the order of others could make it say
/// something else.
fn is_text(text: &str) -> bool {
    let is_odd = |c: char| {
        c.is_control() && c != '\n'
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    text.chars().nth(MAX_TEXT).is_none() && !text.chars().any(is_odd)
}

fn parse<T: for<'de> Deserialize<'de>>(content: &[u8]) -> Result<T, String> {
    let text = std::str::from_utf8(content).map_err(|_not_text| "this is not text".to_owned())?;
    toml::from_str(text).map_err(|error| error.to_string())
}

impl Colours {
    /// Reads a file with colours.
    ///
    /// # Errors
    ///
    /// Says in English what is wrong.
    pub fn read(content: &[u8]) -> Result<Self, String> {
        parse(content)
    }
}

impl Tongue {
    /// A language in which nobody has said anything yet.
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            direction: None,
            comma: None,
            semicolon: None,
            months: Vec::new(),
            weekdays: Vec::new(),
            halves: Vec::new(),
            day: None,
            date: None,
            short: None,
            phrases: BTreeMap::new(),
            counted: BTreeMap::new(),
        }
    }

    /// Reads a file with a language.
    ///
    /// # Errors
    ///
    /// Says in English what is wrong.
    pub fn read(content: &[u8]) -> Result<Self, String> {
        let tongue: Self = parse(content)?;
        let is_code = |code: &str| {
            let mut parts = code.split('-');
            let first = parts.next().unwrap_or_default();
            (2..=3).contains(&first.len())
                && first.bytes().all(|byte| byte.is_ascii_lowercase())
                && parts.all(|part| {
                    (2..=8).contains(&part.len())
                        && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
                })
                && code.len() <= 35
        };
        if !is_code(&tongue.code) {
            return Err("code: such as `fr` or `pt-BR`".to_owned());
        }
        for (name, list, count) in [
            ("months", &tongue.months, 12),
            ("weekdays", &tongue.weekdays, 7),
            ("halves", &tongue.halves, 2),
        ] {
            if !list.is_empty() && list.len() != count {
                return Err(format!("{name}: {count} of them, or none"));
            }
        }
        let single = [
            &tongue.comma,
            &tongue.semicolon,
            &tongue.day,
            &tongue.date,
            &tongue.short,
        ];
        let single = single.into_iter().flatten();
        let lists = [&tongue.months, &tongue.weekdays, &tongue.halves];
        let forms = tongue.counted.values().flat_map(BTreeMap::values);
        let all = single
            .chain(lists.into_iter().flatten())
            .chain(tongue.phrases.values())
            .chain(forms);
        for (number, text) in all.enumerate() {
            if number >= MAX_TEXTS {
                return Err(format!("at most {MAX_TEXTS} texts"));
            }
            if !is_text(text) {
                return Err(format!(
                    "`{text}` is too long, or has characters that nobody sees"
                ));
            }
        }
        for (name, forms) in &tongue.counted {
            if let Some(odd) = forms.keys().find(|form| !FORMS.contains(&form.as_str())) {
                return Err(format!("counted.{name}: `{odd}` is none of {FORMS:?}"));
            }
            if !forms.contains_key("other") {
                return Err(format!("counted.{name}: `other` is missing"));
            }
        }
        Ok(tongue)
    }
}

/// All sounds in a folder of a plugin, such as `sounds/wood` with a `join.wav` in it.
///
/// # Errors
///
/// Says in English what is wrong.
pub fn sounds(files: &Files, folder: &str) -> Result<HashMap<Sound, Recording>, String> {
    let within = format!("{}/", folder.trim_end_matches('/'));
    let mut sounds = HashMap::new();
    for (path, content) in files.range(within.clone()..) {
        let Some(name) = path.strip_prefix(&within) else {
            break;
        };
        let known = name.strip_suffix(".wav").and_then(|name| {
            let mut all = Sound::ALL.into_iter();
            all.find(|(_, known)| *known == name)
        });
        let Some((sound, _)) = known else {
            let names = Sound::ALL.map(|(_, name)| format!("{name}.wav"));
            return Err(format!(
                "{path}: it can only be one of {}",
                names.join(", ")
            ));
        };
        let recording = Recording::read(content).map_err(|error| format!("{path}: {error}"))?;
        sounds.insert(sound, recording);
    }
    if sounds.is_empty() {
        return Err(format!("there is nothing in {folder}"));
    }
    Ok(sounds)
}

/// Whether this looks like a font. Only whoever draws with it finds out whether it is a good one.
fn is_font(content: &[u8]) -> bool {
    matches!(
        content.first_chunk(),
        Some(b"\0\x01\0\0" | b"OTTO" | b"true")
    )
}

/// Looks at everything that a plugin wants to bring.
pub(crate) fn check(manifest: &Manifest, files: &Files) -> Result<(), String> {
    let find = |path: &str, folder: &str| {
        if !path.starts_with(folder) {
            return Err(format!("{path}: this belongs into the folder {folder}"));
        }
        files.get(path).ok_or_else(|| format!("there is no {path}"))
    };
    let within = |path: &str| {
        let path = path.to_owned();
        move |why: String| format!("{path}: {why}")
    };
    for look in &manifest.colours {
        Colours::read(find(&look.file, "looks/")?).map_err(within(&look.file))?;
    }
    for look in &manifest.language {
        Tongue::read(find(&look.file, "languages/")?).map_err(within(&look.file))?;
    }
    for look in &manifest.sounds {
        if !look.file.starts_with("sounds/") {
            return Err(format!(
                "{}: this belongs into the folder sounds/",
                look.file
            ));
        }
        sounds(files, &look.file)?;
    }
    for font in &manifest.fonts {
        let mut paths = font.files().peekable();
        if paths.peek().is_none() {
            return Err(format!("fonts.{}: there is no file in it", font.name));
        }
        for path in paths {
            if !is_font(find(path, "fonts/")?) {
                return Err(format!("{path}: only fonts as .ttf or .otf"));
            }
        }
    }
    Ok(())
}

impl Fonts {
    /// The paths of all of its files.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        let all = [&self.text, &self.display, &self.code];
        all.into_iter().flatten().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAND: &str = "
[light]
sheet = '#f2ecdf'
ink = '#1c1a16'
line = '#2b46c4'

[dark]
sheet = '#1f1c16'
ink = '#efe9db'
line = '#93a8ff'
muted = '#B0A890'
";

    #[test]
    fn colours_are_read() {
        let sand = Colours::read(SAND.as_bytes()).unwrap();
        assert_eq!(sand.light.sheet, Rgb([0xf2, 0xec, 0xdf]));
        assert_eq!(sand.light.muted, None);
        assert_eq!(sand.dark.muted, Some(Rgb([0xb0, 0xa8, 0x90])));
        for (from, to, why) in [
            ("'#f2ecdf'", "'sand'", "no colour"),
            ("'#f2ecdf'", "'#f2ecd'", "no colour"),
            ("'#f2ecdf'", "'#f2ecd\u{660}'", "no colour"),
            ("[dark]", "[night]", "night"),
            ("ink = '#1c1a16'\n", "", "ink"),
            ("muted", "faint", "faint"),
        ] {
            let error = Colours::read(SAND.replacen(from, to, 1).as_bytes()).unwrap_err();
            assert!(error.contains(why), "{why}: {error}");
        }
    }

    const FRENCH: &str = "
code = 'fr'
months = ['janvier', 'février', 'mars', 'avril', 'mai', 'juin', 'juillet', 'août', 'septembre',
    'octobre', 'novembre', 'décembre']
day = '{weekday} {day} {month}'

[phrases]
Today = 'Aujourd’hui'

[counted]
Members = { one = '{} membre', other = '{} membres' }
";

    #[test]
    fn languages_are_read() {
        let french = Tongue::read(FRENCH.as_bytes()).unwrap();
        assert_eq!(french.phrases["Today"], "Aujourd’hui");
        assert_eq!(french.counted["Members"]["one"], "{} membre");
        assert_eq!((french.weekdays.len(), french.direction), (0, None));
        for (from, to, why) in [
            ("'fr'", "'French'", "code"),
            ("'fr'", "''", "code"),
            ("'fr'", "'fr_FR'", "code"),
            ("'janvier', ", "", "months: 12"),
            (
                "Aujourd’hui",
                "Aujourd’hui\u{202e}",
                "characters that nobody sees",
            ),
            ("one =", "single =", "counted.Members"),
            ("other =", "many =", "`other` is missing"),
        ] {
            let error = Tongue::read(FRENCH.replacen(from, to, 1).as_bytes()).unwrap_err();
            assert!(error.contains(why), "{why}: {error}");
        }
        let long = "x".repeat(MAX_TEXT + 1);
        let long = FRENCH.replace("Aujourd’hui", &long);
        Tongue::read(long.as_bytes()).unwrap_err();
    }
}
