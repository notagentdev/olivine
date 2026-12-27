//! Search terms with operators: which files a query matches, by file name,
//! path, text, tags and properties, alone or in groups, scopes, regular
//! expressions and case rules.

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::str::CharIndices;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fancy_regex::{Regex, RegexBuilder};
use icu_normalizer::DecomposingNormalizerBorrowed;
use icu_properties::{CodePointMapData, props::GeneralCategory};
use olivin_core::VaultPath;
use smallvec::{IntoIter, SmallVec};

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
        Self::parse_with(text, false)
    }

    /// As [`Query::parse`]. With `match_case` a term is matched with its case,
    /// unless `ignore-case:` holds it.
    pub fn parse_with(text: &str, match_case: bool) -> Self {
        Parser { text, pos: 0, depth: 0 }.list(match_case, None)
    }

    /// Whether the query has no term at all, and so matches nothing.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Whether a regular expression is part of the query: matching it can take
    /// long, so it belongs off the main thread.
    pub fn has_expression(&self) -> bool {
        self.groups.iter().flatten().any(|term| match &term.kind {
            Kind::Pattern(pattern) => matches!(pattern, Pattern::Regex { .. }),
            Kind::Group(query) | Kind::Scope(_, query) | Kind::Case(_, query) => query.has_expression(),
            Kind::Property(_) | Kind::Tag(_) => false,
        })
    }

    /// Whether `file` matches the query.
    pub fn matches(&self, file: &FileFacts<'_>) -> bool {
        let path = file.path.as_str();
        let lower_path = fold(path);
        let lower_text = file.text.map(fold);
        let text = match (file.text, lower_text.as_deref()) {
            (Some(raw), Some(lower)) => Some((raw, lower)),
            _ => None,
        };
        self.matches_viewed(&Viewed::new(Some((path, &lower_path)), text, file.tags, &[]))
    }

    /// Whether a file seen through `viewed` matches the query.
    pub(crate) fn matches_viewed(&self, viewed: &Viewed<'_>) -> bool {
        self.groups.iter().any(|group| group.iter().all(|term| term.matches(viewed)))
    }

    /// What the query looks for in plain words: one line per term, a term
    /// inside a group or an operator two spaces further in than the line of
    /// that group or operator.
    pub fn explain(&self) -> Vec<String> {
        let mut lines = Vec::new();
        self.explain_into(0, &mut lines);
        lines
    }

    fn explain_into(&self, depth: usize, lines: &mut Vec<String>) {
        for (index, group) in self.groups.iter().enumerate() {
            if index > 0 {
                lines.push(indented(depth, "or"));
            }
            for term in group {
                term.explain_into(depth, lines);
            }
        }
    }

    /// The terms of the query that can be shown in a note's text: the words,
    /// the quoted parts and the regular expressions that are not negated, also
    /// those of a scope or a case operator. Tags and properties have none.
    pub(crate) fn text_terms(&self) -> Vec<TextTerm> {
        let mut terms = Vec::new();
        self.collect_text_terms(&mut terms);
        terms
    }

    /// Adds alternatives only to positive, plain words, outside operator values.
    pub(crate) fn expand_typos(&mut self, variants_for: &impl Fn(&str) -> Vec<Variant>) {
        for term in self.groups.iter_mut().flatten().filter(|term| !term.negated) {
            match &mut term.kind {
                Kind::Group(query) => query.expand_typos(variants_for),
                Kind::Pattern(Pattern::Text { lower, case_insensitive: true, phrase: false, variants, .. })
                    if !lower.is_empty() && lower.chars().all(char::is_alphanumeric) =>
                {
                    *variants = variants_for(lower);
                }
                _ => {}
            }
        }
    }

    /// Folded literals (or one of their alternatives) required in the path or text.
    pub(crate) fn required_literals<'a>(&'a self, literals: &mut Vec<(&'a str, &'a [Variant])>) {
        let [group] = self.groups.as_slice() else { return };
        for term in group.iter().filter(|term| !term.negated) {
            match &term.kind {
                Kind::Pattern(Pattern::Text { lower, variants, .. }) => literals.push((lower, variants)),
                Kind::Group(query) | Kind::Case(_, query) | Kind::Scope(_, query) => {
                    query.required_literals(literals);
                }
                _ => {}
            }
        }
    }

    fn collect_text_terms(&self, terms: &mut Vec<TextTerm>) {
        for term in self.groups.iter().flatten().filter(|term| !term.negated) {
            match &term.kind {
                Kind::Pattern(Pattern::Text { text, lower, case_insensitive, variants, .. }) => {
                    terms.push(TextTerm::Text {
                        text: text.clone(),
                        lower: lower.clone(),
                        case_insensitive: *case_insensitive,
                        variants: variants.clone(),
                    });
                }
                Kind::Pattern(Pattern::Regex { re, .. }) => terms.push(TextTerm::Regex(re.clone())),
                Kind::Group(query) | Kind::Case(_, query) => query.collect_text_terms(terms),
                Kind::Scope(Scope::File | Scope::Path, _) | Kind::Tag(_) | Kind::Property(_) => {}
                Kind::Scope(_, query) => query.collect_text_terms(terms),
            }
        }
    }

    /// The terms of the query in one line, for the value of a property in [`Query::explain`].
    fn summary(&self) -> String {
        self.groups
            .iter()
            .map(|group| group.iter().map(Term::summary).collect::<Vec<_>>().join(" "))
            .filter(|group| !group.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" or ")
    }
}

/// One term of a query, and whether it must not match.
#[derive(Clone, Debug, PartialEq)]
struct Term {
    negated: bool,
    kind: Kind,
}

impl Term {
    fn matches(&self, viewed: &Viewed<'_>) -> bool {
        self.kind.matches(viewed) != self.negated
    }

    fn explain_into(&self, depth: usize, lines: &mut Vec<String>) {
        let not = if self.negated { "not " } else { "" };
        match &self.kind {
            Kind::Pattern(pattern) => lines.push(indented(depth, &format!("{not}{}", pattern.summary()))),
            Kind::Group(query) => {
                lines.push(indented(depth, &format!("{not}group")));
                query.explain_into(depth + 1, lines);
            }
            Kind::Case(match_case, query) => {
                lines.push(indented(depth, &format!("{not}{}:", case_name(*match_case))));
                query.explain_into(depth + 1, lines);
            }
            Kind::Scope(scope, query) => {
                lines.push(indented(depth, &format!("{not}{}:", scope.name())));
                query.explain_into(depth + 1, lines);
            }
            Kind::Tag(tags) => lines.push(indented(depth, &format!("{not}tag: {}", tags.join(" ")))),
            Kind::Property(property) => lines.push(indented(depth, &format!("{not}{}", property.summary()))),
        }
    }

