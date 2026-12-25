//! Text normalisation for search.

/// Folds text so that spelling variants people consider equal compare equal.
///
/// Besides lower-casing, this drops Arabic vowel marks and the elongation
/// character, and unifies letters that are commonly typed interchangeably, so a
/// search for `احمد` also finds `أَحْمَد`.
pub(crate) fn fold(text: &str) -> String {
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

/// Turns user input into an FTS5 expression that matches all of its words.
///
/// Returns `None` when a word is too short for the trigram index, in which case
/// the caller falls back to a scan.
pub(crate) fn expression(query: &str) -> Option<String> {
    let folded = fold(query);
    let words: Vec<_> = folded.split_whitespace().collect();
    if words.is_empty() || words.iter().any(|word| word.chars().count() < 3) {
        return None;
    }
    let quoted: Vec<_> = words
        .iter()
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    Some(quoted.join(" AND "))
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
    fn queries_are_quoted() {
        assert_eq!(
            expression("Hello world").as_deref(),
            Some("\"hello\" AND \"world\"")
        );
        assert_eq!(
            expression("say \"hey").as_deref(),
            Some("\"say\" AND \"\"\"hey\"")
        );
        assert_eq!(expression("hi there"), None);
        assert_eq!(expression("  "), None);
    }
}
