//! What a snippet says about the elements of a note: the colour, the
//! background, the font, the size, the weight, the alignment, the spacing, the
//! borders, the radius and the opacity of a heading, a paragraph, a list, a
//! task, a link, a tag, a code block, a quote, a callout, a table, an embed, a
//! picture, a highlight or a property — and the words a `::before` or `::after`
//! puts in front of it.
//!
//! A note is not a document of elements Olivine builds: it is drawn from its
//! Markdown. So the reader here does not match a whole tree; it answers, for
//! one element named by the chain of the elements around it, what a snippet
//! asks for. Every rule that Olivine can read is applied; every rule it cannot
//! is kept with the line it starts on, so that the row of the snippet can say
//! how many apply and which do not.

use gpui::Hsla;

use super::parse::{Declarations, Sheet};
use super::variables::{self, Variables};
use crate::theme::Theme;

/// The width a note's text is laid out at, for a rule that says `100%` of it,
/// and the sizes `em` and `rem` grow from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures {
    /// The text size of the note, the `em` of a rule.
    pub font: f32,
    /// The text size of the window, the `rem` of a rule.
    pub root: f32,
    /// The width of the column the note is drawn in, the `100%` of a rule.
    pub width: f32,
}

impl Default for Measures {
    fn default() -> Self {
        Self { font: 16., root: 16., width: 640. }
    }
}

/// An element of a note, as a selector names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Node {
    tag: String,
    classes: Vec<String>,
    attrs: Vec<(String, String)>,
}

impl Node {
    /// An element with its tag name: `h1`, `p`, `blockquote`, `table`.
    pub fn new(tag: &str) -> Self {
        Self { tag: tag.to_ascii_lowercase(), classes: Vec::new(), attrs: Vec::new() }
    }

    /// The same element carrying a class of Obsidian, such as `callout`.
    pub fn class(mut self, class: &str) -> Self {
        self.classes.push(class.to_ascii_lowercase());
        self
    }

    /// The same element carrying several classes.
    pub fn classes(mut self, classes: &[&str]) -> Self {
        for class in classes {
            self.classes.push(class.to_ascii_lowercase());
        }
        self
    }

    /// The same element with an attribute, such as `data-callout="warning"`.
    pub fn attr(mut self, name: &str, value: &str) -> Self {
        self.attrs.push((name.to_ascii_lowercase(), value.to_owned()));
        self
    }

    /// The name of the element.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Whether the element carries a class.
    pub fn has_class(&self, class: &str) -> bool {
        self.classes.iter().any(|own| own.eq_ignore_ascii_case(class))
    }
}

/// The side of the text a rule aligns to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    /// The alignment a `text-align` names.
    pub fn of(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "left" | "start" => Self::Left,
            "center" | "middle" => Self::Center,
            "right" | "end" => Self::Right,
            "justify" => Self::Justify,
            _ => return None,
        })
    }
}

/// A border a snippet asks for, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Border {
    pub width: Option<f32>,
    pub colour: Option<Hsla>,
    /// Whether it is drawn: `solid` yes, `none` no.
    pub drawn: Option<bool>,
}

impl Border {
    fn merge(&mut self, other: Self) {
        if other.width.is_some() {
            self.width = other.width;
        }
        if other.colour.is_some() {
            self.colour = other.colour;
        }
        if other.drawn.is_some() {
            self.drawn = other.drawn;
        }
    }
}

/// The words a `::before` or `::after` puts in front of an element, and how
/// they look.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoration {
    pub text: String,
    pub colour: Option<Hsla>,
    pub background: Option<Hsla>,
}

/// What a snippet says about one element. Every field that is `None` is a
/// property the snippet leaves alone, and the note keeps drawing it its way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub colour: Option<Hsla>,
    pub background: Option<Hsla>,
    pub font: Option<String>,
    /// The text size, in pixels.
    pub size: Option<f32>,
    /// The weight, 100 to 900.
    pub weight: Option<u16>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub align: Option<Align>,
    /// The distance between lines, in pixels.
    pub spacing: Option<f32>,
    /// Top, right, bottom, left, in pixels.
    pub padding: Option<[f32; 4]>,
    pub margin: Option<[f32; 4]>,
    pub border: Option<Border>,
    pub radius: Option<f32>,
    pub opacity: Option<f32>,
    /// Whether the element is drawn at all: `display: none`.
    pub hidden: Option<bool>,
    pub before: Option<Decoration>,
    pub after: Option<Decoration>,
}

