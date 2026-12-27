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
///
/// `Clone`, `PartialEq` and `Drop` are written by hand: a query may nest deeper
/// than the stack can recurse, so they walk it with a list of their own.
#[derive(Debug)]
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
        Parser { text, pos: 0 }.list(match_case, None)
    }

    /// An empty query, the one that matches nothing.
    fn none() -> Self {
        Query { groups: Vec::new() }
    }

    /// Whether the query has no term at all, and so matches nothing.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Whether a regular expression is part of the query: matching it can take
    /// long, so it belongs off the main thread.
    pub fn has_expression(&self) -> bool {
        let mut pending = vec![self];
        while let Some(query) = pending.pop() {
            for term in query.groups.iter().flatten() {
                match &term.kind {
                    Kind::Pattern(Pattern::Regex { .. }) => return true,
                    Kind::Group(query) | Kind::Scope(_, query) | Kind::Case(_, query) => pending.push(query),
                    Kind::Pattern(_) | Kind::Property(_) | Kind::Tag(_) => {}
                }
            }
        }
        false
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
    pub(crate) fn matches_viewed<'q, 'a>(&'q self, viewed: &Viewed<'a>) -> bool {
        matched_viewed(self, *viewed)
    }

    /// What the query looks for in plain words: one line per term, a term
    /// inside a group or an operator two spaces further in than the line of
    /// that group or operator.
    pub fn explain(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let mut pending = vec![Explained::Query(self, 0)];
        while let Some(item) = pending.pop() {
            match item {
                Explained::Query(query, depth) => {
                    for (index, group) in query.groups.iter().enumerate().rev() {
                        for term in group.iter().rev() {
                            pending.push(Explained::Term(term, depth));
                        }
                        if index > 0 {
                            pending.push(Explained::Line(indented(depth, "or")));
                        }
                    }
                }
                Explained::Term(term, depth) => {
                    let not = if term.negated { "not " } else { "" };
                    let (line, value) = match &term.kind {
                        Kind::Pattern(pattern) => (format!("{not}{}", pattern.summary()), None),
                        Kind::Group(query) => (format!("{not}group"), Some(query)),
                        Kind::Case(match_case, query) => (format!("{not}{}:", case_name(*match_case)), Some(query)),
                        Kind::Scope(scope, query) => (format!("{not}{}:", scope.name()), Some(query)),
                        Kind::Tag(tags) => (format!("{not}tag: {}", tags.join(" ")), None),
                        Kind::Property(property) => (format!("{not}{}", property.summary()), None),
                    };
                    if let Some(query) = value {
                        pending.push(Explained::Query(query, depth + 1));
                    }
                    pending.push(Explained::Line(indented(depth, &line)));
                }
                Explained::Line(line) => lines.push(line),
            }
        }
        lines
    }

    /// The terms of the query that can be shown in a note's text: the words,
    /// the quoted parts and the regular expressions that are not negated, also
    /// those of a scope or a case operator. Tags and properties have none.
    pub(crate) fn text_terms(&self) -> Vec<TextTerm> {
        let mut terms = Vec::new();
        let mut pending = vec![Walk::Query(self)];
        while let Some(work) = pending.pop() {
            match work {
                Walk::Query(query) => {
                    for group in query.groups.iter().rev() {
                        pending.push(Walk::Terms(group));
                    }
                }
                Walk::Single(query) => pending.push(Walk::Terms(query.groups.first().map_or(&[], Vec::as_slice))),
                Walk::Terms(group) => {
                    for term in group.iter().rev() {
                        pending.push(Walk::Term(term));
                    }
                }
                Walk::Term(term) => {
                    if term.negated {
                        continue;
                    }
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
                        Kind::Group(query) | Kind::Case(_, query) => pending.push(Walk::Query(query)),
                        Kind::Scope(Scope::File | Scope::Path, _) | Kind::Tag(_) | Kind::Property(_) => {}
                        Kind::Scope(_, query) => pending.push(Walk::Query(query)),
                    }
                }
            }
        }
        terms
    }

    /// Adds alternatives only to positive, plain words, outside operator values.
    pub(crate) fn expand_typos(&mut self, variants_for: &impl Fn(&str) -> Vec<Variant>) {
        let mut root = std::mem::replace(self, Query::none());
        typo_words(&mut root, variants_for);
        let mut stack = vec![TyposFrame { query: root, group: 0, term: 0, slot: None }];
        let mut finished: Option<Query> = None;
        loop {
            let action = {
                let Some(frame) = stack.last_mut() else { break };
                match finished.take() {
                    Some(child) => match frame.slot.take() {
                        Some((group, term)) => {
                            if let Some(slot) = frame.query.groups.get_mut(group).and_then(|group| group.get_mut(term))
                                && let Kind::Group(inner) = &mut slot.kind
                            {
                                **inner = child;
                            }
                            frame.group = group;
                            frame.term = term + 1;
                            continue;
                        }
                        // The whole query is read: it goes back where it came from.
                        None => TyposAction::Root(child),
                    },
                    None => match take_group_child(&mut frame.query, frame.group, frame.term) {
                        Some((group, term, child)) => {
                            frame.slot = Some((group, term));
                            TyposAction::Push(child)
                        }
                        None => TyposAction::Pop,
                    },
                }
            };
            match action {
                TyposAction::Root(query) => {
                    *self = query;
                    return;
                }
                TyposAction::Push(mut query) => {
                    typo_words(&mut query, variants_for);
                    stack.push(TyposFrame { query, group: 0, term: 0, slot: None });
                }
                TyposAction::Pop => {
                    let Some(mut frame) = stack.pop() else { return };
                    let query = std::mem::replace(&mut frame.query, Query::none());
                    if stack.is_empty() {
                        *self = query;
                        return;
                    }
                    finished = Some(query);
                }
            }
        }
    }

    /// Folded literals (or one of their alternatives) required in the path or text.
    pub(crate) fn required_literals<'a>(&'a self, literals: &mut Vec<(&'a str, &'a [Variant])>) {
        let [group] = self.groups.as_slice() else { return };
        let mut pending = vec![Walk::Terms(group)];
        while let Some(work) = pending.pop() {
            match work {
                Walk::Terms(group) => {
                    for term in group.iter().rev() {
                        pending.push(Walk::Term(term));
                    }
                }
                Walk::Term(term) => {
                    if term.negated {
                        continue;
                    }
                    match &term.kind {
                        Kind::Pattern(Pattern::Text { lower, variants, .. }) => literals.push((lower, variants)),
                        Kind::Group(query) | Kind::Case(_, query) | Kind::Scope(_, query) => {
                            pending.push(Walk::Single(query));
                        }
                        Kind::Pattern(_) | Kind::Tag(_) | Kind::Property(_) => {}
                    }
                }
                // A value is read like the terms of the query it holds, one group at a time.
                Walk::Query(_) => {}
                Walk::Single(query) => {
                    if let [group] = query.groups.as_slice() {
                        pending.push(Walk::Terms(group));
                    }
                }
            }
        }
    }

    /// Summarize the whole query in parser regression tests.
    #[cfg(test)]
    fn summary(&self) -> String {
        summary_of(Piece::Query(self))
    }
}

