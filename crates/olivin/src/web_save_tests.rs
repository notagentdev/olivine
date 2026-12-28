//! The tests of saving a page to the vault.

use super::*;
use crate::session::Session;
use olivin_vault::Vault;

#[test]
fn a_title_names_the_note() {
    assert_eq!(note_name("A page: what it says *really*", "https://test/a"), "A page what it says really");
    assert_eq!(note_name("  Spaced   out  ", "https://test/"), "Spaced out");
    assert_eq!(note_name("...dashes and dots---", "https://test/"), "dashes and dots");
}

#[test]
fn a_title_of_nothing_falls_back_to_the_host() {
    assert_eq!(note_name("", "https://notes.test/a/page"), "notes.test");
    assert_eq!(note_name("///", "https://notes.test/a/page"), "notes.test");
    assert_eq!(note_name("", "not an address"), FALLBACK);
}

#[test]
fn a_long_title_is_cut_at_a_boundary_of_a_character() {
    let long = "word ".repeat(60);
    let name = note_name(&long, "https://test/");
    assert!(name.len() <= LONGEST, "{name}");
    assert!(name.starts_with("word word"), "{name}");
    assert_eq!(note_name(&"x".repeat(LONGEST + 40), "https://test/"), "x".repeat(LONGEST));
    // The cut lands on a boundary: two bytes of a letter are not half a letter.
    let wide = "é".repeat(LONGEST);
    let name = note_name(&wide, "https://test/");
    assert!(name.len() <= LONGEST);
    assert!(name.chars().count() <= LONGEST / 2);
}

#[test]
fn a_picture_takes_its_name_from_its_address_and_its_bytes() {
    let png = b"\x89PNG\r\n\x1a\n";
    assert_eq!(picture_name("https://test/a/Photo.png?size=2", png), "Photo.png");
    assert_eq!(picture_name("https://test/a/Photo%20one.jpeg", png), "Photo one.png");
    assert_eq!(picture_name("https://test/", b"nothing at all"), "Picture.png");
}

#[test]
fn an_svg_of_the_web_is_a_picture_the_vault_takes() {
    let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>"#;
    assert_eq!(picture_name("https://test/a/Logo.svg", svg), "Logo.svg");
}

#[test]
fn a_picture_of_a_long_name_keeps_its_extension() {
    let name = picture_name(&format!("https://test/a/{}.png", "x".repeat(400)), b"\x89PNG\r\n\x1a\n");
    assert!(name.len() <= LONGEST, "{name}");
    assert!(name.ends_with(".png"), "{name}");
}

#[test]
fn a_picture_the_vault_must_not_reach_is_refused() {
    assert_eq!(fetch("http://127.0.0.1/one.png").unwrap_err(), "Local and private picture hosts are not allowed");
    assert_eq!(fetch("http://localhost/one.png").unwrap_err(), "Local and private picture hosts are not allowed");
    assert_eq!(fetch("file:///etc/passwd").unwrap_err(), "Only HTTP and HTTPS pictures are supported");
    assert_eq!(fetch("not an address").unwrap_err(), "The picture address is not valid");
}

/// A vault in a temporary folder, opened as a session.
fn vault() -> (tempfile::TempDir, Vault) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let vault = Vault::open(folder.path()).expect("a vault");
    (folder, vault)
}

#[test]
fn the_folder_of_the_setting_is_made_when_the_vault_has_none_of_that_name() {
    let (_folder, vault) = vault();
    assert_eq!(folder(&vault, ""), None);
    assert_eq!(folder(&vault, "Notes"), VaultPath::new("Notes"));
    assert!(vault.root().join("Notes").is_dir());
    assert_eq!(folder(&vault, "Deep/Deeper"), VaultPath::new("Deep/Deeper"));
    assert!(vault.root().join("Deep/Deeper").is_dir());
    assert_eq!(folder(&vault, ".."), None);
}

#[test]
fn a_page_never_takes_the_name_of_a_note() {
    let (folder_path, vault) = vault();
    std::fs::write(folder_path.path().join("A page.md"), "one").expect("a note");
    let first = free_path(&vault, None, "A page").expect("a free name");
    assert_eq!(first.as_str(), "A page 1.md");
    std::fs::write(folder_path.path().join("A page 1.md"), "two").expect("a note");
    assert_eq!(free_path(&vault, None, "A page").map(|path| path.as_str().to_owned()).as_deref(), Some("A page 2.md"));
    assert_eq!(std::fs::read_to_string(folder_path.path().join("A page.md")).expect("the note"), "one");
}

#[test]
fn a_saved_page_lands_in_the_folder_of_the_setting() {
    let (folder_path, vault) = vault();
    let (mut session, _) = Session::load(folder_path.path()).expect("a session");
    let place = folder(&vault, "Notes");
    let path = free_path(&vault, place.as_ref(), "A page").expect("a free name");
    assert_eq!(path.as_str(), "Notes/A page.md");
    session.create_new(&path, "text").expect("a note");
    assert!(folder_path.path().join("Notes/A page.md").is_file());
}
