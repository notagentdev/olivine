//! Commands that write Markdown for the user: marks, a link, task boxes, headings, lists, quotes, moving,
//! deleting and duplicating lines. Contract: `docs/contracts.md`, "commands for formatting and for lists".
//!
//! Every command is a pure function from the text and the selection to one [`Change`], so one step of undo and
//! one `Changed`; a command that would change nothing answers `None`. The handlers at the end only apply it.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{Action, Context, Div, DummyKeyboardMapper, KeyBinding, KeyBindingContextPredicate, actions};
use gpui::{ClipboardItem, Window};
use olivin_core::Edit;
use olivin_markdown::syntax::{Line, LineKind, Prefix, Syntax, syntax};
use olivin_markdown::{BlockKind, blocks_of};

use crate::Editor;

mod toolbar;
pub(crate) use toolbar::{color_change, sample};

/// One editor command a palette or a hotkey list can show; the fields of the app's `Command`.
pub struct EditorCommand {
    pub id: &'static str,
    pub title: &'static str,
    pub key: Option<&'static str>,
    pub action: fn() -> Box<dyn Action>,
}

macro_rules! table {
    ($($action:ident, $id:literal, $title:literal, $key:expr;)* ;; $($other:path, $oid:literal, $otitle:literal, $okey:expr;)*) => {
        actions!(editor_format, [$($action,)* DeleteWordBack, DeleteWordForward]);

        static COMMANDS: &[EditorCommand] = &[
            $(EditorCommand { id: $id, title: $title, key: $key, action: || Box::new($action) },)*
            $(EditorCommand { id: $oid, title: $otitle, key: $okey, action: || Box::new($other) },)*
        ];
    };
}

table! {
    ToggleBold, "editor:toggle-bold", "Toggle bold", Some("secondary-b");
    ToggleItalics, "editor:toggle-italics", "Toggle italics", Some("secondary-i");
    ToggleStrikethrough, "editor:toggle-strikethrough", "Toggle strikethrough", None;
    ToggleHighlight, "editor:toggle-highlight", "Toggle highlight", None;
    ToggleCode, "editor:toggle-code", "Toggle code", None;
    ToggleComments, "editor:toggle-comments", "Toggle comment", Some("secondary-/");
    InsertLink, "editor:insert-link", "Insert Markdown link", Some("secondary-k");
    ToggleChecklist, "editor:toggle-checklist-status", "Toggle checklist status", Some("secondary-l");
    SetHeading1, "editor:set-heading-1", "Set heading 1", None;
    SetHeading2, "editor:set-heading-2", "Set heading 2", None;
    SetHeading3, "editor:set-heading-3", "Set heading 3", None;
    SetHeading4, "editor:set-heading-4", "Set heading 4", None;
    SetHeading5, "editor:set-heading-5", "Set heading 5", None;
    SetHeading6, "editor:set-heading-6", "Set heading 6", None;
    RemoveHeading, "editor:remove-heading", "Remove heading", None;
    ToggleBulletList, "editor:toggle-bullet-list", "Toggle bullet list", None;
    ToggleNumberedList, "editor:toggle-numbered-list", "Toggle numbered list", None;
    ToggleBlockquote, "editor:toggle-blockquote", "Toggle blockquote", None;
    SwapLineUp, "editor:swap-line-up", "Swap line up", Some("alt-up");
    SwapLineDown, "editor:swap-line-down", "Swap line down", Some("alt-down");
    DeleteLine, "editor:delete-line", "Delete line", Some("secondary-shift-k");
    DuplicateLine, "editor:duplicate-line", "Duplicate line", None;
    ToggleUnderline, "editor:toggle-underline", "Toggle underline", None;
    ToggleSuperscript, "editor:toggle-superscript", "Toggle superscript", None;
    ToggleSubscript, "editor:toggle-subscript", "Toggle subscript", None;
    InsertCodeBlock, "editor:insert-code-block", "Insert code block", None;
    InsertHorizontalRule, "editor:insert-horizontal-rule", "Insert horizontal rule", None;
    ToggleInlineMath, "editor:toggle-inline-math", "Toggle inline math", None;
    InsertMathBlock, "editor:insert-math-block", "Insert math block", None;
    RenumberList, "editor:renumber-list", "Renumber list", None;
    IndentList, "editor:indent-list", "Indent list", None;
    OutdentList, "editor:outdent-list", "Outdent list", None;
    AlignLeft, "editor:align-left", "Align left", None;
    AlignCenter, "editor:align-center", "Align center", None;
    AlignRight, "editor:align-right", "Align right", None;
    AlignJustify, "editor:align-justify", "Justify", None;
    InsertTable, "editor:insert-table", "Insert table", None;
    CycleListChecklist, "editor:cycle-list-checklist", "Cycle list/checklist", None;
    InsertWikilink, "editor:insert-wikilink", "Insert wikilink", None;
    InsertEmbed, "editor:insert-embed", "Insert embed", None;
    InsertTag, "editor:insert-tag", "Insert tag", None;
    InsertCallout, "editor:insert-callout", "Insert callout", None;
    ClearFormatting, "editor:clear-formatting", "Clear formatting", None;
    FormatBrush, "editor:format-brush", "Toggle format brush", None;
    ;;
    crate::find::OpenFind, "editor:open-search", "Search in the note", Some("secondary-f");
    crate::find::OpenReplace, "editor:open-search-replace", "Search and replace in the note", Some("secondary-h");
    crate::SelectNextOccurrence, "editor:select-next-occurrence", "Select next occurrence",
        Some("secondary-d");
    crate::fold::ToggleFold, "editor:toggle-fold", "Toggle fold on the current line", None;
    crate::fold::FoldMore, "editor:fold-more", "Fold more", None;
    crate::fold::FoldLess, "editor:fold-less", "Fold less", None;
    crate::fold::FoldAll, "editor:fold-all", "Fold all headings and lists", None;
    crate::fold::UnfoldAll, "editor:unfold-all", "Unfold all headings and lists", None;
}

