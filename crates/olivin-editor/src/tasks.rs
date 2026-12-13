//! Task checkbox status menu and field suggestions.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{BoxShadow, Context, KeyBinding, MouseButton, Pixels, Point, anchored, deferred, div, point, px};
use olivin_markdown::syntax::{Line, Syntax};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, RADIUS_S, icon, theme};

use crate::{Down, Editor, EditorEvent, Enter, SuggestKind, SuggestRequest, Up, blocks, suggest};

#[derive(Default)]
pub(crate) struct State {
    statuses: Vec<(char, String)>,
    pub(crate) suggestions: bool,
    pub(crate) menu: Option<Menu>,
}

pub(crate) struct Menu {
    line: usize,
    current: char,
    position: Point<Pixels>,
    pub(crate) selected: usize,
}

pub(crate) fn bindings() -> [KeyBinding; 4] {
    let context = Some("TaskMenu");
    [
        KeyBinding::new("up", Up, context),
        KeyBinding::new("down", Down, context),
        KeyBinding::new("enter", Enter, context),
        KeyBinding::new("escape", suggest::Escape, context),
    ]
}

impl State {
    pub(crate) fn open(&mut self, line: &Line, click: &blocks::Click, syntax: &Syntax) -> bool {
        if self.statuses.is_empty() || click.button != MouseButton::Right || !crate::reading::formats(click.mode) {
            return false;
        }
        let Some((_, task)) = blocks::list::task_of(line) else { return false };
        if !blocks::list::box_bounds(line, click.bounds, click.own).is_some_and(|b| b.contains(&click.point)) {
            return false;
        }
        let index = syntax.lines.partition_point(|row| row.range.start < line.range.start);
        self.menu = Some(Menu { line: index, current: task.symbol, position: click.point, selected: 0 });
        true
    }
}

impl Editor {
    /// The statuses a task checkbox offers on right click: symbol and name, in order. Empty: no menu.
    pub fn set_task_statuses(&mut self, statuses: Vec<(char, String)>, cx: &mut Context<Self>) {
        self.tasks.statuses = statuses;
        self.tasks.menu = None;
        cx.notify();
    }

    /// Whether typing in a task line asks the host for field suggestions (`SuggestKind::Task`).
    pub fn set_task_suggestions(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.tasks.suggestions != on {
            self.tasks.suggestions = on;
            self.update_suggestions(cx);
            cx.notify();
        }
    }

    pub(crate) fn move_status(&mut self, direction: isize, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &mut self.tasks.menu else { return false };
        menu.selected = menu.selected.saturating_add_signed(direction).min(self.tasks.statuses.len().saturating_sub(1));
        cx.notify();
        true
    }

    pub(crate) fn choose_status(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(menu) = self.tasks.menu.take()
            && let Some(&(symbol, _)) = self.tasks.statuses.get(index)
        {
            cx.emit(EditorEvent::TaskStatus { line: menu.line, symbol });
            cx.notify();
        }
    }

    pub(crate) fn task_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let menu = self.tasks.menu.as_ref()?;
        let current = menu.current;
        let at = self.text_origin(self.column.get()) + menu.position;
        let colors = theme(cx).clone();
        let rows = self
            .tasks
            .statuses
            .iter()
            .enumerate()
            .map(|(index, (symbol, name))| {
                div()
                    .id(("task-status", index))
                    .debug_selector(move || format!("task-status-{index}"))
                    .h(px(28.))
                    .flex_none()
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(RADIUS_S)
                    .text_size(FONT_UI_SMALL)
                    .text_color(colors.text)
                    .cursor_pointer()
                    .when(index == menu.selected, |row| row.bg(colors.surface_hover))
                    .hover(move |style| style.bg(colors.surface_hover))
                    .child(div().w(px(16.)).when(*symbol == current, |slot| {
                        slot.debug_selector(move || format!("task-checked-{index}"))
                            .child(icon(IconName::Check).size(px(16.)).text_color(colors.text))
                    }))
                    .child(format!("[{symbol}] {name}"))
                    .on_click(cx.listener(move |editor, _, _, cx| editor.choose_status(index, cx)))
            })
            .collect::<Vec<_>>();
        let panel = div()
            .id("task-menu")
            .w(px(200.))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_M)
            .shadow(vec![BoxShadow {
                color: colors.shadow,
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|editor, _, _, cx| {
                editor.tasks.menu = None;
                cx.notify();
            }))
            .children(rows);
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(panel)))
    }
}

pub(crate) fn query(text: &str, caret: usize, syntax: &Syntax) -> Option<(SuggestRequest, Range<usize>)> {
    let line = syntax.lines.get(syntax.lines.partition_point(|line| line.range.end < caret))?;
    let (_, task) = blocks::list::task_of(line)?;
    if caret <= task.range.end || !suggest::allowed(caret, syntax) {
        return None;
    }
    let before = text.get(task.range.end..caret)?;
    let query = before.rsplit(char::is_whitespace).next()?;
    let kind = SuggestKind::Task { line: text.get(line.range.clone())?.to_owned() };
    Some((SuggestRequest { kind, query: query.to_owned() }, caret - query.len()..caret))
}
