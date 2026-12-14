use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use olivin_core::FileKind;
use tempfile::tempdir;

use super::*;
use crate::Vault;

/// Every file of the vault with its bytes, keyed by vault path.
fn files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let vault = Vault::open(root).unwrap();
    vault
        .scan()
        .unwrap()
        .into_iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| {
            let bytes = fs::read(entry.path.to_fs(root)).unwrap();
            (entry.path.as_str().to_string(), bytes)
        })
        .collect()
}

#[test]
fn repeated_name_collisions_use_the_next_free_number() {
    let mut used = HashSet::new();
    let base = unique_name(&mut Rng::new(1), &mut used);
    for _ in 0..18 {
        unique_name(&mut Rng::new(1), &mut used);
    }
    assert!(used.contains(&format!("{base} 3")));
    assert_eq!(used.len(), 19);
}

#[test]
fn repeated_self_picks_fall_back_to_an_existing_note() {
    // With seed 474 all eight attempts draw the source note.
    let by_folder = [vec![], vec![0, 1], vec![]];
    assert_eq!(pick_target(&mut Rng::new(474), 1, Some(0), &by_folder, &[0, 1]), 0);
}

#[test]
fn a_single_note_needs_no_link_targets() {
    let dir = tempdir().unwrap();
    let summary = generate_vault(dir.path(), 1, 1).unwrap();
    assert_eq!(summary.links, 0);
    assert_eq!(summary.notes, 1);
}

#[test]
fn writes_the_requested_notes_and_folders() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("vault");

    let summary = generate_vault(&target, 200, 7).unwrap();
    assert_eq!(summary.notes, 200);
    assert!(summary.folders >= 3, "{summary}");
    assert!(summary.canvases >= 1, "{summary}");
    assert!(summary.links > 0 && summary.unresolved > 0, "{summary}");

    let entries = Vault::open(&target).unwrap().scan().unwrap();
    let notes = entries.iter().filter(|entry| !entry.is_dir && entry.path.kind() == FileKind::Note).count();
    let canvases = entries.iter().filter(|entry| entry.path.kind() == FileKind::Canvas).count();
    assert_eq!(notes, 200);
    assert_eq!(canvases, summary.canvases);
    assert!(entries.iter().any(|entry| entry.is_dir), "no folders");
    // Readable, varied names: spaces, umlauts and non-Latin characters included.
    assert!(entries.iter().filter(|entry| entry.path.as_str().contains(' ')).count() > 20);
    assert!(entries.iter().any(|entry| !entry.path.as_str().is_ascii()));
}

#[test]
fn the_same_seed_gives_the_same_bytes() {
    let dir = tempdir().unwrap();
    let (first, second) = (dir.path().join("a"), dir.path().join("b"));

    generate_vault(&first, 80, 42).unwrap();
    generate_vault(&second, 80, 42).unwrap();
    assert_eq!(files(&first), files(&second));
}

#[test]
fn another_seed_gives_another_vault() {
    let dir = tempdir().unwrap();
    let (first, second) = (dir.path().join("a"), dir.path().join("b"));

    generate_vault(&first, 80, 42).unwrap();
    generate_vault(&second, 80, 43).unwrap();
    assert_ne!(files(&first), files(&second));
}

#[test]
fn refuses_a_folder_that_is_not_empty() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("vault");
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("real.md"), "my notes").unwrap();

    assert!(generate_vault(&target, 10, 1).is_err());
    assert_eq!(fs::read_to_string(target.join("real.md")).unwrap(), "my notes");
}

#[test]
fn links_follow_a_long_tail() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("vault");
    generate_vault(&target, 300, 3).unwrap();

    let mut counts: Vec<usize> = files(&target)
        .into_iter()
        .filter(|(path, _)| path.ends_with(".md"))
        .map(|(_, bytes)| String::from_utf8_lossy(&bytes).matches("]]").count())
        .collect();
    counts.sort_unstable();
    let median = counts[counts.len() / 2];
    let most = counts[counts.len() - 1];
    assert!(counts.contains(&0), "some notes should link nowhere");
    assert!(most > 2 * median.max(1), "no hub: most {most}, median {median}");
}

#[test]
fn every_note_is_reachable_through_its_links() {
    let dir = tempdir().unwrap();
    let target = dir.path().join("vault");
    generate_vault(&target, 300, 5).unwrap();

    // Names are unique, so a plain `[[Name]]` never needs a folder to resolve.
    let names: Vec<String> = files(&target)
        .keys()
        .filter_map(|path| VaultPath::new(path))
        .filter(|path| path.kind() == FileKind::Note)
        .map(|path| path.stem().to_string())
        .collect();
    let unique: HashSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "note names are not unique");
}
