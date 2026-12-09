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
fn file_times_and_missing_file() {
    let (_dir, vault) = new_vault();
    vault.write(&path("a.md"), "x").unwrap();
    assert!(
        std::time::SystemTime::now().duration_since(vault.times(&path("a.md")).modified.unwrap()).unwrap().as_secs()
            < 60
    );
    assert_eq!(vault.times(&path("missing.md")), Times::default());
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