impl Style {
    /// Whether the snippet says nothing about this element.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The snippet's words here, over what was said before it.
    pub fn merge(&mut self, other: &Self) {
        if other.colour.is_some() {
            self.colour = other.colour;
        }
        if other.background.is_some() {
            self.background = other.background;
        }
        if other.font.is_some() {
            self.font = other.font.clone();
        }
        if other.size.is_some() {
            self.size = other.size;
        }
        if other.weight.is_some() {
            self.weight = other.weight;
        }
        if other.italic.is_some() {
            self.italic = other.italic;
        }
        if other.underline.is_some() {
            self.underline = other.underline;
        }
        if other.strike.is_some() {
            self.strike = other.strike;
        }
        if other.align.is_some() {
            self.align = other.align;
        }
        if other.spacing.is_some() {
            self.spacing = other.spacing;
        }
        if other.padding.is_some() {
            self.padding = other.padding;
        }
        if other.margin.is_some() {
            self.margin = other.margin;
        }
        if other.radius.is_some() {
            self.radius = other.radius;
        }
        if other.opacity.is_some() {
            self.opacity = other.opacity;
        }
        if other.hidden.is_some() {
            self.hidden = other.hidden;
        }
        if let Some(border) = other.border {
            self.border.get_or_insert_with(Border::default).merge(border);
        }
        if other.before.is_some() {
            self.before = other.before.clone();
        }
        if other.after.is_some() {
            self.after = other.after.clone();
        }
    }
}

/// A rule of a snippet that Olivine cannot read, with the line it starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmatched {
    /// The line of the file, counting from 1.
    pub line: usize,
    /// The selectors of the rule, as they were written.
    pub text: String,
}

impl std::fmt::Display for Unmatched {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.text)
    }
}

/// The rules of one snippet, read once: what applies to a note, and what does
/// not.
#[derive(Clone, Debug, Default)]
pub struct Note {
    rules: Vec<Vec<Piece>>,
    variables: Variables,
    unmatched: Vec<Unmatched>,
    applied: usize,
}

impl Note {
    /// Reads the sheet of a snippet against the theme on screen. `print` reads
    /// it as the export of a note does, where `@media print` holds.
    pub fn read(sheet: &Sheet, theme: &Theme, print: bool) -> Self {
        Self::read_at(sheet, theme, print, Measures::default())
    }

    /// Reads the sheet with the sizes of the note it will be drawn in.
    pub fn read_at(sheet: &Sheet, theme: &Theme, print: bool, measures: Measures) -> Self {
        let variables = variables::collect(sheet, theme);
        let dark = theme.appearance == crate::theme::Appearance::Dark;
        let mut note = Self { rules: Vec::new(), variables, unmatched: Vec::new(), applied: 0 };
        for rule in sheet.rules(print) {
            let read = rule.selectors.iter().map(|text| selector(text)).collect::<Option<Vec<_>>>();
            let (patch, content) = properties(&rule.declarations, &note.variables, measures);
            // A rule may set only variables, which no property carries.
            let sets_variable = rule.declarations.iter().any(|(name, _)| name.starts_with("--"))
                && rule.selectors.iter().any(|selector| variables::scene(selector, dark));
            let Some(steps) = read else {
                if sets_variable {
                    note.applied = note.applied.saturating_add(1);
                } else {
                    note.unmatched.push(Unmatched { line: rule.line, text: rule.selectors.join(", ") });
                }
                continue;
            };
            let mut pieces = Vec::new();
            for step in steps {
                let mut patch = patch.clone();
                let drawn = match (step.pseudo, content.as_deref()) {
                    (Some(pseudo), Some(text)) => {
                        let decoration =
                            Decoration { text: text.to_owned(), colour: patch.colour, background: patch.background };
                        patch.colour = None;
                        patch.background = None;
                        match pseudo {
                            Pseudo::Before => patch.before = Some(decoration),
                            Pseudo::After => patch.after = Some(decoration),
                        }
                        true
                    }
                    _ => !patch.is_empty(),
                };
                if drawn {
                    pieces.push(Piece { chain: step.chain, patch });
                }
            }
            if pieces.is_empty() && sets_variable {
                note.applied = note.applied.saturating_add(1);
            } else if pieces.is_empty() {
                note.unmatched.push(Unmatched { line: rule.line, text: rule.selectors.join(", ") });
            } else {
                note.applied = note.applied.saturating_add(1);
                note.rules.push(pieces);
            }
        }
        note
    }

