//! Fold ranges are source offsets; only visible lines become layout paragraphs.

use std::{cell::Cell, ops::Range};

use gpui::{
    App, Bounds, Context, Div, InteractiveElement, KeyBinding, MouseButton, MouseDownEvent, Pixels, Point,
    SharedString, Size, TextRun, TransformationMatrix, Window, actions, fill, point, px, size,
};
use olivin_markdown::{BlockKind, LineKind, Prefix, Syntax, blocks_of};
use olivin_ui::{FONT_UI_SMALLER, IconName, RADIUS_S, theme};

use super::{Layout, Paragraph};
use crate::{DocEnd, Editor, EditorEvent, Mode, SelectDocEnd, blocks};

actions!(
    editor_fold,
    [ToggleFold, FoldMore, FoldLess, FoldAll, UnfoldAll, PageUp, PageDown, SelectPageUp, SelectPageDown,]
);

pub(crate) fn bindings() -> Vec<KeyBinding> {
    let context = Some("Editor");
    vec![
        KeyBinding::new("pageup", PageUp, context),
        KeyBinding::new("pagedown", PageDown, context),
        KeyBinding::new("shift-pageup", SelectPageUp, context),
        KeyBinding::new("shift-pagedown", SelectPageDown, context),
        KeyBinding::new("secondary-end", DocEnd, context),
        KeyBinding::new("secondary-shift-end", SelectDocEnd, context),
    ]
}

/// The exact replaced range, before the edit, and its new right edge.
#[derive(Clone, Debug)]
pub(crate) struct Splice {
    old: Range<usize>,
    end: usize,
    plain: bool,
    append_line: bool,
    reload: bool,
}

impl Splice {
    #[cfg(test)]
    pub(crate) fn replaced(&self) -> Range<usize> {
        self.old.clone()
    }

    pub(crate) fn new(text: &str, old: Range<usize>, replacement: &str) -> Self {
        let removed = text.get(old.clone()).unwrap_or_default();
        let previous = old.start.checked_sub(1).and_then(|i| text.as_bytes().get(i)).copied();
        let at_end = old.start == text.len();
        Self::from_parts(old, removed, replacement, previous, at_end)
    }

    pub(crate) fn from_parts(
        old: Range<usize>,
        removed: &str,
        replacement: &str,
        previous: Option<u8>,
        at_end: bool,
    ) -> Self {
        // Text inside a word cannot change a block prefix or make an empty line.
        let word_text = |b: u8| b.is_ascii_alphabetic() || b == b' ';
        let plain = previous.is_some_and(|b| b.is_ascii_alphabetic())
            && removed.bytes().all(word_text)
            && replacement.bytes().all(word_text);
        let append_line = at_end
            && previous == Some(b'\n')
            && replacement.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
            && replacement.bytes().all(word_text);
        Self { end: old.start + replacement.len(), old, plain, append_line, reload: false }
    }

    pub(crate) fn reload(old: &str, new: &str) -> Option<Self> {
        let mut splice = Self::between(old, new)?;
        let start = splice.old.start;
        if splice.old.is_empty() || start == splice.end {
            // Prefer a whole-line splice when adjacent lines share a prefix.
            let line_start = old.get(..start)?.rfind('\n').map_or(0, |lf| lf + 1);
            let prefix = old.get(line_start..start)?;
            let old_end = splice.old.end - prefix.len();
            let new_end = splice.end - prefix.len();
            if let (Some(removed), Some(inserted)) = (old.get(line_start..old_end), new.get(line_start..new_end))
                && (removed.ends_with('\n') || inserted.ends_with('\n'))
                && old.get(old_end..splice.old.end) == Some(prefix)
                && new.get(new_end..splice.end) == Some(prefix)
            {
                splice = Self::new(old, line_start..old_end, inserted);
            }
        }
        splice.reload = true;
        Some(splice)
    }

