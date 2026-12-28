//! Context for suggestions while typing.

use std::{cell::Cell, ops::Range, rc::Rc};

use crate::{Editor, EditorEvent};
use gpui::prelude::*;
use gpui::{
    Bounds, BoxShadow, Context, Div, KeyBinding, MouseDownEvent, Pixels, Stateful, Window, actions, anchored, deferred,
    div, point, px,
};
use olivin_markdown::syntax::{LineKind, SpanKind, Syntax};
use olivin_ui::{FONT_UI_SMALL, RADIUS_M, RADIUS_S, theme};

actions!(suggest, [Escape]);

pub(crate) fn bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", Escape, Some("Editor"))]
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) current: Option<(SuggestRequest, Range<usize>)>,
    pub(crate) items: Option<Vec<Suggestion>>,
    pub(crate) selected: usize,
    pub(crate) dismissed: bool,
    pub(crate) bounds: Rc<Cell<Bounds<Pixels>>>,
    #[cfg(test)]
    pub(crate) popup_bounds: Cell<Bounds<Pixels>>,
}

impl Editor {
    pub(crate) fn update_suggestions(&mut self, cx: &mut Context<Self>) {
        let next = if self.is_input()
            || self.buffer.multiple()
            || self.buffer.has_selection()
            || crate::reading::on(self.mode)
            || self.vim_command_mode()
        {
            None
        } else {
            self.layout.borrow_mut().suggestion(self.buffer.text(), self.buffer.cursor(), self.tasks.suggestions)
        };
        let previous = self.suggest.current.as_ref().map(|(r, _)| r);
        let request = next.as_ref().map(|(r, _)| r);
        if previous != request {
            self.suggest.dismissed = false;
            let task = |r: &SuggestRequest| matches!(r.kind, SuggestKind::Task { .. });
            if request.is_none() || request.is_some_and(task) || previous.is_some_and(task) {
                self.suggest.items = None;
            }
            cx.emit(EditorEvent::Suggest(request.cloned()));
        }
        self.suggest.current = next;
    }

    pub fn set_suggestions(&mut self, request: &SuggestRequest, items: Vec<Suggestion>, cx: &mut Context<Self>) {
        if self.suggest.current.as_ref().map(|(r, _)| r) != Some(request) {
            return;
        }
        let task = matches!(request.kind, SuggestKind::Task { .. });
        // Task suggestions leave Enter to the editor until an arrow selects a row.
        self.suggest.selected = if task { items.len() } else { 0 };
        self.suggest.items = (!task || !items.is_empty()).then_some(items);
        cx.notify();
    }

    /// Whether this editor is showing its suggestion list.
    pub fn suggestions_shown(&self) -> bool {
        self.suggest_open()
    }

    fn suggest_open(&self) -> bool {
        self.suggest.current.is_some() && self.suggest.items.is_some() && !self.suggest.dismissed
    }

    pub(crate) fn suggest_move(&mut self, direction: i32, cx: &mut Context<Self>) -> bool {
        if !self.suggest_open() {
            return false;
        }
        let Some(items) = self.suggest.items.as_ref().filter(|items| !items.is_empty()) else { return false };
        self.suggest.selected = if self.suggest.selected >= items.len() && direction > 0 {
            0
        } else if direction < 0 {
            self.suggest.selected.saturating_sub(1)
        } else {
            (self.suggest.selected + 1).min(items.len() - 1)
        };
        cx.notify();
        true
    }

    pub(crate) fn suggest_take(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.suggest_open() {
            return false;
        }
        let Some(item) = self.suggest.items.as_ref().and_then(|items| items.get(self.suggest.selected)).cloned() else {
            return false;
        };
        let Some((request, query)) = self.suggest.current.clone() else { return false };
        let text = self.buffer.text();
        let end = query.end;
        let (start, end, replacement, cursor_extra) = match &request.kind {
            SuggestKind::Link | SuggestKind::Embed | SuggestKind::Heading { .. } | SuggestKind::Block { .. } => {
                let Some(before) = text.get(..query.start) else { return false };
                let Some(open) = before.rfind("[[") else { return false };
                let start =
                    if before.get(..open).is_some_and(|s| s.ends_with('!')) { open.saturating_sub(1) } else { open };
                let existing = text.get(end..).is_some_and(|s| s.starts_with("]]"));
                let close = if existing { 2 } else { 0 };
                if let Some(whole) = &item.whole {
                    (start, end + close, whole.clone(), 0)
                } else {
                    let body = match &request.kind {
                        SuggestKind::Embed => format!("![[{}", item.insert),
                        SuggestKind::Heading { target } => format!("[[{}#{}", target, item.insert),
                        SuggestKind::Block { target } => format!("[[{}#^{}", target, item.insert),
                        _ => format!("[[{}", item.insert),
                    };
                    (start, end, if existing { body } else { format!("{body}]]") }, close)
                }
            }
            SuggestKind::Tag => (query.start.saturating_sub(1), end, format!("#{} ", item.insert), 0),
            SuggestKind::Command => (query.start.saturating_sub(1), end, String::new(), 0),
            // The token before the caret is replaced by the field (`tasks.rs`).
            SuggestKind::Task { .. } => (query.start, end, item.insert.clone(), 0),
        };
        let changed = self.buffer.replace_range(start..end, &replacement);
        if cursor_extra > 0 {
            self.buffer.move_to(start + replacement.len() + cursor_extra, false);
        }
        self.after_edit(changed, cx);
        if matches!(request.kind, SuggestKind::Command) {
            cx.emit(EditorEvent::Command(item.insert));
        } else {
            cx.emit(EditorEvent::SuggestionTaken { request, suggestion: item });
        }
        true
    }

