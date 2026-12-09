//! Search terms with operators: which files a query matches, by file name,
//! path, text, tags and properties.

use olivin_core::VaultPath;

use crate::properties::IndexedProperty;

/// What a [`Query`] looks at in a file.
#[derive(Clone, Copy, Debug)]
pub struct FileFacts<'a> {
    /// The file's path in the vault.
    pub path: &'a VaultPath,
    /// The file's text, if it has one that can be searched.
    pub text: Option<&'a str>,
    /// The tags the note carries, without the `#`.
    pub tags: &'a [String],
}

/// A search term with operators, ready to be tested against many files.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// Groups of terms: a file matches when every term of one group matches.
    groups: Vec<Vec<Term>>,
}

impl Query {
    /// Reads `text`. Never fails: what cannot be read as an operator is a word.
    pub fn parse(text: &str) -> Self {
        let mut groups = Vec::new();
        let mut group = Vec::new();
        let mut scanner = Scanner { text, pos: 0 };
        loop {
            scanner.skip_whitespace();
            let Some(first) = scanner.peek() else { break };
            // `OR` between two terms separates groups.
            if first == 'O' && scanner.take_word("OR") {
                if !group.is_empty() {
                    groups.push(std::mem::take(&mut group));
                }
                continue;
            }
            if let Some(term) = scanner.term() {
                group.push(term);
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        Self { groups }
    }

    /// Whether the query has no term at all, and so matches nothing.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Whether `file` matches the query.
    pub fn matches(&self, file: &FileFacts<'_>) -> bool {
        self.matches_folded(&fold(file.path.as_str()), file.text.map(fold).as_deref(), file.tags, &[])
    }

    /// The words of the query that can be shown in a note's text: the words,
    /// `content:` and the words of `line:`. Negated terms are left out.
    pub(crate) fn text_terms(&self) -> Vec<String> {
        let mut terms = Vec::new();
        for term in self.groups.iter().flatten().filter(|term| !term.negated) {
            match &term.kind {
                Kind::Word(word) => terms.push(word.clone()),
                Kind::Content(words) | Kind::Line(words) => terms.extend(words.iter().cloned()),
                Kind::File(_) | Kind::Path(_) | Kind::Tag(_) | Kind::Property { .. } => {}
            }
        }
        terms
    }

    /// [`Query::matches`] over a path and a text that are already [`fold`]ed.
    pub(crate) fn matches_folded(
        &self,
        lower_path: &str,
        lower_text: Option<&str>,
        tags: &[String],
        properties: &[IndexedProperty],
    ) -> bool {
        let name = lower_path.rsplit('/').next().unwrap_or(lower_path);
        self.groups.iter().any(|group| {
            group.iter().all(|term| {
                let found = match &term.kind {
                    Kind::Word(word) => {
                        lower_path.contains(word.as_str())
                            || lower_text.is_some_and(|text| text.contains(word.as_str()))
                    }
                    Kind::File(words) => all_in(name, words),
                    Kind::Path(words) => all_in(lower_path, words),
                    Kind::Content(words) => lower_text.is_some_and(|text| all_in(text, words)),
                    Kind::Tag(wanted) => {
                        wanted.iter().all(|wanted| tags.iter().any(|found| is_tag_or_below(found, wanted)))
                    }
                    Kind::Line(words) => lower_text.is_some_and(|text| one_line_has(text, words)),
                    Kind::Property { key, value } => {
                        properties.iter().any(|property| property.matches(key, value.as_deref()))
                    }
                };
                found != term.negated
            })
        })
    }
}

/// One term of a query, and whether it must not match.
#[derive(Clone, Debug, PartialEq)]
struct Term {
    negated: bool,
    kind: Kind,
}

/// What a term looks for.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A word or quoted part: in the file name, the path or the text.
    Word(String),
    /// `file:`: in the file name.
    File(Vec<String>),
    /// `path:`: in the path.
    Path(Vec<String>),
    /// `content:`: in the text.
    Content(Vec<String>),
    /// `tag:`: the note has one of these tags or a tag below it.
    Tag(Vec<String>),
    /// `line:`: one line of the text has all these words.
    Line(Vec<String>),
    /// `[key]` or `[key:value]`: a property, optionally with a matching value.
    Property { key: String, value: Option<String> },
}

/// Whether some line of `text` has all the `words`.
fn one_line_has(text: &str, words: &[String]) -> bool {
    text.split('\n').any(|line| words.iter().all(|word| line.contains(word.as_str())))
}

/// Whether `text` has every one of `words` in it. Both are already [`fold`]ed.
fn all_in(text: &str, words: &[String]) -> bool {
    words.iter().all(|word| text.contains(word.as_str()))
}

/// Whether `tag` is `wanted` or a tag below it, ignoring case.
fn is_tag_or_below(tag: &str, wanted: &str) -> bool {
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    let mut rest = tag.chars();
    for want in wanted.chars() {
        let Some(found) = rest.next() else { return false };
        if fold_char(found) != want {
            return false;
        }
    }
    rest.next().is_none_or(|next| next == '/')
}

/// The reading of a query, one byte offset at a time.
struct Scanner<'a> {
    text: &'a str,
    pos: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.text.get(self.pos..)?.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
    }

    /// Takes `word` if it stands here alone: at the end or before whitespace.
    fn take_word(&mut self, word: &str) -> bool {
        let alone = self
            .text
            .get(self.pos..)
            .and_then(|rest| rest.strip_prefix(word))
            .is_some_and(|after| after.chars().next().is_none_or(char::is_whitespace));
        if alone {
            self.pos += word.len();
        }
        alone
    }

    /// The term at the position; the position always moves on.
    fn term(&mut self) -> Option<Term> {
        let mut negated = false;
        // A `-` before a term negates it, also with a space after it; a `-` with
        // nothing behind it is the word `-`.
        if self.peek() == Some('-') && self.text.get(self.pos + 1..).is_some_and(|rest| !rest.trim().is_empty()) {
            negated = true;
            self.pos += 1;
            self.skip_whitespace();
        }
        let start = self.pos;
        let kind = if self.peek() == Some('[') { self.property() } else { self.operator() };
        if let Some(kind) = kind {
            return Some(Term { negated, kind });
        }
        self.pos = start;
        // Not an operator: the whole token is a word, a lone `-` as well.
        let word = fold(self.value()?.first()?);
        (!word.is_empty()).then_some(Term { negated, kind: Kind::Word(word) })
    }

    /// The operator at the position; a value that cannot be read leaves the
    /// position where it was, so the caller takes the token as a word.
    fn operator(&mut self) -> Option<Kind> {
        let start = self.pos;
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if !(c.is_alphanumeric() || c == '-') {
                break;
            }
            name.push(c);
            self.pos += c.len_utf8();
        }
        if self.peek() != Some(':') || !is_operator(&name) {
            self.pos = start;
            return None;
        }
        self.pos += 1;
        let kind = self.value().and_then(|values| operator_term(&name, &values));
        if kind.is_none() {
            self.pos = start;
        }
        kind
    }

    fn property(&mut self) -> Option<Kind> {
        self.bump(); // '['
        let key = self.property_part()?;
        let value = if self.peek() == Some(':') {
            self.bump();
            Some(self.property_part()?)
        } else {
            None
        };
        (self.bump() == Some(']') && self.peek().is_none_or(char::is_whitespace))
            .then_some(Kind::Property { key, value })
    }

    fn property_part(&mut self) -> Option<String> {
        if self.peek() == Some('"') {
            self.bump();
            let mut out = String::new();
            while let Some(c) = self.bump() {
                match c {
                    '"' => return Some(out.to_lowercase()),
                    '\\' if self.peek().is_some_and(|next| matches!(next, '"' | '\\')) => out.push(self.bump()?),
                    _ => out.push(c),
                }
            }
            return None;
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| !c.is_whitespace() && !matches!(c, ':' | ']' | '"')) {
            self.bump();
        }
        (self.pos > start).then(|| self.text.get(start..self.pos).unwrap_or_default().to_lowercase())
    }

    /// The value at the position: plain, in double quotes or in brackets.
    ///
    /// A quoted value keeps its spaces as one phrase; a bracketed one is read as
    /// several words, and a term with a bracketed value needs all of them
    /// (`content:(a b)` has `a` and `b`, `line:(a b)` on one line).
    fn value(&mut self) -> Option<Vec<String>> {
        match self.peek()? {
            '"' => {
                self.pos += 1;
                let mut out = String::new();
                // An unclosed quote runs to the end of the query.
                while let Some(c) = self.bump() {
                    if c == '"' {
                        break;
                    }
                    out.push(c);
                }
                Some(vec![out])
            }
            '(' => {
                self.pos += 1;
                let mut out = String::new();
                while let Some(c) = self.bump() {
                    if c == ')' {
                        return Some(out.split_whitespace().map(str::to_string).collect());
                    }
                    out.push(c);
                }
                // An unclosed bracket is no value.
                None
            }
            _ => {
                let mut out = String::new();
                while let Some(c) = self.peek() {
                    if c.is_whitespace() {
                        break;
                    }
                    out.push(c);
                    self.pos += c.len_utf8();
                }
                (!out.is_empty()).then(|| vec![out])
            }
        }
    }
}