    fn summary(&self) -> String {
        let not = if self.negated { "not " } else { "" };
        let text = match &self.kind {
            Kind::Pattern(pattern) => pattern.summary(),
            Kind::Group(query) => format!("({})", query.summary()),
            Kind::Case(match_case, query) => format!("{}:({})", case_name(*match_case), query.summary()),
            Kind::Scope(scope, query) => format!("{}:({})", scope.name(), query.summary()),
            Kind::Tag(tags) => format!("tag:{}", tags.join(" ")),
            Kind::Property(property) => property.summary(),
        };
        format!("{not}{text}")
    }
}

/// What a term looks for.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A word, a quoted part or a regular expression: in the file name, the path or the text.
    Pattern(Pattern),
    /// `(…)`: terms that hold together, as they do at the top level.
    Group(Box<Query>),
    /// `file:` and the like: what the terms of the value match in that part of the file.
    Scope(Scope, Box<Query>),
    /// `tag:`: the note has these tags or a tag below each of them.
    Tag(Vec<String>),
    /// `match-case:` or `ignore-case:`: the terms of the value with that case rule.
    Case(bool, Box<Query>),
    /// `[key]` or `[key:value]`: a property of the note.
    Property(Box<PropertyQuery>),
}

impl Kind {
    fn matches(&self, viewed: &Viewed<'_>) -> bool {
        match self {
            Kind::Pattern(pattern) => pattern.matches(viewed),
            Kind::Group(query) | Kind::Case(_, query) => query.matches_viewed(viewed),
            Kind::Scope(scope, query) => scope.matches(query, viewed),
            Kind::Tag(wanted) => wanted.iter().all(|wanted| viewed.tags.iter().any(|tag| is_tag_or_below(tag, wanted))),
            Kind::Property(property) => property.matches(viewed),
        }
    }
}

/// What a term matches: a text, or a regular expression.
#[derive(Clone, Debug)]
enum Pattern {
    /// A word or a quoted part.
    Text {
        /// As written in the query.
        text: String,
        /// `text` lower-cased and accent-folded, for insensitive matches and candidate filtering.
        lower: String,
        case_insensitive: bool,
        /// Whether the term was a quoted part.
        phrase: bool,
        variants: Vec<Variant>,
    },
    /// `/…/`, compiled once for the query and matched with its own case rule.
    Regex { re: Regex, case_insensitive: bool },
}

impl Pattern {
    fn word(text: &str, match_case: bool) -> Self {
        Self::text(text, match_case, false)
    }

    fn phrase(text: &str, match_case: bool) -> Self {
        Self::text(text, match_case, true)
    }

    fn text(text: &str, match_case: bool, phrase: bool) -> Self {
        let mut lower = fold(text);
        if let Cow::Owned(folded) = fold_accents(&lower) {
            lower = folded;
        }
        Pattern::Text { text: text.to_string(), lower, case_insensitive: !match_case, phrase, variants: Vec::new() }
    }

    fn matches(&self, viewed: &Viewed<'_>) -> bool {
        match self {
            Pattern::Text { text, lower, case_insensitive, phrase, variants } => {
                let needle = if *case_insensitive { lower.as_str() } else { text.as_str() };
                viewed.contains(needle, *case_insensitive, viewed.exact_phrases && *phrase)
                    || variants.iter().any(|variant| viewed.contains(&variant.word, true, false))
            }
            Pattern::Regex { re, .. } => viewed.is_match(re),
        }
    }

    fn summary(&self) -> String {
        match self {
            Pattern::Text { text, phrase: true, .. } => format!("\"{text}\""),
            Pattern::Text { text, .. } => text.clone(),
            Pattern::Regex { re, .. } => format!("/{}/", re.as_str()),
        }
    }
}

impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Pattern::Text { text, lower, case_insensitive, phrase, variants },
                Pattern::Text {
                    text: other_text,
                    lower: other_lower,
                    case_insensitive: other_case,
                    phrase: other_phrase,
                    variants: other_variants,
                },
            ) => {
                text == other_text
                    && lower == other_lower
                    && case_insensitive == other_case
                    && phrase == other_phrase
                    && variants == other_variants
            }
            (
                Pattern::Regex { re, case_insensitive },
                Pattern::Regex { re: other_re, case_insensitive: other_case },
            ) => re.as_str() == other_re.as_str() && case_insensitive == other_case,
            _ => false,
        }
    }
}

/// `[key]` or `[key:value]`: a property of the note and what its value must be.
#[derive(Clone, Debug, PartialEq)]
struct PropertyQuery {
    key: Key,
    value: PropertyValue,
}

/// What the name of a property must be.
#[derive(Clone, Debug)]
enum Key {
    /// A key without case, equal to the name of the property.
    Text(String),
    Regex(Regex),
}

impl Key {
    fn matches(&self, property: &IndexedProperty) -> bool {
        match self {
            Key::Text(key) => eq_folded(&property.lower, &fold_accents(key)),
            Key::Regex(re) => re.is_match(&property.key).unwrap_or(false),
        }
    }

    fn summary(&self) -> String {
        match self {
            Key::Text(key) => key.clone(),
            Key::Regex(re) => format!("/{}/", re.as_str()),
        }
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Key::Text(key), Key::Text(other)) => key == other,
            (Key::Regex(re), Key::Regex(other)) => re.as_str() == other.as_str(),
            _ => false,
        }
    }
}

/// What the value of a property must be; a property without values is one with no value.
#[derive(Clone, Debug, PartialEq)]
enum PropertyValue {
    /// There is such a property; its value does not matter.
    Any,
    /// `null`: the property is there and has no value.
    Null,
    /// `<5`: one value of the property is a number below 5.
    Below(f64),
    /// `>5`: one value of the property is a number above 5.
    Above(f64),
    /// Terms that one value of the property matches.
    Terms(Query),
}

impl PropertyQuery {
    fn matches(&self, viewed: &Viewed<'_>) -> bool {
        viewed.properties.iter().any(|property| self.key.matches(property) && self.value.matches(property, viewed))
    }