    /// What the snippet says about one element, given the elements around it:
    /// the document first, the element itself last.
    pub fn style(&self, chain: &[Node]) -> Style {
        let mut style = Style::default();
        for rule in &self.rules {
            for piece in rule {
                if matches(&piece.chain, chain) {
                    style.merge(&piece.patch);
                }
            }
        }
        style
    }

    /// Adds the rules of another snippet after these, for a note drawn under
    /// more than one: the variables of the later file win. Each file reports
    /// its own rules that do not apply, so those are not carried over.
    pub fn merge(&mut self, other: &Self) {
        self.rules.extend(other.rules.iter().cloned());
        self.variables.extend(other.variables.iter().map(|(name, value)| (name.clone(), value.clone())));
        self.applied = self.applied.saturating_add(other.applied);
    }

    /// How many rules of the snippet apply to a note.
    pub fn applied(&self) -> usize {
        self.applied
    }

    /// The rules that do not apply, each with its line.
    pub fn unmatched(&self) -> &[Unmatched] {
        &self.unmatched
    }

    /// The variables the snippet set for the whole document.
    pub fn variables(&self) -> &Variables {
        &self.variables
    }
}

/// One selector of a rule, with what it says.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    chain: Vec<(Combinator, Compound)>,
    patch: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pseudo {
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq)]
struct Step {
    chain: Vec<(Combinator, Compound)>,
    pseudo: Option<Pseudo>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Compound {
    tag: Option<String>,
    classes: Vec<String>,
    attrs: Vec<Attr>,
}

#[derive(Clone, Debug, PartialEq)]
enum Attr {
    Present(String),
    Equals(String, String),
    Contains(String, String),
    StartsWith(String, String),
    EndsWith(String, String),
    Word(String, String),
}

impl Attr {
    fn matches(&self, node: &Node) -> bool {
        let (name, wanted) = match self {
            Self::Present(name) => {
                return node.attrs.iter().any(|(own, _)| own.eq_ignore_ascii_case(name));
            }
            Self::Equals(name, wanted)
            | Self::Contains(name, wanted)
            | Self::StartsWith(name, wanted)
            | Self::EndsWith(name, wanted)
            | Self::Word(name, wanted) => (name, wanted),
        };
        node.attrs.iter().filter(|(own, _)| own.eq_ignore_ascii_case(name)).any(|(_, own)| match self {
            Self::Present(_) => true,
            Self::Equals(..) => own.eq_ignore_ascii_case(wanted),
            Self::Contains(..) => value_contains(own, wanted),
            Self::StartsWith(..) => value_starts_with(own, wanted),
            Self::EndsWith(..) => value_ends_with(own, wanted),
            Self::Word(..) => value_is_a_word(own, wanted),
        })
    }
}

fn value_contains(own: &str, wanted: &str) -> bool {
    own.to_ascii_lowercase().contains(&wanted.to_ascii_lowercase())
}

fn value_starts_with(own: &str, wanted: &str) -> bool {
    own.to_ascii_lowercase().starts_with(&wanted.to_ascii_lowercase())
}

fn value_ends_with(own: &str, wanted: &str) -> bool {
    own.to_ascii_lowercase().ends_with(&wanted.to_ascii_lowercase())
}

fn value_is_a_word(own: &str, wanted: &str) -> bool {
    own.split_whitespace().any(|word| word.eq_ignore_ascii_case(wanted))
}

impl Compound {
    fn matches(&self, node: &Node) -> bool {
        if let Some(tag) = &self.tag {
            if !tag.eq_ignore_ascii_case(node.tag()) {
                return false;
            }
        }
        if !self.classes.iter().all(|class| node.has_class(class)) {
            return false;
        }
        self.attrs.iter().all(|attr| attr.matches(node))
    }
}

/// Whether the last element of a chain matches the last compound of a
/// selector, and the elements around it the compounds before.
fn matches(chain: &[(Combinator, Compound)], nodes: &[Node]) -> bool {
    let Some((step, rest)) = chain.split_last() else {
        return false;
    };
    let Some((node, ancestors)) = nodes.split_last() else {
        return false;
    };
    step.1.matches(node) && ascends(rest, &step.0, ancestors)
}

fn ascends(chain: &[(Combinator, Compound)], combinator: &Combinator, ancestors: &[Node]) -> bool {
    let Some((step, rest)) = chain.split_last() else {
        return true;
    };
    match combinator {
        Combinator::Child => {
            let Some((node, above)) = ancestors.split_last() else {
                return false;
            };
            step.1.matches(node) && ascends(rest, &step.0, above)
        }
        Combinator::Descendant => (0..ancestors.len()).rev().any(|at| {
            let (above, here) = ancestors.split_at(at);
            here.first().is_some_and(|node| step.1.matches(node)) && ascends(rest, &step.0, above)
        }),
    }
}

/// A selector as written: `body.theme-dark .callout[data-callout="warning"] h2`.
fn selector(text: &str) -> Option<Step> {
    let mut chain = Vec::new();
    let mut pseudo = None;
    let mut combinator = Combinator::Descendant;
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    for (at, ch) in text.char_indices() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            continue;
        }
        if start.is_none() && depth == 0 && !ch.is_whitespace() && ch != '>' {
            start = Some(at);
        }
        match ch {
            '"' | '\'' if depth > 0 => quote = Some(ch),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' => depth = depth.saturating_sub(1),
            '>' if depth == 0 => {
                // `a >b`: the space before the child carries no element of its own.
                let Some(from) = start.take() else {
                    combinator = Combinator::Child;
                    continue;
                };
                let word = text.get(from..at)?.trim();
                if !word.is_empty() {
                    push_word(word, combinator, &mut chain, &mut pseudo)?;
                }
                combinator = Combinator::Child;
            }
            ch if ch.is_whitespace() && depth == 0 => {
                if let Some(from) = start.take() {
                    let word = text.get(from..at)?.trim();
                    if word.is_empty() {
                        continue;
                    }
                    push_word(word, combinator, &mut chain, &mut pseudo)?;
                    combinator = Combinator::Descendant;
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(at);
                }
            }
        }
    }
    if let Some(from) = start {
        let word = text.get(from..)?.trim();
        if !word.is_empty() {
            push_word(word, combinator, &mut chain, &mut pseudo)?;
        }
    }
    if chain.is_empty() {
        return None;
    }
    Some(Step { chain, pseudo })
}

