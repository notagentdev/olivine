use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use olivin_core::VaultPath;
use tempfile::{TempDir, tempdir};

use super::*;
use crate::vault::Trash;

fn new_vault() -> (TempDir, Vault) {
    let dir = tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    (dir, vault)
}

fn path(text: &str) -> VaultPath {
    VaultPath::new(text).unwrap()
}

fn names(vault: &Vault) -> Vec<String> {
    vault.scan().unwrap().into_iter().map(|entry| entry.path.as_str().to_string()).collect()
}

#[test]
fn open_needs_an_existing_folder() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing");
    match Vault::open(&missing) {
        Err(VaultError::NotADirectory(name)) => assert_eq!(name, missing),
        other => panic!("expected NotADirectory, got {other:?}"),
    }

    let file = dir.path().join("note.md");
    fs::write(&file, "text").unwrap();
    assert!(matches!(Vault::open(&file), Err(VaultError::NotADirectory(_))));

    let vault = Vault::open(dir.path()).unwrap();
    assert_eq!(vault.root(), dir.path().canonicalize().unwrap());
    assert_eq!(vault.name(), dir.path().file_name().unwrap().to_string_lossy());
}

#[test]
fn scan_lists_a_tree_sorted_and_skips_dot_entries() {
    let (_dir, vault) = new_vault();
    for note in ["z.md", "a.md", "folder/b.md", "folder/.dot.md", ".hidden/c.md", ".hidden/deeper/d.md"] {
        vault.write(&path(note), "text").unwrap();
    }
    vault.create_folder(&path("folder/empty")).unwrap();

    assert_eq!(names(&vault), vec!["a.md", "folder", "folder/b.md", "folder/empty", "z.md"]);
    let entries = vault.scan().unwrap();
    assert!(!entries[0].is_dir && entries[0].path.as_str() == "a.md");
    assert!(entries[1].is_dir && entries[1].path.as_str() == "folder");
    assert!(entries[3].is_dir && entries[3].path.as_str() == "folder/empty");
}

#[cfg(unix)]
#[test]
fn scan_does_not_follow_symlinks() {
    use std::os::unix::fs::symlink;

    let (dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "text").unwrap();
    vault.write(&path("real/note.md"), "text").unwrap();
    symlink(vault.root().join("real"), dir.path().join("linked")).unwrap();
    symlink(outside.path().join("secret.md"), vault.root().join("secret.md")).unwrap();

    assert_eq!(names(&vault), vec!["real", "real/note.md"]);
}

#[test]
fn scan_skips_nested_metadata_but_keeps_dots_inside_unicode_names() {
    let (_dir, vault) = new_vault();
    let folder = path("工作 1.2");
    let first = vault.create_note(Some(&folder), "  章.一 😀  ").unwrap();
    vault.write(&first, "原文").unwrap();
    let second = vault.create_note(Some(&folder), "章.一 😀").unwrap();
    assert_eq!(second, path("工作 1.2/章.一 😀 1.md"));
    for hidden in ["工作 1.2/.git/index", "工作 1.2/.obsidian/a.md", ".trash/工作 1.2/b.md"] {
        vault.write(&path(hidden), "hidden").unwrap();
    }
    assert_eq!(names(&vault), ["工作 1.2", "工作 1.2/章.一 😀 1.md", "工作 1.2/章.一 😀.md"]);
    assert_eq!(vault.read(&first).unwrap(), "原文");
}

#[test]
fn a_dangling_symlink_is_skipped_but_its_name_is_taken() {
    #[cfg(unix)]
    use std::os::unix::fs::symlink as symlink_file;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_file;

    let (_dir, vault) = new_vault();
    let missing = vault.root().join("missing.md");
    let link = vault.root().join("link.md");
    if let Err(error) = symlink_file(&missing, &link) {
        // Windows can require a privilege to create symlinks.
        if cfg!(windows) && error.raw_os_error() == Some(1314) {
            return;
        }
        panic!("{error}");
    }
    assert!(names(&vault).is_empty());
    assert_eq!(vault.create_note(None, "link").unwrap(), path("link 1.md"));
    assert!(link.is_symlink());
    assert!(!missing.exists());
}