    fn summary(&self) -> String {
        let key = self.key.summary();
        match &self.value {
            PropertyValue::Any => format!("[{key}]"),
            PropertyValue::Null => format!("[{key}:null]"),
            PropertyValue::Below(limit) => format!("[{key}:<{limit}]"),
            PropertyValue::Above(limit) => format!("[{key}:>{limit}]"),
            PropertyValue::Terms(query) => format!("[{key}:{}]", query.summary()),
        }
    }
}

impl PropertyValue {
    fn matches(&self, property: &IndexedProperty, viewed: &Viewed<'_>) -> bool {
        match self {
            PropertyValue::Any => true,
            PropertyValue::Null => property.values.iter().all(|value| value.trim().is_empty()),
            PropertyValue::Below(limit) => {
                property.values.iter().any(|value| number(value).is_some_and(|number| number < *limit))
            }
            PropertyValue::Above(limit) => {
                property.values.iter().any(|value| number(value).is_some_and(|number| number > *limit))
            }
            PropertyValue::Terms(query) => property
                .values
                .iter()
                .zip(property.lower_values.iter())
                .any(|(raw, lower)| query.matches_viewed(&viewed.value(raw, lower))),
        }
    }
}

/// `text` as a number, if it is one.
fn number(text: &str) -> Option<f64> {
    text.trim().parse().ok()
}

/// Which part of a file an operator looks in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scope {
    File,
    Path,
    Content,
    Line,
    Block,
    Section,
    Task,
    TaskTodo,
    TaskDone,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::File => "file",
            Scope::Path => "path",
            Scope::Content => "content",
            Scope::Line => "line",
            Scope::Block => "block",
            Scope::Section => "section",
            Scope::Task => "task",
            Scope::TaskTodo => "task-todo",
            Scope::TaskDone => "task-done",
        }
    }

    fn matches(self, query: &Query, viewed: &Viewed<'_>) -> bool {
        match self {
            Scope::File => query.matches_viewed(&viewed.name()),
            Scope::Path => query.matches_viewed(&viewed.path_only()),
            Scope::Content => query.matches_viewed(&viewed.text_only()),
            Scope::Line => in_units(query, viewed, lines),
            Scope::Block => in_units(query, viewed, blocks),
            Scope::Section => in_units(query, viewed, sections),
            Scope::Task | Scope::TaskTodo | Scope::TaskDone => {
                let Some(text) = viewed.raw_text else { return false };
                tasks(text).into_iter().any(|(range, status)| {
                    let wanted = match self {
                        Scope::TaskTodo => status == ' ',
                        Scope::TaskDone => status != ' ',
                        _ => true,
                    };
                    wanted && query.matches_viewed(&viewed.slice(range))
                })
            }
        }
    }
}

/// Whether `query` matches inside one of `units` of the text.
fn in_units(query: &Query, viewed: &Viewed<'_>, units: fn(&str) -> Vec<Range<usize>>) -> bool {
    let Some(text) = viewed.raw_text else { return false };
    units(text).into_iter().any(|range| query.matches_viewed(&viewed.slice(range)))
}

/// A file as the terms of a query see it: the raw and the lower-cased path and
/// text, or only the parts that a scope or a value allows.
#[derive(Clone, Copy)]
pub(crate) struct Viewed<'a> {
    raw_path: Option<&'a str>,
    lower_path: Option<&'a str>,
    raw_text: Option<&'a str>,
    lower_text: Option<&'a str>,
    tags: &'a [String],
    properties: &'a [IndexedProperty],
    /// Whether a quoted part must equal a value of a property instead of being part of one.
    exact_phrases: bool,
    /// The time the expressions of the query have, when a search measures it.
    budget: Option<&'a Budget>,
}

impl<'a> Viewed<'a> {
    pub(crate) fn new(
        path: Option<(&'a str, &'a str)>,
        text: Option<(&'a str, &'a str)>,
        tags: &'a [String],
        properties: &'a [IndexedProperty],
    ) -> Self {
        Self {
            raw_path: path.map(|(raw, _)| raw),
            lower_path: path.map(|(_, lower)| lower),
            raw_text: text.map(|(raw, _)| raw),
            lower_text: text.map(|(_, lower)| lower),
            tags,
            properties,
            exact_phrases: false,
            budget: None,
        }
    }

    /// The same file, with its expressions held to the time of `budget`.
    pub(crate) fn within(self, budget: &'a Budget) -> Self {
        Self { budget: Some(budget), ..self }
    }

    /// The file name: the last segment of the path.
    fn name(&self) -> Self {
        Self {
            raw_path: self.raw_path.map(last_segment),
            lower_path: self.lower_path.map(last_segment),
            raw_text: None,
            lower_text: None,
            ..*self
        }
    }

    fn path_only(&self) -> Self {
        Self { raw_text: None, lower_text: None, ..*self }
    }

    fn text_only(&self) -> Self {
        Self { raw_path: None, lower_path: None, ..*self }
    }

    /// The part of the text in `range`, without the path: a unit of a scope.
    fn slice(&self, range: Range<usize>) -> Self {
        Self {
            raw_path: None,
            lower_path: None,
            raw_text: self.raw_text.and_then(|text| text.get(range.clone())),
            lower_text: self.lower_text.and_then(|text| text.get(range)),
            ..*self
        }
    }

    /// A value of a property as a file: only that text, whose quoted parts must equal it.
    fn value<'b>(&'b self, raw: &'b str, lower: &'b str) -> Viewed<'b> {
        Viewed {
            raw_path: None,
            lower_path: None,
            raw_text: Some(raw),
            lower_text: Some(lower),
            tags: &[],
            properties: &[],
            exact_phrases: true,
            budget: self.budget,
        }
    }

    /// Whether `needle`, folded when `case_insensitive`, is in the path or the text.
    fn contains(&self, needle: &str, case_insensitive: bool, exact: bool) -> bool {
        let (path, text) =
            if case_insensitive { (self.lower_path, self.lower_text) } else { (self.raw_path, self.raw_text) };
        [path, text].into_iter().flatten().any(|hay| match (case_insensitive, exact) {
            (true, true) => eq_folded(hay, needle),
            (true, false) => contains_folded(hay, needle),
            (false, true) => hay == needle,
            (false, false) => hay.contains(needle),
        })
    }

    /// Whether the expression matches the path or the text. An expression that
    /// ends with an error, its limit of steps, is no match, and so is every
    /// expression once the time of the search is used up.
    fn is_match(&self, re: &Regex) -> bool {
        if self.budget.is_some_and(|budget| !budget.allows()) {
            return false;
        }
        [self.raw_path, self.raw_text].into_iter().flatten().any(|hay| {
            #[cfg(test)]
            record_regex_evaluation(hay);
            re.is_match(hay).unwrap_or(false)
        })
    }
}