/// Every command of the editor that a palette or a hotkey list can show, with its default key.
pub fn commands() -> &'static [EditorCommand] {
    COMMANDS
}

/// The keys of the commands. A one-line field has the two word deletes and nothing else. The two find
/// commands are bound by `find.rs`.
pub(crate) fn bindings(context: &str) -> Vec<KeyBinding> {
    let mut keys = vec![
        KeyBinding::new("alt-backspace", DeleteWordBack, Some(context)),
        KeyBinding::new("alt-delete", DeleteWordForward, Some(context)),
    ];
    if context != "Input" {
        let Ok(predicate) = KeyBindingContextPredicate::parse(context) else {
            return keys;
        };
        let predicate = std::rc::Rc::new(predicate);
        keys.extend(COMMANDS.iter().filter(|command| !command.id.starts_with("editor:open-search")).filter_map(
            |command| {
                let key = command.key?;
                KeyBinding::load(key, (command.action)(), Some(predicate.clone()), false, None, &DummyKeyboardMapper)
                    .ok()
            },
        ));
    }
    keys
}

/// One edit and where the selection is after it (in the text after the edit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub edit: Edit,
    pub select: Range<usize>,
}

/// Several small replacements of one text, none overlapping, made as one edit.
#[derive(Default)]
struct Splice(Vec<(Range<usize>, String)>);

#[cfg(test)]
#[test]
fn selection_edges_inside_replaced_text_snap_outwards() {
    let mut splice = Splice::default();
    splice.push(0..0, "# ");
    splice.push(1..5, "é");
    assert_eq!(splice.map(3, false), 3);
    assert_eq!(splice.map(3, true), 5);
}

impl Splice {
    fn push(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.0.push((range, text.into()));
    }

    /// Where `offset` is after the replacements. An insertion exactly at `offset` is before it when `after`.
    fn map(&self, offset: usize, after: bool) -> usize {
        let mut delta = 0isize;
        for (range, text) in &self.0 {
            if range.end < offset || (range.end == offset && (after || !range.is_empty())) {
                delta += text.len() as isize - range.len() as isize;
            } else if range.start < offset {
                let inside = if after { text.len() } else { 0 };
                return (range.start as isize + delta) as usize + inside;
            } else {
                break;
            }
        }
        (offset as isize + delta) as usize
    }

    /// The change that makes them all; the selection runs from `start` to `end`, mapped. `None` when the
    /// text stays as it is.
    fn finish(&mut self, text: &str, start: (usize, bool), end: (usize, bool)) -> Option<Change> {
        self.0.retain(|(range, new)| text.get(range.clone()) != Some(new.as_str()));
        self.0.sort_by_key(|(range, _)| (range.start, range.end));
        let low = self.0.first()?.0.start;
        let high = self.0.iter().map(|(range, _)| range.end).max()?;
        let mut new = String::new();
        let mut at = low;
        for (range, replacement) in &self.0 {
            new.push_str(text.get(at..range.start)?);
            new.push_str(replacement);
            at = range.end;
        }
        new.push_str(text.get(at..high)?);
        let from = self.map(start.0, start.1);
        let to = self.map(end.0, end.1).max(from);
        Some(Change { edit: Edit { range: low..high, text: new }, select: from..to })
    }
}

