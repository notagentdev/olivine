//! The TaskNotes fields a generator of the mdbase types needs (X01, `docs/features/tasks.md`): the identifier the
//! task index detects notes by, the mapped property keys of status and priority, and the values the app offers for
//! them in their order. Read-only: it reads the state the views use and never a file, a network or a display label.

use crate::workspace::{Workspace, task_tab::index::Index};
use olivin_tasks::notes;

/// The TaskNotes configuration of the vault as the views use it now: no defaults of its own, nothing invented.
#[derive(Debug, Clone)]
pub(super) struct Fields {
    /// The identifier the index detects a task note by, exactly as the settings left it.
    pub(super) id: notes::Identifier,
    /// The property the status is read from and written to, after the field names of the settings.
    pub(super) status_key: String,
    /// The property the priority is read from and written to, after the field names of the settings.
    pub(super) priority_key: String,
    /// The status values in the order the app offers them, never their labels.
    pub(super) statuses: Vec<String>,
    /// The priority values in the order the app offers them, never their labels.
    pub(super) priorities: Vec<String>,
}

impl Fields {
    /// The fields of an index: the identifier it was built with and the property keys its notes are read by.
    pub(super) fn of(index: &Index) -> Self {
        Self {
            id: index.identifier.clone(),
            status_key: index.fields.key("status").to_owned(),
            priority_key: index.fields.key("priority").to_owned(),
            statuses: notes::statuses().into_iter().map(|choice| choice.value).collect(),
            priorities: notes::priorities().into_iter().map(|choice| choice.value).collect(),
        }
    }
}

impl Workspace {
    /// The TaskNotes fields a generator of the mdbase types reads from the configuration of this workspace (X01).
    pub(super) fn task_type_fields(&self) -> Fields {
        Fields::of(&self.tasks.index)
    }
}

#[cfg(test)]
mod tests {
    use super::{Fields, Index};
    use olivin_tasks::notes::{self, FieldMap, Identifier};
    use std::collections::BTreeMap;

    /// The index of a workspace whose settings were never saved: the crate default, not a value made up here.
    fn fresh() -> Index {
        Index::default()
    }

    fn values(choices: Vec<notes::Choice>) -> Vec<String> {
        choices.into_iter().map(|choice| choice.value).collect()
    }

    #[test]
    fn an_unsaved_configuration_gives_the_stock_identifier_and_values() {
        let fields = Fields::of(&fresh());
        assert!(matches!(fields.id, Identifier::Tag(ref tag) if tag == "task"), "{:?}", fields.id);
        assert_eq!(fields.status_key, "status");
        assert_eq!(fields.priority_key, "priority");
        assert_eq!(fields.statuses, ["none", "open", "in-progress", "done"]);
        assert_eq!(fields.priorities, ["none", "low", "normal", "high"]);
    }

    #[test]
    fn the_mapped_keys_and_the_configured_identifier_are_kept() {
        let mut index = fresh();
        index.fields = FieldMap(BTreeMap::from([
            ("status".to_owned(), "state".to_owned()),
            ("priority".to_owned(), "prio".to_owned()),
        ]));
        index.identifier = Identifier::Property { key: "kind".to_owned(), value: "work".to_owned() };
        let fields = Fields::of(&index);
        assert_eq!(fields.status_key, "state");
        assert_eq!(fields.priority_key, "prio");
        assert!(
            matches!(fields.id, Identifier::Property { ref key, ref value } if key == "kind" && value == "work"),
            "{:?}",
            fields.id
        );
    }

    #[test]
    fn a_field_without_a_mapping_keeps_its_name_and_tags_are_never_mapped() {
        let mut index = fresh();
        index.fields = FieldMap(BTreeMap::from([("tags".to_owned(), "labels".to_owned())]));
        let fields = Fields::of(&index);
        assert_eq!(fields.status_key, "status");
        assert_eq!(fields.priority_key, "priority");
        assert_eq!(index.fields.key("tags"), "tags");
    }

    #[test]
    fn the_values_are_the_note_values_in_their_order_and_never_the_labels() {
        let fields = Fields::of(&fresh());
        assert_eq!(fields.statuses, values(notes::statuses()));
        assert_eq!(fields.priorities, values(notes::priorities()));
        assert_eq!(fields.statuses.iter().filter(|value| value.as_str() == "done").count(), 1);
        assert_eq!(fields.priorities.iter().filter(|value| value.as_str() == "normal").count(), 1);
    }
}