/// Adds one word of a selector to `chain`, and keeps the pseudo-element it ends
/// in: `h1::before` is the element `h1`, before which the rule puts its words.
fn push_word(
    word: &str,
    combinator: Combinator,
    chain: &mut Vec<(Combinator, Compound)>,
    pseudo: &mut Option<Pseudo>,
) -> Option<()> {
    let (head, found) = split_pseudo(word)?;
    if let Some(found) = found {
        *pseudo = Some(found);
    }
    // A pseudo-element alone names nothing an element chain can be asked
    // about: `::before` without a tag or a class in front is not read.
    let head = head?;
    chain.push((combinator, compound(head)?));
    Some(())
}

/// A word of a selector split from the pseudo-element it ends in: `h1::before`
/// is the element `h1` before which the rule puts its words. A pseudo-class,
/// `h1:hover`, has no element either: `None`.
fn split_pseudo(word: &str) -> Option<(Option<&str>, Option<Pseudo>)> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    for (at, ch) in word.char_indices() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' if depth > 0 => quote = Some(ch),
            '[' | '(' => depth = depth.saturating_add(1),
            ']' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => {
                let head = word.get(..at)?;
                let pseudo = pseudo_word(word.get(at..)?)?;
                let head = if head.is_empty() { None } else { Some(head) };
                return Some((head, pseudo));
            }
            _ => {}
        }
    }
    Some((Some(word), None))
}

/// A pseudo-element, `::before` or `::after`. A pseudo-class — `:hover` — is
/// something a note drawn natively has no counterpart for.
fn pseudo_word(word: &str) -> Option<Option<Pseudo>> {
    let Some(name) = word.strip_prefix(':') else {
        return Some(None);
    };
    Some(Some(match name.to_ascii_lowercase().trim_start_matches(':') {
        "before" => Pseudo::Before,
        "after" => Pseudo::After,
        _ => return None,
    }))
}

