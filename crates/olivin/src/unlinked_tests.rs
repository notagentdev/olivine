//! Headless tests of the unlinked mentions section and its edits.

use std::fs;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_vault::VaultEvent;

use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, path, repaint, selector, start, status, text,
    workspace,
};
use crate::workspace::Workspace;

fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    notes: &[&str],
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: notes.iter().map(|note| (*note).into()).collect(), ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    (workspace(cx, &root), cx)
}

fn rows(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<(usize, Vec<String>)> {
    cx.read(|app| workspace.read(app).links_for_test().read(app).unlinked_for_test())
}

fn assert_rows(cx: &TestAppContext, workspace: &Entity<Workspace>, count: usize, labels: &[&str]) {
    assert_eq!(rows(cx, workspace), Some((count, labels.iter().map(|label| (*label).into()).collect())));
}

fn jobs(cx: &TestAppContext, workspace: &Entity<Workspace>) -> u64 {
    cx.read(|app| workspace.read(app).unlinked_jobs_for_test())
}

fn press(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    repaint(cx);
}

fn choose(cx: &mut VisualTestContext, selector: &str) {
    click(cx, selector);
    repaint(cx);
}

fn mentions_fixture() -> Fixture {
    Fixture::new(&[
        ("Topic.md", "---\naliases:\n  - the subject\n---\n"),
        ("A.md", "Before Topic after\n"),
        ("B.md", "Before the subject after\r\n"),
        ("C.md", "Before topic after\n"),
        ("Code.md", "```\nTopic\n```"),
        ("Linked.md", "[[Topic]]"),
    ])
}

#[gpui::test]
fn unfolds_three_notes_and_opens_files_and_mentions(cx: &mut TestAppContext) {
    let fixture = mentions_fixture();
    let (workspace, cx) = open(cx, &fixture, &["Topic.md"]);
    bounds(cx, "unlinked-heading");
    assert!(cx.debug_bounds(selector("unlinked-note-0")).is_none());
    assert_eq!(jobs(cx, &workspace), 0);

    choose(cx, "unlinked-heading");
    bounds(cx, "unlinked-count");
    assert_rows(
        cx,
        &workspace,
        3,
        &["A", "Before Topic after", "B", "Before the subject after", "C", "Before topic after"],
    );
    choose(cx, "unlinked-note-0");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("A.md"));
    press(cx, "secondary-1");
    choose(cx, "unlinked-line-3");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("B.md"));
    assert_eq!(cx.read(|app| workspace.read(app).note_for_test().unwrap().read(app).cursor()), "Before ".len());
}

#[gpui::test]
fn link_spelling_and_immediate_removal_before_closed_note_saves(cx: &mut TestAppContext) {
    let fixture = mentions_fixture();
    let (workspace, cx) = open(cx, &fixture, &["Topic.md"]);
    choose(cx, "unlinked-heading");

    choose(cx, "unlinked-link-1");
    assert_rows(cx, &workspace, 2, &["B", "Before the subject after", "C", "Before topic after"]);
    assert_eq!(disk(&fixture, "A.md"), "Before Topic after\n");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Topic.md"));
    choose(cx, "unlinked-link-1");
    choose(cx, "unlinked-link-1");
    assert_rows(cx, &workspace, 0, &[]);

    advance(cx, 1100);
    assert_eq!(disk(&fixture, "A.md"), "Before [[Topic]] after\n");
    assert_eq!(disk(&fixture, "B.md"), "Before [[Topic|the subject]] after\r\n");
    assert_eq!(disk(&fixture, "C.md"), "Before [[Topic|topic]] after\n");
}

#[gpui::test]
fn patches_a_long_line_in_an_open_tab_and_undo_restores_it(cx: &mut TestAppContext) {
    let before = format!("Above\r\n{} Topic and Topic after\r\nBelow\n", "é".repeat(260));
    let expected = before.replacen("Topic", "[[Topic]]", 1);
    let fixture = Fixture::new(&[("Topic.md", ""), ("Long.md", &before)]);
    let (workspace, cx) = open(cx, &fixture, &["Long.md", "Topic.md"]);
    choose(cx, "unlinked-heading");
    choose(cx, "unlinked-link-1");
    assert_rows(cx, &workspace, 0, &[]);
    assert_eq!(disk(&fixture, "Long.md"), before);
    press(cx, "secondary-1");
    assert_eq!(text(cx, &workspace).as_deref(), Some(expected.as_str()));
    press(cx, "secondary-z");
    assert_eq!(text(cx, &workspace).as_deref(), Some(before.as_str()));
}

