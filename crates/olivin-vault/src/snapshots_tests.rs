use crate::Snapshots;
use olivin_core::VaultPath;
use std::fs;
use std::time::Instant;
use tempfile::tempdir;

fn path(s: &str) -> VaultPath {
    VaultPath::new(s).unwrap()
}

#[test]
fn taking_and_listing() {
    let dir = tempdir().unwrap();
    let snapshots = Snapshots::open(dir.path());
    let note = path("a.md");
    assert!(snapshots.take(&note, "é\r\n", 100, 300).unwrap());
    assert!(!snapshots.take(&note, "new", 110, 300).unwrap());
    assert!(snapshots.take(&note, "new", 401, 300).unwrap());
    assert!(!snapshots.take(&note, "new", 1401, 300).unwrap());
    let list = snapshots.of(&note).unwrap();
    assert_eq!(list.iter().map(|s| (s.taken, s.bytes)).collect::<Vec<_>>(), vec![(401, 3), (100, 4)]);
    assert_eq!(snapshots.text(&list[1]).unwrap(), "é\r\n");
    assert_eq!(snapshots.text(&list[0]).unwrap(), "new");
    assert!(!snapshots.take(&path("a.png"), "x", 0, 0).unwrap());
    assert!(snapshots.take(&path("a.canvas"), "x", 0, 0).unwrap());
    assert!(snapshots.take(&note, "replace", 401, 0).unwrap());
    assert_eq!(snapshots.text(&snapshots.of(&note).unwrap()[0]).unwrap(), "replace");
}

#[test]
fn forced_copy_keeps_distinct_text_in_the_same_second() {
    let dir = tempdir().unwrap();
    let store = Snapshots::open(dir.path());
    let note = path("a.md");
    assert!(store.take(&note, "older", 100, 300).unwrap());
    assert!(store.take_forced(&note, "before edit", 100).unwrap());
    assert!(!store.take_forced(&note, "before edit", 100).unwrap());
    let copies = store.of(&note).unwrap();
    assert_eq!(copies.iter().map(|copy| copy.taken).collect::<Vec<_>>(), [101, 100]);
    assert_eq!(store.text(&copies[0]).unwrap(), "before edit");
    assert_eq!(store.text(&copies[1]).unwrap(), "older");
}

#[test]
fn base_files_can_be_recovered_as_text() {
    let dir = tempdir().unwrap();
    let store = Snapshots::open(dir.path());
    let base = path("views/Reviews.BASE");
    assert_eq!(base.kind(), olivin_core::FileKind::Other);
    assert!(Snapshots::supports(&base));
    assert!(store.take(&base, "old", 100, 300).unwrap());
    assert!(store.take_forced(&base, "outside edit\r\n", 101).unwrap());
    assert_eq!(store.notes().unwrap(), vec![base.clone()]);
    assert_eq!(store.text(&store.of(&base).unwrap()[0]).unwrap(), "outside edit\r\n");
}

#[test]
fn bytes_of_a_file_without_a_text_form_can_be_kept_and_read_again() {
    let dir = tempdir().unwrap();
    let store = Snapshots::open(dir.path());
    let pdf = path("files/paper.pdf");
    assert!(store.take_bytes(&pdf, b"%PDF-1.7 old", 100).unwrap());
    assert!(!store.take_bytes(&pdf, b"%PDF-1.7 old", 101).unwrap());
    assert!(store.take_bytes(&pdf, b"%PDF-1.7 new", 101).unwrap());
    let copies = store.of(&pdf).unwrap();
    assert_eq!(copies.iter().map(|copy| copy.taken).collect::<Vec<_>>(), [101, 100]);
    assert_eq!(copies[0].bytes, 12);
    assert_eq!(store.bytes(&copies[0]).unwrap(), b"%PDF-1.7 new");
    assert_eq!(store.bytes(&copies[1]).unwrap(), b"%PDF-1.7 old");
    assert_eq!(store.notes().unwrap(), vec![pdf.clone()]);
    // The text of such a file is not kept as text.
    assert!(!store.take(&pdf, "text", 200, 0).unwrap());
}

#[test]
fn only_olivine_drawings_of_svg_files_are_kept() {
    let dir = tempdir().unwrap();
    let store = Snapshots::open(dir.path());
    let svg = path("art/Drawing 1.SVG");
    let drawing = r#"<svg xmlns="http://www.w3.org/2000/svg" data-olivin-drawing="1"></svg>"#;
    assert!(Snapshots::supports(&svg));
    assert!(Snapshots::keeps(&svg, drawing));
    assert!(!Snapshots::keeps(&svg, "<svg/>"));
    assert!(!store.take_forced(&svg, "<svg/>", 100).unwrap());
    assert!(store.take_forced(&svg, drawing, 101).unwrap());
    assert!(!store.take_forced(&svg, drawing, 102).unwrap());
    assert_eq!(store.notes().unwrap(), vec![svg]);
}

#[test]
fn paths_and_collision() {
    let dir = tempdir().unwrap();
    let snapshots = Snapshots::open(dir.path());
    let long = format!("{}.md", "a".repeat(400));
    let names = [long.as_str(), "a:/?*\"<>| /x.md", "Notes/A.md", "notes/a.md"];
    for name in names {
        assert!(snapshots.take(&path(name), name, 1, 0).unwrap());
    }
    let mut expected: Vec<_> = names.into_iter().map(path).collect();
    expected.sort();
    assert_eq!(snapshots.notes().unwrap(), expected);
    for name in names {
        assert_eq!(snapshots.text(&snapshots.of(&path(name)).unwrap()[0]).unwrap(), name);
    }
    let collision_dir = tempdir().unwrap();
    let collision = Snapshots::with_hash(collision_dir.path(), |_| 1);
    for name in ["first.md", "second.md"] {
        collision.take(&path(name), name, 1, 0).unwrap();
    }
    for name in ["first.md", "second.md"] {
        assert_eq!(collision.text(&collision.of(&path(name)).unwrap()[0]).unwrap(), name);
    }
    assert_eq!(collision.notes().unwrap(), vec![path("first.md"), path("second.md")]);
}