// ------------------------------------------------------------------------------------------------ lines

/// One line of the note: where it starts, where its text ends, where the next line starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
    next: usize,
}

pub(crate) fn line(text: &str, at: usize) -> Range<usize> {
    let span = span_at(text, at);
    span.start..span.end
}

/// The line `offset` is on; an offset on a line break belongs to the line that break ends.
fn span_at(text: &str, offset: usize) -> Span {
    let offset = offset.min(text.len());
    let start = text.get(..offset).and_then(|head| head.rfind('\n')).map_or(0, |index| index + 1);
    match text.get(offset..).and_then(|rest| rest.find('\n')) {
        Some(index) => {
            let line_break = offset + index;
            let cr = text.get(..line_break).is_some_and(|head| head.ends_with('\r'));
            Span { start, end: if cr { line_break - 1 } else { line_break }, next: line_break + 1 }
        }
        None => Span { start, end: text.len(), next: text.len() },
    }
}

/// The lines the selection touches. A selection that ends right after a line break does not touch the
/// line that follows.
fn touched(text: &str, sel: &Range<usize>) -> Vec<Span> {
    let last =
        if sel.end > sel.start && text.as_bytes().get(sel.end - 1) == Some(&b'\n') { sel.end - 1 } else { sel.end };
    let mut spans = vec![span_at(text, sel.start)];
    while let Some(span) = spans.last().copied()
        && span.next > span.end
        && span.next <= last
    {
        spans.push(span_at(text, span.next));
    }
    spans
}

/// The line break at the end of `span`, else the one before it, else `\n`.
fn line_break_of(text: &str, span: Span) -> &str {
    let own = text.get(span.end..span.next).unwrap_or_default();
    if !own.is_empty() {
        return own;
    }
    match text.get(..span.start) {
        Some(head) if head.ends_with("\r\n") => "\r\n",
        _ => "\n",
    }
}

// ------------------------------------------------------------------------------------------------ marks

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Bold,
    Italic,
    Strike,
    Highlight,
    Code,
    Comment,
    Math,
    Html(&'static str, &'static str),
}

impl Mark {
    fn token(self) -> &'static str {
        match self {
            Mark::Bold => "**",
            Mark::Italic => "*",
            Mark::Strike => "~~",
            Mark::Highlight => "==",
            Mark::Code => "`",
            Mark::Comment => "%%",
            Mark::Math => "$",
            Mark::Html(open, _) => open,
        }
    }

    fn close(self) -> &'static str {
        match self {
            Mark::Html(_, close) => close,
            _ => self.token(),
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word the caret is in or touches.
fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let before: usize = text.get(..offset)?.chars().rev().take_while(|c| is_word(*c)).map(char::len_utf8).sum();
    let after: usize = text.get(offset..)?.chars().take_while(|c| is_word(*c)).map(char::len_utf8).sum();
    (before + after > 0).then(|| offset - before..offset + after)
}

/// How many `ch` bytes lie in a row from `from`, going right or left, not past `limit`.
fn run(text: &str, ch: u8, from: usize, right: bool, limit: usize) -> usize {
    let bytes = text.as_bytes();
    let mut count = 0;
    loop {
        let index = if right { from + count } else { from.wrapping_sub(count + 1) };
        let inside = if right { index < limit } else { index >= limit && count < from };
        if !inside || bytes.get(index) != Some(&ch) {
            return count;
        }
        count += 1;
    }
}

/// The two ranges to cut when `part` has the mark directly inside its ends or directly outside them.
fn removal(text: &str, part: &Range<usize>, mark: Mark) -> Option<(Range<usize>, Range<usize>)> {
    if matches!(mark, Mark::Bold | Mark::Italic) {
        let need = if mark == Mark::Bold { 2 } else { 1 };
        let fits = |k: usize| if mark == Mark::Bold { k >= 2 } else { k % 2 == 1 };
        // `_word_` and `__word__` count as well as the stars. A single star of `**` is no italic.
        return [b'*', b'_'].into_iter().find_map(|ch| {
            let inside = (run(text, ch, part.start, true, part.end), run(text, ch, part.end, false, part.start));
            if fits(inside.0.min(inside.1)) && part.len() >= 2 * need {
                return Some((part.start..part.start + need, part.end - need..part.end));
            }
            let outside = (run(text, ch, part.start, false, 0), run(text, ch, part.end, true, text.len()));
            fits(outside.0.min(outside.1)).then(|| (part.start - need..part.start, part.end..part.end + need))
        });
    }
    let token = mark.token();
    let close = mark.close();
    let inner = text.get(part.clone())?;
    if inner.len() >= token.len() + close.len() && inner.starts_with(token) && inner.ends_with(close) {
        return Some((part.start..part.start + token.len(), part.end - close.len()..part.end));
    }
    let outside = text.get(..part.start)?.ends_with(token) && text.get(part.end..)?.starts_with(close);
    outside.then(|| (part.start - token.len()..part.start, part.end..part.end + close.len()))
}

