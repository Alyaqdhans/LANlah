//! Languages that come from plugins.
//!
//! LANlah itself speaks English and Arabic. Everybody else can translate it with a single file,
//! see [`template`]. Whatever is missing in there, or does not fit any more, stays English.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write};
use std::sync::{PoisonError, RwLock};

use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};
use lanlah_plugins::looks::{Direction, FORMS, Tongue};

use super::i18n::{self, Counted, Lang, Phrase};

/// Languages that are written from right to left, if nobody says which letters they use.
const FROM_THE_RIGHT: [&str; 18] = [
    "ar", "azb", "bal", "ckb", "dv", "fa", "glk", "he", "ks", "mzn", "nqo", "pnb", "ps", "sd",
    "syr", "ug", "ur", "yi",
];
/// Letters that are.
const LETTERS_FROM_THE_RIGHT: [&str; 8] = [
    "Adlm", "Arab", "Hebr", "Mand", "Nkoo", "Rohg", "Syrc", "Thaa",
];
/// What a phrase can have in it that is only known later.
const PLACES: [&str; 3] = ["{a}", "{b}", "{c}"];

/// The last language that a plugin has brought.
static LATEST: RwLock<Option<&'static Translation>> = RwLock::new(None);

/// A language that a plugin brings.
///
/// It stays in memory for ever, like the words of LANlah itself, because everything hands them on
/// without asking where they come from. That is a tenth of a megabyte for every language that
/// somebody tries.
#[derive(Debug)]
pub(crate) struct Translation {
    pub(super) code: String,
    pub(super) is_rtl: bool,
    pub(super) comma: String,
    pub(super) semicolon: String,
    /// Nothing, or all of them.
    pub(super) months: Vec<String>,
    pub(super) weekdays: Vec<String>,
    pub(super) halves: Vec<String>,
    dates: [String; 3],
    /// In the order of [`Phrase::ALL`].
    phrases: Vec<String>,
    /// In the order of [`Counted::ALL`], and those in the order of [`FORMS`].
    counted: Vec<Option<[Option<String>; FORMS.len()]>>,
}

/// What a language lacks.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Gaps {
    /// Texts that stay English.
    pub(crate) missing: Vec<String>,
    /// Texts that stay English, because what belongs into them has another name there.
    pub(crate) odd: Vec<String>,
    /// Texts that LANlah does not have, or not any more.
    pub(crate) unknown: Vec<String>,
}

/// Whether a language is written from right to left.
fn is_rtl(code: &str) -> bool {
    let mut parts = code.split('-');
    let language = parts.next().unwrap_or_default();
    let letters =
        parts.find(|part| part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()));
    match letters {
        Some(letters) => {
            let mut known = LETTERS_FROM_THE_RIGHT.iter();
            known.any(|known| known.eq_ignore_ascii_case(letters))
        }
        None => FROM_THE_RIGHT.contains(&language),
    }
}

fn rules(code: &str) -> Option<PluralRules> {
    let locale: Locale = code.parse().ok()?;
    PluralRules::try_new_cardinal(locale.into()).ok()
}

const fn form(category: PluralCategory) -> usize {
    match category {
        PluralCategory::Zero => 0,
        PluralCategory::One => 1,
        PluralCategory::Two => 2,
        PluralCategory::Few => 3,
        PluralCategory::Many => 4,
        PluralCategory::Other => 5,
    }
}