    pub(crate) fn between(old: &str, new: &str) -> Option<Self> {
        let start = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
        if start == old.len() && start == new.len() {
            return None;
        }
        let suffix: usize = old
            .get(start..)?
            .chars()
            .rev()
            .zip(new.get(start..)?.chars().rev())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum();
        Some(Self::new(old, start..old.len() - suffix, new.get(start..new.len() - suffix)?))
    }

    fn map(&self, offset: usize) -> usize {
        if offset < self.old.start {
            offset
        } else if offset >= self.old.end {
            self.end + (offset - self.old.end)
        } else {
            self.old.start
        }
    }

    fn changes_reloaded_heading(&self, fold: &Fold, text: &str) -> bool {
        if !self.reload || self.old.start >= fold.hidden.start {
            return false;
        }
        if self.old.is_empty() && self.old.start == fold.start {
            // Whole lines inserted before the heading leave its text alone.
            return text.get(..self.end).is_some_and(|before| !before.ends_with('\n'));
        }
        self.old.end > fold.start
    }

    fn touches(&self, hidden: &Range<usize>) -> bool {
        self.old.start < hidden.end
            && if self.old.is_empty() { self.old.start >= hidden.start } else { self.old.end > hidden.start }
    }

    pub(crate) fn change(&self) -> (&Range<usize>, usize) {
        (&self.old, self.end - self.old.start)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Fold {
    start: usize,
    head_end: usize,
    hidden: Range<usize>,
    terminal_heading: bool,
}

impl Fold {
    fn contains(&self, offset: usize) -> bool {
        self.start <= offset && offset < self.hidden.end
    }

    fn remap(&mut self, splice: &Splice) {
        self.start = splice.map(self.start);
        self.head_end = splice.map(self.head_end);
        self.hidden = splice.map(self.hidden.start)..splice.map(self.hidden.end);
        if splice.append_line && self.terminal_heading {
            self.hidden.end += 1;
        }
    }
}

#[derive(Default)]
pub(crate) struct Folds {
    active: Vec<Fold>,
    hidden: Vec<Range<usize>>,
    properties_hidden: bool,
    /// End of the invisible prefix, or zero when it is drawn.
    properties_end: usize,
    pub(crate) dirty: bool,
    pub(crate) disabled: bool,
    hover: Option<(usize, bool)>,
    arrow_cache: Cell<Option<(u64, usize, bool)>>,
    options: crate::EditorOptions,
    chip_size: Cell<Size<Pixels>>,
}

impl Folds {
    pub(crate) fn hidden(&self) -> &[Range<usize>] {
        if self.disabled { &[] } else { &self.hidden }
    }

    fn replace(&mut self, active: Vec<Fold>) {
        if self.active == active {
            return;
        }
        self.active = active;
        self.rebuild_hidden();
    }

    fn rebuild_hidden(&mut self) {
        self.hidden.clear();
        if self.properties_end != 0 {
            self.hidden.push(0..self.properties_end);
        }
        for fold in &self.active {
            if let Some(last) = self.hidden.last_mut().filter(|last| fold.hidden.start <= last.end) {
                last.end = last.end.max(fold.hidden.end);
            } else {
                self.hidden.push(fold.hidden.clone());
            }
        }
        self.dirty = true;
    }

    fn at(&self, start: usize) -> Option<&Fold> {
        self.active.binary_search_by_key(&start, |fold| fold.start).ok().and_then(|i| self.active.get(i))
    }

    /// Is the offset in a user fold, rather than in the properties prefix?
    fn hides(&self, offset: usize) -> bool {
        let index = self.hidden.partition_point(|range| range.end <= offset);
        offset >= self.properties_end && self.hidden.get(index).is_some_and(|range| range.contains(&offset))
    }

    pub(crate) fn visible_offset(&self, offset: usize) -> usize {
        offset.max(self.properties_end)
    }

    pub(crate) fn update_properties(&mut self, syntax: &Syntax, buffer: &crate::Buffer, mode: Mode) {
        let end = if self.properties_hidden && !self.disabled && mode != Mode::Source {
            let end = properties_end(syntax, buffer.text().len());
            // Select All anchors at zero but leaves the caret outside the block.
            if buffer.carets().any(|caret| caret.head < end || (caret.anchor != 0 && caret.anchor < end)) {
                0
            } else {
                end
            }
        } else {
            0
        };
        if self.properties_end != end {
            self.properties_end = end;
            self.rebuild_hidden();
        }
    }

    pub(crate) fn vertical_end(&self, end: usize, extend: bool) -> usize {
        if extend || !self.hides(end) {
            return end;
        }
        self.active.iter().find(|fold| fold.hidden.contains(&end)).map_or(end, |fold| fold.head_end)
    }
}

#[test]
fn fold_splices_map_inside_replacements_and_preserve_a_terminal_heading() {
    assert!(Splice::between("é", "é").is_none());
    let change = Splice::between("éabc", "éxc").unwrap();
    assert_eq!(change.map(3), 2);
    assert_eq!(change.map(5), 4);
    let mut fold = Fold { start: 0, head_end: 3, hidden: 4..6, terminal_heading: true };
    fold.remap(&Splice::new("# A\nx\n", 6..6, "abc"));
    assert_eq!(fold.hidden, 4..10);
}

#[test]
fn collapsed_crlf_rows_are_skipped_but_can_be_selected() {
    let text = "# A\r\nx\r\n# B";
    let syntax = olivin_markdown::syntax::syntax(text);
    let mut folds = Folds::default();
    folds.replace(vec![Fold { start: 0, head_end: 3, hidden: 5..8, terminal_heading: false }]);
    assert_eq!(folds.vertical_end(6, false), 3);
    assert_eq!(folds.vertical_end(6, true), 6);
    let mut rows = Vec::new();
    each_visible_line(&syntax, text, folds.hidden(), |line, range| rows.push((line, range)));
    assert_eq!(rows, [(0, 0..4), (2, 8..11)]);
}

fn properties_end(syntax: &Syntax, len: usize) -> usize {
    syntax
        .lines
        .iter()
        .find(|line| !matches!(line.kind, LineKind::FrontMatterEdge | LineKind::FrontMatter))
        .map_or(len, |line| line.range.start)
}

/// Skip entire collapsed stretches rather than visiting their source rows.
pub(crate) fn each_visible_line(
    syntax: &Syntax,
    text: &str,
    hidden: &[Range<usize>],
    mut visit: impl FnMut(usize, Range<usize>),
) {
    if hidden.is_empty() {
        let mut start = 0;
        for (index, line) in text.split('\n').enumerate() {
            let end = start + line.len();
            visit(index, start..end);
            start = end + 1;
        }
        return;
    }
    let mut index = 0;
    let mut hidden = hidden.iter().peekable();
    while let Some(line) = syntax.lines.get(index) {
        if let Some(range) = hidden.peek().filter(|range| line.range.start >= range.start) {
            if line.range.start < range.end {
                index = syntax.lines.partition_point(|line| line.range.start < range.end);
            }
            hidden.next();
            continue;
        }
        let end = line.range.end
            + usize::from(
                text.as_bytes().get(line.range.end) == Some(&b'\r')
                    && text.as_bytes().get(line.range.end + 1) == Some(&b'\n'),
            );
        visit(index, line.range.start..end);
        index += 1;
    }
}

fn candidates(text: &str, syntax: &Syntax, options: crate::EditorOptions) -> Vec<Fold> {
    let mut folds = Vec::new();
    let eof = text.len() + usize::from(!text.ends_with('\n'));
    let mut headings = Vec::new();
    let mut add = |index: usize, end: usize, terminal_heading: bool| {
        if let Some(line) = syntax.lines.get(index)
            && let Some(next) = syntax.lines.get(index + 1)
            && next.range.start < end
            && next.range.start < text.len()
        {
            folds.push(Fold {
                start: line.range.start,
                head_end: line.range.end,
                hidden: next.range.start..end,
                terminal_heading,
            });
        }
    };
    for (index, line) in syntax.lines.iter().enumerate().rev() {
        let LineKind::Heading(level) = line.kind else { continue };
        while headings.last().is_some_and(|&(next_level, _)| next_level > level) {
            headings.pop();
        }
        if options.fold_headings {
            add(index, headings.last().map_or(eof, |&(_, start)| start), headings.is_empty());
        }
        headings.push((level, line.range.start));
    }
    let blocks = blocks_of(text, syntax);
    for block in &blocks {
        if options.fold_indent
            && block.kind == BlockKind::ListItem
            && let Some(parent) = block.parent.and_then(|index| blocks.get(index))
            && parent.kind == BlockKind::ListItem
            && parent.whole.start < block.whole.start
        {
            let index = syntax.lines.partition_point(|line| line.range.start < parent.whole.start);
            let end = parent.whole.end + usize::from(parent.whole.end == text.len() && eof > text.len());
            add(index, end, false);
        }
    }
    folds.sort_unstable_by_key(|fold| (fold.start, std::cmp::Reverse(fold.hidden.end)));
    folds.dedup_by_key(|fold| fold.start);
    folds
}

impl Editor {
    fn can_fold(&self) -> bool {
        !self.is_input() && !self.passages.is_child()
    }

    /// Hides the front matter in Live Preview and Reading view. Source mode always draws it.
    pub fn set_properties_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if !self.can_fold() || self.properties_hidden() == hidden {
            return;
        }
        self.layout.borrow_mut().fold.properties_hidden = hidden;
        self.place_initial_caret_after_properties();
        cx.notify();
    }

    /// Whether front matter is set to be hidden outside Source mode. Defaults to `false`.
    pub fn properties_hidden(&self) -> bool {
        self.layout.borrow().fold.properties_hidden
    }

    /// A newly opened or reloaded note starts at zero; start it on the first visible line instead.
    pub(crate) fn place_initial_caret_after_properties(&mut self) {
        if self.mode != Mode::Source
            && !self.buffer.multiple()
            && self.buffer.cursor() == 0
            && !self.buffer.has_selection()
            && self.properties_hidden()
        {
            let text = self.buffer.text();
            let end = properties_end(self.layout.borrow_mut().syntax.update(text), text.len());
            if end != 0 {
                self.buffer.move_to(end, false);
                self.column_x.reset();
                self.reveal.set(true);
            }
        }
    }

    /// The byte offsets of the starts of the folded lines, sorted.
    pub fn folds(&self) -> Vec<usize> {
        self.layout.borrow().fold.active.iter().map(|fold| fold.start).collect()
    }

    /// Folds exactly the foldable lines starting at the given offsets, without emitting `FoldsChanged`.
    pub fn set_folds(&mut self, offsets: &[usize], cx: &mut Context<Self>) {
        if !self.can_fold() {
            return;
        }
        if offsets.is_empty() {
            self.install_folds(Vec::new(), false, cx);
            return;
        }
        let mut offsets = offsets.to_vec();
        offsets.sort_unstable();
        let active =
            self.fold_candidates().into_iter().filter(|fold| offsets.binary_search(&fold.start).is_ok()).collect();
        self.install_folds(active, false, cx);
    }

    /// The lines that can fold, for the Vim keys: the start of each and the range a fold of it hides, in order.
    pub(crate) fn foldable(&self) -> Vec<(usize, Range<usize>)> {
        self.fold_candidates().into_iter().map(|fold| (fold.start, fold.hidden)).collect()
    }

    fn fold_candidates(&self) -> Vec<Fold> {
        let text = self.text();
        let mut layout = self.layout.borrow_mut();
        candidates(text, layout.syntax.update(text), self.options)
    }

    pub(crate) fn update_fold_options(&mut self, cx: &mut Context<Self>) {
        {
            let mut layout = self.layout.borrow_mut();
            layout.fold.options = self.options;
            layout.fold.arrow_cache.set(None);
        }
        let candidates = self.fold_candidates();
        let active =
            self.layout.borrow().fold.active.iter().filter(|fold| candidates.contains(fold)).cloned().collect();
        self.install_folds(active, true, cx);
    }

    fn install_folds(&mut self, active: Vec<Fold>, user: bool, cx: &mut Context<Self>) {
        let mut layout = self.layout.borrow_mut();
        if active == layout.fold.active {
            return;
        }
        layout.fold.replace(active);
        if layout.fold.hides(self.buffer.cursor()) || layout.fold.hides(self.buffer.anchor()) {
            // Of the enclosing folds, the first is itself visible.
            if let Some(fold) =
                layout.fold.active.iter().find(|fold| {
                    fold.hidden.contains(&self.buffer.cursor()) || fold.hidden.contains(&self.buffer.anchor())
                })
            {
                self.buffer.move_to(fold.head_end, false);
                self.marked = None;
                self.column_x.reset();
                self.reveal.set(true);
            }
        }
        drop(layout);
        if user {
            cx.emit(EditorEvent::FoldsChanged);
        }
        cx.notify();
    }

    pub(crate) fn reveal_folds(&mut self, cx: &mut Context<Self>) {
        let mut layout = self.layout.borrow_mut();
        if self.buffer.carets().any(|caret| layout.fold.hides(caret.head) || layout.fold.hides(caret.anchor)) {
            let active = layout
                .fold
                .active
                .iter()
                .filter(|fold| {
                    !self
                        .buffer
                        .carets()
                        .any(|caret| fold.hidden.contains(&caret.head) || fold.hidden.contains(&caret.anchor))
                })
                .cloned()
                .collect();
            layout.fold.replace(active);
            drop(layout);
            cx.emit(EditorEvent::FoldsChanged);
            cx.notify();
        }
    }

    pub(crate) fn folds_after_edit(&mut self, changed: bool, cx: &mut Context<Self>) {
        let mut layout = self.layout.borrow_mut();
        if layout.fold.active.is_empty() {
            return;
        }
        if !changed {
            drop(layout);
            self.reveal_folds(cx);
            return;
        }
        let Some(splice) = self.buffer.last_splice.as_ref() else {
            layout.fold.replace(Vec::new());
            cx.emit(EditorEvent::FoldsChanged);
            return;
        };
        if splice.plain && layout.fold.hidden.last().is_some_and(|last| last.end <= splice.old.start) {
            drop(layout);
            self.reveal_folds(cx);
            return;
        }
        let head = self.buffer.cursor();
        let anchor = self.buffer.anchor();
        let mut active: Vec<_> = layout
            .fold
            .active
            .iter()
            .filter(|fold| {
                !(splice.touches(&fold.hidden)
                    || splice.changes_reloaded_heading(fold, self.text())
                    || splice.old.start <= fold.start && splice.old.end >= fold.hidden.start)
            })
            .cloned()
            .collect();
        for fold in &mut active {
            fold.remap(splice);
        }
        let append_to_list =
            splice.append_line && active.iter().any(|fold| !fold.terminal_heading && fold.hidden.end == splice.end);
        if !(splice.plain || splice.append_line && !append_to_list || active.is_empty()) {
            let text = self.text();
            let syntax = layout.syntax.update(text);
            let starts: Vec<_> = active
                .iter()
                .filter_map(|fold| {
                    let index = syntax.lines.partition_point(|line| line.range.start <= fold.start);
                    syntax.lines.get(index.checked_sub(1)?).map(|line| line.range.start)
                })
                .collect();
            active = candidates(text, syntax, self.options)
                .into_iter()
                .filter(|fold| starts.binary_search(&fold.start).is_ok())
                .collect();
        }
        active.retain(|fold| !fold.hidden.contains(&head) && !fold.hidden.contains(&anchor));
        let changed = !active.iter().map(|fold| fold.start).eq(layout.fold.active.iter().map(|fold| fold.start));
        layout.fold.replace(active);
        if changed {
            cx.emit(EditorEvent::FoldsChanged);
        }
    }

    fn change_fold(&mut self, start: usize, toggle: bool, cx: &mut Context<Self>) {
        if !self.can_fold() {
            return;
        }
        let mut active = self.layout.borrow().fold.active.clone();
        match active.binary_search_by_key(&start, |fold| fold.start) {
            Ok(index) => {
                active.remove(index);
            }
            Err(index) if toggle => {
                let Some(fold) = self.fold_candidates().into_iter().find(|fold| fold.start == start) else { return };
                active.insert(index, fold);
            }
            Err(_) => return,
        }
        self.install_folds(active, true, cx);
    }

    fn fold_line(&self) -> usize {
        self.text().get(..self.buffer.cursor()).and_then(|before| before.rfind('\n')).map_or(0, |lf| lf + 1)
    }

    fn fold_more(&mut self, cx: &mut Context<Self>) {
        if !self.can_fold() {
            return;
        }
        let mut active = self.layout.borrow().fold.active.clone();
        let offset = self.buffer.cursor();
        let Some((index, fold)) = self.fold_candidates().into_iter().rev().find_map(|fold| {
            let index = active.binary_search_by_key(&fold.start, |old| old.start).err()?;
            fold.contains(offset).then_some((index, fold))
        }) else {
            return;
        };
        self.buffer.move_to(fold.head_end, false);
        self.column_x.reset();
        self.marked = None;
        self.reveal.set(true);
        active.insert(index, fold);
        self.install_folds(active, true, cx);
    }

    fn page(&mut self, direction: f32, extend: bool, cx: &mut Context<Self>) {
        let from = self.buffer.cursor();
        let offset = {
            let layout = self.layout.borrow();
            let caret = layout.caret(from);
            let height = (self.column.get().size.height - layout.line_height).max(layout.line_height);
            let y = caret.y + height * direction;
            layout.index_for_point(point(self.column_x.x(caret.x), y))
        };
        self.buffer.move_to(offset, extend);
        self.moved(from, cx);
    }

    pub(crate) fn fold_actions(div: Div, cx: &mut Context<Self>) -> Div {
        div.on_action(cx.listener(|editor, _: &ToggleFold, _, cx| editor.change_fold(editor.fold_line(), true, cx)))
            .on_action(cx.listener(|editor, _: &FoldLess, _, cx| editor.change_fold(editor.fold_line(), false, cx)))
            .on_action(cx.listener(|editor, _: &FoldMore, _, cx| editor.fold_more(cx)))
            .on_action(cx.listener(|editor, _: &FoldAll, _, cx| {
                if editor.can_fold() {
                    editor.install_folds(editor.fold_candidates(), true, cx);
                }
            }))
            .on_action(cx.listener(|editor, _: &UnfoldAll, _, cx| editor.install_folds(Vec::new(), true, cx)))
            .on_action(cx.listener(|editor, _: &PageUp, _, cx| editor.page(-1., false, cx)))
            .on_action(cx.listener(|editor, _: &PageDown, _, cx| editor.page(1., false, cx)))
            .on_action(cx.listener(|editor, _: &SelectPageUp, _, cx| editor.page(-1., true, cx)))
            .on_action(cx.listener(|editor, _: &SelectPageDown, _, cx| editor.page(1., true, cx)))
    }

    pub(crate) fn fold_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.can_fold() {
            return;
        }
        let origin = self.text_origin(self.column.get());
        let local = position - origin;
        let mut layout = self.layout.borrow_mut();
        let hover = layout.fold_target(local).and_then(|paragraph| {
            let bounds = layout.arrow(paragraph)?;
            let on_arrow = bounds.contains(&local);
            (on_arrow
                || (local.x >= bounds.left()
                    && local.x <= layout.width
                    && local.y < paragraph.top + paragraph.line_height))
                .then_some((paragraph.start, on_arrow))
        });
        if layout.fold.hover != hover {
            layout.fold.hover = hover;
            cx.notify();
        }
    }