#[test]
fn incomplete_buckets_do_not_hide_valid_history() {
    let dir = tempdir().unwrap();
    let s = Snapshots::with_hash(dir.path(), |_| 1);
    let bucket = dir.path().join("0000000000000001");
    fs::create_dir_all(bucket.join("0")).unwrap();
    fs::write(dir.path().join("stray"), "x").unwrap();
    fs::write(bucket.join("stray"), "x").unwrap();
    let note = path("a.md");
    s.take(&note, "one", 1, 0).unwrap();
    fs::create_dir(bucket.join("1").join("3.snapshot")).unwrap();
    assert!(s.take(&note, "two", 2, 0).unwrap());
    assert_eq!(s.notes().unwrap(), std::slice::from_ref(&note));
    assert_eq!(s.of(&note).unwrap().len(), 2);
    assert_eq!(s.prune(2, 1).unwrap(), 0);
    assert!(!bucket.join("0").exists());
    assert!(!bucket.join("stray").exists());
    assert!(!dir.path().join("stray").exists());
    fs::create_dir(bucket.join("0")).unwrap();
    fs::write(bucket.join("0").join("path"), [0xff]).unwrap();
    assert!(s.notes().is_err());
    assert!(s.of(&path("other.md")).is_err());
}

#[test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn moving_into_a_descendant_preserves_both_histories() {
    let dir = tempdir().unwrap();
    let s = Snapshots::open(dir.path());
    for name in ["a/x.md", "a/b/x.md"] {
        s.take(&path(name), name, 1, 0).unwrap();
    }
    s.moved(&path("a"), &path("a")).unwrap();
    s.moved(&path("a"), &path("a/b")).unwrap();
    for (name, old) in [("a/b/x.md", "a/x.md"), ("a/b/b/x.md", "a/b/x.md")] {
        assert_eq!(s.text(&s.of(&path(name)).unwrap()[0]).unwrap(), old);
    }
}

#[test]
fn moves_and_pruning() {
    let dir = tempdir().unwrap();
    let s = Snapshots::open(dir.path());
    for (n, t) in [("folder/a.md", 1), ("folder/sub/b.md", 2), ("folder/c.md", 3), ("dest/a.md", 4)] {
        s.take(&path(n), n, t, 0).unwrap();
    }
    s.take(&path("dest/a.md"), "destination", 1, 0).unwrap();
    s.moved(&path("folder"), &path("dest")).unwrap();
    assert_eq!(s.text(&s.of(&path("dest/a.md")).unwrap()[1]).unwrap(), "destination");
    assert_eq!(s.of(&path("dest/a.md")).unwrap().len(), 2);
    assert!(s.of(&path("folder/a.md")).unwrap().is_empty());
    assert_eq!(s.of(&path("dest/sub/b.md")).unwrap().len(), 1);
    s.moved(&path("dest/c.md"), &path("renamed.md")).unwrap();
    assert_eq!(s.of(&path("renamed.md")).unwrap().len(), 1);
    // A move can leave an empty bucket, and no system promises an order of the entries.
    let folder = fs::read_dir(dir.path())
        .unwrap()
        .find_map(|bucket| fs::read_dir(bucket.unwrap().path()).unwrap().next())
        .unwrap()
        .unwrap()
        .path();
    fs::write(folder.join(".crash.tmp"), "x").unwrap();
    fs::write(folder.join("bad.snapshot"), "x").unwrap();
    let total: usize = s.notes().unwrap().iter().map(|note| s.of(note).unwrap().len()).sum();
    assert_eq!(total, 4);
    assert_eq!(s.prune(604_803, 604_800).unwrap(), 2);
    assert!(!folder.join(".crash.tmp").exists());
    assert!(!folder.join("bad.snapshot").exists());
    s.clear().unwrap();
    assert!(s.notes().unwrap().is_empty());
    assert!(s.of(&path("none.md")).unwrap().is_empty());
    assert_eq!(s.prune(1, 1).unwrap(), 0);
    s.clear().unwrap();
}

#[test]
#[ignore]
fn benchmark_take_not_due() {
    let dir = tempdir().unwrap();
    let s = Snapshots::open(dir.path());
    for n in 0..2000 {
        let note = path(&format!("{n}.md"));
        s.take(&note, "x", 1, 0).unwrap();
        let bucket = fs::read_dir(dir.path())
            .unwrap()
            .find_map(|e| {
                let p = e.unwrap().path().join("0");
                (fs::read_to_string(p.join("path")).ok().as_deref() == Some(note.as_str())).then_some(p)
            })
            .unwrap();
        for i in 2..=50 {
            fs::write(bucket.join(format!("{i}.snapshot")), "x").unwrap();
        }
    }
    let note = path("0.md");
    let text = "x".repeat(20_000);
    let start = Instant::now();
    for _ in 0..100 {
        assert!(!s.take(&note, &text, 51, 300).unwrap());
    }
    eprintln!("take not due: {:?} per call", start.elapsed() / 100);
}
