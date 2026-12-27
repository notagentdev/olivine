use std::fs;

use olivin_core::VaultPath;
use tempfile::{TempDir, tempdir};

use super::*;

fn new_vault() -> (TempDir, Vault) {
    let dir = tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    (dir, vault)
}

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn config_file(vault: &Vault) -> std::path::PathBuf {
    vault.root().join(".olivin").join("config.json")
}

#[test]
fn recovery_values_and_unknown_keys() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(config_file(&vault), r#"{"recovery":{"on":false,"every_minutes":0,"keep_days":12,"future":42}}"#)
        .unwrap();
    let mut config = VaultConfig::load(&vault);
    assert_eq!(config.recovery, Recovery { on: false, every_minutes: 5, keep_days: 12 });
    config.recovery.every_minutes = 9;
    config.save(&vault).unwrap();
    assert_eq!(VaultConfig::load(&vault), config);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["recovery"]["future"], 42);
}

#[test]
fn no_file_gives_the_defaults() {
    let (_dir, vault) = new_vault();
    let config = VaultConfig::load(&vault);
    assert_eq!(config.attachments, AttachmentPlace::VaultRoot);
    assert_eq!(config.new_notes, NewNotePlace::VaultRoot);
    assert_eq!(
        config.daily,
        DailyNotes { format: "YYYY-MM-DD".into(), folder: None, template: None, open_at_start: false }
    );
    assert_eq!(
        config.templates,
        Templates { folder: None, date_format: "YYYY-MM-DD".into(), time_format: "HH:mm".into() }
    );
    assert_eq!(config, VaultConfig::default());
}

#[test]
fn every_field_round_trips() {
    let (_dir, vault) = new_vault();
    for (attachments, new_notes) in [
        (AttachmentPlace::Folder(path("Assets/img")), NewNotePlace::Folder(path("Inbox"))),
        (AttachmentPlace::SameFolder, NewNotePlace::SameFolder),
        (AttachmentPlace::Subfolder("files".into()), NewNotePlace::VaultRoot),
        (AttachmentPlace::VaultRoot, NewNotePlace::VaultRoot),
    ] {
        let mut config = VaultConfig::default();
        config.attachments = attachments;
        config.new_notes = new_notes;
        config.daily = DailyNotes {
            format: "YYYY/MM/DD".into(),
            folder: Some(path("Daily")),
            template: Some(path("Templates/Daily.md")),
            open_at_start: true,
        };
        config.templates = Templates {
            folder: Some(path("Templates")),
            date_format: "DD.MM.YYYY".into(),
            time_format: "h:mm a".into(),
        };
        config.save(&vault).unwrap();
        assert_eq!(VaultConfig::load(&vault), config);
    }
}

#[test]
fn one_broken_value_keeps_the_others() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(
        config_file(&vault),
        r#"{"attachments": {"place": "nowhere"}, "new_notes": {"place": "folder", "folder": "Inbox"},
            "daily": {"format": 7, "folder": "Daily", "open_at_start": "yes"}, "templates": {"folder": "../x", "time_format": "H:mm"}}"#,
    )
    .unwrap();
    let config = VaultConfig::load(&vault);
    assert_eq!(config.attachments, AttachmentPlace::VaultRoot);
    assert_eq!(config.new_notes, NewNotePlace::Folder(path("Inbox")));
    assert_eq!(config.daily.format, "YYYY-MM-DD");
    assert_eq!(config.daily.folder, Some(path("Daily")));
    assert!(!config.daily.open_at_start);
    assert_eq!(config.templates.folder, None);
    assert_eq!(config.templates.time_format, "H:mm");
    assert_eq!(config.templates.date_format, "YYYY-MM-DD");
}

#[test]
fn a_file_that_is_not_json_gives_the_defaults() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    for text in ["not json", "[1, 2]", ""] {
        fs::write(config_file(&vault), text).unwrap();
        assert_eq!(VaultConfig::load(&vault), VaultConfig::default());
    }
}

#[test]
fn unknown_keys_survive_a_save() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(config_file(&vault), r#"{"future": {"a": 1}, "daily": {"format": "DD-MM-YYYY", "colour": "red"}}"#)
        .unwrap();
    let mut config = VaultConfig::load(&vault);
    assert_eq!(config.daily.format, "DD-MM-YYYY");
    config.daily.open_at_start = true;
    config.save(&vault).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["future"]["a"], 1);
    assert_eq!(json["daily"]["colour"], "red");
    assert_eq!(json["daily"]["format"], "DD-MM-YYYY");
    assert_eq!(json["daily"]["open_at_start"], true);
    assert_eq!(VaultConfig::load(&vault), config);
}

#[test]
fn save_creates_the_folder_and_leaves_no_temporary_file() {
    let (_dir, vault) = new_vault();
    VaultConfig::default().save(&vault).unwrap();
    let names: Vec<_> = fs::read_dir(vault.root().join(".olivin")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, vec!["config.json"]);
    assert!(vault.scan().unwrap().is_empty());
}

#[test]
fn excluded_is_empty_by_default() {
    let (_dir, vault) = new_vault();
    assert!(VaultConfig::load(&vault).excluded.is_empty());
}

