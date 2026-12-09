//! Headless tests of the counts in the status bar.

use gpui::TestAppContext;

use super::WALKS;
use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, repaint, start, workspace};

fn entries(cx: &TestAppContext, workspace: &gpui::Entity<crate::workspace::Workspace>) -> Vec<String> {
    cx.read(|app| workspace.read(app).status_entries_for_test(app))
}

#[gpui::test]
fn counts_follow_the_text_and_the_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "alpha beta gamma delta")]);
    let launch = Launch { open: vec!["note.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "4 words", "22 characters"]);

    cx.simulate_keystrokes("secondary-a");
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "4 of 4 words", "22 of 22 characters"]);
    cx.simulate_keystrokes("shift-left shift-left shift-left shift-left shift-left shift-left");
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "3 of 4 words", "16 of 22 characters"]);

    cx.simulate_keystrokes("left");
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "4 words", "22 characters"]);

    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("one two");
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "2 words", "7 characters"]);
}

#[gpui::test]
fn a_note_opened_again_is_counted_again(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "alpha beta gamma delta")]);
    let launch = Launch { open: vec!["note.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "4 words", "22 characters"]);
    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    std::fs::write(fixture.root.join("note.md"), "one two").unwrap();
    let path = crate::ui_tests::path("note.md");
    workspace.update_in(cx, |workspace, window, cx| workspace.open_path(&path, window, cx));
    repaint(cx);
    assert_eq!(entries(cx, &workspace), ["0 backlinks", "2 words", "7 characters"]);
}

#[gpui::test]
fn a_frame_without_a_change_counts_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "alpha beta gamma delta")]);
    let launch = Launch { open: vec!["note.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    let walks = WALKS.get();
    for _ in 0..20 {
        repaint(cx);
        entries(cx, &workspace);
    }
    assert_eq!(WALKS.get(), walks);

    cx.simulate_keystrokes("secondary-a");
    repaint(cx);
    entries(cx, &workspace);
    assert_eq!(WALKS.get(), walks + 1, "only the selection is counted again");
    for _ in 0..20 {
        repaint(cx);
        entries(cx, &workspace);
    }
    assert_eq!(WALKS.get(), walks + 1);

    cx.simulate_keystrokes("left");
    cx.simulate_input("x");
    repaint(cx);
    entries(cx, &workspace);
    assert_eq!(WALKS.get(), walks + 2, "a change of the text counts the whole text again");
}

/// Opens the note of the editor's benchmarks (`bench_note`, copied: it is private there) and times `status_entries`.
#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn status_entries_of_a_big_note(cx: &mut TestAppContext) {
    let note: String = (0..5000)
        .map(|index| match index % 5 {
            0 => format!("# A heading of some considerable length, number {index}\n"),
            1 => format!("- a list item with **strong** text and a #tag numbered {index}\n"),
            2 => format!("> a quote with *emphasis* and ~~struck~~ text, number {index}\n"),
            3 => format!("A paragraph with `code` and a [[Link]] in it, number {index}\n"),
            _ => format!("Just some plain prose of the length that an ordinary note has, number {index}\n"),
        })
        .collect();
    let fixture = Fixture::new(&[("big.md", note.as_str())]);
    let launch = Launch { open: vec!["big.md".to_string()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    let started = std::time::Instant::now();
    for _ in 0..100 {
        entries(cx, &workspace);
    }
    println!("status_entries: {:?} per frame", started.elapsed() / 100);
}