    pub(crate) fn fold_click(
        &mut self,
        position: Point<Pixels>,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.button != MouseButton::Left || !self.can_fold() {
            return false;
        }
        let target = {
            let layout = self.layout.borrow();
            layout.fold_target(position).and_then(|paragraph| {
                let folded = layout.fold.at(paragraph.start).is_some();
                let chip = folded && layout.chip(paragraph).is_some_and(|b| b.contains(&position));
                let arrow = layout.arrow(paragraph).is_some_and(|b| b.contains(&position))
                    && (folded || layout.can_draw_arrow(paragraph));
                (chip || arrow).then_some((paragraph.start, arrow))
            })
        };
        let Some((start, arrow)) = target else { return false };
        self.selecting = false;
        self.change_fold(start, arrow, cx);
        cx.stop_propagation();
        true
    }
}

impl Layout {
    fn fold_target(&self, point: Point<Pixels>) -> Option<&Paragraph> {
        let index = self.paragraphs.partition_point(|p| p.top + p.height <= point.y);
        self.paragraphs.get(index).filter(|p| point.y >= p.top)
    }

    fn arrow(&self, paragraph: &Paragraph) -> Option<Bounds<Pixels>> {
        let line = paragraph.line.as_ref()?;
        let mut left = paragraph.inset;
        if !matches!(line.kind, LineKind::Heading(_)) {
            // Use the innermost marker on a line with multiple list markers.
            let (index, marker, task, number) =
                line.prefix.iter().enumerate().rev().find_map(|(i, prefix)| match prefix {
                    Prefix::Item { marker, task, number } if !marker.is_empty() => Some((i, marker, task, number)),
                    _ => None,
                })?;
            if self.mode == Mode::Source || task.is_none() && number.is_some() {
                left = paragraph
                    .shaped
                    .as_ref()
                    .and_then(|shaped| {
                        let local = shaped.display.to_display(marker.start - paragraph.start);
                        shaped.line.position_for_index(local, paragraph.line_height).map(|p| paragraph.inset + p.x)
                    })
                    .unwrap_or_default();
            } else {
                left = line
                    .prefix
                    .iter()
                    .take(index)
                    .map(|prefix| match prefix {
                        Prefix::Item { .. } => blocks::list::INDENT,
                        Prefix::Quote { .. } => blocks::quote::INDENT,
                        Prefix::Footnote { .. } => blocks::list::INDENT,
                    })
                    .fold(px(0.), |sum, indent| sum + indent);
                if task.is_none() {
                    left = paragraph.dots.last().copied().map_or(left, |center| center - px(blocks::list::DOT / 2.));
                }
            }
        }
        let mut x = left - px(20.);
        let gutter = self.gutter_width();
        if gutter > px(0.) && x < px(0.) {
            x = x.min(-px(14.)) - gutter;
        }
        Some(Bounds::new(point(x, paragraph.top + (paragraph.line_height - px(14.)) / 2.), size(px(14.), px(14.))))
    }

