//! The quick switcher: a field to type a note's name, and the matches under it.
//! Contract: `docs/contracts.md`.

use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, Focusable, IntoElement, KeyBinding, Render, Stateful, Window,
    actions, div, prelude::*,
};
use olivin_core::VaultPath;
use olivin_ui::Theme;

use crate::FileMatch;
use crate::modal::{self, Modal, parts, split};

// The palette uses the same keys, without CreateFromText.
actions!(switcher, [SelectNext, SelectPrevious, OpenMarked, OpenMarkedRight, CreateFromText, DismissSwitcher]);

/// The key context the panel registers, and every key below asks for.
pub const CONTEXT: &str = "Switcher";

/// What the switcher tells the rest of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// The text of the field changed, and so did the matches wanted.
    Query(String),
    /// A row was chosen: show that file.
    Open(VaultPath),
    OpenRight(VaultPath),
    /// No row fits: make a note with this name.
    Create(String),
    /// The user left the switcher.
    Dismiss,
}

/// One row: a file, as the runs of its name and folder with the matches marked.
struct RowData {
    path: VaultPath,
    /// The file name without `.md`, in runs of (text, matched).
    name: Vec<(String, bool)>,
    /// The folder above it, in runs of (text, matched); empty at the root.
    folder: Vec<(String, bool)>,
}

/// A quick way to a note by name, or to a new one.
pub struct Switcher {
    modal: Modal<RowData>,
    create: bool,
}

impl EventEmitter<SwitcherEvent> for Switcher {}

impl Focusable for Switcher {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.modal.focus_handle(cx)
    }
}

impl Switcher {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { modal: Modal::new("Find or create a note…", SwitcherEvent::Query, cx), create: true }
    }

    pub(crate) fn templates(cx: &mut Context<Self>) -> Self {
        Self { modal: Modal::new("Insert template…", SwitcherEvent::Query, cx), create: false }
    }

    /// Shows `matches`, most wanted first, the first row marked.
    pub fn set_matches(&mut self, matches: Vec<FileMatch>, cx: &mut Context<Self>) {
        self.modal.set_rows(matches.iter().take(modal::MAX_ROWS).map(row_data).collect(), cx);
    }

    /// The text in the field.
    pub fn query(&self, cx: &App) -> String {
        self.modal.query(cx)
    }

    /// How many files the panel offers.
    #[cfg(test)]
    pub(crate) fn count_for_test(&self) -> usize {
        self.modal.rows().len()
    }

    fn open_marked(&mut self, _: &OpenMarked, _: &mut Window, cx: &mut Context<Self>) {
        match self.modal.selected() {
            Some(row) => cx.emit(open(row)),
            None => self.create(cx),
        }
    }

    /// Emits `Create` for the field's text, unless it is blank.
    fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.query(cx).trim().to_string();
        if self.create && !name.is_empty() {
            cx.emit(SwitcherEvent::Create(name));
        }
    }
}

/// Binds the switcher keys. Call once, at startup and in its tests.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrevious, Some(CONTEXT)),
        KeyBinding::new("enter", OpenMarked, Some(CONTEXT)),
        KeyBinding::new("secondary-alt-enter", OpenMarkedRight, Some(CONTEXT)),
        KeyBinding::new("shift-enter", CreateFromText, Some(CONTEXT)),
        KeyBinding::new("escape", DismissSwitcher, Some(CONTEXT)),
    ]);
}

/// What one row shows for a match: the name, and the folder above it.
fn row_data(file: &FileMatch) -> RowData {
    let full = file.path.as_str();
    let name = match file.path.extension() {
        Some(extension) if extension.eq_ignore_ascii_case("md") => file.path.stem(),
        _ => file.path.file_name(),
    };
    let folder = file.path.parent().map_or_else(String::new, |folder| folder.as_str().to_string());
    // The name is the end of the path, and the folder the start of it.
    let name_start = full.len().saturating_sub(name.len());
    let mut name_marks = Vec::new();
    let mut folder_marks = Vec::new();
    for position in &file.positions {
        match position.checked_sub(name_start) {
            Some(offset) => name_marks.push(offset),
            // A mark on the separator or inside `.md` belongs to neither.
            None if *position < folder.len() => folder_marks.push(*position),
            None => {}
        }
    }
    RowData { path: file.path.clone(), name: split(name, &name_marks), folder: split(&folder, &folder_marks) }
}

fn open(row: &RowData) -> SwitcherEvent {
    SwitcherEvent::Open(row.path.clone())
}

fn content(line: Stateful<Div>, row: &RowData, colors: &Theme) -> Stateful<Div> {
    let folder = (!row.folder.is_empty())
        .then(|| div().flex_shrink_0().children(parts(&row.folder, colors.text_faint, colors.text)));
    line.child(modal::title(&row.name, colors)).children(folder)
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.modal.first_query(SwitcherEvent::Query, cx);
        self.modal
            .render("switcher", "↵ to open", open, content, window, cx)
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
            .on_action(cx.listener(Self::open_marked))
            .when(self.create, |panel| {
                panel.on_action(cx.listener(|this, _: &OpenMarkedRight, _, cx| {
                    if let Some(row) = this.modal.selected() {
                        cx.emit(SwitcherEvent::OpenRight(row.path.clone()));
                    }
                }))
            })
            .when(self.create, |panel| panel.on_action(cx.listener(|this, _: &CreateFromText, _, cx| this.create(cx))))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(SwitcherEvent::Dismiss)))
    }
}

#[cfg(test)]
mod tests;