/// Whether `name` is one of the operators this crate reads.
fn is_operator(name: &str) -> bool {
    ["file", "path", "content", "tag", "line"].iter().any(|operator| name.eq_ignore_ascii_case(operator))
}

/// The term an operator with its values stands for; `None` when it has none.
fn operator_term(name: &str, values: &[String]) -> Option<Kind> {
    if name.eq_ignore_ascii_case("tag") {
        let tags: Vec<String> = values
            .iter()
            .map(|value| fold(value.strip_prefix('#').unwrap_or(value)))
            .filter(|tag| !tag.is_empty())
            .collect();
        return (!tags.is_empty()).then_some(Kind::Tag(tags));
    }
    let words: Vec<String> = values.iter().map(|value| fold(value)).filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return None;
    }
    if name.eq_ignore_ascii_case("file") {
        Some(Kind::File(words))
    } else if name.eq_ignore_ascii_case("path") {
        Some(Kind::Path(words))
    } else if name.eq_ignore_ascii_case("content") {
        Some(Kind::Content(words))
    } else if name.eq_ignore_ascii_case("line") {
        Some(Kind::Line(words))
    } else {
        None
    }
}

/// `text` lower-cased. A character whose lower-case form takes a different
/// number of bytes keeps its original form, so both strings have the same
/// length and offsets carry over.
///
/// shortcut: a note that only matches in the other case of such a character
/// (`İ`, `ẞ`) is missed; fold with a proper case-folding table if that matters.
pub(crate) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        out.push(fold_char(c));
    }
    out
}