/// Ends a search that runs on another thread: its regular expressions match
/// nothing any more, so it comes to its end soon.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// How long the regular expressions of one search without a [`Stop`] have together.
const EXPRESSION_TIME: Duration = Duration::from_millis(300);

/// The time the regular expressions of one call of `search_with`, `search` or
/// `matching` have together. A query without an expression never reads the clock.
/// With a [`Stop`] they have the time they need, until it is stopped.
pub(crate) struct Budget {
    stop: Option<Stop>,
    deadline: Cell<Option<Instant>>,
    cut_short: Cell<bool>,
}

impl Budget {
    pub(crate) fn new() -> Self {
        Self { stop: None, deadline: Cell::new(None), cut_short: Cell::new(false) }
    }

    pub(crate) fn until(stop: &Stop) -> Self {
        Self { stop: Some(stop.clone()), ..Self::new() }
    }

    /// A budget of the same kind whose time has not begun.
    pub(crate) fn fresh(&self) -> Self {
        Self { stop: self.stop.clone(), ..Self::new() }
    }

    /// Whether an expression may run now. The first call starts the clock; a
    /// call after the time is used up denies every expression that follows.
    pub(crate) fn allows(&self) -> bool {
        if self.cut_short.get() {
            return false;
        }
        if let Some(stop) = &self.stop {
            self.cut_short.set(stop.is_stopped());
            return !self.cut_short.get();
        }
        let now = Instant::now();
        match self.deadline.get() {
            None => {
                self.deadline.set(Some(now + EXPRESSION_TIME));
                true
            }
            Some(deadline) if now < deadline => true,
            Some(_) => {
                self.cut_short.set(true);
                false
            }
        }
    }

    /// Keep ranking work out of the matcher's expression budget.
    pub(crate) fn pause<T>(&self, work: impl FnOnce() -> T) -> T {
        let Some(deadline) = self.deadline.get() else { return work() };
        let start = Instant::now();
        let result = work();
        self.deadline.set(Some(deadline + start.elapsed()));
        result
    }

    /// Whether an expression was denied its time.
    pub(crate) fn cut_short(&self) -> bool {
        self.cut_short.get()
    }
}

/// The last segment of a path, the file name.
fn last_segment(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A folded alternative to a query word.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Variant {
    pub(crate) word: Box<str>,
    pub(crate) distance: u8,
}

/// One term of a query as search shows it: a text or a regular expression that
/// gives the lines of a note and its count.
#[derive(Clone, Debug)]
pub(crate) enum TextTerm {
    Text { text: String, lower: String, case_insensitive: bool, variants: Vec<Variant> },
    Regex(Regex),
}

impl TextTerm {
    /// Whether the term is in `path`, or its lower-cased form `lower`.
    pub(crate) fn in_path(&self, path: &str, lower: &str, budget: &Budget) -> bool {
        match self {
            TextTerm::Text { lower: needle, case_insensitive: true, variants, .. } => {
                contains_folded(lower, needle) || variants.iter().any(|variant| contains_folded(lower, &variant.word))
            }
            TextTerm::Text { text: needle, .. } => path.contains(needle.as_str()),
            TextTerm::Regex(re) => budget.allows() && re.is_match(path).unwrap_or(false),
        }
    }

    /// How often the term occurs in the text.
    pub(crate) fn count(&self, text: &str, lower: &str, budget: &Budget) -> u32 {
        let found = match self {
            TextTerm::Text { lower: needle, case_insensitive: true, variants, .. } => std::iter::once(needle.as_str())
                .chain(variants.iter().map(|variant| &*variant.word))
                .map(|word| count_folded(lower, word))
                .fold(0usize, usize::saturating_add),
            TextTerm::Text { text: needle, .. } => text.matches(needle.as_str()).count(),
            TextTerm::Regex(re) if budget.allows() => {
                #[cfg(test)]
                record_regex_evaluation(text);
                re.find_iter(text).filter(|found| found.is_ok()).count()
            }
            TextTerm::Regex(_) => 0,
        };
        u32::try_from(found).unwrap_or(u32::MAX)
    }

    /// Adds the byte ranges of the term in `text` to `ranges`.
    pub(crate) fn push_ranges(&self, text: &str, lower: &str, ranges: &mut Vec<Range<usize>>, budget: &Budget) {
        match self {
            TextTerm::Text { lower: needle, case_insensitive: true, variants, .. } => {
                for word in std::iter::once(needle.as_str()).chain(variants.iter().map(|variant| &*variant.word)) {
                    push_folded_ranges(lower, word, ranges);
                }
            }
            TextTerm::Text { text: needle, .. } => {
                ranges.extend(text.match_indices(needle.as_str()).map(|(start, found)| start..start + found.len()));
            }
            TextTerm::Regex(re) if budget.allows() => {
                ranges
                    .extend(re.find_iter(text).filter_map(|found| found.ok()).map(|found| found.start()..found.end()));
            }
            TextTerm::Regex(_) => {}
        }
    }
}

#[cfg(test)]
thread_local! {
    static REGEX_EVALUATIONS: Cell<Option<(&'static str, usize)>> = const { Cell::new(None) };
}

#[cfg(test)]
fn record_regex_evaluation(text: &str) {
    REGEX_EVALUATIONS.with(|counter| {
        if let Some((watched, count)) = counter.get()
            && text == watched
        {
            counter.set(Some((watched, count + 1)));
        }
    });
}

#[cfg(test)]
pub(crate) fn regex_evaluations(text: &'static str, run: impl FnOnce()) -> usize {
    REGEX_EVALUATIONS.set(Some((text, 0)));
    run();
    REGEX_EVALUATIONS.take().map_or(0, |(_, count)| count)
}

/// A query with one plain term.
fn single(kind: Kind) -> Query {
    Query { groups: vec![vec![Term { negated: false, kind }]] }
}

/// `text` two spaces per depth further in.
fn indented(depth: usize, text: &str) -> String {
    let mut line = String::with_capacity(depth * 2 + text.len());
    for _ in 0..depth {
        line.push_str("  ");
    }
    line.push_str(text);
    line
}

/// The operator of a case rule.
fn case_name(match_case: bool) -> &'static str {
    if match_case { "match-case" } else { "ignore-case" }
}

/// The scope an operator looks in, if `name` is one of them.
fn scope(name: &str) -> Option<Scope> {
    match name.to_ascii_lowercase().as_str() {
        "file" => Some(Scope::File),
        "path" => Some(Scope::Path),
        "content" => Some(Scope::Content),
        "line" => Some(Scope::Line),
        "block" => Some(Scope::Block),
        "section" => Some(Scope::Section),
        "task" => Some(Scope::Task),
        "task-todo" => Some(Scope::TaskTodo),
        "task-done" => Some(Scope::TaskDone),
        _ => None,
    }
}

/// `scope`, a case rule or `tag`: the operators this crate reads.
fn is_operator(name: &str) -> bool {
    scope(name).is_some() || name.eq_ignore_ascii_case("tag") || case_mode(name).is_some()
}

/// The case rule an operator stands for: `true` matches with the case.
fn case_mode(name: &str) -> Option<bool> {
    if name.eq_ignore_ascii_case("match-case") {
        Some(true)
    } else if name.eq_ignore_ascii_case("ignore-case") {
        Some(false)
    } else {
        None
    }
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

// ------------------------------------------------------------------- units

/// The byte range of every line of `text`, without its line break.
pub(crate) fn lines(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for raw in text.split('\n') {
        let end = start + raw.len();
        let content = raw.strip_suffix('\r').map_or(end, |line| start + line.len());
        ranges.push(start..content);
        start = end + 1;
    }
    ranges
}

/// Where a line stands in a fenced code block.
#[derive(Clone, Copy, PartialEq)]
enum Fence {
    /// A line outside any fenced code block.
    None,
    /// The line that opens one.
    Open,
    /// A line inside one.
    Inside,
    /// The line that closes one.
    Close,
}

fn fences(text: &str, lines: &[Range<usize>]) -> Vec<Fence> {
    let mut fences = Vec::with_capacity(lines.len());
    let mut inside = false;
    for range in lines {
        let line = text.get(range.clone()).unwrap_or_default();
        if is_fence(line) {
            inside = !inside;
            fences.push(if inside { Fence::Open } else { Fence::Close });
        } else {
            fences.push(if inside { Fence::Inside } else { Fence::None });
        }
    }
    fences
}

/// The heading lines of `text` outside fences, as in the section rule.
fn heading_lines(text: &str) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
    let mut start = 0;
    let mut inside = false;
    text.split('\n').map(move |raw| {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let range = start..start + line.len();
        start += raw.len() + 1;
        if is_fence(line) {
            inside = !inside;
            (range, false)
        } else {
            (range, !inside && is_heading(line))
        }
    })
}

/// Ranges of heading text and of the lines to exclude from the body.
pub(crate) fn heading_ranges(text: &str) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + '_ {
    heading_lines(text).filter_map(move |(line, heading)| {
        if !heading {
            return None;
        }
        let raw = text.get(line.clone())?;
        let content = dedent(raw).trim_start_matches('#');
        let content = content.strip_prefix(' ').unwrap_or(content);
        let content = line.end - content.len()..line.end;
        let tail = text.get(line.end..)?;
        let after = line.end + if tail.starts_with("\r\n") { 2 } else { usize::from(tail.starts_with(['\r', '\n'])) };
        Some((content, line.start..after))
    })
}

