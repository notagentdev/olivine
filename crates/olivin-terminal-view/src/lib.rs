// Ported from NotTerm (MIT), crates/notterm/src/terminal_view.rs.

//! An Olivine terminal tab's drawing and input, independent of the app's tab layout.

use std::collections::HashSet;
use std::sync::Arc;

use async_channel::Receiver;
use gpui::{
    App, ClipboardItem, Context, DispatchPhase, ElementInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    FontFeatures, InteractiveElement, IntoElement, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Render, ScrollWheelEvent, SharedString, Styled, Subscription, Task, Window, canvas,
    div, font, px,
};
use olivin_terminal::{SearchMatch, Terminal, TerminalEvent};
use olivin_ui::{Appearance, theme};

mod box_drawing;
mod find;
mod grid;
mod input;

#[cfg(test)]
mod ui_tests;

use grid::{Grid, Palette};

const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

#[derive(Debug, PartialEq, Eq)]
pub enum TerminalViewEvent {
    Title(String),
    Exit(Option<i32>),
    Bell,
}

pub struct TerminalView {
    terminal: Arc<Terminal>,
    focus: FocusHandle,
    font: Font,
    font_size: f32,
    grid: Option<Grid>,
    focused: bool,
    selecting: bool,
    mouse_button: Option<u8>,
    last_motion_cell: Option<(usize, usize)>,
    scroll_lines: f32,
    pressed_keys: HashSet<String>,
    marked_text: String,
    find: Option<find::Find>,
    find_focus: FocusHandle,
    _events: Task<()>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalView {
    pub fn new(
        terminal: Arc<Terminal>,
        events: Receiver<TerminalEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let _events = cx.spawn(async move |view, cx| {
            while let Ok(event) = events.recv().await {
                if view.update(cx, |_, cx| handle_event(event, cx)).is_err() {
                    break;
                }
            }
        });
        let view = cx.weak_entity();
        let key_focus = focus.clone();
        let find_focus = cx.focus_handle();
        let search_focus = find_focus.clone();
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            if key_focus.is_focused(window) || search_focus.is_focused(window) {
                let _ = view.update(cx, |view, cx| view.intercept_key(event, window, cx));
            }
        });
        let _subscriptions = [
            cx.on_focus(&focus, window, Self::sync_focus),
            cx.on_blur(&focus, window, Self::sync_focus),
            cx.observe_window_activation(window, Self::sync_focus),
            intercept,
        ];
        terminal.set_focused(false);
        terminal.set_light_appearance(theme(cx).appearance == Appearance::Light);
        terminal.set_osc_palette(Palette::new(theme(cx)).osc);
        let mut font = font(MONOSPACE);
        font.features = FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0), ("clig".into(), 0)]));
        Self {
            terminal,
            focus,
            font,
            font_size: 13.,
            grid: None,
            focused: false,
            selecting: false,
            mouse_button: None,
            last_motion_cell: None,
            scroll_lines: 0.,
            pressed_keys: HashSet::new(),
            marked_text: String::new(),
            find: None,
            find_focus,
            _events,
            _subscriptions,
        }
    }

    pub fn terminal(&self) -> &Arc<Terminal> {
        &self.terminal
    }

    pub fn set_font(&mut self, family: SharedString, size: f32, cx: &mut Context<Self>) {
        let size = if size.is_finite() && size > 0. { size } else { 13. };
        if self.font.family != family || self.font_size != size {
            self.font.family = family;
            self.font_size = size;
            cx.notify();
        }
    }

    /// The matches and the current one, as the grid marks them.
    pub(crate) fn marks(&self) -> (Vec<SearchMatch>, usize) {
        self.find.as_ref().map(|find| (find.matches.clone(), find.current)).unwrap_or_default()
    }

    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if std::mem::replace(&mut self.focused, focused) != focused {
            self.terminal.set_focused(focused);
            if !focused {
                self.pressed_keys.clear();
                self.marked_text.clear();
            }
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(grid) = self.grid else { return };
        self.focus.focus(window);
        self.sync_focus(window, cx);
        let (col, row, side) = grid.cell_at(event.position);
        let row = row as i32;
        if event.button == MouseButton::Left && event.modifiers.secondary() {
            let link = self
                .terminal
                .detect_urls()
                .into_iter()
                .find(|link| link.is_url && link.line == row && (link.col..link.col + link.len).contains(&col));
            if let Some(link) = link
                && is_web_link(&link.text)
            {
                cx.open_url(&link.text);
                cx.stop_propagation();
                return;
            }
        }
        if self.terminal.is_mouse_mode() {
            if let Some(button) = mouse_button_code(event.button) {
                self.mouse_button = Some(button);
                self.last_motion_cell = Some((col, row as usize));
                self.terminal.send_mouse_button(button, true, col, row as usize, mouse_mods(event.modifiers));
                cx.stop_propagation();
            }
        } else if event.button == MouseButton::Left {
            self.selecting = true;
            match event.click_count {
                2 => self.terminal.start_word_selection(col, row),
                3.. => self.terminal.start_line_selection(col, row),
                _ => self.terminal.start_selection(col, row, side),
            }
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if let Some(grid) = self.grid
            && let Some(button) = self.mouse_button
            && mouse_button_code(event.button) == Some(button)
        {
            self.mouse_button = None;
            self.last_motion_cell = None;
            if self.terminal.is_mouse_mode() {
                let (col, row, _) = grid.cell_at(event.position);
                self.terminal.send_mouse_button(button, false, col, row, mouse_mods(event.modifiers));
            }
            cx.stop_propagation();
        }
        if event.button == MouseButton::Left && std::mem::take(&mut self.selecting) {
            self.terminal.end_selection();
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(grid) = self.grid else { return };
        let (col, row, side) = grid.cell_at(event.position);
        if self.selecting && event.dragging() {
            self.terminal.update_selection(col, row as i32, side);
            cx.notify();
        } else if self.terminal.is_mouse_mode() && self.last_motion_cell != Some((col, row)) {
            let mods = mouse_mods(event.modifiers);
            if let Some(button) = self.mouse_button {
                if self.terminal.supports_mouse_drag() {
                    self.terminal.send_mouse_drag(button, col, row, mods);
                    self.last_motion_cell = Some((col, row));
                }
            } else if self.terminal.supports_mouse_motion() && event.pressed_button.is_none() {
                self.terminal.send_mouse_motion(col, row, mods);
                self.last_motion_cell = Some((col, row));
            }
        }
    }

    fn scroll(&mut self, event: &ScrollWheelEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(grid) = self.grid else { return };
        let delta = event.delta.pixel_delta(grid.cell.height).y / grid.cell.height;
        self.scroll_lines += delta;
        let lines = self.scroll_lines as i32;
        if lines != 0 {
            self.scroll_lines -= lines as f32;
            if self.terminal.is_mouse_mode() {
                let (col, row, _) = grid.cell_at(event.position);
                let button = if lines > 0 { 64 } else { 65 };
                self.terminal.send_mouse_scroll(button, col, row, lines.unsigned_abs() as usize);
            } else {
                self.terminal.scroll(lines);
                cx.notify();
            }
        }
        cx.stop_propagation();
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_find(cx);
        let find_bar = self.find_bar(window, cx);
        let find_focus = self.find_focus.clone();
        let (matches, current) = self.marks();
        let view = cx.entity();
        let measure = view.clone();
        let focus = self.focus.clone();
        let font = self.font.clone();
        let font_size = px(self.font_size);
        let terminal = self.terminal.clone();
        let grid = canvas(
            move |bounds, window, cx| {
                let grid = Grid::new(bounds, &font, font_size, window);
                measure.update(cx, |view, _| {
                    view.grid = Some(grid);
                    grid.resize(&view.terminal, window.scale_factor());
                });
                (grid, font)
            },
            move |bounds, (grid, font), window, cx| {
                let colors = theme(cx);
                let palette = Palette::new(colors);
                terminal.set_osc_palette(palette.osc);
                terminal.set_light_appearance(colors.appearance == Appearance::Light);
                let focused = focus.is_focused(window) && window.is_window_active();
                grid.paint(&terminal, &palette, &font, focused, (&matches, current), window, cx);
                let drag = view.downgrade();
                let release = drag.clone();
                // Capture release and out-of-bounds motion even when the drag leaves the terminal.
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = release.update(cx, |view, cx| view.mouse_up(event, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && !bounds.contains(&event.position) {
                        let _ = drag.update(cx, |view, cx| {
                            if view.selecting || view.mouse_button.is_some() {
                                view.mouse_move(event, window, cx);
                            }
                        });
                    }
                });
                window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                window.handle_input(&find_focus, ElementInputHandler::new(bounds, view), cx);
            },
        )
        .size_full();

        div()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_key_up(cx.listener(Self::key_up))
            .on_any_mouse_down(cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll_wheel(cx.listener(Self::scroll))
            .relative()
            .child(grid)
            .children(find_bar)
    }
}

fn handle_event(event: TerminalEvent, cx: &mut Context<TerminalView>) {
    match event {
        TerminalEvent::Wakeup => cx.notify(),
        TerminalEvent::Title(title) => cx.emit(TerminalViewEvent::Title(title)),
        TerminalEvent::Exit(status) => cx.emit(TerminalViewEvent::Exit(status)),
        TerminalEvent::Bell => cx.emit(TerminalViewEvent::Bell),
        TerminalEvent::Clipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
    }
}

fn mouse_button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        _ => None,
    }
}

fn mouse_mods(mods: Modifiers) -> u8 {
    u8::from(mods.shift) * 4 + u8::from(mods.alt) * 8 + u8::from(mods.control) * 16
}

// OSC 8 links can contain arbitrary schemes that launch local applications.
fn is_web_link(link: &str) -> bool {
    link.split_once("://").is_some_and(|(scheme, target)| {
        (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
            && !target.is_empty()
            && !target.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    })
}
