//! The inline elements of one line: how each byte is drawn, and what Live
//! Preview leaves out of it.
//!
//! A span of the Markdown syntax becomes a [`Face`]: the font weight and slant,
//! a strike, an underline, the monospace family and the colour. The faces of a
//! line are cut into runs that add up to the whole line, so the text system gets
//! a run for every byte it draws.

#[cfg(test)]
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

use gpui::{Hsla, StrikethroughStyle, TextRun, UnderlineStyle, px};
use olivin_markdown::syntax::{Line, LineKind, Span, SpanKind, Syntax};
use olivin_ui::{Hue, MarkdownColours};

use crate::blocks::{Caret, Patch, callout, embed};
use crate::display::Piece;
use crate::layout::Style;

/// The colour an element is drawn with, from the theme the editor was given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    /// Body text.
    #[default]
    Body,
    /// Front matter, math and a quote.
    Muted,
    /// The syntax of the note, list markers, HTML and block ids.
    Faint,
    /// Links, tags and footnote references.
    Accent,
    Error,
    Invisible,
    /// A colour of the theme's palette: the title and the icon of a callout.
    Hue(Hue),
    /// A role of Markdown, the `md…` colours of a theme file.
    Markdown(MarkdownRole),
    Rgb(u32),
    /// A colour a CSS snippet asks for, with its alpha.
    Colour(Hsla),
}

/// A role of Markdown in a theme file, the `md…` colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkdownRole {
    /// The text of a heading.
    Heading,
    /// A link.
    Link,
    /// The address of a link.
    LinkUrl,
    /// Inline code.
    Code,
    /// The text of a code block that has no language.
    CodeBlock,
    /// The text of a quote.
    Quote,
    /// A horizontal rule.
    Hr,
    /// The dot of a list item.
    ListBullet,
}

impl MarkdownRole {
    /// The colour of this role in `markdown`.
    pub fn colour(self, markdown: MarkdownColours) -> Hsla {
        match self {
            MarkdownRole::Heading => markdown.heading,
            MarkdownRole::Link => markdown.link,
            MarkdownRole::LinkUrl => markdown.link_url,
            MarkdownRole::Code => markdown.code,
            MarkdownRole::CodeBlock => markdown.code_block,
            MarkdownRole::Quote => markdown.quote,
            MarkdownRole::Hr => markdown.hr,
            MarkdownRole::ListBullet => markdown.list_bullet,
        }
    }
}

impl Tone {
    /// The colour of this tone in `style`.
    pub fn colour(self, style: &Style) -> Hsla {
        match self {
            Tone::Body => style.color,
            Tone::Muted => style.muted,
            Tone::Faint => style.faint,
            Tone::Accent => style.accent_text,
            Tone::Error => style.error,
            Tone::Invisible => gpui::transparent_black(),
            Tone::Hue(hue) => style.hue(hue),
            Tone::Markdown(role) => role.colour(style.markdown),
            Tone::Rgb(rgb) => gpui::rgb(rgb).into(),
            Tone::Colour(colour) => colour,
        }
    }
}

/// How the characters of one element are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Face {
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
    pub underline: bool,
    pub mono: bool,
    pub small: bool,
    pub tone: Tone,
}

impl Face {
    /// A face in `tone`, drawn as body text otherwise.
    pub fn tone(tone: Tone) -> Self {
        Self { tone, ..Self::default() }
    }

    pub fn bold() -> Self {
        Self { bold: true, ..Self::default() }
    }

    pub fn italic() -> Self {
        Self { italic: true, ..Self::default() }
    }

    pub fn struck() -> Self {
        Self { struck: true, ..Self::default() }
    }

    pub fn mono(tone: Tone) -> Self {
        Self { mono: true, tone, ..Self::default() }
    }

    pub fn accent() -> Self {
        Self { underline: true, tone: Tone::Accent, ..Self::default() }
    }

    /// A link: underlined, in the `mdLink` colour of the theme.
    pub fn link() -> Self {
        Self { underline: true, tone: Tone::Markdown(MarkdownRole::Link), ..Self::default() }
    }