/// The sections of `text`: a heading line and the lines up to the next heading
/// line, and the lines before the first one.
fn sections(text: &str) -> Vec<Range<usize>> {
    let mut sections = Vec::new();
    let mut current: Option<Range<usize>> = None;
    for (line, heading) in heading_lines(text) {
        if !heading && let Some(section) = &mut current {
            section.end = line.end;
        } else if let Some(previous) = current.replace(line) {
            sections.push(previous);
        }
    }
    sections.extend(current);
    sections
}

/// The blocks of `text`: a run of lines without an empty line between them, a
/// heading line alone, a fenced code block with its empty lines, and a list
/// item with the lines below it.
fn blocks(text: &str) -> Vec<Range<usize>> {
    let lines = lines(text);
    let fences = fences(text, &lines);
    let mut blocks = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    for (index, range) in lines.iter().enumerate() {
        let line = text.get(range.clone()).unwrap_or_default();
        match fences.get(index).copied().unwrap_or(Fence::None) {
            Fence::Open => {
                close(&mut blocks, &mut current, &lines);
                current = Some((index, index));
            }
            Fence::Inside => extend(&mut current, index),
            Fence::Close => {
                extend(&mut current, index);
                close(&mut blocks, &mut current, &lines);
            }
            Fence::None => {
                if line.trim().is_empty() {
                    close(&mut blocks, &mut current, &lines);
                } else if is_heading(line) {
                    close(&mut blocks, &mut current, &lines);
                    blocks.push(range.clone());
                } else if list_item_text(line).is_some() {
                    close(&mut blocks, &mut current, &lines);
                    current = Some((index, index));
                } else {
                    extend(&mut current, index);
                }
            }
        }
    }
    close(&mut blocks, &mut current, &lines);
    blocks
}

/// The blocks of `text` that are tasks, with the character in their box.
fn tasks(text: &str) -> Vec<(Range<usize>, char)> {
    blocks(text)
        .into_iter()
        .filter_map(|range| {
            let line = text.get(range.clone())?.split('\n').next()?;
            Some((range, task_status(line)?))
        })
        .collect()
}

/// Extends the run of lines being built to the line at `index`.
fn extend(current: &mut Option<(usize, usize)>, index: usize) {
    match current {
        Some((_, end)) => *end = index,
        None => *current = Some((index, index)),
    }
}

/// Ends the run of lines being built, adding its byte range to `units`.
fn close(units: &mut Vec<Range<usize>>, current: &mut Option<(usize, usize)>, lines: &[Range<usize>]) {
    let Some((start, end)) = current.take() else { return };
    if let (Some(first), Some(last)) = (lines.get(start), lines.get(end)) {
        units.push(first.start..last.end);
    }
}

