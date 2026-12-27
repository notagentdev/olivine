//! The help panel of the board: every key and every mouse action, from one table. A test compares the table with
//! the bindings of `bindings()` and the keys of the tools, so neither can change without the other.

use gpui::{ClickEvent, Context, Div, MouseButton, Window, div, prelude::*, px};
use olivin_ui::{FONT_UI_SMALL, IconName, Theme};

use crate::WhiteboardView;
use crate::controls::{Panel, panel};

/// The keys, as `KeyBinding::new` writes them, and what they do.
pub const SHORTCUT_KEYS: &[(&str, &str)] = &[
    ("secondary-z", "Undo"),
    ("secondary-shift-z", "Redo"),
    ("delete", "Remove the selection"),
    ("backspace", "Remove the selection"),
    ("escape", "End the edit, close a panel, go back to Select"),
    ("enter", "Edit the selected card; in a mind map a card after it; end a label"),
    ("shift-1", "Show the whole board"),
    ("shift-2", "Zoom to the selection"),
    ("secondary-a", "Select all"),
    ("tab", "In a mind map: a card under the selected one"),
    ("up", "In a mind map: the card above"),
    ("down", "In a mind map: the card below"),
    ("left", "In a mind map: to the left"),
    ("right", "In a mind map: to the right"),
    ("v", "Tool: Select"),
    ("l", "Tool: Connect"),
    ("s", "Tool: Shape"),
    ("m", "Tool: Mind map"),
    ("p", "Tool: Pen"),
    ("h", "Tool: Highlighter"),
    ("e", "Tool: Eraser"),
    ("space", "Held: drag to move the board, no snapping"),
];

/// The mouse, in the words of the panel.
pub const SHORTCUT_MOUSE: &[(&str, &str)] = &[
    ("Click", "Select a card or a link; a link or a task box in a card does what it says"),
    ("Shift-click", "Add to the selection or take away"),
    ("Double-click", "Edit a card, a note card or a label; on the empty board a new card"),
    ("Drag a card", "Move the selection; with alt a copy; with shift along one axis"),
    ("Drag the empty board", "Select with a box"),
    ("Alt-drag the empty board", "Select with a lasso"),
    ("Drag a handle", "Size the card; with shift keep its ratio"),
    ("Drag a port", "Draw a link; to another port of the same card a loop"),
    ("Drag the end of a link", "Move that end"),
    ("Drag with Connect", "From a card to another card a link; back to the same port a loop"),
    ("Drag with Shape", "A card of the chosen shape over the area dragged"),
    ("Drag with Pen", "A stroke"),
    ("Drag with Highlighter", "A wide, faint stroke"),
    ("Drag with Eraser", "Erase the drawings the pointer crosses"),
    ("Click a mind map +", "A card under that one"),
    ("Click a mind map \u{2212} or its count", "Fold the cards under it; show them again"),
    ("Right click", "The menu of the board, the cards or the link"),
    ("Middle drag, space-drag", "Move the board"),
    ("Wheel", "Move the board; over the selected card scroll its text"),
    ("Secondary-wheel, space-wheel", "Zoom"),
    ("Secondary-click a web card", "Open the page in the browser"),
];

impl WhiteboardView {
    /// Opens the help panel of the keys and the mouse.
    pub fn show_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.panel = Some(Panel::Help);
        cx.notify();
    }

    /// Whether the help panel stands open.
    pub fn shortcuts_shown(&self) -> bool {
        self.panel == Some(Panel::Help)
    }

    /// Whether a control panel stands open over the board, which covers whatever lies under it: the web page
    /// shown over a card gives way to it.
    pub fn panels_shown(&self) -> bool {
        self.panel.is_some()
    }

    /// The help panel, in the middle of the view, while it is open.
    pub(crate) fn help_panel(&self, palette: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.panel != Some(Panel::Help) {
            return None;
        }
        let line = |keys: &str, what: &str| {
            div()
                .flex()
                .gap_2()
                .text_size(FONT_UI_SMALL)
                .child(div().w(px(180.0)).flex_none().text_color(palette.text_muted).child(keys.to_owned()))
                .child(div().flex_1().text_color(palette.text).child(what.to_owned()))
        };
        let close = olivin_ui::icon_button("board-help-close", IconName::Close, cx)
            .debug_selector(|| "board-help-close".to_owned())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|view: &mut WhiteboardView, _: &ClickEvent, _: &mut Window, cx| {
                view.panel = None;
                cx.notify();
            }));
        let mut body = panel(palette)
            .id("board-help")
            .debug_selector(|| "board-help".to_owned())
            .w(px(520.0))
            .max_h(px(480.0))
            .overflow_y_scroll()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(
                div().flex().justify_between().items_center().text_color(palette.text).child("Shortcuts").child(close),
            );
        for (keys, what) in SHORTCUT_KEYS {
            body = body.child(line(keys, what));
        }
        for (mouse, what) in SHORTCUT_MOUSE {
            body = body.child(line(mouse, what));
        }
        Some(div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(body))
    }
}

#[cfg(test)]
mod tests {
    use gpui::Keystroke;

    use super::*;
    use crate::Tool;

    fn parse(key: &str) -> Keystroke {
        Keystroke::parse(key).unwrap()
    }

    #[test]
    fn the_help_panel_of_the_board_names_every_binding_and_every_tool_key() {
        for binding in crate::bindings() {
            let [keystroke] = binding.keystrokes() else { panic!("one keystroke per binding") };
            assert!(
                SHORTCUT_KEYS.iter().any(|(key, _)| parse(key) == *keystroke.inner()),
                "{} is bound but not in the help panel",
                keystroke.unparse()
            );
        }
        for (key, what) in SHORTCUT_KEYS {
            let bound = crate::bindings()
                .iter()
                .any(|binding| binding.keystrokes().first().is_some_and(|keystroke| *keystroke.inner() == parse(key)));
            assert!(bound || Tool::of_key(key).is_some() || *key == "space", "{key} ({what}) does nothing");
        }
        for key in ["v", "l", "s", "m", "p", "h", "e"] {
            assert!(Tool::of_key(key).is_some() && SHORTCUT_KEYS.iter().any(|(listed, _)| *listed == key));
        }
    }

    #[test]
    fn the_help_panel_of_the_board_names_every_dragging_tool_and_every_mark_of_a_mind_map() {
        // Every tool whose work is a drag of the mouse, in the words of its button.
        for (tool, _, _, tooltip) in crate::tools::BAR {
            if matches!(tool, Tool::Select | Tool::MindMap) {
                continue;
            }
            let word = tooltip.split(" (").next().unwrap_or(tooltip);
            let row = format!("Drag with {word}");
            assert!(
                SHORTCUT_MOUSE.iter().any(|(mouse, _)| *mouse == row),
                "{tool:?} works by dragging and \"{row}\" is not in the help panel"
            );
        }
        assert!(
            SHORTCUT_MOUSE.iter().any(|(mouse, _)| mouse.contains("mind map +")),
            "the + of a mind map is not in the help panel"
        );
        assert!(
            SHORTCUT_MOUSE.iter().any(|(mouse, _)| mouse.contains("mind map \u{2212}")),
            "the fold mark of a mind map is not in the help panel"
        );
    }
}