/// The terms of `start` and of everything they hold, in one line.
fn summary_of(start: Piece<'_>) -> String {
    let mut summary = String::new();
    let mut pending = vec![start];
    while let Some(piece) = pending.pop() {
        match piece {
            Piece::Query(query) => {
                for (index, group) in query.groups.iter().enumerate().rev() {
                    let mut first = true;
                    for term in group.iter().rev() {
                        if !first {
                            pending.push(Piece::Text(" "));
                        }
                        pending.push(Piece::Term(term));
                        first = false;
                    }
                    if index > 0 {
                        pending.push(Piece::Text(" or "));
                    }
                }
            }
            Piece::Term(term) => {
                let not = if term.negated { "not " } else { "" };
                match &term.kind {
                    Kind::Pattern(pattern) => summary.push_str(&format!("{not}{}", pattern.summary())),
                    Kind::Group(query) => {
                        pending.push(Piece::Text(")"));
                        pending.push(Piece::Query(query));
                        pending.push(Piece::Owned(format!("{not}(")));
                    }
                    Kind::Case(match_case, query) => {
                        pending.push(Piece::Text(")"));
                        pending.push(Piece::Query(query));
                        pending.push(Piece::Owned(format!("{not}{}:(", case_name(*match_case))));
                    }
                    Kind::Scope(scope, query) => {
                        pending.push(Piece::Text(")"));
                        pending.push(Piece::Query(query));
                        pending.push(Piece::Owned(format!("{not}{}:(", scope.name())));
                    }
                    Kind::Tag(tags) => summary.push_str(&format!("{not}tag:{}", tags.join(" "))),
                    Kind::Property(property) => pending.push(Piece::Property(property)),
                }
            }
            Piece::Property(property) => {
                let key = property.key.summary();
                match &property.value {
                    PropertyValue::Any => summary.push_str(&format!("[{key}]")),
                    PropertyValue::Null => summary.push_str(&format!("[{key}:null]")),
                    PropertyValue::Below(limit) => summary.push_str(&format!("[{key}:<{limit}]")),
                    PropertyValue::Above(limit) => summary.push_str(&format!("[{key}:>{limit}]")),
                    PropertyValue::Terms(query) => {
                        pending.push(Piece::Text("]"));
                        pending.push(Piece::Query(query));
                        pending.push(Piece::Owned(format!("[{key}:")));
                    }
                }
            }
            Piece::Text(text) => summary.push_str(text),
            Piece::Owned(text) => summary.push_str(&text),
        }
    }
    summary
}