/// One compound of a selector: a tag, classes and attributes.
fn compound(text: &str) -> Option<Compound> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut compound = Compound::default();
    let mut at = 0usize;
    let mut tag_seen = false;
    while let Some(rest) = text.get(at..) {
        let Some(ch) = rest.chars().next() else { break };
        match ch {
            '*' => at = at.saturating_add(1),
            '.' => {
                let (name, next) = run_at(text, at.saturating_add(1))?;
                compound.classes.push(name.to_ascii_lowercase());
                at = next;
            }
            '[' => {
                let close = bracket_end(text, at)?;
                compound.attrs.push(attribute(text.get(at.saturating_add(1)..close)?)?);
                at = close.saturating_add(1);
            }
            ':' => return None,
            ch if ch.is_ascii_alphanumeric() || ch == '-' => {
                if tag_seen {
                    return None;
                }
                let (name, next) = run_at(text, at)?;
                compound.tag = Some(name.to_ascii_lowercase());
                tag_seen = true;
                at = next;
            }
            _ => return None,
        }
    }
    Some(compound)
}

/// A name and where it ends: letters, digits, `-` and `_`.
fn run_at(text: &str, from: usize) -> Option<(&str, usize)> {
    let rest = text.get(from..)?;
    let length = rest.find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')).unwrap_or(rest.len());
    if length == 0 {
        return None;
    }
    Some((rest.get(..length)?, from.saturating_add(length)))
}

/// The index of the `]` that closes the bracket at `from`, a quoted `]` in a
/// value aside.
fn bracket_end(text: &str, from: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, ch) in text.char_indices() {
        if at <= from {
            continue;
        }
        match quote {
            Some(open) => {
                if ch == open {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                ']' => return Some(at),
                _ => {}
            },
        }
    }
    None
}

/// The inside of `[…]`: `data-callout`, `data-callout="warning"`,
/// `alt*="photo"`, `alt^="a"`, `alt$="z"`, `class~="tag"`.
fn attribute(inner: &str) -> Option<Attr> {
    let (head, value) = match inner.split_once('=') {
        Some((head, value)) => (head.trim(), Some(unquote(value.trim()))),
        None => (inner.trim(), None),
    };
    let (name, mark) = match head.chars().last() {
        Some(mark @ ('*' | '^' | '$' | '~' | '|')) => (head.trim_end_matches(mark).trim(), Some(mark)),
        _ => (head, None),
    };
    if name.is_empty() || !name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':')) {
        return None;
    }
    let name = name.to_ascii_lowercase();
    Some(match (mark, value) {
        (None, None) => Attr::Present(name),
        (None, Some(value)) => Attr::Equals(name, value),
        (Some('*'), Some(value)) => Attr::Contains(name, value),
        (Some('^'), Some(value)) => Attr::StartsWith(name, value),
        (Some('$'), Some(value)) => Attr::EndsWith(name, value),
        (Some('~'), Some(value)) => Attr::Word(name, value),
        _ => return None,
    })
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner.to_owned();
        }
    }
    value.to_owned()
}

