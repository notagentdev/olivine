use std::ops::Range;

/// One change of a text: the bytes `range` are replaced by `text`.
///
/// What works out a change of a note (a property that is set, a block that
/// gets an id) gives it back as an `Edit`, so the caller decides where it is
/// applied: in an open editor, where it is one step of undo, or in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    /// `source` with the change made. `None` when the range does not lie in
    /// `source` on character boundaries.
    pub fn apply(&self, source: &str) -> Option<String> {
        let before = source.get(..self.range.start)?;
        let after = source.get(self.range.end..)?;
        if self.range.start > self.range.end {
            return None;
        }
        let mut changed =
            String::with_capacity(before.len().saturating_add(self.text.len()).saturating_add(after.len()));
        changed.push_str(before);
        changed.push_str(&self.text);
        changed.push_str(after);
        Some(changed)
    }

    /// True when applying the edit changes nothing.
    pub fn is_empty(&self) -> bool {
        self.range.is_empty() && self.text.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_replaces_the_range() {
        let edit = Edit { range: 4..9, text: "there".to_owned() };
        assert_eq!(edit.apply("say hello now").as_deref(), Some("say there now"));
    }

    #[test]
    fn apply_inserts_and_deletes() {
        assert_eq!(Edit { range: 3..3, text: "!".to_owned() }.apply("abc").as_deref(), Some("abc!"));
        assert_eq!(Edit { range: 0..2, text: String::new() }.apply("abc").as_deref(), Some("c"));
    }

    #[test]
    fn apply_refuses_a_range_that_does_not_fit() {
        let end = "é".len();
        assert_eq!(Edit { range: end..0, text: String::new() }.apply("é"), None);
        assert_eq!(Edit { range: 2..9, text: String::new() }.apply("abc"), None);
        // The second byte of "é" is no character boundary.
        assert_eq!(Edit { range: 1..2, text: String::new() }.apply("é"), None);
        assert_eq!(Edit { range: 0..2, text: "e".to_owned() }.apply("é").as_deref(), Some("e"));
    }

    #[test]
    fn an_edit_that_changes_nothing_is_empty() {
        assert!(Edit { range: 5..5, text: String::new() }.is_empty());
        assert!(!Edit { range: 5..5, text: "x".to_owned() }.is_empty());
    }
}
