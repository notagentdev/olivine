//! The read-only collection check of the TaskNotes metadata (X01, `docs/features/tasks.md`): which task notes
//! of the vault have neither a created time nor a status, with examples, and what `mdbase.yaml` says about the
//! collection. It reads the notes and the schema and reports; it never writes a note, a repair or a backup.

use gpui::Context;
use olivin_core::VaultPath;
use olivin_tasks::{mdbase, notes};
use olivin_vault::VaultError;

use crate::workspace::{Workspace, task_tab::index::Index};

/// The state of `mdbase.yaml`, the schema TaskNotes keeps for the collection (N03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Schema {
    /// The vault has no `mdbase.yaml`: the notes are checked as they are.
    Absent,
    /// `mdbase.yaml` is there but is not one YAML mapping, so it is never rewritten.
    Invalid,
    /// A declared version is malformed or the version fields disagree.
    InvalidVersion,
    /// `mdbase.yaml` is one YAML mapping.
    Present,
}

impl Schema {
    /// The schema of the text of `mdbase.yaml`; `None` when the vault has no such file.
    fn of(text: Option<&str>) -> Self {
        match text {
            None => Self::Absent,
            Some(text) => {
                let Some(properties) = mdbase::properties(text) else { return Self::Invalid };
                if (properties.contains_key("version") || properties.contains_key("spec_version"))
                    && mdbase::version(text, &mdbase::Keys::default()).is_none()
                {
                    Self::InvalidVersion
                } else {
                    Self::Present
                }
            }
        }
    }

    /// What the report says about the schema, when it is not what a collection check expects.
    fn note(self) -> Option<&'static str> {
        match self {
            Self::Absent => Some("no mdbase.yaml schema"),
            Self::Invalid => Some("mdbase.yaml is not one YAML mapping, left as it is"),
            Self::InvalidVersion => Some("mdbase.yaml version fields are invalid or disagree, left as it is"),
            Self::Present => None,
        }
    }
}

/// What one collection check found (X01).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Check {
    schema: Schema,
    /// The property the created time of a note is read from, after the field names of the settings.
    created_key: String,
    /// The property the status of a note is read from.
    status_key: String,
    /// The task notes the index detected.
    detected: usize,
    /// The task notes with neither a created time nor a status, in vault order.
    invalid: Vec<VaultPath>,
    /// Why no task note can be detected, when the settings leave the detection incomplete.
    detection: Option<String>,
}

impl Check {
    /// The report as one line for the status bar: the finding, examples, how to repair them and what holds the
    /// check back.
    fn summary(&self) -> String {
        let mut parts = vec![self.finding()];
        if self.detection.is_none() && !self.invalid.is_empty() {
            parts.push(format!("add {} or set {}", self.created_key, self.status_key));
        }
        if let Some(note) = self.schema.note() {
            parts.push(note.to_owned());
        }
        parts.join(" · ")
    }

    /// The finding itself, without the repair and the schema.
    fn finding(&self) -> String {
        if let Some(reason) = &self.detection {
            return format!("TaskNotes: cannot detect task notes: {reason}");
        }
        if self.detected == 0 {
            return "TaskNotes: no task notes detected".to_owned();
        }
        if self.invalid.is_empty() {
            return "TaskNotes: every task note has a created time or a status".to_owned();
        }
        let notes = if self.detected == 1 { "task note" } else { "task notes" };
        let verb = if self.invalid.len() == 1 { "has" } else { "have" };
        format!(
            "TaskNotes: {} of {} {notes} {verb} neither a created time nor a status: {}",
            self.invalid.len(),
            self.detected,
            self.examples()
        )
    }

    /// Up to three of the invalid notes by path, then how many others there are.
    fn examples(&self) -> String {
        const SHOWN: usize = 3;
        let mut examples = self.invalid.iter().take(SHOWN).map(VaultPath::as_str).collect::<Vec<_>>().join(", ");
        let more = self.invalid.len().saturating_sub(SHOWN);
        if more > 0 {
            examples.push_str(&format!(" and {more} more"));
        }
        examples
    }
}

/// Why the settings cannot detect task notes, when they cannot.
fn detection(identifier: &notes::Identifier) -> Option<String> {
    match identifier {
        notes::Identifier::Property { key, .. } if key.trim().is_empty() => {
            Some("the task property name in the settings is empty".to_owned())
        }
        notes::Identifier::Tag(tag) if tag.trim().is_empty() => {
            Some("the task tag in the settings is empty".to_owned())
        }
        _ => None,
    }
}

/// The collection check of the notes of `index`, whose identifier and field names come from the settings;
/// `config` is the text of `mdbase.yaml`, `None` when the vault has no such file.
fn check(index: &Index, config: Option<&str>) -> Check {
    let records: Vec<mdbase::Record> = index
        .notes
        .iter()
        .map(|(path, note)| mdbase::Record {
            path: path.clone(),
            created: note.date_created.clone(),
            status: Some(note.status.clone()),
        })
        .collect();
    Check {
        schema: Schema::of(config),
        created_key: index.fields.key("dateCreated").to_owned(),
        status_key: index.fields.key("status").to_owned(),
        detected: index.notes.len(),
        invalid: mdbase::invalids(&records).into_iter().map(|record| record.path.clone()).collect(),
        detection: detection(&index.identifier),
    }
}

impl Workspace {
    /// The read-only collection check of the task notes (X01): reads `mdbase.yaml` and the task index, reports
    /// the notes that miss a created time and a status in the status bar, and writes nothing.
    pub(super) fn check_task_mdbase(&mut self, cx: &mut Context<Self>) {
        let Some(path) = VaultPath::new(mdbase::CONFIG) else {
            return self.report("Invalid TaskNotes schema path", cx);
        };
        let config = match self.session.vault().read(&path) {
            Ok(text) => Some(text),
            Err(VaultError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return self.report(format!("Could not read {path} ({error})"), cx),
        };
        let found = check(&self.tasks.index, config.as_deref());
        self.report(found.summary(), cx);
    }
}

#[cfg(test)]
#[path = "task_mdbase_tests.rs"]
mod task_mdbase_tests;