#[test]
fn replace_read_cannot_use_another_vaults_version_of_the_same_note() {
    let (_dir, vault) = new_vault();
    let (_other_dir, other) = new_vault();
    let note = path("书 1.md");
    vault.write(&note, "same").unwrap();
    other.write(&note, "same").unwrap();
    let version = vault.read_for_replace(&note).unwrap();
    assert!(matches!(other.replace_read(version, "changed"), Err(VaultError::Changed(p)) if p == note));
    assert_eq!(vault.read(&note).unwrap(), "same");
    assert_eq!(other.read(&note).unwrap(), "same");
}

#[test]
fn replacing_invalid_utf8_does_not_destroy_the_original_bytes() {
    let (_dir, vault) = new_vault();
    let note = path("broken.md");
    vault.write_bytes(&note, b"\xff").unwrap();
    assert!(
        matches!(vault.replace(&note, "�", "new"), Err(VaultError::Io(err)) if err.kind() == std::io::ErrorKind::InvalidData)
    );
    assert_eq!(vault.read_bytes(&note).unwrap(), b"\xff");
}

#[test]
fn write_then_read_round_trip() {
    let (_dir, vault) = new_vault();
    let note = path("notes/deep/note.md");

    vault.write(&note, "one").unwrap();
    assert_eq!(vault.read(&note).unwrap(), "one");

    vault.write(&note, "two").unwrap();
    assert_eq!(vault.read(&note).unwrap(), "two");

    // Missing parents were created and no temporary file was left behind.
    let folder = vault.root().join("notes").join("deep");
    let left: Vec<_> = fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(left, vec![std::ffi::OsString::from("note.md")]);

    assert!(vault.read(&path("nope.md")).is_err());
}

#[test]
fn replace_only_writes_over_the_expected_text() {
    let (_dir, vault) = new_vault();
    let note = path("notes/a.md");

    let error = vault.replace(&note, "one", "two").unwrap_err();
    assert!(matches!(error, VaultError::Io(error) if error.kind() == std::io::ErrorKind::NotFound));
    assert!(!note.to_fs(vault.root()).exists());

    vault.write(&note, "one").unwrap();
    vault.replace(&note, "one", "two").unwrap();
    assert_eq!(vault.read(&note).unwrap(), "two");

    let error = vault.replace(&note, "one", "three").unwrap_err();
    assert!(matches!(&error, VaultError::Changed(path) if path == &note));
    assert_eq!(error.to_string(), "notes/a.md changed on disk");
    assert_eq!(vault.read(&note).unwrap(), "two");
}

#[test]
fn create_note_numbers_taken_names() {
    let (_dir, vault) = new_vault();

    assert_eq!(vault.create_note(None, "note").unwrap().as_str(), "note.md");
    assert_eq!(vault.create_note(None, "note").unwrap().as_str(), "note 1.md");
    assert_eq!(vault.create_note(None, "note").unwrap().as_str(), "note 2.md");
    assert_eq!(vault.read(&path("note 2.md")).unwrap(), "");

    let folder = path("journal/2026");
    assert_eq!(vault.create_note(Some(&folder), "day").unwrap().as_str(), "journal/2026/day.md");
    assert_eq!(vault.read(&path("journal/2026/day.md")).unwrap(), "");

    for bad in ["", "   ", "a/b", "a\\b"] {
        assert!(matches!(vault.create_note(None, bad), Err(VaultError::InvalidName(name)) if name == bad));
    }
}

