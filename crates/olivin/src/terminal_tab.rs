//! Shell tabs. `terminal_restore.rs` starts them and brings them back.

use gpui::{AnyElement, App, Context, Entity, IntoElement, SharedString, Window, div, prelude::*, px};
use olivin_terminal_view::{TerminalView, TerminalViewEvent};
use olivin_ui::{FONT_UI_SMALL, theme};

use super::{SaveState, TabKind, Target, Workspace};
use crate::{named, settings};

// Match the terminal view's defaults when only the size is configured.
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

impl Workspace {
    pub(super) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A tab not yet shown since the start has its number too.
        let mut id = self.next_terminal;
        while self.tabs.iter().any(|tab| tab.target == Target::Terminal(id)) {
            id = id.saturating_add(1);
        }
        let Some(next) = id.checked_add(1) else {
            self.report("No more terminal IDs are available", cx);
            return;
        };
        // Whatever an earlier tab of this number left behind is not this one's.
        self.forget_terminal(id);
        let Some(view) = self.start_terminal(id, window, cx) else { return };
        self.next_terminal = next;
        let target = Target::Terminal(id);
        self.push_tab(target, TabKind::Terminal(view), SaveState::default(), self.groups.focused(), window, cx);
    }

    pub(super) fn terminal_shell(&self) -> Option<&str> {
        self.settings.as_ref().map(|(_, settings)| settings.terminal_shell.trim()).filter(|shell| !shell.is_empty())
    }

    pub(super) fn terminal_font_size(&self) -> u8 {
        self.settings.as_ref().map_or(settings::DEFAULT_TERMINAL_FONT_SIZE, |(_, settings)| settings.terminal_font_size)
    }

    pub(super) fn terminal_family(&self) -> SharedString {
        self.code_family().unwrap_or_else(|| MONOSPACE.into())
    }

    pub(super) fn refresh_terminal_fonts(&self, cx: &mut Context<Self>) {
        let family = self.terminal_family();
        let size = self.terminal_font_size().into();
        for tab in &self.tabs {
            if let TabKind::Terminal(view) = &tab.kind {
                view.update(cx, |view, cx| view.set_font(family.clone(), size, cx));
            }
        }
    }

    pub(super) fn connect_terminal(&self, view: &Entity<TerminalView>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(view, window, |this, view, event: &TerminalViewEvent, _, cx| match event {
            TerminalViewEvent::Title(_) => {
                let id = this.tabs.iter().find_map(|tab| match (&tab.kind, &tab.target) {
                    (TabKind::Terminal(other), Target::Terminal(id)) if other == view => Some(*id),
                    _ => None,
                });
                if let Some(id) = id {
                    this.name_terminal(id, cx);
                }
            }
            TerminalViewEvent::Exit(_) => cx.notify(),
            TerminalViewEvent::Bell => {}
        })
        .detach();
    }
}

pub(super) fn document(view: &Entity<TerminalView>, cx: &App) -> AnyElement {
    let exit = view.read(cx).terminal().exited();
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(div().relative().flex_1().min_h(px(0.)).child(view.clone()))
        .when_some(exit, |body, code| {
            let line =
                code.map_or_else(|| "Process exited".to_owned(), |code| format!("Process exited with code {code}"));
            body.child(
                named(div(), "terminal-exit")
                    .flex_none()
                    .px_2()
                    .text_size(FONT_UI_SMALL)
                    .text_color(theme(cx).text_muted)
                    .child(line),
            )
        })
        .into_any_element()
}
