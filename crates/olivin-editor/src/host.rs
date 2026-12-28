//! Host-facing editing, scrolling, and attachment events.

use std::ops::Range;
use std::path::PathBuf;

use gpui::{ClipboardEntry, Context, ExternalPaths, ImageFormat, Pixels, Point, Window, point, px};
use olivin_core::Edit;

use crate::{Editor, EditorEvent};

/// An image pasted from the clipboard; the host decides where to save it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Editor {
    /// The caret's byte offset.
    pub fn cursor(&self) -> usize {
        self.buffer.cursor()
    }

    /// The ordered selection, or an empty range at the caret.
    pub fn selection(&self) -> Range<usize> {
        self.buffer.selection().unwrap_or(self.cursor()..self.cursor())
    }

    /// Every selection in text order, including empty selections at carets.
    pub fn selections(&self) -> Vec<Range<usize>> {
        self.buffer.selections()
    }

    /// Applies a host edit as one undo step without revealing the caret.
    pub fn edit(&mut self, edit: &Edit, cx: &mut Context<Self>) -> bool {
        let collapsed = self.buffer.collapse();
        let range = edit.range.clone();
        let source = self.buffer.text();
        if edit.is_empty()
            || range.start > range.end
            || source.get(range.clone()).is_none()
            || self.buffer.clamp_offset(range.start) != range.start
            || self.buffer.clamp_offset(range.end) != range.end
        {
            if collapsed {
                self.after_move(cx);
            }
            return false;
        }
        let anchor = self.buffer.anchor();
        let head = self.buffer.cursor();
        let map = |offset: usize| {
            if offset < range.start {
                offset
            } else if offset >= range.end {
                offset - (range.end - range.start) + edit.text.len()
            } else {
                range.start + edit.text.len()
            }
        };
        let layout = self.layout.borrow();
        let first = layout.index_for_point(point(px(0.), self.scroll.get()));
        // shortcut: unseen wrapped lines and block heights are estimated, upgrade when layout exposes edit deltas.
        let delta = if range.end <= first {
            let removed = source.get(range.clone()).map_or(0, |s| s.bytes().filter(|b| *b == b'\n').count());
            let added = edit.text.bytes().filter(|b| *b == b'\n').count();
            layout.line_height() * (added as f32 - removed as f32)
        } else {
            px(0.)
        };
        drop(layout);
        self.buffer.replace_range(range.clone(), &edit.text);
        self.buffer.move_to(map(anchor), false);
        self.buffer.move_to(map(head), true);
        self.scroll.set((self.scroll.get() + delta).max(px(0.)));
        self.after_edit(true, cx);
        self.reveal.set(false);
        true
    }

    /// Replaces the selection with text as one undo step.
    pub fn insert(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.collapse();
        let changed = self.buffer.replace_range(self.selection(), text);
        self.after_edit(changed, cx);
    }

    /// Mark passages independently of the editor's own find bar.
    pub fn set_highlights(&mut self, mut ranges: Vec<Range<usize>>, cx: &mut Context<Self>) {
        ranges.retain(|r| !r.is_empty() && self.text().get(r.clone()).is_some());
        ranges.sort_unstable_by_key(|r| r.start);
        self.highlights.clear();
        for range in ranges {
            if let Some(last) = self.highlights.last_mut()
                && range.start < last.end
            {
                last.end = last.end.max(range.end);
            } else {
                self.highlights.push(range);
            }
        }
        cx.notify();
    }

    /// First visible line in the last painted frame, in UTF-8 bytes.
    pub fn top_offset(&self) -> usize {
        let top = (self.scroll.get() - self.padding()).max(px(0.));
        self.layout.borrow().index_for_point(point(px(0.), top))
    }

    /// Put the line containing `offset` at the top without moving the selection.
    pub fn scroll_to_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.scroll_target.set(Some(self.text().floor_char_boundary(offset)));
        self.reveal.set(false);
        cx.notify();
    }

    /// The scroll offset in pixels.
    pub fn scroll_top(&self) -> f32 {
        f32::from(self.scroll.get())
    }

    /// Sets the scroll offset, clamped to the layout on the next frame.
    pub fn set_scroll_top(&mut self, top: f32, cx: &mut Context<Self>) {
        self.scroll.set(px(if top.is_finite() { top.max(0.) } else { 0. }));
        self.reveal.set(false);
        cx.notify();
    }

    pub(crate) fn paste_from_clipboard(&mut self, plain: bool, cx: &mut Context<Self>) {
        if !plain && let Some(markdown) = self.pasted_markdown() {
            let range = self.selection();
            let changed = self.buffer.replace_range(range, &markdown);
            self.after_edit(changed, cx);
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        if let Some(text) = item.text() {
            let changed = if self.buffer.multiple() {
                let lines: Vec<_> = text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
                if lines.len() == self.buffer.carets().count() {
                    self.insert_many(|rank| lines.get(rank).copied().unwrap_or_default(), None)
                } else {
                    self.insert_many(|_| &text, None)
                }
            } else {
                self.insert_typed(&text, None)
            };
            self.after_edit(changed, cx);
        } else if !self.is_input() && !self.passages.is_child() {
            for entry in item.into_entries() {
                if let ClipboardEntry::Image(image) = entry {
                    let ext = match image.format {
                        ImageFormat::Png => "png",
                        ImageFormat::Jpeg => "jpg",
                        ImageFormat::Webp => "webp",
                        ImageFormat::Gif => "gif",
                        ImageFormat::Svg => "svg",
                        ImageFormat::Bmp => "bmp",
                        ImageFormat::Tiff => "tiff",
                    };
                    cx.emit(EditorEvent::Pasted(Attachment {
                        name: format!("Pasted image.{ext}"),
                        bytes: image.bytes,
                    }));
                    break;
                }
            }
        }
    }

    /// Insert a link at the window position where the host released a file from the vault.
    pub fn drop_link(&mut self, text: &str, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() || crate::reading::on(self.mode) {
            return;
        }
        self.move_to(self.offset_for(position), cx);
        self.insert(text, cx);
    }

    pub(crate) fn drop_external(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_paths(paths.paths().to_vec(), window.mouse_position(), cx);
    }

    pub(crate) fn drop_paths(&mut self, paths: Vec<PathBuf>, position: Point<Pixels>, cx: &mut Context<Self>) {
        if paths.is_empty() || self.is_input() || self.passages.is_child() || crate::reading::on(self.mode) {
            return;
        }
        self.buffer.collapse();
        let from = self.buffer.cursor();
        self.buffer.move_to(self.offset_for(position), false);
        self.moved(from, cx);
        let at = self.buffer.cursor();
        if !self.drop_html(&paths, at, cx) {
            cx.emit(EditorEvent::Dropped(paths));
        }
    }
}
