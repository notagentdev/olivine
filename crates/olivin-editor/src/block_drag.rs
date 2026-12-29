//! Drag the grip beside a block. Keep Markdown children with their parent and leave
//! the gaps between blocks, including the original line endings, intact.
use gpui::{Bounds, Context, Pixels, Point, Window, fill, point, px, size};
use olivin_core::Edit;
use olivin_markdown::{BlockKind, blocks};

use crate::{Editor, layout::Layout, reading};

fn relocation(text: &str, from: usize, to: usize) -> Option<(Edit, usize)> {
    let blocks = blocks(text);
    let source = blocks.iter().rev().find(|block| block.own.contains(&from))?;
    let target = blocks.iter().rev().find(|block| block.own.contains(&to) && block.parent == source.parent)?;
    if source.own.start == target.own.start
        || source.kind == BlockKind::FrontMatter
        || target.kind == BlockKind::FrontMatter
    {
        return None;
    }
    let down = source.own.start < target.own.start;
    let (top, bottom) = if down { (source, target) } else { (target, source) };
    let top = crate::format::unit_of(text, &top.whole);
    let bottom = crate::format::unit_of(text, &bottom.whole);
    if top.end > bottom.start {
        return None;
    }
    let gap = text.get(top.end..bottom.start)?;
    let (first, space, last) = if down {
        let middle = gap.trim_start_matches(['\n', '\r']);
        let split = bottom.start.checked_sub(middle.len())?;
        (split..bottom.end, top.end..split, top.clone())
    } else {
        let middle = gap.trim_end_matches(['\n', '\r']);
        let split = top.end + middle.len();
        (bottom.clone(), split..bottom.start, top.start..split)
    };
    let next = if down { top.start + first.len() + space.len() } else { top.start };
    let swapped = format!("{}{}{}", text.get(first)?, text.get(space)?, text.get(last)?);
    Some((Edit { range: top.start..bottom.end, text: swapped }, next))
}

impl Editor {
    fn grip_distance(&self, x: Pixels) -> Pixels {
        self.column.get().left() - self.layout.borrow().gutter_width() - x
    }

    pub(super) fn over_grip(&self, x: Pixels) -> bool {
        (px(21.)..=px(32.)).contains(&self.grip_distance(x))
    }

    pub(super) fn track_block(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.bare || self.is_input() || self.passages.is_child() || reading::on(self.mode) || self.vim_command_mode()
        {
            return;
        }
        let offset = self.offset_for(position);
        let line = self.text().get(..offset).and_then(|before| before.rfind('\n')).map_or(0, |i| i + 1);
        let grip = Some((line, self.over_grip(position.x)));
        if self.block_grip != grip {
            self.block_grip = grip;
            cx.notify();
        }
    }

    pub(super) fn finish_block_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some((from, version)) = self.block_drag.take() else { return false };
        self.block_grip = None;
        cx.notify();
        if self.buffer.version() == version
            && !reading::on(self.mode)
            && self.column.get().contains(&at)
            && let Some((edit, start)) = relocation(self.text(), from, self.offset_for(at))
        {
            self.buffer.collapse();
            let changed = self.buffer.replace_range(edit.range, &edit.text);
            self.buffer.move_to(start, false);
            self.after_edit(changed, cx);
        }
        true
    }

    pub(super) fn paint_grip(&self, layout: &Layout, origin: Point<Pixels>, window: &mut Window, color: gpui::Hsla) {
        let Some((line, _)) = self.block_grip else { return };
        if line >= self.text().len() || reading::on(self.mode) {
            return;
        }
        let top = origin.y + layout.caret(line).y;
        let height = layout.line_height_at(line);
        let left = self.column.get().left() - layout.gutter_width();
        if let Some((from, _)) = self.block_drag {
            let y = if line > from { top + height } else { top };
            window.paint_quad(fill(
                Bounds::new(point(self.column.get().left(), y), size(self.column.get().size.width, px(2.))),
                color,
            ));
        }
        for x in [left - px(30.), left - px(26.)] {
            for dy in [-5., -1., 3.] {
                let p = point(x, top + height / 2. + px(dy));
                window.paint_quad(fill(Bounds::new(p, size(px(2.), px(2.))), color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn dragging_a_list_subtree_is_one_undoable_edit(cx: &mut gpui::TestAppContext) {
        use crate::ui_tests::{focus, open, paint, point_at};
        use gpui::{Modifiers, MouseButton, point, px};

        let source = "- [x] café\r\n  continuation\r\n  - child\r\n\r\n    ```\r\n    α\r\n    ```\r\n\r\n- [ ] last";
        let expected = "- [ ] last\r\n\r\n- [x] café\r\n  continuation\r\n  - child\r\n\r\n    ```\r\n    α\r\n    ```";
        let (view, cx) = open(source, cx);
        focus(&view, cx);
        paint(&view, cx);
        let start = point_at(&view, cx, 0);
        let target = point_at(&view, cx, source.find("- [ ] last").unwrap());
        let grip_x = view
            .read_with(cx, |editor, _| editor.column.get().left() - editor.layout.borrow().gutter_width() - px(26.));
        let grip = point(grip_x, start.y);
        let modifiers = Modifiers::none();
        cx.simulate_mouse_move(grip, None, modifiers);
        cx.simulate_mouse_down(grip, MouseButton::Left, modifiers);
        cx.simulate_mouse_move(target, Some(MouseButton::Left), modifiers);
        cx.simulate_mouse_up(target, MouseButton::Left, modifiers);
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), expected);
        cx.simulate_keystrokes("secondary-z");
        assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), source);
    }

    #[test]
    fn block_grip_rejects_self_and_moves_a_subtree_without_a_final_newline() {
        let text = "- [x] café\r\n  continuation\r\n  - child\r\n\r\n    ```\r\n    α\r\n    ```\r\n\r\n- [ ] last";
        let last = text.find("- [ ] last").unwrap();
        assert!(relocation(text, 0, 0).is_none());
        assert!(relocation(text, 0, text.find("child").unwrap()).is_none());
        let (edit, _) = relocation(text, 0, last).unwrap();
        let mut changed = text.to_owned();
        changed.replace_range(edit.range, &edit.text);
        assert_eq!(
            changed,
            "- [ ] last\r\n\r\n- [x] café\r\n  continuation\r\n  - child\r\n\r\n    ```\r\n    α\r\n    ```"
        );
    }

    #[test]
    fn block_grip_preserves_crlf_and_intervening_blocks() {
        let text = "one\r\n\r\ntwo\r\n\r\nthree\r\n";
        let last = text.find("three").unwrap();
        for (from, to, result) in
            [(0, last, "two\r\n\r\nthree\r\n\r\none\r\n"), (last, 0, "three\r\n\r\none\r\n\r\ntwo\r\n")]
        {
            let (edit, _) = relocation(text, from, to).unwrap();
            let mut changed = text.to_owned();
            changed.replace_range(edit.range, &edit.text);
            assert_eq!(changed, result);
        }
        assert!(relocation("---\nx: 1\n---\n\nbody", 0, 15).is_none());
    }
}
