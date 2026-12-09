//! The command palette: match commands by title and run them from a modal.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, Keystroke, Render, Stateful, Window, div,
    prelude::*, px,
};
use olivin_ui::{FONT_UI_SMALLER, RADIUS_S, Theme};

use crate::modal::{self, Modal};
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};
use crate::{commands, keys};

pub struct PaletteRow {
    pub id: &'static str,
    pub title: &'static str,
    pub key: Option<String>,
    pub positions: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteEvent {
    Query(String),
    Run(&'static str),
    Dismiss,
}

pub struct Palette {
    modal: Modal<PaletteRow>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }
}

impl Palette {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { modal: Modal::new("Command palette", PaletteEvent::Query, cx) }
    }

    pub fn set_rows(&mut self, rows: Vec<PaletteRow>, cx: &mut Context<Self>) {
        self.modal.set_rows(rows, cx);
    }

    #[cfg(test)]
    pub(crate) fn rows_for_test(&self) -> &[PaletteRow] {
        self.modal.rows()
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(PaletteEvent::Query, cx);
        self.modal
            .render("palette", "↵ to run", run, content, window, cx)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if let Some(row) = this.modal.selected() {
                    cx.emit(run(row));
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(PaletteEvent::Dismiss)))
    }
}

pub(crate) fn rows(query: &str, recent: &[&'static str], cx: &App) -> Vec<PaletteRow> {
    let commands = commands::all();
    let hotkeys = keys::hotkeys(cx);
    let row = |command: &commands::Command, positions| PaletteRow {
        id: command.id,
        title: command.title,
        key: commands::key_of(command, hotkeys),
        positions,
    };
    if query.trim().is_empty() {
        return recent
            .iter()
            .filter_map(|id| commands::find(id))
            .chain(commands.iter().filter(|command| !recent.contains(&command.id)))
            .map(|command| row(command, Vec::new()))
            .collect();
    }
    let titles: Vec<_> = commands.iter().map(|command| command.title).collect();
    olivin_index::match_names(query, &titles, modal::MAX_ROWS)
        .into_iter()
        .filter_map(|found| commands.get(found.index).map(|command| row(command, found.positions)))
        .collect()
}

fn run(row: &PaletteRow) -> PaletteEvent {
    PaletteEvent::Run(row.id)
}

fn content(line: Stateful<Div>, row: &PaletteRow, colors: &Theme) -> Stateful<Div> {
    line.child(modal::title(&modal::split(row.title, &row.positions), colors)).child(
        div().flex().gap_1().flex_shrink_0().children(row.key.as_deref().into_iter().flat_map(key_chips).map(|key| {
            div()
                .bg(colors.control)
                .rounded(RADIUS_S)
                .px(px(6.))
                .py(px(1.))
                .text_size(FONT_UI_SMALLER)
                .text_color(colors.text_muted)
                .child(key)
        })),
    )
}

pub(crate) fn key_chips(key: &str) -> Vec<String> {
    let mut chips = Vec::new();
    for stroke in key.split_whitespace().filter_map(|stroke| Keystroke::parse(stroke).ok()) {
        let modifiers = stroke.modifiers;
        let labels = [
            (modifiers.function, "function"),
            (modifiers.control, "control"),
            (modifiers.alt, "alt"),
            (modifiers.shift, "shift"),
            (modifiers.platform, "platform"),
        ];
        chips.extend(labels.into_iter().filter(|(on, _)| *on).map(|(_, key)| key_name(key)));
        chips.push(key_name(&stroke.key));
    }
    chips
}

fn key_name(key: &str) -> String {
    if cfg!(target_os = "macos") {
        let symbol = match key {
            "control" => "⌃",
            "alt" => "⌥",
            "shift" => "⇧",
            "platform" => "⌘",
            "enter" => "↵",
            "escape" => "⎋",
            "tab" => "⇥",
            "backspace" => "⌫",
            "delete" => "⌦",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            _ => "",
        };
        if !symbol.is_empty() {
            return symbol.into();
        }
    }
    match key {
        "control" => "Ctrl".into(),
        "alt" => "Alt".into(),
        "shift" => "Shift".into(),
        "platform" if cfg!(target_os = "windows") => "Win".into(),
        "platform" => "Super".into(),
        "function" => "Fn".into(),
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
        _ => key.chars().take(1).flat_map(char::to_uppercase).chain(key.chars().skip(1)).collect(),
    }
}
