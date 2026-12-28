//! The repair of one task note that the collection check names (X01): the choices the user may confirm and the
//! exact text each choice writes. Behaviour: `docs/features/tasks.md`, X01.
//!
//! No disk, no clock, no drawing. [`preview`] takes the whole text of the note together with the view the task
//! index already has of it, and [`Preview::text`] returns the whole text of one confirmed choice, read back with
//! the same parser and the same detection as the check before it is handed out. The host asks the user, then
//! writes: [`Workspace::repair_task_note`] shows the choices of the active note, and
//! [`Workspace::confirm_task_repair`] writes the one choice the user confirmed, after it reads the note again.
//!
//! One value is filled and the other is never touched: a note that already has a created time or a status is not
//! a repair. Everything the repair does not name stays byte for byte as it was, unknown front matter keys,
//! comments and the body included, and a line that already exists is filled where it stands instead of being
//! written a second time.

use std::{ops::Range, time::SystemTime};

use chrono::Local;
use gpui::{Context, Window, prelude::*};
use olivin_core::{Edit, VaultPath};
use olivin_tasks::{TaskNote, mdbase, notes};
use serde_json::json;

use super::task_repair_dialog::RepairDialog;
use crate::workspace::{Workspace, task_tab::index};

/// Everything a preview reads, all borrowed: the record of the collection check, the whole text of the note, the
/// field names and the detection of the settings, the file-created time when the host knows it, and the statuses
/// the user set up.
pub(crate) struct Request<'a> {
    /// The record the check found invalid; only its two values matter, the path is the host's.
    pub(crate) record: &'a mdbase::Record,
    /// The whole note: front matter, closing fence and body.
    pub(crate) text: &'a str,
    /// The property names of the settings (N04).
    pub(crate) fields: &'a notes::FieldMap,
    /// How the settings detect a task note.
    pub(crate) identifier: &'a notes::Identifier,
    /// The created time of the file, when the host knows one.
    pub(crate) created: Option<&'a str>,
    /// The statuses the user set up, in the order they are offered.
    pub(crate) statuses: &'a [&'a str],
}

/// Why a repair cannot be offered, or why a choice cannot be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The text does not begin with front matter.
    NoFrontMatter,
    /// The front matter is not one plain YAML mapping, so it is never rewritten.
    Malformed,
    /// The detection of the settings does not call this note a task note.
    NotATask,
    /// The detection setting itself cannot work, e.g. a task property without a name.
    Detection(String),
    /// The text of the note and the record of the check disagree: the check is out of date.
    Stale,
    /// The field a repair fills stands on more than one line.
    Duplicate(String),
    /// The created time and the status would be written to one and the same field.
    Ambiguous,
    /// A field name of the settings cannot be written as a plain YAML key.
    UnsafeField(String),
    /// A value cannot be written as one plain line.
    UnsafeValue,
    /// The record misses nothing, so there is nothing to repair.
    NothingToRepair,
    /// The settings and the file leave no value to offer.
    NoOffer,
    /// The choice is not one of [`Preview::choices`].
    NotOffered,
    /// The same value is offered twice.
    Repeated(String),
    /// The text of a choice does not read back as the record that choice promises.
    Unreadable,
}

impl Refusal {
    /// One line for the status bar.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::NoFrontMatter => "TaskNotes: the note has no front matter".into(),
            Self::Malformed => "TaskNotes: the front matter is not one YAML mapping".into(),
            Self::NotATask => "TaskNotes: the note is not a task note".into(),
            Self::Detection(reason) => format!("TaskNotes: cannot detect task notes: {reason}"),
            Self::Stale => "TaskNotes: the note changed since the check, check again".into(),
            Self::Duplicate(key) => format!("TaskNotes: the note has {key} more than once"),
            Self::Ambiguous => "TaskNotes: the created time and the status would share one field".into(),
            Self::UnsafeField(key) => format!("TaskNotes: {key} is not a field name that can be written"),
            Self::UnsafeValue => "TaskNotes: that value cannot be written on one line".into(),
            Self::NothingToRepair => "TaskNotes: the note already has a created time or a status".into(),
            Self::NoOffer => "TaskNotes: no repair is offered for this note".into(),
            Self::NotOffered => "TaskNotes: that repair is not one of the choices".into(),
            Self::Repeated(value) => format!("TaskNotes: {value} is offered twice"),
            Self::Unreadable => "TaskNotes: the repaired text does not read back".into(),
        }
    }
}