impl Translation {
    /// Gets a language ready, and says what it lacks.
    pub(crate) fn new(tongue: &Tongue) -> (Self, Gaps) {
        let mut gaps = Gaps::default();
        let mut phrases = tongue.phrases.clone();
        let mut phrase = |phrase: Phrase| {
            let name = format!("{phrase:?}");
            let english = phrase.get(Lang::En);
            let found = phrases.remove(&name).filter(|text| !text.trim().is_empty());
            let Some(found) = found else {
                gaps.missing.push(name);
                return english.to_owned();
            };
            let fits = |place: &str| english.contains(place) == found.contains(place);
            if PLACES.into_iter().all(fits) {
                found
            } else {
                gaps.odd.push(name);
                english.to_owned()
            }
        };
        let texts = Phrase::ALL.iter().map(|(one, _)| phrase(*one)).collect();
        gaps.unknown.extend(phrases.into_keys());
        let mut counted = tongue.counted.clone();
        let forms = |what: &Counted| {
            let name = format!("{what:?}");
            let mut found = counted.remove(&name).unwrap_or_default();
            found.retain(|_, text| !text.trim().is_empty());
            if found.is_empty() {
                gaps.missing.push(name);
                return None;
            }
            let forms = FORMS.map(|form| found.remove(form));
            // Nothing says how many there are if even the usual form does not.
            let is_fine = forms.last().is_some_and(|other| {
                let other = other.as_ref();
                other.is_some_and(|other| other.contains("{}"))
            });
            if !is_fine {
                gaps.odd.push(name);
            }
            is_fine.then_some(forms)
        };
        let counts = Counted::ALL.iter().map(forms).collect();
        gaps.unknown.extend(counted.into_keys());

        let comma = tongue.comma.clone().unwrap_or_else(|| ",".to_owned());
        let text = |text: &Option<String>, usual: &str| {
            let text = text.clone().filter(|text| !text.trim().is_empty());
            text.unwrap_or_else(|| usual.to_owned())
        };
        let translation = Self {
            is_rtl: match tongue.direction {
                Some(direction) => direction == Direction::Rtl,
                None => is_rtl(&tongue.code),
            },
            code: tongue.code.clone(),
            semicolon: text(&tongue.semicolon, ";"),
            months: tongue.months.clone(),
            weekdays: tongue.weekdays.clone(),
            halves: tongue.halves.clone(),
            dates: [
                text(
                    &tongue.day,
                    &format!("{{weekday}}{comma} {{day}} {{month}}"),
                ),
                text(&tongue.date, "{day} {month} {year}"),
                text(&tongue.short, "{day}/{month}/{year}"),
            ],
            comma,
            phrases: texts,
            counted: counts,
        };
        (translation, gaps)
    }

    /// Lets the interface speak it.
    pub(crate) fn speak(self) -> Lang {
        let lasting = Box::leak(Box::new(self));
        *LATEST.write().unwrap_or_else(PoisonError::into_inner) = Some(lasting);
        Lang::Other(lasting)
    }

