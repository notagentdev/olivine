//! Tests of what an import makes of a file: the text of the note, its name, and
//! the files it writes.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// The note text of `raw` read as `format`, unwrapped.
fn converted(format: Format, raw: &str) -> String {
    convert(format, raw).expect("a note")
}

fn imported(name: &str, text: &str) -> Imported {
    Imported {
        source: PathBuf::from(format!("/incoming/{name}.md")),
        name: name.to_string(),
        format: Format::Markdown,
        text: text.to_string(),
    }
}

/// A vault in a temporary folder that already holds `files`.
fn vault(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    for (name, text) in files {
        fs::write(folder.path().join(name), text).expect("write a test file");
    }
    let vault = Vault::open(folder.path()).expect("a vault");
    (folder, vault)
}

fn disk(folder: &Path, name: &str) -> Option<String> {
    fs::read_to_string(folder.join(name)).ok()
}

#[test]
fn markdown_keeps_its_text_and_loses_a_byte_order_mark() {
    assert_eq!(converted(Format::Markdown, "\u{feff}# Title\n\n- one\n"), "# Title\n\n- one\n");
    assert_eq!(converted(Format::Markdown, "first\r\n\r\nsecond"), "first\n\nsecond");
    assert_eq!(converted(Format::Markdown, "lone\rcarriage"), "lone\ncarriage");
    assert!(convert(Format::Markdown, " \n\t\n").is_none());
}

#[test]
fn plain_text_links_become_the_links_of_the_vault() {
    let text = "See [the plan](Plan.md) and [Plan](Plan.md), then [next](./Next.markdown).";
    assert_eq!(converted(Format::Text, text), "See [[Plan|the plan]] and [[Plan]], then [[Next|next]].");
}

#[test]
fn a_legacy_tag_link_becomes_a_tag() {
    let text = "[#reading](#reading) and [#other](#reading) and [#bad tag](#bad tag) and [#a/b](#a/b)";
    assert_eq!(converted(Format::Text, text), "#reading and [#other](#reading) and [#bad tag](#bad tag) and #a/b");
}

#[test]
fn a_link_that_leaves_the_vault_or_is_not_a_note_stays() {
    let text = "[docs](https://example.com/a.md) [mail](mailto:me@example.com) [pic](photo.png) [abs](/notes/a.md)";
    assert_eq!(converted(Format::Text, text), text);
}

#[test]
fn a_percent_encoded_link_names_the_note_it_points_at() {
    assert_eq!(converted(Format::Text, "[Ideas](My%20Ideas.md)"), "[[My Ideas|Ideas]]");
    assert_eq!(converted(Format::Text, "[My Ideas](My%20Ideas.md)"), "[[My Ideas]]");
}

#[test]
fn links_the_vault_writes_are_left_alone() {
    let text = "[[Plan]] and ![[picture.png]] and [[Plan|alias]] and a lone [bracket";
    assert_eq!(converted(Format::Text, text), text);
}

#[test]
fn html_reads_like_a_pasted_page() {
    let html = "<h1>Clipped</h1><ul><li>one</li><li>two</li></ul><p>See <a href=\"Inbox.md\">the inbox</a>.</p>\
                <script>bad()</script><style>p { color: red }</style>";
    let markdown = converted(Format::Html, html);
    assert!(markdown.contains("# Clipped"), "{markdown}");
    assert!(markdown.contains("- one"), "{markdown}");
    assert!(markdown.contains("- two"), "{markdown}");
    assert!(markdown.contains("[[Inbox|the inbox]]"), "{markdown}");
    assert!(!markdown.contains("bad()"), "{markdown}");
    assert!(!markdown.contains("color: red"), "{markdown}");
}

#[test]
fn a_page_without_text_is_no_note() {
    assert!(convert(Format::Html, "<html><head><title>none</title></head><body> </body></html>").is_none());
}