/// One line a repair fills, as a range inside the front matter. The line ends before its own line ending, which
/// stays in the text; the comment of a line that has one is kept after the value.
#[derive(Clone)]
struct Slot {
    range: Range<usize>,
    comment: Option<String>,
}

/// The choices of one note and everything the exact text of each one needs.
#[derive(Clone)]
pub(crate) struct Preview {
    record: mdbase::Record,
    before: TaskNote,
    fields: notes::FieldMap,
    head: String,
    front: String,
    tail: String,
    ending: String,
    created_key: String,
    status_key: String,
    created_line: Option<Slot>,
    status_line: Option<Slot>,
    offers: Vec<mdbase::Repair>,
}

impl Preview {
    /// The repairs the user may confirm, in the order the check offers them.
    pub(crate) fn choices(&self) -> &[mdbase::Repair] {
        &self.offers
    }

    /// The whole text of the note after the confirmed choice: one field filled, nothing else touched.
    pub(crate) fn text(&self, choice: &mdbase::Repair) -> Result<String, Refusal> {
        if !self.offers.contains(choice) {
            return Err(Refusal::NotOffered);
        }
        let line = self.line(choice)?;
        let slot = match choice {
            mdbase::Repair::Created(_) => &self.created_line,
            mdbase::Repair::Status(_) => &self.status_line,
        };
        let front = match slot {
            Some(slot) => {
                let mut front = String::with_capacity(self.front.len() + line.len() + 2);
                let start = self.front.get(..slot.range.start).ok_or(Refusal::Unreadable)?;
                front.push_str(start);
                front.push_str(&line);
                if let Some(comment) = &slot.comment {
                    front.push(' ');
                    front.push_str(comment);
                }
                let rest = self.front.get(slot.range.end..).ok_or(Refusal::Unreadable)?;
                front.push_str(rest);
                front
            }
            None => {
                let mut front = String::with_capacity(self.front.len() + line.len() + self.ending.len());
                front.push_str(&self.front);
                front.push_str(&line);
                front.push_str(&self.ending);
                front
            }
        };
        let mut candidate = String::with_capacity(self.head.len() + front.len() + self.tail.len());
        candidate.push_str(&self.head);
        candidate.push_str(&front);
        candidate.push_str(&self.tail);
        self.verify(&candidate, choice)
    }

    /// The line of the field, without its line ending, written the way the settings name the field.
    fn line(&self, choice: &mdbase::Repair) -> Result<String, Refusal> {
        let key = match choice {
            mdbase::Repair::Created(_) => &self.created_key,
            mdbase::Repair::Status(_) => &self.status_key,
        };
        let value = choice.value();
        if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
            return Err(Refusal::UnsafeValue);
        }
        let mut properties = mdbase::Properties::new();
        properties.insert(key.clone(), json!(value));
        let emitted = mdbase::emit(properties).ok_or(Refusal::UnsafeValue)?;
        let line = emitted.trim_end_matches(['\n', '\r']);
        if line.contains(['\n', '\r']) || line.starts_with("---") {
            return Err(Refusal::UnsafeValue);
        }
        let read = mdbase::properties(&format!("{line}\n")).ok_or(Refusal::UnsafeValue)?;
        if read.get(key) != Some(&json!(value)) {
            return Err(Refusal::UnsafeValue);
        }
        Ok(line.to_owned())
    }

    /// The text of the choice, after it proves to read back as exactly the record the choice promises.
    fn verify(&self, candidate: &str, choice: &mdbase::Repair) -> Result<String, Refusal> {
        let range = index::front(candidate).ok_or(Refusal::Unreadable)?;
        let front = candidate.get(range).ok_or(Refusal::Unreadable)?;
        if mdbase::properties(front).is_none() {
            return Err(Refusal::Unreadable);
        }
        let after = notes::read(front, &self.fields);
        let mut expected = self.before.clone();
        match choice {
            mdbase::Repair::Created(value) => expected.date_created = Some(value.clone()),
            mdbase::Repair::Status(value) => expected.status = value.clone(),
        }
        let wanted = mdbase::repair(&self.record, choice);
        let reads = after == expected
            && present(after.date_created) == present(wanted.created)
            && present(Some(after.status)) == present(wanted.status);
        if !reads {
            return Err(Refusal::Unreadable);
        }
        Ok(candidate.to_owned())
    }
}

