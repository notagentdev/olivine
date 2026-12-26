//! Live, window-local shell tabs. A saved layout never recreates one.

use gpui::{AnyElement, App, Context, Entity, IntoElement, SharedString, Window, div, prelude::*, px};
use olivin_terminal::{SpawnOptions, Terminal};
use olivin_terminal_view::{TerminalView, TerminalViewEvent};
use olivin_ui::{FONT_UI_SMALL, theme};

use super::{SaveState, Tab, TabKind, Target, Workspace};
use crate::{named, settings};

// Match the terminal view's defaults when only the size is configured.
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

impl Tab {
    pub(super) fn stop_terminal(&self, cx: &App) {
        if let TabKind::Terminal(view) = &self.kind {
            view.read(cx).terminal().kill();
        }
    }
}

impl Workspace {
    pub(super) fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.next_terminal.checked_add(1) else {
            self.report("No more terminal IDs are available", cx);
            return;
        };
        let options = SpawnOptions {
            cwd: olivin_core::plain_path(self.vault_root()),
            program: self.terminal_shell().map(str::to_owned),
            args: Vec::new(),
            env: Vec::new(),
            size: Default::default(),
        };
        let (terminal, events) = match Terminal::spawn(options) {
            Ok(session) => session,
            Err(error) => return self.report(format!("Cannot open terminal: {error}"), cx),
        };
        let view = cx.new(|cx| {
            let mut view = TerminalView::new(terminal, events, window, cx);
            view.set_font(self.terminal_family(), self.terminal_font_size().into(), cx);
            view
        });
        let target = Target::Terminal(self.next_terminal);
        self.next_terminal = next;
        self.push_tab(target, TabKind::Terminal(view), SaveState::default(), self.groups.focused(), window, cx);
    }

    pub(super) fn terminal_shell(&self) -> Option<&str> {
        self.settings.as_ref().map(|(_, settings)| settings.terminal_shell.trim()).filter(|shell| !shell.is_empty())
    }

    pub(super) fn terminal_font_size(&self) -> u8 {
        self.settings.as_ref().map_or(settings::DEFAULT_TERMINAL_FONT_SIZE, |(_, settings)| settings.terminal_font_size)
    }

    fn terminal_family(&self) -> SharedString {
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
            TerminalViewEvent::Title(title) => {
                if let Some(tab) =
                    this.tabs.iter_mut().find(|tab| matches!(&tab.kind, TabKind::Terminal(other) if other == view))
                {
                    tab.terminal_title = (!title.trim().is_empty()).then(|| title.clone());
                    this.refresh_group_bars(cx);
                    cx.notify();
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