    /// `self` drawn around `inner`: either one makes the text bold, and the
    /// inner colour wins unless it is the body colour.
    pub fn over(self, inner: Self) -> Self {
        Self {
            bold: self.bold || inner.bold,
            italic: self.italic || inner.italic,
            struck: self.struck || inner.struck,
            underline: self.underline || inner.underline,
            mono: self.mono || inner.mono,
            small: self.small || inner.small,
            tone: if inner.tone == Tone::Body { self.tone } else { inner.tone },
        }
    }

    /// The face of a span of the syntax.
    pub fn of(kind: &SpanKind) -> Self {
        match kind {
            SpanKind::Strong => Self::bold(),
            SpanKind::Emphasis => Self::italic(),
            SpanKind::Strikethrough => Self::struck(),
            SpanKind::Code => Self::mono(Tone::Markdown(MarkdownRole::Code)),
            SpanKind::Math => Self::mono(Tone::Muted),
            SpanKind::Link { .. } | SpanKind::Image { .. } => Self::link(),
            SpanKind::FootnoteRef | SpanKind::Tag => Self::tone(Tone::Accent),
            SpanKind::Comment | SpanKind::BlockId | SpanKind::Markup | SpanKind::Info => Self::tone(Tone::Faint),
            SpanKind::Html => Self::mono(Tone::Faint),
            SpanKind::Shown(_) | SpanKind::Highlight => Self::default(),
        }
    }
}

/// The face of every span of `line`, in source offsets.
pub fn faces(syntax: &Syntax, line: &Line) -> Vec<(Range<usize>, Face)> {
    let all = spans(syntax, line).collect::<Vec<_>>();
    let enclosing = elements(&all);
    all.iter().enumerate().map(|(at, span)| (span.range.clone(), face_at(&all, &enclosing, at))).collect()
}

/// The face of the span at `at` of `line`, by the order of its spans.
pub fn face(syntax: &Syntax, line: &Line, at: usize) -> Face {
    let all = spans(syntax, line).collect::<Vec<_>>();
    face_at(&all, &elements(&all), at)
}

/// The face of one span, given the innermost element around each span of the
/// line.
fn face_at(all: &[&Span], enclosing: &[Option<usize>], at: usize) -> Face {
    let Some(span) = all.get(at).copied() else { return Face::default() };
    let element = enclosing.get(at).copied().flatten().and_then(|at| all.get(at).copied());
    match element {
        // A link is drawn as its text, and the address it goes to is drawn too:
        // the syntax that writes that address wears the colour of an address.
        Some(element)
            if matches!(span.kind, SpanKind::Markup)
                && matches!(element.kind, SpanKind::Link { url: Some(_) })
                && span.range.start > element.range.start =>
        {
            Face::tone(Tone::Markdown(MarkdownRole::LinkUrl))
        }
        _ => Face::of(&span.kind),
    }
}

/// The patches of every span of `line` that is drawn on a background.
pub fn patches(syntax: &Syntax, line: &Line) -> Vec<(Range<usize>, Patch)> {
    spans(syntax, line)
        .filter_map(|span| {
            let patch = match span.kind {
                SpanKind::Code => Patch::Code,
                SpanKind::Tag => Patch::Tag,
                SpanKind::Highlight => Patch::Highlight,
                _ => return None,
            };
            Some((span.range.clone(), patch))
        })
        .collect()
}

/// What Live Preview leaves out or draws as other text, in source offsets: the
/// syntax of an element the caret is not in, and the text an element stands for.
pub fn pieces(syntax: &Syntax, line: &Line, caret: &Caret<'_>) -> Vec<Piece> {
    let hides = spans(syntax, line)
        .any(|span| matches!(span.kind, SpanKind::Markup | SpanKind::Shown(_) | SpanKind::Image { .. }));
    if !hides {
        return Vec::new();
    }
    let all = spans(syntax, line).collect::<Vec<_>>();
    pieces_of(&all, &elements(&all), line, caret)
}