#[test]
fn a_file_read_imports_the_three_formats_and_says_why_others_do_not() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    fs::write(folder.path().join("Note.md"), "# Note\n").expect("a Markdown file");
    fs::write(folder.path().join("Letter.txt"), "See [Note](Note.md).").expect("a text file");
    fs::write(folder.path().join("Page.html"), "<h1>Page</h1>").expect("an HTML file");
    fs::write(folder.path().join("Empty.md"), "  \n").expect("an empty file");
    fs::write(folder.path().join("Scan.pdf"), "%PDF-1.7").expect("a file of another kind");
    let missing = folder.path().join("Gone.md");
    let paths: Vec<PathBuf> = ["Note.md", "Letter.txt", "Page.html", "Empty.md", "Scan.pdf"]
        .iter()
        .map(|name| folder.path().join(name))
        .chain(std::iter::once(missing))
        .collect();

    let (imports, skipped) = read(&paths);

    let names: Vec<&str> = imports.iter().map(|import| import.name.as_str()).collect();
    assert_eq!(names, ["Note", "Letter", "Page"]);
    assert_eq!(imports.first().map(|import| import.format), Some(Format::Markdown));
    assert_eq!(imports.get(1).map(|import| import.format), Some(Format::Text));
    assert_eq!(imports.get(2).map(|import| import.format), Some(Format::Html));
    assert_eq!(imports.get(1).map(|import| import.text.as_str()), Some("See [[Note]]."));
    assert!(imports.get(2).is_some_and(|import| import.text.contains("# Page")));

    let reasons: Vec<String> =
        skipped.iter().map(|(path, skip)| format!("{}: {}", file_label(path), skip.reason())).collect();
    assert_eq!(reasons.first().map(String::as_str), Some("Empty.md: no text after the conversion"));
    assert_eq!(reasons.get(1).map(String::as_str), Some("Scan.pdf: not Markdown, plain text or HTML"));
    assert!(reasons.get(2).is_some_and(|reason| reason.starts_with("Gone.md: ")));
}

#[test]
fn the_name_of_a_note_comes_from_the_name_of_the_file() {
    assert_eq!(note_name(Path::new("/incoming/My Note.md")).as_deref(), Some("My Note"));
    assert_eq!(note_name(Path::new("/incoming/My Note.markdown")).as_deref(), Some("My Note"));
    assert_eq!(note_name(Path::new("/incoming/  spaced  .txt")).as_deref(), Some("spaced"));
    assert_eq!(note_name(Path::new("/incoming/..md")), None);
    assert_eq!(note_name(Path::new("/incoming/a\nb.md")), None);
}

#[test]
fn writing_never_replaces_a_note_and_numbers_the_name() {
    let (folder, vault) = vault(&[("Plan.md", "old")]);
    let (written, failed) = write(&vault, &[imported("Plan", "new")]);
    assert!(failed.is_empty());
    assert_eq!(written.first().map(VaultPath::as_str), Some("Plan 1.md"));
    assert_eq!(disk(folder.path(), "Plan.md").as_deref(), Some("old"));
    assert_eq!(disk(folder.path(), "Plan 1.md").as_deref(), Some("new"));

    let (written, failed) = write(&vault, &[imported("Plan", "third")]);
    assert!(failed.is_empty());
    assert_eq!(written.first().map(VaultPath::as_str), Some("Plan 2.md"));
    assert_eq!(disk(folder.path(), "Plan 1.md").as_deref(), Some("new"));
    assert_eq!(disk(folder.path(), "Plan 2.md").as_deref(), Some("third"));
}

#[test]
fn partial_write_reports_only_successes_and_failures() {
    let (folder, vault) = vault(&[]);
    let (written, failed) = write(&vault, &[imported("Good", "saved"), imported("../escape", "not saved")]);
    assert_eq!(written.first().map(VaultPath::as_str), Some("Good.md"));
    assert_eq!(written.len(), 1);
    assert_eq!(failed.len(), 1);
    assert_eq!(disk(folder.path(), "Good.md").as_deref(), Some("saved"));
    assert!(summary(written.len(), &failed, 0).contains("1 note could not be written"));
}

#[test]
fn writing_a_note_that_is_not_in_the_vault_uses_its_own_name() {
    let (folder, vault) = vault(&[]);
    let (written, failed) = write(&vault, &[imported("Fresh", "# Fresh")]);
    assert!(failed.is_empty());
    assert_eq!(written.first().map(VaultPath::as_str), Some("Fresh.md"));
    assert_eq!(disk(folder.path(), "Fresh.md").as_deref(), Some("# Fresh"));
}

#[test]
fn the_summary_counts_notes_files_and_failures() {
    assert_eq!(summary(0, &[], 0), "No note was imported");
    assert_eq!(summary(1, &[], 0), "Imported 1 note");
    assert_eq!(summary(2, &[], 1), "Imported 2 notes, 1 file was skipped");
    assert_eq!(summary(2, &[], 3), "Imported 2 notes, 3 files were skipped");
    assert_eq!(
        summary(1, &[("Plan".to_string(), "denied".to_string())], 0),
        "Imported 1 note, 1 note could not be written (Plan: denied)"
    );
    assert_eq!(
        summary(0, &[("A".to_string(), "x".to_string()), ("B".to_string(), "y".to_string())], 2),
        "No note was imported, 2 files were skipped, 2 notes could not be written (A: x)"
    );
}