/// Marks go round the selection (round the word at the caret without one), or come off when they are there.
fn toggle_mark(text: &str, sel: &Range<usize>, mark: Mark) -> Option<Change> {
    let token = mark.token();
    let caret = sel.is_empty();
    let mut parts: Vec<Range<usize>> = Vec::new();
    if caret {
        parts.push(word_at(text, sel.start).unwrap_or(sel.start..sel.start));
    } else {
        for span in touched(text, sel) {
            let (from, to) = (span.start.max(sel.start), span.end.min(sel.end));
            let Some(selected) = text.get(from..to) else { continue };
            let lead = selected.len() - selected.trim_start().len();
            let trail = selected.len() - selected.trim_end().len();
            if lead + trail < selected.len() {
                parts.push(from + lead..to - trail);
            }
        }
    }
    let first = parts.first()?.clone();
    let last = parts.last()?.clone();
    let cuts: Vec<_> = parts.iter().map(|part| removal(text, part, mark)).collect();
    let removing = cuts.iter().all(Option::is_some);
    let mut splice = Splice::default();
    for (part, cut) in parts.iter().zip(cuts) {
        match cut {
            Some((left, right)) if removing => {
                splice.push(left, "");
                splice.push(right, "");
            }
            Some(_) => {}
            None if part.is_empty() => splice.push(part.clone(), format!("{token}{}", mark.close())),
            None => {
                splice.push(part.start..part.start, token);
                splice.push(part.end..part.end, mark.close());
            }
        }
    }
    let mut change = splice.finish(text, (first.start, true), (last.end, false))?;
    if caret {
        // An empty pair holds the caret; else the caret keeps its place in the word.
        let at = if first.is_empty() && !removing {
            first.start + token.len()
        } else {
            splice.map(sel.start, sel.start != first.end || removing).clamp(change.select.start, change.select.end)
        };
        change.select = at..at;
    }
    Some(change)
}

// ------------------------------------------------------------------------------------------------ link

/// `[selection]()` with the caret between the parentheses; for a selected URL `[](url)` with the caret
/// between the brackets; without a selection `[]()`.
fn insert_link(text: &str, sel: &Range<usize>) -> Option<Change> {
    let selected = text.get(sel.clone())?;
    let url = (selected.starts_with("http://") || selected.starts_with("https://"))
        && !selected.contains(char::is_whitespace);
    let (open, close, caret) = match (url, sel.is_empty()) {
        (true, _) => ("[](", ")", sel.start + 1),
        (false, true) => ("[", "]()", sel.start + 1),
        (false, false) => ("[", "]()", sel.end + 3),
    };
    let mut splice = Splice::default();
    splice.push(sel.start..sel.start, open);
    splice.push(sel.end..sel.end, close);
    let mut change = splice.finish(text, (sel.start, true), (sel.end, false))?;
    change.select = caret..caret;
    Some(change)
}

// ------------------------------------------------------------------------------------------------ lines

/// An item with a marker of its own: its marker with the space after it, its number, its task box.
struct Item {
    marker: Range<usize>,
    number: Option<u64>,
    task: Option<Range<usize>>,
}

fn item_of(line: &Line) -> Option<Item> {
    line.prefix.iter().rev().find_map(|prefix| match prefix {
        Prefix::Item { marker, number, task } if !marker.is_empty() => {
            Some(Item { marker: marker.clone(), number: *number, task: task.as_ref().map(|task| task.range.clone()) })
        }
        _ => None,
    })
}

/// A line the line commands work on.
struct Row {
    span: Span,
    blank: bool,
    /// The outermost quote marker the line starts with.
    quote: Option<Range<usize>>,
    item: Option<Item>,
    /// Where the text of the line starts: after its quote markers, its indentation, item marker and box.
    content: usize,
    /// The `#`s of an ATX heading with the space after them.
    heading: Option<Range<usize>>,
}