    fn chip(&self, paragraph: &Paragraph) -> Option<Bounds<Pixels>> {
        let shaped = paragraph.shaped.as_ref()?;
        let end = shaped.line.position_for_index(shaped.display.text().len(), paragraph.line_height)?;
        let size = self.fold.chip_size.get();
        let y = paragraph.top + end.y + (paragraph.line_height - size.height) / 2.;
        Some(Bounds::new(point(paragraph.inset + end.x + px(6.), y), size))
    }

    fn can_draw_arrow(&self, paragraph: &Paragraph) -> bool {
        if let Some((version, start, eligible)) = self.fold.arrow_cache.get()
            && version == self.version
            && start == paragraph.start
        {
            return eligible;
        }
        let eligible = self.foldable_row(paragraph);
        self.fold.arrow_cache.set(Some((self.version, paragraph.start, eligible)));
        eligible
    }

    fn foldable_row(&self, paragraph: &Paragraph) -> bool {
        let syntax = self.syntax.syntax();
        let Some(line) = paragraph.line.as_ref() else { return false };
        if let LineKind::Heading(level) = line.kind {
            return self.fold.options.fold_headings
                && syntax.lines.get(paragraph.index + 1).is_some_and(|next| {
                    let sentinel = next.range.is_empty() && paragraph.index + 2 == syntax.lines.len();
                    !sentinel && !matches!(next.kind, LineKind::Heading(n) if n <= level)
                });
        }
        if !self.fold.options.fold_indent {
            return false;
        }
        let Some(depth) = line
            .prefix
            .iter()
            .filter_map(|prefix| match prefix {
                Prefix::Item { marker, .. } => Some(marker),
                _ => None,
            })
            .position(|marker| !marker.is_empty())
            .map(|index| index + 1)
        else {
            return false;
        };
        // A list remains open through blank/continuation lines, up to its next sibling or container end.
        let Some(after) = syntax.lines.get(paragraph.index + 1..) else { return false };
        for next in after.iter().filter(|line| line.kind != LineKind::Blank) {
            if matches!(next.kind, LineKind::Heading(_)) {
                return false;
            }
            let mut items = 0;
            for prefix in &next.prefix {
                if let Prefix::Item { marker, .. } = prefix {
                    items += 1;
                    if !marker.is_empty() {
                        return items > depth;
                    }
                }
            }
            if items < depth {
                return false;
            }
        }
        false
    }

