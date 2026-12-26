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

#[test]
fn creation_cannot_use_an_existing_file_as_a_folder() {
    let (_dir, vault) = new_vault();
    let note = path("a.md");
    vault.write(&note, "one").unwrap();
    assert!(matches!(vault.create_note(Some(&note), "child"), Err(VaultError::Io(_))));
    assert!(matches!(vault.create_new(&path("a.md/child.md"), "child"), Err(VaultError::Io(_))));
    assert_eq!(vault.read(&note).unwrap(), "one");
}

#[test]
fn file_times_and_missing_file() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "x").unwrap();
    assert!(
        std::time::SystemTime::now().duration_since(vault.times(&path("a.md")).modified.unwrap()).unwrap().as_secs()
            < 60
    );
    assert_eq!(vault.times(&path("missing.md")), Times::default());
}

#[test]
fn times_reuses_the_leaf_stat_after_checking_each_component() {
    let (_dir, vault) = new_vault();
    let note = path("folder/a.md");
    let leaf = note.to_fs(vault.root());
    vault.write(&note, "text").unwrap();
    let expected = vault.times(&note);
    assert!(expected.modified.is_some());
    let mut calls = Vec::new();
    let actual = vault.times_with(&note, |path| {
        calls.push(path.to_path_buf());
        let metadata = fs::symlink_metadata(path)?;
        if path == leaf {
            // The final stat still describes the note even if it goes away.
            fs::remove_file(path)?;
        }
        Ok(metadata)
    });
    assert_eq!(actual, expected);
    assert_eq!(calls, [vault.root().join("folder"), leaf]);
}

#[cfg(unix)]
#[test]
fn times_do_not_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let (_dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "x").unwrap();
    symlink(outside.path(), vault.root().join("link")).unwrap();
    assert_eq!(vault.times(&path("link/secret.md")), Times::default());
}

#[test]
fn bytes_round_trip_and_leave_no_temporary_file() {
    let (_dir, vault) = new_vault();
    let bytes: Vec<u8> = (0..1_000_000_usize).map(|i| (i % 256) as u8).collect();
    vault.write_bytes(&path("deep/er/pic.bin"), &bytes).unwrap();
    assert_eq!(vault.read_bytes(&path("deep/er/pic.bin")).unwrap(), bytes);
    assert_eq!(fs::read_dir(vault.root().join("deep/er")).unwrap().count(), 1);
    assert!(matches!(vault.read_bytes(&path("missing.bin")), Err(VaultError::Io(_))));
}

#[test]
fn replace_read_writes_without_a_second_text_read() {
    let (_dir, vault) = new_vault();
    let note = path("notes/a.md");
    vault.write(&note, "before").unwrap();
    let version = vault.read_for_replace(&note).unwrap();
    assert_eq!(version.text(), "before");
    vault.replace_read_with(version, "after", |_| panic!("reread unchanged text")).unwrap();

    assert_eq!(vault.read(&note).unwrap(), "after");
    assert_eq!(fs::read_dir(vault.root().join("notes")).unwrap().count(), 1);
}

#[test]
fn replace_read_refuses_an_in_place_timestamp_change() {
    use std::error::Error;
    let (_dir, vault) = new_vault();
    let note = path("a.md");
    assert!(vault.read(&note).unwrap_err().source().is_some());
    vault.write(&note, "one").unwrap();
    let version = vault.read_for_replace(&note).unwrap();
    let file = fs::OpenOptions::new().write(true).open(note.to_fs(vault.root())).unwrap();
    file.set_modified(std::time::UNIX_EPOCH).unwrap();
    let error = vault.replace_read(version, "mine").unwrap_err();
    assert!(error.source().is_none());
    assert!(matches!(error, VaultError::Changed(path) if path == note));
    assert_eq!(vault.read(&note).unwrap(), "one");
}

#[test]
fn replace_read_refuses_a_replacement_with_matching_size_and_mtime() {
    let (_dir, vault) = new_vault();
    let note = path("notes/a.md");
    let absolute = note.to_fs(vault.root());
    vault.write(&note, "one").unwrap();
    let modified = fs::metadata(&absolute).unwrap().modified().unwrap();
    let version = vault.read_for_replace(&note).unwrap();
    vault.write(&note, "two").unwrap();
    fs::OpenOptions::new().write(true).open(&absolute).unwrap().set_modified(modified).unwrap();
    assert_eq!(fs::metadata(&absolute).unwrap().modified().unwrap(), modified);

    assert!(matches!(vault.replace_read(version, "mine"), Err(VaultError::Changed(path)) if path == note));
    assert_eq!(vault.read(&note).unwrap(), "two");
}