    pub(crate) fn suggest_escape(&mut self, _: &Escape, _: &mut Window, cx: &mut Context<Self>) {
        if self.block_drag.take().is_some() {
            self.block_grip = None;
            cx.notify();
            return;
        }
        if self.table_escape(cx) {
            return;
        }
        if self.tasks.menu.take().is_some() {
            cx.notify();
        } else if self.buffer.collapse() {
            self.after_move(cx);
        } else if self.suggest_open() {
            self.suggest.dismissed = true;
            cx.notify();
        } else if !self.dismiss_completion(cx) {
            cx.propagate();
        }
    }

    fn suggest_outside(&mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.suggest.dismissed = true;
        cx.notify();
    }

    pub(crate) fn suggest_element(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.suggest_open() {
            return None;
        }
        let (_, range) = self.suggest.current.as_ref()?;
        let items = self.suggest.items.as_ref()?;
        let colors = theme(cx).clone();
        let origin = self.text_origin(self.column.get());
        let layout = self.layout.borrow();
        let query = layout.caret(range.start);
        let caret = layout.caret(self.buffer.cursor());
        let line_height = layout.line_height_at(self.buffer.cursor());
        let count = items.len().clamp(1, 8);
        let height = px(count as f32 * 28. + 8.);
        let bounds = self.suggest.bounds.get();
        let y = (if origin.y + caret.y + line_height + height > bounds.bottom() {
            origin.y + caret.y - height
        } else {
            origin.y + caret.y + line_height
        })
        .max(bounds.top());
        let x = (origin.x + query.x).min(bounds.right() - px(240.)).max(bounds.left());
        #[cfg(test)]
        self.suggest.popup_bounds.set(Bounds::new(point(x, y), gpui::size(px(240.), height)));
        let first = if self.suggest.selected < items.len() { self.suggest.selected.saturating_sub(7) } else { 0 };
        let mut menu: Stateful<Div> = div()
            .id("suggestions")
            .w(px(240.))
            .p(px(4.))
            .flex()
            .flex_col()
            .occlude()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_M)
            .shadow(vec![BoxShadow {
                color: colors.shadow,
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
            }])
            .on_mouse_down_out(cx.listener(Self::suggest_outside));
        if items.is_empty() {
            menu =
                menu.child(div().h(px(28.)).text_size(FONT_UI_SMALL).text_color(colors.text_faint).child("No match"));
        } else {
            for (index, item) in items.iter().enumerate().skip(first).take(8) {
                let mut row = div()
                    .id(("suggestion", index))
                    .h(px(28.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(RADIUS_S)
                    .text_size(FONT_UI_SMALL)
                    .text_color(colors.text)
                    .cursor_pointer()
                    .child(div().min_w(px(0.)).truncate().child(item.label.clone()));
                if index == self.suggest.selected {
                    row = row.bg(colors.surface_hover);
                }
                if let Some(detail) = &item.detail {
                    row = row.child(div().text_color(colors.text_faint).child(detail.clone()));
                }
                menu = menu.child(row.on_click(cx.listener(move |this, _, _, cx| {
                    this.suggest.selected = index;
                    this.suggest_take(cx);
                })));
            }
        }
        Some(deferred(anchored().position(point(x, y)).child(menu)))
    }
}

/// The kind of item requested from the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestKind {
    Link,
    Embed,
    Heading {
        target: String,
    },
    Block {
        target: String,
    },
    Tag,
    Command,
    /// A field of a task line (`tasks.rs`): the query is the token before the caret, `line` the whole task line.
    Task {
        line: String,
    },
}

/// The query sent to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestRequest {
    pub kind: SuggestKind,
    pub query: String,
}

/// One answer from the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub detail: Option<String>,
    pub insert: String,
    /// A whole link from the host, including its punctuation. `None` writes a wikilink from `insert`.
    pub whole: Option<String>,
}

pub(crate) fn allowed(caret: usize, syntax: &Syntax) -> bool {
    let Some(index) = syntax.lines.partition_point(|line| line.range.start <= caret).checked_sub(1) else {
        return true;
    };
    let Some(parsed) = syntax.lines.get(index) else { return true };
    !matches!(parsed.kind, LineKind::Code | LineKind::Fence | LineKind::FrontMatter | LineKind::FrontMatterEdge)
        && !syntax.spans.get(parsed.spans.clone()).is_some_and(|spans| {
            spans
                .iter()
                .any(|span| matches!(span.kind, SpanKind::Code) && span.range.start < caret && caret < span.range.end)
        })
}

