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

/// Headless tests on gpui's test platform: a real window, so the view lays
/// out, hit-tests, paints and handles mouse and keyboard input for real. No
/// frames run on their own, so every frame here is one the test asked for.
#[cfg(test)]
mod ui_tests {
    use std::cell::RefCell;
    use std::ops::Range;
    use std::rc::Rc;

    use gpui::{
        AnyView, ClipboardItem, Entity, Modifiers, MouseButton, MouseDownEvent, ScrollDelta, ScrollWheelEvent,
        TestAppContext, TouchPhase, VisualTestContext, size,
    };

    use super::*;

    /// The editor fills the window, so window coordinates are view coordinates.
    const WIDTH: f32 = 800.0;
    const HEIGHT: f32 = 600.0;

    /// A view of `text` in its own window, bound, drawn once.
    fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
        cx.update(init);
        let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
        cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
        paint(&view, cx);
        (view, cx)
    }

    /// Draws one frame.
    fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
    }

    /// Resizes the window and draws a frame at the new size.
    fn resize(view: &Entity<Editor>, cx: &mut VisualTestContext, width: f32, height: f32) {
        cx.simulate_resize(size(px(width), px(height)));
        cx.draw(point(px(0.0), px(0.0)), size(px(width), px(height)), |_, _| AnyView::from(view.clone()));
    }

    /// Focuses the editor and draws, which registers its input handler: typing
    /// before that frame goes nowhere.
    fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
        cx.update(|window, _| window.focus(&handle));
        paint(view, cx);
    }

    fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
        view.read_with(cx, |view, _| view.text().to_owned())
    }

    fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.buffer.cursor())
    }

    fn anchor(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
        view.read_with(cx, |view, _| view.buffer.anchor())
    }

    fn selection(view: &Entity<Editor>, cx: &mut TestAppContext) -> Option<Range<usize>> {
        view.read_with(cx, |view, _| view.buffer.selection())
    }

    fn scroll(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.scroll.get())
    }

    fn height(view: &Entity<Editor>, cx: &mut TestAppContext) -> Pixels {
        view.read_with(cx, |view, _| view.layout.borrow().height())
    }

    fn set_text(view: &Entity<Editor>, cx: &mut TestAppContext, text: &str) {
        view.update(cx, |view, cx| view.set_text(text.to_owned(), cx));
    }

    fn select(view: &Entity<Editor>, cx: &mut TestAppContext, range: Range<usize>) {
        view.update(cx, |view, _| view.buffer.select(range));
    }

    /// Whether the caret of `offset` is inside the visible part of the text.
    fn visible(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> bool {
        view.read_with(cx, |view, _| {
            let caret = view.layout.borrow().caret(offset).y;
            let top = view.scroll.get();
            caret >= top && caret <= top + px(HEIGHT)
        })
    }

    /// A point inside the glyph at `offset`, for clicking there.
    fn point_at(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
        view.read_with(cx, |view, _| {
            let column = view.column.get();
            let caret = view.layout.borrow().caret(offset);
            point(column.left() + caret.x + px(2.0), column.top() + px(PADDING) - view.scroll.get() + caret.y + px(3.0))
        })
    }

    /// Clicks on the glyph at `offset`.
    fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_click(at, modifiers);
    }

    /// Presses and releases the left button twice on the glyph at `offset`.
    fn double_click(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let position = point_at(view, cx, offset);
        cx.simulate_event(MouseDownEvent {
            position,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
    }

    fn mouse_down(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_down(at, MouseButton::Left, modifiers);
    }

    fn mouse_up(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize, modifiers: Modifiers) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_up(at, MouseButton::Left, modifiers);
    }

    /// Moves the pointer to `offset` with the left button still held.
    fn drag_to(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    }

    /// Moves the pointer to `offset` with no button held.
    fn hover_at(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
        let at = point_at(view, cx, offset);
        cx.simulate_mouse_move(at, None, Modifiers::none());
    }

    fn wheel(dy: f32, at: Point<Pixels>) -> ScrollWheelEvent {
        ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        }
    }

    /// Collects the events the editor emits.
    fn events(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|app| {
            app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
        });
        log
    }

    /// `count` paragraphs of a document longer than any window.
    fn paragraphs(count: usize) -> String {
        (0..count).map(|index| format!("paragraph {index}\n")).collect()
    }

    #[gpui::test]
    fn drawing_an_empty_document_does_not_panic(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        paint(&view, cx);
        assert_eq!(text(&view, cx), "");
        assert_eq!(caret(&view, cx), 0);

        // A caret, a selection and a click on nothing still paint.
        focus(&view, cx);
        paint(&view, cx);
        view.update(cx, |view, _| view.buffer.select_all());
        paint(&view, cx);
        cx.simulate_click(point(px(10.0), px(10.0)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn drawing_a_long_document_at_its_start_middle_and_end_does_not_panic(cx: &mut TestAppContext) {
        let document = paragraphs(500);
        let (view, cx) = open(&document, cx);

        // The start.
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0));

        // The middle, scrolled with the wheel.
        cx.simulate_event(wheel(1500.0, point(px(400.0), px(300.0))));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0), "the wheel scrolls down");
        assert!(scroll(&view, cx) < height(&view, cx));

        // The end: moving the caret there scrolls it into view.
        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(1500.0));
        assert!(visible(&view, cx, document.len()), "the caret is scrolled into view");

        // And far past the end, which the paint pass clamps.
        view.update(cx, |view, _| view.scroll.set(px(1_000_000.0)));
        paint(&view, cx);
        let end = height(&view, cx) - px(HEIGHT);
        assert!(scroll(&view, cx) == end, "the scroll is clamped to the document: {:?} != {end:?}", scroll(&view, cx));
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_wrapped_and_unwrapped_paragraphs_does_not_panic(cx: &mut TestAppContext) {
        let long = "a long paragraph that wraps several times over, ".repeat(20);
        let (view, cx) = open(&format!("{long}\n\nshort\n{long}"), cx);
        paint(&view, cx);

        // Scroll the caret at the end of the long paragraph past the view.
        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0));

        // A selection across the wrapped lines paints one rect per line.
        view.update(cx, |view, _| view.buffer.select(0..long.len()));
        paint(&view, cx);
        let rects = view.read_with(cx, |view, _| {
            let layout = view.layout.borrow();
            layout.selection_rects(0..long.len(), point(px(0.0), px(0.0)))
        });
        assert!(rects.len() > 1, "a wrapped selection is painted line by line: {}", rects.len());
    }

    #[gpui::test]
    fn drawing_links_at_the_start_middle_and_end_does_not_panic(cx: &mut TestAppContext) {
        let text = "[[Start]] then [[Middle]] then [[End]]";
        let (view, cx) = open(text, cx);
        paint(&view, cx);

        // Each link is at a link range.
        for link in ["Start", "Middle", "End"] {
            let offset = text.find(link).unwrap_or_default();
            let is_link = view.read_with(cx, |view, _| view.layout.borrow().link_at(offset).is_some());
            assert!(is_link, "{link} is a link");
        }
        // The same note with a link at the very start and at the very end.
        set_text(&view, cx, "[[Only]]");
        paint(&view, cx);
        set_text(&view, cx, "text [[End]]");
        paint(&view, cx);
        let link = view.read_with(cx, |view, _| view.layout.borrow().link_at(7).cloned());
        assert!(link.is_some(), "the link at the end of the line is found");
    }

    #[gpui::test]
    fn drawing_wide_glyphs_combining_marks_and_tabs_does_not_panic(cx: &mut TestAppContext) {
        let text = "日本語のテキスト\ne\u{301} combining\n😀👨‍👩‍👧‍👦 family\na\tb\tc\nمرحبا";
        let (view, cx) = open(text, cx);
        paint(&view, cx);

        // The caret sits on every grapheme boundary without panicking.
        let mut offset = 0;
        while offset < text.len() {
            view.update(cx, |view, _| view.buffer.move_to(offset, false));
            paint(&view, cx);
            offset += 1;
        }
        paint(&view, cx);

        // A selection over all of it paints.
        view.update(cx, |view, _| view.buffer.select_all());
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_line_break_styles_does_not_panic(cx: &mut TestAppContext) {
        for text in ["", "\n", "\n\n", "text", "text\n", "one\r\ntwo\r\n", "one\r\n", "a\r\n\r\nb"] {
            let (view, cx) = open(text, cx);
            paint(&view, cx);
            view.update(cx, |view, _| view.buffer.doc_end(false));
            paint(&view, cx);
            view.update(cx, |view, _| view.buffer.select_all());
            paint(&view, cx);
        }
    }

    #[gpui::test]
    fn drawing_in_a_tiny_and_a_wide_window_does_not_panic(cx: &mut TestAppContext) {
        let (view, cx) = open("hello world\nsecond line\n\nthird", cx);

        resize(&view, cx, 40.0, 40.0);
        paint(&view, cx);
        view.update(cx, |view, _| view.buffer.doc_end(false));
        paint(&view, cx);

        resize(&view, cx, 1600.0, 240.0);
        paint(&view, cx);

        resize(&view, cx, WIDTH, HEIGHT);
        paint(&view, cx);
    }

    #[gpui::test]
    fn drawing_a_selection_across_paragraphs_and_past_the_view_does_not_panic(cx: &mut TestAppContext) {
        let document = paragraphs(80);
        let (view, cx) = open(&document, cx);
        paint(&view, cx);

        // Selected from the top to far below the last visible line.
        view.update(cx, |view, cx| {
            view.buffer.select(4..document.len());
            view.moved(cx);
        });
        paint(&view, cx);
        assert!(scroll(&view, cx) > px(0.0));

        // A selection whose anchor is below its caret paints just the same.
        view.update(cx, |view, _| {
            view.buffer.select(4..document.len());
            view.buffer.move_to(4, false);
        });
        paint(&view, cx);
        assert_eq!(selection(&view, cx), None);

        // Every paragraph on screen is painted as the selection reaches it.
        view.update(cx, |view, _| view.scroll.set(px(0.0)));
        paint(&view, cx);
        let lines = view.read_with(cx, |view, _| {
            view.layout.borrow().selection_rects(0..document.len(), point(px(0.0), px(0.0))).len()
        });
        assert!(lines > 1, "the selection paints one rect per visible paragraph: {lines}");
    }

    #[gpui::test]
    fn a_shorter_document_while_scrolled_keeps_the_view_valid(cx: &mut TestAppContext) {
        let (view, cx) = open(&paragraphs(200), cx);
        view.update(cx, |view, _| view.scroll.set(px(2000.0)));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(2000.0));

        set_text(&view, cx, "short");
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0), "there is nothing left to scroll");
        assert_eq!(caret(&view, cx), 0, "the text was replaced under the caret");

        // A selection beyond the new text does not reach the layout.
        set_text(&view, cx, &paragraphs(200));
        select(&view, cx, 0..4000);
        paint(&view, cx);
        set_text(&view, cx, "short");
        paint(&view, cx);
        paint(&view, cx);
    }

    /// Types `keys` after drawing a frame, so the keymap and the input handler
    /// are the ones the last frame installed.
    fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
        paint(view, cx);
        cx.simulate_keystrokes(keys);
        paint(view, cx);
    }

    /// Puts the caret at `offset`, keeping the anchor.
    fn move_caret(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) {
        view.update(cx, |view, _| view.buffer.move_to(offset, false));
    }

    const THREE_LINES: &str = "one two three\nfour five six\nseven";

    #[gpui::test]
    fn typing_inserts_text_and_emits_changed_for_each_edit(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);

        // Nothing holds the focus yet, so there is no input handler and what is
        // typed goes nowhere.
        cx.simulate_input("lost");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "");
        assert!(log.borrow().is_empty());

        focus(&view, cx);
        cx.simulate_input("abc");
        assert_eq!(text(&view, cx), "abc");
        assert_eq!(caret(&view, cx), 3);
        assert_eq!(log.borrow().len(), 3, "one Changed per keystroke");
        assert!(log.borrow().iter().all(|event| *event == EditorEvent::Changed));

        // Typing over a selection replaces it.
        log.borrow_mut().clear();
        view.update(cx, |view, _| view.buffer.select_all());
        cx.simulate_input("xy");
        assert_eq!(text(&view, cx), "xy");
        assert_eq!(log.borrow().len(), 2);

        // Wide glyphs go in whole.
        log.borrow_mut().clear();
        cx.simulate_input("日本語");
        assert_eq!(text(&view, cx), "xy日本語");
        assert_eq!(caret(&view, cx), "xy日本語".len());
        assert_eq!(log.borrow().len(), 3);
        paint(&view, cx);
    }

    #[gpui::test]
    fn set_text_replaces_the_text_without_emitting_changed(cx: &mut TestAppContext) {
        let (view, cx) = open("first", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // A file changed on disk: the editor follows it and says nothing.
        set_text(&view, cx, "second draft");
        paint(&view, cx);
        assert_eq!(text(&view, cx), "second draft");
        assert_eq!(caret(&view, cx), 0);
        assert!(log.borrow().is_empty(), "set_text is not a user edit");

        // The input handler still edits the new text.
        cx.simulate_input("!");
        assert_eq!(text(&view, cx), "!second draft");
        assert_eq!(log.borrow().len(), 1);
        paint(&view, cx);
    }

    #[gpui::test]
    fn every_bound_key_moves_the_caret_and_extends_the_selection(cx: &mut TestAppContext) {
        let (view, cx) = open(THREE_LINES, cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Every case starts at offset 20, inside `five`. The expected caret and
        // selection are what the buffer's own rules make of it.
        let cases: &[(&str, usize, Option<Range<usize>>)] = &[
            ("left", 19, None),
            ("right", 21, None),
            ("shift-left", 19, Some(19..20)),
            ("shift-right", 21, Some(20..21)),
            ("alt-left", 19, None),
            ("alt-right", 24, None),
            ("alt-shift-left", 19, Some(19..20)),
            ("alt-shift-right", 24, Some(20..24)),
            ("home", 14, None),
            ("end", 27, None),
            ("shift-home", 14, Some(14..20)),
            ("shift-end", 27, Some(20..27)),
            ("up", 6, None),
            ("down", 33, None),
            ("shift-up", 6, Some(6..20)),
            ("shift-down", 33, Some(20..33)),
            ("secondary-up", 0, None),
            ("secondary-down", 33, None),
            ("secondary-shift-up", 0, Some(0..20)),
            ("secondary-shift-down", 33, Some(20..33)),
            ("secondary-a", 33, Some(0..33)),
        ];
        for (keys, expected_caret, expected_selection) in cases {
            move_caret(&view, cx, 20);
            press(&view, cx, keys);
            assert_eq!(caret(&view, cx), *expected_caret, "caret after {keys}");
            assert_eq!(selection(&view, cx), *expected_selection, "selection after {keys}");
        }
        assert!(log.borrow().is_empty(), "moving the caret is not an edit");
    }

    #[gpui::test]
    fn a_run_of_up_and_down_keeps_the_column(cx: &mut TestAppContext) {
        let (view, cx) = open("abcdefghij\nabc\nabcdefghij", cx);
        focus(&view, cx);
        move_caret(&view, cx, 8);

        // Down onto the short line clamps the caret, and the run keeps aiming
        // for the column it started on.
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 14);
        press(&view, cx, "down");
        assert_eq!(caret(&view, cx), 23);
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 14);
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 8);

        // Up on the first line stays there instead of running off.
        click(&view, cx, 4, Modifiers::none());
        press(&view, cx, "up");
        assert_eq!(caret(&view, cx), 4);
    }

    #[gpui::test]
    fn enter_and_tab_insert_whitespace(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Both are bound actions, so the character input does not fire twice.
        press(&view, cx, "enter");
        assert_eq!(text(&view, cx), "\n");
        press(&view, cx, "tab");
        assert_eq!(text(&view, cx), "\n\t");
        assert_eq!(caret(&view, cx), 2);
        assert_eq!(log.borrow().len(), 2, "one Changed per key: {:?}", log.borrow());
    }

    #[gpui::test]
    fn backspace_and_delete_take_one_grapheme_or_the_selection(cx: &mut TestAppContext) {
        // A wide glyph, a combining mark and a `\r\n` break are one step each.
        let (view, cx) = open("a😀e\u{301}\r\nb", cx);
        let log = events(&view, cx);
        focus(&view, cx);
        move_caret(&view, cx, 11);

        let steps = [("backspace", "a😀e\u{301}\r\n", 10), ("backspace", "a😀e\u{301}", 8)];
        for (keys, expected, expected_caret) in steps {
            press(&view, cx, keys);
            assert_eq!(text(&view, cx), expected, "after {keys}");
            assert_eq!(caret(&view, cx), expected_caret);
        }
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "a😀");
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "a");
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "");
        assert_eq!(log.borrow().len(), 5);

        // At the start there is nothing left to delete, and nothing is claimed.
        log.borrow_mut().clear();
        press(&view, cx, "backspace");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "");
        assert!(log.borrow().is_empty());

        // Forward delete takes the grapheme after the caret.
        set_text(&view, cx, "😀e\u{301}x");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "e\u{301}x", "one whole wide glyph");
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "x", "one whole combining pair");

        // A selection goes in one step, whichever key deletes it.
        set_text(&view, cx, "keep this");
        select(&view, cx, 0..5);
        press(&view, cx, "backspace");
        assert_eq!(text(&view, cx), "this");
        select(&view, cx, 0..4);
        press(&view, cx, "delete");
        assert_eq!(text(&view, cx), "");
    }

    #[gpui::test]
    fn undo_and_redo_walk_the_edit_history(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // A typed word is one undo step.
        cx.simulate_input("word");
        assert_eq!(view.read_with(cx, |view, _| view.buffer.undo_depth()), 1);
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "");
        press(&view, cx, "secondary-shift-z");
        assert_eq!(text(&view, cx), "word");
        press(&view, cx, "secondary-y");
        assert_eq!(text(&view, cx), "word", "redo with nothing to redo");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "");
        press(&view, cx, "secondary-y");
        assert_eq!(text(&view, cx), "word");

        // Undoing an edit restores the text and says so; a no-op says nothing.
        assert!(log.borrow().len() >= 4);
        log.borrow_mut().clear();
        press(&view, cx, "secondary-shift-z");
        assert!(log.borrow().is_empty(), "a redo of nothing is not a change: {:?}", log.borrow());
        assert_eq!(text(&view, cx), "word");

        // set_text clears the history: the user did not type the old text.
        set_text(&view, cx, "fresh");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), "fresh");
        press(&view, cx, "secondary-z");
        paint(&view, cx);
    }

    #[gpui::test]
    fn copy_cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
        let (view, cx) = open("one\ntwo", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        // Copy leaves the text alone and reports no change.
        select(&view, cx, 0..3);
        press(&view, cx, "secondary-c");
        assert_eq!(text(&view, cx), "one\ntwo");
        assert_eq!(clipboard(cx), "one");
        assert!(log.borrow().is_empty());

        // Copying with no selection keeps whatever was there.
        cx.write_to_clipboard(ClipboardItem::new_string("untouched".to_owned()));
        move_caret(&view, cx, 3);
        press(&view, cx, "secondary-c");
        assert_eq!(clipboard(cx), "untouched");

        // Cut takes the selection out, newline included, in one step.
        log.borrow_mut().clear();
        select(&view, cx, 0..4);
        press(&view, cx, "secondary-x");
        assert_eq!(text(&view, cx), "two");
        assert_eq!(clipboard(cx), "one\n");
        assert_eq!(log.borrow().len(), 1);

        // Paste puts multi-line text in at the caret.
        cx.write_to_clipboard(ClipboardItem::new_string("a\nb".to_owned()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "a\nbtwo");
        assert_eq!(caret(&view, cx), 3);

        // Paste over a selection replaces it.
        select(&view, cx, 0..3);
        cx.write_to_clipboard(ClipboardItem::new_string("x".to_owned()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "xtwo");

        // An empty clipboard pastes nothing and claims no change.
        log.borrow_mut().clear();
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        press(&view, cx, "secondary-v");
        assert_eq!(text(&view, cx), "xtwo");
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn secondary_s_asks_to_save_and_changes_nothing(cx: &mut TestAppContext) {
        let (view, cx) = open("note", cx);
        let log = events(&view, cx);
        focus(&view, cx);

        press(&view, cx, "secondary-s");
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0], EditorEvent::SaveRequested);
        assert_eq!(text(&view, cx), "note");
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn clicking_moves_the_caret_and_focuses_the_editor(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\nsecond line", cx);

        // A click inside a glyph puts the caret at its start. The test platform
        // shapes every glyph at the same width, so this is exact.
        click(&view, cx, 6, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 6);
        assert_eq!(selection(&view, cx), None);

        // The click focused the editor: typing now lands where it was clicked.
        cx.simulate_input("X");
        assert_eq!(text(&view, cx), "alpha Xbeta gamma\nsecond line");

        // On the second line.
        click(&view, cx, 20, Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), 20);

        // Beyond the last line and past the right edge, the caret goes to the
        // end; above and left of the text it goes to the start.
        cx.simulate_click(point(px(700.0), px(500.0)), Modifiers::none());
        paint(&view, cx);
        assert_eq!(caret(&view, cx), text(&view, cx).len());
        cx.simulate_click(point(px(0.0), px(0.0)), Modifiers::none());
        assert_eq!(caret(&view, cx), 0);
    }

    #[gpui::test]
    fn a_double_click_selects_a_word_and_a_shift_click_extends(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\ndelta", cx);

        double_click(&view, cx, 8);
        paint(&view, cx);
        assert_eq!(selection(&view, cx), Some(6..10), "the word under the pointer");
        assert_eq!(caret(&view, cx), 10);

        // A shift-click extends from the anchor the double click left.
        mouse_down(&view, cx, 19, Modifiers::shift());
        assert_eq!(anchor(&view, cx), 6);
        assert_eq!(caret(&view, cx), 19);
        assert_eq!(selection(&view, cx), Some(6..19));
        paint(&view, cx);

        // A double click on a run of spaces selects that run.
        double_click(&view, cx, 10);
        assert_eq!(selection(&view, cx), Some(10..11));
    }

    #[gpui::test]
    fn dragging_selects_from_the_click_to_the_pointer(cx: &mut TestAppContext) {
        let (view, cx) = open("alpha beta gamma\ndelta", cx);

        mouse_down(&view, cx, 0, Modifiers::none());
        assert_eq!(caret(&view, cx), 0);

        // The drag runs across the line break into the next paragraph.
        drag_to(&view, cx, 19);
        assert_eq!(selection(&view, cx), Some(0..19));
        paint(&view, cx);

        // Releasing ends the drag: moving on does not select any more.
        mouse_up(&view, cx, 19, Modifiers::none());
        hover_at(&view, cx, 3);
        assert_eq!(selection(&view, cx), Some(0..19));
        assert_eq!(caret(&view, cx), 19);
    }

    #[gpui::test]
    fn a_secondary_click_on_a_link_opens_it_and_leaves_the_caret(cx: &mut TestAppContext) {
        let (view, cx) = open("see [[Note]] here", cx);
        let log = events(&view, cx);
        move_caret(&view, cx, 0);

        mouse_down(&view, cx, 6, Modifiers::secondary_key());
        mouse_up(&view, cx, 6, Modifiers::secondary_key());
        // The listeners run once per simulated event, so both are checked.
        assert!(!log.borrow().is_empty(), "the link was not opened");
        for event in log.borrow().iter() {
            assert!(matches!(event, EditorEvent::OpenLink(link) if link.target == "Note"), "{:?}", log.borrow());
        }
        assert_eq!(caret(&view, cx), 0, "a secondary click does not move the caret");
        assert_eq!(selection(&view, cx), None);
        paint(&view, cx);

        // A plain click in the same place only moves the caret, and so does a
        // secondary click beside the link.
        log.borrow_mut().clear();
        click(&view, cx, 6, Modifiers::none());
        assert!(log.borrow().is_empty());
        assert_eq!(caret(&view, cx), 6);
        mouse_down(&view, cx, 14, Modifiers::secondary_key());
        mouse_up(&view, cx, 14, Modifiers::secondary_key());
        assert!(log.borrow().is_empty(), "there is no link to open: {:?}", log.borrow());
        assert_eq!(caret(&view, cx), 14);
    }

    #[gpui::test]
    fn the_wheel_scrolls_and_stops_at_both_ends(cx: &mut TestAppContext) {
        let (view, cx) = open(&paragraphs(100), cx);
        let log = events(&view, cx);
        let at = point(px(WIDTH / 2.0), px(HEIGHT / 2.0));

        assert_eq!(scroll(&view, cx), px(0.0));
        cx.simulate_event(wheel(120.0, at));
        paint(&view, cx);
        let down = scroll(&view, cx);
        assert!(down > px(0.0), "the wheel down scrolls down: {down:?}");

        cx.simulate_event(wheel(-60.0, at));
        paint(&view, cx);
        assert!(scroll(&view, cx) < down, "the wheel up scrolls up");

        // Both ends are clamped, and scrolling is not an edit.
        cx.simulate_event(wheel(-100_000.0, at));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), px(0.0));
        cx.simulate_event(wheel(100_000.0, at));
        paint(&view, cx);
        assert_eq!(scroll(&view, cx), height(&view, cx) - px(HEIGHT));
        assert_eq!(caret(&view, cx), 0);
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn move_to_end_reveals_the_caret_without_a_change(cx: &mut TestAppContext) {
        let document = paragraphs(100);
        let (view, cx) = open(&document, cx);
        let log = events(&view, cx);

        view.update(cx, |view, cx| view.move_to_end(cx));
        paint(&view, cx);
        assert_eq!(caret(&view, cx), document.len());
        assert_eq!(selection(&view, cx), None);
        assert!(visible(&view, cx, document.len()), "the caret is scrolled into view");
        assert!(log.borrow().is_empty());
    }

    #[gpui::test]
    fn the_platform_input_handler_reads_and_replaces_ranges(cx: &mut TestAppContext) {
        let (view, cx) = open("hello\nworld", cx);
        focus(&view, cx);

        // The test platform has no input method, so the calls it makes for one
        // are made here: the same surface, called the same way.
        view.update_in(cx, |view, window, cx| {
            assert_eq!(view.text_for_range(0..5, &mut None, window, cx).as_deref(), Some("hello"));

            let selection = view.selected_text_range(true, window, cx);
            assert_eq!(selection.map(|selection| selection.range), Some(0..0));

            // A composition replaces its own preedit, not the text before it.
            view.replace_and_mark_text_in_range(None, "に", None, window, cx);
            view.replace_and_mark_text_in_range(None, "にほ", None, window, cx);
            assert_eq!(view.marked_text_range(window, cx), Some(0..2), "in UTF-16 units");
            assert_eq!(view.text_for_range(0..2, &mut None, window, cx).as_deref(), Some("にほ"));

            // Committing the composition replaces the marked range.
            view.replace_text_in_range(None, "にほん", window, cx);
            assert_eq!(view.marked_text_range(window, cx), None);

            // The geometry calls the platform makes for the caret and the IME.
            let bounds = Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)));
            assert!(view.bounds_for_range(0..3, bounds, window, cx).is_some());
            assert_eq!(view.character_index_for_point(point_at_origin(), window, cx), Some(0));
            view.unmark_text(window, cx);
        });
        assert_eq!(text(&view, cx), "にほんhello\nworld");
        paint(&view, cx);
    }

    /// The top left corner of the text column, where the first glyph starts.
    fn point_at_origin() -> Point<Pixels> {
        point(px(40.0 + 2.0), px(24.0 + 3.0))
    }

    fn clipboard(cx: &mut TestAppContext) -> String {
        cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
    }
}