#[test]
fn attachment_path_for_the_four_places() {
    let (_dir, vault) = new_vault();
    let note = path("notes/a.md");
    let at = |place| vault.attachment_path(&note, "pic.png", &place).unwrap();
    assert_eq!(at(AttachmentPlace::VaultRoot), path("pic.png"));
    assert_eq!(at(AttachmentPlace::Folder(path("Assets"))), path("Assets/pic.png"));
    assert_eq!(at(AttachmentPlace::SameFolder), path("notes/pic.png"));
    assert_eq!(at(AttachmentPlace::Subfolder("files".into())), path("notes/files/pic.png"));
    // A note at the root: its folder is the root.
    let root_note = path("a.md");
    assert_eq!(vault.attachment_path(&root_note, "pic.png", &AttachmentPlace::SameFolder).unwrap(), path("pic.png"));
    assert_eq!(
        vault.attachment_path(&root_note, "pic.png", &AttachmentPlace::Subfolder("files".into())).unwrap(),
        path("files/pic.png")
    );
    assert!(vault.scan().unwrap().is_empty(), "creates nothing");
}

#[test]
fn attachment_path_numbers_a_taken_name() {
    let (_dir, vault) = new_vault();
    let note = path("a.md");
    let place = AttachmentPlace::Folder(path("Assets"));
    vault.write_bytes(&path("Assets/pic.png"), b"1").unwrap();
    assert_eq!(vault.attachment_path(&note, "pic.png", &place).unwrap(), path("Assets/pic 1.png"));
    vault.write_bytes(&path("Assets/pic 1.png"), b"2").unwrap();
    assert_eq!(vault.attachment_path(&note, "pic.png", &place).unwrap(), path("Assets/pic 2.png"));

    vault.write_bytes(&path("Assets/README"), b"x").unwrap();
    assert_eq!(vault.attachment_path(&note, "README", &place).unwrap(), path("Assets/README 1"));
}

#[test]
fn attachment_path_refuses_bad_names() {
    let (_dir, vault) = new_vault();
    for name in ["a/b.png", "a\\b.png", "", "  ", ".", "..", "/x.png"] {
        let result = vault.attachment_path(&path("a.md"), name, &AttachmentPlace::VaultRoot);
        assert!(matches!(result, Err(VaultError::InvalidName(_))), "{name:?}");
    }
}