    pub(super) fn phrase(&'static self, phrase: Phrase) -> &'static str {
        &self.phrases[phrase as usize]
    }

    /// The form for so many. Nothing if there is none for what is counted.
    pub(super) fn counted(&'static self, what: Counted, n: usize) -> Option<&'static str> {
        let forms = self.counted[what as usize].as_ref()?;
        // Asking for the rules only looks them up in a table, and they cannot be shared.
        let place = rules(&self.code).map_or(5, |rules| form(rules.category_for(n)));
        forms[place].as_deref().or(forms[5].as_deref())
    }

    pub(super) fn dates(&'static self) -> [&'static str; 3] {
        self.dates.each_ref().map(String::as_str)
    }
}

impl Lang {
    /// The language with this code, as long as it is one that somebody uses here.
    pub(crate) fn known(code: &str) -> Self {
        let latest = *LATEST.read().unwrap_or_else(PoisonError::into_inner);
        match (code, latest) {
            ("ar", _) => Self::Ar,
            (_, Some(other)) if other.code == code => Self::Other(other),
            _ => Self::En,
        }
    }
}

/// A file for a language with everything in it that LANlah says, ready to be translated.
/// Whatever `known` has already stays there.
pub(crate) fn template(known: &Tongue) -> String {
    let mut file = String::new();
    let written = write_habits(&mut file, known)
        .and_then(|()| write_phrases(&mut file, known))
        .and_then(|()| write_counted(&mut file, known));
    debug_assert!(written.is_ok(), "there is always room in memory");
    file
}

/// A text as it is written in these files.
fn quoted(text: &str) -> String {
    toml::Value::from(text).to_string()
}

/// Everything that is not a text by itself.
fn write_habits(file: &mut String, known: &Tongue) -> fmt::Result {
    let single = |own: &Option<String>, usual: &str| quoted(own.as_deref().unwrap_or(usual));
    let several = |own: &[String], usual: &[&str]| {
        if own.is_empty() {
            toml::Value::from(usual.to_vec()).to_string()
        } else {
            toml::Value::from(own.to_vec()).to_string()
        }
    };
    let direction = match known.direction {
        None => "",
        Some(Direction::Ltr) => "direction = \"ltr\"\n",
        Some(Direction::Rtl) => "direction = \"rtl\"\n",
    };
    let usual = i18n::dates(Lang::En);
    write!(
        file,
        "\
# A language for LANlah {}.
# Above every text there is the English one. Whatever is empty stays English.
# {{a}}, {{b}} and {{c}} stand for names and numbers, and have to stay.

code = {}
{direction}\
# Between two names, and between two sentences.
comma = {}
semicolon = {}
months = {}
weekdays = {}
# The first and the second half of a day.
halves = {}
# A day of this year, one of another year, and one with numbers only.
day = {}
date = {}
short = {}
",
        env!("CARGO_PKG_VERSION"),
        quoted(&known.code),
        single(&known.comma, ","),
        single(&known.semicolon, ";"),
        several(&known.months, &i18n::MONTHS.0),
        several(&known.weekdays, &i18n::WEEKDAYS.0),
        several(&known.halves, &["AM", "PM"]),
        single(&known.day, usual[0]),
        single(&known.date, usual[1]),
        single(&known.short, usual[2]),
    )
}

fn write_phrases(file: &mut String, known: &Tongue) -> fmt::Result {
    writeln!(file, "\n[phrases]")?;
    for (phrase, about) in Phrase::ALL {
        if !about.is_empty() {
            writeln!(file, "\n## {}", about.trim())?;
        }
        for line in phrase.get(Lang::En).lines() {
            writeln!(file, "# {line}")?;
        }
        let name = format!("{phrase:?}");
        let own = known.phrases.get(&name).map_or("", String::as_str);
        writeln!(file, "{name} = {}", quoted(own))?;
    }
    Ok(())
}

fn write_counted(file: &mut String, known: &Tongue) -> fmt::Result {
    writeln!(file, "\n# Everything that is counted. {{}} is the number.")?;
    // Whoever translates should not have to know what these words mean.
    let mut examples = BTreeMap::<usize, Vec<String>>::new();
    let rules = rules(&known.code);
    for n in 0..=200_usize {
        let place = rules.as_ref().map(|rules| form(rules.category_for(n)));
        let examples = examples
            .entry(place.unwrap_or(FORMS.len() - 1))
            .or_default();
        if examples.len() < 8 {
            examples.push(n.to_string());
        }
    }
    // Some are only for numbers that nobody looks at here, such as a million.
    let all = rules.iter().flat_map(PluralRules::categories).map(form);
    let all: BTreeSet<usize> = all.chain(examples.keys().copied()).collect();
    for (place, examples) in examples {
        writeln!(file, "# {}: {}", FORMS[place], examples.join(", "))?;
    }
    for what in Counted::ALL {
        let name = format!("{what:?}");
        let own = known.counted.get(&name);
        writeln!(file, "\n# {}\n[counted.{name}]", what.english().join(" / "))?;
        for form in all.iter().map(|&place| FORMS[place]) {
            let own = own.and_then(|own| own.get(form)).map_or("", String::as_str);
            writeln!(file, "{form} = {}", quoted(own))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use lanlah_engine::settings::Clock;

    use std::sync::{Mutex, MutexGuard};

    use super::*;

    fn read(text: &str) -> Tongue {
        Tongue::read(text.as_bytes()).unwrap()
    }

    /// Everybody speaks the language that was learned last, so only one test at a time does.
    fn alone() -> MutexGuard<'static, ()> {
        static SPEAKING: Mutex<()> = Mutex::new(());
        SPEAKING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A language in which everything stands between brackets.
    fn brackets(code: &str) -> Tongue {
        let mut tongue = read(&template(&Tongue::new(code)));
        for (phrase, _) in Phrase::ALL {
            let text = format!("[{}]", phrase.get(Lang::En));
            tongue.phrases.insert(format!("{phrase:?}"), text);
        }
        for what in Counted::ALL {
            for (form, text) in tongue.counted.get_mut(&format!("{what:?}")).unwrap() {
                *text = format!("{form} {{}}");
            }
        }
        tongue
    }

    #[test]
    fn everything_can_be_translated() {
        let _alone = alone();
        let empty = read(&template(&Tongue::new("fr")));
        assert_eq!(empty.phrases.len(), Phrase::ALL.len());
        let (english, gaps) = Translation::new(&empty);
        assert_eq!(gaps.missing.len(), Phrase::ALL.len() + Counted::ALL.len());
        assert_eq!(gaps.odd.len(), 0);
        let english = english.speak();
        assert_eq!(Phrase::Today.get(english), "Today");
        assert_eq!(Counted::Members.say(english, 1), "1 member");

        let (all, gaps) = Translation::new(&brackets("fr"));
        assert_eq!(gaps, Gaps::default());
        let all = all.speak();
        for (phrase, _) in Phrase::ALL {
            let expected = format!("[{}]", phrase.get(Lang::En));
            assert_eq!(phrase.get(all), expected);
        }
        assert_eq!((all.code(), all.is_rtl()), ("fr", false));
        assert!(all == Lang::known("fr") && all != english && all != Lang::En);
        assert_eq!(Lang::known("de"), Lang::En);
    }

    #[test]
    fn a_file_can_be_completed() {
        let mut known = read(&template(&Tongue::new("pl")));
        known
            .phrases
            .insert("Today".to_owned(), "Dzisiaj \"x\"\\".to_owned());
        known.phrases.remove("Tomorrow");
        known.phrases.insert("Gone".to_owned(), "x".to_owned());
        known.months[0] = "stycznia".to_owned();
        let forms = known.counted.get_mut("Members").unwrap();
        assert_eq!(
            forms.keys().collect::<Vec<_>>(),
            ["few", "many", "one", "other"]
        );
        forms.insert("few".to_owned(), "{} osoby".to_owned());
        let file = template(&known);
        assert!(
            file.contains("# few: 2, 3, 4, 22, 23"),
            "{}",
            &file[file.len() - 3000..]
        );
        let completed = read(&file);
        assert_eq!(completed.phrases["Today"], "Dzisiaj \"x\"\\");
        assert_eq!(completed.phrases["Tomorrow"], "");
        assert!(!completed.phrases.contains_key("Gone"));
        assert_eq!(completed.months[0], "stycznia");
        assert_eq!(completed.counted["Members"]["few"], "{} osoby");
        assert_eq!(template(&completed), file);
    }

    #[test]
    fn what_does_not_fit_stays_english() {
        let _alone = alone();
        let mut tongue = brackets("ur");
        // The name of somebody would be missing in the first one, and nobody knows a {d}.
        let added = Phrase::Added.get(Lang::En).replace("{a}", "");
        tongue.phrases.insert("Added".to_owned(), added);
        tongue.phrases.insert("Gone".to_owned(), "x".to_owned());
        tongue.phrases.insert("Today".to_owned(), " ".to_owned());
        let members = tongue.counted.get_mut("Members").unwrap();
        members.insert("other".to_owned(), "many".to_owned());
        let (urdu, gaps) = Translation::new(&tongue);
        assert_eq!(gaps.odd, ["Added", "Members"]);
        assert_eq!(gaps.unknown, ["Gone"]);
        assert_eq!(gaps.missing, ["Today"]);
        let urdu = urdu.speak();
        assert!(urdu.is_rtl());
        assert_eq!(Phrase::Added.get(urdu), Phrase::Added.get(Lang::En));
        assert_eq!(Counted::Members.say(urdu, 7), "7 members");
    }

    #[test]
    fn every_language_counts_in_its_own_way() {
        let _alone = alone();
        for (code, expected) in [
            ("ru", ["many", "one", "few", "many", "many", "one", "few"]),
            ("ar", ["zero", "one", "two", "many", "many", "many", "many"]),
            ("ja", ["other"; 7]),
            (
                "fr",
                ["one", "one", "other", "other", "other", "other", "other"],
            ),
            // Nobody knows it.
            ("qq", ["other"; 7]),
        ] {
            let lang = Translation::new(&brackets(code)).0.speak();
            let said = [0, 1, 2, 11, 12, 21, 22].map(|n| Counted::Members.say(lang, n));
            let forms = said.each_ref().map(|said| said.split(' ').next().unwrap());
            assert_eq!(forms, expected, "{code}");
        }
    }

    #[test]
    fn directions_are_known() {
        for (code, expected) in [
            ("fa", true),
            ("fr", false),
            ("ur-PK", true),
            ("az-Arab-IR", true),
            ("ku-Latn", false),
            ("pa-Arab", true),
        ] {
            assert_eq!(is_rtl(code), expected, "{code}");
        }
        let mut tongue = brackets("fr");
        tongue.direction = Some(Direction::Rtl);
        assert!(Translation::new(&tongue).0.is_rtl);
    }

    #[test]
    fn dates_look_like_they_do_there() {
        let _alone = alone();
        let mut tongue = brackets("en-US");
        tongue.day = Some("{weekday}, {month} {day}".to_owned());
        tongue.date = Some("{month} {day}, {year}".to_owned());
        tongue.short = Some("{month}/{day}/{year}".to_owned());
        tongue.halves = vec!["a.m.".to_owned(), "p.m.".to_owned()];
        let lang = Translation::new(&tongue).0.speak();
        let at = |year, month, day, hour| {
            let time = jiff::civil::date(year, month, day).at(hour, 5, 0, 0);
            time.to_zoned_datetime(jiff::tz::TimeZone::UTC).unwrap()
        };
        let now = at(2026, 12, 25, 20);
        assert_eq!(
            i18n::day(lang, &at(2026, 11, 2, 8), &now),
            "Monday, November 2"
        );
        assert_eq!(i18n::day(lang, &at(2025, 3, 9, 8), &now), "March 9, 2025");
        assert_eq!(i18n::day(lang, &at(2026, 12, 21, 8), &now), "Monday");
        assert_eq!(
            i18n::full_day(lang, &at(2025, 3, 9, 8)),
            "Sunday, March 9, 2025"
        );
        let short = i18n::short_time(lang, Clock::TwelveHours, &at(2026, 11, 2, 8), &now);
        assert_eq!(short, "11/2/26");
        assert_eq!(
            i18n::time_of_day(lang, Clock::TwelveHours, &now),
            "8:05 p.m."
        );
    }
}
