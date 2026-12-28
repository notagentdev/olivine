#![cfg(test)]

use olivin_core::VaultPath;
use olivin_tasks::mdbase::*;
use serde_json::json;

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn document(path_text: &str, text: &str) -> Document {
    Document { path: path(path_text), text: text.into() }
}

#[test]
fn mdbase_timezone_is_read_and_written_with_every_other_setting_kept() {
    let text = "settings:
  timezone: Europe/Berlin
  folder: Tasks
types:
  - task
  - project
";
    let mut config = Config::parse(text).unwrap();
    assert_eq!(config.timezone(), Some("Europe/Berlin"));
    config.set_timezone("America/New_York");
    config.set(&["settings", "enabled"], Some(json!(true)));
    let after = Config::parse(&config.text().unwrap()).unwrap();
    assert_eq!(after.timezone(), Some("America/New_York"));
    assert_eq!(after.get(&["settings", "folder"]), Some(&json!("Tasks")));
    assert_eq!(after.get(&["settings", "enabled"]), Some(&json!(true)));
    assert_eq!(after.get(&["types"]), Some(&json!(["task", "project"])));
    config.set(&["settings", "timezone"], None);
    assert_eq!(config.timezone(), None);
}

#[test]
fn mdbase_text_that_is_not_one_mapping_is_never_rewritten() {
    assert!(Config::parse("").is_some());
    assert!(Config::parse("settings:\n  timezone: UTC\n").is_some());
    assert!(Config::parse("- task\n- project\n").is_none());
    assert!(Config::parse("42\n").is_none());
    assert!(Config::parse("settings:\n  timezone: UTC\n---\nother: 1\n").is_none());
    assert!(Config::parse("types: [\n").is_none());
}

#[test]
fn the_version_reads_from_a_string_or_a_number_and_its_key_is_the_callers() {
    let keys = Keys::default();
    assert_eq!(version("version: 0.2\n", &keys), Some("0.2".into()));
    assert_eq!(version("version: '0.3'\n", &keys), Some("0.3".into()));
    assert_eq!(version("types: []\n", &keys), None);
    assert_eq!(version("- 0.2\n", &keys), None);
    let keys = Keys::new("mdbaseVersion");
    assert_eq!(version("mdbaseVersion: 0.2\n", &keys), Some("0.2".into()));
    assert_eq!(version("version: 0.2\n", &keys), None);
}

#[test]
fn an_upgrade_keeps_a_copy_of_every_file_before_it_writes() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "version: 0.2\ntypes:\n  - task\n")],
        bases: vec![path("Bases/Tasks.base")],
        backups: vec![path("TaskNotes/Settings.json")],
        stamp: "2026-12-13T101500".into(),
        changes: Vec::new(),
    };
    let plan = upgrade(&files, &keys).unwrap();
    let copies: Vec<(&str, &str)> = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Copy { from, to } => Some((from.as_str(), to.as_str())),
            Step::Write { .. } => None,
        })
        .collect();
    assert_eq!(
        copies,
        vec![
            ("Bases/Tasks.base", ".tasknotes/migrations/2026-12-13T101500/Bases/Tasks.base"),
            ("TaskNotes/Settings.json", ".tasknotes/migrations/2026-12-13T101500/TaskNotes/Settings.json"),
            (".tasknotes/types.yaml", ".tasknotes/migrations/2026-12-13T101500/.tasknotes/types.yaml"),
        ]
    );
    let first_write = plan.steps.iter().position(|step| matches!(step, Step::Write { .. })).unwrap();
    assert!(plan.steps.iter().take(first_write).all(|step| matches!(step, Step::Copy { .. })));
    assert_eq!(plan.steps.len(), copies.len() + 1);
}

#[test]
fn an_upgrade_bumps_the_version_and_applies_the_changes_given_by_the_caller() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "version: 0.2\ntypes:\n  - task\n")],
        stamp: "2026-12-13T101500".into(),
        changes: vec![Change { path: vec!["settings".into(), "timezone".into()], value: Some(json!("Europe/Berlin")) }],
        ..Upgrade::default()
    };
    let plan = upgrade(&files, &keys).unwrap();
    let text = plan
        .steps
        .iter()
        .find_map(|step| match step {
            Step::Write { text, .. } => Some(text.clone()),
            Step::Copy { .. } => None,
        })
        .unwrap();
    assert_eq!(version(&text, &keys), Some(CURRENT.into()));
    let properties = properties(&text).unwrap();
    assert_eq!(properties.get("types"), Some(&json!(["task"])));
    assert_eq!(properties.get("settings"), Some(&json!({ "timezone": "Europe/Berlin" })));
}

#[test]
fn an_upgrade_does_nothing_for_metadata_that_is_already_current() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![
            document(".tasknotes/types.yaml", "version: '0.3'\n"),
            document(".tasknotes/views.yaml", "version: 0.3\n"),
        ],
        ..Upgrade::default()
    };
    assert!(upgrade(&files, &keys).unwrap().is_empty());
}

