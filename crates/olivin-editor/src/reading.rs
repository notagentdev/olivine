//! The reading view: the note as Live Preview draws it with the caret nowhere,
//! which cannot be edited. Contract: `docs/contracts.md`, "olivin-editor: reading
//! view"; look: `docs/design.md`, "Reading view".
//!
//! The editor draws it with the layout of Live Preview. What differs is told here:
//! the layout is given a caret that touches no line (`hidden`), the key context is
//! `Reading` so that no editing key is bound, every path that changes text is shut
//! (`on`), and a plain click follows a link.

use gpui::{
    Context, CursorStyle, KeyBinding, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, Window, actions, px,
};
use olivin_markdown::syntax::{SpanKind, Syntax};

use crate::blocks::{Answer, Edit};
use crate::{Editor, EditorEvent, Mode};

actions!(reading, [PageUp, PageDown]);

/// The key context of a note in this mode, and of a passage in it.
const CONTEXT: &str = "Reading";
const PASSAGE_CONTEXT: &str = "ReadingPassage";

/// Whether `mode` is the reading view.
pub(crate) fn on(mode: Mode) -> bool {
    mode == Mode::Reading
}

/// Whether `mode` draws the text formatted, with the markup of the lines the
/// caret is not on hidden: Live Preview and the reading view.
pub(crate) fn formats(mode: Mode) -> bool {
    mode != Mode::Source
}

/// The key context a note in `mode` has, if it is not the usual one.
pub(crate) fn context(mode: Mode, nested: bool) -> Option<&'static str> {
    on(mode).then_some(if nested { PASSAGE_CONTEXT } else { CONTEXT })
}

/// The keys of the reading view: looking, selecting and copying, nothing that edits.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    use crate::find::OpenFind;
    use crate::{Copy, DocEnd, DocStart, Down, Save, SelectAll, Up};
    let context = Some(CONTEXT);
    let common = |context| {
        [
            KeyBinding::new("secondary-a", SelectAll, context),
            KeyBinding::new("secondary-c", Copy, context),
            KeyBinding::new("secondary-s", Save, context),
        ]
    };
    let mut keys = vec![
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("pageup", PageUp, context),
        KeyBinding::new("pagedown", PageDown, context),
        KeyBinding::new("secondary-up", DocStart, context),
        KeyBinding::new("secondary-down", DocEnd, context),
        KeyBinding::new("secondary-home", DocStart, context),
        KeyBinding::new("secondary-end", DocEnd, context),
        KeyBinding::new("secondary-f", OpenFind, context),
    ];
    keys.extend(common(context));
    keys.extend(common(Some(PASSAGE_CONTEXT)));
    keys.push(KeyBinding::new("escape", crate::passage::EscapePassage, Some(PASSAGE_CONTEXT)));
    keys
}

/// What the reading view keeps of the pointer.
#[derive(Default)]
pub(crate) struct State {
    /// Where the left button went down, until it goes up.
    pressed: Option<Point<Pixels>>,
    /// The pointer is over something a click follows.
    hand: bool,
    /// The footnote definition a click on its reference went to, followed when the button goes up.
    footnote: Option<usize>,
}

/// Whether a click at `offset` follows something: a link or a footnote reference.
fn follows(syntax: &Syntax, offset: usize) -> bool {
    let at = syntax.lines.partition_point(|line| line.range.end < offset);
    let Some(line) = syntax.lines.get(at).filter(|line| line.range.start <= offset) else {
        return false;
    };
    syntax
        .spans
        .get(line.spans.clone())
        .unwrap_or_default()
        .iter()
        .any(|span| matches!(span.kind, SpanKind::Link { .. } | SpanKind::FootnoteRef) && span.range.contains(&offset))
}

#[test]
fn a_stale_hover_past_the_new_end_no_longer_follows_a_link() {
    let source = "[text](page)";
    assert!(follows(&olivin_markdown::syntax(source), 2));
    assert!(!follows(&olivin_markdown::syntax(""), 2));
}