fn row(text: &str, span: Span, line: &Line) -> Option<Row> {
    if !matches!(line.kind, LineKind::Text | LineKind::Heading(_) | LineKind::Definition | LineKind::Blank) {
        return None;
    }
    let mut quote = None;
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { marker, .. } => {
                quote.get_or_insert(marker.clone());
            }
            _ => break,
        }
    }
    let mut content = span.start;
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { marker, .. } | Prefix::Footnote { marker } => content = content.max(marker.end),
            Prefix::Item { marker, task, .. } => {
                content = content.max(task.as_ref().map_or(marker.end, |task| task.range.end).max(marker.end));
            }
        }
    }
    let rest = text.get(content..span.end).unwrap_or_default();
    content += rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let rest = text.get(content..span.end).unwrap_or_default();
    let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
    let heading = ((1..=6).contains(&hashes) && matches!(rest.as_bytes().get(hashes), None | Some(b' ')))
        .then(|| content..content + hashes + usize::from(rest.len() > hashes));
    Some(Row { span, blank: line.kind == LineKind::Blank, quote, item: item_of(line), content, heading })
}

/// The rows of the lines the selection touches; blank ones are left out unless the selection is on one only.
fn rows(text: &str, syntax: &Syntax, sel: &Range<usize>) -> Vec<Row> {
    let mut rows: Vec<Row> = touched(text, sel)
        .into_iter()
        .filter_map(|span| {
            let index = syntax.lines.binary_search_by_key(&span.start, |line| line.range.start).ok()?;
            row(text, span, syntax.lines.get(index)?)
        })
        .collect();
    if rows.len() > 1 {
        rows.retain(|row| !row.blank);
    }
    rows
}

/// Makes the edits of `edit` for every row, and the change they are together. The caret goes after what was
/// put in front of it; a selection keeps the markers of its first line inside.
fn on_rows(text: &str, sel: &Range<usize>, edit: impl FnOnce(&[Row], &Syntax, &mut Splice)) -> Option<Change> {
    let syntax = syntax(text);
    let rows = rows(text, &syntax, sel);
    let mut splice = Splice::default();
    edit(&rows, &syntax, &mut splice);
    splice.finish(text, (sel.start, sel.is_empty()), (sel.end, true))
}

/// A task box on every line: `[ ]` → `[x]` → `[ ]`, an item without a box gets one, a line that is no item
/// becomes one. All lines go to the state the first goes to.
fn toggle_task(text: &str, sel: &Range<usize>) -> Option<Change> {
    on_rows(text, sel, |rows, _, splice| {
        let Some(first) = rows.first() else { return };
        let done =
            first.item.as_ref().and_then(|item| item.task.clone()).is_some_and(|task| text.get(task) == Some("[ ]"));
        let target = if done { "[x]" } else { "[ ]" };
        for row in rows {
            match &row.item {
                Some(Item { task: Some(task), .. }) => splice.push(task.clone(), target),
                Some(item) => splice.push(item.marker.end..item.marker.end, format!("{target} ")),
                None => splice.push(row.content..row.content, format!("- {target} ")),
            }
        }
    })
}

/// That heading level in place of the one the line has; the same level on every line takes it off. `0`
/// takes it off.
fn set_heading(text: &str, sel: &Range<usize>, level: usize) -> Option<Change> {
    on_rows(text, sel, |rows, _, splice| {
        let all = rows.iter().all(|row| {
            row.heading
                .as_ref()
                .is_some_and(|marker| text.get(marker.clone()).is_some_and(|marker| marker.trim_end().len() == level))
        });
        let level = if all { 0 } else { level };
        for row in rows {
            match (&row.heading, level) {
                (Some(marker), 0) => splice.push(marker.clone(), ""),
                (Some(marker), level) => {
                    let hashes = text.get(marker.clone()).map_or(0, |marker| marker.trim_end().len());
                    splice.push(marker.start..marker.start + hashes, "#".repeat(level));
                }
                (None, 0) => {}
                (None, level) => splice.push(row.content..row.content, format!("{} ", "#".repeat(level))),
            }
        }
    })
}

