use std::collections::BTreeMap;

use gpui::TestAppContext;

use super::*;
use crate::ui_tests::{Fixture, opening, repaint, start, workspace};

#[gpui::test]
fn the_collection_check_names_the_notes_that_miss_both_fields(cx: &mut TestAppContext) {
    let f = Fixture::new(&[
        ("Tasks/dated.md", "---\ntags:\n  - task\ndateCreated: 2024-01-02 09:00\n---\n"),
        ("Tasks/open.md", "---\ntags:\n  - task\nstatus: open\n---\n"),
        ("Tasks/both.md", "---\ntags:\n  - task\n---\n"),
        ("Tasks/other.md", "---\ntags:\n  - task\n---\n"),
        ("plain.md", "# A note that is not a task\n"),
    ]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-p");
    cx.simulate_input("Check TaskNotes collection");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(
        cx.read(|app| ws.read(app).status.clone()).as_deref(),
        Some(
            "TaskNotes: 2 of 4 task notes have neither a created time nor a status: Tasks/both.md, Tasks/other.md \
             · add dateCreated or set status · no mdbase.yaml schema"
        )
    );
}

#[test]
fn the_check_takes_its_detection_and_field_names_from_the_settings() {
    let mut index = Index {
        identifier: notes::Identifier::Property { key: "type".into(), value: "task".into() },
        fields: notes::FieldMap(BTreeMap::from([("dateCreated".to_owned(), "fileCreated".to_owned())])),
        ..Index::default()
    };
    let dated = VaultPath::new("Tasks/dated.md").expect("a vault path");
    let missing = VaultPath::new("Tasks/missing.md").expect("a vault path");
    index.add(&dated, "---\ntype: task\nfileCreated: 2024-01-02\n---\n");
    index.add(&missing, "---\ntype: task\n---\n");
    index.add(&VaultPath::new("plain.md").expect("a vault path"), "---\ntype: note\n---\n");
    let found = check(&index, Some("version: 0.3\n"));
    assert_eq!(found.detected, 2);
    assert_eq!(found.created_key, "fileCreated");
    assert_eq!(found.status_key, "status");
    assert_eq!(found.schema, Schema::Present);
    assert_eq!(found.invalid, vec![missing]);
    assert_eq!(
        found.summary(),
        "TaskNotes: 1 of 2 task notes has neither a created time nor a status: Tasks/missing.md · add fileCreated \
         or set status"
    );
}

#[test]
fn a_collection_with_status_passes() {
    let mut index = Index::default();
    index.add(&VaultPath::new("Tasks/a.md").expect("a vault path"), "---\ntags:\n  - task\nstatus: open\n---\n");
    assert_eq!(
        check(&index, Some("version: 0.3\n")).summary(),
        "TaskNotes: every task note has a created time or a status"
    );
}

#[test]
fn generated_unversioned_and_conflicting_schemas_are_reported_consistently() {
    let index = Index::default();
    let generated = "spec_version: \"0.3.0\"\n";
    assert_eq!(Schema::of(Some(generated)), Schema::Present);
    assert_eq!(Schema::of(Some("settings: {}\n")), Schema::Present);
    assert_eq!(Schema::of(Some("version: '0.3'\nspec_version: '0.3.0'\n")), Schema::Present);
    let conflict = "version: '0.2'\nspec_version: '0.3.0'\n";
    assert_eq!(Schema::of(Some(conflict)), Schema::InvalidVersion);
    assert_eq!(
        check(&index, Some(conflict)).summary(),
        "TaskNotes: no task notes detected · mdbase.yaml version fields are invalid or disagree, left as it is"
    );
    assert_eq!(Schema::of(Some("spec_version: []\n")), Schema::InvalidVersion);
}

#[test]
fn an_absent_or_broken_schema_and_an_empty_setting_are_reported() {
    assert_eq!(Schema::of(None), Schema::Absent);
    assert_eq!(Schema::of(Some("")), Schema::Present);
    assert_eq!(Schema::of(Some("- one\n- two\n")), Schema::Invalid);
    let mut index = Index::default();
    assert_eq!(check(&index, None).summary(), "TaskNotes: no task notes detected · no mdbase.yaml schema");
    index.identifier = notes::Identifier::Property { key: " ".into(), value: String::new() };
    assert_eq!(
        check(&index, Some("- one\n")).summary(),
        "TaskNotes: cannot detect task notes: the task property name in the settings is empty · mdbase.yaml is not \
         one YAML mapping, left as it is"
    );
    index.identifier = notes::Identifier::Tag("  ".into());
    assert_eq!(
        check(&index, Some("version: 0.3\n")).summary(),
        "TaskNotes: cannot detect task notes: the task tag in the settings is empty"
    );
}