#[test]
fn an_upgrade_refuses_a_version_it_does_not_know() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "version: 0.4\n")],
        stamp: "2026-12-13T101500".into(),
        ..Upgrade::default()
    };
    assert_eq!(
        upgrade(&files, &keys).unwrap_err(),
        Refusal::UnknownVersion { path: path(".tasknotes/types.yaml"), version: "0.4".into() }
    );
}

#[test]
fn an_upgrade_refuses_a_document_without_a_version_or_yaml_it_cannot_keep() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "types:\n  - task\n")],
        stamp: "2026-12-13T101500".into(),
        ..Upgrade::default()
    };
    assert_eq!(upgrade(&files, &keys).unwrap_err(), Refusal::MissingVersion { path: path(".tasknotes/types.yaml") });
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "version: 0.2\n---\nother: 1\n")],
        stamp: "2026-12-13T101500".into(),
        ..Upgrade::default()
    };
    assert_eq!(upgrade(&files, &keys).unwrap_err(), Refusal::NotYaml { path: path(".tasknotes/types.yaml") });
}

#[test]
fn custom_bases_are_copied_before_the_metadata_is_updated() {
    let keys = Keys::default();
    let files = Upgrade {
        documents: vec![document(".tasknotes/types.yaml", "version: 0.2\n")],
        bases: vec![path("Bases/My tasks.base"), path("Bases/Mine.base")],
        stamp: "s".into(),
        ..Upgrade::default()
    };
    let plan = upgrade(&files, &keys).unwrap();
    let copied: Vec<&str> = plan
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Copy { from, .. } => Some(from.as_str()),
            Step::Write { .. } => None,
        })
        .collect();
    assert_eq!(copied, vec!["Bases/My tasks.base", "Bases/Mine.base", ".tasknotes/types.yaml"]);
}

#[test]
fn recovery_puts_every_copy_back_after_an_upgrade_that_stopped() {
    let keys = Keys::default();
    let current = vec![
        document(".tasknotes/types.yaml", "version: '0.3'\n"),
        document(".tasknotes/views.yaml", "version: 0.2\n"),
    ];
    let copies =
        vec![document(".tasknotes/types.yaml", "version: 0.2\n"), document(".tasknotes/views.yaml", "version: 0.2\n")];
    assert_eq!(
        recover(&current, &copies, CURRENT, &keys),
        Recovery::Restore(Plan {
            steps: vec![
                Step::Write { to: path(".tasknotes/types.yaml"), text: "version: 0.2\n".into() },
                Step::Write { to: path(".tasknotes/views.yaml"), text: "version: 0.2\n".into() },
            ],
        })
    );
}

#[test]
fn recovery_reports_an_upgrade_that_finished() {
    let keys = Keys::default();
    let current = vec![document(".tasknotes/types.yaml", "version: '0.3'\n")];
    let copies = vec![document(".tasknotes/types.yaml", "version: 0.2\n")];
    assert_eq!(recover(&current, &copies, CURRENT, &keys), Recovery::Finished);
}

#[test]
fn the_collection_check_reports_records_without_a_created_time_or_status() {
    let records = vec![
        Record { path: path("a.md"), created: Some("2026-12-13".into()), status: None },
        Record { path: path("b.md"), created: None, status: Some("open".into()) },
        Record { path: path("c.md"), created: None, status: None },
        Record { path: path("d.md"), created: Some("  ".into()), status: Some(String::new()) },
    ];
    let invalid: Vec<&str> = invalids(&records).iter().map(|record| record.path.as_str()).collect();
    assert_eq!(invalid, vec!["c.md", "d.md"]);
}

#[test]
fn a_repair_offers_the_file_time_and_the_configured_statuses_and_applies_the_chosen_one() {
    let record = Record { path: path("c.md"), created: None, status: None };
    let offered = repairs(&record, Some("2026-12-13"), &["open", "done"]);
    assert_eq!(
        offered,
        vec![Repair::Created("2026-12-13".into()), Repair::Status("open".into()), Repair::Status("done".into()),]
    );
    assert_eq!(repair(&record, &offered[0]).created.as_deref(), Some("2026-12-13"));
    assert_eq!(repair(&record, &offered[1]).status.as_deref(), Some("open"));
    assert_eq!(offered[0].value(), "2026-12-13");
    assert_eq!(repairs(&record, None, &[]), Vec::new());
    assert_eq!(repairs(&record, Some("   "), &["  "]), Vec::new());
    let repaired = Record { path: path("b.md"), created: None, status: Some("open".into()) };
    assert!(repairs(&repaired, Some("2026-12-13"), &["done"]).is_empty());
}

#[test]
fn a_backup_path_keeps_the_folder_of_the_file_and_refuses_a_stamp_that_is_not_a_folder() {
    assert_eq!(
        backup_path(&path("a/b.md"), "2026-12-13T101500").unwrap().as_str(),
        ".tasknotes/migrations/2026-12-13T101500/a/b.md"
    );
    assert!(backup_path(&path("a.md"), "").is_none());
    assert!(backup_path(&path("a.md"), "../escape").is_none());
    assert!(backup_path(&path("a.md"), "a/b").is_none());
    assert!(backup_path(&path("a.md"), ".hidden").is_none());
}