/// [`pieces`], for spans already looked up and the innermost element of each.
fn pieces_of(all: &[&Span], enclosing: &[Option<usize>], line: &Line, caret: &Caret<'_>) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for (index, span) in all.iter().enumerate() {
        let element = enclosing.get(index).copied().flatten().and_then(|at| all.get(at).copied());
        match &span.kind {
            SpanKind::Markup => {
                // A rule and the underline of a setext heading are the block's own
                // characters: the block hides them whole (rule 3), not one by one.
                if matches!(line.kind, LineKind::HeadingUnderline(_) | LineKind::Rule) {
                    continue;
                }
                let shown = match element {
                    Some(element) => caret.touches(&element.range),
                    // A marker that belongs to no element is shown by rule 2.
                    None if matches!(line.kind, LineKind::Heading(_)) || callout::marker(line, span) => {
                        caret.touches(&line.range)
                    }
                    // Any other syntax (`\*`, the backslash of a line break) by rule 1.
                    None => caret.touches(&span.range),
                };
                if !shown {
                    pieces.push(Piece { range: span.range.clone(), shown: None });
                }
            }
            // A footnote reference, a wiki link heading and an entity are drawn as
            // other text, and as their source while the caret is in the element.
            SpanKind::Shown(shown) => {
                let element = element.unwrap_or(span);
                if !caret.touches(&element.range) {
                    pieces.push(Piece { range: span.range.clone(), shown: Some(shown.clone()) });
                }
            }
            SpanKind::Image { .. } => {
                if !caret.touches(&span.range)
                    && let Some(piece) = embed::piece(span, line)
                {
                    pieces.push(piece);
                }
            }
            // A comment stays visible, in the faint colour (rule 5).
            _ => {}
        }
    }
    pieces
}