/// One piece of a query that [`Query::explain`] reads next.
enum Explained<'a> {
    Query(&'a Query, usize),
    Term(&'a Term, usize),
    Line(String),
}

/// One piece of a query that [`summary_of`] writes next.
enum Piece<'a> {
    Query(&'a Query),
    Term(&'a Term),
    Property(&'a PropertyQuery),
    Text(&'static str),
    Owned(String),
}

/// One piece of a query that a walk reads next.
enum Walk<'a> {
    Query(&'a Query),
    Terms(&'a [Term]),
    Term(&'a Term),
    /// The query of an operator's value, read like a query of one group.
    Single(&'a Query),
}

/// The stack of [`Query::expand_typos`].
struct TyposFrame {
    query: Query,
    group: usize,
    term: usize,
    slot: Option<(usize, usize)>,
}

/// What [`Query::expand_typos`] does next.
enum TyposAction {
    Root(Query),
    Push(Query),
    Pop,
}

/// The plain positive words of `query` get their alternatives.
fn typo_words(query: &mut Query, variants_for: &impl Fn(&str) -> Vec<Variant>) {
    for term in query.groups.iter_mut().flatten() {
        if term.negated {
            continue;
        }
        if let Kind::Pattern(Pattern::Text { lower, case_insensitive: true, phrase: false, variants, .. }) =
            &mut term.kind
            && !lower.is_empty()
            && lower.chars().all(char::is_alphanumeric)
        {
            *variants = variants_for(lower);
        }
    }
}

/// The next group of `query` from `group`/`term` on, with its query taken out.
fn take_group_child(query: &mut Query, group: usize, term: usize) -> Option<(usize, usize, Query)> {
    for (index, terms) in query.groups.iter_mut().enumerate().skip(group) {
        let from = if index == group { term } else { 0 };
        for (slot, item) in terms.iter_mut().enumerate().skip(from) {
            if item.negated {
                continue;
            }
            if let Kind::Group(inner) = &mut item.kind {
                return Some((index, slot, std::mem::replace(&mut **inner, Query::none())));
            }
        }
    }
    None
}

/// A step of a [`Frame`]: a value at once, or a query that must be walked first.
enum Step<'q, 'a> {
    Now(bool),
    Try(Pending<'q, 'a>),
}

/// A query to walk next, from a group, a unit or a value.
enum Next<'q, 'a> {
    Alternative(&'q Query, Viewed<'a>),
    None,
}

/// Where the terms of a kind stand: the query of a group, the units of a scope
/// or the values of a property, one at a time.
enum Pending<'q, 'a> {
    One(Option<(&'q Query, Viewed<'a>)>),
    Units { query: &'q Query, viewed: Viewed<'a>, ranges: std::vec::IntoIter<Range<usize>> },
    Values { query: &'q Query, key: &'q Key, viewed: Viewed<'a>, property: usize, value: usize },
}

impl<'q, 'a> Pending<'q, 'a> {
    /// The query behind a kind that needs one, if it needs one.
    fn new(kind: &'q Kind, viewed: Viewed<'a>) -> Option<Self> {
        match kind {
            Kind::Pattern(_) | Kind::Tag(_) => None,
            Kind::Group(query) | Kind::Case(_, query) => Some(Pending::One(Some((query, viewed)))),
            Kind::Scope(scope, query) => Some(match scope {
                Scope::File => Pending::One(Some((query, viewed.name()))),
                Scope::Path => Pending::One(Some((query, viewed.path_only()))),
                Scope::Content => Pending::One(Some((query, viewed.text_only()))),
                Scope::Line => Pending::Units { query, viewed, ranges: unit_ranges(&viewed, lines) },
                Scope::Block => Pending::Units { query, viewed, ranges: unit_ranges(&viewed, blocks) },
                Scope::Section => Pending::Units { query, viewed, ranges: unit_ranges(&viewed, sections) },
                Scope::Task | Scope::TaskTodo | Scope::TaskDone => {
                    Pending::Units { query, viewed, ranges: task_ranges(*scope, &viewed) }
                }
            }),
            Kind::Property(property) => match &property.value {
                PropertyValue::Terms(query) => {
                    Some(Pending::Values { query, key: &property.key, viewed, property: 0, value: 0 })
                }
                PropertyValue::Any | PropertyValue::Null | PropertyValue::Below(_) | PropertyValue::Above(_) => None,
            },
        }
    }

    /// The next query to walk, with the view that it reads.
    fn next(&mut self) -> Next<'q, 'a> {
        match self {
            Pending::One(one) => one.take().map_or(Next::None, |(query, viewed)| Next::Alternative(query, viewed)),
            Pending::Units { query, viewed, ranges } => {
                let viewed = *viewed;
                ranges.next().map_or(Next::None, |range| Next::Alternative(*query, viewed.slice(range)))
            }
            Pending::Values { query, key, viewed, property, value } => {
                let (query, viewed) = (*query, *viewed);
                let properties = viewed.properties;
                loop {
                    let Some(found) = properties.get(*property) else { return Next::None };
                    if *value == 0 && !key.matches(found) {
                        *property += 1;
                        continue;
                    }
                    let (Some(raw), Some(lower)) = (found.values.get(*value), found.lower_values.get(*value)) else {
                        *property += 1;
                        *value = 0;
                        continue;
                    };
                    *value += 1;
                    return Next::Alternative(query, Viewed::value_of(raw, lower, viewed.budget));
                }
            }
        }
    }
}

/// The ranges of the units of `viewed`, when it has a text.
fn unit_ranges(viewed: &Viewed<'_>, units: fn(&str) -> Vec<Range<usize>>) -> std::vec::IntoIter<Range<usize>> {
    match viewed.raw_text {
        Some(text) => units(text).into_iter(),
        None => Vec::new().into_iter(),
    }
}

/// The ranges of the tasks of `viewed` that `scope` asks for.
fn task_ranges(scope: Scope, viewed: &Viewed<'_>) -> std::vec::IntoIter<Range<usize>> {
    let Some(text) = viewed.raw_text else { return Vec::new().into_iter() };
    tasks(text)
        .into_iter()
        .filter(|(_, status)| match scope {
            Scope::TaskTodo => *status == ' ',
            Scope::TaskDone => *status != ' ',
            _ => true,
        })
        .map(|(range, _)| range)
        .collect::<Vec<_>>()
        .into_iter()
}

/// Whether the terms of `kind` hold, or the query that decides it.
fn kind_step<'q, 'a>(kind: &'q Kind, viewed: Viewed<'a>) -> Step<'q, 'a> {
    match kind {
        Kind::Pattern(pattern) => Step::Now(pattern.matches(&viewed)),
        Kind::Tag(wanted) => {
            Step::Now(wanted.iter().all(|wanted| viewed.tags.iter().any(|tag| is_tag_or_below(tag, wanted))))
        }
        Kind::Property(property) => {
            match &property.value {
                PropertyValue::Any => Step::Now(viewed.properties.iter().any(|found| property.key.matches(found))),
                PropertyValue::Null => Step::Now(viewed.properties.iter().any(|found| {
                    property.key.matches(found) && found.values.iter().all(|value| value.trim().is_empty())
                })),
                PropertyValue::Below(limit) => Step::Now(viewed.properties.iter().any(|found| {
                    property.key.matches(found)
                        && found.values.iter().any(|value| number(value).is_some_and(|number| number < *limit))
                })),
                PropertyValue::Above(limit) => Step::Now(viewed.properties.iter().any(|found| {
                    property.key.matches(found)
                        && found.values.iter().any(|value| number(value).is_some_and(|number| number > *limit))
                })),
                PropertyValue::Terms(_) => match Pending::new(kind, viewed) {
                    Some(pending) => Step::Try(pending),
                    None => Step::Now(false),
                },
            }
        }
        _ => match Pending::new(kind, viewed) {
            Some(pending) => Step::Try(pending),
            None => Step::Now(false),
        },
    }
}

/// One query at one viewed file, and how far its terms are read.
struct Frame<'q, 'a> {
    query: &'q Query,
    viewed: Viewed<'a>,
    group: usize,
    term: usize,
    negated: bool,
    pending: Option<Pending<'q, 'a>>,
}

/// What a frame needs next: a query to walk, or its answer.
enum Flow<'q, 'a> {
    Push(&'q Query, Viewed<'a>),
    Done(bool),
}

impl<'q, 'a> Frame<'q, 'a> {
    fn new(query: &'q Query, viewed: Viewed<'a>) -> Self {
        Self { query, viewed, group: 0, term: 0, negated: false, pending: None }
    }

    fn next_group(&mut self) {
        self.group += 1;
        self.term = 0;
    }

    /// Records the value of a term that has no alternative left and moves on.
    fn settle(&mut self, found: bool) {
        self.pending = None;
        if found != self.negated {
            self.term += 1;
        } else {
            self.next_group();
        }
    }

    /// Records the value of one alternative of the term at the position: a
    /// failing one leaves the term undecided while others are left.
    fn decide(&mut self, found: bool) -> Option<Flow<'q, 'a>> {
        if !found && let Some(flow) = self.alternative() {
            return Some(flow);
        }
        self.settle(found);
        None
    }

    /// The query behind the term at the position, when it can still match.
    fn alternative(&mut self) -> Option<Flow<'q, 'a>> {
        let pending = self.pending.as_mut()?;
        match pending.next() {
            Next::Alternative(query, viewed) => Some(Flow::Push(query, viewed)),
            Next::None => None,
        }
    }

    /// The next term that a value decides, or the answer of the frame.
    fn step(&mut self, received: Option<bool>) -> Flow<'q, 'a> {
        let mut received = received;
        loop {
            if let Some(found) = received.take()
                && let Some(flow) = self.decide(found)
            {
                return flow;
            }
            let Some(group) = self.query.groups.get(self.group) else { return Flow::Done(false) };
            let Some(term) = group.get(self.term) else { return Flow::Done(true) };
            self.negated = term.negated;
            match kind_step(&term.kind, self.viewed) {
                Step::Now(found) => self.settle(found),
                Step::Try(pending) => {
                    self.pending = Some(pending);
                    match self.alternative() {
                        Some(flow) => return flow,
                        // Nothing to walk: the term has no value that holds.
                        None => self.settle(false),
                    }
                }
            }
        }
    }
}

/// Whether `query` matches the file as `viewed` shows it.
fn matched_viewed<'q, 'a>(query: &'q Query, viewed: Viewed<'a>) -> bool {
    let mut frames = vec![Frame::new(query, viewed)];
    let mut answer: Option<bool> = None;
    loop {
        let Some(frame) = frames.last_mut() else { return false };
        match frame.step(answer.take()) {
            Flow::Push(query, viewed) => frames.push(Frame::new(query, viewed)),
            Flow::Done(found) => {
                frames.pop();
                if frames.is_empty() {
                    return found;
                }
                answer = Some(found);
            }
        }
    }
}

impl Clone for Query {
    fn clone(&self) -> Self {
        let mut order: Vec<&Query> = Vec::new();
        let mut pending: Vec<(&Query, bool)> = vec![(self, false)];
        while let Some((query, visited)) = pending.pop() {
            if visited {
                order.push(query);
                continue;
            }
            pending.push((query, true));
            for child in children_of(query).into_iter().rev() {
                pending.push((child, false));
            }
        }
        let mut built: Vec<Query> = Vec::new();
        for query in order {
            let count = children_of(query).len();
            let mut children = built.split_off(built.len().saturating_sub(count)).into_iter();
            let groups = query
                .groups
                .iter()
                .map(|group| {
                    group
                        .iter()
                        .map(|term| Term { negated: term.negated, kind: clone_kind(&term.kind, &mut children) })
                        .collect()
                })
                .collect();
            built.push(Query { groups });
        }
        built.pop().unwrap_or_else(Query::none)
    }
}

/// The queries directly inside `query`, in the order of the terms.
fn children_of(query: &Query) -> Vec<&Query> {
    let mut children = Vec::new();
    for term in query.groups.iter().flatten() {
        match &term.kind {
            Kind::Group(inner) | Kind::Case(_, inner) | Kind::Scope(_, inner) => children.push(&**inner),
            Kind::Property(property) => {
                if let PropertyValue::Terms(inner) = &property.value {
                    children.push(inner);
                }
            }
            Kind::Pattern(_) | Kind::Tag(_) => {}
        }
    }
    children
}

/// `kind` with its queries cloned, in the order of [`children_of`].
fn clone_kind(kind: &Kind, children: &mut std::vec::IntoIter<Query>) -> Kind {
    match kind {
        Kind::Pattern(pattern) => Kind::Pattern(pattern.clone()),
        Kind::Group(_) => Kind::Group(Box::new(children.next().unwrap_or_else(Query::none))),
        Kind::Case(match_case, _) => Kind::Case(*match_case, Box::new(children.next().unwrap_or_else(Query::none))),
        Kind::Scope(scope, _) => Kind::Scope(*scope, Box::new(children.next().unwrap_or_else(Query::none))),
        Kind::Tag(tags) => Kind::Tag(tags.clone()),
        Kind::Property(property) => Kind::Property(Box::new(PropertyQuery {
            key: property.key.clone(),
            value: match &property.value {
                PropertyValue::Any => PropertyValue::Any,
                PropertyValue::Null => PropertyValue::Null,
                PropertyValue::Below(limit) => PropertyValue::Below(*limit),
                PropertyValue::Above(limit) => PropertyValue::Above(*limit),
                PropertyValue::Terms(_) => PropertyValue::Terms(children.next().unwrap_or_else(Query::none)),
            },
        })),
    }
}

impl PartialEq for Query {
    fn eq(&self, other: &Self) -> bool {
        let mut pending: Vec<(&Query, &Query)> = vec![(self, other)];
        while let Some((left, right)) = pending.pop() {
            if left.groups.len() != right.groups.len() {
                return false;
            }
            for (a, b) in left.groups.iter().zip(right.groups.iter()) {
                if a.len() != b.len() {
                    return false;
                }
                for (a, b) in a.iter().zip(b.iter()) {
                    if a.negated != b.negated {
                        return false;
                    }
                    match (&a.kind, &b.kind) {
                        (Kind::Group(a), Kind::Group(b)) => pending.push((a, b)),
                        (Kind::Case(case, a), Kind::Case(other, b)) => {
                            if case != other {
                                return false;
                            }
                            pending.push((a, b));
                        }
                        (Kind::Scope(scope, a), Kind::Scope(other, b)) => {
                            if scope != other {
                                return false;
                            }
                            pending.push((a, b));
                        }
                        (Kind::Property(a), Kind::Property(b)) => {
                            if a.key != b.key {
                                return false;
                            }
                            match (&a.value, &b.value) {
                                (PropertyValue::Terms(a), PropertyValue::Terms(b)) => pending.push((a, b)),
                                (a, b) => {
                                    if a != b {
                                        return false;
                                    }
                                }
                            }
                        }
                        (a, b) => {
                            if a != b {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        true
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        take_children(self, &mut pending);
        while let Some(mut query) = pending.pop() {
            take_children(&mut query, &mut pending);
        }
    }
}

/// Takes the queries directly inside `query`, leaving empty queries behind.
fn take_children(query: &mut Query, pending: &mut Vec<Query>) {
    for group in std::mem::take(&mut query.groups) {
        for mut term in group {
            match &mut term.kind {
                Kind::Group(inner) | Kind::Case(_, inner) | Kind::Scope(_, inner) => {
                    pending.push(std::mem::replace(&mut **inner, Query::none()));
                }
                Kind::Property(property) => {
                    if let PropertyValue::Terms(inner) = &mut property.value {
                        pending.push(std::mem::replace(inner, Query::none()));
                    }
                }
                Kind::Pattern(_) | Kind::Tag(_) => {}
            }
        }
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
    fn summary(&self) -> String {
        summary_of(Piece::Property(self))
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
    fn value_of(raw: &'a str, lower: &'a str, budget: Option<&'a Budget>) -> Self {
        Viewed {
            raw_path: None,
            lower_path: None,
            raw_text: Some(raw),
            lower_text: Some(lower),
            tags: &[],
            properties: &[],
            exact_phrases: true,
            budget,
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
    // Two spaces per level, but the indent stops growing: a query nested far
    // deeper still explains line by line in linear memory.
    let depth = depth.min(32);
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
    /// Nothing to match: a quoted part with no text, a group with no term.
    Empty,
}

impl Atom {
    fn into_kind(self) -> Option<Kind> {
        match self {
            Atom::Kind(kind) => Some(kind),
            Atom::Empty => None,
        }
    }
}

/// An operator whose value is still open around the position.
enum Op {
    Scope(Scope),
    Case(bool),
}

/// An operator around the atom at the position, and where it starts.
struct Level {
    op: Op,
    /// Where the operator starts, for a token that turns out to be a word.
    start: usize,
    /// The case rule where the operator stands.
    match_case: bool,
}

impl Level {
    /// The value of the operator as a term of its own.
    fn wrap(self, kind: Kind) -> Kind {
        let query = Box::new(single(kind));
        match self.op {
            Op::Scope(scope) => Kind::Scope(scope, query),
            Op::Case(match_case) => Kind::Case(match_case, query),
        }
    }

    /// The value of the operator as the query it holds.
    fn wrap_query(self, query: Query) -> Kind {
        let value = Box::new(query);
        match self.op {
            Op::Scope(scope) => Kind::Scope(scope, value),
            Op::Case(match_case) => Kind::Case(match_case, value),
        }
    }
}

/// What a frame of the parser holds: the terms of a group, of a property, or of
/// the whole query.
enum Exit {
    Top,
    Group,
    Property(Key),
}

/// One open group or property of the parser.
struct Node {
    /// The character that closes it, `None` at the top.
    stop: Option<char>,
    /// The case rule of its terms.
    match_case: bool,
    /// The groups of its terms.
    groups: Vec<Vec<Term>>,
    /// The group whose terms are read.
    group: Vec<Term>,
    exit: Exit,
    /// Where its atom starts, for a token that cannot be read.
    start: usize,
    negated: bool,
    /// The operators that are open around its atom, outermost first.
    levels: Vec<Level>,
    /// The case rule inside those operators.
    case: bool,
}

/// The reading of a query, one byte offset at a time.
struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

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

    /// The groups of terms at the position, up to `stop` or the end. Groups,
    /// properties and operators are frames and levels of one list, so their
    /// nesting is limited by the memory only, never by the stack.
    fn list(&mut self, match_case: bool, stop: Option<char>) -> Query {
        let mut stack = vec![Node {
            stop,
            match_case,
            groups: Vec::new(),
            group: Vec::new(),
            exit: Exit::Top,
            start: 0,
            negated: false,
            levels: Vec::new(),
            case: match_case,
        }];
        loop {
            self.skip_whitespace();
            let stop = stack.last().and_then(|frame| frame.stop);
            let at_end = self.peek().is_none();
            let closed = !at_end && self.peek() == stop;
            if at_end || closed {
                if closed {
                    self.bump();
                }
                // Without its closing character every open frame fails: the
                // outermost one is read as a word instead, the ones inside it
                // leave nothing behind, and what follows that word is read
                // again at the top. Nesting costs memory, never stack.
                if at_end && stack.len() > 1 {
                    let mut inner = stack.split_off(1);
                    let frame = inner.swap_remove(0);
                    let parent_stop = stack.first().and_then(|parent| parent.stop);
                    let term = self.finish(frame, true, parent_stop);
                    if let (Some(term), Some(top)) = (term, stack.first_mut()) {
                        top.group.push(term);
                    }
                    continue;
                }
                let Some(frame) = stack.pop() else { return Query::none() };
                if matches!(frame.exit, Exit::Top) {
                    return query_of(frame.groups, frame.group);
                }
                let parent_stop = stack.last().and_then(|parent| parent.stop);
                let term = self.finish(frame, at_end, parent_stop);
                if let (Some(term), Some(parent)) = (term, stack.last_mut()) {
                    parent.group.push(term);
                }
                continue;
            }
            // `OR` between two terms separates groups.
            if self.peek() == Some('O') && self.take_word("OR", stop) {
                if let Some(frame) = stack.last_mut()
                    && !frame.group.is_empty()
                {
                    frame.groups.push(std::mem::take(&mut frame.group));
                }
                continue;
            }
            let before = self.pos;
            let negated = self.negation(stop);
            let case = stack.last().map_or(match_case, |frame| frame.match_case);
            if let Some(atom) = self.atom(stop, case, negated, &mut stack)
                && let Some(kind) = atom.into_kind()
                && let Some(frame) = stack.last_mut()
            {
                frame.group.push(Term { negated, kind });
            }
            // Every reading moves on; a guard against a loop that never ends.
            if self.pos <= before {
                self.bump();
            }
        }
    }

    /// The atom at the position: a quoted part, an expression, a group, a
    /// property or an operator; anything else is a plain token. `None` when the
    /// atom opens a group or a property, whose terms are read next.
    fn atom(&mut self, stop: Option<char>, case: bool, negated: bool, stack: &mut Vec<Node>) -> Option<Atom> {
        let mut levels = Vec::new();
        let mut case = case;
        loop {
            let start = self.pos;
            match self.peek() {
                None => return Some(self.unreadable(levels, stop)),
                Some('"') => {
                    let text = self.quoted();
                    return Some(if text.is_empty() {
                        self.unreadable(levels, stop)
                    } else {
                        Atom::Kind(wrap(levels, Kind::Pattern(Pattern::phrase(&text, case))))
                    });
                }
                Some('/') => {
                    return Some(match self.regex(case) {
                        Some(re) => {
                            Atom::Kind(wrap(levels, Kind::Pattern(Pattern::Regex { re, case_insensitive: !case })))
                        }
                        None => self.word(start, case, levels, stop),
                    });
                }
                Some('(') => {
                    self.pos += 1;
                    stack.push(Node {
                        stop: Some(')'),
                        match_case: case,
                        groups: Vec::new(),
                        group: Vec::new(),
                        exit: Exit::Group,
                        start,
                        negated,
                        levels,
                        case,
                    });
                    return None;
                }
                // A `[` in the value of a property is a word: square brackets do not nest.
                Some('[') if stop != Some(']') => return self.property(start, case, negated, levels, stop, stack),
                Some(_) => {}
            }
            let name = self.operator_name();
            if self.peek() != Some(':') || !is_operator(&name) {
                self.pos = start;
                return Some(self.word(start, case, levels, stop));
            }
            self.pos += 1;
            if let Some(mode) = case_mode(&name) {
                levels.push(Level { op: Op::Case(mode), start, match_case: case });
                case = mode;
                continue;
            }
            if name.eq_ignore_ascii_case("tag") {
                if let Some(values) = self.tag_values(stop) {
                    let tags = fold_tags(&values);
                    if !tags.is_empty() {
                        return Some(Atom::Kind(wrap(levels, Kind::Tag(tags))));
                    }
                }
                self.pos = start;
                return Some(self.word(start, case, levels, stop));
            }
            if let Some(scope) = scope(&name) {
                levels.push(Level { op: Op::Scope(scope), start, match_case: case });
                continue;
            }
            self.pos = start;
            return Some(self.word(start, case, levels, stop));
        }
    }

    /// The property at the position, `[key]`, `[key:value]`. `None` when the
    /// terms of its value are read next.
    fn property(
        &mut self,
        start: usize,
        case: bool,
        negated: bool,
        levels: Vec<Level>,
        stop: Option<char>,
        stack: &mut Vec<Node>,
    ) -> Option<Atom> {
        self.pos = start + 1;
        let Some(key) = self.property_key() else {
            return Some(self.word(start, case, levels, stop));
        };
        if self.peek() != Some(':') {
            if self.bump() != Some(']') || !self.boundary(stop) {
                return Some(self.word(start, case, levels, stop));
            }
            let property = PropertyQuery { key, value: PropertyValue::Any };
            return Some(Atom::Kind(wrap(levels, Kind::Property(Box::new(property)))));
        }
        self.pos += 1;
        let value = self.pos;
        // `null`, `<5` and `>5` are the whole value, not terms in it.
        if self.peek().is_some_and(|c| !matches!(c, '"' | '/' | '(' | '-')) {
            let token = self.property_token();
            if self.peek() == Some(']')
                && let Some(simple) = simple_value(&token)
            {
                self.pos += 1;
                return Some(if self.boundary(stop) {
                    let property = PropertyQuery { key, value: simple };
                    Atom::Kind(wrap(levels, Kind::Property(Box::new(property))))
                } else {
                    self.word(start, case, levels, stop)
                });
            }
            self.pos = value;
        }
        stack.push(Node {
            stop: Some(']'),
            match_case: case,
            groups: Vec::new(),
            group: Vec::new(),
            exit: Exit::Property(key),
            start,
            negated,
            levels,
            case,
        });
        None
    }

    /// The token at `start` as a word, inside the operators around it.
    fn word(&mut self, start: usize, case: bool, levels: Vec<Level>, stop: Option<char>) -> Atom {
        self.pos = start;
        let word = self.word_token(stop);
        if word.is_empty() {
            self.unreadable(levels, stop)
        } else {
            Atom::Kind(wrap(levels, Kind::Pattern(Pattern::word(&word, case))))
        }
    }

    /// The token at the innermost operator, which turns out to be a word: the
    /// operator it belongs to has no value.
    fn unreadable(&mut self, mut levels: Vec<Level>, stop: Option<char>) -> Atom {
        let Some(level) = levels.pop() else { return Atom::Empty };
        self.pos = level.start;
        let word = self.word_token(stop);
        if word.is_empty() {
            Atom::Empty
        } else {
            Atom::Kind(wrap(levels, Kind::Pattern(Pattern::word(&word, level.match_case))))
        }
    }

    /// The term that a closed or an open group or property leaves behind.
    fn finish(&mut self, frame: Node, at_end: bool, parent_stop: Option<char>) -> Option<Term> {
        let Node { stop: _, match_case: _, groups, group, exit, start, negated, levels, case } = frame;
        let terms = query_of(groups, group);
        match exit {
            Exit::Top => None,
            Exit::Group if !at_end && !terms.is_empty() => Some(Term { negated, kind: wrap_group(levels, terms) }),
            Exit::Group => self.fallback(start, case, negated, levels, at_end, parent_stop),
            Exit::Property(key) if !at_end && !terms.is_empty() && self.boundary(parent_stop) => {
                let property = PropertyQuery { key, value: PropertyValue::Terms(terms) };
                Some(Term { negated, kind: wrap(levels, Kind::Property(Box::new(property))) })
            }
            Exit::Property(_) => self.property_fallback(start, case, negated, levels, parent_stop),
        }
    }

    /// The token at `start` as a word, when a group has no closing character: an
    /// operator around it has no value after all.
    fn fallback(
        &mut self,
        start: usize,
        case: bool,
        negated: bool,
        mut levels: Vec<Level>,
        at_end: bool,
        stop: Option<char>,
    ) -> Option<Term> {
        let mut start = start;
        let mut case = case;
        if let Some(level) = levels.pop() {
            start = level.start;
            case = level.match_case;
        } else if !at_end {
            // A group with no term leaves nothing behind.
            return None;
        }
        self.pos = start;
        let word = self.word_token(stop);
        if word.is_empty() {
            return None;
        }
        Some(Term { negated, kind: wrap(levels, Kind::Pattern(Pattern::word(&word, case))) })
    }

    /// The token at `start` as a word, when a property is not read: the square
    /// brackets stay in it and the operators around it keep their value.
    fn property_fallback(
        &mut self,
        start: usize,
        case: bool,
        negated: bool,
        levels: Vec<Level>,
        stop: Option<char>,
    ) -> Option<Term> {
        self.pos = start;
        let word = self.word_token(stop);
        if word.is_empty() {
            return None;
        }
        Some(Term { negated, kind: wrap(levels, Kind::Pattern(Pattern::word(&word, case))) })
    }

    /// Whether the position is at the end, at whitespace, or at `stop`.
    fn boundary(&self, stop: Option<char>) -> bool {
        self.peek().is_none_or(|c| c.is_whitespace() || Some(c) == stop)
    }

    /// Takes a `-` before the term at the position, also with a space after it;
    /// a `-` with nothing behind it is the word `-`.
    fn negation(&mut self, stop: Option<char>) -> bool {
        let begin = self.pos;
        if self.peek() != Some('-') {
            return false;
        }
        self.pos += 1;
        self.skip_whitespace();
        if self.peek().is_none_or(|c| Some(c) == stop) {
            self.pos = begin;
            false
        } else {
            true
        }
    }

    /// The name of the operator at the position, up to its `:`.
    fn operator_name(&mut self) -> String {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if !(c.is_alphanumeric() || c == '-') {
                break;
            }
            self.bump();
        }
        self.text.get(start..self.pos).unwrap_or_default().to_string()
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
}

/// The query of `groups`, with `group` when it holds a term.
fn query_of(mut groups: Vec<Vec<Term>>, group: Vec<Term>) -> Query {
    if !group.is_empty() {
        groups.push(group);
    }
    Query { groups }
}

/// `kind` inside the operators of `levels`, the innermost first.
fn wrap(mut levels: Vec<Level>, kind: Kind) -> Kind {
    let mut kind = kind;
    while let Some(level) = levels.pop() {
        kind = level.wrap(kind);
    }
    kind
}

/// A query inside the operators of `levels`; the innermost takes it as it is.
fn wrap_group(mut levels: Vec<Level>, query: Query) -> Kind {
    let Some(level) = levels.pop() else { return Kind::Group(Box::new(query)) };
    wrap(levels, level.wrap_query(query))
}

/// The tags of a `tag:` value, folded and without their `#`.
fn fold_tags(values: &[String]) -> Vec<String> {
    values.iter().map(|value| fold(value.strip_prefix('#').unwrap_or(value))).filter(|tag| !tag.is_empty()).collect()
}

/// The whole value of a property, when its token is `null`, `<n` or `>n`.
fn simple_value(token: &str) -> Option<PropertyValue> {
    if token.eq_ignore_ascii_case("null") {
        return Some(PropertyValue::Null);
    }
    if let Some(limit) = token.strip_prefix('<').and_then(number) {
        return Some(PropertyValue::Below(limit));
    }
    token.strip_prefix('>').and_then(number).map(PropertyValue::Above)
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
        // Balanced groups stay groups, and nothing recurses: reading, matching,
        // comparing, cloning, summarizing and dropping all run on the heap.
        let query = Query::parse(&format!("{}alpha{}", "(".repeat(n), ")".repeat(n)));
        assert!(!query.is_empty());
        assert!(!query.has_expression());
        assert_eq!(query, query.clone());
        assert_eq!(query.summary().len(), 2 * n + "alpha".len());
        let path = vault_path("alpha.md");
        let facts = FileFacts { path: &path, text: Some("alpha"), tags: &[] };
        assert!(query.matches(&facts));
        // Unclosed operators and brackets are read as one word.
        let scoped = Query::parse(&format!("{}alpha", "path:".repeat(n)));
        assert!(!scoped.is_empty());
        assert!(scoped.summary().contains("alpha"));
        assert_eq!(scoped.explain().len(), n + 1);
        for text in [format!("{}alpha", "-(".repeat(n)), format!("{}alpha", "[a:".repeat(n))] {
            let query = Query::parse(&text);
            assert!(!query.is_empty());
            assert!(query.summary().contains("alpha"));
            assert_eq!(query.explain().len(), 1);
        }
        // Inside a group a group stays a group.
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