#[test]
fn excluded_round_trips_and_an_empty_list_writes_no_key() {
    let (_dir, vault) = new_vault();
    let mut config = VaultConfig::default();
    config.excluded = vec!["Archive".into(), "Projects/Old".into(), "Notes/draft.md".into()];
    config.save(&vault).unwrap();
    assert_eq!(VaultConfig::load(&vault), config);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["excluded"], serde_json::json!(["Archive", "Projects/Old", "Notes/draft.md"]));

    config.excluded.clear();
    config.save(&vault).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert!(json.get("excluded").is_none());
    assert_eq!(VaultConfig::load(&vault), config);
}

#[test]
fn excluded_entries_are_cleaned() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(
        config_file(&vault),
        r#"{"excluded": [" Archive\\ ", "/Projects\\Old/", "", "/", "Archive", 7, null, "Notes/draft.md", "notes/draft.md"]}"#,
    )
    .unwrap();
    assert_eq!(VaultConfig::load(&vault).excluded, vec!["Archive", "Projects/Old", "Notes/draft.md", "notes/draft.md"]);
    for text in [r#"{"excluded": "Archive"}"#, r#"{"excluded": 3}"#] {
        fs::write(config_file(&vault), text).unwrap();
        assert!(VaultConfig::load(&vault).excluded.is_empty());
    }
}

#[test]
fn unknown_keys_survive_a_save_with_excluded() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(config_file(&vault), r#"{"future": {"a": 1}, "excluded": ["Archive"]}"#).unwrap();
    let mut config = VaultConfig::load(&vault);
    config.excluded.push("Old".into());
    config.save(&vault).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["future"]["a"], 1);
    assert_eq!(json["excluded"], serde_json::json!(["Archive", "Old"]));
    assert_eq!(VaultConfig::load(&vault), config);
}

#[test]
fn is_excluded_covers_an_entry_and_what_lies_below_it() {
    let mut config = VaultConfig::default();
    config.excluded = vec!["Archive".into(), "Projects/Old".into(), "Notes/draft.md".into()];
    assert!(config.is_excluded(&path("Archive")));
    assert!(config.is_excluded(&path("archive/a.md")));
    assert!(config.is_excluded(&path("Archive/Sub/b.md")));
    assert!(config.is_excluded(&path("projects/old/x/y.md")));
    assert!(config.is_excluded(&path("Notes/draft.md")));
    assert!(!config.is_excluded(&path("Archives/a.md")));
    assert!(!config.is_excluded(&path("Notes/other.md")));
    assert!(!VaultConfig::default().is_excluded(&path("Archive")));
}

#[test]
fn unique_notes_default_round_trip_and_unknown_keys() {
    let (_dir, vault) = new_vault();
    let mut config = VaultConfig::load(&vault);
    assert_eq!(config.unique, UniqueNotes { format: "YYYYMMDDHHmm".into(), folder: None, template: None });

    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    fs::write(config_file(&vault), r#"{"unique": {"format": "YYYY-MM-DD HHmm", "colour": "red"}}"#).unwrap();
    config = VaultConfig::load(&vault);
    assert_eq!(config.unique.format, "YYYY-MM-DD HHmm");
    config.unique.folder = Some(path("Zettel"));
    config.unique.template = Some(path("Templates/Unique.md"));
    config.save(&vault).unwrap();

    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["unique"]["colour"], "red");
    assert_eq!(json["unique"]["folder"], "Zettel");
    assert_eq!(VaultConfig::load(&vault), config);
}

#[test]
fn a_change_keeps_what_the_file_got_since_it_was_read() {
    let (_dir, vault) = new_vault();
    let mut before = VaultConfig::default();
    before.excluded = vec!["Old".into()];
    before.save(&vault).unwrap();
    // Git brings another daily format, another list and a key of a later version.
    let mut pulled = before.clone();
    pulled.daily.format = "DD.MM.YYYY".into();
    pulled.excluded = vec!["Archive".into()];
    pulled.save(&vault).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    json["future"] = serde_json::json!(1);
    fs::write(config_file(&vault), json.to_string()).unwrap();

    let mut changed = before.clone();
    changed.daily.open_at_start = true;
    let merged = changed.save_changes(&before, &vault).unwrap();
    assert!(merged.daily.open_at_start);
    assert_eq!(merged.daily.format, "DD.MM.YYYY");
    assert_eq!(merged.excluded, ["Archive"]);
    assert_eq!(VaultConfig::load(&vault), merged);
    let json: serde_json::Value = serde_json::from_slice(&fs::read(config_file(&vault)).unwrap()).unwrap();
    assert_eq!(json["future"], 1);

    // The last entry goes: the key goes too.
    let mut cleared = merged.clone();
    cleared.excluded.clear();
    assert!(cleared.save_changes(&merged, &vault).unwrap().excluded.is_empty());
}

#[test]
fn a_change_does_not_write_over_a_file_with_conflict_marks() {
    let (_dir, vault) = new_vault();
    fs::create_dir_all(vault.root().join(".olivin")).unwrap();
    let broken = "<<<<<<< HEAD\n{}\n=======\n{}\n>>>>>>> theirs\n";
    fs::write(config_file(&vault), broken).unwrap();
    let mut changed = VaultConfig::default();
    changed.git.on = true;
    assert!(changed.save_changes(&VaultConfig::default(), &vault).is_err());
    assert_eq!(fs::read_to_string(config_file(&vault)).unwrap(), broken);
}