#[test]
fn import_file_copies_into_the_vault() {
    let (_dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    let file = outside.path().join("photo.jpg");
    fs::write(&file, [0_u8, 255, 7]).unwrap();
    let place = AttachmentPlace::Folder(path("Assets"));

    let first = vault.import_file(&file, &path("a.md"), &place).unwrap();
    assert_eq!(first, path("Assets/photo.jpg"));
    assert_eq!(vault.read_bytes(&first).unwrap(), [0, 255, 7]);
    let second = vault.import_file(&file, &path("a.md"), &place).unwrap();
    assert_eq!(second, path("Assets/photo 1.jpg"));
    assert!(file.exists());
}

#[test]
fn a_file_inside_the_vault_is_not_copied() {
    let (_dir, vault) = new_vault();
    vault.write_bytes(&path("x/pic.png"), b"png").unwrap();
    let inside = vault.root().join("x").join("pic.png");
    let imported = vault.import_file(&inside, &path("a.md"), &AttachmentPlace::Folder(path("Assets"))).unwrap();
    assert_eq!(imported, path("x/pic.png"));
    assert!(!vault.root().join("Assets").exists());
}

#[test]
fn import_file_of_a_missing_file_fails() {
    let (dir, vault) = new_vault();
    let result = vault.import_file(&dir.path().join("nope/none.png"), &path("a.md"), &AttachmentPlace::VaultRoot);
    assert!(matches!(result, Err(VaultError::Io(_))));
}

#[test]
fn templates_lists_the_notes_below_a_folder() {
    let (_dir, vault) = new_vault();
    assert!(vault.templates(&path("Templates")).unwrap().is_empty());
    for file in
        ["Templates/b.md", "Templates/a.md", "Templates/sub/c.md", "Templates/pic.png", "Templates2/d.md", "e.md"]
    {
        vault.write_bytes(&path(file), b"x").unwrap();
    }
    vault.create_folder(&path("Templates/folder.md")).unwrap();
    assert_eq!(
        vault.templates(&path("Templates")).unwrap(),
        vec![path("Templates/a.md"), path("Templates/b.md"), path("Templates/sub/c.md")]
    );
}

#[test]
fn templates_reads_only_its_folder_and_still_finds_every_note() {
    let (_dir, vault) = new_vault();
    for file in [
        "Templates/a.md",
        "Templates/sub/deeper/b.md",
        "Templates/.hidden.md",
        "Templates/pic.png",
        "other/notes/c.md",
        "other/d.md",
        "loose.md",
    ] {
        vault.write_bytes(&path(file), b"x").unwrap();
    }
    vault.create_folder(&path("other/empty")).unwrap();

    assert_eq!(
        vault.templates(&path("Templates")).unwrap(),
        vec![path("Templates/a.md"), path("Templates/sub/deeper/b.md")]
    );
    assert!(vault.templates(&path("nope")).unwrap().is_empty());
    assert!(vault.templates(&path("other/empty")).unwrap().is_empty());
    assert!(vault.templates(&path("loose.md")).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn templates_of_a_symlink_to_a_folder_is_empty() {
    use std::os::unix::fs::symlink;
    let (_dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    fs::write(outside.path().join("note.md"), "x").unwrap();
    symlink(outside.path(), vault.root().join("link")).unwrap();

    assert!(vault.templates(&path("link")).unwrap().is_empty());
}

#[test]
fn scan_of_a_root_that_is_gone_is_an_error() {
    let (dir, vault) = new_vault();
    vault.write(&path("a.md"), "x").unwrap();
    fs::remove_dir_all(dir.path()).unwrap();

    assert!(matches!(vault.scan(), Err(VaultError::Io(_))));
}

#[test]
fn create_new_writes_the_text_into_folders_it_makes() {
    let (_dir, vault) = new_vault();
    let text = "# Grüße\r\nzweite Zeile, 😀 und Ä\r\n";

    vault.create_new(&path("journal/2026/07/01.md"), text).unwrap();
    assert_eq!(vault.read_bytes(&path("journal/2026/07/01.md")).unwrap(), text.as_bytes());
    let folder = path("journal/2026/07").to_fs(vault.root());
    let left: Vec<_> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(left, vec![std::ffi::OsString::from("01.md")]);
}

#[test]
fn create_new_bytes_preserves_binary_data_and_refuses_to_replace_it() {
    let (_dir, vault) = new_vault();
    let target = path("assets/data.bin");
    let bytes = [0, 0xFF, 0x80];
    vault.create_new_bytes(&target, &bytes).unwrap();
    assert!(matches!(vault.create_new_bytes(&target, b"other"), Err(VaultError::AlreadyExists(_))));
    assert_eq!(vault.read_bytes(&target).unwrap(), bytes);
}

#[test]
fn create_new_refuses_a_taken_path() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "old").unwrap();
    assert!(matches!(
        vault.create_new(&path("a.md"), "new"),
        Err(VaultError::AlreadyExists(existing)) if existing.as_str() == "a.md"
    ));
    assert_eq!(vault.read(&path("a.md")).unwrap(), "old");

    vault.create_folder(&path("folder")).unwrap();
    assert!(matches!(vault.create_new(&path("folder"), "new"), Err(VaultError::AlreadyExists(_))));
    assert!(vault.scan().unwrap().iter().any(|entry| entry.is_dir && entry.path.as_str() == "folder"));
}

#[test]
fn eight_threads_that_create_one_path_get_one_winner() {
    let (_dir, vault) = new_vault();
    let target = path("same/note.md");
    let outcomes: Vec<(usize, Result<(), VaultError>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|index| {
                let (vault, target) = (&vault, &target);
                scope.spawn(move || (index, vault.create_new(target, &format!("text {index}"))))
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });

    let winners: Vec<usize> = outcomes.iter().filter(|(_, result)| result.is_ok()).map(|(index, _)| *index).collect();
    assert_eq!(winners.len(), 1, "{outcomes:?}");
    let refused = outcomes
        .iter()
        .filter(|(_, result)| matches!(result, Err(VaultError::AlreadyExists(path)) if path.as_str() == "same/note.md"))
        .count();
    assert_eq!(refused, 7, "{outcomes:?}");
    assert_eq!(vault.read(&target).unwrap(), format!("text {}", winners[0]));
    assert_eq!(fs::read_dir(vault.root().join("same")).unwrap().count(), 1, "no temporary file left");
}

#[cfg(unix)]
#[test]
fn create_new_refuses_a_path_through_a_symlink() {
    use std::os::unix::fs::symlink;
    let (_dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    symlink(outside.path(), vault.root().join("link")).unwrap();

    assert!(vault.create_new(&path("link/note.md"), "text").is_err());
    assert!(!outside.path().join("note.md").exists());
}

/// Ignored: it makes 10,000 files. `cargo test -p olivin-vault -- --ignored --nocapture benchmark`.
#[test]
#[ignore]
fn benchmark_templates_over_ten_thousand_notes() {
    use std::time::Instant;

    let (_dir, vault) = new_vault();
    // `fs::write`, not `write_bytes`: 10,000 synced writes would take minutes.
    for folder in 0..50 {
        let dir = path(&format!("notes/{folder}")).to_fs(vault.root());
        fs::create_dir_all(&dir).unwrap();
        for index in 0..200 {
            fs::write(dir.join(format!("{folder}-{index}.md")), "x").unwrap();
        }
    }
    for name in ["a.md", "b.md", "sub/c.md", "sub/d.md", "e.md"] {
        vault.write_bytes(&path(&format!("Templates/{name}")), b"x").unwrap();
    }

    let started = Instant::now();
    let new = vault.templates(&path("Templates")).unwrap();
    let with_folder_walk = started.elapsed();

    let started = Instant::now();
    let prefix = "Templates/";
    let old: Vec<VaultPath> = vault
        .scan()
        .unwrap()
        .into_iter()
        .filter(|entry| {
            !entry.is_dir && entry.path.as_str().starts_with(prefix) && entry.path.kind() == olivin_core::FileKind::Note
        })
        .map(|entry| entry.path)
        .collect();
    let with_whole_scan = started.elapsed();

    println!("templates: {with_folder_walk:?} for one folder; whole scan: {with_whole_scan:?}");
    assert_eq!(new, old);
    assert_eq!(new.len(), 5);
}

#[test]
fn a_taken_note_name_still_gets_its_number() {
    let (_dir, vault) = new_vault();
    assert_eq!(vault.create_note(None, "a").unwrap(), path("a.md"));
    assert_eq!(vault.create_note(None, "a").unwrap(), path("a 1.md"));
    assert_eq!(vault.create_note(None, "a.b").unwrap(), path("a.b.md"));
    assert_eq!(vault.create_note(None, "a.b").unwrap(), path("a.b 1.md"));
}

#[test]
fn import_file_of_3_mib_arrives_byte_for_byte_without_a_temporary_file() {
    let (_dir, vault) = new_vault();
    let outside = tempdir().unwrap();
    let bytes: Vec<u8> = (0..3 * 1024 * 1024_usize).map(|i| (i * 7 % 251) as u8).collect();
    let file = outside.path().join("video.mp4");
    fs::write(&file, &bytes).unwrap();

    let imported = vault.import_file(&file, &path("a.md"), &AttachmentPlace::Folder(path("Assets"))).unwrap();
    assert_eq!(vault.read_bytes(&imported).unwrap(), bytes);
    assert_eq!(fs::read_dir(vault.root().join("Assets")).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_write_keeps_the_rights_and_the_attributes_of_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, vault) = new_vault();
    let file = dir.path().join("a.md");
    fs::write(&file, "one").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    // A file system without extended attributes has none to keep.
    let tagged = xattr::set(&file, "user.olivine", b"tag").is_ok();
    vault.write(&path("a.md"), "two").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "two");
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    if tagged {
        assert_eq!(xattr::get(&file, "user.olivine").unwrap().as_deref(), Some(b"tag".as_slice()));
    }
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_write_keeps_when_the_file_was_created() {
    let (dir, vault) = new_vault();
    let file = dir.path().join("a.md");
    fs::write(&file, "one").unwrap();
    let created = fs::metadata(&file).unwrap().created().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    vault.write(&path("a.md"), "two").unwrap();
    let metadata = fs::metadata(&file).unwrap();
    assert_eq!(metadata.created().unwrap(), created);
    assert!(metadata.modified().unwrap() > created);
}