impl Editor {
    /// The pointer over the text: a hand over a link, an arrow elsewhere.
    pub(crate) fn cursor_style(&self) -> CursorStyle {
        if self.block_drag.is_some() {
            return CursorStyle::ClosedHand;
        }
        if !on(self.mode) && matches!(self.block_grip, Some((_, true))) {
            return CursorStyle::OpenHand;
        }
        match (on(self.mode), self.reading.hand) {
            (false, _) => CursorStyle::IBeam,
            (true, true) => CursorStyle::PointingHand,
            (true, false) => CursorStyle::Arrow,
        }
    }

    /// The left button went down.
    pub(crate) fn reading_down(&mut self, event: &MouseDownEvent) {
        self.reading.pressed = Some(event.position);
    }

    /// The left button went up: when the pointer did not move since it went down, a link under it
    /// is followed. A drag that began on a link selects text and follows nothing.
    pub(crate) fn reading_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let pressed = self.reading.pressed.take();
        let footnote = self.reading.footnote.take();
        let plain = !event.modifiers.secondary() && !event.modifiers.shift && event.click_count < 2;
        if !on(self.mode) || event.button != MouseButton::Left || pressed != Some(event.position) || !plain {
            return;
        }
        if let Some(target) = footnote {
            let top = self.layout.borrow().caret(target).y;
            return self.scroll_to(top - self.padding(), cx);
        }
        let offset = self.offset_for(event.position);
        let (url, link) = {
            let layout = self.layout.borrow();
            (layout.url_at(self.buffer.text(), offset), layout.link_at(self.buffer.text(), offset))
        };
        if let Some(url) = url {
            cx.emit(EditorEvent::OpenUrl(url));
        } else if let Some(link) = link {
            cx.emit(EditorEvent::OpenLink(link));
        }
    }

    /// The pointer moved: whether it is over something a click follows.
    pub(crate) fn reading_hover(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !on(self.mode) {
            return;
        }
        let hand = !self.selecting && follows(self.layout.borrow().syntax(), self.offset_for(position));
        if hand != self.reading.hand {
            self.reading.hand = hand;
            cx.notify();
        }
    }

    /// What a block answered a click with, in the reading view: a footnote reference scrolls to its
    /// definition, a task box is ticked and the caret stays where it was.
    pub(crate) fn reading_answer(&mut self, answer: Answer, cx: &mut Context<Self>) -> bool {
        match answer {
            Answer::Pass => false,
            Answer::Repaint => {
                cx.notify();
                true
            }
            Answer::Event(event) => {
                // A press on a picture may still start a selection.
                let taken = !matches!(event, EditorEvent::OpenPicture(_));
                cx.emit(event);
                taken
            }
            Answer::Edit(Edit::Select(target)) => {
                // A click is delivered twice: the page moves when the button goes up, once.
                self.reading.footnote = Some(target.start);
                true
            }
            Answer::Edit(edit) => {
                let (anchor, head) = (self.buffer.anchor(), self.buffer.cursor());
                let changed = self.apply(edit);
                self.buffer.move_to(anchor, false);
                self.buffer.move_to(head, true);
                self.after_edit(changed, cx);
                self.reveal.set(false);
                true
            }
        }
    }

    /// Scrolls to `top` document pixels; the next frame keeps it inside the note.
    pub(crate) fn scroll_to(&mut self, top: Pixels, cx: &mut Context<Self>) {
        if !self.passages.is_child() {
            self.scroll.set(top.max(px(0.)));
            self.reveal.set(false);
            self.hover_again(cx);
            cx.notify();
        }
    }

    /// `up` and `down`: one line. There is no caret to move.
    pub(crate) fn scroll_lines(&mut self, lines: f32, cx: &mut Context<Self>) {
        let line = self.layout.borrow().line_height();
        self.scroll_to(self.scroll.get() + line * lines, cx);
    }

    /// The page keys: a page less one line.
    fn scroll_page(&mut self, direction: f32, cx: &mut Context<Self>) {
        let line = self.layout.borrow().line_height();
        let page = (self.column.get().size.height - line).max(line);
        self.scroll_to(self.scroll.get() + page * direction, cx);
    }

    /// `secondary-home` and `secondary-end`.
    pub(crate) fn scroll_to_edge(&mut self, end: bool, cx: &mut Context<Self>) {
        let top = if end { self.layout.borrow().height() } else { px(0.) };
        self.scroll_to(top, cx);
    }

    pub(crate) fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_page(-1., cx);
    }

    pub(crate) fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_page(1., cx);
    }
}
