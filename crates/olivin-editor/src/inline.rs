//! The inline elements of one line: how each byte is drawn, and what Live
//! Preview leaves out of it.
//!
//! A span of the Markdown syntax becomes a [`Face`]: the font weight and slant,
//! a strike, an underline, the monospace family and the colour. The faces of a
//! line are cut into runs that add up to the whole line, so the text system gets
//! a run for every byte it draws.

use std::cmp::Reverse;
use std::ops::Range;

use gpui::{Hsla, SharedString, StrikethroughStyle, TextRun, UnderlineStyle, px};
use olivin_markdown::syntax::{Line, LineKind, Span, SpanKind, Syntax};
use olivin_ui::Hue;

use crate::blocks::{Caret, Patch, callout, embed};
use crate::display::Piece;
use crate::layout::{MONOSPACE, Style};

/// The colour an element is drawn with, from the theme the editor was given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// A colour of the theme's palette: the title and the icon of a callout.
    Hue(Hue),
}

impl Tone {
    /// The colour of this tone in `style`.
    pub fn colour(self, style: &Style) -> Hsla {
        match self {
            Tone::Body => style.color,
            Tone::Muted => style.muted,
            Tone::Faint => style.faint,
            Tone::Accent => style.accent_text,
            Tone::Hue(hue) => style.hue(hue),
        }
    }
}

/// How the characters of one element are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub bold: bool,
    pub italic: bool,
    pub struck: bool,
    pub underline: bool,
    pub mono: bool,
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

    /// `self` drawn around `inner`: either one makes the text bold, and the
    /// inner colour wins unless it is the body colour.
    pub fn over(self, inner: Self) -> Self {
        Self {
            bold: self.bold || inner.bold,
            italic: self.italic || inner.italic,
            struck: self.struck || inner.struck,
            underline: self.underline || inner.underline,
            mono: self.mono || inner.mono,
            tone: if inner.tone == Tone::Body { self.tone } else { inner.tone },
        }
    }

    /// The face of a span of the syntax.
    pub fn of(kind: &SpanKind) -> Self {
        match kind {
            SpanKind::Strong => Self::bold(),
            SpanKind::Emphasis => Self::italic(),
            SpanKind::Strikethrough => Self::struck(),
            SpanKind::Code => Self::mono(Tone::Body),
            SpanKind::Math => Self::mono(Tone::Muted),
            SpanKind::Link { .. } | SpanKind::Image { .. } => Self::accent(),
            SpanKind::FootnoteRef | SpanKind::Tag => Self::tone(Tone::Accent),
            SpanKind::Comment | SpanKind::BlockId | SpanKind::Markup | SpanKind::Info => Self::tone(Tone::Faint),
            SpanKind::Html => Self::mono(Tone::Faint),
            SpanKind::Shown(_) | SpanKind::Highlight => Self::default(),
        }
    }
}

/// The face of every span of `line`, in source offsets.
pub fn faces(syntax: &Syntax, line: &Line) -> Vec<(Range<usize>, Face)> {
    spans(syntax, line).map(|span| (span.range.clone(), Face::of(&span.kind))).collect()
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
    let mut pieces = Vec::new();
    let all = spans(syntax, line).collect::<Vec<_>>();
    for (index, span) in all.iter().enumerate() {
        match &span.kind {
            SpanKind::Markup => {
                // A rule and the underline of a setext heading are the block's own
                // characters: the block hides them whole (rule 3), not one by one.
                if matches!(line.kind, LineKind::HeadingUnderline(_) | LineKind::Rule) {
                    continue;
                }
                let shown = match element(&all, index) {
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
                let element = element(&all, index).unwrap_or(span);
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
        font.family = SharedString::new(MONOSPACE);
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

/// The innermost span around the span at `index` that is an element of its own:
/// not its syntax, not the text it is drawn as, not the language of a fence.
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
        Caret { cursor: offset, selection: None }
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
        let caret = Caret { cursor: 0, selection: Some(&selection) };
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

    #[test]
    fn a_run_is_drawn_in_its_colour_and_family() {
        let style = Style {
            font: gpui::font("Inter"),
            size: px(16.),
            color: gpui::black(),
            muted: gpui::red(),
            faint: gpui::green(),
            accent: gpui::blue(),
            accent_text: gpui::white(),
            surface: gpui::black(),
            highlight: gpui::yellow(),
            border: gpui::black(),
            hues: [gpui::blue(); 8],
            single_line: false,
        };
        let run = text_run(&style, 3, Face::mono(Tone::Muted));
        assert_eq!(run.len, 3);
        assert_eq!(run.color, gpui::red());
        assert_eq!(run.font.family, SharedString::new(MONOSPACE));

        let run = text_run(&style, 1, Face::accent());
        assert_eq!(run.color, style.accent_text);
        assert!(run.underline.is_some(), "a link is underlined");
        assert!(text_run(&style, 1, Face::struck()).strikethrough.is_some());
        assert_eq!(text_run(&style, 1, Face::default()).color, style.color);
        assert_eq!(text_run(&style, 1, Face::tone(Tone::Hue(Hue::Purple))).color, gpui::blue(), "the palette");
    }
}