#[test]
fn rename_moves_files_and_folders() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "text").unwrap();

    vault.rename(&path("a.md"), &path("b.md")).unwrap();
    assert_eq!(vault.read(&path("b.md")).unwrap(), "text");
    assert!(!vault.root().join("a.md").exists());

    vault.write(&path("folder/inner.md"), "inner").unwrap();
    vault.rename(&path("folder"), &path("moved")).unwrap();
    assert_eq!(vault.read(&path("moved/inner.md")).unwrap(), "inner");
    assert!(!vault.root().join("folder").exists());

    // Into a folder that does not exist yet.
    vault.rename(&path("b.md"), &path("new/deep/c.md")).unwrap();
    assert_eq!(vault.read(&path("new/deep/c.md")).unwrap(), "text");

    match vault.rename(&path("new/deep/c.md"), &path("moved/inner.md")) {
        Err(VaultError::AlreadyExists(existing)) => assert_eq!(existing.as_str(), "moved/inner.md"),
        other => panic!("expected AlreadyExists, got {other:?}"),
    }
    assert_eq!(vault.read(&path("new/deep/c.md")).unwrap(), "text");
    assert_eq!(vault.read(&path("moved/inner.md")).unwrap(), "inner");
}

#[test]
fn rename_changes_the_stored_case_of_files_and_folders() {
    let (_dir, vault) = new_vault();
    let old = path("folder/lower.md");
    vault.write(&old, "text").unwrap();
    vault.rename(&old, &path("folder/Lower.md")).unwrap();
    vault.rename(&path("folder"), &path("Folder")).unwrap();

    let entries = vault.scan().unwrap();
    assert_eq!(
        entries.into_iter().map(|entry| entry.path).collect::<Vec<_>>(),
        [path("Folder"), path("Folder/Lower.md")]
    );
    assert_eq!(vault.read(&path("Folder/Lower.md")).unwrap(), "text");
    assert_eq!(fs::read_dir(vault.root()).unwrap().count(), 1);
}

#[test]
fn rename_does_not_replace_a_separate_case_variant_hard_link() {
    let (_dir, vault) = new_vault();
    let (from, to) = (path("a.md"), path("A.md"));
    let (source, target) = (from.to_fs(vault.root()), to.to_fs(vault.root()));
    vault.write(&from, "text").unwrap();
    if target.exists() {
        return; // A case-insensitive directory cannot hold both entries.
    }
    fs::hard_link(&source, &target).unwrap();
    assert!(matches!(vault.rename(&from, &to), Err(VaultError::AlreadyExists(_))));
    assert!(source.exists() && target.exists());
}

#[test]
fn same_file_checks_identity_not_the_path_or_contents() {
    let (_dir, vault) = new_vault();
    let a = vault.root().join("a.md");
    let b = vault.root().join("b.md");
    let alias = vault.root().join("alias.md");
    fs::write(&a, "text").unwrap();
    fs::write(&b, "text").unwrap();
    fs::hard_link(&a, &alias).unwrap();
    assert!(!crate::same_file(&a, &b).unwrap());
    assert!(crate::same_file(&a, &alias).unwrap());
}

#[test]
fn delete_moves_into_the_trash() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "first").unwrap();
    vault.delete(&path("a.md")).unwrap();

    assert!(vault.scan().unwrap().is_empty());
    assert!(!vault.root().join("a.md").exists());
    assert_eq!(fs::read_to_string(vault.root().join(".trash").join("a.md")).unwrap(), "first");

    vault.write(&path("a.md"), "second").unwrap();
    vault.delete(&path("a.md")).unwrap();
    assert_eq!(fs::read_to_string(vault.root().join(".trash").join("a.md")).unwrap(), "first");
    assert_eq!(fs::read_to_string(vault.root().join(".trash").join("a 1.md")).unwrap(), "second");

    vault.write(&path("box/inner.md"), "inner").unwrap();
    vault.delete(&path("box")).unwrap();
    assert!(vault.root().join(".trash").join("box").join("inner.md").exists());
}

