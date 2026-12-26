//! Text normalisation for search.

/// Folds text so that spelling variants people consider equal compare equal.
///
/// Besides lower-casing, this drops Arabic vowel marks and the elongation
/// character, and unifies letters that are commonly typed interchangeably, so a
/// search for `احمد` also finds `أَحْمَد`.
#[must_use]
pub fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{0640}' | '\u{064B}'..='\u{065F}' | '\u{0670}'))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' | 'ئ' => 'ي',
            'ؤ' => 'و',
            'ة' => 'ه',
            other => other,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The words of a search, written like the texts they are looked for in.
pub(crate) fn words(query: &str) -> Vec<String> {
    fold(query).split_whitespace().map(str::to_owned).collect()
}

/// Turns words into an expression that finds all messages which could contain them. The index
/// only knows which three letters stand next to each other somewhere in a message, so what
/// it finds has to be looked at.
///
/// Returns `None` when a word is too short for that, in which case all messages could.
pub(crate) fn expression(words: &[String]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for word in words {
        let letters: Vec<char> = word.chars().collect();
        if letters.len() < 3 {
            return None;
        }
        parts.extend(letters.windows(3).map(|three| {
            let three: String = three.iter().collect();
            format!("\"{}\"", three.replace('"', "\"\""))
        }));
    }
    parts.sort_unstable();
    parts.dedup();
    // More would not make it any more certain.
    parts.truncate(64);
    (!parts.is_empty()).then(|| parts.join(" AND "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_variants_compare_equal() {
        assert_eq!(fold("أَحْمَد"), fold("احمد"));
        assert_eq!(fold("مـــرحبا"), fold("مرحبا"));
        assert_eq!(fold("مدرسة"), fold("مدرسه"));
    }

    #[test]
    fn queries_become_letters_next_to_each_other() {
        let expression = |query: &str| expression(&words(query));
        assert_eq!(expression("Tea").as_deref(), Some("\"tea\""));
        assert_eq!(
            expression("cafés قهوة").as_deref(),
            Some("\"afé\" AND \"caf\" AND \"fés\" AND \"قهو\" AND \"هوه\"")
        );
        assert_eq!(
            expression("say\"").as_deref(),
            Some("\"ay\"\"\" AND \"say\"")
        );
        assert_eq!(expression("hi there"), None);
        assert_eq!(expression("  "), None);
    }
}