/// The bullet or numbered marker on or off on every line; a bullet becomes a number and back.
fn toggle_list(text: &str, sel: &Range<usize>, numbered: bool) -> Option<Change> {
    on_rows(text, sel, |rows, syntax, splice| {
        let has = |row: &Row| row.item.as_ref().is_some_and(|item| item.number.is_some() == numbered);
        if rows.iter().all(has) {
            for row in rows {
                if let Some(item) = &row.item {
                    splice.push(item.marker.start..row.content, "");
                }
            }
            return;
        }
        // Numbers count on from the item right above the first line, if it is one at the same depth.
        let mut next = 1;
        if let Some(first) = rows.first()
            && let Some(index) = syntax.lines.binary_search_by_key(&first.span.start, |line| line.range.start).ok()
            && let Some(above) = index.checked_sub(1).and_then(|index| syntax.lines.get(index))
            && let Some(Item { marker, number: Some(number), .. }) = item_of(above)
            && marker.start - above.range.start
                == first.item.as_ref().map_or(first.content, |own| own.marker.start) - first.span.start
        {
            next = number + 1;
        }
        for row in rows {
            let number = next;
            next += 1;
            let item = row.item.as_ref();
            match (item, numbered) {
                (Some(item), false) if item.number.is_none() => {}
                (Some(item), false) => splice.push(item.marker.clone(), "- "),
                (Some(item), true) => {
                    // The delimiter and the space after it stay: `1)` stays `)`.
                    let kept = item
                        .number
                        .and_then(|_| text.get(item.marker.clone()))
                        .map(|marker| marker.trim_start_matches(|c: char| c.is_ascii_digit()));
                    splice.push(item.marker.clone(), format!("{number}{}", kept.unwrap_or(". ")));
                }
                (None, false) => splice.push(row.content..row.content, "- "),
                (None, true) => splice.push(row.content..row.content, format!("{number}. ")),
            }
        }
    })
}

/// `> ` on every line, or off when every line has it.
fn toggle_quote(text: &str, sel: &Range<usize>) -> Option<Change> {
    on_rows(text, sel, |rows, _, splice| {
        if rows.iter().all(|row| row.quote.is_some()) {
            for marker in rows.iter().filter_map(|row| row.quote.clone()) {
                splice.push(marker, "");
            }
            return;
        }
        for row in rows.iter().filter(|row| row.quote.is_none()) {
            splice.push(row.span.start..row.span.start, "> ");
        }
    })
}

// ------------------------------------------------------------------------------------------------ moving

/// The text of a list item with the items below it, without its last line break.
pub(crate) fn unit_of(text: &str, whole: &Range<usize>) -> Range<usize> {
    let trimmed = text.get(whole.clone()).unwrap_or_default().trim_end_matches(['\n', '\r']);
    whole.start..whole.start + trimmed.len()
}

/// Moves the lines of the selection one line up or down. A list item moves with the items below it, past its
/// neighbour at the same depth; it does not leave its parent.
fn swap_line(text: &str, sel: &Range<usize>, down: bool) -> Option<Change> {
    let syntax = syntax(text);
    let spans = touched(text, sel);
    let (first, last) = (*spans.first()?, *spans.last()?);
    let blocks = blocks_of(text, &syntax);
    let item_block = |span: Span| {
        let line = syntax.lines.binary_search_by_key(&span.start, |line| line.range.start).ok()?;
        item_of(syntax.lines.get(line)?)?;
        blocks.iter().rposition(|block| block.kind == BlockKind::ListItem && block.own.start == span.start)
    };
    let (moving, neighbour) = match item_block(first) {
        Some(index) => {
            let block = blocks.get(index)?;
            let mut end = unit_of(text, &block.whole).end.max(last.end);
            if let Some(other) = item_block(last).and_then(|index| blocks.get(index)) {
                end = end.max(unit_of(text, &other.whole).end);
            }
            let moving = first.start..end;
            let sibling = if down {
                blocks.iter().skip(index + 1).find(|other| other.parent == block.parent && other.own.start > end)
            } else {
                blocks.iter().take(index).rev().find(|other| other.parent == block.parent)
            };
            let sibling = sibling.filter(|other| other.kind == BlockKind::ListItem)?;
            (moving, unit_of(text, &sibling.whole))
        }
        None if down => {
            let next = span_at(text, last.next);
            (first.start..last.end, (last.next < text.len()).then_some(next.start..next.end)?)
        }
        None => {
            let previous = span_at(text, first.start.checked_sub(1)?);
            (first.start..last.end, previous.start..previous.end)
        }
    };
    let (upper, lower) = if down { (&moving, &neighbour) } else { (&neighbour, &moving) };
    if upper.end > lower.start {
        return None;
    }
    let gap = text.get(upper.end..lower.start)?;
    let swapped = format!("{}{gap}{}", text.get(lower.clone())?, text.get(upper.clone())?);
    let start = if down { upper.start + lower.len() + gap.len() } else { upper.start };
    let clamp = |offset: usize| start + offset.clamp(moving.start, moving.end) - moving.start;
    Some(Change {
        edit: Edit { range: upper.start..lower.end, text: swapped },
        select: clamp(sel.start)..clamp(sel.end),
    })
}

