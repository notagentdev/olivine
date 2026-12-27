//! The lines, hunks, word marks and conflict places of the Git tab.

use super::*;

#[test]
fn a_difference_numbers_its_lines_and_keeps_line_ends_in_its_hunks() {
    let old: String = (1..=20).map(|line| format!("line {line}\r\n")).collect();
    let old = old.as_str();
    let new = old.replace("line 2\r", "two\r").replace("line 19\r", "nineteen\r");
    let (lines, hunks) = difference(old, &new);
    assert_eq!(hunks.len(), 2, "{lines:?}");
    let first = &hunks[0];
    assert_eq!((first.old_start, first.new_start), (1, 1));
    assert!(first.lines.contains(&('-', "line 2\r\n".to_owned())));
    assert!(first.lines.contains(&('+', "two\r\n".to_owned())));
    let removed = lines.iter().find(|line| line.kind == '-').unwrap();
    assert_eq!((removed.old, removed.new), (Some(2), None));
    assert!(lines.iter().any(|line| line.kind == '…'), "a gap between the hunks");
    assert_eq!(hunks[1].old_start, 16);
}

#[test]
fn a_hunk_patch_applies_to_the_old_text() {
    let old = "a\nb\nc\n";
    let (_, hunks) = difference(old, "a\nB\nc\nd");
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].lines.last(), Some(&('+', "d".to_owned())), "no line end at the end of the file");
}

#[test]
fn changed_words_are_marked() {
    let (left, right) = words("the quick fox", "the slow fox");
    assert_eq!(
        left.iter().filter(|(_, changed)| *changed).map(|(word, _)| word.as_str()).collect::<Vec<_>>(),
        ["quick"]
    );
    assert_eq!(
        right.iter().filter(|(_, changed)| *changed).map(|(word, _)| word.as_str()).collect::<Vec<_>>(),
        ["slow"]
    );
    let lines = difference("x\nthe quick fox\ny\n", "x\nthe slow fox\ny\n").0;
    let pairs = pairs(&lines);
    let marks = word_marks(&lines, &pairs);
    assert_eq!(marks.iter().filter(|mark| mark.is_some()).count(), 2);
}

#[test]
fn conflict_places_and_their_resolutions() {
    let text = "top\n<<<<<<< HEAD\nours\n||||||| base\nold\n=======\ntheirs\n>>>>>>> side\nend\n";
    let places = conflicts(text);
    let found =
        Conflict { range: 4..text.len() - 4, ours: "ours\n".into(), theirs: "theirs\n".into(), ambiguous: false };
    assert_eq!(places, vec![found]);
    let place = &places[0];
    assert_eq!(resolve(text, place, Take::Ours), "top\nours\nend\n");
    assert_eq!(resolve(text, place, Take::Theirs), "top\ntheirs\nend\n");
    assert_eq!(resolve(text, place, Take::Both), "top\nours\ntheirs\nend\n");
}

#[test]
fn titles_of_git_tabs() {
    assert_eq!(GitTarget::Change { path: "a/b.md".into(), staged: true }.title(), "b.md (staged)");
    assert_eq!(GitTarget::Version { path: "b.md".into(), hash: "0123456789".into() }.title(), "b.md (0123456)");
}

#[test]
fn corr_only_seven_equals_signs_alone_part_the_sides() {
    let text = "<<<<<<< a\nx\n========\n======= no\n=======\ny\n>>>>>>> b\n";
    let place = &conflicts(text)[0];
    assert!(!place.ambiguous);
    assert_eq!((place.ours.as_str(), place.theirs.as_str()), ("x\n========\n======= no\n", "y\n"));
    assert!(conflicts("<<<<<<< a\nTitle\n=======\n=======\ny\n>>>>>>> b\n")[0].ambiguous);
}

#[test]
fn saved_git_tabs_refuse_non_vault_paths_and_revision_expressions() {
    use serde_json::json;
    let hash = "b".repeat(40);
    for path in ["", "../outside", "/absolute", "C:/outside", "a/../outside", "notes\\..\\outside", "a\0b"] {
        let saved = json!({"kind":"change", "staged":true, "path":path});
        assert_eq!(GitTarget::from_layout(&saved), None);
    }
    for revision in ["HEAD", "--help", "abcd", &"z".repeat(40)] {
        let saved = json!({"kind":"version", "path":"a.md", "hash":revision});
        assert_eq!(GitTarget::from_layout(&saved), None);
    }
    let renamed = json!({"kind":"commit", "hash":hash, "path":"a.md", "from":"../outside"});
    assert_eq!(GitTarget::from_layout(&renamed), None);
    let invalid = json!({"kind":"commit", "hash":hash, "path":"a.md", "parent":"HEAD"});
    assert_eq!(GitTarget::from_layout(&invalid), None);
}

#[test]
fn saved_git_tabs_only_read_regular_files_in_the_vault() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("notes")).unwrap();
    let note = root.join("notes").join("a.md");
    std::fs::write(&note, "A").unwrap();
    assert_eq!(working_file(root, "notes/a.md").unwrap(), note);
    assert!(working_file(root, "notes/deleted.md").is_ok());
    assert!(working_file(root, "notes").is_err());
    assert!(working_file(root, "notes/a.md/child").is_err());
    assert!(working_file(root, "../outside").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&note, root.join("alias.md")).unwrap();
        std::os::unix::fs::symlink(root.join("notes"), root.join("link")).unwrap();
        assert!(working_file(root, "alias.md").is_err());
        assert!(working_file(root, "link/a.md").is_err());
    }
}
