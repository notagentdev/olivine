//! The link under the pointer, told to the host as `EditorEvent::LinkHovered`. Contract:
//! `docs/contracts.md`, "olivin-editor: the link under the pointer".
//!
//! A move of the pointer looks at the one line of the cached syntax it is on, as the reading view
//! does; the note is parsed only when the pointer comes onto another link.

use std::ops::Range;

use gpui::{Context, ModifiersChangedEvent, MouseMoveEvent, Pixels, Point, Window};
use olivin_core::Link;
use olivin_markdown::syntax::{SpanKind, Syntax};

use crate::{Editor, EditorEvent, PassageSource};

/// The link under the pointer, and how it was reached.
#[derive(Clone, Debug, PartialEq)]
pub struct HoveredLink {
    pub link: Link,
    /// The passage the link is in, when it is in one (as in `OpenLinkFrom`).
    pub from: Option<PassageSource>,
    /// Where the pointer is, in the window.
    pub at: Point<Pixels>,
    /// Whether the `secondary` modifier is down.
    pub secondary: bool,
}

#[derive(Default)]
pub(crate) struct State {
    /// Where the pointer is while it is over the editor.
    pointer: Option<Point<Pixels>>,
    secondary: bool,
    /// The span of the link in `sent`, so a move inside it parses nothing.
    span: Option<Range<usize>>,
    /// What the host was last told: the link and `secondary`.
    sent: Option<(Link, bool)>,
}

/// The range of the internal link at `offset`, if there is one (a web address is not one).
fn link_span(syntax: &Syntax, offset: usize) -> Option<Range<usize>> {
    let at = syntax.lines.partition_point(|line| line.range.end < offset);
    let line = syntax.lines.get(at).filter(|line| line.range.start <= offset)?;
    syntax.spans.get(line.spans.clone())?.iter().find_map(|span| {
        (matches!(span.kind, SpanKind::Link { url: None }) && span.range.contains(&offset)).then(|| span.range.clone())
    })
}

impl Editor {
    /// The pointer is at `position` with `secondary` down, or `None` when it is gone or a button is down.
    fn hover_to(&mut self, pointer: Option<Point<Pixels>>, secondary: bool, cx: &mut Context<Self>) {
        self.hover.pointer = pointer;
        self.hover.secondary = secondary;
        let mut found = None;
        if let Some(position) = pointer.filter(|_| !self.is_input()) {
            let offset = self.offset_for(position);
            if let Some(span) = link_span(self.layout.borrow().syntax(), offset) {
                let kept = self.hover.sent.as_ref().filter(|_| self.hover.span.as_ref() == Some(&span));
                let link = kept
                    .map(|(link, _)| link.clone())
                    .or_else(|| self.layout.borrow().link_at(self.buffer.text(), offset));
                found = link.map(|link| (link, span));
            }
        }
        let now = found.as_ref().map(|(link, _)| (link.clone(), secondary));
        self.hover.span = found.map(|(_, span)| span);
        if now != self.hover.sent {
            self.hover.sent.clone_from(&now);
            let at = pointer.unwrap_or_default();
            cx.emit(EditorEvent::LinkHovered(now.map(|(link, secondary)| HoveredLink {
                link,
                from: None,
                at,
                secondary,
            })));
        }
    }

    pub(crate) fn hover_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let pointer = event.pressed_button.is_none().then_some(event.position);
        self.hover_to(pointer, event.modifiers.secondary(), cx);
        if pointer.is_some() && self.passages.is_child() {
            // The host sees the pointer over a passage as over its embed, not over the passage's links.
            cx.stop_propagation();
        }
    }

    /// A button went down, or the pointer left the editor.
    pub(crate) fn hover_end(&mut self, cx: &mut Context<Self>) {
        self.hover_to(None, false, cx);
    }

    /// The text moved under the pointer: ask again what is under it.
    pub(crate) fn hover_again(&mut self, cx: &mut Context<Self>) {
        if self.hover.pointer.is_some() {
            self.hover_to(self.hover.pointer, self.hover.secondary, cx);
        }
    }

    pub(crate) fn hover_modifiers(&mut self, event: &ModifiersChangedEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.hover.pointer.is_some() {
            self.hover_to(self.hover.pointer, event.modifiers.secondary(), cx);
        }
    }
}