/// The lines the selection touches with their line ends; the last line of a note takes the line end before it.
fn line_range(text: &str, sel: &Range<usize>) -> Range<usize> {
    let spans = touched(text, sel);
    let start = spans.first().map_or(0, |span| span.start);
    let last = spans.last().map_or(text.len(), |span| span.next);
    if last == text.len() && start > 0 && text.get(..last).is_some_and(|text| !text.ends_with('\n')) {
        let before = if text.get(..start).is_some_and(|head| head.ends_with("\r\n")) { 2 } else { 1 };
        return start - before..last;
    }
    start..last
}

/// Takes the lines away; the caret goes to the same column of the line that took the place.
fn delete_line(text: &str, sel: &Range<usize>) -> Option<Change> {
    let range = line_range(text, sel);
    if range.is_empty() {
        return None;
    }
    let line = span_at(text, sel.end);
    let column = text.get(line.start..sel.end.min(line.end))?.chars().count();
    let mut rest = text.get(..range.start)?.to_owned();
    rest.push_str(text.get(range.end..)?);
    let place = span_at(&rest, range.start);
    let caret = rest
        .get(place.start..place.end)?
        .char_indices()
        .map(|(index, _)| place.start + index)
        .nth(column)
        .unwrap_or(place.end);
    Some(Change { edit: Edit { range, text: String::new() }, select: caret..caret })
}

/// A copy of the lines the selection touches below them; the selection is in the copy.
fn duplicate_line(text: &str, sel: &Range<usize>) -> Option<Change> {
    let spans = touched(text, sel);
    let (first, last) = (*spans.first()?, *spans.last()?);
    let lines = text.get(first.start..last.end)?;
    let line_break = line_break_of(text, last);
    let (at, inserted) = if last.next > last.end {
        (last.next, format!("{lines}{line_break}"))
    } else {
        (text.len(), format!("{line_break}{lines}"))
    };
    // The copy starts where the inserted text starts, after the line break when that comes first.
    let shift =
        if last.next > last.end { last.next - first.start } else { text.len() + line_break.len() - first.start };
    Some(Change { edit: Edit { range: at..at, text: inserted }, select: sel.start + shift..sel.end + shift })
}

// ------------------------------------------------------------------------------------------------ handlers

/// What a key does to the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cmd {
    Mark(Mark),
    Link,
    Task,
    Heading(usize),
    Bullet,
    Numbered,
    Quote,
    SwapUp,
    SwapDown,
    DeleteLine,
    DuplicateLine,
    Wrap(&'static str, &'static str),
    Block(&'static str),
    Cycle,
    Renumber,
    Indent(bool),
    Clear,
}

impl Cmd {
    pub(crate) fn apply(self, text: &str, sel: &Range<usize>) -> Option<Change> {
        match self {
            Cmd::Mark(mark) => toggle_mark(text, sel, mark),
            Cmd::Link => insert_link(text, sel),
            Cmd::Task => toggle_task(text, sel),
            Cmd::Heading(level) => set_heading(text, sel, level),
            Cmd::Bullet => toggle_list(text, sel, false),
            Cmd::Numbered => toggle_list(text, sel, true),
            Cmd::Quote => toggle_quote(text, sel),
            Cmd::SwapUp => swap_line(text, sel, false),
            Cmd::SwapDown => swap_line(text, sel, true),
            Cmd::DeleteLine => delete_line(text, sel),
            Cmd::DuplicateLine => duplicate_line(text, sel),
            Cmd::Wrap(open, close) => toolbar::wrap(text, sel, open, close),
            Cmd::Block(kind) => toolbar::block(text, sel, kind),
            Cmd::Cycle | Cmd::Renumber | Cmd::Indent(_) => toolbar::list(text, sel, self),
            Cmd::Clear => toolbar::clear(text, sel),
        }
    }
}

impl Editor {
    /// Runs a command as one step of undo with one `Changed`; a one-line field has none.
    pub(crate) fn command(&mut self, command: Cmd, cx: &mut Context<Self>) {
        if !self.change_at_carets(|text, sel| command.apply(text, sel)) {
            return;
        }
        self.after_key(true, cx);
        if matches!(command, Cmd::Mark(_) | Cmd::Heading(1..) | Cmd::Block("callout" | "```" | "$$")) {
            self.last_format = Some(crate::host_toolbar::Brush::Command(command));
        }
    }