/// The repairs for one note, or why none can be offered.
pub(crate) fn preview(request: &Request<'_>) -> Result<Preview, Refusal> {
    let front_range = index::front(request.text).ok_or(Refusal::NoFrontMatter)?;
    let head = request.text.get(..front_range.start).ok_or(Refusal::Unreadable)?.to_owned();
    let front = request.text.get(front_range.clone()).ok_or(Refusal::Unreadable)?.to_owned();
    let tail = request.text.get(front_range.end..).ok_or(Refusal::Unreadable)?.to_owned();
    if mdbase::properties(&front).is_none() {
        return Err(Refusal::Malformed);
    }
    match request.identifier.matches(&front) {
        Ok(true) => {}
        Ok(false) => return Err(Refusal::NotATask),
        Err(reason) => return Err(Refusal::Detection(reason)),
    }
    let before = notes::read(&front, request.fields);
    if present(before.date_created.clone()) != present(request.record.created.clone())
        || present(Some(before.status.clone())) != present(request.record.status.clone())
    {
        return Err(Refusal::Stale);
    }
    if present(request.record.created.clone()).is_some() || present(request.record.status.clone()).is_some() {
        return Err(Refusal::NothingToRepair);
    }
    let created_key = request.fields.key("dateCreated").to_owned();
    let status_key = request.fields.key("status").to_owned();
    if created_key == status_key {
        return Err(Refusal::Ambiguous);
    }
    if !writable(&created_key) {
        return Err(Refusal::UnsafeField(created_key));
    }
    if !writable(&status_key) {
        return Err(Refusal::UnsafeField(status_key));
    }
    let created_line = slot(&front, &created_key)?;
    let status_line = slot(&front, &status_key)?;
    let mut offers = Vec::new();
    for repair in mdbase::repairs(request.record, request.created, request.statuses) {
        if offers.contains(&repair) {
            return Err(Refusal::Repeated(repair.value().to_owned()));
        }
        offers.push(repair);
    }
    let ending = if front.contains("\r\n") || head.contains("\r\n") { "\r\n" } else { "\n" };
    Ok(Preview {
        record: request.record.clone(),
        before,
        fields: request.fields.clone(),
        head,
        front,
        tail,
        ending: ending.to_owned(),
        created_key,
        status_key,
        created_line,
        status_line,
        offers,
    })
}

/// The line of `key` in the front matter, when the note already has one for a value that counts as missing.
fn slot(front: &str, key: &str) -> Result<Option<Slot>, Refusal> {
    let mut found = None;
    let mut offset = 0;
    for raw in front.split_inclusive('\n') {
        let base = offset;
        offset += raw.len();
        let line = raw.strip_suffix("\r\n").or_else(|| raw.strip_suffix('\n')).unwrap_or(raw);
        let Some((head, rest)) = line.split_once(':') else { continue };
        if head.starts_with([' ', '\t']) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
            continue;
        }
        if bare_key(head.trim_end()) != key {
            continue;
        }
        if found.is_some() {
            return Err(Refusal::Duplicate(key.to_owned()));
        }
        let comment = rest.trim_start().starts_with('#').then(|| rest.trim().to_owned());
        if comment.is_none() && !missing(rest) {
            return Err(Refusal::Stale);
        }
        found = Some(Slot { range: base..base + line.len(), comment });
    }
    Ok(found)
}

/// A key as the YAML reader sees it: a matching pair of quotes around it is not part of the name.
fn bare_key(key: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = key.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return inner;
        }
    }
    key
}

