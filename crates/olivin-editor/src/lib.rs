//! The note editor: plain Markdown text.

pub mod buffer;
pub mod layout;

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollWheelEvent, UTF16Selection, Window, actions, canvas, div, fill, point, px, size,
};
use olivin_core::Link;
use olivin_ui::theme;

use crate::buffer::{Buffer, byte_to_utf16, utf16_to_byte};
use crate::layout::{Column, Layout, MAX_TEXT_WIDTH, PADDING, Style, Viewport};

actions!(
    editor,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        Up,
        Down,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        Save,
        Enter,
        Tab,
    ]
);

/// Binds the editor keys. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("Editor")),
        KeyBinding::new("delete", Delete, Some("Editor")),
        KeyBinding::new("left", Left, Some("Editor")),
        KeyBinding::new("shift-left", SelectLeft, Some("Editor")),
        KeyBinding::new("right", Right, Some("Editor")),
        KeyBinding::new("shift-right", SelectRight, Some("Editor")),
        KeyBinding::new("alt-left", WordLeft, Some("Editor")),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some("Editor")),
        KeyBinding::new("alt-right", WordRight, Some("Editor")),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some("Editor")),
        KeyBinding::new("up", Up, Some("Editor")),
        KeyBinding::new("shift-up", SelectUp, Some("Editor")),
        KeyBinding::new("down", Down, Some("Editor")),
        KeyBinding::new("shift-down", SelectDown, Some("Editor")),
        KeyBinding::new("home", Home, Some("Editor")),
        KeyBinding::new("shift-home", SelectHome, Some("Editor")),
        KeyBinding::new("end", End, Some("Editor")),
        KeyBinding::new("shift-end", SelectEnd, Some("Editor")),
        KeyBinding::new("secondary-up", DocStart, Some("Editor")),
        KeyBinding::new("secondary-shift-up", SelectDocStart, Some("Editor")),
        KeyBinding::new("secondary-down", DocEnd, Some("Editor")),
        KeyBinding::new("secondary-shift-down", SelectDocEnd, Some("Editor")),
        KeyBinding::new("secondary-a", SelectAll, Some("Editor")),
        KeyBinding::new("secondary-c", Copy, Some("Editor")),
        KeyBinding::new("secondary-x", Cut, Some("Editor")),
        KeyBinding::new("secondary-v", Paste, Some("Editor")),
        KeyBinding::new("secondary-z", Undo, Some("Editor")),
        KeyBinding::new("secondary-shift-z", Redo, Some("Editor")),
        KeyBinding::new("secondary-y", Redo, Some("Editor")),
        KeyBinding::new("secondary-s", Save, Some("Editor")),
        KeyBinding::new("enter", Enter, Some("Editor")),
        KeyBinding::new("tab", Tab, Some("Editor")),
    ]);
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditorEvent {
    /// The text was edited.
    Changed,
    /// The user asked to save (`secondary-s`).
    SaveRequested,
    /// The user `secondary`-clicked a link. The editor does not resolve it.
    OpenLink(Link),
}

