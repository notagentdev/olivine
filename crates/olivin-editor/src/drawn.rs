//! The formula or the diagram at a place of the text, as a picture. Contract: `docs/contracts.md`, "Stage 26".

use std::sync::Arc;

use gpui::{Pixels, Point, Window, point};

use crate::{Editor, blocks::diagram, math};

/// A picture that the editor draws in place of text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    /// The picture in the colours of the theme.
    pub svg: Arc<str>,
}

/// The formula or diagram the last right click was on, and the text and caret it holds for.
#[derive(Clone, Copy)]
pub(crate) struct Pointed {
    offset: usize,
    version: u64,
    caret: usize,
}

impl Editor {
    /// The formula or the diagram whose text holds the byte `offset`; `None` when there is none, or it has an error or is
    /// not drawn yet.
    pub fn drawn_at(&self, offset: usize) -> Option<Drawn> {
        math::drawn(self, offset).or_else(|| diagram::drawn(self, offset))
    }

    /// The place the export of a picture means: the formula or diagram of the last right click, until the text or the
    /// caret changes, else the caret.
    pub fn drawn_target(&self) -> usize {
        let caret = self.buffer.cursor();
        let pointed = self.state.borrow().pointed;
        pointed
            .filter(|pointed| pointed.version == self.buffer.version() && pointed.caret == caret)
            .map_or(caret, |pointed| pointed.offset)
    }

    /// A right click at `position`, a point of the window: keeps the picture under it for [`Editor::drawn_target`].
    pub(crate) fn point_at_drawn(&self, position: Point<Pixels>, window: &Window) {
        let origin = self.text_origin(self.column.get());
        let formula = || {
            self.layout.borrow().formula_at(point(position.x - origin.x, position.y - origin.y)).map(|offset| {
                // The first line of a block may start with a quote mark or an indent, before its formula.
                let line = self.buffer.text().get(offset..).unwrap_or_default().split('\n').next().unwrap_or_default();
                offset + line.find('$').unwrap_or(0)
            })
        };
        let offset = diagram::at(self, position, window).or_else(formula);
        let (version, caret) = (self.buffer.version(), self.buffer.cursor());
        self.state.borrow_mut().pointed = offset.map(|offset| Pointed { offset, version, caret });
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AnyView, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
    use olivin_ui::{ThemeMode, set_theme_mode};

    use super::*;

    const NOTE: &str =
        "text $a+b$ more\n$$\n\\frac{c}{d}\n$$\n```mermaid\ngraph TD; A-->B;\n```\n# head $x$\nbody $x$ end\n";

    fn open(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|_, cx| Editor::new(NOTE.to_owned(), cx));
        cx.simulate_resize(size(px(800.), px(900.)));
        // The caret stands behind everything, so every formula and the diagram are pictures.
        view.update(cx, |editor, cx| editor.move_to(NOTE.len(), cx));
        settle(&view, cx);
        (view, cx)
    }

    fn settle(view: &Entity<Editor>, cx: &mut VisualTestContext) {
        for _ in 0..4 {
            cx.draw(point(px(0.), px(0.)), size(px(800.), px(900.)), |_, _| AnyView::from(view.clone()));
            cx.run_until_parked();
        }
    }

    fn right_click(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        settle(view, cx);
    }

    /// The middle of the picture of the formula in the line `index`, or of the block that starts there.
    fn formula(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize) -> Point<Pixels> {
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let bounds = layout.math_span_bounds(index).or_else(|| layout.math_block_bounds(index)).expect("a picture");
            editor.text_origin(editor.column.get()) + bounds.center()
        })
    }

    #[gpui::test]
    fn d1fix_a_right_click_on_a_picture_means_that_picture(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let target = |view: &Entity<Editor>, cx: &mut VisualTestContext| {
            view.read_with(cx, |editor, _| (editor.drawn_target(), editor.cursor()))
        };
        for (index, written, within) in [(0, "$a+b$", 0..1), (1, "$$\n\\frac", 0..4)] {
            let at = formula(&view, cx, index);
            right_click(&view, cx, at);
            let (pointed, caret) = target(&view, cx);
            assert_eq!(caret, NOTE.len(), "the caret does not move");
            let start = NOTE.find(written).unwrap();
            assert!((start + within.start..start + within.end).contains(&pointed), "{written}: {pointed}");
            assert!(view.read_with(cx, |editor, _| editor.drawn_at(pointed)).is_some(), "{written}");
        }
        let diagram = cx.update(|window, app| {
            let editor = view.read(app);
            let room = (0..900).find_map(|y| diagram::at(editor, point(px(400.), px(y as f32)), window).map(|_| y));
            point(px(400.), px(room.expect("a diagram") as f32 + 2.))
        });
        right_click(&view, cx, diagram);
        assert_eq!(target(&view, cx).0, NOTE.find("```mermaid").unwrap());
        view.update(cx, |editor, cx| editor.move_to(0, cx));
        assert_eq!(target(&view, cx).0, 0, "a caret that moved on is meant again");
    }

    #[gpui::test]
    fn d1fix_a_picture_has_the_colour_and_size_it_is_drawn_with(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let drawn = |view: &Entity<Editor>, cx: &mut VisualTestContext, at: usize| {
            view.read_with(cx, |editor, _| editor.drawn_at(at)).expect("a picture").svg.to_string()
        };
        let part = |svg: &str, after: &str| svg.split(after).nth(1).unwrap().split('"').next().unwrap().to_owned();
        let width = |svg: &str| part(svg, "width=\"").parse::<f32>().unwrap();
        let (head, body) = (NOTE.find("$x$").unwrap(), NOTE.rfind("$x$").unwrap());
        for _ in 0..3 {
            let mut fills = Vec::new();
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                cx.update(|_, cx| set_theme_mode(mode, cx));
                settle(&view, cx);
                fills.push(part(&drawn(&view, cx, body), "fill=\""));
                let (large, small) = (drawn(&view, cx, head), drawn(&view, cx, body));
                assert!(width(&large) > width(&small), "the text of a heading is larger");
            }
            assert_ne!(fills[0], fills[1], "each theme has its colour");
        }
    }
}
