use olivin_core::Edit;
use olivin_markdown::{remove_tag, rename_tag};

fn apply(text: &str, edits: Vec<Edit>) -> String {
    assert!(edits.iter().zip(edits.iter().skip(1)).all(|(a, b)| a.range.end <= b.range.start));
    edits
        .into_iter()
        .rev()
        .fold(text.to_owned(), |text, edit| edit.apply(&text).unwrap_or_else(|| panic!("Invalid edit: {edit:?}")))
}

#[test]
fn body_only_edits_real_tags_and_preserves_nested_spelling() {
    let ignored =
        "` #a` [with #a](url) [[note #a]] https://host/#a %% #a %% $x #a y$\n\n<div> #a </div>\n\n```\n#a\n```\n";
    let text = format!("#A #a/B #ab #b/a\n{ignored}");
    assert_eq!(apply(&text, rename_tag(&text, "a", "New")), format!("#New #New/B #ab #b/a\n{ignored}"));
    assert!(remove_tag(ignored, "a").is_empty());
    assert!(rename_tag(&text, "missing", "new").is_empty());
}

#[test]
fn expanding_lowercase_keeps_the_original_tag_suffix() {
    let text = "#İ/東京/Ä #İ/東京駅";
    assert_eq!(apply(text, rename_tag(text, "i\u{307}/東京", "City")), "#City/Ä #İ/東京駅");
}

#[test]
fn removal_keeps_markers_and_line_breaks() {
    let text = "#x here #x/a #X #x\r\n- #x\n#X\nbefore #x after\n";
    assert_eq!(apply(text, remove_tag(text, "x")), "here\r\n-\n\nbefore after\n");
}

#[test]
fn merge_prefers_the_existing_value_and_preserves_other_bytes() {
    let text = "---\ntags: [A, '#a/X',  \"b\", #a/y, B/Y, a]\ntitle: #a\n---\n#a";
    assert_eq!(apply(text, rename_tag(text, "a", "B")), "---\ntags: ['#B/X',  \"b\", B/Y]\ntitle: #a\n---\n#B");
    assert_eq!(apply(text, remove_tag(text, "a")), "---\ntags: [\"b\", B/Y]\ntitle: #a\n---\n");
}

#[test]
fn scalar_renames_leave_comments_alone_and_reject_empty_names() {
    let text = "---\ntags: old # old\n# old\n---\n";
    assert!(rename_tag(text, "old", "").is_empty());
    assert!(remove_tag(text, "").is_empty());
    assert_eq!(apply(text, rename_tag(text, "old", "new")), text.replacen("old", "new", 1));
}

#[test]
fn block_list_and_scalar() {
    let text = "---\r\ntag: '#Ab/C'\r\ntags:\r\n  - Ab\r\n  - \"#ab/C\"\r\n# keep\r\n---\r\n";
    assert_eq!(apply(text, rename_tag(text, "ab", "z")), text.replace("Ab", "z").replace("ab", "z"));
    assert_eq!(apply(text, remove_tag(text, "AB")), "---\r\ntag: []\r\ntags: []\r\n# keep\r\n---\r\n");
    let quoted = "---\ntags: '#Old, other'\n---\n";
    assert_eq!(apply(quoted, remove_tag(quoted, "old")), "---\ntags: 'other'\n---\n");
    for value in ["Old", "#Old", "[Old, old/a]", "Old, old/a", "'Old old/a'", "[Old,]"] {
        let note = format!("---\ntags: {value}\n---\n");
        assert_eq!(apply(&note, remove_tag(&note, "old")), "---\ntags: []\n---\n");
    }
}