#[gpui::test]
fn subsequent_lines_in_one_note_can_be_linked_before_autosave(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Topic.md", ""), ("Multi.md", "Topic first\nTopic second\n")]);
    let (workspace, cx) = open(cx, &fixture, &["Topic.md"]);
    choose(cx, "unlinked-heading");
    choose(cx, "unlinked-link-1");
    assert_rows(cx, &workspace, 1, &["Multi", "Topic second"]);
    choose(cx, "unlinked-link-1");
    assert_rows(cx, &workspace, 0, &[]);
    advance(cx, 1100);
    assert_eq!(disk(&fixture, "Multi.md"), "[[Topic]] first\n[[Topic]] second\n");
}

#[gpui::test]
fn does_not_overwrite_a_stale_mention_in_an_edited_tab(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Topic.md", ""), ("Source.md", "Before Topic after\n")]);
    let (workspace, cx) = open(cx, &fixture, &["Source.md", "Topic.md"]);
    choose(cx, "unlinked-heading");
    assert_rows(cx, &workspace, 1, &["Source", "Before Topic after"]);
    press(cx, "secondary-1");
    press(cx, "secondary-a");
    cx.simulate_input("Different text");
    press(cx, "secondary-2");
    assert_rows(cx, &workspace, 1, &["Source", "Before Topic after"]);

    choose(cx, "unlinked-link-1");
    assert_eq!(status(cx, &workspace).as_deref(), Some("The note changed: search again"));
    assert_eq!(disk(&fixture, "Source.md"), "Before Topic after\n");
    press(cx, "secondary-1");
    assert_eq!(text(cx, &workspace).as_deref(), Some("Different text"));
}

#[gpui::test]
fn stale_reply_is_dropped_and_hidden_or_folded_sections_do_no_work(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Topic.md", ""),
        ("Other.md", "---\ntitle: Different title\n---\n"),
        ("A.md", "Topic mention"),
        ("B.md", "A Different title mention"),
    ]);
    let (workspace, cx) = open(cx, &fixture, &["Other.md", "Topic.md"]);
    workspace.update(cx, |workspace, _| workspace.delay_next_unlinked_for_test(Duration::from_secs(2)));
    choose(cx, "unlinked-heading");
    bounds(cx, "unlinked-searching");
    press(cx, "secondary-1");
    assert_eq!(jobs(cx, &workspace), 2);
    assert_rows(cx, &workspace, 1, &["B", "A Different title mention"]);
    advance(cx, 2100);
    assert_rows(cx, &workspace, 1, &["B", "A Different title mention"]);

    choose(cx, "right-tab-tags");
    change(&fixture, &workspace, cx, "Another Different title mention");
    assert_eq!(jobs(cx, &workspace), 2);
    choose(cx, "right-tab-links");
    assert_rows(cx, &workspace, 1, &["B", "Another Different title mention"]);
    let visible = jobs(cx, &workspace);
    change(&fixture, &workspace, cx, "No mention");
    assert_eq!(jobs(cx, &workspace), visible + 1);
    assert_rows(cx, &workspace, 0, &[]);
    choose(cx, "unlinked-heading");
    change(&fixture, &workspace, cx, "A Different title mention");
    assert_eq!(jobs(cx, &workspace), visible + 1);
    assert_eq!(rows(cx, &workspace), None);
}

fn change(fixture: &Fixture, workspace: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    fs::write(fixture.root.join("B.md"), text).unwrap();
    workspace.update(cx, |workspace, cx| workspace.apply_events_for_test(vec![VaultEvent::Changed(path("B.md"))], cx));
    repaint(cx);
}

#[gpui::test]
#[ignore]
fn unlinked_10000_notes_benchmark(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    olivin_vault::generate_vault(&fixture.root, 9_998, 7).unwrap();
    fs::write(fixture.root.join("Xylophonic Observatory.md"), "").unwrap();
    fs::write(fixture.root.join("Source.md"), "The Xylophonic Observatory is open.").unwrap();
    let (workspace, cx) = open(cx, &fixture, &["Xylophonic Observatory.md"]);
    choose(cx, "unlinked-heading");
    assert_rows(cx, &workspace, 1, &["Source", "The Xylophonic Observatory is open."]);
    let (elapsed, on_main) = cx.read(|app| workspace.read(app).unlinked_timing_for_test()).unwrap();
    eprintln!("Unlinked mentions in 10,000 notes: {elapsed:?} request to list, {on_main:?} on the main thread");
}

#[gpui::test]
fn every_note_with_a_mention_is_listed(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Topic.md", "")]);
    for i in 0..230 {
        fs::write(fixture.root.join(format!("N{i:03}.md")), "Before Topic after\n").unwrap();
    }
    let (workspace, cx) = open(cx, &fixture, &["Topic.md"]);
    choose(cx, "unlinked-heading");
    assert_eq!(rows(cx, &workspace).map(|(count, labels)| (count, labels.len())), Some((230, 460)));
}