/// Cuts the `len` bytes of a drawn line into runs of one face each: the cuts are
/// the ends of the faces, the faces nest outermost first, and neighbours of the
/// same face are merged, so the run lengths add up to `len`.
pub fn runs(faces: &[(Range<usize>, Face)], len: usize) -> Vec<(Range<usize>, Face)> {
    let mut cuts = vec![0, len];
    let mut clipped: Vec<(usize, usize, usize)> = Vec::with_capacity(faces.len());
    for (index, (range, _)) in faces.iter().enumerate() {
        let start = range.start.min(len);
        let end = range.end.min(len);
        cuts.push(start);
        cuts.push(end);
        if start < end {
            clipped.push((start, end, index));
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    if clipped.is_empty() {
        return if len == 0 { Vec::new() } else { vec![(0..len, Face::default())] };
    }

    // A sweep over the cuts keeps the faces that cover the current interval, in
    // the order they were given, so the folds below cost one pass per face.
    let mut starting: Vec<(usize, usize)> = clipped.iter().map(|&(start, _, index)| (start, index)).collect();
    let mut ending: Vec<(usize, usize)> = clipped.iter().map(|&(_, end, index)| (end, index)).collect();
    starting.sort_unstable();
    ending.sort_unstable();
    let mut active: BTreeSet<usize> = BTreeSet::new();
    let (mut next_start, mut next_end) = (0, 0);

    let mut runs: Vec<(Range<usize>, Face)> = Vec::new();
    for pair in cuts.windows(2) {
        let &[start, end] = pair else {
            continue;
        };
        if start >= end {
            continue;
        }
        while let Some(&(at, index)) = ending.get(next_end) {
            if at > start {
                break;
            }
            active.remove(&index);
            next_end += 1;
        }
        while let Some(&(at, index)) = starting.get(next_start) {
            if at > start {
                break;
            }
            active.insert(index);
            next_start += 1;
        }
        let mut face = Face::default();
        for index in &active {
            if let Some((_, candidate)) = faces.get(*index) {
                face = face.over(*candidate);
            }
        }
        match runs.last_mut() {
            Some((last, previous)) if *previous == face && last.end == start => last.end = end,
            _ => runs.push((start..end, face)),
        }
    }
    runs
}

/// The quadratic shape of [`runs`], kept to check it against.
#[cfg(test)]
fn runs_quadratic(faces: &[(Range<usize>, Face)], len: usize) -> Vec<(Range<usize>, Face)> {
    let mut cuts = vec![0, len];
    let mut clipped: Vec<(Range<usize>, Face)> = Vec::new();
    for (range, face) in faces {
        let start = range.start.min(len);
        let end = range.end.min(len);
        cuts.push(start);
        cuts.push(end);
        if start < end {
            clipped.push((start..end, *face));
        }
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut runs: Vec<(Range<usize>, Face)> = Vec::new();
    for pair in cuts.windows(2) {
        let &[start, end] = pair else {
            continue;
        };
        if start >= end {
            continue;
        }
        let mut face = Face::default();
        for (_, candidate) in clipped.iter().filter(|(range, _)| range.start <= start && range.end >= end) {
            face = face.over(*candidate);
        }
        match runs.last_mut() {
            Some((last, previous)) if *previous == face && last.end == start => last.end = end,
            _ => runs.push((start..end, face)),
        }
    }
    runs
}

/// The text run drawing `len` bytes in `face`.
pub fn text_run(style: &Style, len: usize, face: Face) -> TextRun {
    let colour = face.tone.colour(style);
    let mut font = style.font.clone();
    if face.mono {
        font.family = style.code_font.clone();
    }
    if face.bold {
        font = font.bold();
    }
    if face.italic {
        font = font.italic();
    }
    TextRun {
        len,
        font,
        color: colour,
        // The backgrounds of code and tags are painted as quads, under the glyphs.
        background_color: None,
        underline: face.underline.then_some(UnderlineStyle { thickness: px(1.), color: Some(colour), wavy: false }),
        strikethrough: face.struck.then_some(StrikethroughStyle { thickness: px(1.), color: None }),
    }
}

/// The spans of `line`, in the order the syntax sorted them: longer before
/// shorter where they nest.
fn spans<'a>(syntax: &'a Syntax, line: &Line) -> impl Iterator<Item = &'a Span> {
    syntax.spans.get(line.spans.clone()).unwrap_or_default().iter()
}

/// Whether `kind` is an element of its own: not the syntax of one, not the text
/// one is drawn as, not the language of a fence.
fn drawn_in(kind: &SpanKind) -> bool {
    !matches!(kind, SpanKind::Markup | SpanKind::Shown(_) | SpanKind::Info)
}

/// For every span, the index of the innermost span around it that is an element
/// of its own, in one pass: the spans are sorted by start, longer before shorter
/// where they nest, and never partly overlap (the contract of the syntax).
fn elements(all: &[&Span]) -> Vec<Option<usize>> {
    /// A span that is still open, and the element of its own group.
    struct Open {
        end: usize,
        inner: Option<usize>,
    }
    let mut enclosing: Vec<Option<usize>> = vec![None; all.len()];
    let mut open: Vec<Open> = Vec::new();
    let mut first = 0;
    while let Some(span) = all.get(first) {
        // Spans of the same range are one group: each of them encloses the others.
        let mut end = first + 1;
        while all.get(end).is_some_and(|other| other.range == span.range) {
            end += 1;
        }
        while open.last().is_some_and(|outer| outer.end <= span.range.start) {
            open.pop();
        }
        let around = open.last().and_then(|outer| outer.inner);
        let mut lowest = None;
        let mut second = None;
        for index in first..end {
            let drawn = all.get(index).is_some_and(|other| drawn_in(&other.kind));
            match (drawn, lowest) {
                (true, None) => lowest = Some(index),
                (true, Some(_)) if second.is_none() => second = Some(index),
                _ => {}
            }
        }
        let inner = lowest.or(around);
        for index in first..end {
            let same = if Some(index) == lowest { second } else { lowest };
            if let Some(slot) = enclosing.get_mut(index) {
                *slot = same.or(around);
            }
            open.push(Open { end: span.range.end, inner });
        }
        first = end;
    }
    enclosing
}

/// The innermost span around the span at `index` that is an element of its own,
/// looked for among all the spans; kept to check [`elements`] against.
#[cfg(test)]
fn element<'a>(all: &[&'a Span], index: usize) -> Option<&'a Span> {
    let span = all.get(index)?;
    all.iter()
        .enumerate()
        .filter(|(other, candidate)| {
            *other != index
                && candidate.range.start <= span.range.start
                && candidate.range.end >= span.range.end
                && !matches!(candidate.kind, SpanKind::Markup | SpanKind::Shown(_) | SpanKind::Info)
        })
        .min_by_key(|(_, candidate)| (Reverse(candidate.range.start), candidate.range.end))
        .map(|(_, candidate)| *candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;
    use olivin_markdown::syntax;

    fn caret(offset: usize) -> Caret<'static> {
        Caret { cursor: offset, selection: None, extra: &[] }
    }

    fn line_of(syntax: &Syntax, index: usize) -> &Line {
        syntax.lines.get(index).unwrap()
    }

    fn lengths(runs: &[(Range<usize>, Face)]) -> usize {
        runs.iter().map(|(range, _)| range.len()).sum()
    }

    fn faces_of(text: &str) -> Vec<(Range<usize>, Face)> {
        let syntax = syntax(text);
        faces(&syntax, line_of(&syntax, 0))
    }

    #[test]
    fn plain_text_is_one_run_of_the_body_face() {
        let runs = runs(&[], 5);
        assert_eq!(runs, vec![(0..5, Face::default())]);
    }

    #[test]
    fn bold_text_runs_bold_and_the_rest_is_plain() {
        let runs = runs(&[(0..4, Face::bold())], 10);
        assert_eq!(runs, vec![(0..4, Face::bold()), (4..10, Face::default())]);
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn the_tone_of_the_innermost_face_wins_and_the_flags_add_up() {
        // Faint syntax inside bold text: bold and faint.
        let runs = runs(&[(0..10, Face::bold()), (2..4, Face::tone(Tone::Faint))], 10);
        assert_eq!(
            runs,
            vec![
                (0..2, Face::bold()),
                (2..4, Face { bold: true, tone: Tone::Faint, ..Face::default() }),
                (4..10, Face::bold()),
            ]
        );
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn a_face_past_the_end_is_clipped_and_one_outside_is_dropped() {
        let runs = runs(&[(6..20, Face::italic()), (10..14, Face::mono(Tone::Body))], 10);
        assert_eq!(runs, vec![(0..6, Face::default()), (6..10, Face::italic())]);
        assert_eq!(lengths(&runs), 10);
    }

    #[test]
    fn an_empty_line_has_no_run() {
        assert_eq!(runs(&[], 0), Vec::new());
    }

    #[test]
    fn every_inline_element_has_a_face() {
        let faces = faces_of("**b** *i* ~~s~~ `c` [t](u) #tag");
        let kinds: Vec<Face> = faces.iter().map(|(_, face)| *face).collect();
        assert!(kinds.contains(&Face::bold()), "{kinds:?}");
        assert!(kinds.contains(&Face::italic()), "{kinds:?}");
        assert!(kinds.contains(&Face::struck()), "{kinds:?}");
        assert!(kinds.iter().any(|face| face.mono), "{kinds:?}");
        assert!(kinds.contains(&Face::accent()), "{kinds:?}");
    }

    #[test]
    fn the_syntax_of_an_element_is_faint_and_strong_text_is_also_bold() {
        let faces = faces_of("**bold**");
        let markup = faces.iter().filter(|(_, face)| face.tone == Tone::Faint).count();
        assert_eq!(markup, 2, "the two `**` of the syntax: {faces:?}");
        // The word itself is bold, and the runs of a line put the faint syntax
        // inside it, so the marks are drawn bold as well.
        assert!(faces.iter().any(|(_, face)| *face == Face::bold()), "{faces:?}");
        let runs = runs(&faces, "**bold**".len());
        assert!(runs.iter().all(|(_, face)| face.bold), "the marks sit inside the bold element: {runs:?}");
    }

    #[test]
    fn code_and_tags_are_drawn_on_a_background() {
        let syntax = syntax("`c` and #tag and ==hi==");
        let patches = patches(&syntax, line_of(&syntax, 0));
        assert_eq!(patches.len(), 3, "{patches:?}");
        assert!(patches.iter().any(|(_, patch)| *patch == Patch::Code));
        assert!(patches.iter().any(|(_, patch)| *patch == Patch::Tag));
        assert!(patches.iter().any(|(_, patch)| *patch == Patch::Highlight));
    }

    #[test]
    fn the_marks_of_an_element_are_hidden_away_from_the_caret() {
        let syntax = syntax("some **bold** text");
        let line = line_of(&syntax, 0);
        let hidden = pieces(&syntax, line, &caret(0));
        assert_eq!(hidden.len(), 2, "the two `**`: {hidden:?}");
        assert!(hidden.iter().all(|piece| piece.shown.is_none()));

        // Inside the element they show.
        assert!(pieces(&syntax, line, &caret(8)).is_empty());
        // At either edge too.
        assert!(pieces(&syntax, line, &caret(5)).is_empty());
        assert!(!pieces(&syntax, line, &caret(14)).is_empty(), "past the element they hide again");
    }

    #[test]
    fn a_selection_touching_an_element_shows_its_marks() {
        let syntax = syntax("a **bold** z");
        let line = line_of(&syntax, 0);
        let selection = 0..4;
        let caret = Caret { cursor: 0, selection: Some(&selection), extra: &[] };
        assert!(pieces(&syntax, line, &caret).is_empty(), "the selection touches the element");
    }

    #[test]
    fn a_footnote_reference_and_an_entity_are_drawn_as_other_text() {
        let syntax = syntax("a[^1] b &amp;\n\n[^1]: the note");
        let line = line_of(&syntax, 0);
        let pieces = pieces(&syntax, line, &caret(0));
        assert!(pieces.iter().any(|piece| piece.shown.as_deref() == Some("[1]")), "{pieces:?}");
        assert!(pieces.iter().any(|piece| piece.shown.as_deref() == Some("&")), "{pieces:?}");
    }

    #[test]
    fn a_comment_keeps_its_characters() {
        let syntax = syntax("%%hidden%%");
        let line = line_of(&syntax, 0);
        assert!(pieces(&syntax, line, &caret(0)).is_empty());
        let faces = faces(&syntax, line);
        assert!(faces.iter().any(|(_, face)| face.tone == Tone::Faint));
    }

    #[test]
    fn a_link_is_drawn_as_its_text_and_underlined() {
        let syntax = syntax("a [t](https://e.org) b");
        let line = line_of(&syntax, 0);
        let pieces = pieces(&syntax, line, &caret(0));
        assert_eq!(pieces.len(), 2, "`[` and `](https://e.org)`: {pieces:?}");
        assert!(faces(&syntax, line).iter().any(|(_, face)| *face == Face::accent()));
    }

    #[test]
    fn an_image_is_drawn_as_its_target() {
        let syntax = syntax("a ![alt](p.png) b");
        let line = line_of(&syntax, 0);
        let pieces = pieces(&syntax, line, &caret(0));
        assert!(pieces.iter().any(|piece| piece.shown.as_deref() == Some("p.png")), "{pieces:?}");
    }

    use crate::random::Lcg;

    /// A note whose lines carry markup, elements and elements inside elements.
    const NOTE: &str = "some **bold** and *italic* `code` text\n\
        # a heading with **strong**\n\
        - a [link](https://e.org) and a #tag\n\
        > a ~~struck~~ quote with ==highlight==\n\
        ***both*** and **_mixed_** and `code **bold**`\n\
        a ![alt](p.png) and a[^1] and &amp;\n\
        \\*escaped\\* and %%comment%% and a^id\n\
        \n\
        [^1]: a footnote\n";

    /// The innermost element of every span, looked for among all of them; kept to
    /// check `elements` against.
    fn enclosing_quadratic(all: &[&Span]) -> Vec<Option<usize>> {
        (0..all.len())
            .map(|index| element(all, index).and_then(|at| all.iter().position(|span| std::ptr::eq(*span, at))))
            .collect()
    }

    fn kind_of(rng: &mut Lcg) -> SpanKind {
        match rng.below(16) {
            0 => SpanKind::Strong,
            1 => SpanKind::Emphasis,
            2 => SpanKind::Strikethrough,
            3 => SpanKind::Highlight,
            4 => SpanKind::Code,
            5 => SpanKind::Math,
            6 => SpanKind::Link { url: None },
            7 => SpanKind::Image { target: "p.png".to_string(), width: None, height: None },
            8 => SpanKind::FootnoteRef,
            9 => SpanKind::Tag,
            10 => SpanKind::Comment,
            11 => SpanKind::Html,
            12 => SpanKind::BlockId,
            13 => SpanKind::Info,
            14 => SpanKind::Markup,
            _ => SpanKind::Shown("[1]".to_string()),
        }
    }

    /// Pushes spans that obey the contract: sorted by start, longer before shorter
    /// on an equal start, never partly overlapping, never empty, nested up to six
    /// deep, with the spans of one range in a row.
    fn nested_spans(rng: &mut Lcg, from: usize, to: usize, depth: usize, out: &mut Vec<Span>) {
        let mut at = from;
        while at < to {
            if rng.below(4) == 0 {
                at += 1;
                continue;
            }
            let start = at;
            let end = start + 1 + rng.below(to - start);
            for _ in 0..1 + rng.below(3) {
                out.push(Span { range: start..end, kind: kind_of(rng) });
            }
            if depth < 6 && end > start + 1 {
                nested_spans(rng, start + 1, end, depth + 1, out);
            }
            at = end;
        }
    }

    fn face_of(rng: &mut Lcg) -> Face {
        let tone = match rng.below(6) {
            0 => Tone::Muted,
            1 => Tone::Faint,
            2 => Tone::Accent,
            3 => Tone::Hue(Hue::Purple),
            _ => Tone::Body,
        };
        Face {
            bold: rng.below(2) == 0,
            italic: rng.below(2) == 0,
            struck: rng.below(4) == 0,
            underline: rng.below(4) == 0,
            mono: rng.below(3) == 0,
            small: false,
            tone,
        }
    }

    #[test]
    fn a_line_finds_the_same_elements_in_one_pass() {
        let syntax = syntax(NOTE);
        assert!(syntax.lines.len() > 8, "the note has {} lines", syntax.lines.len());
        for line in &syntax.lines {
            let all = spans(&syntax, line).collect::<Vec<_>>();
            assert_eq!(elements(&all), enclosing_quadratic(&all), "the spans of {:?}", line.range);
        }
    }

    #[test]
    fn generated_spans_find_the_same_elements_in_one_pass() {
        let mut rng = Lcg::new(0xE1E3_E275);
        for _ in 0..5000 {
            let len = rng.below(90);
            let mut owned = Vec::new();
            nested_spans(&mut rng, 0, len, 0, &mut owned);
            let all = owned.iter().collect::<Vec<_>>();
            assert_eq!(elements(&all), enclosing_quadratic(&all), "{len} bytes: {owned:?}");
        }
    }

    #[test]
    fn generated_spans_hide_the_same_pieces_at_every_caret() {
        let mut rng = Lcg::new(0x9E37_79B9);
        let line = Line { range: 0..90, kind: LineKind::Text, prefix: Vec::new(), spans: 0..0 };
        for _ in 0..2000 {
            let len = rng.below(90);
            let mut owned = Vec::new();
            nested_spans(&mut rng, 0, len, 0, &mut owned);
            let all = owned.iter().collect::<Vec<_>>();
            let enclosing = elements(&all);
            let quadratic = enclosing_quadratic(&all);
            for offset in 0..=len {
                let caret = caret(offset);
                assert_eq!(
                    pieces_of(&all, &enclosing, &line, &caret),
                    pieces_of(&all, &quadratic, &line, &caret),
                    "caret {offset} of {len} bytes: {owned:?}"
                );
            }
        }
    }

    #[test]
    fn every_caret_of_a_line_hides_the_same_pieces_as_the_quadratic_look_up() {
        let syntax = syntax(NOTE);
        for line in &syntax.lines {
            let all = spans(&syntax, line).collect::<Vec<_>>();
            let quadratic = enclosing_quadratic(&all);
            for offset in line.range.clone().chain(std::iter::once(line.range.end + 2)) {
                let caret = caret(offset);
                assert_eq!(
                    pieces(&syntax, line, &caret),
                    pieces_of(&all, &quadratic, line, &caret),
                    "caret {offset} of {:?}",
                    line.range
                );
            }
        }
    }

    #[test]
    fn generated_faces_cut_into_the_same_runs_as_the_quadratic_cut() {
        let mut rng = Lcg::new(0x1F12_3B4C);
        for _ in 0..5000 {
            let len = rng.below(80);
            let mut faces = Vec::new();
            for _ in 0..rng.below(30) {
                let start = if rng.below(8) == 0 { len + rng.below(10) } else { rng.below(len + 1) };
                let end = start + rng.below(1 + len / 4);
                faces.push((start..end, face_of(&mut rng)));
            }
            assert_eq!(runs(&faces, len), runs_quadratic(&faces, len), "{len} bytes: {faces:?}");
        }
    }

    #[test]
    fn the_faces_of_a_line_cut_into_the_same_runs_as_the_quadratic_cut() {
        let syntax = syntax(NOTE);
        for line in &syntax.lines {
            let faces = faces(&syntax, line);
            let len = line.range.len();
            assert_eq!(runs(&faces, len), runs_quadratic(&faces, len), "{faces:?}");
            assert_eq!(lengths(&runs(&faces, len)), len, "the runs add up to the line");
        }
    }

    #[test]
    fn a_run_is_drawn_in_its_colour_and_family() {
        let style = Style {
            font: gpui::font("Inter"),
            code_font: crate::layout::MONOSPACE.into(),
            tab_width: 4,
            join_soft_breaks: false,
            size: px(16.),
            color: gpui::black(),
            error: gpui::red(),
            muted: gpui::red(),
            faint: gpui::green(),
            accent: gpui::blue(),
            accent_text: gpui::white(),
            surface: gpui::black(),
            highlight: gpui::yellow(),
            border: gpui::black(),
            hues: [gpui::blue(); 8],
            markdown: olivin_ui::MarkdownColours {
                heading: gpui::blue(),
                link: gpui::white(),
                link_url: gpui::white(),
                code: gpui::black(),
                code_block: gpui::black(),
                code_block_border: gpui::transparent_black(),
                quote: gpui::red(),
                quote_border: gpui::blue(),
                hr: gpui::black(),
                list_bullet: gpui::green(),
            },
            snippets: crate::snippet::Look::default(),
            single_line: false,
            nowrap: false,
        };
        let run = text_run(&style, 3, Face::mono(Tone::Muted));
        assert_eq!(run.len, 3);
        assert_eq!(run.color, gpui::red());
        assert_eq!(run.font.family, style.code_font);

        let run = text_run(&style, 1, Face::accent());
        assert_eq!(run.color, style.accent_text);
        assert!(run.underline.is_some(), "a link is underlined");
        assert!(text_run(&style, 1, Face::struck()).strikethrough.is_some());
        assert_eq!(text_run(&style, 1, Face::default()).color, style.color);
        assert_eq!(text_run(&style, 1, Face::tone(Tone::Hue(Hue::Purple))).color, gpui::blue(), "the palette");
    }
}