/// `line` without up to three leading spaces.
fn dedent(line: &str) -> &str {
    let mut rest = line;
    for _ in 0..3 {
        let Some(after) = rest.strip_prefix(' ') else { break };
        rest = after;
    }
    rest
}

/// Whether `line` opens or closes a fenced code block.
fn is_fence(line: &str) -> bool {
    let line = dedent(line);
    line.starts_with("```") || line.starts_with("~~~")
}

/// Whether `line` is a heading line: one to six `#`, then a space or its end.
fn is_heading(line: &str) -> bool {
    let line = dedent(line);
    let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&hashes) {
        return false;
    }
    line.get(hashes..).is_none_or(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The text of `line` after the marker of a list item, if it begins one.
fn list_item_text(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches([' ', '\t', '>']);
    if let Some(after) = rest.strip_prefix(['-', '*', '+']) {
        return after.strip_prefix(' ');
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = rest.get(digits..)?.strip_prefix(['.', ')'])?;
    after.strip_prefix(' ')
}

/// The character in the box of a task, if `line` begins one: a list item whose
/// text is `[`, one character, `]` and a space.
fn task_status(line: &str) -> Option<char> {
    let rest = list_item_text(line)?.strip_prefix('[')?;
    let status = rest.chars().next()?;
    let after = rest.get(status.len_utf8()..)?;
    after.strip_prefix("] ")?;
    Some(status)
}

// ------------------------------------------------------------------ parser

/// What the parser found at a position.
enum Atom {
    /// A term: an operator, a group or a pattern.
    Kind(Kind),
    /// A token that is no operator: a word.
    Word(String),
    /// Nothing to match: an empty quoted part, an empty group.
    Empty,
}

/// The reading of a query, one byte offset at a time.
struct Parser<'a> {
    text: &'a str,
    pos: usize,
    /// How many atoms are open around the position.
    depth: usize,
}

/// The greatest nesting of groups, operators and properties; deeper text is
/// read as plain words, so a hostile query cannot overflow the stack.
const MAX_DEPTH: usize = 32;

impl Parser<'_> {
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

    /// Takes `word` if it stands here alone: at the end, before whitespace, or
    /// before the `stop` that closes a group or a property.
    fn take_word(&mut self, word: &str, stop: Option<char>) -> bool {
        let alone = self
            .text
            .get(self.pos..)
            .and_then(|rest| rest.strip_prefix(word))
            .is_some_and(|after| after.chars().next().is_none_or(|c| c.is_whitespace() || Some(c) == stop));
        if alone {
            self.pos += word.len();
        }
        alone
    }

    /// The groups of terms at the position, up to `stop` or the end.
    fn list(&mut self, match_case: bool, stop: Option<char>) -> Query {
        let mut groups = Vec::new();
        let mut group = Vec::new();
        loop {
            self.skip_whitespace();
            match self.peek() {
                None => break,
                Some(c) if Some(c) == stop => break,
                // `OR` between two terms separates groups.
                Some('O') if self.take_word("OR", stop) => {
                    if !group.is_empty() {
                        groups.push(std::mem::take(&mut group));
                    }
                    continue;
                }
                Some(_) => {}
            }
            let before = self.pos;
            if let Some(term) = self.term(match_case, stop) {
                group.push(term);
            }
            // Every reading moves on; a guard against a loop that never ends.
            if self.pos == before {
                self.bump();
            }
        }
        if !group.is_empty() {
            groups.push(group);
        }
        Query { groups }
    }

    /// The term at the position; the position always moves on.
    fn term(&mut self, match_case: bool, stop: Option<char>) -> Option<Term> {
        let begin = self.pos;
        let mut negated = false;
        // A `-` before a term negates it, also with a space after it; a `-` with
        // nothing behind it is the word `-`.
        if self.peek() == Some('-') {
            self.pos += 1;
            self.skip_whitespace();
            if self.peek().is_none_or(|c| Some(c) == stop) {
                self.pos = begin;
            } else {
                negated = true;
            }
        }
        match self.atom(match_case, stop) {
            Atom::Kind(kind) => Some(Term { negated, kind }),
            Atom::Word(word) => Some(Term { negated, kind: Kind::Pattern(Pattern::word(&word, match_case)) }),
            Atom::Empty => None,
        }
    }

    /// The atom at the position: a quoted part, an expression, a group, a
    /// property or an operator; anything else is a plain token.
    fn atom(&mut self, match_case: bool, stop: Option<char>) -> Atom {
        if self.depth >= MAX_DEPTH {
            return self.fallback_word(self.pos, stop);
        }
        self.depth += 1;
        let atom = self.nested_atom(match_case, stop);
        self.depth -= 1;
        atom
    }

    /// [`Parser::atom`] inside the depth limit.
    fn nested_atom(&mut self, match_case: bool, stop: Option<char>) -> Atom {
        let start = self.pos;
        match self.peek() {
            None => Atom::Empty,
            Some('"') => {
                let text = self.quoted();
                if text.is_empty() {
                    Atom::Empty
                } else {
                    Atom::Kind(Kind::Pattern(Pattern::phrase(&text, match_case)))
                }
            }
            Some('/') => match self.regex(match_case) {
                Some(re) => Atom::Kind(Kind::Pattern(Pattern::Regex { re, case_insensitive: !match_case })),
                None => self.fallback_word(start, stop),
            },
            Some('(') => {
                self.pos += 1;
                let query = self.list(match_case, Some(')'));
                if self.peek() != Some(')') {
                    // An open parenthesis with no closing one is part of a word.
                    return self.fallback_word(start, stop);
                }
                self.pos += 1;
                if query.is_empty() { Atom::Empty } else { Atom::Kind(Kind::Group(Box::new(query))) }
            }
            // A `[` in the value of a property is a word: square brackets do not nest.
            Some('[') if stop != Some(']') => match self.property(match_case, stop) {
                Some(kind) => Atom::Kind(kind),
                None => self.fallback_word(start, stop),
            },
            Some(_) => match self.operator(match_case, stop) {
                Some(kind) => Atom::Kind(kind),
                None => self.fallback_word(start, stop),
            },
        }
    }

    /// The token at the position as a word, from `start` on.
    fn fallback_word(&mut self, start: usize, stop: Option<char>) -> Atom {
        self.pos = start;
        let word = self.word_token(stop);
        if word.is_empty() { Atom::Empty } else { Atom::Word(word) }
    }

    /// The plain token at the position: up to whitespace or `stop`.
    fn word_token(&mut self, stop: Option<char>) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_whitespace() || Some(c) == stop {
                break;
            }
            self.bump();
        }
        self.text.get(start..self.pos).unwrap_or_default().to_string()
    }

    /// The quoted part at the position, without its quotes. `\"` is a quote in
    /// it and `\\` a backslash; a quote that is not closed runs to the end.
    fn quoted(&mut self) -> String {
        self.pos += 1;
        let mut out = String::new();
        while let Some(c) = self.bump() {
            match c {
                '"' => break,
                '\\' if self.peek().is_some_and(|next| matches!(next, '"' | '\\')) => {
                    if let Some(escaped) = self.bump() {
                        out.push(escaped);
                    }
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// The regular expression at the position, `/…/` with `\/` as a slash, or
    /// `None` when it is not closed or does not compile.
    fn regex(&mut self, match_case: bool) -> Option<Regex> {
        self.pos += 1;
        let mut pattern = String::new();
        loop {
            match self.bump() {
                Some('/') => break,
                Some('\\') => {
                    if self.peek() == Some('/') {
                        pattern.push('/');
                        self.pos += 1;
                    } else {
                        pattern.push('\\');
                        if let Some(next) = self.bump() {
                            pattern.push(next);
                        }
                    }
                }
                Some(c) => pattern.push(c),
                None => return None,
            }
        }
        RegexBuilder::new(&pattern).case_insensitive(!match_case).build().ok()
    }

    /// The operator at the position; a value that cannot be read leaves the
    /// position where it was, so the caller takes the token as a word.
    fn operator(&mut self, match_case: bool, stop: Option<char>) -> Option<Kind> {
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
        let kind = self.operator_term(&name, match_case, stop);
        if kind.is_none() {
            self.pos = start;
        }
        kind
    }

    /// What the operator `name` stands for, with the value at the position.
    fn operator_term(&mut self, name: &str, match_case: bool, stop: Option<char>) -> Option<Kind> {
        if name.eq_ignore_ascii_case("tag") {
            let tags: Vec<String> = self
                .tag_values(stop)?
                .iter()
                .map(|value| fold(value.strip_prefix('#').unwrap_or(value)))
                .filter(|tag| !tag.is_empty())
                .collect();
            return (!tags.is_empty()).then_some(Kind::Tag(tags));
        }
        if let Some(case) = case_mode(name) {
            let query = self.value_query(case, stop)?;
            return Some(Kind::Case(case, Box::new(query)));
        }
        let scope = scope(name)?;
        let query = self.value_query(match_case, stop)?;
        Some(Kind::Scope(scope, Box::new(query)))
    }

    /// The value of a tag operator: a plain token, a quoted part, or words in
    /// brackets that the note must all carry.
    fn tag_values(&mut self, stop: Option<char>) -> Option<Vec<String>> {
        match self.peek()? {
            '"' => Some(vec![self.quoted()]),
            '(' => {
                self.pos += 1;
                let start = self.pos;
                while let Some(c) = self.bump() {
                    if c == ')' {
                        let inner = self.text.get(start..self.pos - 1)?;
                        let tags: Vec<String> = inner.split_whitespace().map(str::to_string).collect();
                        return (!tags.is_empty()).then_some(tags);
                    }
                }
                None
            }
            _ => {
                let token = self.word_token(stop);
                (!token.is_empty()).then(|| vec![token])
            }
        }
    }

    /// The value of an operator as a query of its own: the terms of a group
    /// stay in their groups, a single term is a query of one.
    fn value_query(&mut self, match_case: bool, stop: Option<char>) -> Option<Query> {
        Some(match self.value(match_case, stop)? {
            Kind::Group(query) => *query,
            kind => single(kind),
        })
    }

    /// The value of an operator: a word, a quoted part, a group or an expression.
    fn value(&mut self, match_case: bool, stop: Option<char>) -> Option<Kind> {
        // A group that is not closed makes the whole token, the operator too, a word.
        let group = self.peek() == Some('(');
        match self.atom(match_case, stop) {
            Atom::Kind(kind) => Some(kind),
            Atom::Word(word) if !group => Some(Kind::Pattern(Pattern::word(&word, match_case))),
            Atom::Word(_) | Atom::Empty => None,
        }
    }

    /// The property at the position, `[key]`, `[key:value]`.
    fn property(&mut self, match_case: bool, stop: Option<char>) -> Option<Kind> {
        self.pos += 1;
        let key = self.property_key()?;
        let value = if self.peek() == Some(':') {
            self.pos += 1;
            Some(self.property_value(match_case)?)
        } else {
            None
        };
        if self.bump() != Some(']') {
            return None;
        }
        if self.peek().is_some_and(|c| !c.is_whitespace() && Some(c) != stop) {
            return None;
        }
        let property = PropertyQuery { key, value: value.unwrap_or(PropertyValue::Any) };
        Some(Kind::Property(Box::new(property)))
    }

    /// The name of a property: a quoted part, an expression or a plain token.
    fn property_key(&mut self) -> Option<Key> {
        match self.peek()? {
            '"' => Some(Key::Text(fold(&self.quoted()))),
            '/' => Some(Key::Regex(self.regex(false)?)),
            _ => {
                let token = self.property_token();
                (!token.is_empty()).then(|| Key::Text(fold(&token)))
            }
        }
    }

    /// The plain token of a property, up to whitespace, `:`, `]` or a quote.
    fn property_token(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| !c.is_whitespace() && !matches!(c, ':' | ']' | '"')) {
            self.bump();
        }
        self.text.get(start..self.pos).unwrap_or_default().to_string()
    }

    /// The value of a property: none, a number below or above another, or terms
    /// that one value of the property matches.
    fn property_value(&mut self, match_case: bool) -> Option<PropertyValue> {
        let start = self.pos;
        if self.peek().is_some_and(|c| !matches!(c, '"' | '/' | '(' | '-')) {
            let token = self.property_token();
            // `null`, `<5` and `>5` are the whole value, not terms in it.
            if self.peek() == Some(']') {
                if token.eq_ignore_ascii_case("null") {
                    return Some(PropertyValue::Null);
                }
                if let Some(limit) = token.strip_prefix('<').and_then(number) {
                    return Some(PropertyValue::Below(limit));
                }
                if let Some(limit) = token.strip_prefix('>').and_then(number) {
                    return Some(PropertyValue::Above(limit));
                }
            }
            self.pos = start;
        }
        let terms = self.list(match_case, Some(']'));
        (!terms.is_empty()).then_some(PropertyValue::Terms(terms))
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

/// The accent-folded characters of a lower-cased string, each with its original byte span.
#[derive(Clone)]
pub(crate) struct Folded<'a> {
    source: CharIndices<'a>,
    parts: IntoIter<[char; 4]>,
    span: Range<usize>,
}

impl<'a> Folded<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { source: text.char_indices(), parts: SmallVec::new().into_iter(), span: 0..0 }
    }
}

impl Iterator for Folded<'_> {
    type Item = (char, Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(part) = self.parts.next() {
                return Some((part, self.span.clone()));
            }
            let (start, c) = self.source.next()?;
            self.span = start..start + c.len_utf8();
            if c.is_ascii() {
                return Some((c, self.span.clone()));
            }
            let categories = CodePointMapData::<GeneralCategory>::new();
            self.parts = DecomposingNormalizerBorrowed::new_nfd()
                .normalize_iter(std::iter::once(c))
                // Some capitals were kept by the byte-aligned lowercase pass (e.g. İ).
                .flat_map(char::to_lowercase)
                .filter(|&part| categories.get(part) != GeneralCategory::NonspacingMark)
                .collect::<SmallVec<_>>()
                .into_iter();
        }
    }
}

