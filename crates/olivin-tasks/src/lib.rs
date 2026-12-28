//! Tasks in two forms (`docs/contracts.md`, "Stage 15: tasks"; behaviour: `docs/features/tasks.md`): a task line in
//! any note, in the format of the Obsidian plugin "Tasks", and a task note, one Markdown file per task, in the format
//! of the plugin "TaskNotes". No gpui, no disk: functions take text and return text or plans.

pub mod blocks;
pub mod caldav;
pub mod capture;
pub mod dates;
pub mod filter;

pub mod ics;
pub mod line;
pub mod mdbase;
pub mod model;
pub mod notes;
pub mod query;
pub mod recur;
pub mod rrule;
pub mod time;

pub use model::{Dialect, Priority, Status, StatusSet, StatusType, TaskLine, TaskNote};