/// A field name that the YAML writer gives back as itself, so the line the repair writes is the line the settings
/// name: an ordinary key, not a number, not a reserved word, nothing that means something to YAML.
fn writable(key: &str) -> bool {
    if key.trim() != key {
        return false;
    }
    let Some(first) = key.chars().next() else { return false };
    let ordinary = first.is_alphabetic() || first == '_';
    let rest = key.chars().skip(1).all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '));
    let reserved = matches!(key.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "on" | "off");
    ordinary && rest && !reserved
}

/// A value that counts as missing: blank, or the several ways YAML writes nothing.
fn missing(value: &str) -> bool {
    matches!(value.trim(), "" | "~" | "null" | "Null" | "NULL" | "\"\"" | "''")
}

/// The value when it counts, `None` when it is missing.
fn present(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

/// The created time of a file the way a note writes one.
fn created_text(time: SystemTime) -> String {
    chrono::DateTime::<Local>::from(time).format("%Y-%m-%dT%H:%M:%S").to_string()
}

impl Workspace {
    /// The choices of the active task note, in the dialog that asks the user which one to write.
    pub(in crate::workspace) fn repair_task_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.active_note() else {
            return self.report("TaskNotes: open a task note first", cx);
        };
        let Some(note) = self.tasks.index.notes.get(&path).cloned() else {
            return self.report(Refusal::NotATask.reason(), cx);
        };
        let Some(text) = self.task_source(&path, cx) else {
            return self.report(format!("TaskNotes: cannot read {path}"), cx);
        };
        let created = self.session.vault().times(&path).created.map(created_text);
        let choices = notes::statuses();
        let statuses: Vec<&str> = choices.iter().map(|choice| choice.value.as_str()).collect();
        let record = mdbase::Record {
            path: path.clone(),
            created: note.date_created.clone(),
            status: Some(note.status.clone()),
        };
        let offered = {
            let request = Request {
                record: &record,
                text: &text,
                fields: &self.tasks.index.fields,
                identifier: &self.tasks.index.identifier,
                created: created.as_deref(),
                statuses: &statuses,
            };
            preview(&request)
        };
        let shown = match offered {
            Ok(shown) if !shown.choices().is_empty() => shown,
            Ok(_) => return self.report(Refusal::NoOffer.reason(), cx),
            Err(refusal) => return self.report(refusal.reason(), cx),
        };
        let workspace = cx.weak_entity();
        let view = cx.new(|cx| RepairDialog::new(path, text, shown, workspace, cx));
        self.show_task_dialog(view, window, cx);
    }

    /// Write the confirmed choice of one shown preview, only while the note is still the text the preview read.
    /// Answers whether the note was written; every refusal is reported instead and nothing is changed.
    pub(in crate::workspace) fn confirm_task_repair(
        &mut self,
        path: &VaultPath,
        before: &str,
        preview: &Preview,
        choice: &mdbase::Repair,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.active_note().as_ref() != Some(path) || self.task_source(path, cx).as_deref() != Some(before) {
            self.report(Refusal::Stale.reason(), cx);
            return false;
        }
        let after = match preview.text(choice) {
            Ok(after) => after,
            Err(refusal) => {
                self.report(refusal.reason(), cx);
                return false;
            }
        };
        let (Some(made), Some(wanted)) = (index::front(before), index::front(&after)) else {
            self.report(Refusal::Unreadable.reason(), cx);
            return false;
        };
        let Some(front) = after.get(wanted) else {
            self.report(Refusal::Unreadable.reason(), cx);
            return false;
        };
        let edit = Edit { range: made, text: front.to_owned() };
        self.apply_task_edits(Some(vec![(path.clone(), before.to_owned(), edit)]), cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use olivin_core::VaultPath;

    use super::*;

    const INVALID: &str = "---\ntitle: Both\ntags:\n  - task\n---\nBody.\n";

    struct Case {
        text: &'static str,
        fields: notes::FieldMap,
        identifier: notes::Identifier,
        record: mdbase::Record,
    }

    impl Case {
        fn new() -> Self {
            Self {
                text: INVALID,
                fields: notes::FieldMap::default(),
                identifier: notes::Identifier::default(),
                record: mdbase::Record {
                    path: VaultPath::new("Tasks/note.md").unwrap(),
                    created: None,
                    status: Some(String::new()),
                },
            }
        }

        fn preview(&self, created: Option<&str>, statuses: &[&str]) -> Result<Preview, Refusal> {
            let request = Request {
                record: &self.record,
                text: self.text,
                fields: &self.fields,
                identifier: &self.identifier,
                created,
                statuses,
            };
            preview(&request)
        }
    }

    #[test]
    fn the_choices_follow_the_order_of_the_check() {
        let case = Case::new();
        let preview = case.preview(Some("2026-01-01T10:00:00"), &["open", "done"]).unwrap();
        let expected = [
            mdbase::Repair::Created("2026-01-01T10:00:00".into()),
            mdbase::Repair::Status("open".into()),
            mdbase::Repair::Status("done".into()),
        ];
        assert_eq!(preview.choices(), expected.as_slice());
    }

    #[test]
    fn a_status_repair_writes_one_line_before_the_closing_fence() {
        let case = Case::new();
        let preview = case.preview(None, &["open"]).unwrap();
        let text = preview.text(&mdbase::Repair::Status("open".into())).unwrap();
        assert_eq!(text, "---\ntitle: Both\ntags:\n  - task\nstatus: open\n---\nBody.\n");
    }

    #[test]
    fn a_created_repair_writes_the_time_as_one_quoted_value() {
        let case = Case::new();
        let preview = case.preview(Some("2026-01-01T10:00:00"), &[]).unwrap();
        let text = preview.text(&mdbase::Repair::Created("2026-01-01T10:00:00".into())).unwrap();
        assert_eq!(text, "---\ntitle: Both\ntags:\n  - task\ndateCreated: \"2026-01-01T10:00:00\"\n---\nBody.\n");
    }

    #[test]
    fn a_windows_note_keeps_its_line_endings_and_its_body() {
        let mut case = Case::new();
        case.text = "---\r\ntitle: Both\r\ntags:\r\n  - task\r\n---\r\nBody.\r\n";
        let preview = case.preview(None, &["open"]).unwrap();
        let text = preview.text(&mdbase::Repair::Status("open".into())).unwrap();
        assert_eq!(text, "---\r\ntitle: Both\r\ntags:\r\n  - task\r\nstatus: open\r\n---\r\nBody.\r\n");
    }

    #[test]
    fn a_blank_line_is_filled_where_it_stands_and_keeps_its_comment() {
        let mut case = Case::new();
        case.text = "---\ntitle: Both\ntags:\n  - task\ndateCreated:   # from the file\n---\nBody.\n";
        let preview = case.preview(Some("2026-01-01T10:00:00"), &[]).unwrap();
        let text = preview.text(&mdbase::Repair::Created("2026-01-01T10:00:00".into())).unwrap();
        assert_eq!(
            text,
            "---\ntitle: Both\ntags:\n  - task\ndateCreated: \"2026-01-01T10:00:00\" # from the file\n---\nBody.\n"
        );
    }

    #[test]
    fn a_quoted_empty_status_is_replaced() {
        let mut case = Case::new();
        case.text = "---\ntitle: Both\ntags:\n  - task\nstatus: \"\"\n---\nBody.\n";
        let preview = case.preview(None, &["done"]).unwrap();
        let text = preview.text(&mdbase::Repair::Status("done".into())).unwrap();
        assert_eq!(text, "---\ntitle: Both\ntags:\n  - task\nstatus: done\n---\nBody.\n");
    }

    #[test]
    fn a_choice_that_was_not_offered_is_refused() {
        let case = Case::new();
        let preview = case.preview(None, &["open"]).unwrap();
        assert_eq!(preview.text(&mdbase::Repair::Status("blocked".into())), Err(Refusal::NotOffered));
    }

    #[test]
    fn a_note_that_changed_since_the_check_is_stale() {
        let mut case = Case::new();
        case.text = "---\ntitle: Both\ntags:\n  - task\nstatus: open\n---\nBody.\n";
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::Stale));
    }

    #[test]
    fn a_note_that_already_holds_a_value_has_nothing_to_repair() {
        let mut case = Case::new();
        case.text = "---\ntitle: Both\ntags:\n  - task\nstatus: open\n---\nBody.\n";
        case.record.status = Some("open".into());
        assert_eq!(case.preview(None, &[]).err(), Some(Refusal::NothingToRepair));
    }

    #[test]
    fn a_note_that_is_not_a_task_note_is_refused() {
        let mut case = Case::new();
        case.text = "---\ntitle: Other\n---\nBody.\n";
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::NotATask));
    }

    #[test]
    fn a_detection_setting_that_cannot_work_is_reported() {
        let mut case = Case::new();
        case.identifier = notes::Identifier::Property { key: String::new(), value: "x".into() };
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::Detection("Missing task property name".into())));
    }

    #[test]
    fn a_note_without_front_matter_is_refused() {
        let mut case = Case::new();
        case.text = "Body only.\n";
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::NoFrontMatter));
        case.text = "---\ntitle: Both\ntags:\n  - task\n";
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::NoFrontMatter));
    }

    #[test]
    fn front_matter_that_is_not_one_mapping_is_refused() {
        let mut case = Case::new();
        case.text = "---\n- Both\n- other\n---\nBody.\n";
        assert_eq!(case.preview(None, &["open"]).err(), Some(Refusal::Malformed));
    }

    #[test]
    fn a_field_name_that_cannot_be_written_is_refused() {
        let mut case = Case::new();
        case.fields = notes::FieldMap(BTreeMap::from([("dateCreated".to_owned(), "bad: name".to_owned())]));
        assert_eq!(case.preview(Some("2026-01-01"), &["open"]).err(), Some(Refusal::UnsafeField("bad: name".into())));
    }

    #[test]
    fn a_value_that_cannot_be_written_on_one_line_is_refused() {
        let case = Case::new();
        let preview = case.preview(None, &["bad\nvalue"]).unwrap();
        assert_eq!(preview.text(&mdbase::Repair::Status("bad\nvalue".into())), Err(Refusal::UnsafeValue));
    }

    #[test]
    fn a_status_offered_twice_is_refused() {
        let case = Case::new();
        assert_eq!(case.preview(None, &["open", "open"]).err(), Some(Refusal::Repeated("open".into())));
    }

    #[test]
    fn nothing_to_choose_leaves_an_empty_preview() {
        let case = Case::new();
        let preview = case.preview(None, &[]).unwrap();
        assert!(preview.choices().is_empty());
        assert_eq!(preview.text(&mdbase::Repair::Status("open".into())), Err(Refusal::NotOffered));
    }

    #[test]
    fn the_field_names_of_the_settings_are_used() {
        let mut case = Case::new();
        case.fields = notes::FieldMap(BTreeMap::from([
            ("dateCreated".to_owned(), "created".to_owned()),
            ("status".to_owned(), "state".to_owned()),
        ]));
        let preview = case.preview(Some("2026-01-01"), &["open"]).unwrap();
        let status = preview.text(&mdbase::Repair::Status("open".into())).unwrap();
        assert_eq!(status, "---\ntitle: Both\ntags:\n  - task\nstate: open\n---\nBody.\n");
        let created = preview.text(&mdbase::Repair::Created("2026-01-01".into())).unwrap();
        assert_eq!(created, "---\ntitle: Both\ntags:\n  - task\ncreated: 2026-01-01\n---\nBody.\n");
    }

    #[test]
    fn one_field_name_for_both_values_is_ambiguous() {
        let mut case = Case::new();
        case.fields = notes::FieldMap(BTreeMap::from([
            ("dateCreated".to_owned(), "same".to_owned()),
            ("status".to_owned(), "same".to_owned()),
        ]));
        assert_eq!(case.preview(Some("2026-01-01"), &["open"]).err(), Some(Refusal::Ambiguous));
    }

    #[test]
    fn a_second_line_for_one_field_is_a_duplicate() {
        assert_eq!(
            slot("dateCreated:\ndateCreated: \n", "dateCreated").err(),
            Some(Refusal::Duplicate("dateCreated".into()))
        );
    }

    #[test]
    fn a_field_name_that_is_yaml_already_is_not_written() {
        assert!(!writable("bad: name"));
        assert!(!writable(""));
        assert!(!writable(" created"));
        assert!(!writable("null"));
        assert!(!writable("2024"));
        assert!(writable("dateCreated"));
        assert!(writable("created time"));
    }
}