/// The properties of one block that Olivine draws, and the words of its
/// `content`, which a pseudo-element turns into a decoration.
fn properties(declarations: &Declarations, variables: &Variables, measures: Measures) -> (Style, Option<String>) {
    let mut style = Style::default();
    let mut content = None;
    // The element's own text size is what its `em` means.
    let mut font = measures.font;
    if let Some(value) = declarations.get("font-size") {
        if let Some(size) = px(value, variables, measures, measures.font) {
            let size = size.clamp(0., 400.);
            style.size = Some(size);
            font = size;
        }
    }
    for (name, value) in declarations.iter() {
        match name {
            "color" => style.colour = variables::colour_of(value, variables),
            "background" | "background-color" => style.background = variables::colour_of(value, variables),
            "font-family" => style.font = family(value),
            "font-weight" => style.weight = weight(value),
            "font-style" => match value.trim().to_ascii_lowercase().as_str() {
                "italic" | "oblique" => style.italic = Some(true),
                "normal" => style.italic = Some(false),
                _ => {}
            },
            "text-decoration" | "text-decoration-line" => {
                let lower = value.to_ascii_lowercase();
                if lower.contains("none") {
                    style.underline = Some(false);
                    style.strike = Some(false);
                } else {
                    if lower.contains("underline") {
                        style.underline = Some(true);
                    }
                    if lower.contains("line-through") {
                        style.strike = Some(true);
                    }
                }
            }
            "text-align" | "text-alignment" => style.align = Align::of(value),
            "line-height" => style.spacing = line_height(value, variables, measures, font),
            "margin" => style.margin = four(value, measures, font),
            "padding" => style.padding = four(value, measures, font),
            "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
                let side = side_of(name, "margin").unwrap_or(0);
                set_side(&mut style.margin, side, value, variables, measures, font);
            }
            "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
                let side = side_of(name, "padding").unwrap_or(0);
                set_side(&mut style.padding, side, value, variables, measures, font);
            }
            "border" => style.border = Some(border(value, measures, font)),
            "border-width" | "border-color" | "border-style" => {
                let mut found = style.border.unwrap_or_default();
                match name {
                    "border-width" => found.width = px(value, variables, measures, font),
                    "border-color" => found.colour = variables::colour_of(value, variables),
                    _ => found.drawn = drawn_style(value),
                }
                style.border = Some(found);
            }
            "border-radius" => {
                style.radius = value.split_whitespace().next().and_then(|one| px(one, variables, measures, font))
            }
            "opacity" => style.opacity = variables::number_of(value, variables).map(|number| number.clamp(0., 1.)),
            "display" => {
                if value.trim().eq_ignore_ascii_case("none") {
                    style.hidden = Some(true);
                }
            }
            "content" => content = words(value),
            _ => {}
        }
    }
    (style, content)
}

/// The four sides of a `margin` or a `padding`, in pixels.
fn four(value: &str, measures: Measures, font: f32) -> Option<[f32; 4]> {
    let found = super::length::sides(value)?;
    let mut sides = [0.; 4];
    for (side, length) in found.iter().enumerate() {
        let at = sides.get_mut(side)?;
        *at = length.px(font, measures.root, measures.width)?;
    }
    Some(sides)
}

/// The index of `margin-top` and the like among the four sides.
fn side_of(name: &str, prefix: &str) -> Option<usize> {
    Some(match name.strip_prefix(prefix)?.trim_start_matches('-') {
        "top" => 0,
        "right" => 1,
        "bottom" => 2,
        "left" => 3,
        _ => return None,
    })
}

fn set_side(
    sides: &mut Option<[f32; 4]>,
    side: usize,
    value: &str,
    variables: &Variables,
    measures: Measures,
    font: f32,
) {
    let Some(found) = px(value, variables, measures, font) else {
        return;
    };
    let mut four = sides.unwrap_or([0.; 4]);
    if let Some(at) = four.get_mut(side) {
        *at = found;
    }
    *sides = Some(four);
}

fn border(value: &str, measures: Measures, font: f32) -> Border {
    let mut found = Border::default();
    let Some((width, drawn, colour)) = super::length::border(value) else {
        return found;
    };
    if let Some(width) = width.and_then(|width| width.px(font, measures.root, measures.width)) {
        found.width = Some(width);
    }
    if let Some(drawn) = drawn {
        found.drawn = Some(drawn);
    }
    if let Some(colour) = colour {
        found.colour = Some(colour);
    }
    found
}

fn drawn_style(value: &str) -> Option<bool> {
    Some(!matches!(value.trim().to_ascii_lowercase().as_str(), "none" | "hidden"))
}

/// The distance between lines: a number of lines, or a length in pixels.
fn line_height(value: &str, variables: &Variables, measures: Measures, font: f32) -> Option<f32> {
    let value = variables::expand(value, variables);
    let value = value.trim();
    if value.ends_with('%') {
        return variables::number_of(value, variables).map(|share| share * font);
    }
    if value.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
        return variables::number_of(value, variables).map(|lines| lines * font);
    }
    px(value, variables, measures, font)
}

/// The weight of a `font-weight`: a name or a number.
fn weight(value: &str) -> Option<u16> {
    let value = value.trim().to_ascii_lowercase();
    Some(match value.as_str() {
        "normal" => 400,
        "bold" => 700,
        _ => value.parse::<u16>().ok().filter(|weight| (1..=1000).contains(weight))?,
    })
}

/// The first family of a `font-family`, its quotes aside.
fn family(value: &str) -> Option<String> {
    let first = families(value).into_iter().next()?;
    let name = unquote(first);
    if name.is_empty() {
        return None;
    }
    Some(name)
}