    fn arrow_icon(&self, paragraph: &Paragraph) -> Option<(IconName, bool)> {
        if self.single_line || self.fold.disabled {
            return None;
        }
        if self.fold.at(paragraph.start).is_some() {
            return Some((IconName::ChevronRight, false));
        }
        let (_, on_arrow) = self.fold.hover.filter(|(start, _)| *start == paragraph.start)?;
        self.can_draw_arrow(paragraph).then_some((IconName::ChevronDown, on_arrow))
    }

    #[cfg(test)]
    pub(crate) fn fold_affordances(
        &self,
        offset: usize,
    ) -> (Option<Point<Pixels>>, Option<Point<Pixels>>, Option<IconName>) {
        let paragraph = self.paragraph_at(offset).unwrap();
        let chip = self.fold.at(paragraph.start).and_then(|_| self.chip(paragraph));
        (
            self.arrow(paragraph).map(|bounds| bounds.center()),
            chip.map(|bounds| bounds.center()),
            self.arrow_icon(paragraph).map(|(icon, _)| icon),
        )
    }

    pub(super) fn paint_fold(&self, paragraph: &Paragraph, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let Some((icon, hovered)) = self.arrow_icon(paragraph) else { return };
        let colors = theme(cx);
        let folded = self.fold.at(paragraph.start).is_some();
        let color = if folded {
            colors.text_muted
        } else if hovered {
            colors.text
        } else {
            colors.text_faint
        };
        if let Some(mut bounds) = self.arrow(paragraph) {
            bounds.origin += origin;
            if let Err(error) = window.paint_svg(bounds, icon.path().into(), TransformationMatrix::unit(), color, cx) {
                eprintln!("olivin-editor: cannot paint a fold arrow: {error}");
            }
        }
        if folded && let Some(style) = &self.style {
            let text = SharedString::new("…");
            let run = TextRun {
                len: text.len(),
                font: style.font.clone(),
                color: colors.text_muted,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(text, FONT_UI_SMALLER, &[run], None);
            self.fold.chip_size.set(size(line.width + px(12.), line.ascent + line.descent));
            if let Some(mut chip) = self.chip(paragraph) {
                chip.origin += origin;
                window.paint_quad(fill(chip, colors.control).corner_radii(RADIUS_S));
                let left = chip.origin + point(px(6.), px(0.));
                if let Err(error) = line.paint(left, chip.size.height, window, cx) {
                    eprintln!("olivin-editor: cannot paint a fold chip: {error}");
                }
            }
        }
    }
}
