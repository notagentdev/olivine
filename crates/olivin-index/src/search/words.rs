//! Accent-folded words of the search vocabulary and comparisons against folded literals.

use std::borrow::Cow;

use crate::query::Folded;
pub(crate) use crate::query::{contains_folded, eq_folded};

/// The words of lower-cased `text`, folded as the vocabulary keeps them.
pub(crate) fn words(text: &str) -> impl Iterator<Item = Cow<'_, str>> {
    let (ascii, unicode) = if text.is_ascii() { (text, "") } else { ("", text) };
    let mut chars = Folded::new(unicode);
    ascii.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(Cow::Borrowed).chain(
        std::iter::from_fn(move || {
            let (first, span) = chars.find(|(c, _)| c.is_alphanumeric())?;
            let start = span.start;
            let mut end = start;
            let mut folded: Option<String> = None;
            for (c, span) in
                std::iter::once((first, span)).chain(chars.by_ref().take_while(|(c, _)| c.is_alphanumeric()))
            {
                if let Some(word) = &mut folded {
                    word.push(c);
                } else if span.start == end && text.get(span.clone()).is_some_and(|part| part.starts_with(c)) {
                    end = span.end;
                } else {
                    let mut word = text.get(start..end)?.to_string();
                    word.push(c);
                    folded = Some(word);
                }
            }
            match folded {
                Some(word) => Some(Cow::Owned(word)),
                None => text.get(start..end).map(Cow::Borrowed),
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_canonical_accents_before_splitting_words() {
        assert_eq!(
            words("café cafe\u{301}teria, ångström 123").collect::<Vec<_>>(),
            ["cafe", "cafeteria", "angstrom", "123"]
        );
        assert!(matches!(words("plain ascii").next(), Some(Cow::Borrowed("plain"))));
        assert!(matches!(words("ø").next(), Some(Cow::Borrowed("ø"))));
        assert!(eq_folded("café", "cafe"));
        assert!(contains_folded("a café", "cafe"));
    }

    #[test]
    fn keeps_spacing_marks_and_uses_only_canonical_decompositions() {
        assert!(eq_folded("क\u{93e}", "का")); // The spacing mark is Mc, not Mn.
        assert!(!eq_folded("का", "क"));
        assert!(eq_folded("ø æ ß đ ł ﬁ", "ø æ ß đ ł ﬁ"));
        assert!(!contains_folded("ﬁ", "fi"));
        assert!(contains_folded("가", "ᅡ"));
    }
}
