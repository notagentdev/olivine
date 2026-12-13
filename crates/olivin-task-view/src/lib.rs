//! The task views (`docs/contracts.md`, "Stage 15: tasks", "olivin-task-view"): query results, the two dialogs,
//! the task note board and the calendar family. Every view emits a [`TaskEvent`]; the app writes.
//! Declared by the orchestrator; the five packages fill their files.

pub mod board;
pub mod calendar;
pub mod dialog;
pub mod note_dialog;
pub mod results;

use chrono::NaiveDate;
use olivin_core::VaultPath;
use olivin_tasks::{TaskLine, TaskNote};

/// A task line as the view saw it: the line's text guards against an edit of a line that changed meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRef {
    pub path: VaultPath,
    pub line: usize,
    pub text: String,
}

/// What a task view asks of its host.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskEvent {
    Toggle(TaskRef),
    SetStatus(TaskRef, char),
    Edit(TaskRef, TaskLine),
    EditNote(VaultPath, TaskNote),
    Open {
        path: VaultPath,
        line: Option<usize>,
        new_tab: bool,
    },
    Create(TaskLine),
    CreateNote(TaskNote),
    Postpone(TaskRef, NaiveDate),
    /// Start (`true`) or stop the timer of a task note.
    Timer(VaultPath, bool),
    /// Several task lines changed together (dependencies, a selection): written all or nothing.
    EditLines(Vec<(TaskRef, TaskLine)>),
    /// Several task notes changed together (a selection, a drop of several): written all or nothing.
    EditNotes(Vec<(VaultPath, TaskNote)>),
    /// Open beside the current tab.
    OpenSide(VaultPath),
    /// Open in a new window.
    OpenWindow(VaultPath),
}