/// The families of a `font-family`, split on the commas that stand outside its
/// quotes and its brackets.
fn families(value: &str) -> Vec<&str> {
    let mut families = Vec::new();
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut start = 0usize;
    for (at, ch) in value.char_indices() {
        if let Some(open) = quote {
            if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth = depth.saturating_add(1),
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                if let Some(one) = value.get(start..at) {
                    families.push(one.trim());
                }
                start = at.saturating_add(1);
            }
            _ => {}
        }
    }
    if let Some(last) = value.get(start..) {
        families.push(last.trim());
    }
    families
}

/// The text of a `content`: its strings joined, its keywords aside.
fn words(value: &str) -> Option<String> {
    let mut text = String::new();
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    for (index, ch) in value.char_indices() {
        match quote {
            Some(open) => {
                if ch == open {
                    if let Some(from) = start.take() {
                        text.push_str(value.get(from..index)?);
                    }
                    quote = None;
                }
            }
            None => {
                if matches!(ch, '"' | '\'') {
                    quote = Some(ch);
                    start = Some(index.saturating_add(1));
                }
            }
        }
    }
    (!text.is_empty()).then_some(text)
}

/// A length in pixels, `em` of the element's own text size.
fn px(value: &str, variables: &Variables, measures: Measures, font: f32) -> Option<f32> {
    variables::length_of(value, variables, font, measures.root, measures.width)?.px(font, measures.root, measures.width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::parse::parse;

    fn note(css: &str) -> Note {
        Note::read(&parse(css), &Theme::dark(), false)
    }

    fn heading(css: &str) -> Style {
        note(css).style(&[Node::new("body"), Node::new("h2")])
    }

    #[test]
    fn a_selector_names_a_tag_a_class_and_an_attribute() {
        let css = "h2 { color: #ff0000 }\n.callout { color: #00ff00 }\n[data-callout=\"warning\"] { color: #0000ff }";
        let read = note(css);
        assert_eq!(read.applied(), 3, "{:?}", read.unmatched());
        assert_eq!(read.style(&[Node::new("h2")]).colour, Some(super::super::colour::colour("#ff0000").expect("red")));
        let callout = Node::new("div").class("callout").attr("data-callout", "warning");
        assert_eq!(read.style(&[callout]).colour, Some(super::super::colour::colour("#0000ff").expect("blue")));
    }

    #[test]
    fn an_element_inside_another_needs_the_one_around_it() {
        let read = note("blockquote p { color: #123456 }\nbody .callout h2 { font-weight: 700 }");
        assert_eq!(read.applied(), 2, "{:?}", read.unmatched());
        let quote = super::super::colour::colour("#123456").expect("the colour");
        assert_eq!(read.style(&[Node::new("blockquote"), Node::new("p")]).colour, Some(quote));
        assert_eq!(read.style(&[Node::new("p")]).colour, None);
        let callout = Node::new("div").class("callout");
        assert_eq!(read.style(&[Node::new("body"), callout.clone(), Node::new("h2")]).weight, Some(700));
        assert_eq!(read.style(&[callout, Node::new("h2")]).weight, None, "the body is named");
    }

    #[test]
    fn a_child_is_named_after_a_space_or_a_greater_than_sign() {
        let read = note("blockquote > p { color: #112233 }\nbody>h2 { font-weight: 800 }");
        assert_eq!(read.applied(), 2, "{:?}", read.unmatched());
        let colour = super::super::colour::colour("#112233").expect("the colour");
        assert_eq!(read.style(&[Node::new("blockquote"), Node::new("p")]).colour, Some(colour));
        assert_eq!(read.style(&[Node::new("div"), Node::new("p")]).colour, None, "`p` there is not in a quote");
        assert_eq!(read.style(&[Node::new("body"), Node::new("h2")]).weight, Some(800));
        assert_eq!(read.style(&[Node::new("article"), Node::new("h2")]).weight, None, "the body is named");
    }

    #[test]
    fn a_pseudo_element_keeps_the_element_it_is_put_on() {
        let read = note("blockquote > h2::after { content: \"!\"; color: #00ff00 }");
        assert_eq!(read.applied(), 1, "{:?}", read.unmatched());
        let style = read.style(&[Node::new("blockquote"), Node::new("h2")]);
        assert_eq!(style.after.expect("a decoration").text, "!");
        assert_eq!(style.colour, None, "the words are coloured, not the heading");
        assert_eq!(read.style(&[Node::new("h2")]).after, None, "the quote around it is named");
    }

    #[test]
    fn a_snippet_sets_the_look_of_a_heading() {
        let style = heading(
            "h2 { color: #abcdef; background: var(--background-primary); font-family: \"Iowan Old Style\", serif; \
             font-size: 1.5em; font-weight: 600; font-style: italic; text-decoration: underline; text-align: center; \
             line-height: 1.5; margin: 4px 8px; padding-top: 2px; border: 1px solid #ff0000; border-radius: 6px; \
             opacity: 0.9 }",
        );
        assert_eq!(style.colour, super::super::colour::colour("#abcdef"));
        assert_eq!(style.background, Some(Theme::dark().background));
        assert_eq!(style.font.as_deref(), Some("Iowan Old Style"));
        assert_eq!(style.size, Some(24.));
        assert_eq!(style.weight, Some(600));
        assert_eq!(style.italic, Some(true));
        assert_eq!(style.underline, Some(true));
        assert_eq!(style.align, Some(Align::Center));
        assert_eq!(style.spacing, Some(36.));
        assert_eq!(style.margin, Some([4., 8., 4., 8.]));
        assert_eq!(style.padding, Some([2., 0., 0., 0.]));
        let border = style.border.expect("a border");
        assert_eq!(border.width, Some(1.));
        assert_eq!(border.drawn, Some(true));
        assert!(border.colour.is_some());
        assert_eq!(style.radius, Some(6.));
        assert_eq!(style.opacity, Some(0.9));
    }

    #[test]
    fn a_pseudo_element_puts_its_words_in_front_of_the_element() {
        // The pilcrow of a heading, as a snippet writes it: CSS has no `\u{…}`
        // escape, so the words are the characters themselves.
        let read = note("h1::before { content: \"¶ \"; color: #ff8800 }");
        assert_eq!(read.applied(), 1, "{:?}", read.unmatched());
        let style = read.style(&[Node::new("h1")]);
        let decoration = style.before.expect("a decoration");
        assert_eq!(decoration.text, "\u{00b6} ");
        assert_eq!(style.colour, None, "the words are coloured, not the heading");
        assert_eq!(read.style(&[Node::new("h2")]).before, None);
    }

    #[test]
    fn a_rule_olivine_cannot_read_is_kept_with_its_line() {
        let read = note("h1 { color: #ffffff }\nh1:hover { color: #000000 }\n.workspace-leaf { color: #000000 }");
        assert_eq!(read.applied(), 2, "{:?}", read.unmatched());
        let lines = read.unmatched().iter().map(|rule| rule.line).collect::<Vec<_>>();
        assert_eq!(lines, [2], "`h1:hover` is a pseudo-class, which a note drawn from Markdown has no state for");
        assert_eq!(read.style(&[Node::new("h1")]).colour, super::super::colour::colour("#ffffff"));
        assert_eq!(
            read.style(&[Node::new("h1").class("workspace-leaf")]).colour,
            super::super::colour::colour("#000000")
        );
    }

    #[test]
    fn print_rules_hold_in_the_export_only() {
        let sheet = parse("h1 { color: #111111 }\n@media print { h1 { color: #222222 } }");
        let screen = Note::read(&sheet, &Theme::dark(), false);
        let paper = Note::read(&sheet, &Theme::dark(), true);
        assert_eq!(screen.style(&[Node::new("h1")]).colour, super::super::colour::colour("#111111"));
        assert_eq!(paper.style(&[Node::new("h1")]).colour, super::super::colour::colour("#222222"));
        assert_eq!(paper.applied(), 2);
    }

    #[test]
    fn a_variable_rule_applies_without_a_property() {
        let read = note(":root { --my-colour: #101010 }\nh1 { color: var(--my-colour) }");
        assert_eq!(read.applied(), 2);
        assert!(read.unmatched().is_empty());
        assert_eq!(read.style(&[Node::new("h1")]).colour, super::super::colour::colour("#101010"));
    }

    #[test]
    fn display_none_hides_and_the_other_values_say_nothing() {
        assert_eq!(heading("h2 { display: none }").hidden, Some(true));
        assert_eq!(heading("h2 { display: block }").hidden, None);
    }
}
