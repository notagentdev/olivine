//! The Kanban board view: lanes and cards, the list and table layouts, the board settings
//! (`docs/contracts.md`, "Stage 13: Kanban", "olivin-kanban-view"). Declared by the orchestrator; the three
//! packages fill `board.rs`, `table.rs` and `preferences.rs` and may add fields here only through the orchestrator.

pub mod board;
pub mod preferences;
pub mod table;

use gpui::{Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div};
use olivin_kanban::Board;
use olivin_kanban::ops::Address;
use olivin_kanban::settings::Settings;

/// What the view asks of its host.
#[derive(Clone, Debug, PartialEq)]
pub enum KanbanEvent {
    /// The board after one edit: the host writes it as one undo step.
    Changed(Board),
    OpenLink {
        target: String,
        new_tab: bool,
    },
    ShowMarkdown,
    NewNoteFromCard(Address),
    CopyCardLink(Address),
    MoveToBoard(Address),
    SearchTag(String),
    /// The board's own settings after the settings dialog changed one (`settings::overrides`).
    SettingsChanged(serde_json::Map<String, serde_json::Value>),
}

pub struct KanbanView {
    board: Board,
    settings: Settings,
    focus: FocusHandle,
}

impl KanbanView {
    pub fn new(board: Board, settings: Settings, cx: &mut Context<Self>) -> Self {
        Self { board, settings, focus: cx.focus_handle() }
    }

    /// A change from outside (the file changed on disk).
    pub fn set_board(&mut self, board: Board, cx: &mut Context<Self>) {
        self.board = board;
        cx.notify();
    }

    pub fn set_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings;
        cx.notify();
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }
}

impl EventEmitter<KanbanEvent> for KanbanView {}

impl Focusable for KanbanView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for KanbanView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
