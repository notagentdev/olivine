//! The shared data of both task forms. Declared by the orchestrator; ask before changing a type.

use chrono::NaiveDate;

/// The priority of a task line (T06), highest first. `Normal` has no marker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Highest,
    High,
    Medium,
    #[default]
    Normal,
    Low,
    Lowest,
}

/// What a status means (T12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StatusType {
    #[default]
    Todo,
    InProgress,
    OnHold,
    Done,
    Cancelled,
    NonTask,
}

/// One status of a task line: the character between the brackets, its name, the character a click sets next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub symbol: char,
    pub name: String,
    pub next: char,
    pub kind: StatusType,
}

/// The configured statuses (T11–T13). `Default` is the four built-ins: `' '` Todo → `x`, `x` Done → `' '`,
/// `/` In Progress → `x`, `-` Cancelled → `' '`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusSet {
    pub statuses: Vec<Status>,
}

impl Default for StatusSet {
    fn default() -> Self {
        let status = |symbol, name: &str, next, kind| Status { symbol, name: name.into(), next, kind };
        Self {
            statuses: vec![
                status(' ', "Todo", 'x', StatusType::Todo),
                status('x', "Done", ' ', StatusType::Done),
                status('/', "In Progress", 'x', StatusType::InProgress),
                status('-', "Cancelled", ' ', StatusType::Cancelled),
            ],
        }
    }
}

/// How the fields of a task line are written (T03, T07).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dialect {
    /// Emoji signifiers: `📅 2026-12-13`.
    #[default]
    Emoji,
    /// Dataview fields: `[due:: 2026-12-13]`.
    Dataview,
}

/// One task line of a note, read by `line::parse` and written by `line::write`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskLine {
    /// Everything before the list marker: indentation, `>` of quotes and callouts.
    pub prefix: String,
    /// The list marker with its space: `- `, `* `, `+ `, `1. `, `1) `.
    pub marker: String,
    pub status: char,
    /// The text without the fields and the block id; tags inside it stay where they are.
    pub description: String,
    pub priority: Priority,
    /// Estimated duration in minutes.
    pub estimate: Option<u32>,
    pub created: Option<NaiveDate>,
    pub start: Option<NaiveDate>,
    pub scheduled: Option<NaiveDate>,
    pub due: Option<NaiveDate>,
    pub done: Option<NaiveDate>,
    pub cancelled: Option<NaiveDate>,
    pub times: std::collections::BTreeMap<crate::line::DateField, chrono::NaiveTime>,
    /// The recurrence rule as written (`every week on Monday`), `when done` included.
    pub recurrence: Option<String>,
    /// `keep` or `delete` (T18).
    pub on_completion: Option<String>,
    pub id: Option<String>,
    pub depends_on: Vec<String>,
    /// The block id at the end, without `^`.
    pub block_id: Option<String>,
    /// Fields of the line the codec does not know, kept in their order with their text.
    pub unknown: Vec<String>,
    /// Field names and following description fragments when prose interleaves fields.
    pub field_layout: Vec<(String, String)>,
}

/// One time entry of a task note (H03).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeEntry {
    /// ISO 8601 with offset, as stored.
    pub start: String,
    pub end: Option<String>,
    pub description: Option<String>,
}

/// One reminder of a task note (H01).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reminder {
    pub id: String,
    /// `relative` or `absolute`.
    pub kind: String,
    /// For relative reminders: `due` or `scheduled`.
    pub related_to: Option<String>,
    /// For relative reminders: an ISO 8601 duration, negative before (`-PT15M`).
    pub offset: Option<String>,
    /// For absolute reminders: ISO 8601 date and time.
    pub absolute_time: Option<String>,
    pub description: Option<String>,
}

/// One dependency of a task note (N22).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependency {
    /// The link to the blocking task as written.
    pub uid: String,
    /// `FINISHTOSTART` and the other RFC 9253 kinds, as written.
    pub reltype: String,
    /// An ISO 8601 duration.
    pub gap: Option<String>,
}

/// One task note: the properties of its front matter, read through the property names the user mapped (N04).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskNote {
    pub title: String,
    pub status: String,
    pub priority: String,
    /// `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`, as stored.
    pub due: Option<String>,
    pub scheduled: Option<String>,
    pub contexts: Vec<String>,
    /// Links to project notes, as written.
    pub projects: Vec<String>,
    pub tags: Vec<String>,
    /// Minutes.
    pub time_estimate: Option<u32>,
    /// An RFC 5545 rule (`FREQ=WEEKLY;BYDAY=MO`), with `DTSTART` when stored.
    pub recurrence: Option<String>,
    pub recurrence_anchor: Option<String>,
    pub complete_instances: Vec<String>,
    pub skipped_instances: Vec<String>,
    pub completed_date: Option<String>,
    pub date_created: Option<String>,
    pub date_modified: Option<String>,
    pub time_entries: Vec<TimeEntry>,
    pub reminders: Vec<Reminder>,
    pub blocked_by: Vec<Dependency>,
    pub archived: bool,
    /// Every other property, in its order, kept on write.
    pub extra: serde_json::Map<String, serde_json::Value>,
}