/// Finds a query on the caret's line, excluding code and front matter.
pub fn query_at(text: &str, caret: usize, syntax: &Syntax) -> Option<(SuggestRequest, Range<usize>)> {
    if !allowed(caret, syntax) {
        return None;
    }
    let before = text.get(..caret)?;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let line = before.get(line_start..)?;
    if let Some(open) = line.rfind("[[") {
        let content = line.get(open + 2..)?;
        if !content.contains("]]") {
            if content.contains('|') {
                return None;
            }
            let (kind, start) = if let Some(hash) = content.find('#') {
                let target = content.get(..hash)?.to_string();
                let after = content.get(hash + 1..)?;
                if after.starts_with('^') {
                    (SuggestKind::Block { target }, open + 2 + hash + 2)
                } else {
                    (SuggestKind::Heading { target }, open + 2 + hash + 1)
                }
            } else if let Some(caret) = content.find('^') {
                (SuggestKind::Block { target: content.get(..caret)?.to_string() }, open + 2 + caret + 1)
            } else {
                let kind = if line.get(..open)?.ends_with('!') { SuggestKind::Embed } else { SuggestKind::Link };
                (kind, open + 2)
            };
            let start = line_start + start;
            return Some((SuggestRequest { kind, query: text.get(start..caret)?.to_string() }, start..caret));
        }
    }
    let (marker, fragment) =
        line.rmatch_indices(['#', '/']).find(|(i, _)| *i == 0 || line.get(..*i).is_some_and(|s| s.ends_with(' ')))?;
    let start = line_start + marker + 1;
    let query = text.get(start..caret)?;
    let kind = match fragment {
        "#" if query.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/')) => SuggestKind::Tag,
        "/" if !query.chars().any(char::is_whitespace) => SuggestKind::Command,
        _ => return None,
    };
    Some((SuggestRequest { kind, query: query.to_string() }, start..caret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_in_query() {
        let cases = [
            ("see [[Note]]", 8, SuggestKind::Link, "No"),
            ("![[picture]]", 5, SuggestKind::Embed, "pi"),
            ("[[Note#Heading]]", 9, SuggestKind::Heading { target: "Note".into() }, "He"),
            ("[[#Heading]]", 5, SuggestKind::Heading { target: String::new() }, "He"),
            ("[[Note#^abcd]]", 10, SuggestKind::Block { target: "Note".into() }, "ab"),
            ("[[Note^abcd]]", 9, SuggestKind::Block { target: "Note".into() }, "ab"),
            ("a #project", 6, SuggestKind::Tag, "pro"),
            ("/target", 3, SuggestKind::Command, "ta"),
        ];
        for (text, caret, kind, query) in cases {
            let syntax = olivin_markdown::syntax::syntax(text);
            let (request, range) = query_at(text, caret, &syntax).unwrap();
            assert_eq!(request, SuggestRequest { kind, query: query.into() }, "{text}");
            assert_eq!(text.get(range), Some(query));
        }
    }

    #[test]
    fn contexts() {
        let cases = [
            ("see [[No", Some((SuggestKind::Link, "No"))),
            ("![[pic", Some((SuggestKind::Embed, "pic"))),
            ("[[Note#He", Some((SuggestKind::Heading { target: "Note".into() }, "He"))),
            ("[[#He", Some((SuggestKind::Heading { target: String::new() }, "He"))),
            ("[[Note#^ab", Some((SuggestKind::Block { target: "Note".into() }, "ab"))),
            ("[[Note^ab", Some((SuggestKind::Block { target: "Note".into() }, "ab"))),
            ("[[Note|al", None),
            ("[[Note]] and", None),
            ("a #pro", Some((SuggestKind::Tag, "pro"))),
            ("# Heading", None),
            ("a#b", None),
            ("/ta", Some((SuggestKind::Command, "ta"))),
            ("do /ta", Some((SuggestKind::Command, "ta"))),
            ("a/b", None),
            ("/two words", None),
            ("`[[No`", None),
            ("```\n[[No\n```", None),
            ("---\n[[No\n---", None),
        ];
        for (text, expected) in cases {
            let syntax = olivin_markdown::syntax::syntax(text);
            let caret = if text.starts_with('`') && !text.starts_with("```") {
                text.len() - 1
            } else if text.starts_with("```\n") || text.starts_with("---\n") {
                text.find("\n[[No").unwrap() + 5
            } else {
                text.len()
            };
            let actual = query_at(text, caret, &syntax).map(|(r, _)| (r.kind, r.query));
            assert_eq!(actual, expected.map(|(k, q)| (k, q.to_string())), "{text}");
        }
    }
}