    /// The handlers of the commands, for the root of the editor.
    pub(crate) fn format_actions(root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! on {
            ($root:expr, $($action:ty => $command:expr),* $(,)?) => {
                $root$(.on_action(cx.listener(|editor: &mut Editor, _: &$action, _: &mut Window, cx| editor.command($command, cx))))*
            };
        }
        let root = on!(
            root,
            ToggleBold => Cmd::Mark(Mark::Bold),
            ToggleItalics => Cmd::Mark(Mark::Italic),
            ToggleStrikethrough => Cmd::Mark(Mark::Strike),
            ToggleHighlight => Cmd::Mark(Mark::Highlight),
            ToggleCode => Cmd::Mark(Mark::Code),
            ToggleComments => Cmd::Mark(Mark::Comment),
            InsertLink => Cmd::Link,
            ToggleChecklist => Cmd::Task,
            SetHeading1 => Cmd::Heading(1),
            SetHeading2 => Cmd::Heading(2),
            SetHeading3 => Cmd::Heading(3),
            SetHeading4 => Cmd::Heading(4),
            SetHeading5 => Cmd::Heading(5),
            SetHeading6 => Cmd::Heading(6),
            RemoveHeading => Cmd::Heading(0),
            ToggleBulletList => Cmd::Bullet,
            ToggleNumberedList => Cmd::Numbered,
            ToggleBlockquote => Cmd::Quote,
            SwapLineUp => Cmd::SwapUp,
            SwapLineDown => Cmd::SwapDown,
            DeleteLine => Cmd::DeleteLine,
            DuplicateLine => Cmd::DuplicateLine,
            ToggleUnderline => Cmd::Mark(toolbar::UNDERLINE),
            ToggleSuperscript => Cmd::Mark(toolbar::SUP),
            ToggleSubscript => Cmd::Mark(toolbar::SUB),
            ToggleInlineMath => Cmd::Mark(Mark::Math),
            InsertCodeBlock => Cmd::Block("```"),
            InsertMathBlock => Cmd::Block("$$"),
            InsertHorizontalRule => Cmd::Block("---"),
            InsertTable => Cmd::Block("table"),
            InsertCallout => Cmd::Block("callout"),
            InsertWikilink => Cmd::Wrap("[[", "]]"),
            InsertEmbed => Cmd::Wrap("![[", "]]"),
            InsertTag => Cmd::Wrap("#", ""),
            AlignLeft => Cmd::Mark(toolbar::LEFT),
            AlignCenter => Cmd::Mark(toolbar::CENTER),
            AlignRight => Cmd::Mark(toolbar::RIGHT),
            AlignJustify => Cmd::Mark(toolbar::JUSTIFY),
            CycleListChecklist => Cmd::Cycle,
            RenumberList => Cmd::Renumber,
            IndentList => Cmd::Indent(true),
            OutdentList => Cmd::Indent(false),
            ClearFormatting => Cmd::Clear,
        );
        root.on_action(cx.listener(|editor: &mut Editor, _: &FormatBrush, _, cx| editor.toggle_brush(cx)))
            .on_action(
                cx.listener(|editor: &mut Editor, _: &DeleteWordBack, _: &mut Window, cx| {
                    editor.delete_word(false, cx)
                }),
            )
            .on_action(cx.listener(|editor: &mut Editor, _: &DeleteWordForward, _: &mut Window, cx| {
                editor.delete_word(true, cx)
            }))
    }

    /// From the caret to the word boundary `alt-left` or `alt-right` goes to; the selection when there is one.
    fn delete_word(&mut self, forward: bool, cx: &mut Context<Self>) {
        if crate::reading::on(self.mode) {
            return;
        }
        let changed = self.at_carets(|editor, _, _| {
            let buffer = &mut editor.buffer;
            if buffer.has_selection() {
                return buffer.delete_selection();
            }
            let from = buffer.cursor();
            if forward {
                buffer.word_right(false);
            } else {
                buffer.word_left(false);
            }
            let to = buffer.cursor();
            buffer.replace_range(from.min(to)..from.max(to), "")
        });
        self.after_key(changed, cx);
    }

    /// Copy without a selection: the line of the caret with its line end. `false` when there is nothing to do.
    pub(crate) fn copy_line(&self, cx: &mut Context<Self>) -> bool {
        let caret = self.buffer.cursor();
        let span = span_at(self.buffer.text(), caret);
        let Some(line) = self.buffer.text().get(span.start..span.next).filter(|_| !self.is_input()) else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(line.to_owned()));
        true
    }

    /// Cut without a selection: the same line goes to the clipboard and is deleted.
    pub(crate) fn cut_line(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.copy_line(cx) {
            return false;
        }
        self.command(Cmd::DeleteLine, cx);
        true
    }
}
