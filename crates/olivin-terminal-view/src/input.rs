// Ported from NotTerm (MIT), crates/notterm-view/src/lib.rs and elements/terminal_input.rs.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, KeyUpEvent, Keystroke, KeystrokeEvent, Pixels, Point,
    UTF16Selection, Window,
};
use olivin_terminal::alacritty_terminal::term::TermMode;
use olivin_terminal::input::{KeyAction, KeyEvent, KeyModifiers, KittyKeyboard, key_action_to_bytes_kitty};

use crate::TerminalView;

impl TerminalView {
    pub(crate) fn intercept_key(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_key(event, window, cx) {
            return;
        }
        let finding = self.find_focus.is_focused(window);
        let key = &event.keystroke;
        let mods = key.modifiers;
        let app_key = if cfg!(target_os = "macos") { mods.platform } else { mods.control && mods.shift };
        let clipboard = mods.secondary()
            && !mods.alt
            && if cfg!(target_os = "macos") { !mods.control && !mods.shift } else { !mods.platform && mods.shift };
        if finding && !app_key {
            self.press(event, window, cx);
        } else if clipboard && key.key.eq_ignore_ascii_case("v") {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.terminal.clear_selection();
                self.terminal.send_paste(&text);
                cx.notify();
            }
            cx.stop_propagation();
        } else if clipboard && key.key.eq_ignore_ascii_case("c") {
            if let Some(text) = self.terminal.selected_text() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                cx.stop_propagation();
            } else if !cfg!(target_os = "macos") {
                cx.stop_propagation();
            }
        } else if !app_key {
            self.press(event, window, cx);
        }
    }

    pub(crate) fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.pressed_keys.remove(&key.key)
            && self.focus.is_focused(window)
            && let Some(bytes) = self.encode(key, KeyAction::Release)
        {
            self.terminal.send_bytes(&bytes);
            cx.stop_propagation();
        }
    }

    fn press(&mut self, event: &KeystrokeEvent, window: &Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        // GPUI interceptors run before the app keymap but do not expose `is_held`.
        let action = if self.pressed_keys.contains(&key.key) { KeyAction::Repeat } else { KeyAction::Press };
        if self.marked_text.is_empty()
            && !self.find_focus.is_focused(window)
            && let Some(bytes) = self.encode(key, action)
        {
            self.pressed_keys.insert(key.key.clone());
            self.terminal.clear_selection();
            self.terminal.send_bytes(&bytes);
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // Leave text to the platform input handler (including IME and keyboard layout) unless
        // the app keymap would take it. Stopping propagation also stops native text insertion.
        if !window.has_pending_keystrokes() {
            let (bindings, partial) =
                cx.key_bindings().borrow().bindings_for_input(std::slice::from_ref(key), &event.context_stack);
            if bindings.is_empty() && !partial {
                return;
            }
        }
        if let Some(text) =
            key.key_char.as_deref().or_else(|| (key.key == "space" && self.marked_text.is_empty()).then_some(" "))
        {
            self.commit_text(text, window, cx);
        }
        cx.stop_propagation();
    }

    fn commit_text(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        self.marked_text.clear();
        if self.find_focus.is_focused(window) {
            self.type_query(text, cx);
            return;
        }
        let text: String = text
            .chars()
            .filter(|&ch| !cfg!(target_os = "macos") || !('\u{f700}'..='\u{f8ff}').contains(&ch))
            .map(|ch| if ch == '\u{8}' { '\u{7f}' } else { ch })
            .collect();
        if !text.is_empty() {
            self.terminal.clear_selection();
            if text.contains(['\n', '\r']) || text.chars().count() > 64 {
                self.terminal.send_paste(&text);
            } else {
                self.terminal.send_input(&text);
            }
            cx.notify();
        }
    }

    fn encode(&self, key: &Keystroke, action: KeyAction) -> Option<Vec<u8>> {
        let mode = self.terminal.mode();
        let kitty = KittyKeyboard {
            disambiguate: mode.contains(TermMode::DISAMBIGUATE_ESC_CODES),
            report_event_types: mode.contains(TermMode::REPORT_EVENT_TYPES),
            report_alternate_keys: mode.contains(TermMode::REPORT_ALTERNATE_KEYS),
            report_all_keys: mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC),
            report_associated_text: mode.contains(TermMode::REPORT_ASSOCIATED_TEXT),
        };
        let event = KeyEvent {
            key: key.key.clone(),
            key_char: key.key_char.clone(),
            modifiers: KeyModifiers {
                control: key.modifiers.control,
                shift: key.modifiers.shift,
                alt: key.modifiers.alt,
                platform: key.modifiers.platform,
            },
        };
        key_action_to_bytes_kitty(&event, mode.contains(TermMode::APP_CURSOR), kitty, action)
    }
}

impl EntityInputHandler for TerminalView {
    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked_text.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.marked_text.is_empty()).then(|| 0..self.marked_text.encode_utf16().count())
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<_> = self.marked_text.encode_utf16().collect();
        String::from_utf16(units.get(range)?).ok()
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_text(text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        _selected_range: Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        // Preedit is not terminal input. Only send the committed replacement.
        self.marked_text = text.to_owned();
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_text.clear();
    }

    fn bounds_for_range(
        &mut self,
        _range: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.grid.map(|grid| grid.cursor_bounds(&self.terminal))
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
