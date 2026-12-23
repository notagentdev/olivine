//! The Kanban board view: lanes and cards, the list and table layouts, the board settings
//! (`docs/contracts.md`, "Stage 13: Kanban", "olivin-kanban-view"). Declared by the orchestrator; the three
//! packages fill `board.rs`, `table.rs` and `preferences.rs` and may add fields here only through the orchestrator.

pub mod board;
pub mod preferences;
pub mod table;

use gpui::{Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window};
use std::collections::BTreeMap;

use gpui::Entity;
use olivin_kanban::Board;
use olivin_kanban::ops::{Address, OpError};
use olivin_kanban::projection::LinkedPage;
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
    /// The state of the board and list layouts (`board.rs`).
    pub board_state: board::State,
    /// The board settings dialog while it is open (`preferences.rs`); the board layout draws it as its last child.
    pub preferences: Option<Entity<preferences::PreferencesForm>>,
    /// The global Kanban settings, for "inherit" in the board settings.
    pub(crate) global: serde_json::Map<String, serde_json::Value>,
    /// The metadata of linked notes by link target (M02–M04), set by the host.
    pub(crate) linked: BTreeMap<String, LinkedPage>,
    /// The text of the search field (Q01); the table filters by it too.
    pub(crate) search: String,
}

impl KanbanView {
    pub fn new(board: Board, settings: Settings, cx: &mut Context<Self>) -> Self {
        Self {
            board,
            settings,
            focus: cx.focus_handle(),
            board_state: board::State::default(),
            preferences: None,
            global: serde_json::Map::new(),
            linked: BTreeMap::new(),
            search: String::new(),
        }
    }

    /// A change from outside (the file changed on disk).
    pub fn set_board(&mut self, board: Board, cx: &mut Context<Self>) {
        if self.board != board {
            let old = std::mem::replace(&mut self.board, board);
            self.follow(&old, cx);
        }
        cx.notify();
    }

    pub fn set_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings;
        cx.notify();
    }

    /// The global Kanban settings of the app.
    pub fn set_global(&mut self, global: serde_json::Map<String, serde_json::Value>, cx: &mut Context<Self>) {
        self.global = global;
        cx.notify();
    }

    /// Fresh metadata of linked notes, by link target.
    pub fn set_linked_pages(&mut self, linked: BTreeMap<String, LinkedPage>, cx: &mut Context<Self>) {
        self.linked = linked;
        cx.notify();
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn search_query(&self) -> &str {
        &self.search
    }

    /// Runs one edit on the board; on success emits [`KanbanEvent::Changed`] once (one undo step in the host).
    pub fn edit(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Board) -> Result<(), OpError>,
    ) -> Result<(), OpError> {
        change(&mut self.board)?;
        cx.emit(KanbanEvent::Changed(self.board.clone()));
        cx.notify();
        Ok(())
    }
}

impl EventEmitter<KanbanEvent> for KanbanView {}

impl Focusable for KanbanView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for KanbanView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        board::render(self, window, cx)
    }
}