/// Strip accents from a lower-cased query literal.
fn fold_accents(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        return Cow::Borrowed(text);
    }
    let folded: String = Folded::new(text).map(|(c, _)| c).collect();
    if folded == text { Cow::Borrowed(text) } else { Cow::Owned(folded) }
}

/// Whether folded `needle` occurs in lower-cased `hay`.
pub(crate) fn contains_folded(hay: &str, needle: &str) -> bool {
    !needle.is_empty() && (hay.contains(needle) || !hay.is_ascii() && folded_ranges(hay, needle).next().is_some())
}

/// Whether lower-cased `text` equals folded `folded`.
pub(crate) fn eq_folded(text: &str, folded: &str) -> bool {
    text == folded || !text.is_ascii() && Folded::new(text).map(|(c, _)| c).eq(folded.chars())
}

/// The number of non-overlapping occurrences of folded `needle` in lower-cased `hay`.
fn count_folded(hay: &str, needle: &str) -> usize {
    if needle.is_empty() {
        0
    } else if hay.is_ascii() {
        hay.matches(needle).count()
    } else {
        folded_ranges(hay, needle).count()
    }
}

/// Add matches of folded `needle` as byte ranges in the byte-aligned lowercase `hay`.
fn push_folded_ranges(hay: &str, needle: &str, ranges: &mut Vec<Range<usize>>) {
    if needle.is_empty() {
        return;
    }
    if hay.is_ascii() {
        ranges.extend(hay.match_indices(needle).map(|(start, found)| start..start + found.len()));
    } else {
        ranges.extend(folded_ranges(hay, needle));
    }
}