fn fold_char(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    if lower.len_utf8() == c.len_utf8() { lower } else { c }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_path(text: &str) -> VaultPath {
        VaultPath::new(text).unwrap()
    }

    /// Whether `query` matches a file with this path, text and tags.
    fn matches(query: &str, path: &str, text: Option<&str>, tag_names: &[&str]) -> bool {
        let path = vault_path(path);
        let tags: Vec<String> = tag_names.iter().map(|tag| (*tag).to_string()).collect();
        Query::parse(query).matches(&FileFacts { path: &path, text, tags: &tags })
    }

    #[test]
    fn a_word_matches_in_the_name_the_path_and_the_text() {
        // The file name.
        assert!(matches("harbor", "notes/Harbor.md", Some("nothing"), &[]));
        // The path.
        assert!(matches("harbor", "harbor/quiet.md", Some("nothing"), &[]));
        // The text.
        assert!(matches("harbor", "notes/quiet.md", Some("a Harbor at last"), &[]));
        // Nowhere.
        assert!(!matches("harbor", "notes/quiet.md", Some("nothing"), &[]));
        assert!(!matches("harbor", "notes/quiet.md", None, &[]));
    }

    #[test]
    fn a_quoted_part_keeps_its_spaces() {
        assert!(matches("\"narrow harbor\"", "a.md", Some("a narrow harbor here"), &[]));
        assert!(!matches("\"narrow harbor\"", "a.md", Some("narrow\nharbor"), &[]));
        // An unclosed quote runs to the end.
        assert!(matches("\"narrow harbor", "a.md", Some("a narrow harbor"), &[]));
        // An empty quoted part is no term.
        assert!(Query::parse("\"\"").is_empty());
    }

    #[test]
    fn every_operator_reads_a_plain_a_quoted_and_a_bracketed_value() {
        let file = "notes/Harbor Lights.md";
        let text = Some("a quiet harbor");
        // file: the file name only, not the folder.
        assert!(matches("file:harbor", file, text, &[]));
        assert!(matches("file:\"harbor lights\"", file, text, &[]));
        assert!(matches("file:(or lights)", file, text, &[]));
        assert!(!matches("file:notes", file, text, &[]));
        // path: everything below the vault root.
        assert!(matches("path:notes", file, text, &[]));
        assert!(matches("path:\"notes/harbor\"", file, text, &[]));
        assert!(matches("path:(notes/Harbor)", file, text, &[]));
        assert!(!matches("path:elsewhere", file, text, &[]));
        // content: the text only.
        assert!(matches("content:quiet", file, text, &[]));
        assert!(matches("content:\"quiet harbor\"", file, text, &[]));
        assert!(matches("content:(harbor quiet)", file, text, &[]));
        assert!(!matches("content:notes", file, text, &[]));
        // tag:
        assert!(matches("tag:work", file, None, &["work"]));
        assert!(matches("tag:\"work\"", file, None, &["work"]));
        assert!(matches("tag:(work)", file, None, &["work"]));
        // line:
        assert!(matches("line:mix", file, Some("mix flour"), &[]));
        assert!(matches("line:\"mix flour\"", file, Some("mix flour"), &[]));
        assert!(matches("line:(flour mix)", file, Some("mix the flour"), &[]));
        assert!(!matches("line:(flour mix)", file, Some("mix\nflour"), &[]));
        // A bracketed value is several words for every operator; a quoted one
        // stays one phrase.
        assert!(matches("content:(harbor lights)", file, Some("harbor at lights"), &[]));
        assert!(!matches("content:\"harbor lights\"", file, Some("harbor at lights"), &[]));
        assert!(matches("tag:(work home)", file, None, &["work", "home"]));
        assert!(!matches("tag:(work home)", file, None, &["work"]));
    }

    #[test]
    fn a_tag_matches_the_tag_and_the_tags_below_it() {
        let tags = ["work", "work/projects/olivin"];
        assert!(matches("tag:work", "a.md", None, &tags));
        assert!(matches("tag:#work", "a.md", None, &tags));
        assert!(matches("tag:work/projects", "a.md", None, &tags));
        assert!(matches("tag:#work/projects/olivin", "a.md", None, &tags));
        // Case is ignored.
        assert!(matches("tag:WORK", "a.md", None, &tags));
        // A prefix is not a tag, and a tag below another one is not it.
        assert!(!matches("tag:wor", "a.md", None, &tags));
        assert!(!matches("tag:work/projects/olivin/deeper", "a.md", None, &tags));
        assert!(!matches("tag:work", "a.md", None, &["myjob/work"]));
        // A note without tags has none.
        assert!(!matches("tag:work", "a.md", Some("work"), &[]));
    }

    #[test]
    fn a_line_term_needs_all_its_words_on_one_line() {
        assert!(matches("line:(mix flour)", "a.md", Some("mix the flour now"), &[]));
        assert!(!matches("line:(mix flour)", "a.md", Some("mix\nthe flour"), &[]));
        assert!(!matches("line:(mix flour)", "a.md", None, &[]));
    }

    #[test]
    fn terms_side_by_side_must_all_match() {
        assert!(matches("quiet harbor", "a.md", Some("a Quiet harbor"), &[]));
        assert!(!matches("quiet harbor", "a.md", Some("a quiet place"), &[]));
        assert!(!matches("quiet harbor", "a.md", Some("a harbor"), &[]));
    }

    #[test]
    fn or_needs_one_of_the_terms_on_either_side() {
        assert!(matches("quiet OR harbor", "a.md", Some("a harbor"), &[]));
        assert!(matches("quiet OR harbor", "a.md", Some("a quiet day"), &[]));
        assert!(!matches("quiet OR harbor", "a.md", Some("neither"), &[]));
        // Several terms on each side.
        assert!(matches("quiet harbor OR loud river", "a.md", Some("a quiet harbor"), &[]));
        assert!(matches("quiet harbor OR loud river", "a.md", Some("a loud river"), &[]));
        assert!(!matches("quiet harbor OR loud river", "a.md", Some("a loud place"), &[]));
        // Lower case `or` is a word: all three terms must match.
        assert!(!matches("quiet or harbor", "a.md", Some("quiet"), &[]));
        assert!(matches("quiet or harbor", "a.md", Some("quiet or harbor"), &[]));
        // `OR` without a term beside it is nothing.
        assert!(Query::parse("OR").is_empty());
        assert_eq!(Query::parse("OR quiet OR"), Query::parse("quiet"));
    }

    #[test]
    fn a_minus_before_a_term_negates_it() {
        assert!(matches("harbor -quiet", "a.md", Some("a harbor"), &[]));
        assert!(!matches("harbor -quiet", "a.md", Some("a quiet harbor"), &[]));
        // Before an operator too.
        assert!(matches("harbor -path:notes", "a.md", Some("a harbor"), &[]));
        assert!(!matches("harbor -path:notes", "notes/a.md", Some("a harbor"), &[]));
        assert!(matches("harbor -tag:work", "a.md", Some("a harbor"), &["home"]));
        assert!(!matches("harbor -tag:work", "a.md", Some("a harbor"), &["work"]));
        assert!(matches("harbor -line:(a quiet)", "a.md", Some("a harbor"), &[]));
        // A negated term on its own matches a file that does not have it.
        assert!(matches("-quiet", "a.md", Some("a harbor"), &[]));
    }

    #[test]
    fn case_is_ignored() {
        assert!(matches("HARBOR", "a.md", Some("a harbor"), &[]));
        assert!(matches("harbor", "A/HARBOR.md", Some("nothing"), &[]));
        assert!(matches("ÜBER", "a.md", Some("über den Wolken"), &[]));
        assert!(matches("PATH:Notes", "notes/a.md", Some("x"), &[]));
    }

    #[test]
    fn an_empty_query_matches_nothing() {
        for text in ["", " ", " \t\n ", "\"\"", "OR"] {
            let query = Query::parse(text);
            assert!(query.is_empty(), "{text:?} has no term");
            let path = vault_path("a.md");
            assert!(!query.matches(&FileFacts { path: &path, text: Some("anything"), tags: &[] }));
        }
        assert!(!Query::parse("harbor").is_empty());
    }

    #[test]
    fn text_that_cannot_be_read_as_an_operator_is_a_word() {
        // `path:` with no value is the word `path:`.
        assert!(matches("path:", "a.md", Some("see path: here"), &[]));
        assert!(!matches("path:", "notes/a.md", Some("nothing"), &[]));
        // A lone `-` is the word `-`.
        assert!(matches("-", "a.md", Some("a - b"), &[]));
        assert!(!matches("-", "a.md", Some("a b"), &[]));
        // A `-` before a space negates the term after it.
        assert!(matches("- harbor", "a.md", Some("a - b"), &[]));
        assert!(!matches("- harbor", "a.md", Some("the harbor"), &[]));
        // An open bracket is no value: the token is a word.
        assert!(!matches("path:(harbor", "harbor.md", Some("x"), &[]));
        assert!(matches("path:(harbor", "a.md", Some("the path:(harbor"), &[]));
        assert!(matches("line:(mix flour", "a.md", Some("line:(mix and flour"), &[]));
        // Not read as operators: the whole token is a word.
        assert!(matches("block:dog", "a.md", Some("a block:dog here"), &[]));
        assert!(matches("[status:Draft", "a.md", Some("[status:Draft"), &[]));
    }

    #[test]
    fn a_missing_text_matches_no_text_term_but_its_negation() {
        let path = vault_path("a.md");
        let facts = FileFacts { path: &path, text: None, tags: &[] };
        assert!(!Query::parse("file:x").matches(&facts));
        assert!(!Query::parse("content:x").matches(&facts));
        assert!(Query::parse("-content:x").matches(&facts));
    }
}