pub struct Editor {
    buffer: Buffer,
    focus_handle: FocusHandle,
    layout: Rc<RefCell<Layout>>,
    /// The text column, in window pixels. Written by the paint pass.
    column: Rc<Cell<Bounds<Pixels>>>,
    scroll: Rc<Cell<Pixels>>,
    /// Set after an edit or a move, so the next paint scrolls the caret into view.
    reveal: Rc<Cell<bool>>,
    /// The range the IME is composing, in bytes.
    marked: Option<Range<usize>>,
    /// The column a run of up/down keeps.
    column_x: Column,
    selecting: bool,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Editor {
    pub fn new(text: String, cx: &mut Context<Self>) -> Self {
        Self {
            buffer: Buffer::new(text),
            focus_handle: cx.focus_handle(),
            layout: Rc::new(RefCell::new(Layout::new())),
            column: Rc::new(Cell::new(Bounds::new(point(px(0.), px(0.)), size(px(0.), px(0.))))),
            scroll: Rc::new(Cell::new(px(0.))),
            reveal: Rc::new(Cell::new(true)),
            marked: None,
            column_x: Column::default(),
            selecting: false,
        }
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    /// Replaces the whole text, e.g. after the file changed on disk.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.buffer.set_text(text);
        self.marked = None;
        self.column_x.reset();
        self.reveal.set(true);
        cx.notify();
    }

    /// Puts the caret after the last character, without a selection. Emits no
    /// event and records no undo step.
    pub fn move_to_end(&mut self, cx: &mut Context<Self>) {
        self.buffer.doc_end(false);
        self.moved(cx);
    }

    fn after_edit(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.marked = None;
        self.column_x.reset();
        self.reveal.set(true);
        if changed {
            cx.emit(EditorEvent::Changed);
        }
        cx.notify();
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        self.column_x.reset();
        self.reveal.set(true);
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.buffer.delete_backward();
        self.after_edit(changed, cx);
    }

    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.buffer.delete_forward();
        self.after_edit(changed, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.left(false);
        self.moved(cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.left(true);
        self.moved(cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.right(false);
        self.moved(cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.right(true);
        self.moved(cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.word_left(false);
        self.moved(cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.word_left(true);
        self.moved(cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.word_right(false);
        self.moved(cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.word_right(true);
        self.moved(cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.line_start(false);
        self.moved(cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.line_start(true);
        self.moved(cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.line_end(false);
        self.moved(cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.line_end(true);
        self.moved(cx);
    }

    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.doc_start(false);
        self.moved(cx);
    }

    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.doc_start(true);
        self.moved(cx);
    }

    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.doc_end(false);
        self.moved(cx);
    }

    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.doc_end(true);
        self.moved(cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1., false, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(-1., true, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1., false, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_vertical(1., true, cx);
    }

    /// Moves the caret one line up (`direction` -1) or down (1), keeping the
    /// column of the first move of the run on short lines.
    fn move_vertical(&mut self, direction: f32, extend: bool, cx: &mut Context<Self>) {
        let offset = {
            let layout = self.layout.borrow();
            let caret = layout.caret(self.buffer.cursor());
            let x = self.column_x.x(caret.x);
            let y = (caret.y + layout.line_height() * direction).max(px(0.));
            layout.index_for_point(point(x, y))
        };
        self.buffer.move_to(offset, extend);
        // The caret may be clamped on a short line; the run keeps aiming for `x`.
        self.marked = None;
        self.reveal.set(true);
        cx.notify();
    }

    fn enter(&mut self, _: &Enter, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.insert("\n");
        self.after_edit(changed, cx);
    }

    fn tab(&mut self, _: &Tab, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.insert("\t");
        self.after_edit(changed, cx);
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.buffer.undo();
        self.after_edit(changed, cx);
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        let changed = self.buffer.redo();
        self.after_edit(changed, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_all();
        self.moved(cx);
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.buffer.selection().and_then(|range| self.buffer.text().get(range)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.buffer.selection().and_then(|range| self.buffer.text().get(range)) {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
        let changed = self.buffer.delete_selection();
        self.after_edit(changed, cx);
    }

    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let changed = self.insert(&text);
        self.after_edit(changed, cx);
    }

    fn save(&mut self, _: &Save, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(EditorEvent::SaveRequested);
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        self.scroll.set((self.scroll.get() + delta.y).max(px(0.)));
        self.reveal.set(false);
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle);
        let offset = self.offset_for(event.position);
        if event.modifiers.secondary() {
            // A `secondary`-click opens a link and leaves the caret where it is.
            let link = self.layout.borrow().link_at(offset).cloned();
            if let Some(link) = link {
                cx.emit(EditorEvent::OpenLink(link));
                return;
            }
        }
        if event.modifiers.shift {
            self.buffer.move_to(offset, true);
        } else if event.click_count >= 2 {
            self.selecting = false;
            self.buffer.select_word_at(offset);
        } else {
            self.selecting = true;
            self.buffer.move_to(offset, false);
        }
        self.moved(cx);
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        let offset = self.offset_for(event.position);
        self.buffer.move_to(offset, true);
        self.moved(cx);
    }

    /// Inserts `text` in place of the selection, or at the caret.
    fn insert(&mut self, text: &str) -> bool {
        match self.buffer.selection() {
            Some(range) => self.buffer.replace_range(range, text),
            None => self.buffer.insert(text),
        }
    }

    /// The text offset under a point in window pixels.
    fn offset_for(&self, position: Point<Pixels>) -> usize {
        let column = self.column.get();
        let origin = point(position.x - column.left(), position.y - column.top() - px(PADDING) + self.scroll.get());
        self.layout.borrow().index_for_point(origin)
    }

    /// The byte range of an IME range, in UTF-16 units.
    fn byte_range(&self, range_utf16: Range<usize>) -> Range<usize> {
        let text = self.buffer.text();
        utf16_to_byte(text, range_utf16.start)..utf16_to_byte(text, range_utf16.end)
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.buffer.text();
        let range = self.byte_range(range_utf16);
        let range = range.start..range.end.min(text.len());
        *actual_range = Some(byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end));
        text.get(range).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let text = self.buffer.text();
        let reversed = self.buffer.anchor() > self.buffer.cursor();
        let selection = self.buffer.selection();
        let range = selection.unwrap_or_else(|| {
            let caret = self.buffer.cursor();
            caret..caret
        });
        let range = byte_to_utf16(text, range.start)..byte_to_utf16(text, range.end);
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let text = self.buffer.text();
        let marked = self.marked.clone()?;
        Some(byte_to_utf16(text, marked.start)..byte_to_utf16(text, marked.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = match range_utf16 {
            Some(range) => Some(self.byte_range(range)),
            None => self.marked.clone().or_else(|| self.buffer.selection()),
        };
        let changed = match range {
            Some(range) if !range.is_empty() => self.buffer.replace_range(range, new_text),
            _ => self.buffer.insert(new_text),
        };
        self.after_edit(changed, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = match range_utf16 {
            Some(range) => self.byte_range(range),
            None => {
                let fallback = self.marked.clone().or_else(|| self.buffer.selection());
                fallback.unwrap_or_else(|| {
                    let caret = self.buffer.cursor();
                    caret..caret
                })
            }
        };
        let start = range.start;
        let changed = self.buffer.compose(range, new_text);
        // shortcut: the preedit caret sits after the marked text; the IME's own
        // selection inside the preedit is ignored.
        self.marked = if new_text.is_empty() { None } else { Some(start..start + new_text.len()) };
        if changed {
            cx.emit(EditorEvent::Changed);
        }
        self.reveal.set(true);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.byte_range(range_utf16);
        let layout = self.layout.borrow();
        let origin = point(element_bounds.left(), element_bounds.top() + px(PADDING) - self.scroll.get());
        let start = layout.caret(range.start);
        let end = layout.caret(range.end);
        Some(Bounds::from_corners(
            point(origin.x + start.x, origin.y + start.y),
            point(origin.x + end.x, origin.y + end.y + layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(byte_to_utf16(self.buffer.text(), self.offset_for(position)))
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = theme(cx).background;
        let entity = cx.entity();
        let prepaint_entity = entity.clone();
        let paint_entity = entity.clone();
        let prepaint_layout = self.layout.clone();
        let paint_layout = self.layout.clone();
        let prepaint_column = self.column.clone();
        let paint_column = self.column.clone();
        let prepaint_scroll = self.scroll.clone();
        let paint_scroll = self.scroll.clone();
        let prepaint_reveal = self.reveal.clone();
        let paint_focus = self.focus_handle.clone();

        div()
            .key_context("Editor")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .size_full()
            .bg(background)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::tab))
            .on_scroll_wheel(cx.listener(Self::wheel))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width = (bounds.size.width - px(2. * PADDING)).clamp(px(0.), px(MAX_TEXT_WIDTH));
                        let left = bounds.left() + (bounds.size.width - width) / 2.;
                        let column = Bounds::new(point(left, bounds.top()), size(width, bounds.size.height));
                        prepaint_column.set(column);

                        let text_style = window.text_style();
                        let style = Style {
                            font: text_style.font(),
                            size: text_style.font_size.to_pixels(window.rem_size()),
                            color: theme(cx).text,
                            link: theme(cx).accent,
                        };
                        let viewport = Viewport { width, height: bounds.size.height };
                        let editor = prepaint_entity.read(cx);
                        let cursor = editor.buffer.cursor();
                        let mut layout = prepaint_layout.borrow_mut();
                        let mut prepared = layout.prepare(
                            &editor.buffer,
                            window.text_system(),
                            &style,
                            &viewport,
                            prepaint_scroll.get(),
                            cursor,
                        );
                        if prepaint_reveal.get() {
                            prepaint_reveal.set(false);
                            let line_height = layout.line_height();
                            let margin = px(PADDING);
                            let caret = layout.caret(cursor).y;
                            let wanted = if caret - prepared < margin {
                                caret - margin
                            } else if caret + line_height + margin > prepared + viewport.height {
                                caret + line_height + margin - viewport.height
                            } else {
                                prepared
                            };
                            if wanted != prepared {
                                prepared = layout.prepare(
                                    &editor.buffer,
                                    window.text_system(),
                                    &style,
                                    &viewport,
                                    wanted,
                                    cursor,
                                );
                            }
                        }
                        prepaint_scroll.set(prepared);
                    },
                    move |bounds, (), window, cx| {
                        let column = paint_column.get();
                        window.handle_input(&paint_focus, ElementInputHandler::new(column, paint_entity.clone()), cx);

                        let accent = theme(cx).accent;
                        let (selection, cursor) = {
                            let editor = paint_entity.read(cx);
                            (editor.buffer.selection(), editor.buffer.cursor())
                        };
                        let origin = point(column.left(), column.top() + px(PADDING) - paint_scroll.get());
                        let layout = paint_layout.borrow();
                        if let Some(range) = selection {
                            for rect in layout.selection_rects(range, origin) {
                                window.paint_quad(fill(rect, accent.opacity(0.25)));
                            }
                        }
                        layout.paint_text(origin, bounds.size.height, window, cx);
                        if paint_focus.is_focused(window) {
                            let caret = layout.caret(cursor);
                            let rect = Bounds::new(
                                point(origin.x + caret.x, origin.y + caret.y),
                                size(px(2.), layout.line_height()),
                            );
                            window.paint_quad(fill(rect, accent));
                        }
                    },
                )
                .size_full(),
            )
    }
}
