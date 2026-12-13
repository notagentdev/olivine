//! Page-space selection and Find. Fragment offsets are zero-based Unicode scalar
//! offsets in the expanded lines, with an exclusive end.

use icu_normalizer::{ComposingNormalizer, DecomposingNormalizer};
use icu_properties::{
    CodePointMapData,
    props::{BidiClass, GeneralCategory, GeneralCategoryGroup},
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{Glyph, LinkTarget, OutlineItem, PdfRect};

pub type Selection = [usize; 4];
type Position = (usize, usize);
type Character = (char, PdfRect);

#[derive(Clone, Debug, Default)]
pub struct PageText {
    lines: Vec<Vec<Character>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub accent_sensitive: bool,
    pub whole_words: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchMatch {
    pub selection: Selection,
    pub rects: Vec<PdfRect>,
}

fn mark(c: char) -> bool {
    GeneralCategoryGroup::Mark.contains(CodePointMapData::<GeneralCategory>::new().get(c))
}

fn expand(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if matches!(c, '\u{fb00}'..='\u{fb06}') {
            result.extend(DecomposingNormalizer::new_nfkd().normalize_iter(std::iter::once(c)));
        } else {
            result.push(c);
        }
    }
    result
}

fn center(r: PdfRect) -> (f32, f32) {
    (r.x0.midpoint(r.x1), r.y0.midpoint(r.y1))
}

fn em(g: &Glyph) -> f32 {
    if g.size > 0.0 { g.size } else { (g.rect.y1 - g.rect.y0).max(g.rect.x1 - g.rect.x0) }
}

// Glyph has no rotation angle. Infer a quarter-turn from consecutive boxes;
// preserve the direction of advance for rotated text.
fn same_line(a: &Glyph, b: &Glyph, vertical: bool) -> bool {
    let (x, y) = center(a.rect);
    let (u, v) = center(b.rect);
    let tolerance = 0.45 * em(a).max(em(b));
    a.vertical == b.vertical && if vertical { (x - u).abs() < tolerance } else { (y - v).abs() < tolerance }
}

fn line(run: &[Glyph], vertical: bool) -> Vec<Character> {
    let mut glyphs: Vec<_> = run.iter().collect();
    if !vertical {
        let bidi = CodePointMapData::<BidiClass>::new();
        let rtl = run
            .iter()
            .flat_map(|g| g.text.chars())
            .find_map(|c| match bidi.get(c) {
                BidiClass::RightToLeft | BidiClass::ArabicLetter => Some(true),
                BidiClass::LeftToRight => Some(false),
                _ => None,
            })
            .unwrap_or(false);
        // Marks may have their own box to the left of the base character.
        if !run.iter().any(|g| g.text.starts_with(mark)) {
            glyphs.sort_by(|a, b| {
                let order = a.rect.x0.total_cmp(&b.rect.x0);
                if rtl { order.reverse() } else { order }
            });
        }
    }
    let mut chars = Vec::new();
    let mut previous: Option<&Glyph> = None;
    for g in glyphs {
        if let Some(prev) = previous {
            let a = prev.rect;
            let b = g.rect;
            let gap = if vertical { (b.y0 - a.y1).max(a.y0 - b.y1) } else { (b.x0 - a.x1).max(a.x0 - b.x1) };
            if gap > em(g) * 0.2
                && !prev.text.ends_with(char::is_whitespace)
                && !g.text.starts_with(|c: char| c.is_whitespace() || mark(c))
            {
                chars.push((
                    ' ',
                    if vertical {
                        PdfRect { y0: a.y1.min(b.y1), y1: a.y0.max(b.y0), ..a }
                    } else {
                        PdfRect { x0: a.x1.min(b.x1), x1: a.x0.max(b.x0), ..a }
                    },
                ));
            }
        }
        chars.extend(expand(&g.text).chars().map(|c| (c, g.rect)));
        previous = Some(g);
    }
    chars
}

impl PageText {
    pub fn new(mut glyphs: Vec<Glyph>) -> Self {
        glyphs.retain(|g| {
            !g.text.is_empty() && [g.rect.x0, g.rect.y0, g.rect.x1, g.rect.y1].into_iter().all(f32::is_finite)
        });
        let mut rest = glyphs.as_slice();
        let mut lines = Vec::new();
        let mut horizontal = true;
        while let Some(first) = rest.first() {
            let vertical = first.vertical
                || rest.get(1).is_some_and(|next| {
                    let dy = (center(first.rect).1 - center(next.rect).1).abs();
                    same_line(first, next, true) && dy > em(first) * 0.45 && dy <= em(first) * 1.1
                });
            horizontal &= !vertical;
            let count = 1 + rest
                .iter()
                .skip(1)
                .take_while(|g| same_line(first, g, vertical) || g.text.starts_with(mark))
                .count();
            let (run, tail) = rest.split_at(count);
            lines.push(line(run, vertical));
            rest = tail;
        }
        if horizontal {
            lines.sort_by(|a, b| {
                b.first().zip(a.first()).map_or(std::cmp::Ordering::Equal, |(b, a)| b.1.y1.total_cmp(&a.1.y1))
            });
        }
        Self { lines }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn lines(&self) -> impl Iterator<Item = String> + '_ {
        self.lines.iter().map(|line| line.iter().map(|&(c, _)| c).collect())
    }

    /// Select the entire glyph under the pointer, including ligatures and marks.
    pub fn hit(&self, (x, y): (f32, f32)) -> Option<Selection> {
        for (i, line) in self.lines.iter().enumerate() {
            for (j, &(_, r)) in line.iter().enumerate() {
                if (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y) {
                    let mut start = j;
                    while start > 0
                        && line
                            .get(start)
                            .is_some_and(|&(c, _)| mark(c) || line.get(start - 1).is_some_and(|p| p.1 == r))
                    {
                        start -= 1;
                    }
                    let end = j + line.iter().skip(j).take_while(|&&(c, b)| b == r || mark(c)).count();
                    return Some([i, start, i, end]);
                }
            }
        }
        None
    }

    pub fn full_selection(&self) -> Option<Selection> {
        let last = self.lines.last()?;
        Some([0, 0, self.lines.len() - 1, last.len()])
    }

    pub fn drag(&self, from: (f32, f32), to: (f32, f32)) -> Option<Selection> {
        let a = self.hit(from)?;
        let b = self.hit(to)?;
        let [i, j, _, _] = a.min(b);
        let [_, _, k, l] = a.max(b);
        Some([i, j, k, l])
    }

    fn selected(&self, [a, b, c, d]: Selection) -> Option<impl Iterator<Item = (usize, usize, &[Character])>> {
        let lines = self.lines.get(a..=c)?;
        if (a, b) >= (c, d) || b >= lines.first()?.len() || d == 0 || d > lines.last()?.len() {
            return None;
        }
        Some(lines.iter().enumerate().map(move |(n, line)| {
            let start = if n == 0 { b } else { 0 };
            let end = if a + n == c { d } else { line.len() };
            (a + n, start, line.get(start..end).unwrap_or_default())
        }))
    }

    /// Unresolvable fragments have no highlight.
    pub fn rects(&self, selection: Selection) -> Vec<PdfRect> {
        self.selected(selection)
            .into_iter()
            .flatten()
            .filter_map(|(_, _, line)| {
                line.iter().map(|&(_, r)| r).reduce(|a, b| PdfRect {
                    x0: a.x0.min(b.x0),
                    y0: a.y0.min(b.y0),
                    x1: a.x1.max(b.x1),
                    y1: a.y1.max(b.y1),
                })
            })
            .collect()
    }

    fn joined(&self, selection: Selection) -> Option<(String, Vec<Position>)> {
        let mut text = String::new();
        let mut positions = Vec::new();
        for (i, start, line) in self.selected(selection)? {
            if text.ends_with(['-', '\u{ad}', '‐']) && line.first().is_some_and(|p| p.0.is_alphabetic()) {
                text.pop();
                positions.pop();
            } else if !text.is_empty()
                && !text.ends_with(char::is_whitespace)
                && !line.first().is_some_and(|p| p.0.is_whitespace())
            {
                text.push(' ');
                positions.push((i, 0));
            }
            for (n, &(c, _)) in line.iter().enumerate() {
                text.push(c);
                positions.push((i, start + n));
            }
        }
        Some((text, positions))
    }

    pub fn copy(&self, selection: Selection) -> Option<String> {
        self.joined(selection).map(|p| p.0)
    }

    pub fn search(&self, query: &str, options: SearchOptions) -> Vec<SearchMatch> {
        let needle = options.normalize(&expand(query.trim()));
        let Some(last) = self.lines.last() else { return Vec::new() };
        if needle.is_empty() {
            return Vec::new();
        }
        let Some((text, positions)) = self.joined([0, 0, self.lines.len() - 1, last.len()]) else { return Vec::new() };
        let mut normalized = String::new();
        let mut offsets = Vec::new();
        let mut pos = 0;
        for cluster in text.graphemes(true) {
            let start = pos;
            pos += cluster.chars().count();
            let before = normalized.len();
            if cluster.is_ascii() {
                normalized
                    .extend(cluster.chars().map(|c| if options.case_sensitive { c } else { c.to_ascii_lowercase() }));
            } else {
                normalized.push_str(&options.normalize(cluster));
            }
            offsets.extend(std::iter::repeat_n((start, pos - 1), normalized.len() - before));
        }
        normalized
            .match_indices(&needle)
            .filter_map(|(start, s)| {
                let end = start + s.len();
                if options.whole_words
                    && (normalized.get(..start)?.ends_with(word) || normalized.get(end..)?.starts_with(word))
                {
                    return None;
                }
                let &(a, b) = positions.get(offsets.get(start)?.0)?;
                let &(c, d) = positions.get(offsets.get(end - 1)?.1)?;
                let selection = [a, b, c, d + 1];
                Some(SearchMatch { selection, rects: self.rects(selection) })
            })
            .collect()
    }
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || mark(c)
}

impl SearchOptions {
    fn normalize(self, text: &str) -> String {
        let s = if self.case_sensitive { text.to_owned() } else { text.chars().flat_map(char::to_lowercase).collect() };
        if s.is_ascii() {
            return s;
        }
        if self.accent_sensitive {
            ComposingNormalizer::new_nfc().normalize(&s).into_owned()
        } else {
            DecomposingNormalizer::new_nfd().normalize_iter(s.chars()).filter(|&c| !mark(c)).collect()
        }
    }
}

/// Document Find results in page order. Opening and closing the bar belong to
/// the view; closing it also clears the active match and all highlights.
#[derive(Debug, Default)]
pub struct Find {
    matches: Vec<(usize, SearchMatch)>,
    index: usize,
    pub highlight_all: bool,
}

impl Find {
    pub fn search<'a>(&mut self, pages: impl IntoIterator<Item = &'a PageText>, query: &str, options: SearchOptions) {
        self.close();
        for (page, text) in pages.into_iter().enumerate() {
            self.matches.extend(text.search(query, options).into_iter().map(|m| (page, m)));
        }
    }

    pub fn current(&self) -> Option<&(usize, SearchMatch)> {
        self.matches.get(self.index)
    }

    /// The number of matches in the document.
    pub fn len(&self) -> usize {
        self.matches.len()
    }

    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    /// The position of the current match among all matches, 0-based.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn step(&mut self, backwards: bool) -> Option<&(usize, SearchMatch)> {
        let len = self.matches.len();
        if len == 0 {
            return None;
        }
        self.index = if backwards { self.index.checked_sub(1).unwrap_or(len - 1) } else { (self.index + 1) % len };
        self.current()
    }

    pub fn highlights(&self, page: usize) -> impl Iterator<Item = &SearchMatch> {
        self.matches
            .iter()
            .enumerate()
            .filter_map(move |(i, (p, m))| (*p == page && (self.highlight_all || i == self.index)).then_some(m))
    }

    pub fn close(&mut self) {
        self.matches.clear();
        self.index = 0;
    }
}

/// The last outline destination at or before this page, preferring a child
/// when a chapter and its first section start on the same page.
pub fn current_outline(outline: &[OutlineItem], page: usize) -> Option<&OutlineItem> {
    let mut pending: Vec<_> = outline.iter().rev().collect();
    let mut best = None;
    while let Some(item) = pending.pop() {
        pending.extend(item.children.iter().rev());
        if let Some(LinkTarget::Internal(dest)) = &item.target
            && dest.page <= page
            && best.is_none_or(|(p, _)| p <= dest.page)
        {
            best = Some((dest.page, item));
        }
    }
    best.map(|(_, item)| item)
}