fn folded_ranges<'a>(hay: &'a str, needle: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut chars = Folded::new(hay).peekable();
    let mut needle = needle.chars();
    let first = needle.next();
    std::iter::from_fn(move || {
        let first = first?;
        while let Some((c, mut range)) = chars.next() {
            if c != first {
                continue;
            }
            let mut probe = chars.clone();
            let matched = needle.clone().all(|wanted| {
                let Some((found, span)) = probe.next() else { return false };
                range.end = span.end;
                found == wanted
            });
            if matched {
                // Include any stripped combining marks before the next visible character.
                range.end = probe.peek().map_or(hay.len(), |(_, span)| range.end.max(span.start));
                chars = probe;
                return Some(range);
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_nesting_is_read_as_words_without_overflowing_the_stack() {
        let n = 100_000;
        for text in [
            format!("{}alpha{}", "(".repeat(n), ")".repeat(n)),
            format!("{}alpha", "path:".repeat(n)),
            format!("{}alpha", "-(".repeat(n)),
            format!("{}alpha", "[a:".repeat(n)),
        ] {
            let query = Query::parse(&text);
            assert!(!query.is_empty());
            assert!(query.summary().contains("alpha"));
        }
        // Inside the limit a group stays a group.
        assert_eq!(Query::parse("((a) b)").summary(), "((a) b)");
    }

    #[test]
    fn summaries_preserve_nested_scopes_and_operators() {
        let query = Query::parse("(a) match-case:b tag:d [e]");
        assert_eq!(query.summary(), "(a) match-case:(b) tag:d [e]");
        for scope in ["file", "path", "content", "line", "block", "section", "task", "task-todo", "task-done"] {
            assert_eq!(Query::parse(&format!("{scope}:x")).summary(), format!("{scope}:(x)"));
        }
    }

    #[test]
    fn exhausted_regex_budget_suppresses_counts_and_highlights() {
        let term = TextTerm::Regex(Regex::new("x").unwrap());
        let budget = Budget::new();
        budget.cut_short.set(true);
        assert_eq!(term.count("x", "x", &budget), 0);
        let mut ranges = Vec::new();
        term.push_ranges("x", "x", &mut ranges, &budget);
        assert!(ranges.is_empty());
    }

    #[test]
    fn empty_folded_terms_contribute_no_hits() {
        let mut ranges = Vec::new();
        push_folded_ranges("café", "", &mut ranges);
        assert!(ranges.is_empty());
        assert_eq!(count_folded("café", ""), 0);
    }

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
        for text in ["", " ", " \t\n ", "\"\"", "OR", "()"] {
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
        // An expression that does not compile is a word with its slashes.
        assert!(matches("/(/", "a.md", Some("a /(/ here"), &[]));
        // Not read as an operator: the whole token is a word.
        assert!(matches("[status:Draft", "a.md", Some("[status:Draft"), &[]));
    }

    #[test]
    fn a_missing_text_matches_no_text_term_but_its_negation() {
        let path = vault_path("a.md");
        let facts = FileFacts { path: &path, text: None, tags: &[] };
        assert!(!Query::parse("file:x").matches(&facts));
        assert!(!Query::parse("content:x").matches(&facts));
        assert!(!Query::parse("block:x").matches(&facts));
        assert!(Query::parse("-content:x").matches(&facts));
    }
}