#[test]
fn delete_as_permanent_removes_the_file_and_the_folder_for_good() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "first").unwrap();
    vault.delete_as(&path("a.md"), Trash::Permanent).unwrap();
    assert!(!vault.root().join("a.md").exists());

    vault.write(&path("box/inner.md"), "inner").unwrap();
    vault.delete_as(&path("box"), Trash::Permanent).unwrap();
    assert!(!vault.root().join("box").exists());
    assert!(vault.scan().unwrap().is_empty());
    assert!(!vault.root().join(".trash").exists());
}

#[test]
fn delete_as_vault_moves_a_folder_into_the_trash() {
    let (_dir, vault) = new_vault();
    vault.write(&path("box/inner.md"), "inner").unwrap();
    vault.delete_as(&path("box"), Trash::Vault).unwrap();
    assert!(vault.root().join(".trash").join("box").join("inner.md").exists());
}

#[test]
fn a_file_that_is_not_there_cannot_go_to_the_system_trash() {
    let (_dir, vault) = new_vault();
    assert!(vault.delete_as(&path("missing.md"), Trash::System).is_err());
}

fn watcher(vault: &Vault) -> (Watcher, Receiver<VaultEvent>) {
    let (sender, receiver) = mpsc::channel();
    let watcher = vault
        .watch(move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
    // File system events take a moment to reach a fresh watcher.
    thread::sleep(Duration::from_millis(700));
    (watcher, receiver)
}

fn wait_for(events: &Receiver<VaultEvent>, wanted: impl Fn(&VaultEvent) -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(event) if wanted(&event) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

#[test]
fn watch_reports_changes() {
    let (_dir, vault) = new_vault();
    let (_watcher, events) = watcher(&vault);
    let note = vault.root().join("note.md");

    fs::write(&note, "one").unwrap();
    assert!(wait_for(&events, |event| *event == VaultEvent::Changed(path("note.md"))), "create");

    fs::write(&note, "two").unwrap();
    assert!(wait_for(&events, |event| *event == VaultEvent::Changed(path("note.md"))), "modify");

    let moved = vault.root().join("moved.md");
    fs::rename(&note, &moved).unwrap();
    assert!(wait_for(&events, |event| *event == VaultEvent::Removed(path("note.md"))), "rename from");
    assert!(wait_for(&events, |event| *event == VaultEvent::Changed(path("moved.md"))), "rename to");

    fs::remove_file(&moved).unwrap();
    assert!(wait_for(&events, |event| *event == VaultEvent::Removed(path("moved.md"))), "delete");

    // Nothing at all is reported for a dot folder.
    fs::create_dir(vault.root().join(".hidden")).unwrap();
    fs::write(vault.root().join(".hidden").join("inner.md"), "text").unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(VaultEvent::Changed(path) | VaultEvent::Removed(path)) => {
                assert!(!path.as_str().starts_with('.'), "hidden path reported: {path}");
            }
            Ok(VaultEvent::Rescan) | Err(_) => {}
        }
    }
}

#[test]
fn registry_remembers_vaults() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("config").join("vaults.json");
    assert!(VaultRegistry::load_from(file.clone()).vaults().is_empty());

    fs::create_dir(dir.path().join("config")).unwrap();
    fs::write(&file, "this is not json").unwrap();
    assert!(VaultRegistry::load_from(file.clone()).vaults().is_empty());

    let first = dir.path().join("first");
    let second = dir.path().join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    let (first, second) = (first.canonicalize().unwrap(), second.canonicalize().unwrap());

    let mut registry = VaultRegistry::load_from(file.clone());
    registry.touch(&first).unwrap();
    registry.touch(&second).unwrap();
    registry.touch(&first).unwrap();
    let paths: Vec<PathBuf> = registry.vaults().iter().map(|vault| vault.path.clone()).collect();
    assert_eq!(paths, vec![first.clone(), second.clone()]);
    assert!(registry.vaults()[0].last_opened > 0);

    let mut reloaded = VaultRegistry::load_from(file);
    assert_eq!(reloaded.vaults(), registry.vaults());

    reloaded.forget(&first).unwrap();
    assert_eq!(reloaded.vaults().len(), 1);
    assert_eq!(reloaded.vaults()[0].path, second);
}
